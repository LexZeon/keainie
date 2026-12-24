// SPDX-License-Identifier: LGPL-2.1-or-later
//! NLS 表（ADR 0166）：语言、代码页、排序、规范化用的表，Wine 的 ntdll.dll、kernelbase.dll 启动时就要。
//!
//! `NtInitializeNlsFiles`、`NtGetNlsSectionPtr` 没有公开文档，是 Wine 的 ntdll.dll 和它的 unix 侧之间的接口。
//! 照 Wine 的 `dlls/ntdll/unix/env.c`（LGPL，只为接口）：按种类和编号找到运行时 `share/wine/nls` 里的文件，
//! 整个只读地映射进来。这些文件是 Wine 自己的数据。

use base_nt::Status;
use std::path::{Path, PathBuf};

/// 程序看到的系统语言：照 Mac 的首选语言（系统设置「语言与地区」排第一的那个，[`base_nt::language`]），认不得的是英语。
/// 环境变量 `KEAINIE_BASE_LANG`（「en-US」这样的）给了照它：和真 Windows 对答案时用，那几台是英语的
pub fn own_language() -> u16 {
    static OWN: std::sync::OnceLock<u16> = std::sync::OnceLock::new();
    *OWN.get_or_init(|| {
        let asked = std::env::var("KEAINIE_BASE_LANG").ok().filter(|l| !l.is_empty());
        asked
            .or_else(|| match STAMP.get() {
                Some(stamp) => remembered(&settings()?, stamp, mac_language),
                None => mac_language(),
            })
            .and_then(|l| base_nt::language::language_id(&l))
            .unwrap_or(base_nt::language::ENGLISH)
    })
}

/// 上回问到的语言记在哪（[`keep_language_in`]）
static STAMP: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

/// 问一次 Mac 的首选语言要 5～7 毫秒（头一回要叫醒系统管设置的进程），开一个程序总共才四十几毫秒：答案记在文件 `stamp` 里，
/// 系统的设置没动过就不再问
pub fn keep_language_in(stamp: PathBuf) {
    let _ = STAMP.set(stamp);
}

/// 首选语言存在用户的全局设置文件里，它什么时候改的。没有这个文件答空的，当动过
fn settings() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("HOME")?).join("Library/Preferences/.GlobalPreferences.plist"))
}

/// `settings` 从上回问过以后没改过，答记在 `stamp` 里的；改过、没记过的用 `ask` 问，记下来
fn remembered(settings: &Path, stamp: &Path, ask: impl FnOnce() -> Option<String>) -> Option<String> {
    use std::os::unix::fs::MetadataExt;
    let Ok(m) = std::fs::metadata(settings) else { return ask() };
    let now = format!("{}.{:09} ", m.mtime(), m.mtime_nsec());
    if let Some(known) = std::fs::read_to_string(stamp).ok().and_then(|s| s.strip_prefix(&now).map(str::to_owned)) {
        return Some(known);
    }
    let found = ask()?;
    // 几个程序一起写：先写到自己的文件再换上去，读的那头不会读到半份
    let mine = stamp.with_extension(format!("{}", std::process::id()));
    if std::fs::write(&mine, now + &found).is_ok() && std::fs::rename(&mine, stamp).is_err() {
        let _ = std::fs::remove_file(&mine);
    }
    Some(found)
}

/// Mac 的首选语言排第一的那个（文档「CFLocaleCopyPreferredLanguages」），像「zh-Hans-CN」
fn mac_language() -> Option<String> {
    use std::ffi::{c_void, CStr};
    type Ref = *const c_void;
    const UTF8: u32 = 0x0800_0100;
    let framework = c"/System/Library/Frameworks/CoreFoundation.framework/CoreFoundation";
    // 安全：路径、名字以 0 结尾；装进来的一直不关；每个函数照苹果头文件里的样子取，Copy 来的数组用完放一次
    unsafe {
        if libc::dlopen(framework.as_ptr(), libc::RTLD_NOW | libc::RTLD_GLOBAL).is_null() {
            return None;
        }
        let find = |name: &CStr| {
            let f = libc::dlsym(libc::RTLD_DEFAULT, name.as_ptr());
            (!f.is_null()).then_some(f)
        };
        let copy: extern "C" fn() -> Ref = std::mem::transmute(find(c"CFLocaleCopyPreferredLanguages")?);
        let count: extern "C" fn(Ref) -> isize = std::mem::transmute(find(c"CFArrayGetCount")?);
        let at: extern "C" fn(Ref, isize) -> Ref = std::mem::transmute(find(c"CFArrayGetValueAtIndex")?);
        let text: extern "C" fn(Ref, *mut libc::c_char, isize, u32) -> u8 =
            std::mem::transmute(find(c"CFStringGetCString")?);
        let release: extern "C" fn(Ref) = std::mem::transmute(find(c"CFRelease")?);
        let languages = copy();
        if languages.is_null() {
            return None;
        }
        let mut b = [0 as libc::c_char; 64];
        let got = count(languages) > 0 && text(at(languages, 0), b.as_mut_ptr(), b.len() as isize, UTF8) != 0;
        release(languages);
        got.then(|| CStr::from_ptr(b.as_ptr()).to_string_lossy().into_owned())
    }
}

