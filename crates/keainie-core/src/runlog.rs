//! 运行日志的开头和结尾（B88，ADR 0088）：写明跑的是哪个程序、什么参数、什么设置，最后怎么退出的，
//! 查「程序为什么没跑起来」时不用猜。参数里的登录凭证在写进日志之前就抹掉：很多启动器把一次性的凭证放在
//! 命令行里交给游戏（Epic 的 `-AUTH_PASSWORD=<交换码>`，各家的 `-token=`、`--ticket`），用户把日志或诊断报告
//! 贴到 issue 里，凭证就公开了（顾问提出）。`keainie diagnose` 再用 [`hide_text`] 抹一遍，作为第二道保险。

use std::collections::BTreeMap;

/// 日志开头这一段的第一行和最后一行。diagnose 按它们找出开头这一段：哪种语言都用这两行，新旧日志都认得（ADR 0213 第十六轮，Codex T-270）。
pub const HEADER_START: &str = "==== Keainie 启动记录 ====";
pub const HEADER_END: &str = "==== 下面是程序的输出 ====";
/// 抹掉的值换成这个。
pub const HIDDEN: &str = "<隐藏>";

/// 名字里带这些词的值不写进日志，比较时忽略大小写。
const SECRET_WORDS: &[&str] = &[
    "token", "auth", "password", "passwd", "pwd", "ticket", "session", "secret", "key", "code", "cookie", "user",
    "account", "login", "email",
];

/// 能显示值的环境变量：Wine 本身和图形层有文档的调试、性能开关。只认完整的名字：用户自己加的、
/// 以后新加的变量，名字再像也只显示名字，值不进日志和公开的诊断报告（顾问 issue #2）。要排查新的开关就加进来。
pub const SHOWN_VARS: &[&str] = &[
    // Wine
    "WINEDEBUG",
    "WINEDLLOVERRIDES",
    "WINEESYNC",
    "WINEMSYNC",
    "WINEMSYNC_QLIMIT",
    "WINEFSYNC",
    "WINEARCH",
    "WINE_LARGE_ADDRESS_AWARE",
    "WINE_CPU_TOPOLOGY",
    // DXMT
    "DXMT_LOG_LEVEL",
    "DXMT_SHADER_CACHE",
    "DXMT_ENABLE_NVEXT",
    "DXMT_CONFIG",
    // 自己写的 D3D12：开着老开关量了好几天没人看出来（v5-73），所以列出来；带路径的（KEAINIE_D3D12、_SHADER_STORE）不列
    "KEAINIE_D3D12_LATER_PIPELINES",
    "KEAINIE_D3D12_TIDY",
    "KEAINIE_D3D12_CONCURRENT",
    "KEAINIE_D3D12_HANG_SECONDS",
    // DXVK
    "DXVK_HUD",
    "DXVK_LOG_LEVEL",
    "DXVK_ASYNC",
    "DXVK_FRAME_RATE",
    "DXVK_STATE_CACHE",
    // Metal
    "MTL_HUD_ENABLED",
    "MTL_SHADER_VALIDATION",
    "MTL_DEBUG_LAYER",
    // MoltenVK
    "MVK_CONFIG_LOG_LEVEL",
    "MVK_CONFIG_DEBUG",
    "MVK_CONFIG_USE_METAL_ARGUMENT_BUFFERS",
    "MVK_CONFIG_SYNCHRONOUS_QUEUE_SUBMITS",
    "MVK_CONFIG_RESUME_LOST_DEVICE",
    "MVK_CONFIG_FAST_MATH_ENABLED",
    "MVK_CONFIG_USE_MTLHEAP",
    "MVK_CONFIG_PERFORMANCE_TRACKING",
    // vkd3d
    "VKD3D_CONFIG",
    "VKD3D_DEBUG",
    "VKD3D_SHADER_DEBUG",
    "VKD3D_FEATURE_LEVEL",
];

fn secret_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    !matches!(lower.trim_start_matches('-'), "keyboard" | "codepage")
        && (name == "-p" || SECRET_WORDS.iter().any(|w| lower.contains(w)))
}

