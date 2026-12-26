use std::process::Command;

#[test]
fn delete_rejects_undocumented_options_even_for_an_absent_env() {
    let scratch = std::env::temp_dir().join(format!("keainie-cli-absent-{}", std::process::id()));
    std::fs::create_dir(&scratch).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_keainie"))
        .args(["env", "delete", "absent", "--dry-run", "--json"])
        .env("KEAINIE_HOME", scratch.join("kh"))
        .env("HOME", &scratch)
        .output()
        .unwrap();
    std::fs::remove_dir_all(scratch).unwrap();
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("--dry-run"));
}

#[test]
fn documented_flags_reach_their_commands() {
    use keainie_core::{EnvConfig, Home};
    use std::fs;

    let root = std::env::temp_dir().join(format!("keainie-cli-flags-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let home = Home::at(root.join("kh"));
    let env = home.env_dir("demo").unwrap();
    fs::create_dir_all(&env).unwrap();
    EnvConfig::new("demo", "fixture").unwrap().save(&env).unwrap();
    let registry = root.join("demo.reg");
    fs::write(&registry, b"REGEDIT4\n[HKCU\\Example]\n@=\"Demo\"\n").unwrap();
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_keainie"))
            .args(args)
            .env_clear()
            .env("HOME", &root)
            .env("TMPDIR", &root)
            .env("KEAINIE_HOME", home.root())
            .env("PATH", "/usr/bin:/bin")
            // 下面按中文原文查报错：不随这台机器的系统语言变
            .env("KEAINIE_LANGUAGE", "zh-Hans")
            .output()
            .unwrap()
    };

    let preview = run(&[
        "--events",
        "open",
        registry.to_str().unwrap(),
        "--env",
        "demo",
        "--dry-run",
        "--no-launch",
        "--yes",
        "--expect-sha256",
        &"0".repeat(64),
        "--json",
    ]);
    assert!(preview.status.success(), "{}", String::from_utf8_lossy(&preview.stderr));
    let json: serde_json::Value = serde_json::from_slice(&preview.stdout).unwrap();
    assert_eq!(json["env"], "demo");
    assert_eq!(json["registry"]["values"], 1);

    for (args, error) in [
        (&["diagnose", "--out", "a", "--out", "b"][..], "--out 只能指定一次"),
        (&["launcher", "create", "missing", "tool", "--name", "有 空格"], "没有环境 missing"),
        (&["steam", "sync", "missing", "--dry-run", "--json"], "没有环境 missing"),
        (&["env", "set", "demo", "--dpi", "96", "--dpi", "192"], "--dpi 只能指定一次"),
        (&["doctor", "--events"], "只有 run、open"),
        (&["env", "list", "--", "arg"], "只有 run"),
        (&["open", "a.reg", "--expect-sha256", "no"], "64 位十六进制"),
    ] {
        let out = run(args);
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(!out.status.success() && err.contains(error), "{args:?}: {err}");
    }
    assert!(run(&["env", "delete", "absent", "--force", "--json"]).status.success());
    let keyboard = run(&["env", "set", "demo", "--option-alt", "on", "--command-ctrl", "on", "--json"]);
    assert!(keyboard.status.success(), "{}", String::from_utf8_lossy(&keyboard.stderr));
    let saved = EnvConfig::load(&env).unwrap();
    assert!(saved.option_alt && saved.command_ctrl);

    let folder = root.join("共享 文件夹");
    fs::create_dir(&folder).unwrap();
    let devices = EnvConfig::prefix_dir(&env).join("dosdevices");
    fs::create_dir_all(&devices).unwrap();
    let folder = folder.to_str().unwrap();
    for (drive, expected) in [(None, "G:"), (Some("s:"), "S:")] {
        let mut args = vec!["env", "share", "demo", folder, "--json"];
        args.extend(drive);
        let shared = run(&args);
        assert!(shared.status.success(), "{}", String::from_utf8_lossy(&shared.stderr));
        assert_eq!(serde_json::from_slice::<serde_json::Value>(&shared.stdout).unwrap()["drive"], expected);
        let before = run(&["env", "unshare", "demo", expected, "--dry-run"]);
        assert!(!before.status.success());
        assert!(String::from_utf8_lossy(&before.stderr).contains("--dry-run"));
        assert!(devices.join(expected.to_ascii_lowercase()).is_dir());
        let removed = run(&["env", "unshare", "demo", expected, "--json"]);
        assert!(removed.status.success(), "{}", String::from_utf8_lossy(&removed.stderr));
    }
    for args in [
        &["env", "share", "demo", folder, "--force"][..],
        &["env", "share", "demo", folder, "g", "h"],
        &["env", "unshare", "demo"],
    ] {
        assert!(!run(args).status.success(), "{args:?}");
    }
    // 用没有运行时的合成环境确认有效参数被接受并进入运行时选择；不启动 Wine。
    let out = run(&["env", "set", "demo", "--runtime", "fixture", "--force", "--json"]);
    assert!(String::from_utf8_lossy(&out.stderr).contains("没有能用的运行时"));
    fs::remove_dir_all(root).unwrap();
}

/// 有程序不走的，不管是用户点了「取消」还是不理人：环境不动，退出码 3，App 照它问用户要不要强行结束
#[test]
fn deleting_an_environment_that_will_not_close_can_be_forced() {
    use keainie_core::{EnvConfig, Home};
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    let root = std::env::temp_dir().join(format!("keainie-cli-stays-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let home = Home::at(root.join("kh"));
    let runtime = home.root().join("runtimes/own");
    fs::create_dir_all(runtime.join("bin")).unwrap();
    fs::create_dir_all(runtime.join("lib/wine/x86_64-windows")).unwrap();
    fs::write(runtime.join("lib/wine/x86_64-windows/ntdll.dll"), b"MZ").unwrap();
    let about = r#"{"id":"own","kind":"base","version":"1","source":"t","sha256":"0","entry":"bin/keainie-base"}"#;
    fs::write(runtime.join("keainie-runtime.json"), about).unwrap();
    let base = runtime.join("bin/keainie-base");
    let env = home.env_dir("demo").unwrap();
    EnvConfig::new("demo", "own").unwrap().save(&env).unwrap();
    fs::create_dir_all(EnvConfig::prefix_dir(&env)).unwrap();
    for (why, code) in [("refused", 3), ("silent", 3), ("", 1)] {
        // 答 1 的是没停成，说不出是谁：强行也没有用
        let answer =
            if why.is_empty() { "exit 1".into() } else { format!("printf '{why}\\t7\\t记事本\\n'; exit 2") };
        fs::write(&base, format!("#!/bin/sh\n[ \"$1\" = --stop ] || exit 0\n{answer}\n")).unwrap();
        fs::set_permissions(&base, fs::Permissions::from_mode(0o700)).unwrap();
        let out = Command::new(env!("CARGO_BIN_EXE_keainie"))
            .args(["env", "delete", "demo"])
            .env_clear()
            .env("HOME", &root)
            .env("TMPDIR", &root)
            .env("KEAINIE_HOME", home.root())
            .env("PATH", "/usr/bin:/bin")
            .env("KEAINIE_LANGUAGE", "zh-Hans")
            .output()
            .unwrap();
        let (said, hint) = (String::from_utf8_lossy(&out.stderr), String::from_utf8_lossy(&out.stdout));
        assert_eq!(out.status.code(), Some(code), "{why}：{said}");
        assert_eq!((said.contains("「记事本」"), hint.contains("--force")), (code == 3, code == 3), "{said}{hint}");
        assert!(env.is_dir(), "{why}");
    }
    fs::remove_dir_all(root).unwrap();
}
