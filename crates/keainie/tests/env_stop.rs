//! ADR 0320：停环境只找这一个家。替身记参数和家，不开窗口，不接触真实的进程和废纸篓。
use keainie_core::{env::CONFIG_FILE, EnvConfig, Home};
use serde_json::{json, Value};
use std::fs;
use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::PathBuf;
use std::process::{Command, Output};

struct Fixture {
    root: PathBuf,
    home: Home,
    dir: PathBuf,
    prefix: PathBuf,
}

impl Fixture {
    fn new(tag: &str) -> Self {
        let root = std::env::temp_dir().join(format!("keainie-stop-{tag}-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let home = Home::at(root.join("管理 目录"));
        let rt = home.runtimes().join("own");
        fs::create_dir_all(rt.join("bin")).unwrap();
        fs::create_dir_all(rt.join("lib/wine/x86_64-windows")).unwrap();
        fs::write(rt.join("lib/wine/x86_64-windows/ntdll.dll"), b"MZ").unwrap();
        fs::write(
            rt.join("keainie-runtime.json"),
            r#"{"id":"own","kind":"base","version":"1","source":"t","sha256":"0","entry":"bin/keainie-base"}"#,
        )
        .unwrap();
        let base = rt.join("bin/keainie-base");
        fs::write(
            &base,
            r#"#!/bin/sh
printf '%s\n' "$KEAINIE_BASE_HOME" "$@" >> "$HOME/calls"
case "$REPLY_KIND" in
  refused|silent) printf '%s\t7\t编辑 器.exe\n' "$REPLY_KIND"; exit 2 ;;
  failed) exit 1 ;;
esac
"#,
        )
        .unwrap();
        fs::set_permissions(&base, fs::Permissions::from_mode(0o700)).unwrap();
        for name in ["demo", "other"] {
            let dir = home.env_dir(name).unwrap();
            EnvConfig::new(name, "own").unwrap().save(&dir).unwrap();
            let prefix = EnvConfig::prefix_dir(&dir);
            fs::create_dir_all(prefix.join("drive_c")).unwrap();
            fs::write(prefix.join("drive_c/存档"), name).unwrap();
        }
        let dir = home.env_dir("demo").unwrap();
        let prefix = EnvConfig::prefix_dir(&dir);
        Self { root, home, dir, prefix }
    }

    fn run(&self, args: &[&str], reply: &str, lang: &str) -> Output {
        Command::new(env!("CARGO_BIN_EXE_keainie"))
            .args(args)
            .env_clear()
            .env("HOME", &self.root)
            .env("TMPDIR", &self.root)
            .env("KEAINIE_HOME", self.home.root())
            .env("KEAINIE_LANGUAGE", lang)
            .env("KEAINIE_BASE_HEADLESS", "1")
            .env("KEAINIE_BASE_ONE_DISPLAY", "1")
            .env("PATH", "/usr/bin:/bin")
            .env("REPLY_KIND", reply)
            .output()
            .unwrap()
    }

