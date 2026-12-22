//! zapret. Windows (winws.exe / winws2.exe): finds the zapret folder, lists strategy .bat files,
//! runs the chosen one hidden with admin rights and reports whether it runs.
//! Linux (nfqws): zapret by bol-van installed with install_easy.sh (/opt/zapret) runs as a system service;
//! Arcadia starts/stops that service through polkit. The strategy lives in /opt/zapret/config (blockcheck.sh picks it).
use crate::util::common::{exists, is_dir, join, parent};
use crate::util::winsys::{process_names, ps_quote, run_elevated};
use once_cell::sync::Lazy;
use regex::Regex;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs;
use std::path::Path;

static NOT_STRATEGY: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?i)^(service|cleanup|check|update|install|uninstall|test|discord_cache|ipset|game_filter|remove|status)").unwrap());

pub fn find_winws(dir: &str) -> Option<String> {
    ["bin/winws2.exe", "winws2.exe", "zapret-winws/winws2.exe", "bin/winws.exe", "winws.exe", "zapret-winws/winws.exe"]
        .iter()
        .map(|p| join(dir, &p.replace('/', std::path::MAIN_SEPARATOR_STR)))
        .find(|p| exists(p))
}

fn read_text(p: &Path) -> String {
    fs::read(p).map(|b| String::from_utf8_lossy(&b).to_string()).unwrap_or_default()
}

/// Linux: the service script of a bol-van zapret install
fn linux_service(dir: &str) -> Option<String> {
    let p = join(dir, "init.d/sysv/zapret");
    exists(&p).then_some(p)
}

pub const LINUX_STRATEGY: &str = "Служба zapret";

pub fn looks_like_zapret(dir: &str) -> bool {
    if !is_dir(dir) {
        return false;
    }
    if !cfg!(windows) {
        return linux_service(dir).is_some() || exists(&join(dir, "nfq/nfqws"));
    }
    if find_winws(dir).is_some() {
        return true;
    }
    fs::read_dir(dir)
        .map(|rd| rd.flatten().any(|e| e.file_name().to_string_lossy().to_lowercase().ends_with(".bat") && read_text(&e.path()).to_lowercase().contains("winws")))
        .unwrap_or(false)
}

/// Looks for zapret folders on the Desktop, in Downloads, Documents and disk roots
pub fn detect_dirs() -> Vec<String> {
    if !cfg!(windows) {
        let h = crate::util::linux::home();
        return ["/opt/zapret".to_string(), format!("{}/zapret", h), format!("{}/Downloads/zapret", h)].into_iter().filter(|d| looks_like_zapret(d)).collect();
    }
    let home = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")).unwrap_or_default();
    let mut roots: Vec<String> = ["", "Desktop", "Downloads", "Documents", "OneDrive/Desktop", "OneDrive/Рабочий стол"]
        .iter()
        .map(|r| if r.is_empty() { home.clone() } else { join(&home, &r.replace('/', std::path::MAIN_SEPARATOR_STR)) })
        .collect();
    for d in "CDEFG".chars() {
        roots.push(format!("{}:\\", d));
        roots.push(format!("{}:\\Program Files", d));
    }
    static ZN: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)zapret|unlocker|discord.?youtube|winws").unwrap());
    static PN: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)zapret|unlocker|bypass|обход").unwrap());
    let mut found: Vec<String> = vec![];
    fn visit(dir: &str, depth: u32, found: &mut Vec<String>) {
        let Ok(rd) = fs::read_dir(dir) else { return };
        for e in rd.flatten() {
            if !e.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                continue;
            }
            let name = e.file_name().to_string_lossy().to_string();
            let full = e.path().to_string_lossy().to_string();
            if ZN.is_match(&name) && looks_like_zapret(&full) {
                if !found.contains(&full) {
                    found.push(full);
                }
            } else if depth < 1 && PN.is_match(&name) {
                visit(&full, depth + 1, found);
            }
        }
    }
    for r in roots {
        if is_dir(&r) {
            visit(&r, 0, &mut found);
        }
    }
    found
}

