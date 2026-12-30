// SPDX-License-Identifier: LGPL-2.1-or-later
//! 注册脚本（ADR 0262）：dll 拿它登记自己的 COM 类这些。写法照微软公开的文档「Understanding Backus Nauer Form (BNF) Syntax」
//! 「Understanding Parse Trees」「Registry Scripting Examples」「Using Replaceable Parameters (The Registrar's Preprocessor)」：
//!
//! ```text
//! HKCR
//! {
//!     NoRemove CLSID
//!     {
//!         '{BCDE0395-…}' = s 'MMDeviceEnumerator class'
//!         {
//!             InprocServer32 = s '%MODULE%' { val ThreadingModel = s 'Both' }
//!         }
//!     }
//! }
//! ```
//!
//! - 先换变量：`%名字%` 换成给的值，`%%` 是一个 `%`；没给的变量是错。
//! - 根键：`HKCR`、`HKCU`、`HKLM`、`HKU` 和全名四种。
//! - 键：`[ForceRemove | NoRemove] 名字 [= 类型 值] [{ … }]`；`val 名字 = 类型 值` 是值；`Delete 名字` 删这把键。
//!   关键字不分大小写；名字可以带单引号，引号里两个单引号是一个单引号。
//! - 类型：`s` 字符串（REG_SZ）、`d` 数（REG_DWORD，十进制或 0x 开头的十六进制）、`b` 二进制（十六进制，两位一个字节）。
//! - 登记时：键没有就建（前面没有的一段段建），`ForceRemove` 先把原来的连子键一起删了再建，`NoRemove` 只管取消登记，
//!   登记时和普通的键一样；`Delete` 连子键一起删。
//!
//! 运行时（Wine）的 dll 把脚本放在 `WINE_REGISTRY` 类的资源里，用的就是这几样（数过：变量只有 MODULE、SystemRoot，类型只有 s、d、b）。

use std::collections::BTreeMap;

use crate::registry::view;
use crate::seed;

