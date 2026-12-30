//! `keainie diagnose`：把自检、运行时、环境设置和最近的日志打成一个文本文件，抹掉隐私，方便附进 issue（B63，ADR 0083）。

mod explain;
pub(crate) mod mcp_report;

use std::fmt::Write as _;
use std::io::{Read, Seek, SeekFrom, Write as _};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use keainie_core::runlog::{emails, hide_text, show_var, user_dirs};
use keainie_core::{EnvConfig, Home, Runtime};

/// 放最新的几个日志、每个放最后几行、一行最多几个字。
const LOG_FILES: usize = 5;
const LOG_LINES: usize = 150;
const LINE_CHARS: usize = 400;
/// 每个日志只读最后这么多字节：Wine 的日志可能有几百 MB。
const TAIL_BYTES: u64 = 512 * 1024;

// 抹掉以后留下的记号：报告用什么语言都一样，一眼认得出是抹过的（Codex T-253）
const USER: &str = "<用户名>"; // 不是界面文字
const HOST: &str = "<电脑名>"; // 不是界面文字
const STEAM_ACCOUNT: &str = "<Steam 账号>"; // 不是界面文字
const HIDDEN: &str = "<已隐藏>"; // 不是界面文字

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
        add_word(&mut words, user, USER);
        if let Some(n) = home.file_name() {
            add_word(&mut words, &n.to_string_lossy(), USER);
        }
        for h in hosts.iter().filter(|h| !generic_host(h)) {
            add_word(&mut words, h, HOST);
            // Wine 里的电脑名是 NetBIOS 名：最多 15 个字符
            add_word(&mut words, &h.chars().take(15).collect::<String>(), HOST);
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
            r.add(&full, USER);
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
        let Ok(root) = home.root().canonicalize() else { return };
        let (envs, _) = keainie_core::env::list_with(home, &crate::texts::env_words());
        for e in envs {
            let Ok(dir) = home.env_dir(&e.name) else { continue };
            let Ok(prefix) = EnvConfig::prefix_dir(&dir).canonicalize() else { continue };
            if !prefix.starts_with(&root) {
                continue;
            }
            for program_files in ["Program Files (x86)", "Program Files"] {
                let file = prefix.join("drive_c").join(program_files).join("Steam/config/loginusers.vdf");
                let Ok(file) = file.canonicalize() else { continue };
                if !file.starts_with(&prefix) {
                    continue;
                }
                let Some(v) = std::fs::read_to_string(file).ok().and_then(|t| keainie_core::vdf::parse(&t)) else {
                    continue;
                };
                for (_, user) in v.get("users").map(keainie_core::vdf::Value::items).unwrap_or_default() {
                    for key in ["AccountName", "PersonaName"] {
                        if let Some(name) = user.str(key) {
                            self.add(name, STEAM_ACCOUNT);
                        }
                    }
                }
            }
        }
    }

    pub fn apply(&self, s: &str) -> String {
        // 先抹命令行和认证头，再用本机信息抹用户名等。
        let mut out = emails(&hide_text(s));
        if !self.home.is_empty() {
            out = replace_word(&out, &self.home, "~");
        }
        for (w, label) in &self.words {
            out = replace_word(&out, w, label);
        }
        numbers(&steam_accounts(&user_dirs(&out)))
    }
}

