// SPDX-License-Identifier: LGPL-2.1-or-later
//! ADR 0213。底座和壳单独编，哪怕打不开 dylib 也能说话。和命令行一样读 UTF-8 .strings，
//! 只在第一次要说话时才问系统、读用户的文件。不借 Windows 的语言设置（那是程序的答案）。
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

type Table = BTreeMap<String, String>;
const SOURCE: &str = "zh-Hans";
pub(crate) const BUNDLED: [(&str, &str); 30] = [
    ("zh-Hans", include_str!("../locales/zh-Hans.lproj/Localizable.strings")),
    ("en", include_str!("../locales/en.lproj/Localizable.strings")),
    ("zh-Hant", include_str!("../locales/zh-Hant.lproj/Localizable.strings")),
    ("ja", include_str!("../locales/ja.lproj/Localizable.strings")),
    ("ko", include_str!("../locales/ko.lproj/Localizable.strings")),
    ("fr", include_str!("../locales/fr.lproj/Localizable.strings")),
    ("de", include_str!("../locales/de.lproj/Localizable.strings")),
    ("es", include_str!("../locales/es.lproj/Localizable.strings")),
    ("pt", include_str!("../locales/pt.lproj/Localizable.strings")),
    ("it", include_str!("../locales/it.lproj/Localizable.strings")),
    ("nl", include_str!("../locales/nl.lproj/Localizable.strings")),
    ("sv", include_str!("../locales/sv.lproj/Localizable.strings")),
    ("da", include_str!("../locales/da.lproj/Localizable.strings")),
    ("nb", include_str!("../locales/nb.lproj/Localizable.strings")),
    ("fi", include_str!("../locales/fi.lproj/Localizable.strings")),
    ("pl", include_str!("../locales/pl.lproj/Localizable.strings")),
    ("cs", include_str!("../locales/cs.lproj/Localizable.strings")),
    ("hu", include_str!("../locales/hu.lproj/Localizable.strings")),
    ("ro", include_str!("../locales/ro.lproj/Localizable.strings")),
    ("el", include_str!("../locales/el.lproj/Localizable.strings")),
    ("ru", include_str!("../locales/ru.lproj/Localizable.strings")),
    ("uk", include_str!("../locales/uk.lproj/Localizable.strings")),
    ("tr", include_str!("../locales/tr.lproj/Localizable.strings")),
    ("ar", include_str!("../locales/ar.lproj/Localizable.strings")),
    ("he", include_str!("../locales/he.lproj/Localizable.strings")),
    ("hi", include_str!("../locales/hi.lproj/Localizable.strings")),
    ("th", include_str!("../locales/th.lproj/Localizable.strings")),
    ("vi", include_str!("../locales/vi.lproj/Localizable.strings")),
    ("id", include_str!("../locales/id.lproj/Localizable.strings")),
    ("ms", include_str!("../locales/ms.lproj/Localizable.strings")),
];

macro_rules! say {
    ($key:expr $(, $arg:expr)* $(,)?) => {{
        let args = [$($arg.to_string()),*];
        $crate::texts::text($key, &args)
    }};
}
pub(crate) use say;

struct Language {
    tag: String,
    locale: String,
    words: Table,
}

impl Language {
    // Unicode CLDR layout/orientation/characterOrder。按选中的语言，不按路径或标题的首字母。
    fn rtl(&self) -> bool {
        matches!(self.tag.split('-').next(), Some("ar" | "he"))
    }
}

pub(crate) fn locale() -> &'static str {
    &language().locale
}

pub(crate) fn rtl() -> bool {
    language().rtl()
}

fn language() -> &'static Language {
    static WORDS: OnceLock<Language> = OnceLock::new();
    // 查偏好、访问文件都不占初始化锁。和打印机名单一样，先放进去的那份作准。
    match WORDS.get() {
        Some(words) => words,
        None => {
            let loaded = load(None);
            WORDS.get_or_init(|| loaded)
        }
    }
}

pub(crate) fn text(key: &str, args: &[String]) -> String {
    let lang = language();
    fill(lang.words.get(key).map_or(key, String::as_str), args, lang.rtl())
}

