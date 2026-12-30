//! Windows 快捷方式（.lnk）：读出目标路径、参数和工作目录（B50c，ADR 0053）。
//!
//! 按微软公开的 [MS-SHLLINK] 规范净室实现，只读这几项：文件头（ShellLinkHeader）、LinkInfo 里的本地路径
//! （LocalBasePath + CommonPathSuffix，有 Unicode 版时用 Unicode 版）、StringData 里的相对路径、工作目录、参数和图标。
//! ExtraData 只认单独给目标的 EnvironmentVariableDataBlock。不解析 IDList 和 MSI 的通告式快捷方式。
//! 文件来自用户下载的东西，属于不可信的数据：每次读都检查边界，读不懂就报错，不会越界或者 panic。

use std::io::Read;
use std::path::{Path, PathBuf};

use anyhow::Result;
use serde::Serialize;

/// 读快捷方式出错时说的话（ADR 0213 第二十三轮）。keainie_core 拿不到语言文件：默认是中文原文，
/// 命令行打印出错时取好用户语言的字，照 [`LnkError::say`] 说（`texts::error_text`）。`%@` 用 [`crate::runlog::fill`] 填
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Words {
    pub read_failed: String,
    pub unexpected_size: String,
    pub too_large: String,
    pub invalid: String,
}

impl Default for Words {
    fn default() -> Self {
        let owned = |s: &str| s.to_string();
        Self {
            read_failed: owned("读不了 %@"),
            unexpected_size: owned("%1$@ 有 %2$@ 字节，不像快捷方式"),
            too_large: owned("快捷方式超过 %@ 字节"),
            invalid: owned("不是 Windows 快捷方式，或者文件损坏了"),
        }
    }
}

/// 读快捷方式的出错。[`read`]、[`parse`] 在别处被调用 140 处，一路传到打开文件、诊断：出错带类型，
/// 打印的地方在出错链里找到它，再照用户的语言说（和 [`crate::winpath::WinpathError`] 一样，ADR 0260）
#[derive(Debug)]
pub enum LnkError {
    /// 打不开、读不了；`source` 是 Mac 说的原因，出错链里跟在后面
    Read { path: PathBuf, source: std::io::Error },
    /// 文件比 [`MAX_SIZE`] 大
    UnexpectedSize { path: PathBuf, len: u64 },
    /// 内存里给的比 [`MAX_SIZE`] 大
    TooLarge,
    /// 不是快捷方式，或者坏了
    Invalid,
}

impl LnkError {
    /// 照 `words` 说这个出错（不带 Mac 说的原因）
    pub fn say(&self, words: &Words) -> String {
        use crate::runlog::fill;
        match self {
            Self::Read { path, .. } => fill(&words.read_failed, &[&path.display().to_string()]),
            Self::UnexpectedSize { path, len } => {
                fill(&words.unexpected_size, &[&path.display().to_string(), &len.to_string()])
            }
            Self::TooLarge => fill(&words.too_large, &[&MAX_SIZE.to_string()]),
            Self::Invalid => words.invalid.clone(),
        }
    }
}

impl std::fmt::Display for LnkError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.say(&Words::default()))
    }
}

impl std::error::Error for LnkError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Read { source, .. } => Some(source),
            _ => None,
        }
    }
}

/// 快捷方式文件最大 1 MB（正常的只有几百字节）。
const MAX_SIZE: u64 = 1 << 20;
const HEADER_SIZE: usize = 0x4C;
const LINK_CLSID: [u8; 16] = [0x01, 0x14, 0x02, 0, 0, 0, 0, 0, 0xC0, 0, 0, 0, 0, 0, 0, 0x46];

