// SPDX-License-Identifier: LGPL-2.1-or-later
//! NLS 表（ADR 0166）：语言、代码页、排序、规范化用的表，Wine 的 ntdll.dll、kernelbase.dll 启动时就要。
//!
//! `NtInitializeNlsFiles`、`NtGetNlsSectionPtr` 没有公开文档，是 Wine 的 ntdll.dll 和它的 unix 侧之间的接口。
//! 照 Wine 的 `dlls/ntdll/unix/env.c`（LGPL，只为接口）：按种类和编号找到运行时 `share/wine/nls` 里的文件，
//! 整个只读地映射进来。这些文件是 Wine 自己的数据。

pub mod format;

use base_nt::Status;
use std::path::{Path, PathBuf};

/// 程序看到的系统语言：照 Mac 的首选语言（系统设置「语言与地区」排第一的那个，[`base_nt::language`]），认不得的是英语。
/// 环境变量 `KEAINIE_BASE_LANG`（「en-US」这样的）给了照它：和真 Windows 对答案时用，那几台是英语的
pub fn own_language() -> u16 {
    own().0
}

/// 用户的地区没有语言号的话叫什么（[`base_nt::language::name_without_id`]）
pub fn own_locale_name() -> Option<&'static str> {
    own().1.as_deref()
}

fn own() -> &'static (u16, Option<String>) {
    static OWN: std::sync::OnceLock<(u16, Option<String>)> = std::sync::OnceLock::new();
    OWN.get_or_init(|| {
        let asked = std::env::var("KEAINIE_BASE_LANG").ok().filter(|l| !l.is_empty());
        let tag = asked.or_else(|| match STAMP.get() {
            Some(stamp) => remembered(&settings()?, stamp, mac_language),
            None => mac_language(),
        });
        let tag = tag.unwrap_or_default();
        let id = base_nt::language::language_id(&tag).unwrap_or(base_nt::language::ENGLISH);
        (id, base_nt::language::name_without_id(&tag))
    })
}

/// 借来的 ntdll、kernelbase 从这个环境变量知道用户的地区叫什么（Wine 自己的办法：没有语言号的地区，
/// NtQueryDefaultLocale 答 [`UNLISTED`]，名字放在这里）。每个进程起来都照眼下的补上，开子进程的人没给也不少
pub fn with_locale(mut environment: Vec<String>, name: Option<&str>) -> Vec<String> {
    const VARIABLE: &str = "WINEUSERLOCALE";
    if let Some(name) = name {
        environment.retain(|one| one.split_once('=').is_none_or(|(n, _)| !n.eq_ignore_ascii_case(VARIABLE)));
        environment.push(format!("{VARIABLE}={name}"));
    }
    environment
}