/// 画在 Windows 程序窗口里的字：和那扇窗口里 Windows 自己的按钮用同一种语言（[`crate::nls`]），平常就是 Mac 的首选语言。
/// 那边的控件会把 FSI、PDI 画成方块，去掉；从右往左的语言，MessageBox 自己把整扇窗口翻过来
pub(crate) fn windows_text(key: &str, args: &[String]) -> String {
    let isolates = ['\u{2068}', '\u{2069}'];
    let Some(asked) = std::env::var("KEAINIE_BASE_LANG").ok().filter(|v| !v.is_empty() && !cfg!(test)) else {
        return text(key, args).replace(isolates, "");
    };
    static WORDS: OnceLock<Language> = OnceLock::new();
    let lang = WORDS.get_or_init(|| load(Some(asked)));
    fill(lang.words.get(key).map_or(key, String::as_str), args, lang.rtl()).replace(isolates, "")
}

fn originals() -> &'static Table {
    static SOURCE_WORDS: OnceLock<Table> = OnceLock::new();
    SOURCE_WORDS.get_or_init(|| parse(BUNDLED[0].1).unwrap_or_default())
}

pub(crate) fn original(key: &str, args: &[String]) -> String {
    fill(originals().get(key).map_or(key, String::as_str), args, false)
}

pub(crate) fn pe_key(what: &str) -> Option<&'static str> {
    originals().iter().find(|(k, v)| k.starts_with("base.pe.") && *v == what).map(|(k, _)| k.as_str())
}

fn load(asked: Option<String>) -> Language {
    if cfg!(test) {
        return make(BTreeMap::new(), &[SOURCE.into()]);
    }
    let set = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    let extra = if let Some(dir) = set("KEAINIE_LOCALES") {
        read_bundled(&dir)
    } else {
        set("KEAINIE_HOME")
            .or_else(|| set("HOME").map(|p| p.join(".keainie")))
            .map(|home| read_user(&home.join("languages")))
            .unwrap_or_default()
    };
    let preferred = asked
        .or_else(|| std::env::var("KEAINIE_LANGUAGE").ok().filter(|v| !v.trim().is_empty()))
        .map(|v| vec![v])
        .unwrap_or_else(|| preferences().unwrap_or_default());
    make(extra, &preferred)
}

fn make(extra: BTreeMap<String, Table>, preferences: &[String]) -> Language {
    // 先挑语言，只解析要用的原文和译文。地区覆盖里少的字沿用同语言译文。
    let extra: BTreeMap<_, _> = extra
        .into_iter()
        .filter_map(|(lang, table)| {
            let checked = usable(&table, originals());
            (!checked.is_empty()).then(|| (tag(&lang), checked))
        })
        .collect();
    let chosen = choose(BUNDLED.iter().map(|(lang, _)| *lang).chain(extra.keys().map(String::as_str)), preferences);
    let mut words = originals().clone();
    // CLDR likelySubtags。zh-TW 等地区有用户文件时，也从繁体全本继承没改的字。
    if traditional(&chosen) {
        if let Some((_, data)) = BUNDLED.iter().find(|(lang, _)| *lang == "zh-Hant") {
            words.extend(parse(data).unwrap_or_default());
        }
        if let Some(local) = extra.get("zh-hant") {
            words.extend(local.clone());
        }
    }
    let mut name = String::new();
    for part in chosen.split('-') {
        if !name.is_empty() {
            name.push('-');
        }
        name.push_str(part);
        if let Some((_, data)) = BUNDLED.iter().find(|(lang, _)| lang.eq_ignore_ascii_case(&name) && *lang != SOURCE) {
            words.extend(parse(data).unwrap_or_default());
        }
        if let Some(local) = extra.get(&name) {
            words.extend(local.clone());
        }
    }
    // BCP 47。译文按语言共用，数字仍用这次选中的地区，如 en-IN。
    let locale = preferences
        .iter()
        .map(|p| tag(p))
        .find(|p| p.split('-').next() == chosen.split('-').next())
        .unwrap_or_else(|| chosen.clone());
    Language { tag: chosen, locale, words }
}