// LinkFlags
const HAS_ID_LIST: u32 = 0x1;
const HAS_LINK_INFO: u32 = 0x2;
const HAS_NAME: u32 = 0x4;
const HAS_RELATIVE_PATH: u32 = 0x8;
const HAS_WORKING_DIR: u32 = 0x10;
const HAS_ARGUMENTS: u32 = 0x20;
const HAS_ICON_LOCATION: u32 = 0x40;
const IS_UNICODE: u32 = 0x80;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Shortcut {
    /// 目标的 Windows 路径。环境块给的变量由调用方按目标环境展开。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    /// 相对于快捷方式所在文件夹的路径（没有完整路径时用）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub relative_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub working_dir: Option<String>,
    /// 参数，是一整个命令行字符串（Windows 的写法），用 [`split_args`] 拆开。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub arguments: Option<String>,
    /// 图标在哪个文件里（`.ico`、exe、dll，可能带 `%ProgramFiles%` 这样的变量）。没写的用目标自己的。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// 那个文件里的第几个图标（从 0 起）；负的是资源编号。
    #[serde(skip_serializing_if = "is_zero")]
    pub icon_index: i32,
}

fn is_zero(n: &i32) -> bool {
    *n == 0
}

pub fn read(path: &Path) -> Result<Shortcut> {
    let unreadable = |source| LnkError::Read { path: path.to_path_buf(), source };
    let file = std::fs::File::open(path).map_err(unreadable)?;
    // 查大小出错以前只有 Mac 的原因，现在和打不开一样说是哪个文件
    let len = file.metadata().map_err(unreadable)?.len();
    if len > MAX_SIZE {
        return Err(LnkError::UnexpectedSize { path: path.to_path_buf(), len }.into());
    }
    // 即使读取时文件还在增长，也只多读一个字节来判断是否超限。
    let mut bytes = Vec::with_capacity(len as usize);
    file.take(MAX_SIZE + 1).read_to_end(&mut bytes).map_err(unreadable)?;
    parse(&bytes)
}

pub fn parse(data: &[u8]) -> Result<Shortcut> {
    if data.len() > MAX_SIZE as usize {
        return Err(LnkError::TooLarge.into());
    }
    let bad = || anyhow::Error::from(LnkError::Invalid);
    if data.len() < HEADER_SIZE || u32_at(data, 0) != Some(HEADER_SIZE as u32) || data[4..20] != LINK_CLSID {
        return Err(bad());
    }
    let flags = u32_at(data, 0x14).ok_or_else(bad)?;
    let mut pos = HEADER_SIZE;
    if flags & HAS_ID_LIST != 0 {
        let size = u16_at(data, pos).ok_or_else(bad)? as usize;
        pos = pos.checked_add(2 + size).filter(|p| *p <= data.len()).ok_or_else(bad)?;
    }
    let icon_index = u32_at(data, 0x38).ok_or_else(bad)? as i32;
    let mut s = Shortcut { icon_index, ..Shortcut::default() };
    if flags & HAS_LINK_INFO != 0 {
        let size = u32_at(data, pos).ok_or_else(bad)? as usize;
        let end = pos.checked_add(size).filter(|e| *e <= data.len()).ok_or_else(bad)?;
        s.target = link_info_path(&data[pos..end]);
        pos = end;
    }
    let unicode = flags & IS_UNICODE != 0;
    for flag in [HAS_NAME, HAS_RELATIVE_PATH, HAS_WORKING_DIR, HAS_ARGUMENTS, HAS_ICON_LOCATION] {
        if flags & flag == 0 {
            continue;
        }
        let count = u16_at(data, pos).ok_or_else(bad)? as usize;
        let bytes = if unicode { count * 2 } else { count };
        let start = pos + 2;
        let end = start.checked_add(bytes).filter(|e| *e <= data.len()).ok_or_else(bad)?;
        let text = if unicode { utf16(&data[start..end]) } else { ansi(&data[start..end]) };
        // 有的程序（包括 Wine）把结尾的 NUL 也算进长度
        let text = text.trim_end_matches('\0').to_string();
        let slot = match flag {
            HAS_RELATIVE_PATH => &mut s.relative_path,
            HAS_WORKING_DIR => &mut s.working_dir,
            HAS_ARGUMENTS => &mut s.arguments,
            HAS_ICON_LOCATION => &mut s.icon,
            _ => &mut None,
        };
        if !text.is_empty() {
            *slot = Some(text);
        }
        pos = end;
    }
    // [MS-SHLLINK] 2.1.1、2.5.4。只补没有 IDList、本地路径、相对路径和安装器描述符的情形。
    // 多种目标冲突时怎么挑，等真机答复，已有路径的处理不变。
    const HAS_EXP_STRING: u32 = 0x200;
    const HAS_DARWIN_ID: u32 = 0x1000;
    let other = HAS_ID_LIST | HAS_LINK_INFO | HAS_RELATIVE_PATH | HAS_DARWIN_ID;
    if flags & HAS_EXP_STRING != 0 && flags & other == 0 {
        s.target = environment_target(data.get(pos..).ok_or_else(bad)?);
    }
    Ok(s)
}

