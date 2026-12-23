//! Mac 的字体链进环境的 `C:\windows\Fonts`，登记进注册表（v5-18、v5-74）。
//!
//! Wine 经 CoreText 找到 Mac 的字体，登记在 `HKLM\Software\Microsoft\Windows NT\CurrentVersion\Fonts` 下（路径是它自己的
//! `\??\unix\System\Library\Fonts\…` 写法），`C:\windows\Fonts` 这个文件夹却是空的。经 GDI 用字体的程序看不出来；
//! 自己扫字体文件夹的程序（GIMP、Inkscape 这类 GTK 程序带的 fontconfig）一个字体都找不到，界面上所有的字都画成方块
//! （GIMP 3.2.8 实测，英文也是）。真 Windows 上装好的字体文件就在这个文件夹里，这里照这个样子摆：
//! - CoreText 给的每个字体文件（`CTFontManagerCopyAvailableFontURLs`，Wine 找 Mac 字体用的也是它）在文件夹里放一个同名的
//!   符号链接（Mac 的系统字体在只读的系统卷上，不能硬链接，复制要几 GB）。不读 Wine 的注册表：Wine 等第一个程序用到字体时
//!   才登记，新环境里第一次跑的程序就看不到；
//! - 文件夹里已经有的同名真文件（用户或者安装程序放的）不动；
//! - 指向不存在的文件的符号链接删掉（Mac 升级以后字体挪了地方），只删指向环境外面的链接。
//!
//! 链了就一定要登记。Wine 开会话时先扫这个文件夹，在里面找到的字体不算「外来的」，接着把它以前登记的外来字体从注册表里删掉
//! （win32u 的 `update_external_font_keys`），`Fonts` 键下面就只剩 6 个。DirectWrite 只认注册表：浏览器内核画字用它，
//! 一种字体都找不到，Steam 的窗口出不来（v5-74 实测，262 种变 2 种）。登记照真 Windows 的样子：一个文件一条，值名是里面几种字体
//! 的全名，用「 & 」连着，末尾加「 (TrueType)」，值是不带路径的文件名（「MS Gothic & MS UI Gothic & MS PGothic (TrueType)」
//! =「msgothic.ttc」）。Wine 自己记着的外来字体（`HKCU\Software\Wine\Fonts\External Fonts`）里同名的那几条要一起去掉，
//! 不然它下次开会话照着名字删，删的是我们登记的。
//!
//! 直接改注册表文件，所以只在这个环境的 wineserver 没开着的时候对：开着的时候改了，它存盘时会盖掉，正在跑的会话也看不到。
//! 建环境时对一遍；开会话以前注册表文件的修改时间和上次对的时候不一样才再对（Mac 的字体变了，Wine 会重写它登记的字体）。

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use crate::chromium::{unescape, value};

/// 环境文件夹里记上次对的时候注册表修改时间的文件（和 `prefix` 放在一起）。前面带做法的版本：换了做法，以前对过的也要再对。
pub const STAMP: &str = "fonts-synced";
const VERSION: u32 = 2;

/// 真 Windows 和 Wine 登记字体的键（在 `system.reg` 里）
const FONTS: &str = r"Software\Microsoft\Windows NT\CurrentVersion\Fonts";
/// Wine 记着哪几条是它自己登记的外来字体（在 `user.reg` 里）
const EXTERNAL: &str = r"Software\Wine\Fonts\External Fonts";
const SUFFIX: &str = " (TrueType)";
/// 值名里字体名那一段最多多长（UTF-16）：Wine 用 `LF_FULLFACESIZE + 12` 个字的缓冲读值名，读不下就不再往后读
const NAMES: usize = 63;

/// 一次同步做了什么。
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Synced {
    /// 新放的链接（文件名）。
    pub linked: Vec<String>,
    /// 删掉的失效链接（文件名）。
    pub removed: Vec<String>,
    /// 新登记的（值名）。
    pub registered: Vec<String>,
}