/// 只由苹果的通用名字组成的主机名（`Mac`、`MacBook-Pro-2`、`Mac mini (3)`）：认不出是谁，不当隐私抹。
/// 重启后、网络没给名字时 `hostname -s` 会变成 `Mac`，照抹的话报告里每个「Mac」都没了。至少要有一个带 mac 的词，
/// 其余只能是型号词或者编号；带着人名的（`Alices-MacBook-Pro`）不算。
fn generic_host(h: &str) -> bool {
    let words: Vec<String> =
        h.split(['-', '_', ' ', '(', ')']).filter(|w| !w.is_empty()).map(str::to_ascii_lowercase).collect();
    let model = |w: &str| matches!(w, "mac" | "imac" | "macbook" | "air" | "pro" | "mini" | "studio");
    words.iter().any(|w| w.contains("mac") && model(w))
        && words.iter().all(|w| model(w) || w.bytes().all(|b| b.is_ascii_digit()))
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
            out.push_str(STEAM_ACCOUNT);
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
pub fn report(home: &Home, r: &Redactor, input: &Input, explain: bool) -> (String, Vec<String>) {
    let mut s = String::new();
    let _ = writeln!(s, "{}", tr!("diagnose.report_title", input.version, input.when));
    s.push_str(&tr!("diagnose.review_before_sharing"));
    s.push_str(&tr!("diagnose.self_check", r.apply(input.doctor.trim_end())));
    s.push_str(&tr!("diagnose.runtimes", r.apply(input.runtimes.trim_end())));
    s.push_str(&tr!("diagnose.environments"));
    let (envs, problems) = keainie_core::env::list_with(home, &crate::texts::env_words());
    if envs.is_empty() {
        s.push_str(&tr!("diagnose.no_environments"));
    }
    for e in &envs {
        s.push_str(&r.apply(&env_lines(e)));
    }
    for p in problems {
        let _ = writeln!(s, "{}", tr!("diagnose.problem", r.apply(&p)));
    }
    s.push_str(&tr!("diagnose.recent_logs"));
    let logs = newest_logs(&home.logs());
    if logs.is_empty() {
        s.push_str(&tr!("diagnose.no_logs"));
    }
    let mut names = Vec::new();
    let mut notes = Vec::new();
    for (path, meta) in logs {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let lines = tail_lines(&path, LOG_LINES, r);
        let heading = tr!("diagnose.log_heading", r.apply(&name), size(meta.len()), age(&meta), lines.len());
        let _ = writeln!(s, "{heading}");
        // 开头的启动记录（跑的是什么、什么设置）：日志长的话最后几行里看不到它
        let head = head_lines(&path);
        if !head.is_empty() && lines.first() != head.first() {
            for l in &head {
                s.push_str(&r.apply(l));
                s.push('\n');
            }
            s.push_str(&tr!("diagnose.log_gap"));
        }
        for l in &lines {
            s.push_str(l);
            s.push('\n');
        }
        if explain {
            let mut seen = Vec::new();
            for hint in lines.iter().filter_map(|l| explain::hint(l)) {
                if !seen.contains(&hint) {
                    notes.push(tr!("diagnose.hint_line", r.apply(&name), hint));
                    seen.push(hint);
                }
            }
        }
        names.push(name);
    }
    if explain {
        s.push_str(&tr!("diagnose.possible_causes"));
        if notes.is_empty() {
            s.push_str(&tr!("diagnose.no_known_errors"));
        } else {
            s.push_str(&tr!("diagnose.hint_intro"));
            for note in notes {
                let _ = writeln!(s, "{note}");
            }
        }
    }
    (s, names)
}

fn env_lines(e: &EnvConfig) -> String {
    let text = |v: serde_json::Result<serde_json::Value>| {
        v.ok().and_then(|v| v.as_str().map(str::to_string)).unwrap_or_else(|| "?".into())
    };
    let on = |b: bool| if b { tr!("diagnose.on") } else { tr!("diagnose.off") };
    let applied = |same: bool| if same { tr!("diagnose.applied") } else { tr!("diagnose.apply_next_launch") };
    let user = match e.username.as_deref() {
        None => tr!("diagnose.username_default"),
        Some(keainie_core::env::NEW_ENV_USERNAME) => keainie_core::env::NEW_ENV_USERNAME.to_string(),
        // 自己起的用户名可能是真名
        Some(_) => tr!("diagnose.username_custom"),
    };
    let mut s = tr!(
        "diagnose.environment",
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
        if e.gamepad_raw { tr!("diagnose.controller_raw") } else { "XInput".to_string() },
        applied(e.gamepad_raw == e.gamepad_raw_applied),
        if e.advertise_avx { tr!("diagnose.avx_advertised") } else { tr!("diagnose.avx_not_advertised") },
        e.prefix_rev,
        user,
    );
    if !e.env.is_empty() {
        let vars: Vec<String> =
            e.env.iter().map(|(k, v)| if show_var(k) { format!("{k}={v}") } else { format!("{k}={HIDDEN}") }).collect();
        let _ = writeln!(s, "{}", tr!("diagnose.environment_variables", vars.join(&tr!("doctor.list_separator"))));
    }
    if let Some(p) = &e.opened_from {
        let _ = writeln!(s, "{}", tr!("diagnose.opened_from", p.display()));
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
        0..1024 => tr!("diagnose.bytes", bytes),
        1024..1_048_576 => tr!("cli.size.kb", bytes / 1024),
        _ => tr!("cli.size.mb", format!("{:.1}", bytes as f64 / 1_048_576.0)),
    }
}

/// 对查问题没用、又会占满「最后几行」的：MoltenVK 启动时列的一百多行 Vulkan 扩展名。
fn noise(line: &str) -> bool {
    let t = line.trim_start();
    t.len() < line.len() && t.starts_with("VK_")
}

fn age(meta: &std::fs::Metadata) -> String {
    let Some(secs) = meta.modified().ok().and_then(|t| t.elapsed().ok()).map(|d| d.as_secs()) else {
        return tr!("diagnose.just_now");
    };
    match secs {
        0..60 => tr!("diagnose.just_now"),
        60..3600 => tr!("diagnose.minutes_ago", secs / 60),
        3600..86400 => tr!("diagnose.hours_ago", secs / 3600),
        _ => tr!("diagnose.days_ago", secs / 86400),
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

fn read_tail(mut file: std::fs::File, limit: u64) -> std::io::Result<(u64, Vec<u8>)> {
    let start = file.metadata()?.len().saturating_sub(limit);
    file.seek(SeekFrom::Start(start))?;
    let mut bytes = Vec::new();
    file.take(limit).read_to_end(&mut bytes)?;
    Ok((start, bytes))
}

fn tail_lines(path: &Path, n: usize, r: &Redactor) -> Vec<String> {
    let Ok((start, buf)) = std::fs::File::open(path).and_then(|f| read_tail(f, TAIL_BYTES)) else {
        return Vec::new();
    };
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
            // 先抹再截：如果先截掉邮箱后缀，剩下的账号就认不出来了。
            let l = r.apply(l);
            if l.chars().count() <= LINE_CHARS {
                l
            } else {
                l.chars().take(LINE_CHARS).collect::<String>() + &tr!("diagnose.line_truncated")
            }
        })
        .collect()
}

/// 只有自己能读写（0600）：报告里有日志，抹过隐私也不该让别的账户看到。
pub fn write(path: &Path, text: &str) -> Result<()> {
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d).with_context(|| tr!("diagnose.create_dir_failed", d.display()))?;
    }
    let mut f = std::fs::File::options()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)
        .with_context(|| tr!("diagnose.write_failed", path.display()))?;
    f.set_permissions(std::fs::Permissions::from_mode(0o600))?;
    f.write_all(text.as_bytes()).with_context(|| tr!("diagnose.write_failed", path.display()))?;
    Ok(())
}