pub fn list_strategies(dir: &str) -> Vec<String> {
    if !cfg!(windows) {
        return if looks_like_zapret(dir) { vec![LINUX_STRATEGY.to_string()] } else { vec![] };
    }
    let Ok(rd) = fs::read_dir(dir) else { return vec![] };
    let mut out: Vec<String> = rd
        .flatten()
        .filter_map(|e| {
            let n = e.file_name().to_string_lossy().to_string();
            let l = n.to_lowercase();
            ((l.ends_with(".bat") || l.ends_with(".cmd")) && !NOT_STRATEGY.is_match(&n) && read_text(&e.path()).to_lowercase().contains("winws")).then_some(n)
        })
        .collect();
    let rank = |f: &str| if f.eq_ignore_ascii_case("general.bat") { 0 } else if f.to_lowercase().starts_with("general") { 1 } else { 2 };
    out.sort_by(|a, b| rank(a).cmp(&rank(b)).then_with(|| natural(a, b)));
    out
}

fn natural(a: &str, b: &str) -> std::cmp::Ordering {
    a.to_lowercase().cmp(&b.to_lowercase())
}

// Read the distribution's own optional profile as data. Do not execute service.bat
// (it can start update checks, open prompts and change the user's settings).
fn youtube_vars(dir: &str, vars: &mut HashMap<String, String>) -> Result<(), String> {
    let service = read_text(&Path::new(dir).join("service.bat"));
    let config = read_text(&Path::new(dir).join("utils/youtube_ws.enabled"));
    let mode = config.lines().find_map(|l| l.trim().strip_prefix("mode=")).unwrap_or("ws-disorder");
    let mut options = String::new();
    let mut profile = String::new();
    if mode != "disabled" {
        let prefix = format!("call :youtube_ws_mode {mode} ");
        let args = service.lines().find_map(|l| l.trim().strip_prefix(&prefix))
            .ok_or("Не найден профиль YouTube в service.bat. Проверьте комплектность папки Zapret.")?;
        let mut fields = args.split('"').skip(1).step_by(2);
        let actions = fields.next().ok_or("Не удалось прочитать профиль YouTube")?;
        let extra = fields.next().unwrap_or_default();
        let setting = |name: &str| {
            let start = format!("set \"{name}=");
            service.lines().filter_map(|line| line.trim().strip_prefix(&start)?.strip_suffix('"'))
                .find(|v| v.starts_with("--")).map(String::from)
        };
        options = setting("YoutubeWSOptions").ok_or("Нет YoutubeWSOptions в service.bat")?;
        if !extra.is_empty() { options.push(' '); options.push_str(extra); }
        profile = setting("YoutubeWSProfile").ok_or("Нет YoutubeWSProfile в service.bat")?
            .replace("%YoutubeWSActions%", actions);
    }
    vars.insert("YoutubeWSOptions".into(), options);
    vars.insert("YoutubeWSProfile".into(), profile);
    Ok(())
}