/// 名单里的名字才显示值（区分大小写，Wine 和图形层只认大写）；万一名单里有带凭证字样的名字，也只显示名字。
pub fn show_var(name: &str) -> bool {
    SHOWN_VARS.contains(&name) && !secret_name(name)
}

fn name_byte(c: u8) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-' | b'.')
}

/// 值带引号时读到配对的引号，含空格的口令也要整个抹掉。遇到行尾就停。
fn value_len(s: &str, query: bool) -> usize {
    // 环境变量在诊断报告里以顿号分隔，已遮住的变量后面还可能有有用的设置。
    for hidden in [HIDDEN, "<已隐藏>"] {
        if s.strip_prefix(hidden).is_some_and(|tail| tail.starts_with('、')) {
            return hidden.len();
        }
    }
    let Some(quote @ (b'"' | b'\'')) = s.bytes().next() else {
        return s
            .find(|c: char| c.is_whitespace() || matches!(c, '"' | '\'') || (query && matches!(c, '&' | '#')))
            .unwrap_or(s.len());
    };
    let mut escaped = false;
    for (i, b) in s.bytes().enumerate().skip(1) {
        if matches!(b, b'\r' | b'\n') {
            return i;
        }
        if b == quote && !escaped {
            return i + 1;
        }
        escaped = b == b'\\' && !escaped;
    }
    s.len()
}

fn redact_value(out: &mut String, value: &str) {
    if matches!(value, "<已隐藏>" | HIDDEN) {
        out.push_str(value);
    } else if !value.is_empty() {
        out.push_str(HIDDEN);
    }
}

/// Steam 的启动器常用公开的游戏编号；其他链接可能直接带服务器口令、账户或启动参数。
fn public_steam_app(link: &str) -> bool {
    let Some((verb, id)) = link.split_once('/') else { return false };
    ["rungameid", "run", "install"].iter().any(|v| verb.eq_ignore_ascii_case(v))
        && id.bytes().all(|b| b.is_ascii_digit())
        && id.parse::<u32>().is_ok()
}

/// 抹掉程序自己打印的命令行、环境变量、HTTP 认证头、网址参数和 Steam 链接里的凭证。
pub fn hide_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while !rest.is_empty() {
        let len = rest.bytes().take_while(|&b| name_byte(b)).count();
        if len == 0 {
            let c = rest.chars().next().unwrap();
            out.push(c);
            rest = &rest[c.len_utf8()..];
            continue;
        }
        let (name, tail) = rest.split_at(len);
        let before = &text[..text.len() - rest.len()];
        out.push_str(name);
        rest = tail;

        if name.eq_ignore_ascii_case("steam") && rest.starts_with("://") {
            out.push_str("://");
            rest = &rest[3..];
            let n = value_len(rest, false);
            if public_steam_app(&rest[..n]) {
                out.push_str(&rest[..n]);
            } else {
                redact_value(&mut out, &rest[..n]);
            }
            rest = &rest[n..];
            continue;
        }
        if (name.eq_ignore_ascii_case("Authorization") || name.eq_ignore_ascii_case("Proxy-Authorization"))
            && rest.starts_with(':')
        {
            // 一个认证头可能有几个字段（例如 Digest）。在同一行内整个抹掉。
            let start = 1 + rest[1..].bytes().take_while(|b| matches!(b, b' ' | b'\t')).count();
            out.push_str(&rest[..start]);
            rest = &rest[start..];
            let end = rest.find(['\r', '\n']).unwrap_or(rest.len());
            redact_value(&mut out, &rest[..end]);
            rest = &rest[end..];
            continue;
        }
        if !secret_name(name) {
            continue;
        }
        let query = before.ends_with(['?', '&']);
        if rest.starts_with('=') {
            out.push('=');
            rest = &rest[1..];
        } else if rest.starts_with(':') && before.ends_with('/') {
            out.push(':');
            rest = &rest[1..];
        } else if name.starts_with('-') && rest.starts_with([' ', '\t']) {
            let end = rest.bytes().take_while(|b| matches!(b, b' ' | b'\t')).count();
            out.push_str(&rest[..end]);
            rest = &rest[end..];
            if rest.starts_with('-') && name != "-p" {
                continue;
            }
        } else {
            continue;
        }
        let n = value_len(rest, query);
        redact_value(&mut out, &rest[..n]);
        rest = &rest[n..];
    }
    out
}

