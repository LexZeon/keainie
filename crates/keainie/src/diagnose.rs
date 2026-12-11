//! `keainie diagnose`：把自检、运行时、环境设置和最近的日志打成一个文本文件，抹掉隐私，方便附进 issue（B63，ADR 0083）。

use std::fmt::Write as _;
use std::io::{Read, Seek, SeekFrom, Write as _};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use keainie_core::{EnvConfig, Home, Runtime};

/// 放最新的几个日志、每个放最后几行、一行最多几个字。
const LOG_FILES: usize = 5;
const LOG_LINES: usize = 150;
const LINE_CHARS: usize = 400;
/// 每个日志只读最后这么多字节：Wine 的日志可能有几百 MB。
const TAIL_BYTES: u64 = 512 * 1024;
/// 这些前缀的环境变量照原样写：都是 Wine、图形层、Keainie 自己的开关。别的（可能是令牌、账号）只写名字。
use keainie_core::runlog::SHOWN_VARS;

/// 抹掉隐私：Mac 的用户目录、用户名、电脑名、邮箱、Steam 账号、IP 地址。
/// 宁可多抹：报告是要贴到公开的 issue 里的。
pub struct Redactor {
    home: String,
    /// （小写的词，换成什么），长的在前，免得短的先把长的拆开
    words: Vec<(String, &'static str)>,
}

impl Redactor {
    pub fn new(home: &Path, user: &str, hosts: &[String]) -> Self {
        let mut words = Vec::new();
        add_word(&mut words, user, "<用户名>");
        if let Some(n) = home.file_name() {
            add_word(&mut words, &n.to_string_lossy(), "<用户名>");
        }
        for h in hosts {
            add_word(&mut words, h, "<电脑名>");
            // Wine 里的电脑名是 NetBIOS 名：最多 15 个字符
            add_word(&mut words, &h.chars().take(15).collect::<String>(), "<电脑名>");
        }
        words.sort_by_key(|(w, _)| std::cmp::Reverse(w.len()));
        let home = home.to_string_lossy().trim_end_matches('/').to_ascii_lowercase();
        Self { home: if home.len() >= 3 { home } else { String::new() }, words }
    }

    /// 这台 Mac 的：$HOME、用户名、全名、主机名和电脑名。
    pub fn for_this_mac() -> Self {
        let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
        let user = std::env::var("USER").ok().filter(|u| !u.is_empty()).or_else(|| output("/usr/bin/id", &["-un"]));
        let hosts: Vec<String> = [
            output("/bin/hostname", &["-s"]),
            output("/usr/sbin/scutil", &["--get", "ComputerName"]),
            output("/usr/sbin/scutil", &["--get", "LocalHostName"]),
        ]
        .into_iter()
        .flatten()
        .collect();
        let mut r = Self::new(&home, user.as_deref().unwrap_or_default(), &hosts);
        // 全名（常常是真名）也当用户名抹
        if let Some(full) = output("/usr/bin/id", &["-F"]) {
            r.add(&full, "<用户名>");
        }
        r
    }

    /// 再抹掉一个词（不分大小写，整个词）。
    pub fn add(&mut self, word: &str, label: &'static str) {
        add_word(&mut self.words, word, label);
        self.words.sort_by_key(|(w, _)| std::cmp::Reverse(w.len()));
    }

    /// 环境里 Windows 版 Steam 记住的登录名和昵称：Steam 的输出会进日志。
    pub fn add_steam_users(&mut self, home: &Home) {
        let (envs, _) = keainie_core::env::list(home);
        for e in envs {
            let Ok(dir) = home.env_dir(&e.name) else { continue };
            let file = EnvConfig::prefix_dir(&dir).join("drive_c/Program Files (x86)/Steam/config/loginusers.vdf");
            let Some(v) = std::fs::read_to_string(file).ok().and_then(|t| keainie_core::vdf::parse(&t)) else {
                continue;
            };
            let users = v.get("users").map(keainie_core::vdf::Value::items).unwrap_or_default();
            for (_, u) in users {
                for key in ["AccountName", "PersonaName"] {
                    if let Some(name) = u.str(key) {
                        self.add(name, "<Steam 账号>");
                    }
                }
            }
        }
    }