/// 这个进程的默认区域：用户的、系统的（NtSetDefaultLocale 设，NtQueryDefaultLocale 问；0 是没设过）
static USER_LOCALE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
static SYSTEM_LOCALE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

fn locale_slot(user: bool) -> &'static std::sync::atomic::AtomicU32 {
    if user {
        &USER_LOCALE
    } else {
        &SYSTEM_LOCALE
    }
}

/// 默认区域：设过的，没设过（或设的是 0）答 [`own_language`]
pub fn default_locale(user: bool) -> u32 {
    match locale_slot(user).load(std::sync::atomic::Ordering::Relaxed) {
        0 => own_language().into(),
        lcid => lcid,
    }
}

pub fn set_default_locale(user: bool, lcid: u32) {
    locale_slot(user).store(lcid, std::sync::atomic::Ordering::Relaxed);
}

/// `NtGetNlsSectionPtr` 的种类和编号对到哪个文件。种类是 Wine 的 include/winnls.h 里的：
/// 9 排序、10 大小写、11 代码页、12 规范化。规范化的编号见文档「NORM_FORM enumeration」，13 是 Wine 给 IDNA 的。
/// 不认的种类、排序和大小写的编号不是 0，Wine 各答一种错；没有这一种规范化，答找不到。
pub fn file_name(kind: u32, id: u32) -> Result<String, Status> {
    Ok(match kind {
        9 if id != 0 => return Err(Status::INVALID_PARAMETER_1),
        9 => "sortdefault.nls".into(),
        10 if id != 0 => return Err(Status::UNSUCCESSFUL),
        10 => "l_intl.nls".into(),
        11 => format!("c_{id:03}.nls"),
        12 => match id {
            1 => "normnfc.nls",
            2 => "normnfd.nls",
            5 => "normnfkc.nls",
            6 => "normnfkd.nls",
            13 => "normidna.nls",
            _ => return Err(Status::OBJECT_NAME_NOT_FOUND),
        }
        .into(),
        _ => return Err(Status::INVALID_PARAMETER_1),
    })
}

/// 运行时里 NLS 文件的文件夹：ntdll.dll 在 `<运行时>/lib/wine/x86_64-windows/`，表在 `<运行时>/share/wine/nls/`
/// （Wine 的 unix 侧从 dll 的文件夹推出数据文件夹，也是这样摆的）。没有这个文件夹返回 None。
pub fn folder_next_to(ntdll: &Path) -> Option<PathBuf> {
    let ntdll = std::fs::canonicalize(ntdll).ok()?;
    let folder = ntdll.ancestors().nth(4)?.join("share").join("wine").join("nls");
    folder.is_dir().then_some(folder)
}

#[cfg(test)]
mod locale_tests {
    use super::*;

    /// 没设过答系统语言；用户的、系统的各记各的；设成 0 当没设过
    #[test]
    fn the_language_is_asked_again_only_after_the_settings_change() {
        let folder = std::env::temp_dir().join(format!("keainie-language-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let (settings, stamp) = (folder.join("settings"), folder.join("stamp"));
        let say = |text: &'static str| move || Some(text.to_owned());
        let never = || -> Option<String> { panic!("不该再问") };
        assert_eq!(remembered(&settings, &stamp, say("en-US")).unwrap(), "en-US", "没有设置文件：问，不记");
        assert!(!stamp.exists());
        std::fs::write(&settings, "1").unwrap();
        assert_eq!(remembered(&settings, &stamp, say("zh-Hans-CN")).unwrap(), "zh-Hans-CN");
        assert_eq!(remembered(&settings, &stamp, never).unwrap(), "zh-Hans-CN");
        let file = std::fs::File::options().write(true).open(&settings).unwrap();
        file.set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000_000)).unwrap();
        assert_eq!(remembered(&settings, &stamp, || None), None, "动过了：重新问；问不到的不记");
        assert_eq!(remembered(&settings, &stamp, say("ja-JP")).unwrap(), "ja-JP");
        assert_eq!(remembered(&settings, &stamp, never).unwrap(), "ja-JP");
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 2, "没留下别的文件");
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn default_locales_start_at_the_system_language_and_keep_what_was_set() {
        let own = u32::from(own_language());
        assert_eq!(default_locale(true), own);
        set_default_locale(true, 0x0416);
        assert_eq!(default_locale(true), 0x0416);
        assert_eq!(default_locale(false), own, "系统的没动");
        set_default_locale(true, 0);
        assert_eq!(default_locale(true), own);
    }
}