/// argv 已经分好：参数名可疑时整个值都抹掉，空格、引号、& 等也可能是口令的一部分。
pub fn hide_args(args: &[String]) -> Vec<String> {
    let mut out = Vec::with_capacity(args.len());
    let mut hide_next = false;
    for arg in args {
        let split = if arg.starts_with('/') { arg.find(['=', ':']) } else { arg.find('=') };
        let name = &arg[..split.unwrap_or(arg.len())];
        let secret = name.trim_start_matches('/').bytes().all(name_byte) && secret_name(name);
        if hide_next {
            out.push(HIDDEN.to_owned());
        } else if let Some(i) = split.filter(|_| secret) {
            out.push(format!("{}{HIDDEN}", &arg[..=i]));
        } else {
            out.push(hide_text(arg));
        }
        hide_next = secret && split.is_none() && arg.starts_with(['-', '/']);
    }
    out
}

/// 隐去文本中的邮箱地址，保留句末标点。
pub fn emails(s: &str) -> String {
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
pub fn user_dirs(s: &str) -> String {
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

/// 参数拼成一行：有空格的加双引号。
pub fn join_args(args: &[String]) -> String {
    args.iter().map(|a| if a.contains(' ') { format!("\"{a}\"") } else { a.clone() }).collect::<Vec<_>>().join(" ")
}

/// 环境里用户自己设的变量：图形、Wine 的显示值，别的只写名字。
pub fn vars_text(env: &BTreeMap<String, String>) -> String {
    env.iter()
        .map(|(k, v)| if show_var(k) { format!("{k}={}", hide_text(v)) } else { format!("{k}={HIDDEN}") })
        .collect::<Vec<_>>()
        .join(" ")
}

/// 启动记录里给人看的字（ADR 0213 第十六轮）：调用方按用户的语言取好（命令行从语言文件里取，键是 `core.runlog.*`，
/// 开关这几个和 diagnose 共用 `diagnose.*`）；keainie_core 和运行时拿不到语言文件，默认是中文原文，和语言文件里的一字不差
/// （keainie 的测试对过）。模板里的 `%@`、`%1$@` 换成值，见 [`fill`]。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Words {
    /// 「时间：%@」
    pub time: String,
    /// 「程序：%@」
    pub program: String,
    /// 「参数：%@」
    pub args: String,
    /// 「工作目录：%@」
    pub cwd: String,
    /// 「设置：%@」
    pub settings: String,
    /// 「环境变量：%@」
    pub vars: String,
    /// 「WINEDEBUG：%@」
    pub winedebug: String,
    /// 设置那一行的内容：运行时、环境、图形、同步、AVX、Retina、DPI、外壳、手柄，九个值（运行时那边填）
    pub settings_line: String,
    /// 环境用底座时的设置那一行（ADR 0320）：%1$@ 运行时，%2$@ 环境
    pub settings_base: String,
    /// 实际用的图形和设置的不一样时：「%1$@（设置是 %2$@）」
    pub graphics_chosen: String,
    pub on: String,
    pub off: String,
    /// 向程序声明有 AVX：「声明」「不声明」
    pub avx_on: String,
    pub avx_off: String,
    /// 手柄原样交给程序：「原样」（另一种是 XInput，不用翻）
    pub gamepad_raw: String,
    /// 拿不到本地时间时：「Unix 时间 %@」
    pub unix_time: String,
    /// 启动时头一次把旧的着色器缓存复制进环境自己的文件夹（B117）：%1$@ 几个程序、%2$@ 几条
    pub shader_cache_copied: String,
    /// 着色器缓存没复制成：%@ 是技术细节
    pub shader_cache_failed: String,
}

impl Default for Words {
    fn default() -> Words {
        let owned = |s: &str| s.to_string();
        Words {
            time: owned("时间：%@"),
            program: owned("程序：%@"),
            args: owned("参数：%@"),
            cwd: owned("工作目录：%@"),
            settings: owned("设置：%@"),
            vars: owned("环境变量：%@"),
            winedebug: owned("WINEDEBUG：%@"),
            settings_line: owned(
                "运行时 %1$@，环境 %2$@，图形 %3$@，同步 %4$@，AVX %5$@，Retina %6$@，DPI %7$@，外壳 %8$@，手柄 %9$@",
            ),
            settings_base: owned("运行时 %1$@，环境 %2$@"),
            graphics_chosen: owned("%1$@（设置是 %2$@）"),
            on: owned("开"),
            off: owned("关"),
            avx_on: owned("声明"),
            avx_off: owned("不声明"),
            gamepad_raw: owned("原样"),
            unix_time: owned("Unix 时间 %@"),
            shader_cache_copied: owned(
                "（这个环境的着色器缓存以后放在环境自己的文件夹里，系统清缓存时不会被清掉：从原来的位置复制了 %1$@ 个程序攒下的 %2$@ 条，原来的没动）",
            ),
            shader_cache_failed: owned("（原来的着色器缓存这次没复制成（%@），照旧放在原来的位置，下次启动再试）"),
        }
    }
}

/// 把模板里的 `%@`（一个接一个）、`%1$@`（第几个）换成值，`%%` 是百分号，别的 `%` 照原样。
/// 和命令行取字时一样的写法（语言文件里的译文只能改字、不能改占位符，那边查过）；值里的 `%` 不再换。
pub fn fill(template: &str, values: &[&str]) -> String {
    let (mut out, mut rest, mut next) = (String::new(), template, 0);
    while let Some(at) = rest.find('%') {
        out.push_str(&rest[..at]);
        let after = &rest[at + 1..];
        let digits = after.len() - after.trim_start_matches(|c: char| c.is_ascii_digit()).len();
        if let Some(more) = after.strip_prefix('%') {
            out.push('%');
            rest = more;
        } else if let Some(more) = after.strip_prefix('@') {
            out.push_str(values.get(next).copied().unwrap_or_default());
            next += 1;
            rest = more;
        } else if let (Ok(index @ 1..), Some(more)) =
            (after[..digits].parse::<usize>(), after[digits..].strip_prefix("$@"))
        {
            out.push_str(values.get(index - 1).copied().unwrap_or_default());
            rest = more;
        } else {
            out.push('%');
            rest = after;
        }
    }
    out.push_str(rest);
    out
}

pub struct Header<'a> {
    pub when: &'a str,
    pub program: &'a str,
    pub args: &'a [String],
    pub cwd: Option<&'a str>,
    /// 运行时、图形、同步等设置，一行。
    pub settings: &'a str,
    pub vars: &'a BTreeMap<String, String>,
    /// 不是 Wine 的运行时没有这一行
    pub winedebug: Option<&'a str>,
    pub words: &'a Words,
}