/// 文档「LOCALE_CUSTOM_* Constants」的 LOCALE_CUSTOM_UNSPECIFIED
const UNLISTED: u32 = 0x1000;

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
    use std::io::{Read, Write};
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
    let Ok(m) = std::fs::metadata(settings) else { return ask() };
    let now = format!("{}.{:09} ", m.mtime(), m.mtime_nsec());
    // ADR 0320、Apple open(2)。本机语言最多取 64 字节。遇到管道或链接直接问，不等写端。
    let mut options = std::fs::File::options();
    options.read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    match options.open(stamp) {
        Ok(file) => {
            if !file.metadata().is_ok_and(|m| m.is_file() && m.len() <= 128) {
                return ask();
            }
            if let Ok(text) = std::io::read_to_string(file.take(128)) {
                if let Some(known) = text.strip_prefix(&now) {
                    return Some(known.to_owned());
                }
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(_) => return ask(),
    }
    let found = ask()?;
    // Apple open(2)、rename(2)。临时名可能已给人用，不能跟着链接写，收尾也要认回刚建的文件。
    let mine = stamp.with_extension(std::process::id().to_string());
    if let Ok(mut file) = std::fs::File::create_new(&mine) {
        if let Ok(own) = file.metadata() {
            let same = || crate::files::Metadata::direct(&mine).is_ok_and(|m| m.file() == (own.dev(), own.ino()));
            if write!(file, "{now}{found}").is_err() || !same() || std::fs::rename(&mine, stamp).is_err() {
                crate::files::remains::discard_note(&mine, &own);
            }
        }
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
        0 if user && own_locale_name().is_some() => UNLISTED,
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

/// 一张代码页表（`c_936.nls` 这些）：ANSI、OEM 代码页的字节和字互换，和程序自己叫 MultiByteToWideChar、WideCharToMultiByte 用的是同一份，
/// 128 到 255 单个字节的和真 Windows 2025 一个个比过，23 种代码页都一样。
///
/// 文件里都是 16 位的数，什么放在哪照 Wine 的 `dlls/ntdll/locale_private.h`（LGPL，只为格式）：第 0 个说头有几个数，第 4 个是换不了的
/// 写成哪个字；头后面隔一个数是单个字节的 256 个字；下一个数不是 0 的，再有 256 个画图用的（不看）；再下一个数不是 0 的有两个字节的字：
/// 256 个头字节各自的那张表从哪起（0 是它不当头字节），从这 256 个的开头数起。
/// 字换成字节的那张在最后，头后面那一个数说它从哪起（从那个数的下一个数起）：没有两个字节的字的一字一个字节，有的一字两个字节（高的先写，
/// 是 0 的只写低的）
pub struct CodePage {
    words: Vec<u16>,
    single: usize,
    pairs: Option<usize>,
    /// 字换成字节的那张；文件里没有、不全的是 None
    back: Option<usize>,
}

impl CodePage {
    pub fn parse(file: &[u8]) -> Option<CodePage> {
        let words: Vec<u16> = file.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
        let single = usize::from(*words.first()?) + 1;
        let mut at = single + 256;
        at += if *words.get(at)? != 0 { 257 } else { 1 };
        let pairs = (*words.get(at)? != 0).then_some(at + 1);
        words.get(pairs.unwrap_or(single)..)?.get(..256)?;
        let back = single + usize::from(words[single - 1]);
        let need = if pairs.is_some() { 0x1_0000 } else { 0x8000 };
        let back = (words.len() >= back + need).then_some(back);
        Some(CodePage { words, single, pairs, back })
    }

    /// 文档「IsDBCSLeadByteEx」：流末的头字节先留下，配上下次的尾字节再解码。
    #[cfg(target_arch = "x86_64")]
    pub(crate) fn complete(&self, bytes: &[u8]) -> usize {
        let Some(base) = self.pairs else { return bytes.len() };
        let mut at = 0;
        while let Some(&b) = bytes.get(at) {
            if self.words[base + b as usize] != 0 {
                if at + 1 == bytes.len() {
                    break;
                }
                if bytes[at + 1] != 0 {
                    at += 1;
                }
            }
            at += 1;
        }
        at
    }

    /// UTF-16 换成字节，最多 `room` 个；放不下整个字的停在那里，不放半个（`Window/menua_other_letters_cut`）。
    /// 换不了的字表里写着「?」（`Window/menua_other_letters`）；没有这张表的，ASCII 以外的都写「?」
    pub fn encode(&self, text: &[u16], room: usize) -> Vec<u8> {
        let mut out = Vec::with_capacity(text.len().min(room));
        for &c in text {
            let value = match self.back {
                Some(back) if self.pairs.is_some() => self.words[back + usize::from(c)],
                Some(back) => self.words[back + usize::from(c / 2)].to_le_bytes()[usize::from(c % 2)].into(),
                None if c < 0x80 => c,
                None => b'?'.into(),
            };
            let [high, low] = value.to_be_bytes();
            if out.len() + if high != 0 { 2 } else { 1 } > room {
                break;
            }
            out.extend((high != 0).then_some(high));
            out.push(low);
        }
        out
    }

    /// 换不了的写成表里说的那个字，不整段不要（文档「MultiByteToWideChar」没给 MB_ERR_INVALID_CHARS 的；
    /// 切在半个汉字上的、欧元号，`Window/clip_broken_text`）
    pub fn decode(&self, bytes: &[u8]) -> String {
        String::from_utf16_lossy(&self.decode_wide(bytes))
    }

    /// 同 [`Self::decode`]，答 UTF-16
    pub fn decode_wide(&self, bytes: &[u8]) -> Vec<u16> {
        let word = |at: usize| self.words.get(at).copied().unwrap_or(self.words[4]);
        let mut out = Vec::with_capacity(bytes.len());
        let mut at = 0;
        while let Some(&first) = bytes.get(at) {
            let first = usize::from(first);
            // 头字节的那张表从哪起；不是头字节的 None
            let table = self.pairs.map(|pairs| (pairs, word(pairs + first))).filter(|&(_, from)| from != 0);
            let second = bytes.get(at + 1).copied().filter(|&b| b != 0);
            at += 1;
            out.push(match (table, second) {
                (None, _) => word(self.single + first),
                (Some((pairs, from)), Some(second)) => {
                    at += 1;
                    word(pairs + usize::from(from) + usize::from(second))
                }
                (Some(_), None) => self.words[4],
            });
        }
        out
    }
}

/// 程序的 ANSI 代码页怎么换：有表的照表；65001（文档「Code Page Identifiers」的 UTF-8）不用表
pub enum Ansi {
    Utf8,
    Table(CodePage),
}

impl Ansi {
    /// 代码页 `id`，表的文件由 `read` 给；读不了、不全的答 None
    pub fn load(id: u32, read: impl FnOnce() -> Option<Vec<u8>>) -> Option<Ansi> {
        const UTF8: u32 = 65001;
        if id == UTF8 {
            return Some(Ansi::Utf8);
        }
        CodePage::parse(&read()?).filter(|page| page.back.is_some()).map(Ansi::Table)
    }

    /// [`CodePage::encode`]
    pub fn encode(&self, text: &[u16], room: usize) -> Vec<u8> {
        let Ansi::Table(page) = self else {
            let mut out = String::from_utf16_lossy(text);
            while out.len() > room {
                out.pop();
            }
            return out.into_bytes();
        };
        page.encode(text, room)
    }

    /// [`CodePage::decode_wide`]
    pub fn decode(&self, bytes: &[u8]) -> Vec<u16> {
        match self {
            Ansi::Utf8 => String::from_utf8_lossy(bytes).encode_utf16().collect(),
            Ansi::Table(page) => page.decode_wide(bytes),
        }
    }
}

#[cfg(test)]
mod code_page_tests {
    use super::*;

    /// 造一张：单个字节的换成 0x100 加它自己；`pairs` 的 0x81 是头字节，后面跟 b'a' 的是「中」，别的是换不了
    fn table(pairs: bool, glyphs: bool) -> Vec<u16> {
        let mut words = vec![13u16, 936, 2, 0x3f, u16::from(b'?'), 0, 0, 0, 0, 0, 0, 0, 0, 0];
        words.extend((0..256).map(|b| if b < 128 { b } else { 0x100 + b }));
        words.push(glyphs.into());
        words.extend(if glyphs { vec![0xdead; 256] } else { Vec::new() });
        words.push(pairs.into());
        if pairs {
            words.extend((0..256).map(|b| if b == 0x81 { 256 } else { 0 }));
            words.extend((0..256).map(|b| if b == u16::from(b'a') { 0x4e2d } else { u16::from(b'?') }));
        }
        words
    }

    fn bytes(words: &[u16]) -> Vec<u8> {
        words.iter().flat_map(|w| w.to_le_bytes()).collect()
    }

    /// `Window/clip_broken_text`：半个字、单个的坏字节只坏它自己
    #[test]
    fn a_broken_byte_does_not_lose_the_rest() {
        for glyphs in [false, true] {
            let page = CodePage::parse(&bytes(&table(true, glyphs))).unwrap();
            #[cfg(target_arch = "x86_64")]
            {
                assert_eq!(page.complete(b"x\x81"), 1);
                assert_eq!(page.complete(b"x\x81\x81"), 3);
            }
            assert_eq!(page.decode(b"x\x81ay"), "x中y");
            assert_eq!(page.decode(b"ab\x81"), "ab?");
            assert_eq!(page.decode(b"a\x81 \x81a"), "a?中", "后一个字节跟着没了");
            assert_eq!(page.decode(b"\x81\0b"), "?\0b", "0 不算后一个字节");
            assert_eq!(page.decode(b"a\x80b"), "a\u{180}b");
            assert_eq!(page.decode(b""), "");
            let single = CodePage::parse(&bytes(&table(false, glyphs))).unwrap();
            assert_eq!(single.decode(b"\x81a"), "\u{181}a");
        }
    }

    /// [`table`] 再接上字换成字节的那张：0x100 加自己的换回去，「中」是 0x81 'a'，别的是「?」
    fn both_ways(pairs: bool) -> Vec<u8> {
        let mut words = table(pairs, false);
        words[13] = (words.len() - 14) as u16;
        let mut back = vec![u16::from(b'?'); 0x1_0000];
        (0..0x80).for_each(|c| back[c] = c as u16);
        (0x80..0x100).filter(|&c| !pairs || c != 0x81).for_each(|c| back[0x100 + c] = c as u16);
        if pairs {
            back[0x4e2d] = 0x8161;
            words.extend(back);
        } else {
            words.extend(back.chunks(2).map(|p| p[0] | p[1] << 8));
        }
        bytes(&words)
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    /// `Window/menua_other_letters`、`_cut`：换不了的是「?」；两个字节的字不截成半个
    #[test]
    fn letters_go_back_to_bytes_whole() {
        let single = Ansi::load(1252, || Some(both_ways(false))).unwrap();
        assert_eq!(single.encode(&wide("a中\u{1e9}z"), usize::MAX), b"a?\xe9z");
        assert_eq!(single.encode(&wide("a中\u{1e9}z"), 2), b"a?");
        assert_eq!(single.decode(b"\xe9z"), wide("\u{1e9}z"));
        let double = Ansi::load(936, || Some(both_ways(true))).unwrap();
        assert_eq!(double.encode(&wide("a中中\u{180}é"), usize::MAX), b"a\x81a\x81a\x80?");
        assert_eq!(double.encode(&wide("a中中"), 4), b"a\x81a", "第二个字只放得下一半");
        assert_eq!(double.encode(&wide("a中"), 0), b"");
        assert_eq!(double.decode(b"a\x81a"), wide("a中"));
    }

    #[test]
    fn utf8_needs_no_table_and_a_short_table_is_refused() {
        let page = Ansi::load(65001, || None).unwrap();
        assert_eq!((page.encode(&wide("a中"), 3), page.encode(&wide("a中"), 4)), (b"a".to_vec(), "a中".into()));
        assert_eq!(page.decode("中é".as_bytes()), wide("中é"));
        for pairs in [false, true] {
            let whole = both_ways(pairs);
            assert!(Ansi::load(1252, || Some(whole.clone())).is_some());
            assert!(Ansi::load(1252, || Some(whole[..whole.len() - 2].to_vec())).is_none());
            let page = CodePage::parse(&whole[..whole.len() - 2]).unwrap();
            assert_eq!(page.encode(&wide("a\u{1e9}"), 9), b"a?");
        }
        assert!(Ansi::load(1252, || None).is_none());
    }

    #[test]
    fn a_broken_table_is_refused_or_answers_something() {
        let good = bytes(&table(true, false));
        for length in 0..good.len() {
            if let Some(page) = CodePage::parse(&good[..length]) {
                page.decode(b"a\x81a\x81\xff\x81");
            }
        }
        assert!(CodePage::parse(&good[..1000]).is_none());
        // 头说自己有 65535 个数、头字节的表指到外面去
        let mut wild = table(true, false);
        wild[0] = u16::MAX;
        assert!(CodePage::parse(&bytes(&wild)).is_none());
        let mut wild = table(true, false);
        wild[14 + 256 + 2 + 0x81] = u16::MAX;
        assert_eq!(CodePage::parse(&bytes(&wild)).unwrap().decode(b"\x81a"), "?");
    }
}

#[cfg(test)]
mod locale_tests {
    use super::*;

    // ADR 0320、Apple open(2)。全用替身，预先把要写的临时名连到原件。
    #[test]
    fn review_language_stamp() -> std::io::Result<()> {
        use std::fs;
        let folder = crate::temp_dir().join(format!("keainie-stamp-{}", std::process::id()));
        fs::create_dir(&folder)?;
        let (settings, stamp, target) = (folder.join("settings"), folder.join("language.stamp"), folder.join("原件"));
        fs::write(&settings, b"1")?;
        fs::write(&target, b"keep")?;
        let draft = stamp.with_extension(std::process::id().to_string());
        std::os::unix::fs::symlink(&target, &draft)?;
        assert_eq!(remembered(&settings, &stamp, || Some("en-US".into())).as_deref(), Some("en-US"));
        let kept = fs::read(&target)? == b"keep" && draft.is_symlink() && !stamp.exists();
        fs::remove_dir_all(&folder)?;
        assert!(kept, "语言缓存改了原件或换走链接");
        Ok(())
    }

    /// 没设过答系统语言；用户的、系统的各记各的；设成 0 当没设过
    #[test]
    fn the_language_is_asked_again_only_after_the_settings_change() {
        let folder = crate::temp_dir().join(format!("keainie-language-{}", std::process::id()));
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
    fn only_a_locale_without_an_id_is_named_in_the_environment() {
        let given = vec!["A=1".to_string(), "wineuserlocale=en-DE".into()];
        assert_eq!(with_locale(given.clone(), None), given);
        assert_eq!(with_locale(given, Some("en-CN")), ["A=1", "WINEUSERLOCALE=en-CN"]);
    }

    #[test]
    fn default_locales_start_at_the_system_language_and_keep_what_was_set() {
        let own = u32::from(own_language());
        let person = if own_locale_name().is_some() { UNLISTED } else { own };
        assert_eq!(default_locale(true), person);
        set_default_locale(true, 0x0416);
        assert_eq!(default_locale(true), 0x0416);
        assert_eq!(default_locale(false), own, "系统的没动");
        set_default_locale(true, 0);
        assert_eq!(default_locale(true), person);
    }
}
