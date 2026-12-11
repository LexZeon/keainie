//! 环境的 Windows 用户目录叫什么，换运行时以后会叫什么（B46，ADR 0041）。
//!
//! 用户目录 `C:\users\<名字>` 跟着 `GetUserNameW` 走，不同运行时给的名字不一样：
//! CrossOver 系固定是 crossover；带 Keainie 补丁 0005 的按环境设（`KEAINIE_USERNAME`）；上游 Wine（比如 Gcenx 构建）是 Mac 的用户名。
//! 名字一变，Wine 就另建一个用户目录，原来的存档、设置都找不到。

use std::path::Path;

use keainie_core::{EnvConfig, Features};

/// CrossOver 系写死的用户名。
pub const CROSSOVER_USER: &str = "crossover";

/// 环境现在的用户目录名：注册表 `ProfileList` 里的 `ProfileImagePath`（wineboot 写的）。还没初始化或读不到时为 None。
pub fn current(prefix: &Path) -> Option<String> {
    let reg = std::fs::read(prefix.join("system.reg")).ok()?;
    let reg = String::from_utf8_lossy(&reg);
    let line = reg.lines().find(|l| l.starts_with("\"ProfileImagePath\"=\""))?;
    let value = line.strip_prefix("\"ProfileImagePath\"=\"")?.strip_suffix('"')?;
    let path = unescape(value);
    let name = path.rsplit('\\').next()?.to_string();
    (!name.is_empty()).then_some(name)
}

/// 用这个运行时启动环境里的程序时，用户目录会叫什么。`unix_user` 是 Mac 的用户名（`$USER`），上游 Wine 用它。
pub fn expected(features: &Features, cfg: &EnvConfig, unix_user: Option<&str>) -> Option<String> {
    if features.user_name {
        if let Some(name) = &cfg.username {
            return Some(name.clone());
        }
    }
    if features.crossover_user {
        return Some(CROSSOVER_USER.to_string());
    }
    // 和 Wine 的 ntdll 一样：去掉 / 和 \ 前面的部分
    unix_user.map(|u| u.rsplit(['/', '\\']).next().unwrap_or(u).to_string()).filter(|u| !u.is_empty())
}

/// 换到这个运行时以后用户目录会不会变。读不到现在的名字、算不出以后的名字时不拦。
pub fn would_change(
    prefix: &Path,
    features: &Features,
    cfg: &EnvConfig,
    unix_user: Option<&str>,
) -> Option<(String, String)> {
    let now = current(prefix)?;
    let then = expected(features, cfg, unix_user)?;
    (now.to_lowercase() != then.to_lowercase()).then_some((now, then))
}

/// wineserver 写 .reg 文件时的转义：`\\`、`\"`、`\x` 加最多 4 位十六进制、`\` 加最多 3 位八进制、`\n` 这类。
fn unescape(s: &str) -> String {
    let mut out = String::new();
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('x') => {
                let mut v = 0u32;
                for _ in 0..4 {
                    match chars.peek().and_then(|c| c.to_digit(16)) {
                        Some(d) => {
                            v = v * 16 + d;
                            chars.next();
                        }
                        None => break,
                    }
                }
                out.extend(char::from_u32(v));
            }
            Some(d @ '0'..='7') => {
                let mut v = d.to_digit(8).unwrap_or(0);
                for _ in 0..2 {
                    match chars.peek().and_then(|c| c.to_digit(8)) {
                        Some(d) => {
                            v = v * 8 + d;
                            chars.next();
                        }
                        None => break,
                    }
                }
                out.extend(char::from_u32(v));
            }
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some('t') => out.push('\t'),
            Some(other) => out.push(other),
            None => out.push('\\'),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn prefix_with(tag: &str, value: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("keainie-profile-{}-{tag}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let reg = format!(
            "WINE REGISTRY Version 2\n\n[Software\\\\Microsoft\\\\Windows NT\\\\CurrentVersion\\\\ProfileList\\\\S-1-5-21-0-0-0-1000] 1\n\"Flags\"=dword:00000000\n\"ProfileImagePath\"=\"{value}\"\n"
        );
        std::fs::write(dir.join("system.reg"), reg).unwrap();
        dir
    }

    #[test]
    fn reads_the_profile_name_from_the_registry() {
        let p = prefix_with("read", r"C:\\users\\crossover");
        assert_eq!(current(&p).as_deref(), Some("crossover"));
        // 非 ASCII 字符写成 \x 转义（本机 --username 小明 的环境里实际就是这样）
        let p2 = prefix_with("read-cjk", r"C:\\users\\\x5c0f\x660e");
        assert_eq!(current(&p2).as_deref(), Some("小明"));
        assert_eq!(current(Path::new("/nonexistent")), None);
        std::fs::remove_dir_all(p).unwrap();
        std::fs::remove_dir_all(p2).unwrap();
        assert_eq!(unescape(r#"a\"b\\c\x41\101\n"#), "a\"b\\cAA\n");
    }

    #[test]
    fn expected_name_follows_the_runtime() {
        let mut cfg = EnvConfig::new("g", "r").unwrap();
        let official = Features::default();
        let crossover = Features { crossover_user: true, ..Default::default() };
        let keainie = Features { crossover_user: true, user_name: true, ..Default::default() };
        // 旧环境（没有 username）：CrossOver 系和 Keainie Wine 都是 crossover，上游 Wine 是 Mac 的用户名
        assert_eq!(expected(&crossover, &cfg, Some("pat")).as_deref(), Some("crossover"));
        assert_eq!(expected(&keainie, &cfg, Some("pat")).as_deref(), Some("crossover"));
        assert_eq!(expected(&official, &cfg, Some("pat")).as_deref(), Some("pat"));
        assert_eq!(expected(&official, &cfg, None), None);
        // 新环境（username 为 user）：只有带补丁 0005 的运行时还是 user
        cfg.username = Some("user".into());
        assert_eq!(expected(&keainie, &cfg, Some("pat")).as_deref(), Some("user"));
        assert_eq!(expected(&crossover, &cfg, Some("pat")).as_deref(), Some("crossover"));

        let p = prefix_with("expected", r"C:\\users\\crossover");
        cfg.username = None;
        assert_eq!(would_change(&p, &crossover, &cfg, Some("pat")), None);
        assert_eq!(would_change(&p, &official, &cfg, Some("pat")), Some(("crossover".into(), "pat".into())));
        // 大小写不算变（Windows 的路径不分大小写）
        assert_eq!(would_change(&p, &official, &cfg, Some("CrossOver")), None);
        std::fs::remove_dir_all(p).unwrap();
    }
}
