//! 读 Windows 注册表文件（.reg），给人看导入后会改什么（B50c，ADR 0061）。
//!
//! 只做预览，导入交给 Wine 的 `reg import`。格式按微软公开的说明自己实现：
//! 第一行是 `Windows Registry Editor Version 5.00`（多为 UTF-16）或 `REGEDIT4`（本地代码页）；
//! `[键]` 新建或打开键，`[-键]` 删除键和下面的所有内容；`"名字"=值`、`@=值`（默认值）设值，`"名字"=-` 删值。
//! 值：`"字符串"`、`dword:十六进制`、`hex:字节`、`hex(类型):字节`；行尾的 `\` 接下一行。
//! 文件是不可信的输入：坏行只记下来，不 panic。

use std::io::Read;
use std::path::Path;

use anyhow::{bail, Context, Result};
use serde::Serialize;

use crate::sha256;

/// 预览里最多列多少行。
const MAX_LINES: usize = 40;

/// 预览和导入同用原有的 16 MiB 限额。在读取时执行，文件变大也只能多读一个字节。
const MAX_REG_BYTES: usize = 16 << 20;

pub fn read_file(path: &Path) -> Result<Vec<u8>> {
    let file = std::fs::File::open(path)?;
    let meta = file.metadata()?;
    if !meta.is_file() {
        bail!("需要普通的注册表文件");
    }
    if meta.len() > MAX_REG_BYTES as u64 {
        bail!("{} 超过 16 MiB，太大了，不像是普通的设置文件", path.display());
    }
    let mut bytes = Vec::new();
    file.take(MAX_REG_BYTES as u64 + 1).read_to_end(&mut bytes)?;
    check_size(bytes.len())?;
    Ok(bytes)
}

fn check_size(size: usize) -> Result<()> {
    if size > MAX_REG_BYTES {
        bail!("注册表文件超过 16 MiB，太大了，不像是普通的设置文件");
    }
    Ok(())
}