pub const REG_SZ: u32 = 1;
pub const REG_EXPAND_SZ: u32 = 2;
pub const REG_BINARY: u32 = 3;
pub const REG_DWORD: u32 = 4;
pub const REG_LINK: u32 = 6;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Root {
    ClassesRoot,
    CurrentUser,
    LocalMachine,
    Users,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Data {
    Text(String),
    /// 里面的 `%名字%` 由读的程序展开。注册脚本里没有这种，系统自带的登记项（[`crate::system_keys`]）用
    Expand(String),
    Number(u32),
    Bytes(Vec<u8>),
    /// 链接指着哪把键（从 `\REGISTRY` 写起）。也只有系统自带的用
    Link(String),
}

impl Data {
    /// 写进注册表的类型和字节（字符串是 UTF-16，带结尾的 0）
    pub fn kind_and_bytes(&self) -> (u32, Vec<u8>) {
        let text = |text: &str| text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
        match self {
            Data::Text(t) => (REG_SZ, text(t)),
            Data::Expand(t) => (REG_EXPAND_SZ, text(t)),
            Data::Number(n) => (REG_DWORD, n.to_le_bytes().to_vec()),
            Data::Bytes(b) => (REG_BINARY, b.clone()),
            Data::Link(to) => (REG_LINK, to.encode_utf16().flat_map(u16::to_le_bytes).collect()),
        }
    }
}

/// 脚本照「登记」的意思拆成的一步步
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Step {
    /// 建好这把键；`replace`（ForceRemove）先连子键删了再建；`default` 是键本身的值
    Key { root: Root, path: Vec<String>, replace: bool, default: Option<Data> },
    /// 键 `path` 下面名字叫 `name` 的值
    Value { root: Root, path: Vec<String>, name: String, data: Data },
    /// 连子键一起删（没有就算了）
    Delete { root: Root, path: Vec<String> },
}

/// 换变量（文档「Using Replaceable Parameters」）
pub fn substitute(script: &str, vars: &[(&str, &str)]) -> Result<String, String> {
    let mut out = String::with_capacity(script.len());
    let mut rest = script;
    while let Some(at) = rest.find('%') {
        out.push_str(&rest[..at]);
        let after = &rest[at + 1..];
        let end = after.find('%').ok_or_else(|| "变量少了结尾的 %".to_string())?;
        let name = &after[..end];
        if name.is_empty() {
            out.push('%');
        } else {
            let value = vars
                .iter()
                .find(|(n, _)| n.eq_ignore_ascii_case(name))
                .ok_or_else(|| format!("没给的变量 %{name}%"))?;
            out.push_str(value.1);
        }
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    Ok(out)
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Token {
    Open,
    Close,
    Equals,
    /// 带引号的（只能当名字、值）
    Quoted(String),
    Word(String),
}

fn tokens(text: &str) -> Result<Vec<Token>, String> {
    let mut out = Vec::new();
    let mut chars = text.chars().peekable();
    while let Some(&c) = chars.peek() {
        match c {
            c if c.is_whitespace() || c == '\0' => {
                chars.next();
            }
            '{' => {
                chars.next();
                // `{` 后面紧跟着别的字：没加引号的 GUID（`{c8b522cb-…}`），到 `}` 为止是一个名字
                match chars.peek() {
                    Some(&next) if !next.is_whitespace() && next != '\0' && next != '}' => {
                        let mut s = String::from('{');
                        loop {
                            match chars.next() {
                                None => return Err("没加引号的 {… 没有结尾".into()),
                                Some('}') => break,
                                Some(c) => s.push(c),
                            }
                        }
                        s.push('}');
                        out.push(Token::Word(s));
                    }
                    _ => out.push(Token::Open),
                }
            }
            '}' | '=' => {
                chars.next();
                out.push(if c == '}' { Token::Close } else { Token::Equals });
            }
            '\'' => {
                chars.next();
                let mut s = String::new();
                loop {
                    match chars.next() {
                        None => return Err("引号没有结尾".into()),
                        Some('\'') if chars.peek() == Some(&'\'') => {
                            chars.next();
                            s.push('\'');
                        }
                        Some('\'') => break,
                        Some(c) => s.push(c),
                    }
                }
                out.push(Token::Quoted(s));
            }
            _ => {
                let mut s = String::new();
                while let Some(&c) = chars.peek() {
                    if c.is_whitespace() || matches!(c, '{' | '}' | '=' | '\'' | '\0') {
                        break;
                    }
                    s.push(c);
                    chars.next();
                }
                out.push(Token::Word(s));
            }
        }
    }
    Ok(out)
}

struct Parser {
    tokens: Vec<Token>,
    at: usize,
    steps: Vec<Step>,
}

impl Parser {
    fn next(&mut self) -> Option<Token> {
        let t = self.tokens.get(self.at).cloned();
        self.at += 1;
        t
    }

    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.at)
    }

    fn name(&mut self) -> Result<String, String> {
        match self.next() {
            Some(Token::Quoted(s) | Token::Word(s)) => Ok(s),
            other => Err(format!("这里要名字，是 {other:?}")),
        }
    }

    fn data(&mut self) -> Result<Data, String> {
        let kind = match self.next() {
            Some(Token::Word(k)) => k,
            other => Err(format!("这里要值的类型，是 {other:?}"))?,
        };
        let value = self.name()?;
        match kind.to_ascii_lowercase().as_str() {
            "s" => Ok(Data::Text(value)),
            "d" => {
                let parsed = match value.strip_prefix("0x").or_else(|| value.strip_prefix("0X")) {
                    Some(hex) => u32::from_str_radix(hex, 16),
                    None => value.parse::<u32>(),
                };
                parsed.map(Data::Number).map_err(|_| format!("不是数：{value}"))
            }
            "b" => {
                if !value.len().is_multiple_of(2) {
                    return Err(format!("二进制的位数不是双数：{value}"));
                }
                (0..value.len())
                    .step_by(2)
                    .map(|i| u8::from_str_radix(&value[i..i + 2], 16).map_err(|_| format!("不是十六进制：{value}")))
                    .collect::<Result<Vec<u8>, String>>()
                    .map(Data::Bytes)
            }
            _ => Err(format!("还没做的值类型 {kind}")),
        }
    }

    /// 一对大括号里面的，`path` 是外面那把键
    fn body(&mut self, root: Root, path: &[String]) -> Result<(), String> {
        loop {
            let token = self.next().ok_or("大括号没有结尾")?;
            let word = match token {
                Token::Close => return Ok(()),
                Token::Word(w) => Some(w),
                Token::Quoted(_) => None,
                other => return Err(format!("这里要键，是 {other:?}")),
            };
            let keyword = word.as_deref().map(str::to_ascii_lowercase);
            match keyword.as_deref() {
                Some("val") => {
                    let name = self.name()?;
                    if self.next() != Some(Token::Equals) {
                        return Err(format!("值 {name} 后面要 ="));
                    }
                    let data = self.data()?;
                    self.steps.push(Step::Value { root, path: path.to_vec(), name, data });
                    continue;
                }
                Some("delete") => {
                    let name = self.name()?;
                    self.steps.push(Step::Delete { root, path: [path, &[name]].concat() });
                    continue;
                }
                _ => {}
            }
            let (replace, name) = match keyword.as_deref() {
                Some("forceremove") => (true, self.name()?),
                Some("noremove") => (false, self.name()?),
                _ => {
                    self.at -= 1;
                    (false, self.name()?)
                }
            };
            let default = if self.peek() == Some(&Token::Equals) {
                self.next();
                Some(self.data()?)
            } else {
                None
            };
            let path = [path, &[name]].concat();
            self.steps.push(Step::Key { root, path: path.clone(), replace, default });
            if self.peek() == Some(&Token::Open) {
                self.next();
                self.body(root, &path)?;
            }
        }
    }
}

/// 整段脚本（已经换好变量）拆成一步步；写错的地方答错，说在哪
pub fn parse(text: &str) -> Result<Vec<Step>, String> {
    let mut p = Parser { tokens: tokens(text)?, at: 0, steps: Vec::new() };
    while let Some(token) = p.next() {
        let root = match token {
            Token::Word(w) => match w.to_ascii_uppercase().as_str() {
                "HKCR" | "HKEY_CLASSES_ROOT" => Root::ClassesRoot,
                "HKCU" | "HKEY_CURRENT_USER" => Root::CurrentUser,
                "HKLM" | "HKEY_LOCAL_MACHINE" => Root::LocalMachine,
                "HKU" | "HKEY_USERS" => Root::Users,
                _ => return Err(format!("还没做的根键 {w}")),
            },
            other => return Err(format!("这里要根键，是 {other:?}")),
        };
        if p.next() != Some(Token::Open) {
            return Err("根键后面要 {".into());
        }
        p.body(root, &[])?;
    }
    Ok(p.steps)
}

/// 根键在 `\Registry` 下面的路径（HKCR 是 `\Registry\Machine\Software\Classes`，和 Wine 的 kernelbase 打开的一样）
fn root_path(root: Root, user: &str) -> Vec<String> {
    let parts: &[&str] = match root {
        Root::ClassesRoot => &["MACHINE", "SOFTWARE", "Classes"],
        Root::LocalMachine => &["MACHINE"],
        Root::Users => &["USER"],
        Root::CurrentUser => &["USER", user],
    };
    parts.iter().map(|s| s.to_string()).collect()
}

/// 种子里的一把键：名字（第一次写的写法）、值（名字不分大小写，后写的换掉先写的）、子键（按大写的名字）
#[derive(Debug, Default)]
struct Node {
    name: String,
    values: Vec<(String, u32, Vec<u8>)>,
    // ADR 0262。很多键只有一个子键。BTreeMap 一次留好几格，每个空格只留指针，
    // 不为它也留一整把键。仍按大写的名字排，写出的种子次序不变。
    children: BTreeMap<Box<str>, Box<Node>>,
}

impl Node {
    fn child(&mut self, name: &str) -> &mut Node {
        self.children
            .entry(name.to_uppercase().into_boxed_str())
            .or_insert_with(|| Box::new(Node { name: name.to_string(), ..Node::default() }))
    }

    fn walk(&mut self, parts: &[String]) -> &mut Node {
        parts.iter().fold(self, |node, part| node.child(part))
    }

    fn remove(&mut self, parts: &[String]) {
        if let Some((last, parent)) = parts.split_last() {
            let mut node = self;
            for part in parent {
                match node.children.get_mut(part.to_uppercase().as_str()) {
                    Some(next) => node = next,
                    None => return,
                }
            }
            node.children.remove(last.to_uppercase().as_str());
        }
    }

    fn set(&mut self, name: &str, data: &Data) {
        let (kind, bytes) = data.kind_and_bytes();
        let folded = name.to_uppercase();
        match self.values.iter_mut().find(|(n, _, _)| n.to_uppercase() == folded) {
            Some(old) => (old.1, old.2) = (kind, bytes),
            None => {
                // ADR 0262。多数键只有一两个值，开头按个留位，再多才成倍长。
                if self.values.len() < 2 {
                    self.values.reserve_exact(1);
                }
                self.values.push((name.to_string(), kind, bytes));
            }
        }
    }

    fn write(&self, w: &mut seed::Writer) {
        w.key(&self.name, &self.values, |w| {
            for child in self.children.values() {
                child.write(w);
            }
            self.children.len() as u32
        });
    }
}

/// 运行时的安装脚本（`share/wine/wine.inf`）说要叫 DllRegisterServer 登记的 dll：它们登记的东西有一部分是代码写的，不在注册脚本里
/// （WIC 的解码器、DirectShow 的滤镜、验签名的几家）。照文档「INF RegisterDlls directive」读 `[RegisterDllsSection]`，一行一个
/// `文件夹号,子文件夹,文件名,标志[,…]`，只要 system32（11）里直接放着的、标志里有 FLG_REGSVR_DLLREGISTER（1）的 dll
pub fn registers_itself(inf: &str) -> Vec<String> {
    const SYSTEM32: &str = "11";
    let lines = inf.lines().map(|line| line.split(';').next().unwrap_or("").trim());
    let section = lines.skip_while(|line| !line.eq_ignore_ascii_case("[RegisterDllsSection]")).skip(1);
    section
        .take_while(|line| !line.starts_with('['))
        .filter_map(|line| {
            let parts: Vec<&str> = line.split(',').map(str::trim).collect();
            let &[SYSTEM32, "", name, flags, ..] = parts.as_slice() else { return None };
            let calls = flags.parse::<u32>().is_ok_and(|flags| flags & 1 != 0);
            (calls && !name.is_empty() && !name.to_ascii_lowercase().ends_with(".exe")).then(|| name.to_string())
        })
        .collect()
}

/// 照「登记」的意思跑出来的键树，最后摆成种子（[`crate::seed`]）
#[derive(Debug)]
pub struct Tree {
    root: Node,
    user: String,
}

impl Tree {
    /// `user` 是当前用户的 SID 写成的字（HKCU 在 `\Registry\User\<它>`）
    pub fn new(user: &str) -> Tree {
        let mut root = Node { name: "REGISTRY".into(), ..Node::default() };
        // 用户的 `Software\Classes` 是链接，指着另一份（真 Windows 上开它，名字答 `\REGISTRY\USER\<SID>_Classes`，wowreg.c 的 CU/）
        let parts = |path: String| path.split('\\').map(str::to_string).collect::<Vec<_>>();
        root.walk(&parts(r"USER\.DEFAULT\Software".into()));
        root.walk(&parts(format!(r"USER\{user}_Classes\WOW6432Node")));
        let classes = Data::Link(format!(r"\REGISTRY\USER\{user}_Classes"));
        root.walk(&parts(format!(r"USER\{user}\SOFTWARE\Classes"))).set(view::LINK_VALUE, &classes);
        Tree { root, user: user.to_string() }
    }

    /// 从摆好的种子（[`crate::seed`]）接着；读不懂的 None
    pub fn from_seed(user: &str, bytes: &[u8]) -> Option<Tree> {
        fn load(bytes: &[u8], at: usize, depth: usize) -> Option<Node> {
            // 盘上的种子可能坏了。递归不能跟着一串嵌套的假键耗尽栈。
            let next = depth.checked_sub(1)?;
            let read = seed::read(bytes, at)?;
            let text = |name: &[u16]| String::from_utf16(name).ok();
            // 备好的种子已给出值数，照实留位。
            let mut values = Vec::with_capacity(read.values.len());
            for (name, kind, data) in read.values {
                values.push((text(&name)?, kind, data.to_vec()));
            }
            let children = read.children.iter().map(|at| {
                let child = load(bytes, *at, next)?;
                Some((child.name.to_uppercase().into_boxed_str(), Box::new(child)))
            });
            Some(Node { name: text(&read.name)?, values, children: children.collect::<Option<_>>()? })
        }
        Some(Tree { root: load(bytes, 0, 128)?, user: user.to_string() })
    }

    /// 照「登记」的意思跑一段脚本拆出来的步
    pub fn register(&mut self, steps: &[Step]) {
        self.run(steps, false);
    }

    /// 同 [`Tree::register`]，是 32 位的 dll 登记自己：键落在 32 位那边，字也照那边的改（[`crate::registry::view`]）
    pub fn register_low(&mut self, steps: &[Step]) {
        self.run(steps, true);
    }

    fn run(&mut self, steps: &[Step], low: bool) {
        // 树的根自己不写在路径里，算哪一边的、换不换字都要从它写起
        let from_root = |full: &[String]| [&["REGISTRY".to_string()][..], full].concat();
        let place = |root: &Root, path: &[String]| {
            let mut full = [root_path(*root, &self.user), path.to_vec()].concat();
            // 摆的时候不走链接：直接摆在它指着的那头
            let classes = |full: &[String]| {
                let is = |at: usize, name: &str| full[at].eq_ignore_ascii_case(name);
                full.len() > 3 && is(0, "USER") && is(1, &self.user) && is(2, "SOFTWARE") && is(3, "Classes")
            };
            if classes(&full) {
                full.splice(1..4, [format!("{}_Classes", self.user)]);
            }
            match if low { view::narrow_parts(&from_root(&full)) } else { None } {
                Some(low) => low[1..].to_vec(),
                None => full,
            }
        };
        let word = |full: &[String], data: &Data| match data {
            Data::Text(text) if low => Data::Text(view::reword_text(&from_root(full), text)),
            Data::Expand(text) if low => Data::Expand(view::reword_text(&from_root(full), text)),
            data => data.clone(),
        };
        for step in steps {
            match step {
                Step::Key { root, path, replace, default } => {
                    let full = place(root, path);
                    if *replace {
                        self.root.remove(&full);
                    }
                    let node = self.root.walk(&full);
                    if let Some(data) = default {
                        node.set("", &word(&full, data));
                    }
                }
                Step::Value { root, path, name, data } => {
                    let full = place(root, path);
                    self.root.walk(&full).set(name, &word(&full, data));
                }
                Step::Delete { root, path } => {
                    let full = place(root, path);
                    self.root.remove(&full);
                }
            }
        }
    }

    /// 摆成种子
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut w = seed::Writer::new();
        self.root.write(&mut w);
        w.bytes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 种子读回来接着登记，和一口气登记的一个字节不差
    #[test]
    fn a_seed_can_be_taken_up_again() {
        let step = |path: &str, name: &str, text: &str| Step::Value {
            root: Root::LocalMachine,
            path: path.split('\\').map(str::to_string).collect(),
            name: name.into(),
            data: Data::Text(text.into()),
        };
        let (one, two) =
            ([step(r"SOFTWARE\B", "x", "1"), step("System", "Name", "旧的")], [step("SYSTEM", "name", "新的")]);
        let mut whole = Tree::new("S-1-5-21-1");
        whole.register(&one);
        let mut again = Tree::from_seed("S-1-5-21-1", &whole.to_bytes()).unwrap();
        assert_eq!(again.to_bytes(), whole.to_bytes());
        whole.register(&two);
        again.register(&two);
        assert_eq!(again.to_bytes(), whole.to_bytes());
        assert!(Tree::from_seed("S-1-5-21-1", &whole.to_bytes()[..40]).is_none());
    }

    const SCRIPT: &str = "HKCR\n{\n    NoRemove CLSID\n    {\n        '{BCDE0395-E52F-467C-8E3D-C4579291692E}' = s 'MMDeviceEnumerator class'\n        {\n            InprocServer32 = s '%MODULE%' { val ThreadingModel = s 'Both' }\n        }\n    }\n}\n";

    fn path(parts: &[&str]) -> Vec<String> {
        parts.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn the_setup_script_names_the_dlls_that_register_themselves() {
        let inf = "[Other]\r\n11,,no.dll,1\r\n[RegisterDllsSection]\r\n;;some first\r\n11,,shell32.dll,1\r\n\r\n\
                   11,,L3codecx.ax,1 ; mp3\r\n55,,printer.drv,1\r\n11,sub,deep.dll,1\r\n11,,browser.exe,1\r\n\
                   11,,installs.dll,2\r\n11,,short.dll\r\n; 32bit\r\n[Next]\r\n11,,later.dll,1\r\n";
        assert_eq!(registers_itself(inf), ["shell32.dll", "L3codecx.ax"]);
        assert!(registers_itself("").is_empty());
    }

    #[test]
    fn variables_are_replaced_and_double_percent_is_one() {
        let vars = [("MODULE", r"C:\windows\system32\mmdevapi.dll"), ("SystemRoot", r"C:\windows")];
        assert_eq!(
            substitute("'%MODULE%' '\"%SystemRoot%\\notepad.exe\" %%1'", &vars).unwrap(),
            r#"'C:\windows\system32\mmdevapi.dll' '"C:\windows\notepad.exe" %1'"#
        );
        assert!(substitute("%NOPE%", &vars).is_err());
        assert!(substitute("100%", &vars).is_err());
    }

    #[test]
    fn the_class_script_becomes_keys_and_values() {
        let text = substitute(SCRIPT, &[("MODULE", r"C:\windows\system32\mmdevapi.dll")]).unwrap();
        let clsid = path(&["CLSID", "{BCDE0395-E52F-467C-8E3D-C4579291692E}"]);
        let server = [clsid.clone(), path(&["InprocServer32"])].concat();
        assert_eq!(
            parse(&text).unwrap(),
            [
                Step::Key { root: Root::ClassesRoot, path: path(&["CLSID"]), replace: false, default: None },
                Step::Key {
                    root: Root::ClassesRoot,
                    path: clsid,
                    replace: false,
                    default: Some(Data::Text("MMDeviceEnumerator class".into())),
                },
                Step::Key {
                    root: Root::ClassesRoot,
                    path: server.clone(),
                    replace: false,
                    default: Some(Data::Text(r"C:\windows\system32\mmdevapi.dll".into())),
                },
                Step::Value {
                    root: Root::ClassesRoot,
                    path: server,
                    name: "ThreadingModel".into(),
                    data: Data::Text("Both".into()),
                },
            ]
        );
    }

    #[test]
    fn numbers_bytes_quotes_and_keywords() {
        let steps = parse(
            "hklm { noremove Software { ForceRemove 'It''s' { val 'A b' = d 2000 val H = d 0x10 val B = b 0aff00 \
             val E = s '' } Delete Old } }",
        )
        .unwrap();
        let it = path(&["Software", "It's"]);
        assert_eq!(steps[1], Step::Key { root: Root::LocalMachine, path: it.clone(), replace: true, default: None });
        let value = |name: &str, data: Data| Step::Value {
            root: Root::LocalMachine,
            path: it.clone(),
            name: name.into(),
            data,
        };
        assert_eq!(steps[2], value("A b", Data::Number(2000)));
        assert_eq!(steps[3], value("H", Data::Number(16)));
        assert_eq!(steps[4], value("B", Data::Bytes(vec![0x0a, 0xff, 0x00])));
        assert_eq!(steps[5], value("E", Data::Text(String::new())));
        assert_eq!(steps[6], Step::Delete { root: Root::LocalMachine, path: path(&["Software", "Old"]) });
    }

    /// ATL 的脚本常把 GUID 不加引号写（`NoRemove {c8b522cb-…} = s 'x'`）；`{` 后面是空白才是大括号
    #[test]
    fn bare_guids_are_names() {
        let steps =
            parse("HKCR { NoRemove CLSID { NoRemove {c8b522cb-5cf3} = s 'M' { val V = d 4294967295 } } }").unwrap();
        assert_eq!(
            steps[1],
            Step::Key {
                root: Root::ClassesRoot,
                path: path(&["CLSID", "{c8b522cb-5cf3}"]),
                replace: false,
                default: Some(Data::Text("M".into())),
            }
        );
        assert!(matches!(&steps[2], Step::Value { data: Data::Number(u32::MAX), .. }));
        assert!(parse("HKCR {}").unwrap().is_empty(), "空的大括号");
    }

    #[test]
    fn mistakes_are_errors() {
        for bad in [
            "HKXX { }",
            "HKCR { a",
            "HKCR { val a s 'x' }",
            "HKCR { a = q 'x' }",
            "HKCR { a = d 'x' }",
            "HKCR { a = b 'abc' }",
            "HKCR { 'x }",
        ] {
            assert!(parse(bad).is_err(), "{bad}");
        }
    }

    /// 跑出来的键树摆成种子，接到注册表上，打开、读值都照脚本写的
    /// 32 位的 dll 登记的类落在 32 位那边，不碰 64 位那边同一个类；两边共用的（ProgID）是同一把
    #[test]
    fn a_32_bit_dll_registers_on_its_own_side() {
        let script = r"HKCR { NoRemove CLSID { '{1}' { InprocServer32 = s '%MODULE%' } } Prog.1 = s '%MODULE%' }";
        let steps = |module: &str| parse(&substitute(script, &[("MODULE", module)]).unwrap()).unwrap();
        let mut tree = Tree::new("S-1");
        tree.register(&steps(r"C:\windows\system32\a.dll"));
        tree.register_low(&steps(r"C:\windows\syswow64\a.dll"));
        let registry = crate::registry::Registry::new("S-1");
        assert!(registry.attach_seed(std::sync::Arc::new(tree.to_bytes()), 7));
        let read = |path: &str| {
            let path: Vec<u16> = format!(r"\REGISTRY\MACHINE\SOFTWARE\Classes\{path}").encode_utf16().collect();
            registry.open(None, &path, 0).unwrap().text(&[]).unwrap()
        };
        assert_eq!(read(r"CLSID\{1}\InprocServer32"), r"C:\windows\system32\a.dll");
        assert_eq!(read(r"WOW6432Node\CLSID\{1}\InprocServer32"), r"C:\windows\syswow64\a.dll");
        assert_eq!(read("Prog.1"), r"C:\windows\syswow64\a.dll");
    }

    /// 32 位的 dll 自己写死了 system32 的，两种字都改成 SysWow64（wowreg.c 的 write_clsid_0_*、write_prog_0_*）；删也只删自己那边的；
    /// 往用户的 `Software\Classes` 写的落在它指着的那头
    #[test]
    fn a_32_bit_dll_writes_and_deletes_like_a_32_bit_program() {
        let steps = |script: &str| parse(&substitute(script, &[]).unwrap()).unwrap();
        let mut tree = Tree::new("S-1");
        let mut both = steps(r"HKCR { NoRemove CLSID { '{1}' { val a = s 'C:\Windows\System32\a' } '{2}' } }");
        both.push(Step::Value {
            root: Root::ClassesRoot,
            path: vec!["CLSID".into(), "{1}".into()],
            name: "b".into(),
            data: Data::Expand(r"%SystemRoot%\system32\a".into()),
        });
        tree.register(&both);
        tree.register_low(&both);
        tree.register_low(&steps("HKCR { NoRemove CLSID { Delete '{2}' } }"));
        tree.register(&steps("HKCU { NoRemove Software { NoRemove Classes { Mine = s 'x' } } }"));
        let registry = crate::registry::Registry::new("S-1");
        assert!(registry.attach_seed(std::sync::Arc::new(tree.to_bytes()), 7));
        let wide = |text: &str| text.encode_utf16().collect::<Vec<u16>>();
        let open = |path: &str| registry.open(None, &wide(path), 0);
        let classes = r"\REGISTRY\MACHINE\SOFTWARE\Classes";
        for (side, a, b) in [
            ("", r"C:\Windows\System32\a", r"%SystemRoot%\system32\a"),
            (r"WOW6432Node\", r"C:\Windows\SysWow64\a", r"%SystemRoot%\SysWow64\a"),
        ] {
            let key = open(&format!(r"{classes}\{side}CLSID\{{1}}")).unwrap();
            assert_eq!((key.text(&wide("a")).as_deref(), key.text(&wide("b")).as_deref()), (Some(a), Some(b)));
            assert_eq!(open(&format!(r"{classes}\{side}CLSID\{{2}}")).is_ok(), side.is_empty(), "{side}");
        }
        // 真 Windows 上开它名字答 `<用户>_Classes`（wowreg.c 的 CU/Software.Classes.CLSID）
        let own = open(r"\REGISTRY\USER\S-1\SOFTWARE\Classes").unwrap();
        assert_eq!(String::from_utf16_lossy(&own.path()), r"\REGISTRY\USER\S-1_Classes");
        for path in [r"\REGISTRY\USER\S-1\SOFTWARE\Classes\Mine", r"\REGISTRY\USER\S-1_Classes\Mine"] {
            assert_eq!(open(path).unwrap().text(&[]).as_deref(), Some("x"), "{path}");
        }
        // 没登录过的用户也有 `Software`（wowreg.c 的 native_user_0）
        open(r"\REGISTRY\USER\.DEFAULT\Software").unwrap();
    }

    #[test]
    fn registering_fills_the_registry_through_a_seed() {
        use crate::registry::{Key, Registry};
        use std::sync::Arc;
        let wide = |s: &str| s.encode_utf16().collect::<Vec<u16>>();
        let text = substitute(SCRIPT, &[("MODULE", r"C:\windows\system32\mmdevapi.dll")]).unwrap();
        let mut tree = Tree::new("S-1-5-21-1");
        tree.register(&parse(&text).unwrap());
        // ForceRemove 连子键一起换掉；Delete 删掉
        tree.register(&parse("HKCU { Software { ForceRemove X { Y } } }").unwrap());
        tree.register(&parse("HKCU { Software { ForceRemove X { Z } } }").unwrap());
        tree.register(&parse("HKCU { Software { Gone { val v = s 'x' } } }").unwrap());
        tree.register(&parse("HKCU { Software { Delete Gone } }").unwrap());
        let registry = Registry::new("S-1-5-21-1");
        assert!(registry.attach_seed(std::sync::Arc::new(tree.to_bytes()), 0));
        let open = |name: &str| registry.open(None, &wide(name), 0);
        let server =
            open(r"\Registry\Machine\Software\Classes\CLSID\{bcde0395-e52f-467c-8e3d-c4579291692e}\InprocServer32")
                .unwrap();
        let text_of = |key: &Arc<Key>, name: &str| {
            // 第 2 类（KeyValuePartialInformation）：类型、长度之后是数据
            let answer = key.query_value(&wide(name), 2).unwrap();
            let data = &answer.bytes[12..];
            let units: Vec<u16> =
                data.chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|&u| u != 0).collect();
            String::from_utf16_lossy(&units)
        };
        assert_eq!(text_of(&server, ""), r"C:\windows\system32\mmdevapi.dll");
        assert_eq!(text_of(&server, "ThreadingModel"), "Both");
        assert!(open(r"\Registry\User\S-1-5-21-1\Software\X\Z").is_ok());
        assert!(open(r"\Registry\User\S-1-5-21-1\Software\X\Y").is_err());
        assert!(open(r"\Registry\User\S-1-5-21-1\Software\Gone").is_err());
        // 原来就有的键（Registry::new 建的 SOFTWARE）和种子里的合在一起
        assert!(open(r"\Registry\Machine\Software").is_ok());
    }
}
