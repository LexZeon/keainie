//! 运行日志的开头和结尾（B88，ADR 0088）：写明跑的是哪个程序、什么参数、什么设置，最后怎么退出的，
//! 查「程序为什么没跑起来」时不用猜。参数里的登录凭证在写进日志之前就抹掉：很多启动器把一次性的凭证放在
//! 命令行里交给游戏（Epic 的 `-AUTH_PASSWORD=<交换码>`，各家的 `-token=`、`--ticket`），用户把日志或诊断报告
//! 贴到 issue 里，凭证就公开了（顾问提出）。`keainie diagnose` 再用 [`hide_text`] 抹一遍，作为第二道保险。

use std::collections::BTreeMap;

/// 日志开头这一段的第一行和最后一行。diagnose 按它们找出开头这一段。
pub const HEADER_START: &str = "==== Keainie 启动记录 ====";
pub const HEADER_END: &str = "==== 下面是程序的输出 ====";
/// 抹掉的值换成这个。
pub const HIDDEN: &str = "<隐藏>";

/// 名字里带这些词（不分大小写）的参数，值不写进日志。宁可多抹：`-keyboard=us` 也会被抹掉，不要紧。
const SECRET_WORDS: &[&str] = &[
    "token", "auth", "password", "passwd", "pwd", "ticket", "session", "secret", "key", "code", "cookie", "user",
    "account", "login", "email",
];

/// 显示值的环境变量前缀（图形、Wine 本身的调试开关）；别的只写名字，值可能是路径、账号或者密钥。
pub const SHOWN_VARS: &[&str] = &["WINE", "DXVK", "DXMT", "MTL_", "MVK_", "KEAINIE", "VKD3D"];

fn secret_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    SECRET_WORDS.iter().any(|w| lower.contains(w))
}

fn name_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '.'
}

/// 文字里 `名字=值` 的值、`-名字 值` 后面的值，名字可疑的换成 [`HIDDEN`]。名字是字母、数字、`_`、`-`、`.`；
/// 值一直到空白或 `&`、`;`、`,`、引号为止（网址里的 `?ticket=…&a=b` 也管用）。
pub fn hide_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '=' {
            // 往回找名字
            let mut s = out.len();
            for ch in out.chars().rev() {
                if !name_char(ch) {
                    break;
                }
                s -= ch.len_utf8();
            }
            let secret = s < out.len() && secret_name(&out[s..]);
            out.push('=');
            i += 1;
            // 已经是 `<隐藏>` 这类占位的不再换
            if secret && chars.get(i) != Some(&'<') {
                let start = i;
                while i < chars.len() && !value_end(chars[i]) {
                    i += 1;
                }
                if i > start {
                    out.push_str(HIDDEN);
                }
            }
            continue;
        }
        // `-名字 值` / `--名字 值`：前面是开头或空白
        if c == '-' && (i == 0 || chars[i - 1].is_whitespace()) {
            let mut j = i;
            while j < chars.len() && chars[j] == '-' {
                j += 1;
            }
            let name_start = j;
            while j < chars.len() && name_char(chars[j]) {
                j += 1;
            }
            let name: String = chars[name_start..j].iter().collect();
            if !name.is_empty() && j < chars.len() && chars[j] == ' ' && secret_name(&name) {
                let v = j + 1;
                if v < chars.len() && !matches!(chars[v], '-' | '<') && !chars[v].is_whitespace() {
                    out.extend(&chars[i..=j]);
                    out.push_str(HIDDEN);
                    i = v;
                    while i < chars.len() && !value_end(chars[i]) {
                        i += 1;
                    }
                    continue;
                }
            }
        }
        out.push(c);
        i += 1;
    }
    out
}

fn value_end(c: char) -> bool {
    c.is_whitespace() || matches!(c, '&' | ';' | ',' | '"' | '\'')
}