    pub fn apply(&self, s: &str) -> String {
        let mut out = emails(s);
        if !self.home.is_empty() {
            out = replace_word(&out, &self.home, "~");
        }
        for (w, label) in &self.words {
            out = replace_word(&out, w, label);
        }
        // 第二道保险：参数里的登录凭证（运行日志写的时候已经抹过一次，B88）
        numbers(&steam_accounts(&user_dirs(&keainie_core::runlog::hide_text(&out))))
    }
}

fn add_word(words: &mut Vec<(String, &'static str)>, w: &str, label: &'static str) {
    let w = w.trim().to_ascii_lowercase();
    // 太短的（比如两个字母的用户名）到处都是，抹了报告就没法看了
    if w.chars().count() >= 3 && !words.iter().any(|(x, _)| *x == w) {
        words.push((w, label));
    }
}

fn output(cmd: &str, args: &[&str]) -> Option<String> {
    let o = std::process::Command::new(cmd).args(args).stderr(std::process::Stdio::null()).output().ok()?;
    let s = String::from_utf8_lossy(&o.stdout).trim().to_string();
    (o.status.success() && !s.is_empty()).then_some(s)
}

/// 不分大小写（只管 ASCII）把整个词换掉：词的头尾是字母或数字时，挨着的也不能是字母或数字。
fn replace_word(hay: &str, needle: &str, label: &str) -> String {
    let lower = hay.to_ascii_lowercase();
    let (h, n) = (lower.as_bytes(), needle.as_bytes());
    if n.is_empty() {
        return hay.to_string();
    }
    let word = |b: u8| b.is_ascii_alphanumeric();
    let (mut out, mut last, mut i) = (String::with_capacity(hay.len()), 0, 0);
    // to_ascii_lowercase 不改字节的位置，lower 里的下标在 hay 里一样能用
    while let Some(off) = lower[i..].find(needle) {
        let (s, e) = (i + off, i + off + n.len());
        let left = !word(n[0]) || s == 0 || !word(h[s - 1]);
        let right = !word(n[n.len() - 1]) || e == h.len() || !word(h[e]);
        if left && right {
            out.push_str(&hay[last..s]);
            out.push_str(label);
            (last, i) = (e, e);
        } else {
            i = s + lower[s..].chars().next().map_or(1, char::len_utf8);
        }
    }
    out.push_str(&hay[last..]);
    out
}

fn emails(s: &str) -> String {
    let b = s.as_bytes();
    let local = |c: u8| c.is_ascii_alphanumeric() || b"._%+-".contains(&c);
    let domain = |c: u8| c.is_ascii_alphanumeric() || c == b'.' || c == b'-';
    let (mut out, mut last, mut i) = (String::with_capacity(s.len()), 0, 0);
    while i < b.len() {
        if b[i] == b'@' {
            let mut l = i;
            while l > last && local(b[l - 1]) {
                l -= 1;
            }
            let mut r = i + 1;
            while r < b.len() && domain(b[r]) {
                r += 1;
            }
            while r > i + 1 && matches!(b[r - 1], b'.' | b'-') {
                r -= 1;
            }
            let d = &s[i + 1..r];
            let tld = d.rsplit('.').next().unwrap_or_default();
            if l < i
                && d.contains('.')
                && !d.starts_with('.')
                && tld.len() >= 2
                && tld.bytes().all(|c| c.is_ascii_alphabetic())
            {
                out.push_str(&s[last..l]);
                out.push_str("<邮箱>");
                (last, i) = (r, r);
                continue;
            }
        }
        i += 1;
    }
    out.push_str(&s[last..]);
    out
}

/// 斜杠后面 `Users\<一段>`、`Users/<一段>` 的那一段，不管多长都换掉：用户名不到 3 个字符时不按名字换，
/// 但 Wine 的路径（`Z:\Users\al\…`、`\\?\unix\Users\al\…`）里还是有它。和 bench.sh 的规则一样（ADR 0073）。
fn user_dirs(s: &str) -> String {
    let (lower, b) = (s.to_ascii_lowercase(), s.as_bytes());
    let sep = |c: u8| c == b'/' || c == b'\\';
    let (mut out, mut last, mut from) = (String::with_capacity(s.len()), 0, 0);
    while let Some(off) = lower[from..].find("users") {
        let p = from + off;
        let q = p + "users".len();
        from = q;
        if p == 0 || !sep(b[p - 1]) || q >= b.len() || !sep(b[q]) {
            continue;
        }
        let start = q + 1;
        let mut end = start;
        while end < b.len() && !sep(b[end]) && !b[end].is_ascii_whitespace() && !matches!(b[end], b'"' | b'\'') {
            end += 1;
        }
        // 已经换成占位符的（<用户名>）不再换
        if end > start && b[start] != b'<' {
            out.push_str(&s[last..start]);
            out.push_str("<用户名>");
            last = end;
            from = end;
        }
    }
    out.push_str(&s[last..]);
    out
}

/// Steam 的 `userdata/<账号编号>`。
fn steam_accounts(s: &str) -> String {
    let (lower, b) = (s.to_ascii_lowercase(), s.as_bytes());
    let (mut out, mut last, mut from) = (String::with_capacity(s.len()), 0, 0);
    while let Some(off) = lower[from..].find("userdata") {
        let p = from + off + "userdata".len();
        let mut q = p;
        while q < b.len() && matches!(b[q], b'/' | b'\\') {
            q += 1;
        }
        let mut e = q;
        while e < b.len() && b[e].is_ascii_digit() {
            e += 1;
        }
        if q > p && e > q {
            out.push_str(&s[last..q]);
            out.push_str("<Steam 账号>");
            last = e;
        }
        from = e;
    }
    out.push_str(&s[last..]);
    out
}

/// 一串数字和点：17 位、7656119 开头的是 SteamID；四段、每段 0～255 的是 IP（本机地址 127.x、0.x 不算）。
fn numbers(s: &str) -> String {
    let b = s.as_bytes();
    let (mut out, mut last, mut i) = (String::with_capacity(s.len()), 0, 0);
    while i < b.len() {
        let starts = b[i].is_ascii_digit() && (i == 0 || !(b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'.'));
        if !starts {
            i += 1;
            continue;
        }
        let mut j = i;
        while j < b.len() && (b[j].is_ascii_digit() || b[j] == b'.') {
            j += 1;
        }
        let mut end = j;
        while end > i && b[end - 1] == b'.' {
            end -= 1;
        }
        let glued = j < b.len() && b[j].is_ascii_alphanumeric();
        if let Some(label) = (!glued).then(|| classify(&s[i..end])).flatten() {
            out.push_str(&s[last..i]);
            out.push_str(label);
            last = end;
        }
        i = j;
    }
    out.push_str(&s[last..]);
    out
}

fn classify(run: &str) -> Option<&'static str> {
    if run.len() == 17 && run.starts_with("7656119") && run.bytes().all(|c| c.is_ascii_digit()) {
        return Some("<SteamID>");
    }
    let parts: Vec<&str> = run.split('.').collect();
    let octets: Vec<u16> = parts.iter().filter(|p| (1..=3).contains(&p.len())).filter_map(|p| p.parse().ok()).collect();
    (parts.len() == 4 && octets.len() == 4 && octets.iter().all(|o| *o <= 255) && !matches!(octets[0], 0 | 127))
        .then_some("<IP>")
}

/// 报告里机器自己查不到、要从外面给的部分（测试里换成假的）。
pub struct Input<'a> {
    pub version: &'a str,
    pub when: &'a str,
    pub doctor: &'a str,
    pub runtimes: &'a str,
}

