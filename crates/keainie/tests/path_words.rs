//! ADR 0213 第二十一轮：目录布局出错（paths.rs）照用户的语言说，中文和以前一字不差。
//! 这几个函数到处都在用，出错带类型，命令行打印时照语言说：从几条不同的命令进去都要对。
use std::fs;
use std::process::Command;

#[test]
fn path_errors_follow_the_language() {
    let root = std::env::temp_dir().join(format!("keainie-path-words-cli-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join("data/envs")).unwrap();
    // envs 下面一个链接：建在链接里的环境逐段检查时被拦下
    fs::create_dir_all(root.join("elsewhere")).unwrap();
    std::os::unix::fs::symlink(root.join("elsewhere"), root.join("data/envs/linked")).unwrap();
    let said = |language: &str, keainie_home: &str, args: &[&str]| {
        let o = Command::new(env!("CARGO_BIN_EXE_keainie"))
            .env_clear()
            .env("HOME", &root)
            .env("TMPDIR", &root)
            .env("KEAINIE_HOME", keainie_home)
            .env("KEAINIE_LANGUAGE", language)
            .args(args)
            .output()
            .unwrap();
        assert!(!o.status.success(), "{args:?} 应该出错");
        format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr))
    };
    let data = root.join("data");
    let data = data.to_str().unwrap();
    let link = root.join("data/envs/linked");
    for (language, name, empty, symlink) in [
        (
            "en",
            "Invalid name “a.b/c”. Use up to 64 ASCII letters",
            "KEAINIE_HOME is empty. Set it to the Keainie folder or unset it.",
            format!("{} is a symbolic link. Check the location of the managed folder.", link.display()),
        ),
        (
            "zh-Hans",
            "名字「a.b/c」不合法：只能用字母、数字、- _ .，不能以 . 或 - 开头，最长 64 个字符",
            "KEAINIE_HOME 为空，请指定 Keainie 的目录或取消这个设置",
            format!("{} 是符号链接，请先确认管理目录的位置", link.display()),
        ),
    ] {
        let wrong = said(language, data, &["env", "create", "a.b/c"]);
        assert!(wrong.contains(name), "{language}: {wrong}");
        let blank = said(language, "", &["env", "list"]);
        assert!(blank.contains(empty), "{language}: {blank}");
        let linked = said(language, data, &["env", "delete", "linked"]);
        assert!(linked.contains(&symlink), "{language}: {linked}");
        if language == "en" {
            for text in [&wrong, &blank, &linked] {
                assert!(!text.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c)), "英文里不该有中文：{text}");
            }
        }
    }
    fs::remove_dir_all(root).unwrap();
}