/// 生成报告写到 `out`（默认 `~/.keainie/diagnose/keainie-diagnose-<时间>.txt`），返回路径和放进去的日志。
/// 默认不放桌面：命令行和 Keainie.app 写桌面、下载文件夹会弹系统的权限窗口。
pub fn run(home: &Home, out: Option<PathBuf>, explain: bool) -> Result<(PathBuf, Vec<String>)> {
    let doctor = crate::doctor::human(&crate::doctor::run(home));
    let when = output("/bin/date", &["+%Y-%m-%d %H:%M:%S"]).unwrap_or_default();
    let input = Input { version: env!("CARGO_PKG_VERSION"), when: &when, doctor: &doctor, runtimes: &runtimes(home) };
    let mut r = Redactor::for_this_mac();
    r.add_steam_users(home);
    let (text, logs) = report(home, &r, &input, explain);
    let stamp: String = when.chars().filter(char::is_ascii_digit).collect();
    let stamp = if stamp.len() == 14 { format!("{}-{}", &stamp[..8], &stamp[8..]) } else { "now".into() };
    let path = out.unwrap_or_else(|| home.root().join("diagnose").join(format!("keainie-diagnose-{stamp}.txt")));
    write(&path, &text)?;
    Ok((path, logs))
}

fn runtimes(home: &Home) -> String {
    let host = keainie_core::HostInfo::probe(home.root());
    let (rts, problems) = keainie_wine::discover_with(home, host.rosetta, &crate::texts::wine_words());
    let mut s = String::new();
    if rts.is_empty() {
        s.push_str(&tr!("diagnose.no_runtimes"));
    }
    for r in &rts {
        let i = r.info();
        let f = i.features;
        let line = tr!(
            "diagnose.runtime",
            i.id,
            i.version,
            i.archs.join("+"),
            f.msync,
            f.dxmt(),
            f.shell_taskbar,
            if i.needs_rosetta { tr!("diagnose.needs_rosetta") } else { String::new() },
            i.entry.display()
        );
        let _ = writeln!(s, "{line}");
    }
    for p in problems {
        let _ = writeln!(s, "{}", tr!("diagnose.problem", p));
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

    /// 主机名只是苹果的通用名字（重启后、网络没给名字时 `hostname -s` 会变成 `Mac`）：认不出是谁，不抹，
    /// 不然报告里每个「Mac」都成了 `<电脑名>`。带着人名的照样抹。
    #[test]
    fn generic_apple_host_names_are_not_private() {
        let hosts = ["Mac".into(), "MacBook-Pro-2".into(), "Mac mini (3)".into(), "Alices-MacBook-Pro".into()];
        let r = Redactor::new(Path::new("/Users/alice"), "alice", &hosts);
        assert_eq!(
            r.apply("Apple 芯片的 Mac 上，MacBook-Pro-2、Mac mini (3)"),
            "Apple 芯片的 Mac 上，MacBook-Pro-2、Mac mini (3)"
        );
        assert_eq!(r.apply("host Alices-MacBook-Pro.local"), "host <电脑名>.local");
        for generic in ["Mac", "iMac", "MacBook Air", "Mac-Studio", "mac-mini-12", "MacBook Pro (2)"] {
            assert!(generic_host(generic), "{generic}");
        }
        for personal in ["Alices-MacBook-Pro", "Studio", "Pro", "Bob's Mac", "MacMini2000x"] {
            assert!(!generic_host(personal), "{personal}");
        }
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
    fn second_pass_hides_credentials_in_program_output() {
        let r = r();
        let lines = [
            ("Authorization: Bearer demo.a.b", "demo.a.b"),
            ("run -p pass-example", "pass-example"),
            ("steam://connect/demo.example:42/sample-key", "sample-key"),
            (r#"--Password="example value""#, "example"),
            ("https://site.test/?token=sample&lang=zh", "sample"),
        ];
        for (line, secret) in lines {
            let shown = r.apply(line);
            assert!(!shown.contains(secret), "{shown}");
            assert_eq!(r.apply(&shown), shown);
        }
        assert_eq!(r.apply("-keyboard=us --codepage 65001"), "-keyboard=us --codepage 65001");
    }

    #[test]
    fn report_redacts_personal_data_before_shortening_long_lines() {
        let root = std::env::temp_dir().join(format!("keainie-diag-truncate-{}", std::process::id()));
        let home = Home::at(root.clone());
        std::fs::create_dir_all(home.logs()).unwrap();
        let line = "x".repeat(LINE_CHARS - 13) + " demo.address@example.test";
        std::fs::write(home.logs().join("test.log"), line).unwrap();
        let input = Input { version: "", when: "", doctor: "", runtimes: "" };
        let (text, _) = report(&home, &r(), &input, false);
        std::fs::remove_dir_all(root).unwrap();
        assert!(!text.contains("demo.address"));
        assert!(text.contains("<邮箱>"));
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
        let second = EnvConfig::prefix_dir(&dir).join("drive_c/Program Files/Steam/config");
        std::fs::create_dir_all(&second).unwrap();
        std::fs::write(second.join("loginusers.vdf"), r#""users" { "7" { "AccountName" "sample_other_login" } }"#)
            .unwrap();
        let mut r = r();
        r.add_steam_users(&home);
        assert_eq!(r.apply("sample_other_login 76561198000000001"), "<Steam 账号> <SteamID>");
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
        cfg.env.insert("KEAINIE_NOTE".into(), "uniq-7f3a9c".into());
        cfg.env.insert("DXMT_FUTURE_KNOB".into(), "uniq-b2d4e8".into());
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
        let (text, logs) = report(&home, &r(), &input, false);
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
        // 名单外的变量只显示名字（顾问 issue #2）
        assert!(!text.contains("uniq-") && text.contains("KEAINIE_NOTE=<已隐藏>"), "{text}");
        assert!(!text.contains("Alice Smith") && text.contains("Windows 用户名 自定义"), "{text}");
        assert!(text.contains("~/Downloads/Game.exe") && text.contains("✓ apple-silicon ~"));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn report_only_appends_explanations_when_requested() {
        let root = std::env::temp_dir().join(format!("keainie-diag-explain-{}", std::process::id()));
        let home = Home::at(root.clone());
        std::fs::create_dir_all(home.logs()).unwrap();
        let line = "0024:err:module:import_dll Library example.dll (which is needed by demo.exe) not found";
        std::fs::write(home.logs().join("sample.log"), format!("{line}\n{line}\n")).unwrap();
        let input = Input { version: "test", when: "now", doctor: "ok", runtimes: "sample" };
        let (plain, logs) = report(&home, &r(), &input, false);
        let (explained, explained_logs) = report(&home, &r(), &input, true);
        std::fs::remove_dir_all(root).unwrap();
        assert_eq!(logs, explained_logs);
        let causes = tr!("diagnose.possible_causes");
        assert!(!plain.contains(&causes));
        let extra = explained.strip_prefix(&plain).unwrap();
        assert!(extra.contains(&causes));
        assert!(extra.contains("sample.log") && extra.matches("找不到需要的 DLL").count() == 1);
        assert!(!extra.contains("example.dll"), "说明只使用固定提示");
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
        let tail = tail_lines(&p, 3, &r());
        // MoltenVK 列的扩展名不算行数
        let vk = root.join("vk.log");
        std::fs::write(&vk, "a\nb\n\tVK_KHR_surface v25\n\tVK_EXT_metal_objects v2\nc\n").unwrap();
        assert_eq!(tail_lines(&vk, 3, &r()), ["a", "b", "c"]);
        assert_eq!(
            (size(512), size(23_871), size(1_200_000)),
            (tr!("diagnose.bytes", 512), "23 KB".into(), "1.1 MB".into())
        );
        assert_eq!(tail.len(), 3);
        assert_eq!(tail[0], "开头");
        assert!(tail[2].chars().count() < 600 && tail[2].ends_with(&tr!("diagnose.line_truncated")), "{}", tail[2]);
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
