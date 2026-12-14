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

#[test]
fn env_errors_follow_the_language() {
    // ADR 0213 第二十轮：环境配置出错的话照用户的语言说，中文和以前一字不差
    let root = std::env::temp_dir().join(format!("keainie-env-words-cli-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    let home = Home::at(root.join("data"));
    EnvConfig::new("game", "test").unwrap().save(&home.env_dir("game").unwrap()).unwrap();
    // 更新版本写的配置：env list 照语言说是谁写的
    let newer = home.env_dir("newer").unwrap();
    EnvConfig::new("newer", "test").unwrap().save(&newer).unwrap();
    let mut json: Value = serde_json::from_slice(&fs::read(newer.join("keainie.json")).unwrap()).unwrap();
    json["schema"] = Value::from(999);
    fs::write(newer.join("keainie.json"), serde_json::to_vec(&json).unwrap()).unwrap();
    let said = |language: &str, args: &[&str]| {
        let o = Command::new(env!("CARGO_BIN_EXE_keainie"))
            .env_clear()
            .env("HOME", &root)
            .env("TMPDIR", &root)
            .env("KEAINIE_HOME", home.root())
            .env("KEAINIE_LANGUAGE", language)
            .args(args)
            .output()
            .unwrap();
        format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr))
    };
    for (language, dpi, username, schema) in [
        (
            "en",
            "Enter a whole number for DPI. You entered abc",
            "The username \"a/b\" can’t be used. Use 1–20 characters",
            "A newer version of Keainie wrote",
        ),
        (
            "zh-Hans",
            "DPI 要是数字，不是 abc",
            "用户名 \"a/b\" 不能用：要 1～20 个字符",
            "是更新版本的 Keainie 写的（schema 999），请先升级 Keainie",
        ),
    ] {
        assert!(said(language, &["env", "set", "game", "--dpi", "abc"]).contains(dpi), "{language}");
        assert!(said(language, &["env", "create", "fresh", "--username", "a/b"]).contains(username), "{language}");
        assert!(said(language, &["env", "list"]).contains(schema), "{language}");
    }
    fs::remove_dir_all(root).unwrap();
}
