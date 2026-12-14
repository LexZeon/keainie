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

use crate::runlog::fill;
use crate::sha256;

/// 预览里最多列多少行。
const MAX_LINES: usize = 40;

/// 预览和导入同用原有的 16 MiB 限额。在读取时执行，文件变大也只能多读一个字节。
const MAX_REG_BYTES: usize = 16 << 20;

pub fn read_file(path: &Path) -> Result<Vec<u8>> {
    read_file_with(path, &Words::default())
}

/// 同 [`read_file`]，出错的话用 `words`（ADR 0213 第十八轮）
pub fn read_file_with(path: &Path, words: &Words) -> Result<Vec<u8>> {
    let file = std::fs::File::open(path)?;
    let meta = file.metadata()?;
    if !meta.is_file() {
        bail!(words.not_regular.clone());
    }
    if meta.len() > MAX_REG_BYTES as u64 {
        bail!(fill(&words.too_big_file, &[&path.display().to_string()]));
    }
    let mut bytes = Vec::new();
    file.take(MAX_REG_BYTES as u64 + 1).read_to_end(&mut bytes)?;
    check_size(bytes.len(), words)?;
    Ok(bytes)
}

fn check_size(size: usize, words: &Words) -> Result<()> {
    if size > MAX_REG_BYTES {
        bail!(words.too_big.clone());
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
    /// 要特别注意的改动（自动运行、劫持程序、服务……），按 [`Words`] 写成句子：看不懂的行排第一条，删除键排最后。
    pub warnings: Vec<String>,
    /// 碰了哪几类要特别注意的地方，一类一个，按第一次碰到的次序（给程序看，不随语言变）。
    pub risks: Vec<Risk>,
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
    pub fn refusal(&self, words: &Words) -> Option<String> {
        if self.bad_lines.is_empty() {
            return None;
        }
        Some(fill(&words.refusal, &[&self.bad_lines.len().to_string()]))
    }
}

/// 要特别提醒的一类改动。同一类只提醒一次（以前按句子去重，两类译成同一句就会少一条，Codex T-270）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Risk {
    /// 开机自动运行（…\CurrentVersion\Run）
    Autorun,
    /// 程序启动时挂的调试器（Image File Execution Options）
    Debugger,
    /// Windows 服务、驱动
    Services,
    /// 登录时运行的程序（Winlogon）
    Winlogon,
    /// AppInit_DLLs
    Appinit,
    /// Windows 键下的 Load、Run 值
    Login,
    /// Active Setup 的 StubPath
    ActiveSetup,
    /// 资源管理器启动或打开东西时加载的组件
    Explorer,
    /// 浏览器加载项（Browser Helper Objects）
    Browser,
    /// KnownDLLs
    KnownDlls,
    /// 某类文件用什么程序打开
    Association,
    /// Wine 自己的设置
    Wine,
    /// 环境变量
    Environment,
    /// 策略设置
    Policies,
}

/// 预览里给人看的字（ADR 0213 第十七轮）：调用方按用户的语言取好（命令行从语言文件里取，键是 `core.regfile.*`）；
/// keainie_core 拿不到语言文件，默认是中文原文，和语言文件里的一字不差（keainie 的测试对过）。模板见 [`fill`]。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Words {
    /// 每一类要特别提醒的改动一句，见 [`Words::risk`]
    pub autorun: String,
    pub debugger: String,
    pub services: String,
    pub winlogon: String,
    pub appinit: String,
    pub login: String,
    pub active_setup: String,
    pub explorer: String,
    pub browser: String,
    pub known_dlls: String,
    pub association: String,
    pub wine: String,
    pub environment: String,
    pub policies: String,
    /// 「第 %1$@%2$@ 行看不懂……」：行号（用 `line_separator` 连起来，最多 10 个）、多于 10 个时的 `more_lines`
    pub bad_lines: String,
    pub line_separator: String,
    pub more_lines: String,
    /// 「会删除 %@ 个键，连同下面的所有内容」
    pub deleted_keys: String,
    /// 不导入的原因：「有 %@ 行预览看不懂……」
    pub refusal: String,
    /// 逐条说明：「键 %@」「删除键 %@（连同下面的所有内容）」「删除 %@」（值；前面的缩进不算字）
    pub key: String,
    pub delete_key: String,
    pub delete_value: String,
    /// 默认值的名字：「（默认值）」
    pub default_value: String,
    /// 值的样子：可展开字符串「"%@"（可展开字符串）」、多字符串「%@（多字符串）」和它的分隔、DWORD「%1$@（DWORD 0x%2$@）」、
    /// QWORD「%@（QWORD）」、二进制「%@ 字节二进制」、别的类型「%1$@ 字节（类型 %2$@）」
    pub expand_string: String,
    pub multi_string: String,
    pub multi_separator: String,
    pub dword: String,
    pub qword: String,
    pub binary: String,
    pub other_type: String,
    /// 读文件、认格式出错的话（ADR 0213 第十八轮）：不是普通文件；超过 16 MiB（%@ 是文件的路径）；读到的超过 16 MiB；
    /// 第一行不对；值和重复的键名太多；UTF-16 不完整
    pub not_regular: String,
    pub too_big_file: String,
    pub too_big: String,
    pub not_registry: String,
    pub too_many: String,
    pub bad_utf16: String,
}