// [MS-SHLLINK] 2.5、2.5.4。每块开头是含头的长度。固定的两段分别是 260 字节和
// 260 个 UTF-16 单元。代码页不明时只取纯 ASCII，不能拿替换字符去找另一个程序。
fn environment_target(mut rest: &[u8]) -> Option<String> {
    let mut target = None;
    loop {
        let size = u32_at(rest, 0)? as usize;
        if size < 4 {
            return target;
        }
        let block = rest.get(..size)?;
        rest = rest.get(size..)?;
        if u32_at(block, 4)? != 0xa000_0001 {
            continue;
        }
        if size != 0x314 || target.is_some() {
            return None;
        }
        let path = if u16_at(block, 268)? != 0 {
            let units: Vec<_> = block[268..].as_chunks::<2>().0.iter().map(|v| u16::from_le_bytes(*v)).collect();
            String::from_utf16(&units[..units.iter().position(|v| *v == 0)?]).ok()?
        } else {
            let ansi = &block[8..268];
            let bytes = &ansi[..ansi.iter().position(|b| *b == 0)?];
            if !bytes.is_ascii() {
                return None;
            }
            std::str::from_utf8(bytes).ok()?.to_owned()
        };
        if path.is_empty() || path.chars().any(char::is_control) {
            return None;
        }
        target = Some(path);
    }
}

/// LinkInfo 结构里的本地路径：LocalBasePath + CommonPathSuffix。只有网络路径或者读不懂时返回 None。
fn link_info_path(li: &[u8]) -> Option<String> {
    let header = u32_at(li, 4)? as usize;
    let flags = u32_at(li, 8)?;
    // VolumeIDAndLocalBasePath
    if flags & 1 == 0 || header < 0x1C {
        return None;
    }
    let (base, suffix) = if header >= 0x24 {
        let (b, s) = (u32_at(li, 0x1C)? as usize, u32_at(li, 0x20)? as usize);
        (cstr16(li, b)?, cstr16(li, s).unwrap_or_default())
    } else {
        (cstr8(li, u32_at(li, 0x10)? as usize)?, cstr8(li, u32_at(li, 0x18)? as usize).unwrap_or_default())
    };
    let path = base + &suffix;
    (!path.is_empty()).then_some(path)
}

fn u16_at(d: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(d.get(at..at.checked_add(2)?)?.try_into().ok()?))
}

fn u32_at(d: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(d.get(at..at.checked_add(4)?)?.try_into().ok()?))
}

/// 以 NUL 结尾的单字节字符串（系统代码页；这里按 UTF-8 读，读不懂的字符换成 �）。
fn cstr8(d: &[u8], at: usize) -> Option<String> {
    let rest = d.get(at..)?;
    let end = rest.iter().position(|b| *b == 0)?;
    Some(ansi(&rest[..end]))
}

/// 以 NUL 结尾的 UTF-16LE 字符串。
fn cstr16(d: &[u8], at: usize) -> Option<String> {
    let rest = d.get(at..)?;
    let units: Vec<u16> =
        rest.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).take_while(|u| *u != 0).collect();
    // 没有结尾的 NUL 就是坏的
    if units.len() * 2 + 2 > rest.len() {
        return None;
    }
    Some(String::from_utf16_lossy(&units))
}

fn utf16(d: &[u8]) -> String {
    let units: Vec<u16> = d.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
    String::from_utf16_lossy(&units)
}

fn ansi(d: &[u8]) -> String {
    String::from_utf8_lossy(d).into_owned()
}

