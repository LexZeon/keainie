//! ADR 0395：从真的 CLI 读事件。假运行时只答退出码，测试家里的清单、日志都随目录一起收走。
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::{Command, Output};

use keainie_core::{EnvConfig, Home};
use serde_json::{json, Value};

struct Fixture(PathBuf);

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

impl Fixture {
    fn new(label: &str) -> Self {
        let root = std::env::temp_dir().join(format!("keainie-recovery-{label}-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        Self(root)
    }

    fn home(&self) -> Home {
        Home::at(self.0.join("私有目录"))
    }

    fn call(&self, args: &[&str], lang: &str) -> Output {
        Command::new(env!("CARGO_BIN_EXE_keainie"))
            .args(args)
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("TMPDIR", &self.0)
            .env("HOME", &self.0)
            .env("KEAINIE_HOME", self.home().root())
            .env("KEAINIE_LANGUAGE", lang)
            .env("KEAINIE_BASE_HEADLESS", "1")
            .env("KEAINIE_BASE_ONE_DISPLAY", "1")
            .output()
            .unwrap()
    }
}

fn event(out: &Output) -> Value {
    assert_eq!(out.status.code(), Some(1), "{}", String::from_utf8_lossy(&out.stderr));
    let text = String::from_utf8_lossy(&out.stdout);
    let parsed: Vec<Value> = text
        .lines()
        .filter_map(|s| serde_json::from_str(s).ok())
        .filter(|v: &Value| v["event"] == "recovery")
        .collect();
    assert_eq!(parsed.len(), 1, "{text}");
    parsed[0].clone()
}

fn fake_base(home: &Home) {
    let runtime = home.runtimes().join("own");
    fs::create_dir_all(runtime.join("bin")).unwrap();
    fs::create_dir_all(runtime.join("lib/wine/x86_64-windows")).unwrap();
    fs::write(runtime.join("lib/wine/x86_64-windows/ntdll.dll"), b"MZ").unwrap();
    fs::write(
        runtime.join("keainie-runtime.json"),
        r#"{"id":"own","kind":"base","version":"1","source":"t","sha256":"0","entry":"bin/keainie-base"}"#,
    )
    .unwrap();
    let base = runtime.join("bin/keainie-base");
    fs::write(&base, "#!/bin/sh\n[ \"$1\" = --ntdll-start ] || exit 0\necho /Users/private/secret\nexit 78\n").unwrap();
    fs::set_permissions(&base, fs::Permissions::from_mode(0o700)).unwrap();
}

#[test]
fn only_incomplete_bases_offer_an_addons_retry() {
    let f = Fixture::new("addons");
    let home = f.home();
    fake_base(&home);
    let missing = || {
        let o = f.call(&["runtime", "list", "--json"], "en");
        assert!(o.status.success());
        serde_json::from_slice::<Value>(&o.stdout).unwrap()["incomplete_addons"].clone()
    };
    assert_eq!(missing(), json!(["own"]));
    let text = f.call(&["runtime", "list"], "en");
    assert!(String::from_utf8_lossy(&text.stdout).contains("Download missing components  keainie runtime addons own"));
    let share = home.runtimes().join("own/share/wine");
    let words = keainie_wine::Words::default();
    for part in keainie_wine::addons::missing(&home, "own", None, &words).unwrap() {
        fs::create_dir_all(share.join(part.sub).join(part.name)).unwrap();
    }
    assert_eq!(missing(), json!([]));
}

#[test]
fn run_preserves_the_actual_status_and_only_copies_fixed_fields() {
    let f = Fixture::new("run");
    let home = f.home();
    fake_base(&home);
    let dir = home.env_dir("private-env").unwrap();
    fs::create_dir_all(EnvConfig::prefix_dir(&dir).join("drive_c")).unwrap();
    let args = ["run", "--events", "private-env", "demo.exe"];
    EnvConfig::new("private-env", "none").unwrap().save(&dir).unwrap();
    assert_eq!(event(&f.call(&args, "en"))["kind"], "component");
    EnvConfig::new("private-env", "own").unwrap().save(&dir).unwrap();
    let out = f.call(&args, "ja-JP");
    let launched = String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .find(|item| item["event"] == "launched")
        .unwrap();
    assert_eq!(launched["runtime_kind"], "base");
    assert_eq!(event(&out), json!({"event":"recovery","kind":"exit","code":78}));
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("診断情報"), "{err}");
    let expected = format!("Keainie {} {} exit=78", env!("CARGO_PKG_VERSION"), std::env::consts::ARCH);
    assert_eq!(err.lines().last(), Some(expected.as_str()));
    fs::write(dir.join(keainie_core::env::CONFIG_FILE), "{").unwrap();
    let broken = f.call(&args, "zh-Hans");
    assert_eq!(event(&broken)["kind"], "environment");
    let err = String::from_utf8_lossy(&broken.stderr);
    assert!(err.contains("格式不对") && !err.contains("没有环境"), "{err}");
}

#[test]
fn missing_catalog_is_empty_broken_catalog_is_not() {
    let f = Fixture::new("catalog");
    let args = ["launcher", "list", "--json"];
    let empty = f.call(&args, "en");
    assert!(empty.status.success());
    assert_eq!(serde_json::from_slice::<Value>(&empty.stdout).unwrap(), json!([]));
    fs::write(f.0.join("Applications"), "blocked").unwrap();
    let bad = f.call(&args, "en");
    assert!(!bad.status.success() && bad.stdout.is_empty());
    assert!(String::from_utf8_lossy(&bad.stderr).contains("Reload"));
    let update = f.call(&["launcher", "update"], "fr");
    assert!(!update.status.success());
    assert!(String::from_utf8_lossy(&update.stderr).contains("Relancez keainie launcher update"));
}

#[test]
fn missing_file_keeps_the_original_detail_and_offers_another_file() {
    let f = Fixture::new("file");
    let path = f.0.join("absent.exe");
    let path = path.to_str().unwrap();
    for args in [vec!["open", path, "--dry-run"], vec!["inspect", path]] {
        let out = f.call(&args, "en");
        assert!(!out.status.success());
        let text = String::from_utf8_lossy(&out.stderr);
        assert!(text.contains("absent.exe") && text.contains("Choose another file"), "{text}");
    }
}

#[test]
fn unsupported_architecture_is_explained_without_changing_json() {
    let f = Fixture::new("arch");
    // 和 post_install::tests::gui_pe 一样只写最小的头，机器类型换成 ARM64。
    let mut bytes = vec![0u8; 512];
    bytes[..2].copy_from_slice(b"MZ");
    bytes[0x3c] = 0x80;
    bytes[0x80..0x86].copy_from_slice(b"PE\0\0\x64\xaa");
    bytes[0x94] = 240;
    bytes[0x98..0x9a].copy_from_slice(&0x20bu16.to_le_bytes());
    bytes[0x98 + 68] = 2;
    let file = f.0.join("arm.exe");
    fs::write(&file, bytes).unwrap();
    let path = file.to_str().unwrap();
    let preview = f.call(&["open", path, "--dry-run", "--json"], "fr");
    assert!(!preview.status.success() && preview.stdout.is_empty());
    let why = String::from_utf8_lossy(&preview.stderr);
    assert!(why.contains("Choisissez") && why.contains("x64"), "{why}");
    let app = f.call(&["open", path, "--dry-run", "--json", "--events"], "fr");
    assert!(app.stdout.is_empty());
    let err = String::from_utf8_lossy(&app.stderr);
    let last: Value = serde_json::from_str(err.lines().last().unwrap()).unwrap();
    assert_eq!(last, json!({"event":"recovery", "kind":"arch"}));
    let events = f.call(&["open", path, "--dry-run", "--events"], "zh-Hans");
    assert_eq!(event(&events)["kind"], "arch");
    assert!(!f.home().envs().exists());
}
