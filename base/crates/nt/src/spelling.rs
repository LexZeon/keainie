// SPDX-License-Identifier: LGPL-2.1-or-later
//! 拼写检查：哪几段字算一个词、哪些不查，和库（`msspellcheckingfacility/main.c`）之间怎么传。
//! 走 `NtPowerInformation`，号是底座自己的，真 Windows 没有；两种位数的程序交来的一样宽。
//! 怎么分词照真 Windows 的答案（`tools/nt-answers/twenty/{spell,spellodd}.cpp`），对不对问 Mac 的词典。

/// `NtPowerInformation` 的号
pub const NUMBER: u32 = 0x4b53_504c;
/// [`Ask`] 多大
pub const ASKED: usize = 40;
/// 一回最多查多少字节
pub const MOST: u32 = 8 << 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    /// 有哪些语言
    Languages,
    /// 每个词对不对
    Check,
    /// 这个词该写成什么
    Suggest,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ask {
    pub what: What,
    /// `en-US` 这样的
    pub language: String,
    /// 字在程序的哪，多少字节
    pub data: u64,
    pub size: u32,
}

pub fn read(bytes: &[u8; ASKED]) -> Option<Ask> {
    let word = |at: usize| u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]);
    let what = match word(0) {
        0 => What::Languages,
        1 => What::Check,
        2 => What::Suggest,
        _ => return None,
    };
    let name = bytes[4..24].split(|b| *b == 0).next()?;
    let language = name.iter().map(|b| char::from(*b)).collect();
    let size = word(32);
    (size <= MOST && size.is_multiple_of(2) && name.is_ascii()).then(|| Ask {
        what,
        language,
        data: u64::from(word(24)) | u64::from(word(28)) << 32,
        size,
    })
}

/// Mac 的词典只写语言的，Windows 那边叫什么
const WHOLE: &[(&str, &str)] = &[
    ("ar", "ar-SA"),
    ("bg", "bg-BG"),
    ("cs", "cs-CZ"),
    ("da", "da-DK"),
    ("de", "de-DE"),
    ("el", "el-GR"),
    ("en", "en-US"),
    ("es", "es-ES"),
    ("fi", "fi-FI"),
    ("fr", "fr-FR"),
    ("ga", "ga-IE"),
    ("he", "he-IL"),
    ("hi", "hi-IN"),
    ("hu", "hu-HU"),
    ("id", "id-ID"),
    ("is", "is-IS"),
    ("it", "it-IT"),
    ("ko", "ko-KR"),
    ("lt", "lt-LT"),
    ("nb", "nb-NO"),
    ("nl", "nl-NL"),
    ("nn", "nn-NO"),
    ("pa", "pa-IN"),
    ("pl", "pl-PL"),
    ("ro", "ro-RO"),
    ("ru", "ru-RU"),
    ("sl", "sl-SI"),
    ("sv", "sv-SE"),
    ("te", "te-IN"),
    ("tr", "tr-TR"),
    ("uk", "uk-UA"),
    ("vi", "vi-VN"),
];

/// Mac 的一本词典在程序眼里叫什么；说不出是哪国的不摆
pub fn tag(mac: &str) -> Option<String> {
    match WHOLE.iter().find(|w| w.0 == mac) {
        Some(w) => Some(w.1.to_owned()),
        None => mac.contains('_').then(|| mac.replace('_', "-")),
    }
}

/// 程序要的语言用 Mac 的哪本：一样的，没有就同一门语言的（`en`、`de-AT`）
pub fn dictionary<'a>(wanted: &str, macs: &'a [String]) -> Option<&'a str> {
    let first = |t: &str| t.split(['-', '_']).next().unwrap_or_default().to_ascii_lowercase();
    let same = |m: &&String| tag(m).is_some_and(|t| t.eq_ignore_ascii_case(wanted));
    let near = |m: &&String| tag(m).is_some() && **m == first(wanted);
    let any = |m: &&String| tag(m).is_some() && first(m) == first(wanted);
    macs.iter().find(same).or_else(|| macs.iter().find(near)).or_else(|| macs.iter().find(any)).map(String::as_str)
}