/// 这台 Mac 上能用的字体文件（去重、排好序）。
#[cfg(target_os = "macos")]
pub fn mac_fonts() -> Vec<PathBuf> {
    use std::ffi::c_void;
    use std::os::unix::ffi::OsStrExt;
    type CfRef = *const c_void;
    #[link(name = "CoreText", kind = "framework")]
    extern "C" {
        fn CTFontManagerCopyAvailableFontURLs() -> CfRef;
    }
    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        fn CFArrayGetCount(array: CfRef) -> isize;
        fn CFArrayGetValueAtIndex(array: CfRef, index: isize) -> CfRef;
        fn CFURLGetFileSystemRepresentation(url: CfRef, resolve: u8, buffer: *mut u8, size: isize) -> u8;
        fn CFRelease(object: CfRef);
    }
    let mut files = BTreeSet::new();
    // 安全：Copy 来的数组用完放一次；数组里的 URL 不归我们，不放
    unsafe {
        let urls = CTFontManagerCopyAvailableFontURLs();
        if urls.is_null() {
            return Vec::new();
        }
        for i in 0..CFArrayGetCount(urls) {
            let mut buffer = [0u8; 4096];
            if CFURLGetFileSystemRepresentation(CFArrayGetValueAtIndex(urls, i), 1, buffer.as_mut_ptr(), 4096) != 0 {
                let len = buffer.iter().position(|&b| b == 0).unwrap_or(0);
                files.insert(PathBuf::from(std::ffi::OsStr::from_bytes(&buffer[..len])));
            }
        }
        CFRelease(urls);
    }
    files.into_iter().collect()
}

#[cfg(not(target_os = "macos"))]
pub fn mac_fonts() -> Vec<PathBuf> {
    Vec::new()
}

/// 把 `files` 链进 `fonts`（环境的 `drive_c/windows/Fonts`），删掉失效的链接。
pub fn sync(fonts: &Path, files: &[PathBuf]) -> std::io::Result<Synced> {
    std::fs::create_dir_all(fonts)?;
    let mut done = Synced::default();
    // 先删失效的：只删指向环境外面（绝对路径）的符号链接
    for entry in std::fs::read_dir(fonts)?.flatten() {
        let path = entry.path();
        let Ok(target) = std::fs::read_link(&path) else { continue };
        if target.is_absolute() && !target.exists() {
            std::fs::remove_file(&path)?;
            done.removed.push(entry.file_name().to_string_lossy().into_owned());
        }
    }
    for file in files {
        let Some(name) = file.file_name() else { continue };
        if !file.is_file() {
            continue;
        }
        let link = fonts.join(name);
        match std::fs::read_link(&link) {
            Ok(target) if target == *file => continue,
            // 同名的链接指向别处（另一个同名字体）：留着先来的
            Ok(_) => continue,
            // 同名的真文件
            Err(_) if link.symlink_metadata().is_ok() => continue,
            Err(_) => {}
        }
        std::os::unix::fs::symlink(file, &link)?;
        done.linked.push(name.to_string_lossy().into_owned());
    }
    done.removed.sort();
    Ok(done)
}