/// 启动记录：两头的框、Keainie 的版本和换行由这里拼，每一项的字按 `h.words`（值先抹掉凭证，整段再抹邮箱、用户名）
pub fn header(h: &Header) -> String {
    let w = h.words;
    let mut s = format!("{HEADER_START}\n{}\nKeainie {}\n", fill(&w.time, &[h.when]), env!("CARGO_PKG_VERSION"));
    let mut line = |template: &str, value: &str| {
        s.push_str(&fill(template, &[value]));
        s.push('\n');
    };
    line(&w.program, &hide_text(h.program));
    if !h.args.is_empty() {
        line(&w.args, &join_args(&hide_args(h.args)));
    }
    if let Some(cwd) = h.cwd {
        line(&w.cwd, &hide_text(cwd));
    }
    line(&w.settings, &hide_text(h.settings));
    if !h.vars.is_empty() {
        line(&w.vars, &vars_text(h.vars));
    }
    if let Some(winedebug) = h.winedebug {
        line(&w.winedebug, &hide_text(winedebug));
    }
    s.push_str(HEADER_END);
    s.push('\n');
    user_dirs(&emails(&s))
}

/// 本地时间，例如 `2026-12-11 14:00:00 +0800`（`/bin/date`，约 2 毫秒）；拿不到就按 `words.unix_time` 写 Unix 秒数。
pub fn now_text(words: &Words) -> String {
    std::process::Command::new("/bin/date")
        .arg("+%Y-%m-%d %H:%M:%S %z")
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| {
            let secs =
                std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
            fill(&words.unix_time, &[&secs.to_string()])
        })
}