/// 一个要查的词：在字里的位置，是不是紧跟着写了两遍
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Word {
    pub from: usize,
    pub length: usize,
    pub again: bool,
}

/// 词典不认，要改
pub const WRONG: u32 = 1;
/// 和前一个词一样，多写了一遍
pub const AGAIN: u32 = 2;

/// 词再长就不查了
const LONGEST: usize = 64;
/// 带这些尾巴的是文件名、网址，不查
const TAILS: &[&str] = &[
    "com", "org", "net", "edu", "gov", "io", "txt", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "pdf", "exe", "dll",
    "zip", "htm", "html", "jpg", "jpeg", "png", "gif", "bmp", "mp3", "mp4", "wav", "avi", "csv", "xml", "json", "js",
    "css", "py", "cpp", "ini", "log", "bat", "cmd", "msi", "iso",
];

/// 不带进词典的字：中文、日文一个词都不查（真机的英文词典会把整段中文标红，这一条不学）
fn unread(c: char) -> bool {
    matches!(u32::from(c), 0x0e00..=0x0eff | 0x1000..=0x109f | 0x1780..=0x17ff | 0x2e80..=0x31ff | 0x3400..=0x9fff | 0xf900..=0xfaff
        | 0xff00..=0xffef | 0x2_0000..=0x3_ffff)
}

fn letter(c: char) -> bool {
    c.is_alphanumeric()
        || matches!(u32::from(c), 0x5f | 0xad | 0x300..=0x36f | 0x591..=0x5c7 | 0x610..=0x61a | 0x64b..=0x65f | 0x900..=0x963 | 0x966..=0xdff
            | 0x200c | 0x200d)
}

/// 整块都不查的：网址、信箱、Windows 路径、`#` 和 `@` 开头的
fn left_alone(block: &str) -> bool {
    let low = block.to_lowercase();
    low.starts_with(['#', '@'])
        || low.starts_with("www.")
        || low.starts_with("mailto:")
        || low.contains(['@', '\\'])
        || low.contains("://")
}

/// 要查的词，和交给 Mac 看的那份：一样长，不查的地方换成空格
pub fn words(text: &[u16], english: bool) -> (Vec<Word>, Vec<u16>) {
    let mut chars = Vec::with_capacity(text.len());
    let mut at = 0;
    for c in char::decode_utf16(text.iter().copied()) {
        let c = c.unwrap_or('\u{fffd}');
        chars.push((at, c));
        at += c.len_utf16();
    }
    chars.push((at, ' '));
    let (mut all, mut shown) = (Vec::<Word>::new(), text.to_vec());
    // 前一个词后头只有空格时它是什么
    let mut before: Option<String> = None;
    let mut start = 0;
    for end in 0..chars.len() {
        if !chars[end].1.is_whitespace() {
            continue;
        }
        let block = &chars[start..end];
        start = end + 1;
        if !block.is_empty() {
            let whole: String = block.iter().map(|c| c.1).collect();
            if left_alone(&whole) {
                shown[block[0].0..chars[end].0].fill(0x20);
                before = None;
            } else {
                before = one_block(block, chars[end].0, before.take(), english, &mut all, &mut shown);
            }
        }
        if chars[end].1 != ' ' {
            before = None;
        }
    }
    (all, shown)
}

