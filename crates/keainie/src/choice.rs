//! 新建的环境用哪个运行时（ADR 0320）：用户在 Keainie.app 里或者用 `keainie runtime use` 选的，记在 `settings.json`。
//! 没选过的、选的那个没装着的用默认的。已经有的环境不跟着变：登记项这些两种运行时之间互相看不到。

use std::path::PathBuf;

use anyhow::{Context, Result};
use keainie_core::{Home, Runtime, RuntimeKind};

const KEY: &str = "new_env_runtime";

fn file(home: &Home) -> PathBuf {
    home.root().join("settings.json")
}

/// ADR 0395：还没选过可以是空的。菜单读写遇到损坏的设置应显示原因，不能用空表覆盖原件。
fn all(home: &Home) -> Result<serde_json::Map<String, serde_json::Value>> {
    let path = file(home);
    let text = match std::fs::read(&path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Default::default()),
        result => result.with_context(|| path.display().to_string())?,
    };
    serde_json::from_slice(&text).with_context(|| path.display().to_string())
}

pub fn read_choice(home: &Home) -> Result<Option<String>> {
    let settings = all(home)?;
    settings
        .get(KEY)
        .map(|value| value.as_str().map(str::to_owned).with_context(|| file(home).display().to_string()))
        .transpose()
}

/// 选的是哪个。没选过的 None
pub fn chosen(home: &Home) -> Option<String> {
    read_choice(home).ok().flatten()
}

/// 选的那个，能用的话：编号和哪一种
pub fn usable(home: &Home) -> Option<(String, RuntimeKind)> {
    let runtime = super::pick_runtime(home, Some(&chosen(home)?)).ok()?;
    Some((runtime.info().id.clone(), runtime.info().kind))
}

/// 记下来；None 是用回默认的。设置文件里别的东西不动
pub fn choose(home: &Home, id: Option<&str>) -> Result<()> {
    let mut settings = all(home)?;
    match id {
        Some(id) => settings.insert(KEY.into(), super::pick_runtime(home, Some(id))?.info().id.clone().into()),
        None => settings.remove(KEY),
    };
    home.ensure()?;
    let (file, new) = (file(home), home.root().join(format!(".settings-{}.new", std::process::id())));
    keainie_core::paths::check_managed_path(home.root(), &file)?;
    std::fs::write(&new, serde_json::to_vec_pretty(&settings)?)?;
    std::fs::rename(&new, &file).with_context(|| file.display().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    /// 装着一个底座的家
    fn home(tag: &str) -> Home {
        let root = std::env::temp_dir().join(format!("keainie-choice-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let bin = root.join("runtimes/own/bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(bin.join("keainie-base"), "#!/bin/sh\n").unwrap();
        let system = root.join("runtimes/own/lib/wine/x86_64-windows");
        std::fs::create_dir_all(&system).unwrap();
        std::fs::write(system.join("ntdll.dll"), "").unwrap();
        std::fs::set_permissions(bin.join("keainie-base"), std::fs::Permissions::from_mode(0o755)).unwrap();
        let manifest =
            r#"{"id":"own","kind":"base","version":"1","source":"t","sha256":"0","entry":"bin/keainie-base"}"#;
        std::fs::write(root.join("runtimes/own").join(keainie_core::runtime::MANIFEST_FILE), manifest).unwrap();
        Home::at(root.canonicalize().unwrap())
    }

    #[test]
    fn the_choice_is_kept_and_other_settings_stay() {
        let home = home("kept");
        assert_eq!((chosen(&home), usable(&home)), (None, None));
        std::fs::write(file(&home), r#"{"other":[1]}"#).unwrap();
        choose(&home, Some("own")).unwrap();
        assert_eq!(usable(&home), Some(("own".into(), RuntimeKind::Base)));
        let saved: serde_json::Value = serde_json::from_slice(&std::fs::read(file(&home)).unwrap()).unwrap();
        assert_eq!(saved, serde_json::json!({ "other": [1], "new_env_runtime": "own" }));
        // 没有的选不了，原来选的还在
        assert!(choose(&home, Some("none")).is_err());
        assert_eq!(chosen(&home).as_deref(), Some("own"));
        choose(&home, None).unwrap();
        assert_eq!(chosen(&home), None);
        // 坏了的设置文件当没选过
        std::fs::write(file(&home), "{").unwrap();
        assert_eq!(chosen(&home), None);
        assert!(read_choice(&home).is_err());
        assert!(choose(&home, None).is_err());
        assert_eq!(std::fs::read(file(&home)).unwrap(), b"{");
        std::fs::remove_dir_all(home.root()).unwrap();
    }

    /// 选了底座：新程序用它，不要 DXMT，不说图形后端的事；没装着了就用默认的，说一句
    #[test]
    fn opening_a_new_program_uses_the_choice() {
        let home = home("open");
        let msi = home.root().join("New App.msi");
        std::fs::write(&msi, keainie_core::msi::smallest()).unwrap();
        let plan = |home: &Home| crate::open::plan(home, &msi, true, None).unwrap();
        assert_eq!(plan(&home).runtime, keainie_wine::pins::DEFAULT);
        // 看不出是安装包的 exe：底座的都说要看它装了什么，默认的不说
        let exe = home.root().join("plain.exe");
        std::fs::write(&exe, crate::post_install::tests::gui_pe()).unwrap();
        let looks = |home: &Home| crate::open::plan(home, &exe, true, None).unwrap().with_installer_flag().installer;
        assert!(!looks(&home));
        choose(&home, Some("own")).unwrap();
        let own = plan(&home);
        assert_eq!((own.runtime.as_str(), own.install_runtime, own.install_dxmt), ("own", None, false));
        assert!(own.notes.iter().any(|n| n.contains("own")), "{:?}", own.notes);
        assert!(looks(&home));
        // 头一回取消了、再开一回：环境已经有了，照样要看它装了什么。Wine 的环境还是不说
        let mut cfg = keainie_core::EnvConfig::new("plain", "own").unwrap();
        cfg.opened_from = Some(exe.canonicalize().unwrap());
        let dir = home.env_dir("plain").unwrap();
        let made = keainie_core::EnvConfig::prefix_dir(&dir).join("runtime-registry.seed");
        std::fs::create_dir_all(made.parent().unwrap()).unwrap();
        cfg.save(&dir).unwrap();
        std::fs::write(&made, "").unwrap();
        assert_eq!(crate::open::plan(&home, &exe, true, None).unwrap().env_state, "existing");
        assert!(looks(&home));
        std::fs::remove_file(&made).unwrap();
        assert!(!looks(&home));
        std::fs::remove_dir_all(home.runtimes().join("own")).unwrap();
        let gone = plan(&home);
        assert_eq!(gone.runtime, keainie_wine::pins::DEFAULT);
        assert_eq!(gone.install_runtime, Some(keainie_wine::pins::DEFAULT));
        assert!(gone.notes.iter().any(|n| n.contains("own")), "{:?}", gone.notes);
        std::fs::remove_dir_all(home.root()).unwrap();
    }
}
