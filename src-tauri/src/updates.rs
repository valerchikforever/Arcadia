use semver::Version;
use serde_json::{json, Value};
use std::time::Duration;

fn release(tag: &str, current: &str) -> Result<Value, String> {
    let parse = |s: &str| {
        Version::parse(s.strip_prefix('v').unwrap_or(s))
            .map_err(|_| "Некорректная версия релиза".to_owned())
    };
    let latest = parse(tag)?;
    let installed = parse(current)?;
    Ok(json!({
        "ok": true, "version": latest.to_string(),
        "available": latest.cmp_precedence(&installed).is_gt(),
        "url": format!("https://github.com/valerchikforever/Arcadia/releases/tag/{tag}")
    }))
}

pub async fn check() -> Result<Value, String> {
    let response = reqwest::Client::builder()
        .user_agent(concat!("Arcadia/", env!("CARGO_PKG_VERSION")))
        .timeout(Duration::from_secs(12))
        .build()
        .map_err(|e| e.to_string())?
        .get("https://api.github.com/repos/valerchikforever/Arcadia/releases/latest")
        .send()
        .await
        .map_err(|_| "GitHub недоступен. Проверьте подключение.")?;
    if !response.status().is_success() {
        return Err(format!("GitHub вернул ошибку {}", response.status()));
    }
    let body: Value = response.json().await.map_err(|_| "Ошибка ответа GitHub")?;
    release(
        body["tag_name"].as_str().unwrap_or_default(),
        env!("CARGO_PKG_VERSION"),
    )
}

#[test]
fn release_versions() {
    for (tag, newer) in [
        ("v2.10.0", true),
        ("2.2.0", false),
        ("v2.1.9", false),
        ("2.2.0+build", false),
    ] {
        assert_eq!(release(tag, "2.2.0").unwrap()["available"], newer);
    }
    assert!(release("../bad", "2.2.0").is_err());
}