/// 结尾一行：`line` 是调用方按用户的语言取好的字（「程序结束：退出码 0，运行 2.0 秒」，键 `cli.action.log.footer`），
/// 这里只加两头的框（ADR 0213 第十五轮）。
pub fn footer(line: &str) -> String {
    format!("\n==== {line} ====\n")
}

/// 日志开头的启动记录（没有就是 None）：从 [`HEADER_START`] 到 [`HEADER_END`]，最多 20 行。
pub fn read_header(text: &str) -> Option<Vec<&str>> {
    let mut lines = text.lines();
    if lines.next()? != HEADER_START {
        return None;
    }
    let mut v = vec![HEADER_START];
    for l in lines.take(20) {
        v.push(l);
        if l == HEADER_END {
            return Some(v);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn epic_style_credentials_never_reach_the_log() {
        let args = s(&[
            "-AUTH_LOGIN=unused",
            "-AUTH_PASSWORD=a1b2c3d4e5f6",
            "-AUTH_TYPE=exchangecode",
            "-epicapp=Fortnite",
            "-epicusername=SomePlayer",
            "-epicuserid=0123456789abcdef",
            "-token",
            "tok-SECRET-123",
            "--ticket",
            "TICKET999",
            "/password:hunter22",
            "-windowed",
            "-ResX=1920",
        ]);
        let shown = join_args(&hide_args(&args));
        for secret in [
            "a1b2c3d4e5f6",
            "exchangecode",
            "SomePlayer",
            "0123456789abcdef",
            "tok-SECRET-123",
            "TICKET999",
            "hunter22",
        ] {
            assert!(!shown.contains(secret), "{secret} 漏进了日志：{shown}");
        }
        // 名字留着，不可疑的参数照原样
        assert!(
            shown.contains("-AUTH_PASSWORD=<隐藏>")
                && shown.contains("-token <隐藏>")
                && shown.contains("/password:<隐藏>")
        );
        assert!(shown.contains("-epicapp=Fortnite") && shown.contains("-windowed") && shown.contains("-ResX=1920"));
    }

    #[test]
    fn urls_and_free_text_lose_their_secrets_too() {
        assert_eq!(
            hide_text("open https://x.test/cb?ticket=AbC123&lang=zh sessionid=99887766 done"),
            "open https://x.test/cb?ticket=<隐藏>&lang=zh sessionid=<隐藏> done"
        );
        assert_eq!(hide_text("run --session-token XYZ987 -w"), "run --session-token <隐藏> -w");
        // 不可疑的不动；`-名字` 后面跟的是另一个开关也不动
        assert_eq!(hide_text("x=1 -width 800 -token -w"), "x=1 -width 800 -token -w");
        // 已经抹过的不再动
        assert_eq!(hide_text("TOKEN=<已隐藏> -token <隐藏>"), "TOKEN=<已隐藏> -token <隐藏>");
        // 中文、等号开头都不出错
        assert_eq!(hide_text("=值 名字=值"), "=值 名字=值");
    }

    #[test]
    fn short_password_flag_hides_the_following_argument() {
        assert_eq!(hide_args(&s(&["-p", "合成 口令", "-width", "800"])), s(&["-p", HIDDEN, "-width", "800"]));
        assert_eq!(hide_text("game -p   调试口令 -width 800"), "game -p   <隐藏> -width 800");
    }

    #[test]
    fn ordinary_keyboard_and_codepage_values_stay_visible() {
        let public = s(&["-keyboard=us", "--codepage", "65001"]);
        assert_eq!(hide_args(&public), public);
        assert_eq!(hide_text("-keyboard us --codepage=65001"), "-keyboard us --codepage=65001");
    }

    #[test]
    fn authorization_header_hides_credentials_on_one_line() {
        assert_eq!(hide_text("trace aUtHoRiZaTiOn:  Bearer SAMPLE.123\nnext"), "trace aUtHoRiZaTiOn:  <隐藏>\nnext");
        let args = s(&["-H", "Authorization: Basic SAMPLE"]);
        assert_eq!(hide_args(&args), s(&["-H", "Authorization: <隐藏>"]));
    }

    #[test]
    fn secret_argument_values_are_hidden_in_full() {
        let args = s(&["--Password=sample part", "--auth-token=a&b", "--ticket", "-sample-value"]);
        assert_eq!(hide_args(&args), s(&["--Password=<隐藏>", "--auth-token=<隐藏>", "--ticket", HIDDEN]));
        assert_eq!(
            hide_args(&s(&["/password:sample=value", "-p", "-sample-token"])),
            s(&["/password:<隐藏>", "-p", HIDDEN])
        );
        assert_eq!(hide_text(r#"ticket="sample with spaces" other=ok"#), "ticket=<隐藏> other=ok");
        assert_eq!(hide_text("https://site.test/?ToKeN=sample&lang=zh"), "https://site.test/?ToKeN=<隐藏>&lang=zh");
    }

    #[test]
    fn steam_links_only_show_a_simple_public_app_id() {
        assert_eq!(hide_text("open STEAM://connect/sample:42/sample-pass now"), "open STEAM://<隐藏> now");
        assert_eq!(hide_text("steam://rungameid/42"), "steam://rungameid/42");
        assert_eq!(hide_text("steam://run/42//sample/"), "steam://<隐藏>");
    }

    #[test]
    fn sensitive_environment_names_override_debug_prefixes() {
        let vars = BTreeMap::from([
            ("WINE_TEST_TOKEN".into(), "sample-token".into()),
            ("DXMT_API_KEY".into(), "sample-key".into()),
            ("DXMT_LOG_LEVEL".into(), "info".into()),
        ]);
        assert_eq!(vars_text(&vars), "DXMT_API_KEY=<隐藏> DXMT_LOG_LEVEL=info WINE_TEST_TOKEN=<隐藏>");
    }

    /// 只认完整的名字（顾问 issue #2）：用户自己加的、以后新加的变量，前缀再像图形调试项也只显示名字。
    #[test]
    fn only_listed_variable_names_show_values() {
        let vars = BTreeMap::from([
            ("KEAINIE_NOTE".into(), "uniq-7f3a9c".into()),
            ("WINE_FUTURE_KNOB".into(), "uniq-b2d4e8".into()),
            ("MVK_PRIVATE".into(), "uniq-c5e1f0".into()),
            ("WINEDEBUG".into(), "+seh".into()),
            ("MVK_CONFIG_LOG_LEVEL".into(), "2".into()),
        ]);
        let text = vars_text(&vars);
        assert!(!text.contains("uniq-"), "{text}");
        assert_eq!(
            text,
            "KEAINIE_NOTE=<隐藏> MVK_CONFIG_LOG_LEVEL=2 MVK_PRIVATE=<隐藏> WINEDEBUG=+seh WINE_FUTURE_KNOB=<隐藏>"
        );
    }

    #[test]
    fn header_hides_emails_and_user_directories() {
        let vars = BTreeMap::new();
        let args = s(&["--contact", "demo@example.test", "/Users/SamplePerson/installer"]);
        let text = header(&Header {
            when: "now",
            program: "/Users/SamplePerson/bin/game.exe",
            args: &args,
            cwd: Some(r"Z:\Users\SamplePerson\Games"),
            settings: "dxmt",
            vars: &vars,
            winedebug: Some("-all"),
            words: &Words::default(),
        });
        assert!(!text.contains("SamplePerson") && !text.contains("demo@example.test"));
        assert!(text.contains("game.exe") && text.contains("<邮箱>"));
    }

    /// 中文的启动记录和搬进语言文件以前一字不差（ADR 0213 第十六轮）
    #[test]
    fn header_in_chinese_is_unchanged() {
        let vars = BTreeMap::from([("DXMT_LOG_LEVEL".to_string(), "info".to_string())]);
        let args = s(&["-fullscreen"]);
        let text = header(&Header {
            when: "2026-12-11 14:00:00 +0800",
            program: r"C:\Games\x.exe",
            args: &args,
            cwd: Some(r"C:\Games"),
            settings: "运行时 k4，图形 dxmt",
            vars: &vars,
            winedebug: Some("-all"),
            words: &Words::default(),
        });
        let want = format!(
            "==== Keainie 启动记录 ====\n时间：2026-12-11 14:00:00 +0800\nKeainie {}\n程序：C:\\Games\\x.exe\n参数：-fullscreen\n\
             工作目录：C:\\Games\n设置：运行时 k4，图形 dxmt\n环境变量：DXMT_LOG_LEVEL=info\nWINEDEBUG：-all\n==== 下面是程序的输出 ====\n",
            env!("CARGO_PKG_VERSION")
        );
        assert_eq!(text, want);
    }

    #[test]
    fn fill_puts_values_in_order_or_by_number() {
        assert_eq!(fill("时间：%@", &["now"]), "时间：now");
        assert_eq!(fill("%2$@ before %1$@, 100%% %@", &["a", "b"]), "b before a, 100% a");
        assert_eq!(fill("%@ and %@ and %@", &["x", "%1$@"]), "x and %1$@ and ");
        assert_eq!(fill("50% off %0$@ %x", &["v"]), "50% off %0$@ %x");
        assert_eq!(
            fill(&Words::default().settings_line, &["1", "2", "3", "4", "5", "6", "7", "8", "9"]),
            "运行时 1，环境 2，图形 3，同步 4，AVX 5，Retina 6，DPI 7，外壳 8，手柄 9"
        );
    }

    #[test]
    fn header_lists_what_ran_and_footer_how_it_ended() {
        let mut vars = BTreeMap::new();
        vars.insert("DXMT_LOG_LEVEL".to_string(), "info".to_string());
        vars.insert("MY_API_KEY".to_string(), "sk-live-0000".to_string());
        let args = s(&["-AUTH_PASSWORD=zzz111", "-fullscreen"]);
        let text = header(&Header {
            when: "2026-12-11 14:00:00 +0800",
            program: r"C:\Games\x.exe",
            args: &args,
            cwd: Some(r"C:\Games"),
            settings: "运行时 k4，图形 dxmt",
            vars: &vars,
            winedebug: Some("-all,err+all"),
            words: &Words::default(),
        });
        assert!(text.starts_with(HEADER_START) && text.ends_with(&format!("{HEADER_END}\n")));
        assert!(text.contains(r"程序：C:\Games\x.exe") && text.contains("参数：-AUTH_PASSWORD=<隐藏> -fullscreen"));
        assert!(text.contains("DXMT_LOG_LEVEL=info") && text.contains("MY_API_KEY=<隐藏>"));
        assert!(!text.contains("zzz111") && !text.contains("sk-live"));
        let log = text.clone() + "程序的输出\n" + &footer("程序结束：退出码 3，运行 12.3 秒");
        assert_eq!(read_header(&log).unwrap().last(), Some(&HEADER_END));
        assert!(log.ends_with("\n==== 程序结束：退出码 3，运行 12.3 秒 ====\n"));
        assert!(read_header("别的日志\n").is_none());
    }
}