/// 按 Windows 程序拆命令行的规则（CommandLineToArgvW）把一个命令行拆成参数：空格和制表符分隔，双引号里的空白不分隔；
/// 2n 个反斜杠加引号 → n 个反斜杠，引号起开关作用；2n+1 个反斜杠加引号 → n 个反斜杠和一个字面引号；其他反斜杠照原样。
pub fn split_args(line: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut cur = String::new();
    let mut in_arg = false;
    let mut quoted = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' => {
                let mut n = 1;
                while chars.peek() == Some(&'\\') {
                    chars.next();
                    n += 1;
                }
                in_arg = true;
                if chars.peek() == Some(&'"') {
                    cur.extend(std::iter::repeat_n('\\', n / 2));
                    if n % 2 == 1 {
                        chars.next();
                        cur.push('"');
                    }
                } else {
                    cur.extend(std::iter::repeat_n('\\', n));
                }
            }
            '"' => {
                in_arg = true;
                // 引号里连着两个引号算一个字面引号
                if quoted && chars.peek() == Some(&'"') {
                    chars.next();
                    cur.push('"');
                } else {
                    quoted = !quoted;
                }
            }
            ' ' | '\t' if !quoted => {
                if in_arg {
                    args.push(std::mem::take(&mut cur));
                    in_arg = false;
                }
            }
            c => {
                in_arg = true;
                cur.push(c);
            }
        }
    }
    if in_arg {
        args.push(cur);
    }
    args
}

#[cfg(test)]
mod tests {
    use super::*;

    fn u16s(s: &str) -> Vec<u8> {
        s.encode_utf16().flat_map(|u| u.to_le_bytes()).collect()
    }

    /// 按规范拼一个快捷方式：可选 IDList、LinkInfo（ANSI 或 Unicode 路径）、StringData。
    fn build(target: Option<&str>, unicode_info: bool, strings: &[(u32, &str)], unicode: bool) -> Vec<u8> {
        let mut flags = HAS_ID_LIST;
        if target.is_some() {
            flags |= HAS_LINK_INFO;
        }
        if unicode {
            flags |= IS_UNICODE;
        }
        for (f, _) in strings {
            flags |= f;
        }
        let mut d = vec![0u8; HEADER_SIZE];
        d[0..4].copy_from_slice(&(HEADER_SIZE as u32).to_le_bytes());
        d[4..20].copy_from_slice(&LINK_CLSID);
        d[0x14..0x18].copy_from_slice(&flags.to_le_bytes());
        // 随便一段 IDList
        d.extend_from_slice(&6u16.to_le_bytes());
        d.extend_from_slice(&[4, 0, 0xAA, 0xBB, 0, 0]);
        if let Some(t) = target {
            let header: u32 = if unicode_info { 0x24 } else { 0x1C };
            let volume = [0x10u8, 0, 0, 0, 3, 0, 0, 0, 0, 0, 0, 0, 0x10, 0, 0, 0];
            let mut body = Vec::new();
            body.extend_from_slice(&volume);
            let vol_off = header;
            let base_off = vol_off + volume.len() as u32;
            body.extend_from_slice(t.as_bytes());
            body.push(0);
            let suffix_off = header + body.len() as u32;
            body.push(0);
            let (mut ubase, mut usuffix) = (0, 0);
            if unicode_info {
                ubase = header + body.len() as u32;
                body.extend(u16s(t));
                body.extend([0, 0]);
                usuffix = header + body.len() as u32;
                body.extend([0, 0]);
            }
            let size = header + body.len() as u32;
            for v in [size, header, 1, vol_off, base_off, 0, suffix_off] {
                d.extend_from_slice(&v.to_le_bytes());
            }
            if unicode_info {
                d.extend_from_slice(&ubase.to_le_bytes());
                d.extend_from_slice(&usuffix.to_le_bytes());
            }
            d.extend(body);
        }
        let mut sorted = strings.to_vec();
        sorted.sort_by_key(|(f, _)| *f);
        for (_, s) in sorted {
            if unicode {
                let with_nul = format!("{s}\0");
                d.extend_from_slice(&(with_nul.encode_utf16().count() as u16).to_le_bytes());
                d.extend(u16s(&with_nul));
            } else {
                d.extend_from_slice(&(s.len() as u16).to_le_bytes());
                d.extend_from_slice(s.as_bytes());
            }
        }
        d.extend_from_slice(&0u32.to_le_bytes());
        d
    }

