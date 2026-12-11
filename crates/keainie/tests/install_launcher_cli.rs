use std::{fs, process::Command};

#[test]
fn opt_in_is_accepted_in_preview_without_creating_an_app() {
    let root = std::env::temp_dir().join(format!("keainie-launcher-preview-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let msi = root.join("Fixture.msi");
    fs::write(&msi, []).unwrap();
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
