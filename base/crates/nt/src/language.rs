// SPDX-License-Identifier: MIT
//! 语言标签（Mac 给的「zh-Hans-CN」）换成 Windows 的语言号。号照公开文档「Windows Language Code Identifier (LCID) Reference」
//! （MS-LCID）和「Language Identifier Constants and Strings」。

/// en-US：认不得的语言用它（文档「User Interface Language Management」：没有的语言退到英语）
pub const ENGLISH: u16 = 0x0409;

/// 语言、文字或地区 → 号。同一种语言连着放，头一条是不带地区、地区没列时用的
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
    ("en", "JM", 0x2009),
    ("en", "029", 0x2409),
    ("en", "BZ", 0x2809),
    ("en", "TT", 0x2c09),
    ("en", "ZW", 0x3009),
    ("en", "PH", 0x3409),
    ("en", "HK", 0x3c09),
    ("en", "MY", 0x4409),
    ("ja", "JP", 0x0411),
    ("ko", "KR", 0x0412),
    ("de", "DE", 0x0407),
    ("de", "CH", 0x0807),
    ("de", "AT", 0x0c07),
    ("de", "LU", 0x1007),
    ("de", "LI", 0x1407),
    ("fr", "FR", 0x040c),
    ("fr", "BE", 0x080c),
    ("fr", "CA", 0x0c0c),
    ("fr", "CH", 0x100c),
    ("fr", "LU", 0x140c),
    ("fr", "MC", 0x180c),
    ("es", "ES", 0x0c0a),
    ("es", "MX", 0x080a),
    ("es", "AR", 0x2c0a),
    ("es", "CO", 0x240a),
    ("es", "CL", 0x340a),
    ("es", "GT", 0x100a),
    ("es", "CR", 0x140a),
    ("es", "PA", 0x180a),
    ("es", "DO", 0x1c0a),
    ("es", "VE", 0x200a),
    ("es", "PE", 0x280a),
    ("es", "EC", 0x300a),
    ("es", "UY", 0x380a),
    ("es", "PY", 0x3c0a),
    ("es", "BO", 0x400a),
    ("es", "SV", 0x440a),
    ("es", "HN", 0x480a),
    ("es", "NI", 0x4c0a),
    ("es", "PR", 0x500a),
    ("es", "US", 0x540a),
    ("es", "419", 0x580a),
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
    ("ar", "IQ", 0x0801),
    ("ar", "LY", 0x1001),
    ("ar", "DZ", 0x1401),
    ("ar", "MA", 0x1801),
    ("ar", "TN", 0x1c01),
    ("ar", "OM", 0x2001),
    ("ar", "YE", 0x2401),
    ("ar", "SY", 0x2801),
    ("ar", "JO", 0x2c01),
    ("ar", "LB", 0x3001),
    ("ar", "KW", 0x3401),
    ("ar", "BH", 0x3c01),
    ("ar", "QA", 0x4001),
    ("fa", "IR", 0x0429),
    ("hi", "IN", 0x0439),
    ("th", "TH", 0x041e),
    ("vi", "VN", 0x042a),
    ("id", "ID", 0x0421),
    ("ms", "MY", 0x043e),
    ("kk", "KZ", 0x043f),
];

/// `tag` 里的语言、文字、地区
fn parts(tag: &str) -> (&str, Option<&str>, Option<&str>) {
    let mut parts = tag.split(['-', '_']);
    let language = parts.next().unwrap_or_default();
    // BCP 47 §2.1：扩展语言可在文字前，地区只能是两个字母或三位数字。
    // 到扩展（u 等）或私用段（x）就停，不能把 u-ca-gregory 的 ca 当加拿大。
    let mut script = None;
    let mut region = None;
    for part in parts {
        match part.len() {
            3 if script.is_none() && part.as_bytes()[0].is_ascii_alphabetic() => continue,
            4 if script.is_none() => script = Some(part),
            2 | 3 => {
                region = Some(part);
                break;
            }
            _ => break,
        }
    }
    (language, script, region)
}

/// 没有自己语言号的英语地区叫什么（英文界面、地区中国的「en-CN」）：真 Windows 上这种用户的地区就是这个名字，
/// 国家、货币照地区的，编号是 LOCALE_CUSTOM_DEFAULT（`tools/nt-answers/userlocale.c`）。
/// 别的语言不这么答：只认语言号的程序看见这个编号会当英语，在美国用中文的人还是要号码是中文的
pub fn name_without_id(tag: &str) -> Option<String> {
    let (language, _, Some(region)) = parts(tag) else { return None };
    let listed = LANGUAGES.iter().any(|l| l.0 == "en" && l.1.eq_ignore_ascii_case(region));
    (language.eq_ignore_ascii_case("en") && !listed).then(|| format!("en-{}", region.to_ascii_uppercase()))
}