/// 程序参数：每一个先按 [`hide_text`] 处理；单独的 `-名字`、`--名字`、`/名字` 名字可疑时，下一个参数整个换掉；
/// `/名字:值`（Windows 的写法）名字可疑时换掉冒号后面的。
pub fn hide_args(args: &[String]) -> Vec<String> {
    let mut out = Vec::with_capacity(args.len());
    let mut hide_next = false;
    for a in args {
        if hide_next {
            hide_next = false;
            if !a.starts_with('-') {
                out.push(HIDDEN.to_string());
                continue;
            }
        }
        let flag = a.strip_prefix("--").or_else(|| a.strip_prefix('-')).or_else(|| a.strip_prefix('/'));
        match flag {
            Some(name) if !name.contains('=') => {
                if let Some((n, _)) = name.split_once(':').filter(|(n, _)| a.starts_with('/') && !n.is_empty()) {
                    if secret_name(n) {
                        out.push(format!("/{n}:{HIDDEN}"));
                        continue;
                    }
                } else if name.chars().all(name_char) && secret_name(name) {
                    hide_next = true;
                }
                out.push(a.clone());
            }
            _ => out.push(hide_text(a)),
        }
    }
    out
}

/// 参数拼成一行：有空格的加双引号。
pub fn join_args(args: &[String]) -> String {
    args.iter().map(|a| if a.contains(' ') { format!("\"{a}\"") } else { a.clone() }).collect::<Vec<_>>().join(" ")
}

/// 环境里用户自己设的变量：图形、Wine 的显示值，别的只写名字。
pub fn vars_text(env: &BTreeMap<String, String>) -> String {
    env.iter()
        .map(|(k, v)| {
            let upper = k.to_ascii_uppercase();
            if SHOWN_VARS.iter().any(|p| upper.starts_with(p)) {
                format!("{k}={}", hide_text(v))
            } else {
                format!("{k}={HIDDEN}")
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

pub struct Header<'a> {
    pub when: &'a str,
    pub program: &'a str,
    pub args: &'a [String],
    pub cwd: Option<&'a str>,
    /// 运行时、图形、同步等设置，一行。
    pub settings: &'a str,
    pub vars: &'a BTreeMap<String, String>,
    pub winedebug: &'a str,
}

pub fn header(h: &Header) -> String {
    let mut s = format!("{HEADER_START}\n时间：{}\nKeainie {}\n", h.when, env!("CARGO_PKG_VERSION"));
    s.push_str(&format!("程序：{}\n", hide_text(h.program)));
    if !h.args.is_empty() {
        s.push_str(&format!("参数：{}\n", join_args(&hide_args(h.args))));
    }
    if let Some(cwd) = h.cwd {
        s.push_str(&format!("工作目录：{cwd}\n"));
    }
    s.push_str(&format!("设置：{}\n", h.settings));
    if !h.vars.is_empty() {
        s.push_str(&format!("环境变量：{}\n", vars_text(h.vars)));
    }
    s.push_str(&format!("WINEDEBUG：{}\n{HEADER_END}\n", h.winedebug));
    s
}

/// 本地时间，例如 `2026-12-11 14:00:00 +0800`（`/bin/date`，约 2 毫秒）；拿不到就写 Unix 秒数。
pub fn now_text() -> String {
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
            format!("Unix 时间 {secs}")
        })
}

/// 结尾一行。`outcome` 例如「退出码 0」「退出码 无（被信号终止）」。
pub fn footer(outcome: &str, secs: f64) -> String {
    format!("\n==== 程序结束：{outcome}，运行 {secs:.1} 秒 ====\n")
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
            winedebug: "-all,err+all",
        });
        assert!(text.starts_with(HEADER_START) && text.ends_with(&format!("{HEADER_END}\n")));
        assert!(text.contains(r"程序：C:\Games\x.exe") && text.contains("参数：-AUTH_PASSWORD=<隐藏> -fullscreen"));
        assert!(text.contains("DXMT_LOG_LEVEL=info") && text.contains("MY_API_KEY=<隐藏>"));
        assert!(!text.contains("zzz111") && !text.contains("sk-live"));
        let log = text.clone() + "程序的输出\n" + &footer("退出码 3", 12.34);
        assert_eq!(read_header(&log).unwrap().last(), Some(&HEADER_END));
        assert!(log.ends_with("==== 程序结束：退出码 3，运行 12.3 秒 ====\n"));
        assert!(read_header("别的日志\n").is_none());
    }
}