/// 苹果 CFPreferencesCopyAppValue、CFLocaleCopyPreferredLanguages。和 nls.rs 一样按需装 CoreFoundation。
fn preferences() -> Option<Vec<String>> {
    use std::ffi::{c_char, c_void, CStr};
    type Ref = *const c_void;
    const UTF8: u32 = 0x0800_0100;
    // 安全：公开接口的签名照 CoreFoundation 文档。只读数组里的字符串，Create、Copy 得到的对象各放一次。
    unsafe {
        let library = libc::dlopen(
            c"/System/Library/Frameworks/CoreFoundation.framework/CoreFoundation".as_ptr(),
            libc::RTLD_NOW,
        );
        if library.is_null() {
            return None;
        }
        let find = |name: &CStr| Some(libc::dlsym(library, name.as_ptr())).filter(|found| !found.is_null());
        let copy: extern "C" fn() -> Ref = std::mem::transmute(find(c"CFLocaleCopyPreferredLanguages")?);
        let app: extern "C" fn(Ref, Ref) -> Ref = std::mem::transmute(find(c"CFPreferencesCopyAppValue")?);
        let string: extern "C" fn(Ref, *const c_char, u32) -> Ref =
            std::mem::transmute(find(c"CFStringCreateWithCString")?);
        let kind: extern "C" fn(Ref) -> usize = std::mem::transmute(find(c"CFGetTypeID")?);
        let array: extern "C" fn() -> usize = std::mem::transmute(find(c"CFArrayGetTypeID")?);
        let strings: extern "C" fn() -> usize = std::mem::transmute(find(c"CFStringGetTypeID")?);
        let count: extern "C" fn(Ref) -> isize = std::mem::transmute(find(c"CFArrayGetCount")?);
        let at: extern "C" fn(Ref, isize) -> Ref = std::mem::transmute(find(c"CFArrayGetValueAtIndex")?);
        let text: extern "C" fn(Ref, *mut c_char, isize, u32) -> u8 = std::mem::transmute(find(c"CFStringGetCString")?);
        let release: extern "C" fn(Ref) = std::mem::transmute(find(c"CFRelease")?);
        let mut out = Vec::new();
        let mut take = |list: Ref| {
            if list.is_null() {
                return;
            }
            if kind(list) == array() {
                for i in 0..count(list) {
                    let s = at(list, i);
                    let mut b = [0 as c_char; 128];
                    if !s.is_null() && kind(s) == strings() && text(s, b.as_mut_ptr(), b.len() as isize, UTF8) != 0 {
                        out.push(CStr::from_ptr(b.as_ptr()).to_string_lossy().into_owned());
                    }
                }
            }
            release(list);
        };
        let key = string(std::ptr::null(), c"AppleLanguages".as_ptr(), UTF8);
        let bundle = string(std::ptr::null(), c"io.github.lexzeon.keainie".as_ptr(), UTF8);
        if !key.is_null() && !bundle.is_null() {
            take(app(key, bundle));
        }
        for item in [key, bundle] {
            if !item.is_null() {
                release(item);
            }
        }
        take(copy());
        Some(out)
    }
}

/// 语言名的同一种写法：`_` 换成 `-`、都小写（`EN_gb` → `en-gb`）
fn tag(language: &str) -> String {
    language.replace('_', "-").to_lowercase()
}

fn usable(table: &Table, original: &Table) -> Table {
    table
        .iter()
        .filter(|(key, text)| {
            let Some(source) = original.get(*key) else { return false };
            !text.contains('\0') && !text.trim().is_empty() && slots(text).is_some() && slots(text) == slots(source)
        })
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect()
}

fn traditional(pref: &str) -> bool {
    matches!(pref.strip_prefix("zh-").and_then(|tail| tail.split('-').next()), Some("tw" | "mo" | "hk"))
}