/// `tag`（文档「BCP 47」那种，`-` 或 `_` 隔开：语言、文字、地区，后两样可以没有）的语言号；没列的语言答 None。
/// 中文先看文字：「zh-Hant-CN」是繁体，但「zh-Hant-HK」照香港
pub fn language_id(tag: &str) -> Option<u16> {
    let (language, script, region) = parts(tag);
    let first = LANGUAGES.iter().position(|(l, ..)| l.eq_ignore_ascii_case(language))?;
    let (name, _, default) = LANGUAGES[first];
    let find = |part: &str| {
        LANGUAGES[first..].iter().take_while(|l| l.0 == name).find(|l| l.1.eq_ignore_ascii_case(part)).map(|l| l.2)
    };
    let by_region = region.and_then(find);
    if name == "zh" {
        // 繁体的地区只有台湾、香港、澳门，简体的只有大陆、新加坡：文字和地区对不上时听文字的
        let traditional = |id: u16| matches!(id, 0x0404 | 0x0c04 | 0x1404);
        if let Some(by_script) = script.and_then(find) {
            return Some(by_region.filter(|&id| traditional(id) == traditional(by_script)).unwrap_or(by_script));
        }
    }
    Some(by_region.unwrap_or(default))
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
        for (tag, name) in [
            ("en-CN", Some("en-CN")),
            ("en_cn", Some("en-CN")),
            ("en-Latn-CN-u-ca-gregory", Some("en-CN")),
            ("en-150", Some("en-150")),
            ("en-US", None),
            ("en-029", None),
            ("en", None),
            ("en-u-ca-gregory", None),
            ("zh-Hans-US", None),
            ("de-CN", None),
            ("tlh-CN", None),
        ] {
            assert_eq!(name_without_id(tag).as_deref(), name, "{tag}");
        }
        assert_eq!(language_id(""), None);
    }
}

#[cfg(test)]
mod daily {
    use super::*;

    // BCP 47 §2.1、§2.2.6 和 §2.2.7：扩展和私用段里的两三个字母不表示地区。
    #[test]
    fn extensions_are_not_regions() {
        for (tag, id) in [
            ("en-u-ca-gregory", 0x0409),
            ("fr-u-ca-buddhist", 0x040c),
            ("zh-x-hant", 0x0804),
            ("zh-Hant-x-hk", 0x0404),
            ("en-GB-u-ca-iso8601", 0x0809),
            ("zh-cmn-Hant-HK", 0x0c04),
        ] {
            assert_eq!(language_id(tag), Some(id), "{tag}");
        }
    }

    #[test]
    fn each_listed_tag_round_trips() {
        for &(language, part, id) in LANGUAGES {
            let tag = format!("{language}-{part}");
            assert_eq!(language_id(&tag), Some(id), "{tag}");
        }
    }

    // MS-LCID 的语言号表：有固定号码的地区要保留。
    #[test]
    fn regional_variants_keep_their_own_lcid() {
        for (tag, id) in [
            ("en-HK", 0x3c09),
            ("en_PH", 0x3409),
            ("en-MY", 0x4409),
            ("fr-LU", 0x140c),
            ("de-LI", 0x1407),
            ("es-419", 0x580a),
            ("es-US", 0x540a),
            ("es-PE", 0x280a),
            ("ar-MA", 0x1801),
        ] {
            assert_eq!(language_id(tag), Some(id), "{tag}");
        }
    }

    #[test]
    #[ignore = "只在比较前后时跑"]
    fn tag_cost() {
        use std::hint::black_box;
        let mut samples = [0; 9];
        for sample in &mut samples {
            let start = std::time::Instant::now();
            for _ in 0..50_000 {
                for tag in ["en-US", "zh-Hant-HK", "ja-JP", "fr-CA", "de-DE", "ko-KR", "es-419", "en-u-ca-gregory"] {
                    black_box(language_id(black_box(tag)));
                }
            }
            *sample = start.elapsed().as_nanos() / 400_000;
        }
        samples.sort_unstable();
        println!("每个语言标签（纳秒）{samples:?}");
    }
}