    #[test]
    fn reads_which_icon() {
        let strings = [(HAS_ARGUMENTS, "-a"), (HAS_ICON_LOCATION, r"%ProgramFiles%\App\图标.ico")];
        let mut d = build(Some(r"C:\a.exe"), true, &strings, true);
        d[0x38..0x3c].copy_from_slice(&(-101i32).to_le_bytes());
        let s = parse(&d).unwrap();
        assert_eq!((s.icon.as_deref(), s.icon_index), (Some(r"%ProgramFiles%\App\图标.ico"), -101));
        assert_eq!(s.arguments.as_deref(), Some("-a"));
        let s = parse(&build(Some(r"C:\a.exe"), false, &[], false)).unwrap();
        assert_eq!((s.icon, s.icon_index), (None, 0));
    }

    #[test]
    fn reads_target_working_dir_and_arguments() {
        let d = build(
            Some(r"C:\Program Files (x86)\Steam\steam.exe"),
            false,
            &[(HAS_NAME, ""), (HAS_WORKING_DIR, r"C:\Program Files (x86)\Steam"), (HAS_ARGUMENTS, "-silent")],
            true,
        );
        let s = parse(&d).unwrap();
        assert_eq!(s.target.as_deref(), Some(r"C:\Program Files (x86)\Steam\steam.exe"));
        assert_eq!(s.working_dir.as_deref(), Some(r"C:\Program Files (x86)\Steam"));
        assert_eq!(s.arguments.as_deref(), Some("-silent"));
        assert_eq!(s.relative_path, None);
    }

    #[test]
    fn prefers_unicode_paths_and_reads_ansi_strings() {
        let d = build(Some(r"D:\游戏\启动.exe"), true, &[(HAS_RELATIVE_PATH, r"..\game.exe")], false);
        let s = parse(&d).unwrap();
        assert_eq!(s.target.as_deref(), Some(r"D:\游戏\启动.exe"));
        assert_eq!(s.relative_path.as_deref(), Some(r"..\game.exe"));
    }

    #[test]
    fn first_hour_extra_data() -> Result<()> {
        // [MS-SHLLINK] 2.5.4。未知块按长度跳过；ANSI 和 Unicode 各有自己的边界。
        let mut data = build(None, false, &[], true);
        data[0x15] |= 2;
        data.truncate(data.len() - 4);
        data.extend([8, 0, 0, 0, 42, 0, 0, 0]);
        let at = data.len();
        data.extend([0x14, 3, 0, 0, 1, 0, 0, 0xa0]);
        data.extend(br"%APPDATA%\tool.exe");
        data.resize(at + 0x314 + 4, 0);
        assert_eq!(parse(&data)?.target, None);
        data[0x14] &= !1;
        data.drain(HEADER_SIZE..HEADER_SIZE + 8);
        let at = at - 8;
        assert_eq!(parse(&data)?.target.as_deref(), Some(r"%APPDATA%\tool.exe"));
        for n in at..data.len() {
            assert_eq!(parse(&data[..n])?.target, None);
        }
        data[at + 268..at + 0x314].fill(65);
        assert_eq!(parse(&data)?.target, None);
        data[at + 268..at + 0x314].fill(0);
        data[at + 8..at + 268].fill(65);
        assert_eq!(parse(&data)?.target, None);
        data[at..at + 4].fill(255);
        assert_eq!(parse(&data)?.target, None);
        Ok(())
    }

    #[test]
    fn no_link_info_means_no_target() {
        let s = parse(&build(None, false, &[(HAS_ARGUMENTS, "/x")], true)).unwrap();
        assert_eq!(s.target, None);
        assert_eq!(s.arguments.as_deref(), Some("/x"));
    }

    #[test]
    fn damaged_files_are_errors_not_panics() {
        let d = build(Some(r"C:\a\b.exe"), true, &[(HAS_WORKING_DIR, r"C:\a"), (HAS_ARGUMENTS, "x y")], true);
        assert!(parse(b"not a link").is_err());
        for n in 0..d.len() {
            let _ = parse(&d[..n]);
        }
        for i in 0..d.len() {
            for v in [0x00, 0xFF, 0x7F] {
                let mut m = d.clone();
                m[i] = v;
                let _ = parse(&m);
            }
        }
    }