/// 一个操作。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Op {
    /// 新建或打开键。
    Key(String),
    /// 删除键和下面的所有内容。
    DeleteKey(String),
    /// 设值；名字为空是默认值。
    Set {
        key: String,
        name: String,
        value: Value,
    },
    DeleteValue {
        key: String,
        name: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Value {
    Sz(String),
    Dword(u32),
    Qword(u64),
    ExpandSz(String),
    MultiSz(Vec<String>),
    /// 其他类型（`hex:` 是 3，二进制）：类型号和字节数。
    Bytes {
        kind: u32,
        len: usize,
    },
}

/// 给人看的预览。
#[derive(Debug, Clone, Default, Serialize)]
pub struct Preview {
    /// REGEDIT4 或 5.00。
    pub format: String,
    /// 新建或修改的键。
    pub keys: usize,
    pub values: usize,
    pub deleted_keys: usize,
    pub deleted_values: usize,
    /// 要特别注意的改动（自动运行、劫持程序、服务……）。
    pub warnings: Vec<String>,
    /// 逐条说明（最多 40 行）。
    pub lines: Vec<String>,
    /// 没列出来的行数。
    pub more: usize,
    /// 看不懂、导入时可能被跳过的行（行号）。
    pub bad_lines: Vec<usize>,
    /// 文件内容的 SHA-256。导入时要对上，保证导入的就是预览过的那一份（ADR 0062）。
    pub sha256: String,
}

impl Preview {
    /// 不能导入的原因：有看不懂的行时，Wine 的 `reg import` 可能照样执行它们，预览里看不到会改什么（宁可错拒，ADR 0062）。
    pub fn refusal(&self) -> Option<String> {
        if self.bad_lines.is_empty() {
            return None;
        }
        Some(format!("有 {} 行预览看不懂，Wine 导入时可能照样执行、看不到会改什么，所以不导入", self.bad_lines.len()))
    }
}

/// 读 .reg 文件的内容。不是注册表文件时报错。
pub fn parse(bytes: &[u8]) -> Result<(String, Vec<Op>, Vec<usize>)> {
    parse_limited(bytes, MAX_REG_BYTES * 4)
}

fn parse_limited(bytes: &[u8], mut remaining: usize) -> Result<(String, Vec<Op>, Vec<usize>)> {
    check_size(bytes.len())?;
    let text = decode(bytes)?;
    let mut lines = logical_lines(&text);
    let format = loop {
        match lines.next() {
            Some((_, l)) if l.trim().is_empty() => continue,
            Some((_, l)) if l.trim() == "Windows Registry Editor Version 5.00" => break "5.00",
            Some((_, l)) if l.trim() == "REGEDIT4" => break "REGEDIT4",
            _ => bail!("不是注册表文件：第一行应该是 Windows Registry Editor Version 5.00 或 REGEDIT4"),
        }
    };
    let (mut ops, mut bad) = (Vec::new(), Vec::new());
    let mut key: Option<String> = None;
    for (no, line) in lines {
        let l = line.trim();
        if l.is_empty() || l.starts_with(';') {
            continue;
        }
        if let Some(inner) = l.strip_prefix('[').and_then(|r| r.strip_suffix(']')) {
            match inner.strip_prefix('-') {
                Some(k) if root(k).is_some() => {
                    ops.push(Op::DeleteKey(k.to_string()));
                    key = None;
                }
                None if root(inner).is_some() => {
                    ops.push(Op::Key(inner.to_string()));
                    key = Some(inner.to_string());
                }
                _ => {
                    bad.push(no);
                    key = None;
                }
            }
            continue;
        }
        if let (Some(k), Some((name, value))) = (key.as_ref(), value_line(l, format == "5.00")) {
            // 每个值在结果中保存一份所在键的名字。输入的字节数不能约束这种重复的开销。
            remaining = remaining
                .checked_sub(k.len() + std::mem::size_of::<Op>())
                .context("注册表里的值和重复键名太多，请拆分成较小的设置文件")?;
            ops.push(match value {
                None => Op::DeleteValue { key: k.clone(), name },
                Some(value) => Op::Set { key: k.clone(), name, value },
            });
        } else {
            bad.push(no);
        }
    }
    Ok((format.to_string(), ops, bad))
}

/// 读出来再做成预览。
pub fn preview(bytes: &[u8]) -> Result<Preview> {
    let (format, ops, bad_lines) = parse(bytes)?;
    let mut p = Preview { format, bad_lines, sha256: sha256::hex(bytes), ..Default::default() };
    if !p.bad_lines.is_empty() {
        let shown: Vec<String> = p.bad_lines.iter().take(10).map(|n| n.to_string()).collect();
        let more = if p.bad_lines.len() > 10 { "……" } else { "" };
        p.warnings.push(format!(
            "第 {}{more} 行看不懂：Wine 导入时可能照样执行，预览里看不到会改什么，所以不导入",
            shown.join("、")
        ));
    }
    let mut warn = |w: String| {
        if !p.warnings.contains(&w) {
            p.warnings.push(w);
        }
    };
    for op in &ops {
        match op {
            Op::Key(k) => {
                warn_key(k, None, &mut warn);
                p.keys += 1;
            }
            Op::DeleteKey(k) => {
                warn_key(k, None, &mut warn);
                p.deleted_keys += 1;
            }
            Op::Set { key, name, .. } => {
                warn_key(key, Some(name), &mut warn);
                p.values += 1;
            }
            Op::DeleteValue { key, name } => {
                warn_key(key, Some(name), &mut warn);
                p.deleted_values += 1;
            }
        }
        if p.lines.len() < MAX_LINES {
            p.lines.push(match op {
                Op::Key(k) => format!("键 {k}"),
                Op::DeleteKey(k) => format!("删除键 {k}（连同下面的所有内容）"),
                Op::Set { name, value, .. } => format!("  {} = {}", show_name(name), show_value(value)),
                Op::DeleteValue { name, .. } => format!("  删除 {}", show_name(name)),
            });
        }
    }
    if p.deleted_keys > 0 {
        p.warnings.push(format!("会删除 {} 个键，连同下面的所有内容", p.deleted_keys));
    }
    p.more = ops.len() - p.lines.len();
    Ok(p)
}

/// 键的根（规范成全名）；不认识的根返回 None。
fn root(key: &str) -> Option<&'static str> {
    let first = key.split('\\').next()?.to_ascii_uppercase();
    Some(match first.as_str() {
        "HKEY_LOCAL_MACHINE" | "HKLM" => "HKEY_LOCAL_MACHINE",
        "HKEY_CURRENT_USER" | "HKCU" => "HKEY_CURRENT_USER",
        "HKEY_CLASSES_ROOT" | "HKCR" => "HKEY_CLASSES_ROOT",
        "HKEY_USERS" | "HKU" => "HKEY_USERS",
        "HKEY_CURRENT_CONFIG" | "HKCC" => "HKEY_CURRENT_CONFIG",
        "HKEY_DYN_DATA" => "HKEY_DYN_DATA",
        _ => return None,
    })
}

