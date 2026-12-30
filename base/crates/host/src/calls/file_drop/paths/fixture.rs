// SPDX-License-Identifier: LGPL-2.1-or-later
//! ADR 0320、0327、0350。面板和拖入都能给整个环境建盘。只在子进程中换家，
//! 父进程核对确实执行了指定题，再清掉整个临时目录，子进程断言失败也不留盘。
use std::fs;
use std::os::unix::fs::DirBuilderExt;
use std::path::Path;
use std::process::Command;

pub(in crate::calls) type Result = std::result::Result<(), Box<dyn std::error::Error>>;

pub(in crate::calls) fn run(
    test: &str,
    script: Option<fn(&Path) -> String>,
    check: impl FnOnce(&Path, &Path, &Path) -> Result,
) -> Result {
    const CHILD: &str = "KEAINIE_TEST_DRIVE_ROOT";
    let root = std::env::temp_dir().canonicalize()?;
    if let Some(given) = std::env::var_os(CHILD) {
        let base = root.join("managed/base");
        assert_eq!(Path::new(&given), root);
        assert_eq!(std::env::var_os("KEAINIE_BASE_HOME"), Some(base.clone().into_os_string()));
        let links = base.join("dosdevices");
        let c = base.join("drive_c");
        fs::create_dir(root.join("home"))?;
        fs::create_dir_all(&links)?;
        fs::create_dir(&c)?;
        check(&root, &c, &links)?;
        fs::write(root.join("done"), test)?;
        return Ok(());
    }

    let name = test.rsplit("::").next().ok_or("缺题名")?;
    let root = root.join(format!("drives-{name}-{}", std::process::id()));
    let mut child = Command::new(std::env::current_exe()?);
    child
        .args(["--exact", "--include-ignored", test, "--nocapture"])
        .env(CHILD, &root)
        .env("TMPDIR", &root)
        .env("HOME", root.join("home"))
        .env("KEAINIE_HOME", root.join("managed"))
        .env("KEAINIE_BASE_HOME", root.join("managed/base"))
        .env("KEAINIE_BASE_HEADLESS", "1")
        .env("KEAINIE_BASE_ONE_DISPLAY", "1")
        .env_remove("KEAINIE_BASE_PANEL_TEST");
    if let Some(make_script) = script {
        child.env("KEAINIE_BASE_PANEL_TEST", make_script(&root));
    }
    fs::DirBuilder::new().mode(0o700).create(&root)?;
    let result = child.status();
    // libtest 的 --exact 没找到题也退出成功。
    let done = fs::read_to_string(root.join("done"));
    fs::remove_dir_all(root)?;
    assert!(result?.success(), "{test}");
    assert_eq!(done?, test);
    Ok(())
}

// ADR 0327 第三条、Apple symlinkat(2)。最后一次查空以后才占号，让真正的建链遇到
// EEXIST。只在当前测试线程生效，不改消息、盘符表或返回值。
thread_local! {
    static RACE: std::cell::Cell<Option<(u8, std::path::PathBuf)>> = const { std::cell::Cell::new(None) };
}

pub(in crate::calls) fn reserve_at_write(letter: u8, target: &Path) {
    RACE.set(Some((letter, target.to_owned())));
}

pub(super) fn before_add(links: &super::DriveLinks, letter: u8) {
    if let Some((wanted, target)) = RACE.take() {
        if letter == wanted {
            assert!(links.add(letter, &target).is_ok());
        } else {
            RACE.set(Some((wanted, target)));
        }
    }
}