/// 没有空白的一块。答末尾那个词（后头没有别的字、前头也没有标点）
fn one_block(
    block: &[(usize, char)],
    after: usize,
    before: Option<String>,
    english: bool,
    all: &mut Vec<Word>,
    shown: &mut [u16],
) -> Option<String> {
    let (mut i, mut last) = (0, None);
    while i < block.len() {
        if !letter(block[i].1) {
            // 词典看得懂缩写后头的点（`etc.`），别的夹在中间只会叫它认错头尾
            if block[i].1 != '.' {
                shown[block[i].0..block.get(i + 1).map_or(after, |c| c.0)].fill(0x20);
            }
            i += 1;
            continue;
        }
        let from = i;
        // 夹在两个字中间的撇号、点、逗号、冒号不断开
        while i < block.len()
            && (letter(block[i].1)
                || matches!(block[i].1, '\'' | '\u{2019}' | '.' | ',' | ':')
                    && block.get(i + 1).is_some_and(|c| letter(c.1)))
        {
            i += 1;
        }
        let (begin, end) = (block[from].0, block.get(i).map_or(after, |c| c.0));
        let text: String = block[from..i].iter().map(|c| c.1).collect();
        let low = text.to_lowercase();
        let named = low.rsplit_once('.').is_some_and(|(_, tail)| TAILS.contains(&tail));
        let shouted = text.chars().any(char::is_uppercase) && !text.chars().any(char::is_lowercase);
        let again = english
            && from == 0
            && before.as_deref() == Some(low.as_str())
            && low != "had"
            && !low.contains(|c: char| c.is_numeric());
        let skipped = named || end - begin >= LONGEST || text.contains(|c: char| c.is_numeric() || unread(c));
        if skipped || shouted {
            shown[begin..end].fill(0x20);
        }
        if !skipped && (!shouted || again) {
            all.push(Word { from: begin, length: end - begin, again });
        }
        last = (from == 0 && i == block.len()).then_some(low);
    }
    last
}

/// 交给库的：每个词三个数，哪里、多长、[`WRONG`] 和 [`AGAIN`]。`wrong` 是 Mac 说不对的几段，照次序
pub fn checked(words: &[Word], wrong: &[(usize, usize)]) -> Vec<u8> {
    let (mut out, mut next) = (Vec::with_capacity(words.len() * 12), 0);
    for w in words {
        while wrong.get(next).is_some_and(|r| r.0 + r.1 <= w.from) {
            next += 1;
        }
        let bad = wrong.get(next).is_some_and(|r| r.0 < w.from + w.length);
        let state = if bad { WRONG } else { 0 } | if w.again { AGAIN } else { 0 };
        for n in [w.from as u32, w.length as u32, state] {
            out.extend(n.to_le_bytes());
        }
    }
    out
}