/// 要特别提醒的键和值。键名不分大小写；64 位系统上 32 位程序的 Wow6432Node 也算。
fn warn_key(key: &str, name: Option<&str>, warn: &mut impl FnMut(String)) {
    let k = key.to_ascii_uppercase().replace("\\WOW6432NODE", "");
    let under = |p: &str| k.contains(p);
    let rest = k.split_once('\\').map(|(_, r)| r).unwrap_or("");
    if under("\\SOFTWARE\\MICROSOFT\\WINDOWS\\CURRENTVERSION\\RUN") {
        warn("开机自动运行：环境每次启动时会自动运行某个程序".into());
    }
    if under("\\IMAGE FILE EXECUTION OPTIONS") {
        warn("改程序启动时挂的调试器：常被恶意软件用来劫持别的程序".into());
    }
    if under("\\CURRENTCONTROLSET\\SERVICES") || under("\\CONTROLSET001\\SERVICES") {
        warn("加或改 Windows 服务、驱动".into());
    }
    if under("\\WINLOGON") {
        warn("改登录时运行的程序".into());
    }
    let windows_key = k.ends_with("\\WINDOWS NT\\CURRENTVERSION\\WINDOWS");
    let named = |want: &str| name.is_some_and(|n| n.eq_ignore_ascii_case(want));
    if under("\\APPINIT_DLLS") || (windows_key && named("AppInit_DLLs")) {
        warn("让每个程序都加载某个 DLL（AppInit_DLLs）".into());
    }
    if windows_key && (named("Load") || named("Run")) {
        warn("登录时运行程序（Windows 键下的 Load、Run 值）".into());
    }
    if under("\\ACTIVE SETUP\\INSTALLED COMPONENTS") {
        warn("Active Setup：用户登录时运行一次某个程序（StubPath）".into());
    }
    if under("\\EXPLORER\\SHELLEXECUTEHOOKS") || under("\\SHELLSERVICEOBJECTDELAYLOAD") {
        warn("资源管理器启动或打开东西时加载某个组件".into());
    }
    if under("\\EXPLORER\\BROWSER HELPER OBJECTS") {
        warn("浏览器加载项（Browser Helper Objects）".into());
    }
    if under("\\SESSION MANAGER\\KNOWNDLLS") {
        warn("改系统 DLL 从哪里加载（KnownDLLs）".into());
    }
    let classes = root(key) == Some("HKEY_CLASSES_ROOT") || under("\\SOFTWARE\\CLASSES\\");
    if classes && under("\\SHELL\\") && k.ends_with("\\COMMAND") {
        warn("改某类文件用什么程序打开".into());
    }
    if rest.starts_with("SOFTWARE\\WINE") {
        warn("改 Wine 自己的设置（DLL 替换、显卡……），会影响这个环境里的所有程序".into());
    }
    if rest == "ENVIRONMENT" || under("\\SESSION MANAGER\\ENVIRONMENT") {
        warn("改环境变量".into());
    }
    if under("\\POLICIES\\") || k.ends_with("\\POLICIES") {
        warn("改策略设置".into());
    }
}

