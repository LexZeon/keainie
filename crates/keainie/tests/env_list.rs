use std::fs;
use std::process::{Command, Output};

use keainie_core::{EnvConfig, Home};
use serde_json::Value;

#[test]
fn env_list_distinguishes_missing_unreadable_and_partially_readable_catalogs() {
    let root = std::env::temp_dir().join(format!("keainie-env-list-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let home = Home::at(root.join("data"));
    let call = |args: &[&str]| -> Output {
        let out = Command::new(env!("CARGO_BIN_EXE_keainie"))
            .env_clear()
            .env("HOME", &root)
            .env("TMPDIR", &root)
            .env("KEAINIE_HOME", home.root())
            // 下面按中文原文查「还没有环境」没出现：不随这台机器的系统语言变
            .env("KEAINIE_LANGUAGE", "zh-Hans")
            .args(["env", "list"])
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        out
    };
    let json = || serde_json::from_slice::<Value>(&call(&["--json"]).stdout).unwrap();
    let empty = json();
    assert_eq!(empty["envs"].as_array().unwrap().len(), 0);
    assert_eq!(empty["problems"].as_array().unwrap().len(), 0);

    fs::create_dir(home.root()).unwrap();
    fs::write(home.envs(), b"fixture").unwrap();
    let blocked = json();
    assert_eq!(blocked["envs"].as_array().unwrap().len(), 0);
    let problems = blocked["problems"].as_array().unwrap();
    assert_eq!(problems.len(), 1);
    assert!(problems[0].as_str().unwrap().contains("envs"));
    let human = String::from_utf8(call(&[]).stdout).unwrap();
    assert!(human.contains("envs") && !human.contains("还没有环境"));

    fs::remove_file(home.envs()).unwrap();
    let valid = home.env_dir("valid").unwrap();
    EnvConfig::new("valid", "rt").unwrap().save(&valid).unwrap();
    let bad = home.env_dir("broken").unwrap();
    fs::create_dir(&bad).unwrap();
    fs::write(bad.join(keainie_core::env::CONFIG_FILE), b"?").unwrap();
    fs::write(home.envs().join("readme.txt"), b"fixture").unwrap();
    fs::create_dir(home.envs().join("empty")).unwrap();
    let partial = json();
    assert_eq!(partial["envs"].as_array().unwrap().len(), 1);
    assert_eq!(partial["envs"][0]["name"], "valid");
    assert_eq!(partial["problems"].as_array().unwrap().len(), 1);
    assert!(partial["problems"][0].as_str().unwrap().contains("broken"));
    fs::remove_dir_all(root).unwrap();
}