/// 拼出整份报告，返回报告和放进去的日志文件名。
pub fn report(home: &Home, r: &Redactor, input: &Input) -> (String, Vec<String>) {
    let mut s = String::new();
    let _ = writeln!(s, "Keainie 诊断报告（keainie {}，{}）", input.version, input.when);
    s.push_str(
        "发出去之前请自己打开看一遍：已经抹掉了用户名、电脑名、邮箱、Steam 账号和 IP 地址，\
         但日志里可能还有别的私人信息（比如文件和存档的名字），不想公开的直接删掉。\n",
    );
    let _ = write!(s, "\n## 自检\n{}\n", r.apply(input.doctor.trim_end()));
    let _ = write!(s, "\n## 运行时\n{}\n", r.apply(input.runtimes.trim_end()));
    s.push_str("\n## 环境\n");
    let (envs, problems) = keainie_core::env::list(home);
    if envs.is_empty() {
        s.push_str("（还没有环境）\n");
    }
    for e in &envs {
        s.push_str(&r.apply(&env_lines(e)));
    }
    for p in problems {
        let _ = writeln!(s, "！{}", r.apply(&p));
    }
    s.push_str("\n## 最近的日志\n");
    let logs = newest_logs(&home.logs());
    if logs.is_empty() {
        s.push_str("（没有日志）\n");
    }
    let mut names = Vec::new();
    for (path, meta) in logs {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let lines = tail_lines(&path, LOG_LINES);
        let _ =
            writeln!(s, "\n### {}（{}，{}，最后 {} 行）", r.apply(&name), size(meta.len()), age(&meta), lines.len());
        // 开头的启动记录（跑的是什么、什么设置）：日志长的话最后几行里看不到它
        let head = head_lines(&path);
        if !head.is_empty() && lines.first() != head.first() {
            for l in &head {
                s.push_str(&r.apply(l));
                s.push('\n');
            }
            s.push_str("……\n");
        }
        for l in &lines {
            s.push_str(&r.apply(l));
            s.push('\n');
        }
        names.push(name);
    }
    (s, names)
}