/// 几段字，每段以 0 结尾
pub fn strings<'a>(each: impl Iterator<Item = &'a [u16]>) -> Vec<u8> {
    each.flat_map(|s| s.iter().copied().chain([0])).flat_map(u16::to_le_bytes).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cut(text: &str) -> Vec<String> {
        let wide: Vec<u16> = text.encode_utf16().collect();
        let (words, shown) = words(&wide, true);
        assert_eq!(shown.len(), wide.len());
        let said =
            |w: &Word| String::from_utf16_lossy(&wide[w.from..w.from + w.length]) + if w.again { "+" } else { "" };
        words.iter().map(said).collect()
    }

    /// 真 Windows 标出来的段就是这么分的（spell.cpp 的 text 段、spellodd.cpp 的 odd 段）
    #[test]
    fn words_are_cut_where_windows_cuts_them() {
        for (text, want) in [
            ("helo\r\nwrold\tqwzx", &["helo", "wrold", "qwzx"][..]),
            ("See http://www.exmaple.cmo/wrld now", &["See", "now"]),
            ("Mail user@exmaple.cmo now", &["Mail", "now"]),
            (r"C:\Usres\wrld.txt \\srver\x", &[]),
            ("XQZW HTTP wRLD", &["wRLD"]),
            ("Abc123x 4th 12qz wrld1 $5wrld", &[]),
            ("wrld-wide re-wrld ~/wrld", &["wrld", "wide", "re", "wrld", "wrld"]),
            ("\"wrld\" (wrld) wrld.", &["wrld", "wrld", "wrld"]),
            ("wrld_wide wrld,helo wrld.helo ftp:wrld", &["wrld_wide", "wrld,helo", "wrld.helo", "ftp:wrld"]),
            ("www.exmaple.cmo exmaple.cmo exmaple.txt", &["exmaple.cmo"]),
            ("cat's dogs' wrlds' wrld\u{2019}s", &["cat's", "dogs", "wrlds", "wrld\u{2019}s"]),
            ("#wrld @wrld mailto:a@b mailto:wrld", &[]),
            ("wrld\u{a0}helo wr\u{ad}ld wrld\u{1f600}helo", &["wrld", "helo", "wr\u{ad}ld", "wrld", "helo"]),
            ("<wrld> {helo} rock'n'roll 'wrld'", &["wrld", "helo", "rock'n'roll", "wrld"]),
            ("你好 wrld 世界", &["wrld"]),
            ("", &[]),
        ] {
            assert_eq!(cut(text), want, "{text}");
        }
        assert_eq!(cut(&"wrld".repeat(16)), [""; 0]);
    }

    #[test]
    fn a_word_written_twice_is_told() {
        for (text, want) in [
            ("the the cat", &["the", "the+", "cat"][..]),
            ("on the The mat", &["on", "the", "The+", "mat"]),
            ("the  the the", &["the", "the+", "the+"]),
            ("THE the", &["the+"]),
            ("x x", &["x", "x+"]),
            ("the\r\nthe", &["the", "the"]),
            ("the\tthe", &["the", "the"]),
            ("the, the", &["the", "the"]),
            ("the. The", &["the", "The"]),
            ("the - the", &["the", "the"]),
            ("the \"the\"", &["the", "the"]),
            ("(the the)", &["the", "the"]),
            ("had had bye bye 2 2", &["had", "had", "bye", "bye+"]),
        ] {
            assert_eq!(cut(text), want, "{text}");
        }
        let wide: Vec<u16> = "nous nous".encode_utf16().collect();
        assert!(words(&wide, false).0.iter().all(|w| !w.again));
    }

    #[test]
    fn what_the_mac_says_lands_on_words() {
        let wide: Vec<u16> = "a wrld,helo b-helo".encode_utf16().collect();
        let (words, shown) = words(&wide, true);
        assert_eq!(String::from_utf16_lossy(&shown), "a wrld,helo b helo");
        let said = checked(&words, &[(2, 4), (7, 4), (14, 4)]);
        let numbers: Vec<u32> = said.as_chunks().0.iter().map(|b| u32::from_le_bytes(*b)).collect();
        assert_eq!(numbers, [0, 1, 0, 2, 9, WRONG, 12, 1, 0, 14, 4, WRONG]);
    }

    #[test]
    fn a_language_finds_its_dictionary() {
        let macs = ["en", "en_GB", "pt_BR", "pt_PT", "de", "ars"].map(str::to_owned);
        for (wanted, mac) in [
            ("en-US", "en"),
            ("EN-us", "en"),
            ("en", "en"),
            ("en-gb", "en_GB"),
            ("en-ZW", "en"),
            ("pt", "pt_BR"),
            ("pt-PT", "pt_PT"),
            ("de-AT", "de"),
        ] {
            assert_eq!(dictionary(wanted, &macs), Some(mac), "{wanted}");
        }
        for wanted in ["xx-XX", "not a language", "", "ars"] {
            assert_eq!(dictionary(wanted, &macs), None, "{wanted}");
        }
        assert_eq!(tag("pt_BR").as_deref(), Some("pt-BR"));
    }

    #[test]
    fn a_request_is_read_or_refused() {
        let mut b = [0; ASKED];
        b[0] = 1;
        b[4..9].copy_from_slice(b"en-US");
        b[24] = 0x10;
        b[32] = 6;
        let ask = read(&b).unwrap();
        assert_eq!((ask.what, ask.language.as_str(), ask.data, ask.size), (What::Check, "en-US", 0x10, 6));
        for (at, to) in [(0, 9), (32, 7), (35, 1), (5, 0xff)] {
            let mut c = b;
            c[at] = to;
            assert_eq!(read(&c), None, "{at}");
        }
    }
}