fn show_name(name: &str) -> String {
    if name.is_empty() {
        "（默认值）".into()
    } else {
        format!("\"{name}\"")
    }
}

fn show_value(v: &Value) -> String {
    let short = |s: &str| {
        let cut: String = s.chars().take(80).collect();
        if cut.len() < s.len() {
            format!("{cut}…")
        } else {
            cut
        }
    };
    match v {
        Value::Sz(s) => format!("\"{}\"", short(s)),
        Value::ExpandSz(s) => format!("\"{}\"（可展开字符串）", short(s)),
        Value::MultiSz(v) => format!("{}（多字符串）", short(&v.join("；"))),
        Value::Dword(d) => format!("{d}（DWORD 0x{d:08x}）"),
        Value::Qword(q) => format!("{q}（QWORD）"),
        Value::Bytes { kind: 3, len } => format!("{len} 字节二进制"),
        Value::Bytes { kind, len } => format!("{len} 字节（类型 {kind}）"),
    }
}

/// 值那一行：名字和值（`None` 是删除）。看不懂返回 None。
fn value_line(l: &str, unicode: bool) -> Option<(String, Option<Value>)> {
    let (name, rest) =
        if let Some(r) = l.strip_prefix('@') { (String::new(), r) } else { quoted(l.strip_prefix('"')?)? };
    let data = rest.trim_start().strip_prefix('=')?.trim();
    if data == "-" {
        return Some((name, None));
    }
    if let Some(s) = data.strip_prefix('"') {
        let (value, tail) = quoted(s)?;
        let tail = tail.trim_start();
        return (tail.is_empty() || tail.starts_with(';')).then_some((name, Some(Value::Sz(value))));
    }
    let lower = data.to_ascii_lowercase();
    if let Some(h) = lower.strip_prefix("dword:") {
        return Some((name, Some(Value::Dword(u32::from_str_radix(h.trim(), 16).ok()?))));
    }
    let (kind, hex) = if let Some(h) = lower.strip_prefix("hex:") {
        (3, h)
    } else {
        let r = lower.strip_prefix("hex(")?;
        let (k, h) = r.split_once("):")?;
        (u32::from_str_radix(k, 16).ok()?, h)
    };
    let bytes = hex_bytes(hex)?;
    let text = |b: &[u8]| {
        if unicode {
            utf16_le(b)
        } else {
            Some(String::from_utf8_lossy(b).into_owned())
        }
    };
    let value = match kind {
        2 => Value::ExpandSz(text(&bytes)?.trim_end_matches('\0').to_string()),
        7 => Value::MultiSz(text(&bytes)?.split('\0').filter(|s| !s.is_empty()).map(str::to_string).collect()),
        4 if bytes.len() == 4 => Value::Dword(u32::from_le_bytes(bytes[..4].try_into().ok()?)),
        0xb if bytes.len() == 8 => Value::Qword(u64::from_le_bytes(bytes[..8].try_into().ok()?)),
        _ => Value::Bytes { kind, len: bytes.len() },
    };
    Some((name, Some(value)))
}

/// 引号里的字符串（开头的引号已经去掉）：`\\` 和 `\"` 是转义。返回内容和引号后面剩下的部分。
fn quoted(s: &str) -> Option<(String, &str)> {
    let mut out = String::new();
    let mut chars = s.char_indices();
    while let Some((i, c)) = chars.next() {
        match c {
            '\\' => match chars.next() {
                Some((_, e @ ('\\' | '"'))) => out.push(e),
                Some((_, 'n')) => out.push('\n'),
                Some((_, e)) => {
                    out.push('\\');
                    out.push(e);
                }
                None => return None,
            },
            '"' => return Some((out, &s[i + 1..])),
            c => out.push(c),
        }
    }
    None
}