fn env_lines(e: &EnvConfig) -> String {
    let text = |v: serde_json::Result<serde_json::Value>| {
        v.ok().and_then(|v| v.as_str().map(str::to_string)).unwrap_or_else(|| "?".into())
    };
    let on = |b: bool| if b { "开" } else { "关" };
    let applied = |same: bool| if same { "已写入" } else { "下次启动时写入" };
    let user = match e.username.as_deref() {
        None => "运行时默认",
        Some(keainie_core::env::NEW_ENV_USERNAME) => keainie_core::env::NEW_ENV_USERNAME,
        // 自己起的用户名可能是真名
        Some(_) => "自定义（已隐藏）",
    };
    let mut s = format!(
        "- {}：运行时 {}，图形 {}，同步 {}，Retina {}（{}），DPI {}（{}），外壳 {}（{}），手柄 {}（{}），AVX {}，设置版本 {}，Windows 用户名 {user}\n",
        e.name,
        e.runtime,
        text(serde_json::to_value(e.graphics)),
        text(serde_json::to_value(e.sync)),
        on(e.retina),
        applied(e.retina == e.retina_applied),
        e.dpi,
        applied(e.dpi == e.dpi_applied),
        on(e.shell),
        applied(e.shell == e.shell_applied),
        if e.gamepad_raw { "原样" } else { "XInput" },
        applied(e.gamepad_raw == e.gamepad_raw_applied),
        if e.advertise_avx { "声明" } else { "不声明" },
        e.prefix_rev,
    );
    if !e.env.is_empty() {
        let vars: Vec<String> = e
            .env
            .iter()
            .map(|(k, v)| {
                let upper = k.to_ascii_uppercase();
                if SHOWN_VARS.iter().any(|p| upper.starts_with(p)) {
                    format!("{k}={v}")
                } else {
                    format!("{k}=<已隐藏>")
                }
            })
            .collect();
        let _ = writeln!(s, "    环境变量：{}", vars.join("、"));
    }
    if let Some(p) = &e.opened_from {
        let _ = writeln!(s, "    从 {} 打开", p.display());
    }
    s
}