impl Words {
    /// 这一类的那一句
    pub fn risk(&self, risk: Risk) -> &str {
        match risk {
            Risk::Autorun => &self.autorun,
            Risk::Debugger => &self.debugger,
            Risk::Services => &self.services,
            Risk::Winlogon => &self.winlogon,
            Risk::Appinit => &self.appinit,
            Risk::Login => &self.login,
            Risk::ActiveSetup => &self.active_setup,
            Risk::Explorer => &self.explorer,
            Risk::Browser => &self.browser,
            Risk::KnownDlls => &self.known_dlls,
            Risk::Association => &self.association,
            Risk::Wine => &self.wine,
            Risk::Environment => &self.environment,
            Risk::Policies => &self.policies,
        }
    }
}

impl Default for Words {
    fn default() -> Words {
        let owned = |s: &str| s.to_string();
        Words {
            autorun: owned("开机自动运行：环境每次启动时会自动运行某个程序"),
            debugger: owned("改程序启动时挂的调试器：常被恶意软件用来劫持别的程序"),
            services: owned("加或改 Windows 服务、驱动"),
            winlogon: owned("改登录时运行的程序"),
            appinit: owned("让每个程序都加载某个 DLL（AppInit_DLLs）"),
            login: owned("登录时运行程序（Windows 键下的 Load、Run 值）"),
            active_setup: owned("Active Setup：用户登录时运行一次某个程序（StubPath）"),
            explorer: owned("资源管理器启动或打开东西时加载某个组件"),
            browser: owned("浏览器加载项（Browser Helper Objects）"),
            known_dlls: owned("改系统 DLL 从哪里加载（KnownDLLs）"),
            association: owned("改某类文件用什么程序打开"),
            wine: owned("改 Wine 自己的设置（DLL 替换、显卡……），会影响这个环境里的所有程序"),
            environment: owned("改环境变量"),
            policies: owned("改策略设置"),
            bad_lines: owned("第 %1$@%2$@ 行看不懂：Wine 导入时可能照样执行，预览里看不到会改什么，所以不导入"),
            line_separator: owned("、"),
            more_lines: owned("……"),
            deleted_keys: owned("会删除 %@ 个键，连同下面的所有内容"),
            refusal: owned("有 %@ 行预览看不懂，Wine 导入时可能照样执行、看不到会改什么，所以不导入"),
            key: owned("键 %@"),
            delete_key: owned("删除键 %@（连同下面的所有内容）"),
            delete_value: owned("删除 %@"),
            default_value: owned("（默认值）"),
            expand_string: owned("\"%@\"（可展开字符串）"),
            multi_string: owned("%@（多字符串）"),
            multi_separator: owned("；"),
            dword: owned("%1$@（DWORD 0x%2$@）"),
            qword: owned("%@（QWORD）"),
            binary: owned("%@ 字节二进制"),
            other_type: owned("%1$@ 字节（类型 %2$@）"),
            not_regular: owned("需要普通的注册表文件"),
            too_big_file: owned("%@ 超过 16 MiB，太大了，不像是普通的设置文件"),
            too_big: owned("注册表文件超过 16 MiB，太大了，不像是普通的设置文件"),
            not_registry: owned("不是注册表文件：第一行应该是 Windows Registry Editor Version 5.00 或 REGEDIT4"),
            too_many: owned("注册表里的值和重复键名太多，请拆分成较小的设置文件"),
            bad_utf16: owned("注册表文件的 UTF-16 编码不完整"),
        }
    }
}

