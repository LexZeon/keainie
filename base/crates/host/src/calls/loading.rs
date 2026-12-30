// SPDX-License-Identifier: LGPL-2.1-or-later
//! B271，补丁 0933。程序的 dll 没装上时弹的那个框：弹不弹、说什么。ntdll 的装载器来问，
//! 框由那个进程自己用 MessageBox 画，和真 Windows 一样是 `#32770`（twenty/nodll.c、dllerror.c）。
use super::*;
use crate::texts;

/// 问这一次的是补丁 0933 自己的类号，和 [`Calls::query_system_ex_more`] 里 rstrtmgr 那个挨着
pub(super) const LOAD_FAILURE: u32 = 0x4b52_4d02;
/// 文档「SetErrorMode」的 SEM_FAILCRITICALERRORS
const FAIL_CRITICAL_ERRORS: u32 = 1;

const DLL_NOT_FOUND: u32 = 0xc000_0135;

/// 弹了也没有人能看、能关的时候不弹：程序会一直停在那里。没有界面时，别的 Windows 程序开的照样弹，
/// 开它的看得见、关得掉（dllerror.c 就这样）；Mac 直接开的那一个没有人关
struct Audience {
    errors: u32,
    batch: bool,
    headless: bool,
    first: bool,
    /// 在用户看得见的窗口站里（服务不在）
    visible: bool,
}

impl Audience {
    fn there(&self) -> bool {
        self.errors & FAIL_CRITICAL_ERRORS == 0 && !self.batch && self.visible && !(self.headless && self.first)
    }
}

/// 标题和正文。缺几个 dll，真 Windows 一个接一个弹几个框（dllerror.c 的 two missing），这里一个框说全。
/// `wide` 是 64 位程序：运行库分 x64、x86 两份，装错了没用
fn words(status: u32, program: &str, dlls: &[String], wide: bool) -> [String; 2] {
    let say = |key: &str, given: &[&str]| {
        texts::windows_text(key, &given.iter().map(|one| one.to_string()).collect::<Vec<_>>())
    };
    let all = dlls.join(&say("base.registry.separator", &[]));
    let code = format!("{status:#010x}");
    match status {
        DLL_NOT_FOUND => {
            let mut text = say("base.load.missing", &[program, &all]) + "\n";
            let mut packages = Vec::new();
            for dll in dlls {
                let package = base_nt::redist::package(dll, wide);
                if packages.contains(&package) {
                    continue;
                }
                text.push('\n');
                text += &match &package {
                    Some(package) => say("base.load.runtime", &[dll, package]),
                    None => say("base.load.reinstall", &[]),
                };
                packages.push(package);
            }
            [say("base.load.missing.title", &[program]), text]
        }
        // 文档「NTSTATUS Values」的 STATUS_INVALID_IMAGE_* 和空文件
        0xc000_007b | 0xc000_0020 | 0xc000_011b | 0xc000_011e | 0xc000_012e..=0xc000_0131 => {
            [say("base.load.broken.title", &[program]), say("base.load.broken", &[program, &all, &code])]
        }
        _ => [say("base.load.start.title", &[program]), say("base.load.start", &[program, &all, &code])],
    }
}

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// 输入是 4 字节的错误码，再是程序、一个或几个 dll 的名字，各以 0 结尾；答标题、正文，也各以 0 结尾。
    /// 不该弹的答 C00000BB
    pub(super) fn load_failure(&self, input: u64, size: u64) -> Result<Vec<u8>, Status> {
        const MOST: u64 = 8192;
        if input == 0 || !(4 + 4..=MOST).contains(&size) || !size.is_multiple_of(2) {
            return Err(Status::INVALID_PARAMETER);
        }
        let set = |name: &str| std::env::var_os(name).is_some();
        let audience = Audience {
            errors: procinfo::errors(),
            batch: set("KEAINIE_BASE_BATCH"),
            headless: set("KEAINIE_BASE_HEADLESS"),
            first: procinfo::is_first(),
            visible: self.place.is_visible(),
        };
        if !audience.there() {
            return Err(Status::NOT_SUPPORTED);
        }
        let [status] = self.words::<1>(input, 4)?;
        let names = self.read_utf16(input + 4, size - 4).ok_or(Status::ACCESS_VIOLATION)?;
        let mut names = names.split(|unit| *unit == 0).map(String::from_utf16_lossy);
        let program = names.next().unwrap_or_default();
        // 几个 dll 都要同一个的，装载器每回都说一遍
        let mut dlls: Vec<String> = Vec::new();
        for name in names.filter(|name| !name.is_empty()) {
            if !dlls.iter().any(|one| one.eq_ignore_ascii_case(&name)) {
                dlls.push(name);
            }
        }
        let words = words(status as u32, &program, &dlls, !base_nt::wow::is_on());
        Ok(words.iter().flat_map(|text| text.encode_utf16().chain([0])).flat_map(u16::to_le_bytes).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_box_nobody_can_close_is_not_shown() {
        let seen =
            |errors, batch, headless, first, visible| Audience { errors, batch, headless, first, visible }.there();
        assert!(seen(0, false, false, true, true), "用户双击的");
        assert!(seen(0x8002, false, false, true, true), "只有 1 管这个框");
        assert!(seen(0, false, true, false, true), "没有界面，可是有 Windows 程序在等它");
        assert!(!seen(0, false, true, true, true), "没有界面，也没有人等");
        assert!(!seen(1, false, false, false, true), "SEM_FAILCRITICALERRORS");
        assert!(!seen(0, true, false, false, true), "批处理");
        assert!(!seen(0, false, false, false, false), "服务");
    }

    #[test]
    fn says_what_to_install() {
        let of = |status, dlls: &[&str], wide| {
            words(status, "a.exe", &dlls.iter().map(|one| one.to_string()).collect::<Vec<_>>(), wide)
        };
        let [title, text] = of(DLL_NOT_FOUND, &["VCRUNTIME140.dll", "MSVCP140.dll"], true);
        assert_eq!(title, "a.exe - 系统错误");
        assert!(text.starts_with("a.exe 打不开：缺少 VCRUNTIME140.dll、MSVCP140.dll。\n\n"));
        let package = "Microsoft Visual C++ 2015–2022 Redistributable (x64)";
        assert_eq!(text.matches(package).count(), 1, "同一份只说一回");
        assert!(!text.contains("重装"));
        let [_, text] = of(DLL_NOT_FOUND, &["vcruntime140.dll", "game.dll"], false);
        assert!(text.contains("(x86)") && text.ends_with("重装这个程序，也许能补上它。"));
        let [title, text] = of(0xc000_007b, &["b.dll"], true);
        assert!(title.ends_with("文件损坏") && text.contains("b.dll") && text.contains("0xc000007b"));
        let [title, text] = of(0xc000_0142, &["b.dll"], true);
        assert!(title.ends_with("应用程序错误") && text.contains("b.dll") && text.contains("0xc0000142"));
    }
}