fn newest_logs(dir: &Path) -> Vec<(PathBuf, std::fs::Metadata)> {
    let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut v: Vec<_> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "log"))
        .filter_map(|p| std::fs::metadata(&p).ok().filter(|m| m.is_file()).map(|m| (p, m)))
        .collect();
    v.sort_by_key(|(_, m)| std::cmp::Reverse(m.modified().ok()));
    v.truncate(LOG_FILES);
    v
}

fn size(bytes: u64) -> String {
    match bytes {
        0..1024 => format!("{bytes} 字节"),
        1024..1_048_576 => format!("{} KB", bytes / 1024),
        _ => format!("{:.1} MB", bytes as f64 / 1_048_576.0),
    }
}

/// 对查问题没用、又会占满「最后几行」的：MoltenVK 启动时列的一百多行 Vulkan 扩展名。
fn noise(line: &str) -> bool {
    let t = line.trim_start();
    t.len() < line.len() && t.starts_with("VK_")
}

fn age(meta: &std::fs::Metadata) -> String {
    let Some(secs) = meta.modified().ok().and_then(|t| t.elapsed().ok()).map(|d| d.as_secs()) else {
        return "刚刚".into();
    };
    match secs {
        0..60 => "刚刚".into(),
        60..3600 => format!("{} 分钟前", secs / 60),
        3600..86400 => format!("{} 小时前", secs / 3600),
        _ => format!("{} 天前", secs / 86400),
    }
}

/// 文件最后 `n` 行；太长的行截断。
/// 日志开头的启动记录（B88）；没有就是空的。只读开头 4 KB。
fn head_lines(path: &Path) -> Vec<String> {
    let Ok(f) = std::fs::File::open(path) else { return Vec::new() };
    let mut buf = Vec::new();
    let _ = f.take(4096).read_to_end(&mut buf);
    let text = String::from_utf8_lossy(&buf);
    keainie_core::runlog::read_header(&text).map(|v| v.into_iter().map(str::to_string).collect()).unwrap_or_default()
}

pub fn tail_lines(path: &Path, n: usize) -> Vec<String> {
    let Ok(mut f) = std::fs::File::open(path) else { return Vec::new() };
    let len = f.metadata().map(|m| m.len()).unwrap_or(0);
    let start = len.saturating_sub(TAIL_BYTES);
    if f.seek(SeekFrom::Start(start)).is_err() {
        return Vec::new();
    }
    let mut buf = Vec::new();
    let _ = f.take(TAIL_BYTES).read_to_end(&mut buf);
    let text = String::from_utf8_lossy(&buf);
    let mut lines: Vec<&str> = text.lines().collect();
    // 从文件中间开始读的，第一行多半不完整
    if start > 0 && !lines.is_empty() {
        lines.remove(0);
    }
    lines.retain(|l| !noise(l));
    let skip = lines.len().saturating_sub(n);
    lines[skip..]
        .iter()
        .map(|l| {
            if l.chars().count() <= LINE_CHARS {
                l.to_string()
            } else {
                l.chars().take(LINE_CHARS).collect::<String>() + "（这一行太长，后面省略）"
            }
        })
        .collect()
}

/// 只有自己能读写（0600）：报告里有日志，抹过隐私也不该让别的账户看到。
pub fn write(path: &Path, text: &str) -> Result<()> {
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d).with_context(|| format!("创建 {} 失败", d.display()))?;
    }
    let mut f = std::fs::File::options()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)
        .with_context(|| format!("写入 {} 失败", path.display()))?;
    f.set_permissions(std::fs::Permissions::from_mode(0o600))?;
    f.write_all(text.as_bytes()).with_context(|| format!("写入 {} 失败", path.display()))?;
    Ok(())
}

