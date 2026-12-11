use std::path::Path;
use std::process::{Command, Output};

use keainie_core::{EnvConfig, Home};
use serde_json::Value;

fn cli(mac_home: &Path, home: &Home, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_keainie"))
        .env_clear()
        .env("HOME", mac_home)
        .env("KEAINIE_HOME", home.root())
        .args(args)
        .arg("--json")
        .output()
        .unwrap()
}

#[test]
fn share_is_explicit_repeatable_and_reversible() {
    let root = std::env::temp_dir().join(format!("keainie-share-cli-{}", std::process::id()));
    let mac = root.join("mac");
    let home = Home::at(mac.join(".keainie"));
    let dir = home.env_dir("game").unwrap();
    EnvConfig::new("game", "test").unwrap().save(&dir).unwrap();
    let drives = dir.join("prefix/dosdevices");
    std::fs::create_dir_all(&drives).unwrap();
    let folder = mac.join("共享 文件夹");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("keep.txt"), b"keep").unwrap();
    assert_eq!(std::fs::read_dir(&drives).unwrap().count(), 0);
    let invoke = |a: &[&str]| cli(&mac, &home, a);
    let ok = |a: &[&str]| -> Value {
        let done = invoke(a);
        assert!(done.status.success(), "{}", String::from_utf8_lossy(&done.stderr));
        serde_json::from_slice(&done.stdout).unwrap()
    };
    let path = folder.to_str().unwrap();
    assert_eq!(ok(&["env", "share", "game", path, "s:"])["drive"], "S:");
    assert_eq!(drives.join("s:").canonicalize().unwrap(), folder.canonicalize().unwrap());
    assert_eq!(ok(&["env", "share", "game", path])["drive"], "S:");
    assert_eq!(std::fs::read_dir(&drives).unwrap().count(), 1);
    assert_eq!(ok(&["env", "unshare", "game", "S"])["state"], "unshared");
    assert_eq!(ok(&["env", "unshare", "game", "S"])["state"], "absent");
    assert_eq!(std::fs::read_dir(&drives).unwrap().count(), 0);
    assert_eq!(std::fs::read(folder.join("keep.txt")).unwrap(), b"keep");

    // 现有 Wine 或自动映射的盘符不归 share 管；同名文件也不能被覆盖。
    std::os::unix::fs::symlink(&folder, drives.join("t:")).unwrap();
    std::fs::write(drives.join("u:"), b"keep").unwrap();
    for letter in ["T", "U", "C", "Z", "invalid"] {
        assert!(!invoke(&["env", "share", "game", path, letter]).status.success(), "{letter}");
        assert!(!invoke(&["env", "unshare", "game", letter]).status.success(), "{letter}");
    }
    assert_eq!(std::fs::read(drives.join("u:")).unwrap(), b"keep");
    // 仅验证拒绝结果。测试的用户目录、环境和别名均是自己的夹具。
    let alias = root.join("alias");
    std::os::unix::fs::symlink(home.root(), &alias).unwrap();
    for protected in [Path::new("/"), mac.as_path(), home.root(), dir.as_path(), alias.as_path(), root.as_path()] {
        assert!(!invoke(&["env", "share", "game", protected.to_str().unwrap()]).status.success());
    }
    let first = ok(&["env", "share", "game", path]);
    assert_eq!(first["drive"], "G:");
    assert_eq!(std::fs::read(drives.join("g:/keep.txt")).unwrap(), b"keep");
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn relocated_home_keeps_private_paths_and_existing_drives() {
    let root = std::env::temp_dir().join(format!("keainie-share-moved-{}", std::process::id()));
    let mac = root.join("mac");
    let private = mac.join(".keainie/private");
    let data = root.join("external/data");
    std::fs::create_dir_all(&private).unwrap();
    std::fs::create_dir_all(&data).unwrap();
    let alias = root.join("configured-home");
    std::os::unix::fs::symlink(&data, &alias).unwrap();
    let home = Home::at(&alias);
    let dir = home.env_dir("demo").unwrap();
    EnvConfig::new("demo", "rt").unwrap().save(&dir).unwrap();
    let drives = dir.join("prefix/dosdevices");
    std::fs::create_dir_all(&drives).unwrap();
    let chosen = mac.join("assets");
    std::fs::create_dir(&chosen).unwrap();
    let path = chosen.to_str().unwrap();
    for forbidden in [&private, &data, &dir] {
        assert!(!cli(&mac, &home, &["env", "share", "demo", forbidden.to_str().unwrap()]).status.success());
    }
    let grant = || cli(&mac, &home, &["env", "share", "demo", path, "r"]);
    assert!(grant().status.success());
    // 模拟只写完登记链接的中断状态，再试一次会补上盘符。
    std::fs::remove_file(drives.join("r:")).unwrap();
    assert!(grant().status.success());
    assert_eq!(drives.join("r:").canonicalize().unwrap(), chosen.canonicalize().unwrap());
    // 盘符后来被人换成手动映射时，取消旧共享保留其现状。
    std::fs::remove_file(drives.join("r:")).unwrap();
    std::os::unix::fs::symlink(&chosen, drives.join("r:")).unwrap();
    assert!(!cli(&mac, &home, &["env", "unshare", "demo", "r"]).status.success());
    assert_eq!(std::fs::read_link(drives.join("r:")).unwrap(), chosen);
    let other = mac.join("other");
    std::fs::create_dir(&other).unwrap();
    let mut results = std::thread::scope(|scope| {
        let a = scope.spawn(|| cli(&mac, &home, &["env", "share", "demo", path]));
        let b = scope.spawn(|| cli(&mac, &home, &["env", "share", "demo", other.to_str().unwrap()]));
        [a.join().unwrap(), b.join().unwrap()].map(|o| {
            assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
            serde_json::from_slice::<Value>(&o.stdout).unwrap()["drive"].as_str().unwrap().to_owned()
        })
    });
    results.sort();
    assert_eq!(results, ["G:", "H:"]);
    std::fs::remove_dir_all(root).unwrap();
}
