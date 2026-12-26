use std::{fs, process::Command};

#[test]
fn opt_in_is_accepted_in_preview_without_creating_an_app() {
    let root = std::env::temp_dir().join(format!("keainie-launcher-preview-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let msi = root.join("Fixture.msi");
    fs::write(&msi, keainie_core::msi::smallest()).unwrap();
    let home = keainie_core::Home::at(root.join("home"));
    let rt = home.runtimes().join(keainie_wine::pins::DEFAULT);
    fs::create_dir_all(&rt).unwrap();
    fs::write(rt.join(keainie_core::runtime::MANIFEST_FILE), []).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_keainie"))
        .arg("open")
        .arg(msi)
        .args(["--create-launcher", "--dry-run", "--json"])
        .env_clear()
        .env("HOME", &root)
        .env("TMPDIR", &root)
        .env("KEAINIE_HOME", home.root())
        .env("PATH", "/usr/bin:/bin")
        .output()
        .unwrap();
    let created_app = root.join("Applications").exists();
    fs::remove_dir_all(root).unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let plan: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(plan["kind"], "msi");
    assert!(!created_app);
}

/// 没下完的、下成了网页的安装包：不建环境、不下载运行时，用人话说
#[test]
fn broken_installers_are_explained() {
    let root = std::env::temp_dir().join(format!("keainie-broken-installers-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    // 一个 x86_64 的窗口程序，一节，内容 512 字节
    let mut exe = vec![0u8; 1024];
    for (at, bytes) in [
        (0, &b"MZ"[..]),
        (0x3c, &[0x80]),
        (0x80, b"PE\0\0"),
        (0x84, &[0x64, 0x86, 1, 0]),
        (0x94, &[240, 0]),
        (0x98, &[0x0b, 2]),
        (0x98 + 68, &[2]),
        (0x98 + 240 + 8, &[0, 2, 0, 0, 0, 0x10, 0, 0, 0, 2, 0, 0, 0, 2, 0, 0]),
    ] {
        exe[at..at + bytes.len()].copy_from_slice(bytes);
    }
    let msi = keainie_core::msi::smallest();
    for (name, bytes, said) in [
        ("whole.exe", &exe[..], None),
        ("cut.exe", &exe[..1023], Some("不完整")),
        ("whole.msi", &msi[..], None),
        ("cut.msi", &msi[..700], Some("不完整")),
        ("page.msi", b"<!DOCTYPE html><html></html>", Some("不是 Windows 安装包")),
    ] {
        let file = root.join(name);
        fs::write(&file, bytes).unwrap();
        let out = Command::new(env!("CARGO_BIN_EXE_keainie"))
            .args(["open", file.to_str().unwrap(), "--dry-run", "--json"])
            .env_clear()
            .env("HOME", &root)
            .env("TMPDIR", &root)
            .env("KEAINIE_HOME", root.join("home"))
            .env("KEAINIE_LANGUAGE", "zh-Hans")
            .output()
            .unwrap();
        let error = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.success(), said.is_none(), "{name}: {error}");
        assert!(said.is_none_or(|said| error.contains(said)), "{name}: {error}");
    }
    assert!(!root.join("home/envs").exists());
    fs::remove_dir_all(root).unwrap();
}