/// 生成报告写到 `out`（默认 `~/.keainie/diagnose/keainie-diagnose-<时间>.txt`），返回路径和放进去的日志。
/// 默认不放桌面：命令行和 Keainie.app 写桌面、下载文件夹会弹系统的权限窗口。
pub fn run(home: &Home, out: Option<PathBuf>) -> Result<(PathBuf, Vec<String>)> {
    let doctor = crate::doctor::human(&crate::doctor::run(home));
    let when = output("/bin/date", &["+%Y-%m-%d %H:%M:%S"]).unwrap_or_default();
    let input = Input { version: env!("CARGO_PKG_VERSION"), when: &when, doctor: &doctor, runtimes: &runtimes(home) };
    let mut r = Redactor::for_this_mac();
    r.add_steam_users(home);
    let (text, logs) = report(home, &r, &input);
    let stamp: String = when.chars().filter(char::is_ascii_digit).collect();
    let stamp = if stamp.len() == 14 { format!("{}-{}", &stamp[..8], &stamp[8..]) } else { "now".into() };
    let path = out.unwrap_or_else(|| home.root().join("diagnose").join(format!("keainie-diagnose-{stamp}.txt")));
    write(&path, &text)?;
    Ok((path, logs))
}

fn runtimes(home: &Home) -> String {
    let host = keainie_core::HostInfo::probe(home.root());
    let (rts, problems) = keainie_wine::discover(home, host.rosetta);
    let mut s = String::new();
    if rts.is_empty() {
        s.push_str("（没有运行时）\n");
    }
    for r in &rts {
        let i = r.info();
        let f = i.features;
        let _ = writeln!(
            s,
            "{} {} [{}] msync {} DXMT {} 外壳 {}{} {}",
            i.id,
            i.version,
            i.archs.join("+"),
            f.msync,
            f.dxmt(),
            f.shell_taskbar,
            if i.needs_rosetta { " 需要 Rosetta" } else { "" },
            i.entry.display()
        );
    }
    for p in problems {
        let _ = writeln!(s, "！{p}");
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r() -> Redactor {
        Redactor::new(Path::new("/Users/alice"), "alice", &["Alices-MacBook-Pro".into(), "Alice's MacBook Pro".into()])
    }

    #[test]
    fn hides_home_username_and_computer_name() {
        let r = r();
        assert_eq!(r.apply("log: /Users/alice/.keainie/logs/a.log"), "log: ~/.keainie/logs/a.log");
        // Wine 里看到的 Mac 用户目录、大小写不一样的也抹掉
        assert_eq!(r.apply(r"Z:\Users\alice\Desktop\x.exe"), r"Z:\Users\<用户名>\Desktop\x.exe");
        assert_eq!(r.apply("C:\\users\\ALICE\\AppData"), "C:\\users\\<用户名>\\AppData");
        // 只抹整个词：别的词里带着用户名的不动
        assert_eq!(r.apply("malice aliceb alice_2"), "malice aliceb <用户名>_2");
        // 电脑名：Wine 里是大写、最多 15 个字符的 NetBIOS 名
        assert_eq!(r.apply("host Alices-MacBook-Pro.local"), "host <电脑名>.local");
        assert_eq!(r.apply("name ALICES-MACBOOK-"), "name <电脑名>");
        assert_eq!(r.apply("on Alice's MacBook Pro now"), "on <电脑名> now");
    }

    #[test]
    fn hides_emails_steam_accounts_and_ips() {
        let r = r();
        assert_eq!(r.apply("mail a.b+c@example.co.jp."), "mail <邮箱>.");
        assert_eq!(r.apply("not@mail x@y"), "not@mail x@y");
        assert_eq!(r.apply("id 76561198012345678 ok"), "id <SteamID> ok");
        // 17 位但不是 Steam 的号段、更长的数字都不动
        assert_eq!(r.apply("12345678901234567 765611980123456789"), "12345678901234567 765611980123456789");
        assert_eq!(r.apply(r"steamapps\..\userdata\12345678\config"), r"steamapps\..\userdata\<Steam 账号>\config");
        assert_eq!(r.apply("Userdata/987/7/remote"), "Userdata/<Steam 账号>/7/remote");
        assert_eq!(r.apply("from 203.0.113.9:443 and 192.168.1.20."), "from <IP>:443 and <IP>.");
        // 本机地址、版本号不动
        assert_eq!(
            r.apply("127.0.0.1 0.0.0.0 1.2.3.4.5 10.0.19041.1 v2.300.1.1"),
            "127.0.0.1 0.0.0.0 1.2.3.4.5 10.0.19041.1 v2.300.1.1"
        );
        // 中文和别的多字节字符原样保留
        assert_eq!(r.apply("错误：alice 的 C 盘 1.1.1.1"), "错误：<用户名> 的 C 盘 <IP>");
    }

    #[test]
    fn hides_steam_login_and_nickname_from_the_env() {
        let root = std::env::temp_dir().join(format!("keainie-diag-steam-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let home = Home::at(root.join(".keainie"));
        let dir = home.env_dir("steam").unwrap();
        EnvConfig::new("steam", "k4").unwrap().save(&dir).unwrap();
        let cfg = EnvConfig::prefix_dir(&dir).join("drive_c/Program Files (x86)/Steam/config");
        std::fs::create_dir_all(&cfg).unwrap();
        std::fs::write(
            cfg.join("loginusers.vdf"),
            "\"users\"\n{\n\t\"76561198000000001\"\n\t{\n\t\t\"AccountName\"\t\t\"gamer_login\"\n\t\t\"PersonaName\"\t\t\"Night Owl\"\n\t}\n}\n",
        )
        .unwrap();
        let mut r = r();
        r.add_steam_users(&home);
        assert_eq!(
            r.apply("Logged on gamer_login as Night Owl (night owls)"),
            "Logged on <Steam 账号> as <Steam 账号> (night owls)"
        );
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn short_usernames_are_not_redacted_everywhere() {
        let r = Redactor::new(Path::new("/Users/al"), "al", &[]);
        assert_eq!(r.apply("/Users/al/x al"), "~/x al");
        // 名字再短，Windows 写法的用户文件夹也要换掉（和 ADR 0073 的 bench.sh 一样，顾问审查 15bcf32）
        assert_eq!(r.apply(r"Z:\Users\al\x"), r"Z:\Users\<用户名>\x");
        assert_eq!(r.apply(r"\\?\unix\Users\al\x"), r"\\?\unix\Users\<用户名>\x");
        assert_eq!(
            r.apply(r#"C:\users\bo "D:/USERS/cy/a" users/x Users"#),
            r#"C:\users\<用户名> "D:/USERS/<用户名>/a" users/x Users"#
        );
    }

    #[test]
    fn report_has_the_newest_logs_tails_and_no_secrets() {
        let root = std::env::temp_dir().join(format!("keainie-diag-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let home = Home::at(root.join(".keainie"));
        let dir = home.env_dir("game").unwrap();
        let mut cfg = EnvConfig::new("game", "k4").unwrap();
        cfg.env.insert("DXMT_LOG_LEVEL".into(), "debug".into());
        cfg.env.insert("STEAM_TOKEN".into(), "s3cr3t".into());
        cfg.username = Some("Alice Smith".into());
        cfg.opened_from = Some(PathBuf::from("/Users/alice/Downloads/Game.exe"));
        cfg.save(&dir).unwrap();
        std::fs::create_dir_all(home.logs()).unwrap();
        // 7 个日志：只要最新的 5 个；每个只要最后 150 行
        for i in 0..7u64 {
            let p = home.logs().join(format!("game-{i}.log"));
            let mut text: String = (0..200).map(|n| format!("log{i} line {n} /Users/alice/x\n")).collect();
            if i == 6 {
                // 开头的启动记录（这里假装第一道没抹到），程序自己又把命令行打了一遍
                let head = format!(
                    "{}\n程序：C:\\Games\\game.exe\n参数：-AUTH_PASSWORD=leak123 --ticket TK999\n{}\n",
                    keainie_core::runlog::HEADER_START,
                    keainie_core::runlog::HEADER_END
                );
                text = head + &text + "cmdline: game.exe -AUTH_PASSWORD=leak456 -epicusername=Alice2\n";
            }
            std::fs::write(&p, text).unwrap();
            let t = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_800_000_000 + i * 60);
            std::fs::File::options().write(true).open(&p).unwrap().set_modified(t).unwrap();
        }
        std::fs::write(home.logs().join("long.txt"), "不是日志").unwrap();
        let input = Input {
            version: "0.1.0",
            when: "2026-12-11 13:00",
            doctor: "✓ apple-silicon /Users/alice",
            runtimes: "k4",
        };
        let (text, logs) = report(&home, &r(), &input);
        assert_eq!(logs, ["game-6.log", "game-5.log", "game-4.log", "game-3.log", "game-2.log"]);
        assert!(text.contains("log6 line 199") && text.contains("log6 line 51 ") && !text.contains("log6 line 50 "));
        // 日志长，最后 150 行里没有开头的启动记录：单独放在前面
        assert!(text.contains(keainie_core::runlog::HEADER_START) && text.contains("程序：C:\\Games\\game.exe"));
        for leak in ["leak123", "TK999", "leak456", "Alice2"] {
            assert!(!text.contains(leak), "{leak} 漏进了报告");
        }
        assert!(!text.contains("log1 line"), "旧日志不放进来");
        assert!(!text.contains("/Users/alice") && !text.contains("alice/"), "{text}");
        assert!(
            text.contains("DXMT_LOG_LEVEL=debug") && text.contains("STEAM_TOKEN=<已隐藏>") && !text.contains("s3cr3t")
        );
        assert!(!text.contains("Alice Smith") && text.contains("Windows 用户名 自定义"), "{text}");
        assert!(text.contains("~/Downloads/Game.exe") && text.contains("✓ apple-silicon ~"));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn very_long_lines_and_huge_logs_are_cut() {
        let root = std::env::temp_dir().join(format!("keainie-diag-big-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let p = root.join("big.log");
        let mut text = "开头\n".repeat(100_000);
        text.push_str(&"长".repeat(2000));
        text.push('\n');
        std::fs::write(&p, &text).unwrap();
        let tail = tail_lines(&p, 3);
        // MoltenVK 列的扩展名不算行数
        let vk = root.join("vk.log");
        std::fs::write(&vk, "a\nb\n\tVK_KHR_surface v25\n\tVK_EXT_metal_objects v2\nc\n").unwrap();
        assert_eq!(tail_lines(&vk, 3), ["a", "b", "c"]);
        assert_eq!((size(512), size(23_871), size(1_200_000)), ("512 字节".into(), "23 KB".into(), "1.1 MB".into()));
        assert_eq!(tail.len(), 3);
        assert_eq!(tail[0], "开头");
        assert!(tail[2].chars().count() < 600 && tail[2].ends_with("（这一行太长，后面省略）"), "{}", tail[2]);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn writes_a_private_file() {
        use std::os::unix::fs::PermissionsExt;
        let root = std::env::temp_dir().join(format!("keainie-diag-w-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let p = root.join("sub").join("d.txt");
        write(&p, "x").unwrap();
        assert_eq!(std::fs::metadata(&p).unwrap().permissions().mode() & 0o777, 0o600);
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "x");
        std::fs::remove_dir_all(&root).unwrap();
    }
}