/// A strategy .bat -> winws.exe + arguments, so it can run hidden without a console window
pub fn parse_bat(file: &str, game_filter: bool) -> Result<(String, String, String), String> {
    let dir = parent(file);
    let name = Path::new(file).file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let raw = read_text(Path::new(file)).trim_start_matches('\u{feff}').replace('\r', "");
    let mut joined = vec![];
    let mut buf = String::new();
    static CONT: Lazy<Regex> = Lazy::new(|| Regex::new(r"\^\s*$").unwrap());
    for l in raw.split('\n') {
        if !buf.is_empty() && l.trim().is_empty() { continue; }
        if CONT.is_match(l) {
            buf.push_str(&CONT.replace(l, " "));
            continue;
        }
        joined.push(format!("{}{}", buf, l));
        buf.clear();
    }
    let mut vars: HashMap<String, String> = HashMap::new();
    let gf = if game_filter { "1024-65535" } else { "12" };
    static VAR: Lazy<Regex> = Lazy::new(|| Regex::new(r"%([A-Za-z0-9_]+)%").unwrap());
    let sep = std::path::MAIN_SEPARATOR_STR;
    let expand = |s: &str, vars: &HashMap<String, String>| -> String {
        let s = s.replace("%~dp0", &format!("{}{}", dir, sep)).replace("%~DP0", &format!("{}{}", dir, sep)).replace("%~n0", &name);
        VAR.replace_all(&s, |c: &regex::Captures| {
            let k = &c[1];
            if let Some((_, v)) = vars.iter().find(|(x, _)| x.eq_ignore_ascii_case(k)) {
                return v.clone();
            }
            if k.to_lowercase().starts_with("gamefilter") {
                return gf.to_string();
            }
            std::env::var(k).unwrap_or_else(|_| c[0].to_string())
        })
        .to_string()
    };
    static SET: Lazy<Regex> = Lazy::new(|| Regex::new(r#"(?i)^set\s+"?([A-Za-z0-9_]+)=(.*?)"?\s*$"#).unwrap());
    static RUN: Lazy<Regex> = Lazy::new(|| Regex::new(r#"(?i)("?)([^"\s]*winws2?\.exe)"?\s+(.*)$"#).unwrap());
    static SKIP: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)tasklist|taskkill|find(str)?\s").unwrap());
    let (mut exe, mut args) = (None, String::new());
    for line in &joined {
        let t = line.trim();
        if t.is_empty() || t.to_lowercase().starts_with("rem ") || t.starts_with("::") {
            continue;
        }
        if let Some(c) = SET.captures(t) {
            let v = expand(&c[2], &vars);
            vars.insert(c[1].to_string(), v);
            continue;
        }
        if let Some(c) = RUN.captures(t) {
            if SKIP.is_match(t) {
                continue;
            }
            if c[3].contains("%YoutubeWS") {
                youtube_vars(&dir, &mut vars)?;
            }
            exe = Some(expand(&c[2], &vars));
            args = expand(&c[3], &vars).trim().to_string();
            break;
        }
    }
    let mut exe = exe.ok_or("В стратегии не найдена команда winws.exe или winws2.exe")?;
    if !Path::new(&exe).is_absolute() {
        exe = join(&dir, &exe);
    }
    if !Path::new(&exe).is_file() {
        let base = Path::new(&exe).file_name().unwrap_or_default().to_string_lossy();
        exe = ["bin", "", "zapret-winws"].iter()
            .map(|sub| Path::new(&dir).join(sub).join(base.as_ref()))
            .find(|p| p.is_file()).ok_or_else(|| format!("Не найден {base}. Проверьте папку Zapret."))?
            .to_string_lossy().into_owned();
    }
    let left: Vec<String> = VAR.find_iter(&args).map(|m| m.as_str().to_string()).collect();
    if !left.is_empty() {
        return Err(format!("Не удалось подставить переменные: {}", left.join(", ")));
    }
    let cwd = parent(&exe);
    Ok((exe, args, cwd))
}

/// Strategies reference *-user.txt lists that service.bat normally creates — make sure they exist
fn ensure_lists(args: &str) {
    static RE: Lazy<Regex> = Lazy::new(|| Regex::new(r#"--(hostlist|hostlist-exclude|ipset|ipset-exclude)="([^"]+)""#).unwrap());
    for c in RE.captures_iter(args) {
        let f = &c[2];
        let base = Path::new(f).file_name().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default();
        if !exists(f) && base.contains("user") && is_dir(&parent(f)) {
            let _ = fs::write(f, if c[1].contains("ipset") { "203.0.113.113/32\n" } else { "domain.example.abc\n" });
        }
    }
}

#[derive(Default)]
pub struct Zapret {
    pub running: bool,
    pub busy: bool,
    pub error: String,
}

pub fn state(cfg: &Value, z: &Zapret) -> Value {
    let mut dir = cfg["dir"].as_str().unwrap_or("").to_string();
    if dir.is_empty() && !cfg!(windows) && looks_like_zapret("/opt/zapret") {
        dir = "/opt/zapret".into();
    }
    let strategies = if dir.is_empty() { vec![] } else { list_strategies(&dir) };
    let cur = cfg["strategy"].as_str().unwrap_or("").to_string();
    let strategy = if strategies.contains(&cur) { cur } else { strategies.first().cloned().unwrap_or_default() };
    json!({
        "dir": dir, "valid": !dir.is_empty() && looks_like_zapret(&dir), "strategies": strategies, "strategy": strategy,
        "running": z.running, "runningStrategy": if z.running { cfg["lastStarted"].clone() } else { json!("") },
        "busy": z.busy, "error": z.error, "gameFilter": cfg["gameFilter"] == true, "autostart": cfg["autostart"] == true,
        "stopOnExit": cfg["stopOnExit"] == true, "linux": !cfg!(windows),
    })
}

pub fn is_running() -> bool {
    running_in(&process_names())
}

pub fn running_in(p: &std::collections::HashSet<String>) -> bool {
    if cfg!(windows) { p.contains("winws.exe") || p.contains("winws2.exe") } else { p.contains("nfqws") || p.contains("tpws") }
}

pub fn wait_for(want: bool, ms: u64) -> bool {
    let until = std::time::Instant::now() + std::time::Duration::from_millis(ms);
    while std::time::Instant::now() < until {
        if is_running() == want {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(600));
    }
    false
}

/// Blocking: starts a strategy with admin rights
pub fn start(dir: &str, strategy: &str, game_filter: bool) -> Result<(), String> {
    if !cfg!(windows) {
        let svc = linux_service(dir).ok_or("Не найден скрипт службы init.d/sysv/zapret — установите zapret через install_easy.sh")?;
        crate::util::linux::pkexec(&format!("systemctl start zapret 2>/dev/null || {} start", crate::util::linux::sh_quote(&svc)))?;
        if !wait_for(true, 9000) {
            return Err("nfqws не запустился. Проверьте настройки в /opt/zapret/config (подберите стратегию: sudo /opt/zapret/blockcheck.sh)".into());
        }
        return Ok(());
    }
    if !list_strategies(dir).iter().any(|name| name.eq_ignore_ascii_case(strategy)) {
        return Err("Выберите стратегию из выбранной папки Zapret".into());
    }
    let file = join(dir, strategy);
    let mut engine = "winws.exe".to_owned();
    let script = match parse_bat(&file, game_filter) {
        Ok((exe, args, cwd)) => {
            engine = Path::new(&exe).file_name().unwrap_or_default().to_string_lossy().to_lowercase();
            ensure_lists(&args);
            format!(
                r#"Stop-Process -Name winws,winws2 -Force -ErrorAction SilentlyContinue
Start-Sleep -Milliseconds 500
for ($attempt=0; $attempt -lt 3; $attempt++) {{
    $child = Start-Process -FilePath {} -ArgumentList {} -WorkingDirectory {} -WindowStyle Hidden -PassThru -ErrorAction Stop
    if (!$child.WaitForExit(1200) -or $child.ExitCode -ne -1073741502) {{ break }}
    Start-Sleep -Milliseconds 700
}}"#,
                ps_quote(&exe), ps_quote(&args), ps_quote(&cwd)
            )
        }
        Err(e) if read_text(Path::new(&file)).to_lowercase().contains("winws2.exe") => return Err(e),
        // unusual .bat — run it as is (its console window is minimized)
        Err(_) => format!(
            "Stop-Process -Name winws,winws2 -Force -ErrorAction SilentlyContinue\nStart-Sleep -Milliseconds 500\nStart-Process -FilePath 'cmd.exe' -ArgumentList @('/c', {}) -WorkingDirectory {} -WindowStyle Minimized",
            ps_quote(&format!("\"{}\"", file)), ps_quote(dir)
        ),
    };
    run_elevated(&script, false)?;
    let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
    let mut seen = false;
    while std::time::Instant::now() < until {
        std::thread::sleep(std::time::Duration::from_millis(600));
        let running = process_names().contains(&engine);
        if seen && running { return Ok(()); }
        seen = running;
    }
    Err(format!("{engine} не запустился или завершился. Проверьте файлы стратегии {strategy}, списки и права запуска."))
}

pub fn stop() -> Result<(), String> {
    if !cfg!(windows) {
        let dir = crate::app::try_app().map(|a| s_dir(&a.store.lock().unwrap().settings["zapret"])).unwrap_or_default();
        let svc = linux_service(if dir.is_empty() { "/opt/zapret" } else { &dir }).unwrap_or_else(|| "/opt/zapret/init.d/sysv/zapret".into());
        crate::util::linux::pkexec(&format!("systemctl stop zapret 2>/dev/null || {} stop", crate::util::linux::sh_quote(&svc)))?;
        wait_for(false, 4000);
        return Ok(());
    }
    run_elevated("Stop-Process -Name winws,winws2 -Force -ErrorAction SilentlyContinue", true)?;
    if !wait_for(false, 4000) { return Err("Не удалось остановить Zapret".into()); }
    Ok(())
}

fn s_dir(z: &Value) -> String {
    z["dir"].as_str().unwrap_or("").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[cfg(not(windows))]
    fn linux_install() {
        let t = tempfile::tempdir().unwrap();
        let d = t.path().to_string_lossy().to_string();
        assert!(!looks_like_zapret(&d));
        fs::create_dir_all(t.path().join("init.d/sysv")).unwrap();
        fs::write(t.path().join("init.d/sysv/zapret"), "#!/bin/sh").unwrap();
        assert!(looks_like_zapret(&d));
        assert_eq!(list_strategies(&d), vec![LINUX_STRATEGY]);
    }
    #[test]
    #[cfg(windows)]
    fn zapret2_profiles_and_processes() {
        let temp = tempfile::tempdir().unwrap();
        let d = temp.path().join("Zapret 2 тест");
        fs::create_dir_all(d.join("bin")).unwrap();
        fs::create_dir_all(d.join("utils")).unwrap();
        fs::write(d.join("bin/winws2.exe"),"test").unwrap();
        let dir = d.to_str().unwrap();
        let file = join(dir,"general.bat");
        fs::write(&file, r#"set "BIN=%~dp0bin\"
set "LUA=%~dp0lua\"
start "" /min "%BIN%winws2.exe" --tcp=%GameFilterTCP% %YoutubeWSOptions% ^

--lua-init=@"%LUA%test.lua" ^
%YoutubeWSProfile% ^

--udp=%GameFilterUDP%"#).unwrap();
        fs::write(d.join("service.bat"),r#"set "YoutubeWSOptions="
call :youtube_ws_mode ws-disorder "--actions=test" "--extra"
set "YoutubeWSOptions=--options"
set "YoutubeWSProfile=--profile %YoutubeWSActions%""#).unwrap();
        let (exe,args,cwd) = parse_bat(&file,true).unwrap();
        assert_eq!(find_winws(dir).unwrap(),exe);
        assert!(args.contains("--options --extra") && args.contains("--profile --actions=test"));
        assert!(args.ends_with("--udp=1024-65535") && args.contains("lua\\test.lua"));
        assert_eq!(Path::new(&cwd),d.join("bin"));
        fs::write(d.join("utils/youtube_ws.enabled"),"mode=disabled").unwrap();
        let (_,args,_) = parse_bat(&file,false).unwrap();
        assert!(!args.contains("--profile") && args.ends_with("--udp=12"));
        for name in ["winws.exe","winws2.exe"] {assert!(running_in(&[name.into()].into()));}
        assert!(!running_in(&["winws2-test.exe".into()].into()));
        fs::write(d.join("bin/winws.exe"),"test").unwrap();
        fs::remove_file(d.join("bin/winws2.exe")).unwrap();
        assert!(parse_bat(&file,false).unwrap_err().contains("winws2.exe"));
    }

    #[test]
    #[cfg(windows)]
    #[ignore = "Requires a local Windows distribution; validates commands without packet interception"]
    fn local_profiles() {
        use std::os::windows::process::CommandExt;
        let dir = std::env::var("ARCADIA_ZAPRET_TEST_DIR").unwrap();
        let files = list_strategies(&dir);
        assert!(!files.is_empty());
        for f in &files {
            for game in [false,true] {
                let (exe,args,cwd) = parse_bat(&join(&dir,f),game).unwrap();
                assert!(!args.contains('%'));
                assert!(args.contains("--lua-init") && args.contains("--filter-udp"));
                let launch = || std::process::Command::new(&exe).current_dir(&cwd)
                    .arg("--dry-run").raw_arg(&args).output().unwrap();
                let mut run = launch();
                for _ in 1..3 {
                    if run.status.code() != Some(0xc0000142u32 as i32) { break; }
                    println!("DLL initialization failed: retrying {f} game={game}");
                    std::thread::sleep(std::time::Duration::from_millis(700));
                    run = launch();
                }
                assert!(run.status.success(),"{f} game={game}: {} {} {}",run.status,String::from_utf8_lossy(&run.stdout),String::from_utf8_lossy(&run.stderr));
            }
        }
        println!("{} profiles x 2 modes passed",files.len());
    }

    #[test]
    #[cfg(windows)]
    fn strategies_and_bat() {
        let t = tempfile::tempdir().unwrap();
        let d = t.path();
        fs::create_dir_all(d.join("bin")).unwrap();
        fs::create_dir_all(d.join("lists")).unwrap();
        fs::write(d.join("bin").join("winws.exe"), "x").unwrap();
        fs::write(
            d.join("general (ALT).bat"),
            [
                "@echo off", "chcp 65001 > nul", "cd /d \"%~dp0\"", "call service.bat status_zapret", "echo:", "set \"BIN=%~dp0bin\\\"", "set \"LISTS=%~dp0lists\\\"", "",
                "start \"zapret: %~n0\" /min \"%BIN%winws.exe\" --wf-tcp=80,443,%GameFilter% --wf-udp=443,%GameFilter% ^",
                "--filter-udp=443 --hostlist=\"%LISTS%list-general-user.txt\" --dpi-desync=fake ^", "--new --filter-tcp=443 --dpi-desync=multisplit",
            ]
            .join("\r\n"),
        )
        .unwrap();
        fs::write(d.join("general.bat"), "start \"\" /min \"%~dp0bin\\winws.exe\" --wf-tcp=443").unwrap();
        fs::write(d.join("service.bat"), "tasklist | find \"winws.exe\"").unwrap();
        fs::write(d.join("readme.bat"), "echo hi").unwrap();
        let ds = d.to_string_lossy().to_string();
        assert_eq!(list_strategies(&ds), vec!["general.bat", "general (ALT).bat"]);
        let (exe, args, _) = parse_bat(&join(&ds, "general (ALT).bat"), true).unwrap();
        assert!(exe.ends_with("winws.exe") && exists(&exe));
        assert!(args.starts_with("--wf-tcp=80,443,1024-65535 --wf-udp=443,1024-65535"), "{}", args);
        assert!(args.contains("list-general-user.txt\""));
        assert!(args.ends_with("--new --filter-tcp=443 --dpi-desync=multisplit"));
        assert!(!args.contains('%'));
        assert!(parse_bat(&join(&ds, "general (ALT).bat"), false).unwrap().1.starts_with("--wf-tcp=80,443,12 "));
    }
}