/// 挑语言：照首选语言的先后，去掉地区、文字再找（`en-GB` → `en`）；中文按文字或地区选繁简。一个都对不上时用英文，没有英文才用中文
fn choose<'a>(available: impl Iterator<Item = &'a str>, preferences: &[String]) -> String {
    let have: Vec<String> = available.map(tag).collect();
    for preference in preferences {
        let mut wanted = tag(preference);
        loop {
            if have.contains(&wanted) {
                return wanted;
            }
            match wanted.rfind('-') {
                Some(dash) => wanted.truncate(dash),
                None => break,
            }
        }
        if wanted == "zh" && have.iter().any(|l| l == "zh-hant") && traditional(&tag(preference)) {
            return "zh-hant".into();
        }
        if wanted == "zh" && have.contains(&tag(SOURCE)) {
            return tag(SOURCE);
        }
    }
    if have.iter().any(|l| l == "en") {
        "en".to_string()
    } else {
        tag(SOURCE)
    }
}

// ---- 读文件 ----

// ADR 0213：外部译文读不了就用内置的。首次报错时也不能等管道的写端，
// 每份文件最多读 4 MiB，先查长度，读取时再防文件变大。
fn read_table(path: &Path) -> Option<Table> {
    use std::io::Read;
    use std::os::unix::fs::OpenOptionsExt;
    const LIMIT: u64 = 4 * 1024 * 1024;
    let file = std::fs::File::options().read(true).custom_flags(libc::O_NONBLOCK).open(path).ok()?;
    let meta = file.metadata().ok()?;
    if !meta.is_file() || meta.len() > LIMIT {
        return None;
    }
    let mut words = String::with_capacity(meta.len() as usize);
    file.take(LIMIT + 1).read_to_string(&mut words).ok()?;
    if words.len() > LIMIT as usize {
        return None;
    }
    parse(&words)
}

/// `<文件夹>/<语言>.lproj/Localizable.strings`
fn read_bundled(folder: &Path) -> BTreeMap<String, Table> {
    let mut tables = BTreeMap::new();
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if let Some(language) = name.strip_suffix(".lproj").filter(|l| !l.is_empty()) {
            let file = entry.path().join("Localizable.strings");
            if let Some(table) = read_table(&file) {
                tables.insert(language.to_string(), table);
            }
        }
    }
    tables
}

/// `<文件夹>/<语言>.strings`
fn read_user(folder: &Path) -> BTreeMap<String, Table> {
    let mut tables = BTreeMap::new();
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if let Some(language) = name.strip_suffix(".strings").filter(|l| !l.is_empty()) {
            if let Some(table) = read_table(&entry.path()) {
                tables.insert(language.to_string(), table);
            }
        }
    }
    tables
}

/// 解析 `.strings` 的一小部分（见文件头）。坏了返回 None，整个文件不要
fn parse(text: &str) -> Option<Table> {
    let mut chars = text.trim_start_matches('\u{feff}').chars().peekable();
    let mut table = Table::new();
    loop {
        skip_blank(&mut chars)?;
        if chars.peek().is_none() {
            return Some(table);
        }
        let key = quoted(&mut chars)?;
        skip_blank(&mut chars)?;
        (chars.next()? == '=').then_some(())?;
        skip_blank(&mut chars)?;
        let value = quoted(&mut chars)?;
        skip_blank(&mut chars)?;
        (chars.next()? == ';').then_some(())?;
        if table.insert(key, value).is_some() {
            return None;
        }
    }
}

type Chars<'a> = std::iter::Peekable<std::str::Chars<'a>>;

/// 跳过空白和注释（`/* … */`、`// …`）；注释没收尾是 None
fn skip_blank(chars: &mut Chars) -> Option<()> {
    loop {
        match chars.peek() {
            Some(c) if c.is_whitespace() => {
                chars.next();
            }
            Some('/') => {
                chars.next();
                match chars.next()? {
                    '*' => loop {
                        if chars.next()? == '*' && chars.peek() == Some(&'/') {
                            chars.next();
                            break;
                        }
                    },
                    // 到哪种换行都算完（Foundation 是这样：CR、U+2028、U+2029 也是，Codex T-245）
                    '/' => {
                        for c in chars.by_ref() {
                            if matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}') {
                                break;
                            }
                        }
                    }
                    _ => return None,
                }
            }
            _ => return Some(()),
        }
    }
}