    /// 快捷方式的 4 种出错都带类型、照给的字说（ADR 0213 第二十三轮、ADR 0260）：中文和以前一字不差，Mac 说的原因跟在出错链里
    #[test]
    fn shortcut_errors_have_a_type_and_follow_words() {
        let root = std::env::temp_dir().join(format!("keainie-lnk-words-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let kind = |error: anyhow::Error| error.downcast::<LnkError>().unwrap();
        // 读不了：不在的文件，原因跟在后面
        let missing = root.join("missing.lnk");
        let error = kind(read(&missing).unwrap_err());
        assert_eq!(error.to_string(), format!("读不了 {}", missing.display()));
        assert!(std::error::Error::source(&error).is_some());
        // 太大：文件超过 1 MB
        let big = root.join("big.lnk");
        std::fs::write(&big, vec![0u8; MAX_SIZE as usize + 1]).unwrap();
        let error = kind(read(&big).unwrap_err());
        assert_eq!(error.to_string(), format!("{} 有 {} 字节，不像快捷方式", big.display(), MAX_SIZE + 1));
        // 内存里的太大、坏的
        let error = kind(parse(&vec![0u8; MAX_SIZE as usize + 1]).unwrap_err());
        assert_eq!(error.to_string(), format!("快捷方式超过 {MAX_SIZE} 字节"));
        let error = kind(parse(b"not a link").unwrap_err());
        assert_eq!(error.to_string(), "不是 Windows 快捷方式，或者文件损坏了");
        // 照给的字说：换了字就照新的说，路径、大小填在对的地方
        let words = Words {
            read_failed: "R %@".into(),
            unexpected_size: "S %2$@ %1$@".into(),
            too_large: "T %@".into(),
            invalid: "I".into(),
        };
        assert_eq!(kind(read(&missing).unwrap_err()).say(&words), format!("R {}", missing.display()));
        assert_eq!(kind(read(&big).unwrap_err()).say(&words), format!("S {} {}", MAX_SIZE + 1, big.display()));
        assert_eq!(kind(parse(&vec![0u8; MAX_SIZE as usize + 1]).unwrap_err()).say(&words), format!("T {MAX_SIZE}"));
        assert_eq!(kind(parse(b"x").unwrap_err()).say(&words), "I");
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn memory_input_obeys_the_file_size_limit() {
        let mut data = build(None, false, &[], false);
        data.resize(MAX_SIZE as usize, 0);
        assert!(parse(&data).is_ok());
        data.push(0);
        assert!(parse(&data).is_err());
    }

    #[test]
    fn keeps_100000_shortcut_arguments() {
        let mut state = 0x4c4e4b_u32;
        for _ in 0..100_000 {
            state = state.wrapping_mul(1664525).wrapping_add(1013904223);
            let value = format!("/id={state:08x}");
            let data = build(None, false, &[(HAS_ARGUMENTS, &value)], state & 1 == 0);
            assert_eq!(parse(&data).unwrap().arguments.as_deref(), Some(value.as_str()));
        }
    }

    #[test]
    fn splits_like_windows() {
        assert_eq!(split_args(""), Vec::<String>::new());
        assert_eq!(split_args("第一\u{3000}项\t第二\u{a0}项"), ["第一\u{3000}项", "第二\u{a0}项"]);
        assert_eq!(split_args(r#""中文 & 50% ^ O'Brien" "a\"b""#), ["中文 & 50% ^ O'Brien", "a\"b"]);
        assert_eq!(split_args("  -a  b "), ["-a", "b"]);
        assert_eq!(split_args(r#"-path "C:\Program Files\x" -n"#), ["-path", r"C:\Program Files\x", "-n"]);
        assert_eq!(split_args(r#"a\\"b c" d"#), [r"a\b c", "d"]);
        assert_eq!(split_args(r#"a\"b"#), [r#"a"b"#]);
        assert_eq!(split_args(r"C:\dir\ x"), [r"C:\dir\", "x"]);
        assert_eq!(split_args(r#""""#), [""]);
        assert_eq!(split_args(r#""a""b""#), [r#"a"b"#]);
    }
}