/// 一个字体文件里每种字体的全名（`name` 表里编号 4 的那条，英文的优先）。读不出来的是空的。
/// 格式见公开的 OpenType 规格「The OpenType Font File」「name — Naming Table」。
fn full_names(path: &Path) -> Vec<String> {
    use std::os::unix::fs::FileExt;
    let Ok(file) = std::fs::File::open(path) else { return Vec::new() };
    let read = |at: u64, len: usize| {
        let mut buffer = vec![0u8; len];
        file.read_exact_at(&mut buffer, at).ok().map(|()| buffer)
    };
    let u16_at = |b: &[u8], at: usize| b.get(at..at + 2).map(|v| u16::from_be_bytes([v[0], v[1]]) as usize);
    let u32_at = |b: &[u8], at: usize| b.get(at..at + 4).map(|v| u32::from_be_bytes([v[0], v[1], v[2], v[3]]) as u64);
    let faces = || -> Option<Vec<u64>> {
        let head = read(0, 12)?;
        if &head[..4] != b"ttcf" {
            return Some(vec![0]);
        }
        let count = (u32_at(&head, 8)? as usize).min(256);
        let table = read(12, count * 4)?;
        (0..count).map(|i| u32_at(&table, i * 4)).collect()
    };
    let name = |face: u64| -> Option<String> {
        let count = u16_at(&read(face, 12)?, 4)?;
        let tables = read(face + 12, count * 16)?;
        let table = tables.as_chunks::<16>().0.iter().find(|t| &t[..4] == b"name")?;
        let names = read(u32_at(table, 8)?, (u32_at(table, 12)? as usize).min(1 << 20))?;
        let strings = u16_at(&names, 4)?;
        let mut best: Option<(u8, String)> = None;
        for i in 0..u16_at(&names, 2)? {
            let record = names.get(6 + i * 12..18 + i * 12)?;
            let field = |n: usize| u16_at(record, n * 2);
            // 平台 3 是 Windows（UTF-16，0x409 是美国英语），1 是 Mac（英语用 MacRoman，这里只要 ASCII 的）
            let rank = match (field(0)?, field(2)?, field(3)?) {
                (3, 0x409, 4) => 0,
                (1, 0, 4) => 1,
                (3, _, 4) => 2,
                _ => continue,
            };
            let start = strings + field(5)?;
            let Some(bytes) = names.get(start..start + field(4)?) else { continue };
            let text = if rank == 1 {
                bytes.is_ascii().then(|| String::from_utf8_lossy(bytes).into_owned())
            } else {
                let units: Vec<u16> = bytes.as_chunks().0.iter().map(|c| u16::from_be_bytes(*c)).collect();
                String::from_utf16(&units).ok()
            };
            let Some(text) = text.filter(|t| !t.is_empty() && !t.chars().any(char::is_control)) else { continue };
            if best.as_ref().is_none_or(|(known, _)| rank < *known) {
                best = Some((rank, text));
            }
        }
        best.map(|(_, text)| text)
    };
    let mut names = Vec::new();
    for found in faces().unwrap_or_default().into_iter().filter_map(name) {
        if !names.contains(&found) {
            names.push(found);
        }
    }
    names
}

/// 登记用的值名：全名用「 & 」连着，放得下几个放几个；一个都放不下（或者读不出来）的不登记。
fn value_name(names: &[String]) -> Option<String> {
    let mut joined = String::new();
    for name in names {
        let next = if joined.is_empty() { name.clone() } else { format!("{joined} & {name}") };
        if next.encode_utf16().count() > NAMES {
            break;
        }
        joined = next;
    }
    (!joined.is_empty()).then(|| joined + SUFFIX)
}

/// Wine 注册表文件里的字符串：引号、反斜杠前面加反斜杠，ASCII 以外的写成 `\x` 加四位十六进制。
fn escape(text: &str) -> String {
    let mut out = String::new();
    for unit in text.encode_utf16() {
        match u8::try_from(unit) {
            Ok(c @ (b'"' | b'\\')) => out.extend(['\\', c as char]),
            Ok(c @ b' '..=b'~') => out.push(c as char),
            _ => out.push_str(&format!("\\x{unit:04x}")),
        }
    }
    out
}

/// 注册表文件里一个键下面的几行（不带 `[键]` 那一行）在哪。没有这个键是 None。
fn section(text: &str, key: &str) -> Option<std::ops::Range<usize>> {
    let mut at = 0;
    let mut start = None;
    for line in text.split_inclusive('\n') {
        if let Some(rest) = line.strip_prefix('[') {
            if let Some(start) = start {
                return Some(start..at);
            }
            let name = rest.rsplit_once(']').map_or("", |(name, _)| name);
            // 先比长短再去转义：整份有几万个键
            if name.len() >= key.len() && unescape(name).eq_ignore_ascii_case(key) {
                start = Some(at + line.len());
            }
        }
        at += line.len();
    }
    start.map(|start| start..text.len())
}