/// 读 .reg 文件的内容。不是注册表文件时报错。
pub fn parse(bytes: &[u8]) -> Result<(String, Vec<Op>, Vec<usize>)> {
    parse_with(bytes, &Words::default())
}

/// 同 [`parse`]，出错的话用 `words`（ADR 0213 第十八轮）
pub fn parse_with(bytes: &[u8], words: &Words) -> Result<(String, Vec<Op>, Vec<usize>)> {
    parse_limited(bytes, MAX_REG_BYTES * 4, words)
}

fn parse_limited(bytes: &[u8], mut remaining: usize, words: &Words) -> Result<(String, Vec<Op>, Vec<usize>)> {
    check_size(bytes.len(), words)?;
    let text = decode(bytes, words)?;
    let mut lines = logical_lines(&text);
    let format = loop {
        match lines.next() {
            Some((_, l)) if l.trim().is_empty() => continue,
            Some((_, l)) if l.trim() == "Windows Registry Editor Version 5.00" => break "5.00",
            Some((_, l)) if l.trim() == "REGEDIT4" => break "REGEDIT4",
            _ => bail!(words.not_registry.clone()),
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
            remaining =
                remaining.checked_sub(k.len() + std::mem::size_of::<Op>()).with_context(|| words.too_many.clone())?;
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

/// 读出来再做成预览，字是中文原文。
pub fn preview(bytes: &[u8]) -> Result<Preview> {
    preview_with(bytes, &Words::default())
}

/// 读出来再做成预览，给人看的字用 `words`。
pub fn preview_with(bytes: &[u8], words: &Words) -> Result<Preview> {
    let (format, ops, bad_lines) = parse_with(bytes, words)?;
    let mut p = Preview { format, bad_lines, sha256: sha256::hex(bytes), ..Default::default() };
    if !p.bad_lines.is_empty() {
        let shown: Vec<String> = p.bad_lines.iter().take(10).map(|n| n.to_string()).collect();
        let more = if p.bad_lines.len() > 10 { words.more_lines.as_str() } else { "" };
        p.warnings.push(fill(&words.bad_lines, &[&shown.join(&words.line_separator), more]));
    }
    let mut warn = |risk: Risk| {
        if !p.risks.contains(&risk) {
            p.risks.push(risk);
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
                Op::Key(k) => fill(&words.key, &[k]),
                Op::DeleteKey(k) => fill(&words.delete_key, &[k]),
                Op::Set { name, value, .. } => format!("  {} = {}", show_name(name, words), show_value(value, words)),
                Op::DeleteValue { name, .. } => format!("  {}", fill(&words.delete_value, &[&show_name(name, words)])),
            });
        }
    }
    let risks: Vec<String> = p.risks.iter().map(|&r| words.risk(r).to_string()).collect();
    p.warnings.extend(risks);
    if p.deleted_keys > 0 {
        p.warnings.push(fill(&words.deleted_keys, &[&p.deleted_keys.to_string()]));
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
fn warn_key(key: &str, name: Option<&str>, warn: &mut impl FnMut(Risk)) {
    let k = key.to_ascii_uppercase().replace("\\WOW6432NODE", "");
    let under = |p: &str| k.contains(p);
    let rest = k.split_once('\\').map(|(_, r)| r).unwrap_or("");
    if under("\\SOFTWARE\\MICROSOFT\\WINDOWS\\CURRENTVERSION\\RUN") {
        warn(Risk::Autorun);
    }
    if under("\\IMAGE FILE EXECUTION OPTIONS") {
        warn(Risk::Debugger);
    }
    if under("\\CURRENTCONTROLSET\\SERVICES") || under("\\CONTROLSET001\\SERVICES") {
        warn(Risk::Services);
    }
    if under("\\WINLOGON") {
        warn(Risk::Winlogon);
    }
    let windows_key = k.ends_with("\\WINDOWS NT\\CURRENTVERSION\\WINDOWS");
    let named = |want: &str| name.is_some_and(|n| n.eq_ignore_ascii_case(want));
    if under("\\APPINIT_DLLS") || (windows_key && named("AppInit_DLLs")) {
        warn(Risk::Appinit);
    }
    if windows_key && (named("Load") || named("Run")) {
        warn(Risk::Login);
    }
    if under("\\ACTIVE SETUP\\INSTALLED COMPONENTS") {
        warn(Risk::ActiveSetup);
    }
    if under("\\EXPLORER\\SHELLEXECUTEHOOKS") || under("\\SHELLSERVICEOBJECTDELAYLOAD") {
        warn(Risk::Explorer);
    }
    if under("\\EXPLORER\\BROWSER HELPER OBJECTS") {
        warn(Risk::Browser);
    }
    if under("\\SESSION MANAGER\\KNOWNDLLS") {
        warn(Risk::KnownDlls);
    }
    let classes = root(key) == Some("HKEY_CLASSES_ROOT") || under("\\SOFTWARE\\CLASSES\\");
    if classes && under("\\SHELL\\") && k.ends_with("\\COMMAND") {
        warn(Risk::Association);
    }
    if rest.starts_with("SOFTWARE\\WINE") {
        warn(Risk::Wine);
    }
    if rest == "ENVIRONMENT" || under("\\SESSION MANAGER\\ENVIRONMENT") {
        warn(Risk::Environment);
    }
    if under("\\POLICIES\\") || k.ends_with("\\POLICIES") {
        warn(Risk::Policies);
    }
}

fn show_name(name: &str, words: &Words) -> String {
    if name.is_empty() {
        words.default_value.clone()
    } else {
        format!("\"{name}\"")
    }
}

fn show_value(v: &Value, words: &Words) -> String {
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
        Value::ExpandSz(s) => fill(&words.expand_string, &[&short(s)]),
        Value::MultiSz(v) => fill(&words.multi_string, &[&short(&v.join(&words.multi_separator))]),
        Value::Dword(d) => fill(&words.dword, &[&d.to_string(), &format!("{d:08x}")]),
        Value::Qword(q) => fill(&words.qword, &[&q.to_string()]),
        Value::Bytes { kind: 3, len } => fill(&words.binary, &[&len.to_string()]),
        Value::Bytes { kind, len } => fill(&words.other_type, &[&len.to_string(), &kind.to_string()]),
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
fn decode(bytes: &[u8], words: &Words) -> Result<String> {
    if let Some(rest) = bytes.strip_prefix(&[0xff, 0xfe]) {
        return utf16_le(rest).with_context(|| words.bad_utf16.clone());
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
            assert!(p.refusal(&Words::default()).is_some());
        }
        let text = format!("{heading}@=dword:1\n");
        let words = Words::default();
        assert!(parse_limited(text.as_bytes(), 0, &words).is_err());
        assert!(parse_limited(text.as_bytes(), 1024, &words).is_ok());
        assert!(check_size(MAX_REG_BYTES, &words).is_ok() && check_size(MAX_REG_BYTES + 1, &words).is_err());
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
        assert!(p.refusal(&Words::default()).is_none());
        assert!(p.risks.is_empty());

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
        assert_eq!(
            p.risks,
            [
                Risk::Autorun,
                Risk::Debugger,
                Risk::Services,
                Risk::Association,
                Risk::Wine,
                Risk::Environment,
                Risk::ActiveSetup,
                Risk::Explorer,
                Risk::Browser,
                Risk::KnownDlls,
                Risk::Login,
            ]
        );
        // 普通的游戏设置没有提醒
        let plain = "REGEDIT4\n[HKEY_CURRENT_USER\\Software\\Valve\\Half-Life\\Settings]\n\"Language\"=\"schinese\"\n";
        assert!(preview(plain.as_bytes()).unwrap().warnings.is_empty());
    }

    /// 同一类只提醒一次；按类别去重，不按句子：两类译成同一句也各留一条（Codex T-270）。看不懂的行排第一，删除键排最后
    #[test]
    fn warnings_are_one_per_kind() {
        let reg = b"REGEDIT4\n[HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Run]\n\"a\"=\"a.exe\"\n\
            [HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\RunOnce]\n\"b\"=\"b.exe\"\n\
            [HKLM\\SYSTEM\\CurrentControlSet\\Services\\x]\n[-HKCU\\Software\\Old]\n\"bad line\n";
        let p = preview(reg).unwrap();
        assert_eq!(p.risks, [Risk::Autorun, Risk::Services]);
        assert_eq!(
            p.warnings,
            [
                "第 8 行看不懂：Wine 导入时可能照样执行，预览里看不到会改什么，所以不导入",
                "开机自动运行：环境每次启动时会自动运行某个程序",
                "加或改 Windows 服务、驱动",
                "会删除 1 个键，连同下面的所有内容",
            ]
        );
        let same = Words { services: Words::default().autorun, ..Words::default() };
        let p = preview_with(reg, &same).unwrap();
        assert_eq!(p.warnings[1], p.warnings[2], "两类同一句也各留一条");
        assert_eq!(p.warnings.len(), 4);
    }

    /// 读文件、认格式出错的话也照 `words`（ADR 0213 第十八轮）；默认是以前的中文原文
    #[test]
    fn read_errors_follow_the_words() {
        let dir = std::env::temp_dir().join(format!("keainie-regfile-errors-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let big = dir.join("big.reg");
        std::fs::File::create(&big).unwrap().set_len(MAX_REG_BYTES as u64 + 1).unwrap();
        let odd = [0xff, 0xfe, b'R'];
        let words = Words {
            not_regular: "not a file".into(),
            too_big_file: "%@ is too big".into(),
            too_big: "too big".into(),
            not_registry: "not a registry file".into(),
            too_many: "too many".into(),
            bad_utf16: "bad UTF-16".into(),
            ..Words::default()
        };
        let say = |e: anyhow::Error| format!("{e:#}");
        assert_eq!(say(read_file_with(&dir, &words).unwrap_err()), "not a file");
        assert_eq!(say(read_file_with(&big, &words).unwrap_err()), format!("{} is too big", big.display()));
        assert_eq!(say(parse_with(b"hello\n", &words).unwrap_err()), "not a registry file");
        assert_eq!(say(parse_with(&odd, &words).unwrap_err()), "bad UTF-16");
        assert_eq!(say(check_size(MAX_REG_BYTES + 1, &words).unwrap_err()), "too big");
        assert_eq!(say(preview_with(b"hello\n", &words).unwrap_err()), "not a registry file");
        let many = b"REGEDIT4\n[HKEY_CURRENT_USER\\Software\\Game]\n\"a\"=dword:1\n";
        assert_eq!(say(parse_limited(many, 1, &words).unwrap_err()), "too many");

        // 默认的字和以前写死的一字不差
        let zh = Words::default();
        assert_eq!(say(read_file(&dir).unwrap_err()), "需要普通的注册表文件");
        assert_eq!(
            say(read_file(&big).unwrap_err()),
            format!("{} 超过 16 MiB，太大了，不像是普通的设置文件", big.display())
        );
        assert_eq!(
            say(parse(b"hello\n").unwrap_err()),
            "不是注册表文件：第一行应该是 Windows Registry Editor Version 5.00 或 REGEDIT4"
        );
        assert_eq!(say(parse(&odd).unwrap_err()), "注册表文件的 UTF-16 编码不完整");
        assert_eq!(
            say(check_size(MAX_REG_BYTES + 1, &zh).unwrap_err()),
            "注册表文件超过 16 MiB，太大了，不像是普通的设置文件"
        );
        assert_eq!(say(parse_limited(many, 1, &zh).unwrap_err()), "注册表里的值和重复键名太多，请拆分成较小的设置文件");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// 换了字：行号的分隔、太多时的省略、逐条说明和值的样子都照 `words`；行首的缩进和名字的引号不算字
    #[test]
    fn other_words() {
        let words = Words {
            bad_lines: "lines %1$@%2$@ unreadable".into(),
            line_separator: ", ".into(),
            more_lines: "…".into(),
            key: "Key %@".into(),
            delete_value: "Delete %@".into(),
            default_value: "(Default)".into(),
            dword: "%1$@ (DWORD 0x%2$@)".into(),
            multi_string: "%@ (multi-string)".into(),
            multi_separator: ", ".into(),
            ..Words::default()
        };
        let mut reg = String::from("REGEDIT4\n[HKEY_CURRENT_USER\\Software\\Game]\n@=dword:2a\n\"M\"=hex(7):61,00,00,00,62,00,00,00,00,00\n\"Old\"=-\n");
        for _ in 0..11 {
            reg += "junk\n";
        }
        let p = preview_with(reg.as_bytes(), &words).unwrap();
        assert_eq!(p.warnings[0], "lines 6, 7, 8, 9, 10, 11, 12, 13, 14, 15… unreadable");
        assert_eq!(
            p.lines,
            [
                "Key HKEY_CURRENT_USER\\Software\\Game",
                "  (Default) = 42 (DWORD 0x0000002a)",
                "  \"M\" = a, b (multi-string)",
                "  Delete \"Old\""
            ]
        );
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
        assert!(p.refusal(&Words::default()).unwrap().contains("1 行"));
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
