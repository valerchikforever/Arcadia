//! Discover GUI clients without executing any candidate or traversing user documents.
use serde_json::{json, Value};
use std::{
    path::{Path, PathBuf},
    sync::Mutex,
};
static FOUND: Mutex<Vec<Value>> = Mutex::new(Vec::new());

pub fn list() -> Value {
    Value::Array(FOUND.lock().unwrap().clone())
}

fn add(found: &mut Vec<Value>, name: &str, path: &Path) {
    if !path.is_absolute() || !path.is_file() || found.iter().any(|c| c["name"] == name) {
        return;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if !path
            .metadata()
            .is_ok_and(|m| m.permissions().mode() & 0o111 != 0)
        {
            return;
        }
    }
    found.push(json!({"id":format!("found-{name}"),"name":name,"path":path,"detected":true}));
}

#[cfg(windows)]
fn discover(found: &mut Vec<Value>) {
    let ids = crate::util::winsys::run_ps("Get-StartApps | ForEach-Object { $_.AppID }")
        .unwrap_or_default();
    for (id, name, package) in [
        ("found-ms-codex", "Codex / ChatGPT", "OpenAI.Codex_2p2nqsd0c76g0!App"),
        ("found-ms-claude", "Claude", "Claude_pzs8sxrjxfjjc!Claude"),
        (
            "found-ms-chatgpt",
            "ChatGPT",
            "OpenAI.ChatGPT-Desktop_2p2nqsd0c76g0!ChatGPT",
        ),
    ] {
        if ids
            .lines()
            .any(|line| line.trim().eq_ignore_ascii_case(package))
        {
            found.push(json!({"id":id,"name":name,"detected":true}));
        }
    }
    let mut dirs = Vec::new();
    for var in [
        "LOCALAPPDATA",
        "ProgramFiles",
        "ProgramFiles(x86)",
        "APPDATA",
    ] {
        if let Some(base) = std::env::var_os(var) {
            let base = PathBuf::from(base);
            dirs.push(base.join("Programs"));
            dirs.push(base);
        }
    }
    for dir in dirs {
        for (name, file) in [
            ("ChatGPT", r"ChatGPT\ChatGPT.exe"),
            ("Codex", r"Codex\Codex.exe"),
            ("Claude", r"AnthropicClaude\Claude.exe"),
            ("Claude", r"Claude\Claude.exe"),
            ("Cursor", r"cursor\Cursor.exe"),
            ("LM Studio", r"LM Studio\LM Studio.exe"),
            ("Windsurf", r"Windsurf\Windsurf.exe"),
            ("Jan", r"Jan\Jan.exe"),
            ("Perplexity", r"Perplexity\Perplexity.exe"),
            ("Ollama", r"Ollama\ollama app.exe"),
            ("Cherry Studio", r"Cherry Studio\Cherry Studio.exe"),
        ] {
            add(found, name, &dir.join(file));
        }
    }
    for base in ["APPDATA", "ProgramData"]
        .iter()
        .filter_map(std::env::var_os)
    {
        let start = PathBuf::from(base).join(r"Microsoft\Windows\Start Menu\Programs");
        for name in [
            "Codex",
            "Claude",
            "ChatGPT",
            "Cursor",
            "LM Studio",
            "Windsurf",
            "Jan",
            "Perplexity",
            "Cherry Studio",
        ] {
            let shortcut = format!("{name}.lnk");
            add(found, name, &start.join(&shortcut));
            add(found, name, &start.join(name).join(&shortcut));
        }
    }
}

#[cfg(not(windows))]
fn discover(found: &mut Vec<Value>) {
    let mut dirs: Vec<PathBuf> = ["/usr/bin", "/usr/local/bin", "/opt", "/snap/bin"]
        .map(PathBuf::from)
        .into();
    if let Some(home) = std::env::var_os("HOME") {
        let home = PathBuf::from(home);
        dirs.extend([home.join(".local/bin"), home.join("Applications")]);
    }
    for dir in dirs {
        for (name, file) in [
            ("Cursor", "cursor"),
            ("Windsurf", "windsurf"),
            ("LM Studio", "lm-studio"),
            ("Jan", "jan"),
            ("Claude", "claude-desktop"),
            ("ChatGPT", "chatgpt-desktop"),
            ("Codex", "codex-desktop"),
            ("Cherry Studio", "cherry-studio"),
        ] {
            add(found, name, &dir.join(file));
            add(found, name, &dir.join(file).join(file));
            if dir.ends_with("Applications") {
                for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
                    let f = entry.file_name().to_string_lossy().to_lowercase();
                    if f.ends_with(".appimage")
                        && [name, file].iter().any(|n| {
                            f.replace(' ', "-")
                                .starts_with(&n.to_lowercase().replace(' ', "-"))
                        })
                    {
                        add(found, name, &entry.path());
                    }
                }
            }
        }
    }
}

pub fn refresh() {
    let mut found = Vec::new();
    discover(&mut found);
    *FOUND.lock().unwrap() = found;
    crate::app::app().push();
}

#[test]
fn only_existing_and_unique() {
    let mut result = Vec::new();
    add(&mut result, "missing", Path::new("missing.exe"));
    let exe = std::env::current_exe().unwrap();
    add(&mut result, "Demo", &exe);
    add(&mut result, "Demo", &exe);
    assert_eq!(result.len(), 1);
    assert_eq!(result[0]["path"], json!(exe));
}
#[test]
fn local_discovery() {
    let mut result = Vec::new();
    discover(&mut result);
    for item in result {
        println!("Detected {}", item["name"]);
        assert_eq!(item["detected"], true);
    }
}