/// 值是普通字符串的，去掉引号和转义
fn string(data: &str) -> Option<String> {
    data.trim_end().strip_prefix('"').and_then(|d| d.strip_suffix('"')).map(unescape)
}

/// 在注册表的 `Fonts` 键下面登记 `fonts` 文件夹里我们链的字体，返回新的全文和新登记的值名；没有要改的是 None。
/// 登记过的（有一条的值就是这个文件名）不动；链接已经没了的，那一条去掉。
fn register(text: &str, fonts: &Path, removed: &[String]) -> std::io::Result<Option<(String, Vec<String>)>> {
    let inside = section(text, FONTS);
    let lines = inside.clone().map_or("", |r| &text[r]);
    let gone: BTreeSet<_> = removed.iter().map(|f| f.to_lowercase()).collect();
    let mut kept = String::new();
    let mut known = std::collections::BTreeMap::new(); // 值名（小写）→ 值
    let mut files = BTreeSet::new(); // 登记过的文件名（小写）
    for line in lines.split_inclusive('\n') {
        if let Some((name, data)) = value(line) {
            let data = string(data).unwrap_or_default();
            if gone.contains(&data.to_lowercase()) {
                continue;
            }
            files.insert(data.to_lowercase());
            known.insert(name.to_lowercase(), data);
        }
        kept.push_str(line);
    }
    let mut added = std::collections::BTreeMap::new(); // 值名 → 文件名
    for entry in std::fs::read_dir(fonts)?.flatten() {
        let Ok(target) = std::fs::read_link(entry.path()) else { continue };
        let Ok(file) = entry.file_name().into_string() else { continue };
        if !target.is_absolute() || files.contains(&file.to_lowercase()) || file.len() > 120 {
            continue;
        }
        let Some(name) = value_name(&full_names(&target)) else { continue };
        // 名字已经是别的文件的（文件夹里真有的那种）让给它；Wine 自己登记的外来字体带着路径，换成我们的
        let taken =
            |name: &str| known.get(&name.to_lowercase()).is_some_and(|d| !d.contains('\\')) || added.contains_key(name);
        let name = if taken(&name) { format!("{file}{SUFFIX}") } else { name };
        if !taken(&name) {
            added.insert(name, file);
        }
    }
    if added.is_empty() && kept == lines {
        return Ok(None);
    }
    let replaced: BTreeSet<_> = added.keys().map(|n| n.to_lowercase()).collect();
    let mut kept = without(&kept, &replaced);
    // 空行隔开下一个键，新的加在它前面
    let blank = kept.len() - kept.trim_end_matches('\n').len();
    let tail = "\n".repeat(blank.saturating_sub(1).max(1));
    kept.truncate(kept.len() - blank);
    if !kept.is_empty() {
        kept.push('\n');
    }
    for (name, file) in &added {
        kept.push_str(&format!("\"{}\"=\"{}\"\n", escape(name), escape(file)));
    }
    let new = match inside {
        Some(range) => format!("{}{kept}{tail}{}", &text[..range.start], &text[range.end..]),
        None => {
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
            format!("{}\n\n[{}] {now}\n{kept}", text.trim_end(), escape(FONTS))
        }
    };
    Ok(Some((new, added.into_keys().collect())))
}

/// 去掉值名在 `names`（小写）里的那几行。`hex:` 那种一条占几行的，后面几行跟着去掉
fn without(lines: &str, names: &BTreeSet<String>) -> String {
    let mut skipping = false;
    lines
        .split_inclusive('\n')
        .filter(|line| {
            if let Some((name, _)) = value(line) {
                skipping = names.contains(&name.to_lowercase());
            } else if !line.starts_with(' ') {
                skipping = false;
            }
            !skipping
        })
        .collect()
}

