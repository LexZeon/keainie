//! Valve 的文本 KeyValues（VDF）格式：Steam 的 `appmanifest_*.acf`、`libraryfolders.vdf` 都是这种格式（B50e，ADR 0069）。
//!
//! ```text
//! "AppState"
//! {
//!     "appid"     "228980"
//!     "name"      "Steamworks Common Redistributables"
//! }
//! ```
//!
//! 键和值是带引号（或不带引号）的字符串，`{ }` 是嵌套的一组；`//` 到行尾是注释；`[$WIN32]` 这类条件标记跳过。
//! 引号里的 `\\` `\"` `\n` `\t` 是转义（路径写成 `C:\\Program Files`）。只读，不写。

/// 一个值：字符串，或者嵌套的一组（保留原来的顺序，键可能重复）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Value {
    Str(String),
    Obj(Vec<(String, Value)>),
}

impl Value {
    /// 键（不分大小写）对应的第一个值。
    pub fn get(&self, key: &str) -> Option<&Value> {
        match self {
            Value::Obj(items) => items.iter().find(|(k, _)| k.eq_ignore_ascii_case(key)).map(|(_, v)| v),
            Value::Str(_) => None,
        }
    }

    pub fn str(&self, key: &str) -> Option<&str> {
        match self.get(key)? {
            Value::Str(s) => Some(s),
            Value::Obj(_) => None,
        }
    }

    /// 一组里的所有键值（字符串值返回空）。
    pub fn items(&self) -> &[(String, Value)] {
        match self {
            Value::Obj(items) => items,
            Value::Str(_) => &[],
        }
    }
}

#[derive(Debug, PartialEq)]
enum Tok {
    Str(String),
    Open,
    Close,
}

fn tokens(text: &str) -> Option<Vec<Tok>> {
    let mut out = Vec::new();
    let mut it = text.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            c if c.is_whitespace() || c == '\u{feff}' => {}
            '{' => out.push(Tok::Open),
            '}' => out.push(Tok::Close),
            '/' if it.peek() == Some(&'/') => {
                for c in it.by_ref() {
                    if c == '\n' {
                        break;
                    }
                }
            }
            // 条件标记（[$WIN32]、[!$X360]）：不管它
            '[' => {
                for c in it.by_ref() {
                    if c == ']' {
                        break;
                    }
                }
            }
            '"' => {
                let mut s = String::new();
                loop {
                    match it.next()? {
                        '"' => break,
                        '\\' => match it.next()? {
                            'n' => s.push('\n'),
                            't' => s.push('\t'),
                            other => s.push(other),
                        },
                        other => s.push(other),
                    }
                }
                out.push(Tok::Str(s));
            }
            first => {
                let mut s = String::from(first);
                while let Some(&c) = it.peek() {
                    if c.is_whitespace() || matches!(c, '{' | '}' | '"') {
                        break;
                    }
                    s.push(c);
                    it.next();
                }
                out.push(Tok::Str(s));
            }
        }
    }
    Some(out)
}

/// 解析整个文件：返回最外层的一组（通常只有一项，比如 `AppState`）。格式不对返回 None。
pub fn parse(text: &str) -> Option<Value> {
    let toks = tokens(text)?;
    let mut pos = 0;
    let items = parse_items(&toks, &mut pos, 0)?;
    (pos == toks.len()).then_some(Value::Obj(items))
}

fn parse_items(toks: &[Tok], pos: &mut usize, depth: usize) -> Option<Vec<(String, Value)>> {
    if depth > 64 {
        return None;
    }
    let mut items = Vec::new();
    while *pos < toks.len() {
        let key = match &toks[*pos] {
            Tok::Close if depth > 0 => return Some(items),
            Tok::Str(k) => k.clone(),
            _ => return None,
        };
        *pos += 1;
        let value = match toks.get(*pos)? {
            Tok::Str(v) => {
                *pos += 1;
                Value::Str(v.clone())
            }
            Tok::Open => {
                *pos += 1;
                let inner = parse_items(toks, pos, depth + 1)?;
                if toks.get(*pos) != Some(&Tok::Close) {
                    return None;
                }
                *pos += 1;
                Value::Obj(inner)
            }
            Tok::Close => return None,
        };
        items.push((key, value));
    }
    (depth == 0).then_some(items)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_manifest() {
        let text = "\u{feff}\"AppState\"\n{\n\t\"appid\"\t\t\"228980\"\n\t\"name\"\t\t\"Steamworks \\\"Common\\\" Redistributables\"\n\
                    \t\"StateFlags\"\t\t\"4\"\n\t\"installdir\"\t\t\"Steamworks Shared\"\n\t\"InstalledDepots\"\n\t{\n\t\t\"228990\"\n\t\t{\n\
                    \t\t\t\"manifest\"\t\t\"1829726630299308803\"\n\t\t}\n\t}\n}\n";
        let v = parse(text).unwrap();
        let app = v.get("appstate").unwrap();
        assert_eq!(app.str("appid"), Some("228980"));
        assert_eq!(app.str("name"), Some("Steamworks \"Common\" Redistributables"));
        assert_eq!(app.str("StateFlags"), Some("4"));
        assert_eq!(
            app.get("InstalledDepots").unwrap().get("228990").unwrap().str("manifest"),
            Some("1829726630299308803")
        );
        assert_eq!(app.str("InstalledDepots"), None);
    }

    #[test]
    fn library_folders() {
        let text = r#""libraryfolders"
{
	"0"
	{
		"path"		"C:\\Program Files (x86)\\Steam"
		"apps"
		{
		}
	}
	// 第二个库
	"1" { "path" "D:\\Games\\SteamLibrary" "apps" { "570" "123" } }
}"#;
        let v = parse(text).unwrap();
        let libs = v.get("libraryfolders").unwrap();
        let paths: Vec<&str> = libs.items().iter().filter_map(|(_, l)| l.str("path")).collect();
        assert_eq!(paths, [r"C:\Program Files (x86)\Steam", r"D:\Games\SteamLibrary"]);
        assert_eq!(libs.get("1").unwrap().get("apps").unwrap().str("570"), Some("123"));
    }

    #[test]
    fn unquoted_and_conditionals() {
        let v = parse("root { key value [$WIN32] other \"x y\" }").unwrap();
        let r = v.get("root").unwrap();
        assert_eq!((r.str("key"), r.str("other")), (Some("value"), Some("x y")));
    }

    #[test]
    fn bad_input() {
        for bad in ["\"a\" {", "\"a\" }", "{ }", "\"a\"", "\"a\" \"b", "\"a\" { \"b\" }", "}"] {
            assert_eq!(parse(bad), None, "{bad}");
        }
        assert_eq!(parse(""), Some(Value::Obj(vec![])));
        // 很深的嵌套不会把栈用完
        let deep = format!("{}{}", "a {".repeat(10_000), "}".repeat(10_000));
        assert_eq!(parse(&deep), None);
    }
}