fn quoted(chars: &mut Chars) -> Option<String> {
    (chars.next()? == '"').then_some(())?;
    let mut out = String::new();
    loop {
        match chars.next()? {
            '"' => return Some(out),
            '\\' => out.push(match chars.next()? {
                'n' => '\n',
                't' => '\t',
                'r' => '\r',
                c @ ('"' | '\'' | '\\') => c,
                'U' | 'u' => match hex4(chars)? {
                    // 高半个：后面要紧跟 `\U` 加低半个，接成一个字（\UD83D\UDE00 是 😀）
                    high @ 0xD800..=0xDBFF => {
                        (chars.next()? == '\\' && matches!(chars.next()?, 'U' | 'u')).then_some(())?;
                        let low = hex4(chars).filter(|low| (0xDC00..=0xDFFF).contains(low))?;
                        char::from_u32(0x10000 + ((high - 0xD800) << 10) + (low - 0xDC00))?
                    }
                    // 单独的低半个不是字
                    code => char::from_u32(code)?,
                },
                _ => return None,
            }),
            c => out.push(c),
        }
    }
}

/// 正好 4 位十六进制数字（`+`、空格这些不算，`\U+041` 不是 A）
fn hex4(chars: &mut Chars) -> Option<u32> {
    let mut value = 0;
    for _ in 0..4 {
        value = value * 16 + chars.next()?.to_digit(16)?;
    }
    Some(value)
}

// ---- 占位符 ----

enum Token<'a> {
    Literal(&'a str),
    /// None：按顺序的 `%@`
    Argument(Option<usize>),
    Bad,
}

fn walk<'a>(template: &'a str, mut each: impl FnMut(Token<'a>)) {
    let mut rest = template;
    while let Some(percent) = rest.find('%') {
        each(Token::Literal(&rest[..percent]));
        let after = &rest[percent + 1..];
        if let Some(more) = after.strip_prefix('%') {
            each(Token::Literal("%"));
            rest = more;
        } else if let Some(more) = after.strip_prefix('@') {
            each(Token::Argument(None));
            rest = more;
        } else if let Some((index, more)) = numbered(after) {
            each(Token::Argument(Some(index)));
            rest = more;
        } else {
            each(Token::Bad);
            rest = after;
        }
    }
    each(Token::Literal(rest));
}

/// `%` 后面紧跟的十进制数字、`$`、`@`：编号和后面剩下的。正号、空格、0、放不下的数都不算
fn numbered(text: &str) -> Option<(usize, &str)> {
    let digits = text.len() - text.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    let index: usize = text[..digits].parse().ok().filter(|&i| i > 0)?;
    Some((index, text[digits..].strip_prefix("$@")?))
}

/// 用到的参数编号（从 1 起，排好，用几次就有几个）；有 `%@`、`%1$@`、`%%` 以外的 `%` 就是 None
fn slots(template: &str) -> Option<Vec<usize>> {
    let (mut used, mut next, mut ok) = (Vec::new(), 1, true);
    walk(template, |token| match token {
        Token::Literal(_) => {}
        Token::Argument(Some(index)) => used.push(index),
        Token::Argument(None) => {
            used.push(next);
            next += 1;
        }
        Token::Bad => ok = false,
    });
    used.sort_unstable();
    ok.then_some(used)
}

fn fill(template: &str, args: &[String], right_to_left: bool) -> String {
    // Unicode UAX #9 的 FSI / PDI：从右往左的译文里，数字、路径的标点不和旁边的字串在一起。
    let rtl = right_to_left
        || !args.is_empty() && template.chars().any(|c| matches!(c, '\u{0590}'..='\u{08ff}' | '\u{fb1d}'..='\u{fefc}'));
    let (mut out, mut next) = (String::new(), 0);
    walk(template, |token| match token {
        Token::Literal(text) => out.push_str(text),
        Token::Argument(index) => {
            let at = index.map_or(next, |i| i - 1);
            if index.is_none() {
                next += 1;
            }
            if let Some(value) = args.get(at) {
                if rtl {
                    out.push('\u{2068}');
                    out.push_str(value);
                    out.push('\u{2069}');
                } else {
                    out.push_str(value);
                }
            }
        }
        Token::Bad => out.push('%'),
    });
    out
}