/// 换掉一个文件：先写在旁边再改名，写到一半断了不会留下半份。
fn replace(path: &Path, text: &str) -> std::io::Result<()> {
    let beside = path.with_extension("reg.keainie");
    let mode = std::fs::metadata(path)?.permissions();
    let done = std::fs::write(&beside, text)
        .and_then(|()| std::fs::set_permissions(&beside, mode))
        .and_then(|()| std::fs::rename(&beside, path));
    if done.is_err() {
        let _ = std::fs::remove_file(&beside);
    }
    done
}

/// 把 Mac 的字体同步进环境的 `drive_c/windows/Fonts` 和注册表。没有注册表文件（环境还没建好）就什么都不做。
/// 只在这个环境的 wineserver 没开着的时候叫。`stamp` 记着上次对的时候注册表文件的修改时间，一样就不再对。
pub fn sync_prefix(prefix: &Path, stamp: &Path) -> std::io::Result<Synced> {
    let system = prefix.join("system.reg");
    let mark = || {
        let modified = std::fs::metadata(&system).and_then(|m| m.modified()).ok()?;
        let since = modified.duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
        Some(format!("{VERSION} {}", since.as_nanos()))
    };
    let Some(now) = mark() else { return Ok(Synced::default()) };
    if std::fs::read_to_string(stamp).is_ok_and(|s| s == now) {
        return Ok(Synced::default());
    }
    let fonts = prefix.join("drive_c/windows/Fonts");
    let mut done = sync(&fonts, &mac_fonts())?;
    if let Some((text, registered)) = register(&std::fs::read_to_string(&system)?, &fonts, &done.removed)? {
        // 先去掉 Wine 记着的同名的，再登记：断在中间，下次再对一遍就好；反过来断了，Wine 会把刚登记的删掉
        let user = prefix.join("user.reg");
        if let Ok(old) = std::fs::read_to_string(&user) {
            if let Some(range) = section(&old, EXTERNAL) {
                let ours = registered.iter().map(|n| n.to_lowercase()).collect();
                let lines = without(&old[range.clone()], &ours);
                if lines.len() != range.len() {
                    replace(&user, &format!("{}{lines}{}", &old[..range.start], &old[range.end..]))?;
                }
            }
        }
        replace(&system, &text)?;
        done.registered = registered;
    }
    std::fs::write(stamp, mark().unwrap_or(now))?;
    Ok(done)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(tag: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("keainie-fonts-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    #[test]
    fn this_mac_has_fonts() {
        let fonts = mac_fonts();
        // 系统自带的字体一定有，都是存在的绝对路径；有中文字体
        assert!(fonts.len() > 50, "{}", fonts.len());
        assert!(fonts.iter().all(|f| f.is_absolute() && f.is_file()), "{fonts:?}");
        assert!(fonts.iter().any(|f| f.starts_with("/System/Library/Fonts")));
        assert!(fonts.iter().any(|f| f.file_name().is_some_and(|n| n.to_string_lossy().contains("Hiragino Sans GB"))));
        assert!(fonts.windows(2).all(|w| w[0] < w[1]));
    }

    #[test]
    fn sync_links_fonts_and_keeps_real_files() {
        let root = tmp("sync");
        let mac = root.join("mac");
        std::fs::create_dir_all(&mac).unwrap();
        for f in ["A.ttc", "B.ttf", "Real.ttf"] {
            std::fs::write(mac.join(f), b"font").unwrap();
        }
        let fonts = root.join("prefix/drive_c/windows/Fonts");
        std::fs::create_dir_all(&fonts).unwrap();
        std::fs::write(fonts.join("Real.ttf"), b"user's own").unwrap();
        // 上次链的、现在没了的
        std::os::unix::fs::symlink(mac.join("Gone.ttf"), fonts.join("Gone.ttf")).unwrap();
        // 环境里面的相对链接不是我们放的，不动
        std::os::unix::fs::symlink("Nowhere.ttf", fonts.join("Relative.ttf")).unwrap();
        let files = vec![mac.join("A.ttc"), mac.join("B.ttf"), mac.join("Real.ttf"), mac.join("Missing.ttf")];
        let done = sync(&fonts, &files).unwrap();
        assert_eq!(done.linked, vec!["A.ttc", "B.ttf"]);
        assert_eq!(done.removed, vec!["Gone.ttf"]);
        assert_eq!(std::fs::read(fonts.join("A.ttc")).unwrap(), b"font");
        assert_eq!(std::fs::read_link(fonts.join("B.ttf")).unwrap(), mac.join("B.ttf"));
        assert_eq!(std::fs::read(fonts.join("Real.ttf")).unwrap(), b"user's own");
        assert!(fonts.join("Relative.ttf").symlink_metadata().is_ok());
        assert!(!fonts.join("Missing.ttf").symlink_metadata().is_ok());
        // 再来一遍什么都不做
        assert_eq!(sync(&fonts, &files).unwrap(), Synced::default());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn prefix_without_registry_is_left_alone() {
        let root = tmp("empty");
        assert_eq!(sync_prefix(&root, &root.join("stamp")).unwrap(), Synced::default());
        assert!(!root.join("drive_c").exists());
        assert!(!root.join("stamp").exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    /// 一个字体文件，里面几种字体，各有一个英文全名（Windows 平台）和一个别的语言的
    fn font(names: &[&str]) -> Vec<u8> {
        let utf16 = |s: &str| s.encode_utf16().flat_map(u16::to_be_bytes).collect::<Vec<u8>>();
        let mut tables = Vec::new();
        let faces = names.len();
        let start = if faces > 1 { 12 + 4 * faces } else { 0 };
        let first_name = start + faces * 28;
        let mut offsets = Vec::new();
        let mut names_at = first_name;
        let mut strings = Vec::new();
        for (i, name) in names.iter().enumerate() {
            let (other, english) = (utf16("別的"), utf16(name));
            let mut table = Vec::new();
            for v in [0u16, 2, 30] {
                table.extend(v.to_be_bytes());
            }
            for v in
                [3u16, 1, 0x411, 4, other.len() as u16, 0, 3, 1, 0x409, 4, english.len() as u16, other.len() as u16]
            {
                table.extend(v.to_be_bytes());
            }
            table.extend(other);
            table.extend(english);
            offsets.push((start + i * 28) as u32);
            tables.extend(0x0001_0000u32.to_be_bytes());
            tables.extend([0, 1, 0, 0, 0, 0, 0, 0]);
            tables.extend(b"name");
            for v in [0u32, names_at as u32, table.len() as u32] {
                tables.extend(v.to_be_bytes());
            }
            names_at += table.len();
            strings.extend(table);
        }
        let mut file = Vec::new();
        if faces > 1 {
            file.extend(b"ttcf\0\x01\0\0");
            file.extend((faces as u32).to_be_bytes());
            offsets.iter().for_each(|o| file.extend(o.to_be_bytes()));
        }
        file.extend(tables);
        file.extend(strings);
        file
    }

    #[test]
    fn reads_the_names_inside_a_font_file() {
        let root = tmp("names");
        let one = root.join("one.ttf");
        std::fs::write(&one, font(&["Arial"])).unwrap();
        assert_eq!(full_names(&one), vec!["Arial"]);
        let many = root.join("many.ttc");
        std::fs::write(&many, font(&["Didot", "Didot Bold", "Didot"])).unwrap();
        assert_eq!(full_names(&many), vec!["Didot", "Didot Bold"]);
        // 截短的、不是字体的
        let whole = font(&["Didot", "Didot Bold"]);
        for len in 0..whole.len() {
            std::fs::write(&many, &whole[..len]).unwrap();
            full_names(&many);
        }
        std::fs::write(&one, b"not a font at all, just some text").unwrap();
        assert!(full_names(&one).is_empty());
        assert_eq!(value_name(&["A".into(), "B".into()]).unwrap(), "A & B (TrueType)");
        assert_eq!(value_name(&["x".repeat(63), "B".into()]).unwrap(), format!("{} (TrueType)", "x".repeat(63)));
        assert_eq!(value_name(&["x".repeat(64)]), None);
        assert_eq!(value_name(&[]), None);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Wine 登记过的样子：外来字体带着路径，两份注册表里都有
    const SYSTEM: &str = r#"WINE REGISTRY Version 2
;; All keys relative to \\Machine

[Software\\Microsoft\\Windows NT\\CurrentVersion\\FontSubstitutes] 1797981345
"Helv"="MS Sans Serif"

[Software\\Microsoft\\Windows NT\\CurrentVersion\\Fonts] 1797981345
#time=1dd926a5f7370c2
"Arial (TrueType)"="\\??\\unix\\System\\Arial.ttf"
"Courier"="coure.fon"
"Didot (TrueType)"="\\??\\unix\\System\\Didot.ttc"
"Real (TrueType)"="real.ttf"

[Software\\Microsoft\\Windows NT\\CurrentVersion\\Fonts\\Sub] 1797981345
"Arial (TrueType)"="other"
"#;
    const USER: &str = r#"WINE REGISTRY Version 2

[Software\\Wine\\Fonts\\External Fonts] 1797981345
#time=1dd926a5f73713a
"Arial (TrueType)"="\\??\\unix\\System\\Arial.ttf"
"Didot (TrueType)"="\\??\\unix\\System\\Didot.ttc"

[Software\\Wine\\Mac Driver] 1796992601
"RetinaMode"="y"
"#;

    #[test]
    fn linked_fonts_are_registered_the_way_windows_does() {
        let root = tmp("register");
        let mac = root.join("mac");
        let fonts = root.join("Fonts");
        std::fs::create_dir_all(&mac).unwrap();
        std::fs::create_dir_all(&fonts).unwrap();
        let link = |file: &str, names: &[&str]| {
            std::fs::write(mac.join(file), font(names)).unwrap();
            std::os::unix::fs::symlink(mac.join(file), fonts.join(file)).unwrap();
        };
        link("Arial.ttf", &["Arial"]);
        link("Didot.ttc", &["Didot", "Didot Bold"]);
        link("Same.ttf", &["Real"]); // 名字是别人的
        link("冬青黑体.ttc", &["Hiragino \"GB\""]);
        link("Broken.ttf", &["x"]);
        std::fs::write(mac.join("Broken.ttf"), b"not a font").unwrap();
        std::fs::write(fonts.join("real.ttf"), font(&["Real"])).unwrap();

        let (text, names) = register(SYSTEM, &fonts, &[]).unwrap().unwrap();
        assert_eq!(
            names,
            ["Arial (TrueType)", "Didot & Didot Bold (TrueType)", "Hiragino \"GB\" (TrueType)", "Same.ttf (TrueType)"]
        );
        let lines: Vec<_> = text[section(&text, FONTS).unwrap()].lines().collect();
        assert_eq!(
            lines,
            [
                "#time=1dd926a5f7370c2",
                r#""Courier"="coure.fon""#,
                r#""Didot (TrueType)"="\\??\\unix\\System\\Didot.ttc""#,
                r#""Real (TrueType)"="real.ttf""#,
                r#""Arial (TrueType)"="Arial.ttf""#,
                r#""Didot & Didot Bold (TrueType)"="Didot.ttc""#,
                r#""Hiragino \"GB\" (TrueType)"="\x51ac\x9752\x9ed1\x4f53.ttc""#,
                r#""Same.ttf (TrueType)"="Same.ttf""#,
                "",
            ]
        );
        // 别的键一个字不动，再来一遍没有要改的
        assert_eq!(text[..section(&text, FONTS).unwrap().start], SYSTEM[..section(SYSTEM, FONTS).unwrap().start]);
        assert!(text.ends_with(&SYSTEM[section(SYSTEM, FONTS).unwrap().end..]));
        assert_eq!(register(&text, &fonts, &[]).unwrap(), None);
        // 链接没了的去掉
        std::fs::remove_file(fonts.join("Arial.ttf")).unwrap();
        let (text, names) = register(&text, &fonts, &["Arial.ttf".into()]).unwrap().unwrap();
        assert!(names.is_empty() && !text.contains(r#"="Arial.ttf""#) && text.contains(r#"="Didot.ttc""#));
        // 没有这个键的补一个
        let (text, names) = register("WINE REGISTRY Version 2\n", &fonts, &[]).unwrap().unwrap();
        assert_eq!(names.len(), 3); // 这回没有别人的 Real，Same.ttf 用自己的名字
        assert!(text.contains("\n\n[Software\\\\Microsoft\\\\Windows NT\\\\CurrentVersion\\\\Fonts] "));
        assert!(text.contains(r#""Real (TrueType)"="Same.ttf""#));
        assert_eq!(register(&text, &fonts, &[]).unwrap(), None);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_whole_prefix_is_synced_once() {
        let root = tmp("stamp");
        let prefix = root.join("prefix");
        std::fs::create_dir_all(&prefix).unwrap();
        let (system, user, stamp) = (prefix.join("system.reg"), prefix.join("user.reg"), root.join("stamp"));
        std::fs::write(&system, SYSTEM).unwrap();
        std::fs::write(&user, USER).unwrap();
        let first = sync_prefix(&prefix, &stamp).unwrap();
        assert!(first.linked.len() > 50);
        assert!(first.registered.len() > 50, "{:?}", first.registered);
        assert!(first.registered.contains(&"Arial (TrueType)".to_string()));
        // Wine 记着的外来字体里，我们登记了的去掉，别的留着；别的键不动
        let left = std::fs::read_to_string(&user).unwrap();
        assert!(!left.contains(r#""Arial (TrueType)""#) && left.contains(r#""RetinaMode"="y""#), "{left}");
        assert!(
            left.contains("[Software\\\\Wine\\\\Fonts\\\\External Fonts]") && left.contains("#time=1dd926a5f73713a")
        );
        let fonts = prefix.join("drive_c/windows/Fonts");
        let one = fonts.join(&first.linked[0]);
        std::fs::remove_file(&one).unwrap();
        // 注册表没动：不再对
        assert_eq!(sync_prefix(&prefix, &stamp).unwrap(), Synced::default());
        assert!(one.symlink_metadata().is_err());
        // 注册表重写了：再对一遍，只补少的那一个，登记过的不再登记
        let later = std::time::SystemTime::now() + std::time::Duration::from_secs(5);
        std::fs::File::options().write(true).open(&system).unwrap().set_modified(later).unwrap();
        let again = sync_prefix(&prefix, &stamp).unwrap();
        assert_eq!((again.linked, again.registered.len()), (vec![first.linked[0].clone()], 0));
        // 以前的做法对过的（只链了、没登记）：注册表没动也再对
        std::fs::write(&system, SYSTEM).unwrap();
        let nanos = std::fs::metadata(&system).unwrap().modified().unwrap().duration_since(std::time::UNIX_EPOCH);
        std::fs::write(&stamp, nanos.unwrap().as_nanos().to_string()).unwrap();
        assert_eq!(sync_prefix(&prefix, &stamp).unwrap().registered.len(), first.registered.len());
        let _ = std::fs::remove_dir_all(&root);
    }
}