    fn stop(&self, reply: &str, code: i32) -> Value {
        let out = self.run(&["env", "stop", "demo", "--json"], reply, "zh-Hans");
        assert_eq!(out.status.code(), Some(code), "{out:?}");
        serde_json::from_slice(&out.stdout).unwrap()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[test]
fn stops_only_the_named_environment_and_keeps_it() {
    let f = Fixture::new("one");
    let cfg = fs::read(f.dir.join(CONFIG_FILE)).unwrap();
    let launcher = f.root.join("Applications/Keainie/demo.app");
    fs::create_dir_all(&launcher).unwrap();
    fs::write(launcher.join("记号"), "保留").unwrap();
    for _ in 0..2 {
        assert_eq!(f.stop("", 0), json!({"name":"demo","state":"stopped"}));
    }
    assert_eq!(
        fs::read_to_string(f.root.join("calls")).unwrap(),
        format!("{}\n--stop\n", f.prefix.display()).repeat(2)
    );
    assert_eq!(fs::read_to_string(launcher.join("记号")).unwrap(), "保留");
    assert_eq!(fs::read(f.dir.join(CONFIG_FILE)).unwrap(), cfg);
    for name in ["demo", "other"] {
        let prefix = EnvConfig::prefix_dir(&f.home.env_dir(name).unwrap());
        assert_eq!(fs::read_to_string(prefix.join("drive_c/存档")).unwrap(), name);
    }
}

#[test]
fn refusal_and_silence_are_distinct_from_runtime_failure() {
    let f = Fixture::new("busy");
    for why in ["refused", "silent"] {
        assert_eq!(f.stop(why, 3), json!({"name":"demo","state":"still-open","reason":why,"programs":["编辑 器.exe"]}));
        let out = f.run(&["env", "stop", "demo"], why, "zh-Hans");
        let error = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(3));
        assert!(out.stdout.is_empty() && error.contains("编辑 器.exe"));
        assert!(!error.contains("--force") && !error.contains('删'));
    }
    let failed = f.run(&["env", "stop", "demo", "--json"], "failed", "en");
    assert_eq!(failed.status.code(), Some(1));
    assert!(failed.stdout.is_empty());
    assert_eq!(fs::read_to_string(f.prefix.join("drive_c/存档")).unwrap(), "demo");
    assert_eq!(f.stop("", 0)["state"], "stopped");
}

#[test]
fn never_contacts_an_absent_wrong_or_redirected_environment() {
    let f = Fixture::new("wrong");
    let run = |args: &[&str]| f.run(args, "", "en");
    let absent = run(&["env", "stop", "missing", "--json"]);
    assert!(absent.status.success());
    assert_eq!(serde_json::from_slice::<Value>(&absent.stdout).unwrap(), json!({"name":"missing","state":"absent"}));
    assert!(!f.home.env_dir("missing").unwrap().exists());
    for option in ["--launchers", "--force", "--dry-run", "--events", "--", "other"] {
        assert!(!run(&["env", "stop", "demo", option]).status.success());
    }
    let args = &["env", "stop", "demo"];
    assert!(!run(&["env", "stop", "../demo"]).status.success());
    EnvConfig::new("other", "own").unwrap().save(&f.dir).unwrap();
    assert!(!run(args).status.success());
    EnvConfig::new("demo", "gone").unwrap().save(&f.dir).unwrap();
    assert!(!run(args).status.success());
    EnvConfig::new("demo", "own").unwrap().save(&f.dir).unwrap();
    for path in [f.dir.join(CONFIG_FILE), f.prefix.clone(), f.dir.clone()] {
        let saved = f.root.join("原件");
        fs::rename(&path, &saved).unwrap();
        symlink(&saved, &path).unwrap();
        assert!(!run(args).status.success());
        fs::remove_file(&path).unwrap();
        fs::rename(saved, &path).unwrap();
    }
    assert!(!f.root.join("calls").exists());
}

#[test]
fn stop_translates_human_messages_only() {
    let f = Fixture::new("language");
    let args = ["env", "stop", "demo"];
    for (lang, expected) in [
        ("zh-TW", "已停止環境"),
        ("zh_HK", "已停止環境"),
        ("zh-MO", "已停止環境"),
        ("zh-Hans-TW", "环境 demo 已停止"),
        ("ja-JP", "停止しました"),
        ("en", "stopped"),
        ("ar", "\u{2068}demo\u{2069}"),
    ] {
        let out = f.run(&args, "", lang);
        assert!(out.status.success() && String::from_utf8_lossy(&out.stdout).contains(expected), "{lang} {out:?}");
        let out = f.run(&["--json", "env", "stop", "demo"], "silent", lang);
        assert_eq!(out.status.code(), Some(3));
        assert_eq!(
            serde_json::from_slice::<Value>(&out.stdout).unwrap(),
            json!({"name":"demo","state":"still-open","reason":"silent","programs":["编辑 器.exe"]})
        );
    }
    let help = f.run(&["help"], "", "fr-CA");
    assert!(String::from_utf8_lossy(&help.stdout).contains("keainie env stop <nom> [--json]"));
    let languages = f.home.root().join("languages");
    fs::create_dir(&languages).unwrap();
    fs::write(languages.join("fr-CA.strings"), r#""cli.stop.stopped" = "OK %@";"#).unwrap();
    let custom = f.run(&args, "", "fr-CA");
    assert_eq!(custom.stdout, b"OK demo\n");
    let refused = f.run(&args, "refused", "fr-CA");
    assert!(String::from_utf8_lossy(&refused.stderr).contains("refuse de quitter"));
}