/// `01,02, 03` 这样的十六进制字节；空的也行。
fn hex_bytes(s: &str) -> Option<Vec<u8>> {
    let s = s.trim().trim_end_matches(',');
    if s.is_empty() {
        return Some(Vec::new());
    }
    s.split(',').map(|b| u8::from_str_radix(b.trim(), 16).ok()).collect()
}

/// 带 BOM 的 UTF-16 或 UTF-8；没有 BOM 的按 UTF-8 读（REGEDIT4 的本地代码页里非 ASCII 的字读不准，只影响显示）。
fn decode(bytes: &[u8]) -> Result<String> {
    if let Some(rest) = bytes.strip_prefix(&[0xff, 0xfe]) {
        return utf16_le(rest).context("注册表文件的 UTF-16 编码不完整");
    }
    Ok(String::from_utf8_lossy(bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(bytes)).into_owned())
}

fn utf16_le(bytes: &[u8]) -> Option<String> {
    let (pairs, rest) = bytes.as_chunks::<2>();
    if !rest.is_empty() {
        return None;
    }
    char::decode_utf16(pairs.iter().copied().map(u16::from_le_bytes)).collect::<Result<_, _>>().ok()
}

/// 把行尾是 `\` 的行接起来，带上起始行号（从 1 开始）。
fn logical_lines(text: &str) -> impl Iterator<Item = (usize, String)> + '_ {
    let mut lines = text.lines().enumerate();
    std::iter::from_fn(move || {
        let (i, raw) = lines.next()?;
        let mut line = raw.trim_end().to_owned();
        // hex 数据的续行符前有逗号。缺下一行时保留末尾的反斜杠，由值解析器报告坏行。
        while line.strip_suffix('\\').is_some_and(|s| s.trim_end().ends_with(',')) {
            let Some((_, next)) = lines.next() else { break };
            line.pop();
            line.push_str(next.trim());
        }
        Some((i + 1, line))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const V5: &str = "Windows Registry Editor Version 5.00\r\n\r\n\
        ; 注释\r\n\
        [HKEY_CURRENT_USER\\Software\\Game]\r\n\
        \"Name\"=\"hello \\\"quoted\\\" C:\\\\Games\"\r\n\
        \"Num\"=dword:0000002a\r\n\
        \"Bin\"=hex:01,02,\\\r\n  03\r\n\
        @=\"default\"\r\n\
        \"Path\"=hex(2):43,00,3a,00,5c,00,00,00\r\n\
        \"Multi\"=hex(7):61,00,00,00,62,00,00,00,00,00\r\n\
        \"Big\"=hex(b):01,00,00,00,00,00,00,00\r\n\
        \"Old\"=-\r\n\
        [-HKEY_CURRENT_USER\\Software\\OldGame]\r\n";

    fn utf16(s: &str) -> Vec<u8> {
        [0xff, 0xfe].into_iter().chain(s.encode_utf16().flat_map(u16::to_le_bytes)).collect()
    }

    #[test]
    fn unfinished_utf16_is_an_incomplete_document() {
        let mut doc = utf16("Windows Registry Editor Version 5.00\n[HKCU\\Game]\n");
        doc.push(0x41);
        assert!(preview(&doc).is_err());
    }

    #[test]
    fn reports_incomplete_values_and_limits_repeated_keys() {
        let heading = "Windows Registry Editor Version 5.00\n[HKCU\\Game]\n";
        for fragment in ["@=hex(2):61", "@=hex(7):00,d8", "@=hex:01,\\", "@=\"unfinished", "@=\"notes\" extra"] {
            let p = preview(format!("{heading}{fragment}").as_bytes()).unwrap();
            assert_eq!(p.bad_lines, [3]);
            assert!(p.refusal().is_some());
        }
        let text = format!("{heading}@=dword:1\n");
        assert!(parse_limited(text.as_bytes(), 0).is_err());
        assert!(parse_limited(text.as_bytes(), 1024).is_ok());
        assert!(check_size(MAX_REG_BYTES).is_ok() && check_size(MAX_REG_BYTES + 1).is_err());
        let p = preview(format!("{heading}@=\"notes\" ; comment").as_bytes()).unwrap();
        assert!(p.bad_lines.is_empty());
        let long = "z".repeat(64 << 10);
        let p = preview(format!("{heading}@=\"{long}\"").as_bytes()).unwrap();
        assert!(p.bad_lines.is_empty() && p.lines[1].len() < 200);
    }

    #[test]
    fn preserves_generated_settings() {
        let mut seed = 6u32;
        for i in 0..100_000 {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let text = format!("Windows Registry Editor Version 5.00\n[HKCU\\Game]\n@=dword:{seed:08x}\n");
            let bytes = if i % 2 == 0 { utf16(&text) } else { text.into_bytes() };
            let (_, ops, bad) = parse(&bytes).unwrap();
            assert!(bad.is_empty());
            assert!(matches!(&ops[..], [Op::Key(_), Op::Set { value: Value::Dword(n), .. }] if *n == seed));
        }
    }

    #[test]
    fn reads_values() {
        let (format, ops, bad) = parse(&utf16(V5)).unwrap();
        assert_eq!(format, "5.00");
        assert!(bad.is_empty(), "{bad:?}");
        let k = "HKEY_CURRENT_USER\\Software\\Game".to_string();
        let set = |name: &str, value| Op::Set { key: k.clone(), name: name.into(), value };
        assert_eq!(
            ops,
            vec![
                Op::Key(k.clone()),
                set("Name", Value::Sz("hello \"quoted\" C:\\Games".into())),
                set("Num", Value::Dword(42)),
                set("Bin", Value::Bytes { kind: 3, len: 3 }),
                set("", Value::Sz("default".into())),
                set("Path", Value::ExpandSz("C:\\".into())),
                set("Multi", Value::MultiSz(vec!["a".into(), "b".into()])),
                set("Big", Value::Qword(1)),
                Op::DeleteValue { key: k.clone(), name: "Old".into() },
                Op::DeleteKey("HKEY_CURRENT_USER\\Software\\OldGame".into()),
            ]
        );
        // 同样的内容 UTF-8 也读得出
        assert_eq!(parse(V5.as_bytes()).unwrap().1, ops);
    }

    #[test]
    fn previews() {
        let p = preview(&utf16(V5)).unwrap();
        assert_eq!((p.keys, p.values, p.deleted_keys, p.deleted_values), (1, 7, 1, 1));
        assert_eq!(p.lines[0], "键 HKEY_CURRENT_USER\\Software\\Game");
        assert!(p.lines.contains(&"  \"Num\" = 42（DWORD 0x0000002a）".to_string()), "{:?}", p.lines);
        assert!(p.lines.contains(&"  （默认值） = \"default\"".to_string()));
        assert_eq!(p.warnings, ["会删除 1 个键，连同下面的所有内容"]);
        assert_eq!(p.sha256, sha256::hex(&utf16(V5)));
        assert!(p.refusal().is_none());

        let risky = "REGEDIT4\n\
            [HKEY_LOCAL_MACHINE\\SOFTWARE\\Wow6432Node\\Microsoft\\Windows\\CurrentVersion\\Run]\n\"x\"=\"C:\\\\x.exe\"\n\
            [HKEY_LOCAL_MACHINE\\SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\Image File Execution Options\\game.exe]\n\"Debugger\"=\"evil.exe\"\n\
            [HKEY_LOCAL_MACHINE\\SYSTEM\\CurrentControlSet\\Services\\drv]\n\
            [HKEY_CLASSES_ROOT\\txtfile\\shell\\open\\command]\n@=\"x.exe %1\"\n\
            [HKEY_CURRENT_USER\\Software\\Wine\\DllOverrides]\n\"d3d9\"=\"native\"\n\
            [HKEY_CURRENT_USER\\Environment]\n\"PATH\"=\"C:\\\\x\"\n\
            [HKEY_LOCAL_MACHINE\\SOFTWARE\\Microsoft\\Active Setup\\Installed Components\\{x}]\n\"StubPath\"=\"x.exe\"\n\
            [HKEY_LOCAL_MACHINE\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Explorer\\ShellExecuteHooks]\n\
            [HKEY_LOCAL_MACHINE\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Browser Helper Objects\\{y}]\n\
            [HKEY_LOCAL_MACHINE\\SYSTEM\\CurrentControlSet\\Control\\Session Manager\\KnownDLLs]\n\"x\"=\"x.dll\"\n\
            [HKEY_CURRENT_USER\\Software\\Microsoft\\Windows NT\\CurrentVersion\\Windows]\n\"load\"=\"x.exe\"\n";
        let p = preview(risky.as_bytes()).unwrap();
        assert_eq!(p.format, "REGEDIT4");
        for w in [
            "开机自动运行",
            "调试器",
            "服务",
            "什么程序打开",
            "Wine 自己的设置",
            "环境变量",
            "Active Setup",
            "资源管理器",
            "浏览器加载项",
            "KnownDLLs",
            "Load、Run",
        ] {
            assert!(p.warnings.iter().any(|x| x.contains(w)), "{w}: {:?}", p.warnings);
        }
        // 普通的游戏设置没有提醒
        let plain = "REGEDIT4\n[HKEY_CURRENT_USER\\Software\\Valve\\Half-Life\\Settings]\n\"Language\"=\"schinese\"\n";
        assert!(preview(plain.as_bytes()).unwrap().warnings.is_empty());
    }

    #[test]
    fn bad_input() {
        assert!(parse(b"not a reg file\n").is_err());
        assert!(parse(b"").is_err());
        // 坏行记下来，不影响别的行
        let (_, ops, bad) = parse(b"REGEDIT4\n\"orphan\"=\"no key\"\n[NOT_A_ROOT\\x]\n\"a\"=\"b\"\n[HKCU\\ok]\n\"n\"=dword:zz\n\"s\"=\"unterminated\n\"h\"=hex:01,zz\n\"ok\"=dword:1\n").unwrap();
        assert_eq!(bad, vec![2, 3, 4, 6, 7, 8]);
        assert_eq!(ops.len(), 2);
        // 有看不懂的行：提醒排第一条，不能导入
        let p = preview(b"REGEDIT4\n[HKCU\\ok]\n\"n\"=dword:zz\n\"ok\"=dword:1\n").unwrap();
        assert!(p.warnings[0].starts_with("第 3 行看不懂"), "{:?}", p.warnings);
        assert!(p.refusal().unwrap().contains("1 行"));
        // 别的键下同名的 Load、Run 值不提醒
        let p = preview(b"REGEDIT4\n[HKCU\\Software\\Game]\n\"Run\"=\"fast\"\n\"Load\"=dword:1\n").unwrap();
        assert!(p.warnings.is_empty(), "{:?}", p.warnings);
        // 很多行时只列前 40 行
        let mut big = String::from("REGEDIT4\n[HKEY_CURRENT_USER\\x]\n");
        for i in 0..100 {
            big += &format!("\"v{i}\"=dword:{i:x}\n");
        }
        let p = preview(big.as_bytes()).unwrap();
        assert_eq!((p.lines.len(), p.more, p.values), (40, 61, 100));
        // 乱改字节不 panic
        let base = utf16(V5);
        for i in 0..base.len() {
            for b in [0u8, 0x22, 0x5c, 0x5b, 0xff] {
                let mut m = base.clone();
                m[i] = b;
                let _ = preview(&m);
                let _ = preview(&m[..i]);
            }
        }
    }
}