#[cfg(test)]
mod width;

#[cfg(test)]
mod tests {
    use super::*;
    // ADR 0213。只看原文件，回退和用户覆盖不能掩盖漏译。DEVMODEW.dmDeviceName
    // 留一格给末尾的 0。面板 C 盘按钮最宽 240 点，留 40 点给边距和箭头。
    // 可换行的说明按四行、每行 320 点预警，不能代替真机验收。
    fn fits(lang: &str, key: &str, text: &str) -> bool {
        let limit = match key {
            "printer.pdf" => return text.encode_utf16().count() < 32 && !text.contains(char::is_control),
            "base.panel.drive" => 200.,
            "base.panel.save" | "base.ok" | "base.open.ok" | "base.open.cancel" => 100.,
            "base.hung.wait" | "base.hung.end" | "base.paste" => 160.,
            "base.panel.name" | "base.open.title" | "base.hung.title" => 300.,
            "shell.open_again"
            | "shell.program_gone"
            | "base.hung.detail"
            | "base.panel.share"
            | "base.panel.unavailable" => 1280.,
            // 命令行可以折行，没有固定宽度。
            _ => return true,
        };
        !text.contains(char::is_control) && width::points(lang, text).is_some_and(|w| w > 0. && w <= limit)
    }

    fn issue(lang: &str, key: &str, source: &str, en: &Table, value: Option<&String>) -> Option<&'static str> {
        let Some(value) = value else { return Some("缺键") };
        if value.trim().is_empty() || value.contains('\0') || slots(value).is_none() || slots(value) != slots(source) {
            return Some("空白或占位符不对");
        }
        // 纯参数的括号和列表分隔符可以相同。先去掉参数再看有没有可译的字母。
        if lang != "en"
            && en.get(key).is_some_and(|v| v.trim() == value.trim())
            && fill(value, &[], false).chars().any(char::is_alphabetic)
        {
            return Some("英文原样");
        }
        (!fits(lang, key, value)).then_some("太长")
    }

    #[test]
    fn every_translation() {
        let en = parse(BUNDLED[1].1).unwrap_or_default();
        let mut issues = Vec::new();
        let mut languages = std::collections::BTreeSet::new();
        for (lang, data) in BUNDLED {
            assert!(languages.insert(tag(lang)));
            let words = parse(data).unwrap_or_default();
            for (key, source) in originals() {
                if let Some(problem) = issue(lang, key, source, &en, words.get(key)) {
                    issues.push(format!("{lang} {key} {problem}"));
                }
            }
            for key in words.keys().filter(|k| !originals().contains_key(*k)) {
                issues.push(format!("{lang} {key} 多余的键"));
            }
            if !words.get("base.child.start").is_some_and(|v| v.contains("START")) {
                issues.push(format!("{lang} base.child.start 缺 START"));
            }
        }
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("locales");
        let files = read_bundled(&root);
        assert_eq!(files.keys().map(|name| tag(name)).collect::<std::collections::BTreeSet<_>>(), languages);
        assert_eq!(languages.len(), 30);
        assert!(issues.is_empty(), "共 {} 处\n{}", issues.len(), issues.join("\n"));
    }

    #[test]
    fn catches_bad_translations() {
        let en = parse(BUNDLED[1].1).unwrap_or_default();
        let check =
            |key: &str, value: Option<&str>| issue("de", key, &originals()[key], &en, value.map(String::from).as_ref());
        assert_eq!(check("base.open.ok", None), Some("缺键"));
        assert_eq!(check("base.open.ok", Some("Open")), Some("英文原样"));
        assert_eq!(check("base.panel.drive", Some(&"W".repeat(24))), Some("太长"));
        assert_eq!(check("printer.pdf", Some(&"😀".repeat(16))), Some("太长"));
        for bad in ["%1$@ %1$@", "%@ %d", "%2$@", "%@ %0$@"] {
            assert_eq!(check("base.read", Some(bad)), Some("空白或占位符不对"));
        }
        assert_eq!(check("base.read", Some("%2$@ %% %1$@")), None);
        assert!(parse(r#""a"="1"; "a"="2";"#).is_none());
    }

    #[test]
    fn direction_and_region() {
        for (pref, expected, rtl) in
            [("ar_EG", "ar", true), ("he-IL", "he", true), ("en-IL", "en", false), ("zh-TW", "zh-hant", false)]
        {
            let lang = make(BTreeMap::new(), &[pref.into()]);
            assert_eq!((lang.tag.as_str(), lang.rtl()), (expected, rtl));
            let file = r"C:\a-12.txt";
            assert_eq!(lang.locale, tag(pref));
            let shown = fill(&lang.words["base.path"], &[file.into()], lang.rtl());
            assert_eq!(shown.contains(&format!("\u{2068}{file}\u{2069}")), rtl);
        }
    }

    #[test]
    fn translations() {
        let regional = BTreeMap::from([("zh-TW".into(), Table::from([("base.paste".into(), "貼上文字".into())]))]);
        let taiwan = make(regional, &["zh-TW".into()]);
        assert_eq!(taiwan.words["base.paste"], "貼上文字");
        assert_eq!(taiwan.words["base.open.cancel"], "取消");
        assert_eq!(taiwan.words["base.open.ok"], "打開");
        assert_eq!(taiwan.words["base.ok"], "確定");
        let zh = parse(BUNDLED[0].1).unwrap();
        let en = parse(BUNDLED[1].1).unwrap();
        assert!(zh.contains_key("base.usage"));
        assert!(zh.keys().eq(en.keys()));
        assert_eq!(usable(&en, &zh), en);
        let file = r#"a%2$@ " \ مرحبا😀.exe"#.to_owned();
        let long = "🔍 تفصيل ".repeat(4096);
        let extra = BTreeMap::from([
            (
                "ar_EG".into(),
                Table::from([
                    ("base.read".into(), format!("{long}%2$@ %% %1$@")),
                    ("base.failed".into(), "%@ %@".into()),
                ]),
            ),
            ("en-GB".into(), Table::from([("base.failed".into(), "%d".into())])),
        ]);
        assert_eq!(make(extra.clone(), &["en-GB".into()]).words, en);
        let lang = make(extra, &["AR-eg".into()]);
        assert!(lang.rtl());
        let words = lang.words;
        assert_eq!(words.get("base.failed"), make(BTreeMap::new(), &["ar".into()]).words.get("base.failed"));
        assert_eq!(
            fill(&words["base.read"], &[file.clone(), u64::MAX.to_string()], true),
            format!("{long}\u{2068}{}\u{2069} % \u{2068}{file}\u{2069}", u64::MAX)
        );
        assert!(parse(r#""key" = "bad"#).is_none());
    }

    // ADR 0213：坏文件退回内置译文。用户和包里的文件走同一条读取路径。
    #[test]
    fn oversized_language_does_not_replace_bundled_text() -> std::io::Result<()> {
        let folder = std::env::temp_dir().join(format!("base-text-{}", std::process::id()));
        let bundle = folder.join("en.lproj");
        std::fs::create_dir_all(&bundle)?;
        let path = folder.join("en.strings");
        let wide = format!(r#""base.usage" = "{}";"#, "x".repeat(5 * 1024 * 1024));
        std::fs::write(&path, wide)?;
        std::fs::hard_link(&path, bundle.join("Localizable.strings"))?;
        let start = std::time::Instant::now();
        let skipped = [read_user(&folder).is_empty(), read_bundled(&folder).is_empty()];
        eprintln!("读两份超长译文 {:?}", start.elapsed());
        std::fs::write(&path, [0xff, 0xfe, 0xff])?;
        let broken = read_user(&folder);
        std::fs::write(&path, r#""base.usage" = "用法";"#)?;
        let partial = make(read_user(&folder), &["en".into()]).words;
        std::fs::remove_dir_all(folder)?;
        assert!(broken.is_empty());
        assert_eq!(partial.get("base.usage").map(String::as_str), Some("用法"));
        assert_eq!(partial.get("base.failed"), make(BTreeMap::new(), &["en".into()]).words.get("base.failed"));
        assert_eq!(skipped, [true, true]);
        Ok(())
    }
}
