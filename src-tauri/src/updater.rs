use crate::app::app;
use serde_json::{json, Value};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Mutex,
};
use std::time::Duration;
use tauri_plugin_updater::{Update, UpdaterExt};

// Keep the verified bytes in memory until a clean exit. Never execute a path supplied by the UI.
static READY: Mutex<Option<(Update, Vec<u8>)>> = Mutex::new(None);
static INSTALL: AtomicBool = AtomicBool::new(false);
static CHECK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn automatic() -> bool {
    app().store.lock().unwrap().settings["autoUpdate"] != false
}

fn supported() -> bool {
    use tauri::utils::{config::BundleType, platform::bundle_type};
    match bundle_type() {
        Some(BundleType::Nsis) => true,
        Some(BundleType::AppImage) => std::env::var_os("APPIMAGE").is_some(),
        Some(BundleType::Deb) => {
            std::path::Path::new("/usr/bin/dpkg").is_file()
                && !std::path::Path::new("/etc/arch-release").exists()
        }
        Some(BundleType::Rpm) => std::path::Path::new("/usr/bin/rpm").is_file(),
        _ => false,
    }
}

pub fn pending() -> Option<String> {
    READY
        .lock()
        .unwrap()
        .as_ref()
        .map(|(u, _)| u.version.clone())
}

fn artifact_url(url: &url::Url, version: &str) -> bool {
    let prefix =
        format!("https://github.com/valerchikforever/Arcadia/releases/download/v{version}/");
    url.as_str()
        .strip_prefix(&prefix)
        .is_some_and(|name| !name.is_empty() && !name.contains(['/', '?', '#', '%']))
}

pub async fn prepare() -> Result<Value, String> {
    let _guard = CHECK.lock().await;
    if let Some(version) = pending() {
        return Ok(json!({"ok":true,"available":true,"ready":true,"version":version}));
    }
    let mut info = crate::updates::check().await?;
    if info["available"] != true || !supported() {
        return Ok(info);
    }
    let updater = app()
        .handle
        .updater_builder()
        .timeout(Duration::from_secs(180))
        .build()
        .map_err(|e| e.to_string())?;
    let update = updater
        .check()
        .await
        .map_err(|e| format!("Ошибка манифеста обновления: {e}"))?
        .ok_or("Для этой сборки нет подписанного обновления")?;
    if update.version != info["version"] || !artifact_url(&update.download_url, &update.version) {
        return Err("Версия или адрес пакета не соответствует релизу Arcadia".into());
    }
    let bytes = update
        .download(|_, _| {}, || {})
        .await
        .map_err(|e| format!("Ошибка загрузки или проверки подписи: {e}"))?;
    update.verify(&bytes).map_err(|e| e.to_string())?;
    *READY.lock().unwrap() = Some((update, bytes));
    info["ready"] = json!(true);
    app().push();
    Ok(info)
}

pub fn start() {
    tauri::async_runtime::spawn(async {
        tokio::time::sleep(Duration::from_secs(15)).await;
        loop {
            if automatic() && pending().is_none() {
                match prepare().await {
                    Ok(v) if v["ready"] == true => {
                        app().toast("ok", "Обновление проверено и будет установлено при выходе")
                    }
                    Ok(v) if v["available"] == true => {
                        app().toast("ok", "Доступна новая версия. Откройте Настройки → Данные")
                    }
                    Err(e) => app().log(&format!("update: {e}")),
                    _ => {}
                }
            }
            tokio::time::sleep(Duration::from_secs(6 * 3600)).await;
        }
    });
}

pub fn install_now() -> Result<(), String> {
    if pending().is_none() {
        return Err("Обновление ещё не готово".into());
    }
    if !app().tracker.lock().unwrap().running_ids().is_empty() {
        return Err("Сначала завершите игру".into());
    }
    INSTALL.store(true, Ordering::SeqCst);
    crate::app::quit();
    Ok(())
}

pub fn finish() {
    if !INSTALL.load(Ordering::SeqCst) && !automatic() {
        return;
    }
    let staged = READY.lock().unwrap().take();
    if let Some((update, bytes)) = staged {
        if let Err(e) = update.install(bytes) {
            app().log(&format!("update install: {e}"));
        }
    }
}

#[test]
fn restrict_artifacts() {
    for (url, allowed) in [
        (
            "https://github.com/valerchikforever/Arcadia/releases/download/v2.3.0/Arcadia.exe",
            true,
        ),
        (
            "https://github.com/valerchikforever/Arcadia/releases/download/v2.2.0/Arcadia.exe",
            false,
        ),
        ("https://example.org/Arcadia.exe", false),
    ] {
        assert_eq!(artifact_url(&url.parse().unwrap(), "2.3.0"), allowed);
    }
}
