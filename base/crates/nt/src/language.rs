// SPDX-License-Identifier: MIT
//! 语言标签（Mac 给的「zh-Hans-CN」）换成 Windows 的语言号。号照公开文档「Windows Language Code Identifier (LCID) Reference」
//! （MS-LCID）和「Language Identifier Constants and Strings」。

/// en-US：认不得的语言用它（文档「User Interface Language Management」：没有的语言退到英语）
pub const ENGLISH: u16 = 0x0409;

/// 语言、文字或地区 → 号。同一种语言头一条是不带地区、地区没列时用的
const LANGUAGES: &[(&str, &str, u16)] = &[
    ("zh", "Hans", 0x0804),
    ("zh", "Hant", 0x0404),
    ("zh", "CN", 0x0804),
    ("zh", "TW", 0x0404),
    ("zh", "HK", 0x0c04),
    ("zh", "MO", 0x1404),
    ("zh", "SG", 0x1004),
    ("yue", "HK", 0x0c04),
    ("en", "US", 0x0409),
    ("en", "GB", 0x0809),
    ("en", "AU", 0x0c09),
    ("en", "CA", 0x1009),
    ("en", "NZ", 0x1409),
    ("en", "IE", 0x1809),
    ("en", "ZA", 0x1c09),
    ("en", "IN", 0x4009),
    ("en", "SG", 0x4809),
    ("ja", "JP", 0x0411),
    ("ko", "KR", 0x0412),
    ("de", "DE", 0x0407),
    ("de", "CH", 0x0807),
    ("de", "AT", 0x0c07),
    ("fr", "FR", 0x040c),
    ("fr", "BE", 0x080c),
    ("fr", "CA", 0x0c0c),
    ("fr", "CH", 0x100c),
    ("es", "ES", 0x0c0a),
    ("es", "MX", 0x080a),
    ("es", "AR", 0x2c0a),
    ("es", "CO", 0x240a),
    ("es", "CL", 0x340a),
    ("pt", "BR", 0x0416),
    ("pt", "PT", 0x0816),
    ("it", "IT", 0x0410),
    ("it", "CH", 0x0810),
    ("nl", "NL", 0x0413),
    ("nl", "BE", 0x0813),
    ("ru", "RU", 0x0419),
    ("uk", "UA", 0x0422),
    ("be", "BY", 0x0423),
    ("pl", "PL", 0x0415),
    ("cs", "CZ", 0x0405),
    ("sk", "SK", 0x041b),
    ("sl", "SI", 0x0424),
    ("hr", "HR", 0x041a),
    ("hu", "HU", 0x040e),
    ("ro", "RO", 0x0418),
    ("bg", "BG", 0x0402),
    ("el", "GR", 0x0408),
    ("tr", "TR", 0x041f),
    ("sv", "SE", 0x041d),
    ("da", "DK", 0x0406),
    ("fi", "FI", 0x040b),
    ("nb", "NO", 0x0414),
    ("no", "NO", 0x0414),
    ("nn", "NO", 0x0814),
    ("is", "IS", 0x040f),
    ("et", "EE", 0x0425),
    ("lv", "LV", 0x0426),
    ("lt", "LT", 0x0427),
    ("ca", "ES", 0x0403),
    ("eu", "ES", 0x042d),
    ("gl", "ES", 0x0456),
    ("he", "IL", 0x040d),
    ("ar", "SA", 0x0401),
    ("ar", "EG", 0x0c01),
    ("ar", "AE", 0x3801),
    ("fa", "IR", 0x0429),
    ("hi", "IN", 0x0439),
    ("th", "TH", 0x041e),
    ("vi", "VN", 0x042a),
    ("id", "ID", 0x0421),
    ("ms", "MY", 0x043e),
    ("kk", "KZ", 0x043f),
];

/// `tag`（文档「BCP 47」那种，`-` 或 `_` 隔开：语言、文字、地区，后两样可以没有）的语言号；没列的语言答 None。
/// 中文先看文字：「zh-Hant-CN」是繁体，但「zh-Hant-HK」照香港
pub fn language_id(tag: &str) -> Option<u16> {
    let mut parts = tag.split(['-', '_']);
    let language = parts.next()?.to_ascii_lowercase();
    let rest: Vec<&str> = parts.collect();
    let mine = || LANGUAGES.iter().filter(|(l, ..)| *l == language);
    let find = |part: &str| mine().find(|(_, p, _)| p.eq_ignore_ascii_case(part)).map(|l| l.2);
    let script = rest.iter().find(|p| p.len() == 4).copied();
    let region = rest.iter().find(|p| p.len() == 2 || p.len() == 3).copied();
    let by_region = region.and_then(find);
    if language == "zh" {
        // 繁体的地区只有台湾、香港、澳门，简体的只有大陆、新加坡：文字和地区对不上时听文字的
        let traditional = |id: u16| matches!(id, 0x0404 | 0x0c04 | 0x1404);
        if let Some(by_script) = script.and_then(find) {
            return Some(by_region.filter(|&id| traditional(id) == traditional(by_script)).unwrap_or(by_script));
        }
    }
    by_region.or_else(|| mine().next().map(|l| l.2))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_become_language_ids() {
        for (tag, id) in [
            ("zh-Hans-CN", 0x0804),
            ("zh-Hans", 0x0804),
            ("zh_CN", 0x0804),
            ("zh-Hans-US", 0x0804),
            ("zh-Hant-CN", 0x0404),
            ("zh-Hant-TW", 0x0404),
            ("zh-Hant-HK", 0x0c04),
            ("zh", 0x0804),
            ("en-US", 0x0409),
            ("en-CN", 0x0409),
            ("en-GB", 0x0809),
            ("ja", 0x0411),
            ("pt-PT", 0x0816),
            ("pt", 0x0416),
            ("DE-de", 0x0407),
        ] {
            assert_eq!(language_id(tag), Some(id), "{tag}");
        }
        assert_eq!(language_id("tlh"), None);
        assert_eq!(language_id(""), None);
    }
}
