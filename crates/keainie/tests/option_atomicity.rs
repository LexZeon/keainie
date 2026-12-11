use keainie_core::{env::CONFIG_FILE, EnvConfig, Home};
use std::fs;
use std::process::Command;

#[test]
fn unknown_trailing_setting_preserves_the_saved_environment() {
    let root = std::env::temp_dir().join(format!("keainie-atomic-options-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let home = Home::at(root.join("kh"));
    let dir = home.env_dir("demo").unwrap();
    fs::create_dir_all(&dir).unwrap();
    EnvConfig::new("demo", "fixture").unwrap().save(&dir).unwrap();
    let config = dir.join(CONFIG_FILE);
    let before = fs::read(&config).unwrap();

    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_keainie"))
            .args(["env", "set", "demo"])
            .args(args)
            .env_clear()
            .env("HOME", &root)
            .env("TMPDIR", &root)
            .env("KEAINIE_HOME", home.root())
            .env("PATH", "/usr/bin:/bin")
            .output()
            .unwrap()
    };
    let invalid = run(&["--dpi", "120", "--option-alt", "on", "--future-setting", "on"]);
    let after = fs::read(&config).unwrap();
    let valid = run(&["--dpi", "120", "--option-alt", "on"]);
    let saved = EnvConfig::load(&dir).unwrap();
    fs::remove_dir_all(root).unwrap();

    assert!(!invalid.status.success(), "未实现的设置必须报错");
    assert_eq!(after, before, "未实现的设置不能让前面的参数写进配置");
    assert!(valid.status.success(), "{}", String::from_utf8_lossy(&valid.stderr));
    assert_eq!(saved.dpi, 120);
    assert!(saved.option_alt);
}
