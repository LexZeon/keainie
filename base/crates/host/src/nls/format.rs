// SPDX-License-Identifier: LGPL-2.1-or-later
//! Unicode UTS #35 的日期、数字和货币。宿主界面跟随选中的语言和地区，
//! 不覆盖 Windows 的区域设置。程序自己的 ICU 另用随包的 CLDR，见 ADR 0374。
use std::ffi::{c_char, CStr, CString};

unsafe extern "C" {
    fn keainie_format(tag: *const c_char, kind: u32, value: i64, scale: u32, out: *mut c_char, capacity: usize)
        -> bool;
}

/// 日期从 1970-01-01 起按天算。数值是十进制定点数，例如 12345 和 2 表示 123.45。
pub enum Value {
    Day(i32),
    Number(i64, u8),
    Currency(i64, u8),
}

impl Value {
    /// 传 BCP 47 地区标签，货币使用该地区的本币。无地区的标签不推断币种。
    pub fn display(self, locale: &str) -> Option<String> {
        let (kind, value, scale) = match self {
            Self::Day(days) => (0, i64::from(days) * 86400, 0),
            Self::Number(n, scale) => (1, n, scale),
            Self::Currency(n, scale) => (2, n, scale),
        };
        if scale > 18
            || locale.is_empty()
            || locale.len() > 128
            || !locale.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
        {
            return None;
        }
        let tag = CString::new(locale.replace('-', "_").to_ascii_lowercase()).ok()?;
        let mut out = [0; 512];
        // 安全：两个缓冲区都活到同步返回。getCString 成功才读，最多读到缓冲区末尾。
        if !unsafe { keainie_format(tag.as_ptr(), kind, value, scale.into(), out.as_mut_ptr(), out.len()) } {
            return None;
        }
        // 安全：getCString 成功保证末尾有 0。
        Some(unsafe { CStr::from_ptr(out.as_ptr()) }.to_str().ok()?.to_owned())
    }
}

pub(crate) fn count(n: impl TryInto<i64> + Copy + ToString) -> String {
    n.try_into().ok().and_then(|n| Value::Number(n, 0).display(crate::texts::locale())).unwrap_or_else(|| n.to_string())
}

#[cfg(test)]
mod tests {
    use super::Value::*;

    #[test]
    fn cldr_examples() {
        // tools/nt-answers/lang.c 从随包 ICU 79.1 读的 CLDR 49，含不换行空格和方向标记。
        let samples = include_str!("../../../../../tools/nt-answers/lang/cldr49.tsv");
        let mut languages = std::collections::BTreeSet::new();
        let mut differences = Vec::new();
        for row in samples.lines().skip(1) {
            let fields = row.split('\t').collect::<Vec<_>>();
            assert_eq!(fields.len(), 7);
            let locale = fields[1].replace('_', "-");
            assert!(languages.insert(fields[0]));
            for (value, index) in [
                (Day(19782), 2),
                (Number(1234567891, 3), 4),
                (Currency(-1234567891, 3), 5),
                (Currency(1234567891, 3), 6),
            ] {
                let actual = value.display(&locale);
                // 福林写不写小数，苹果的旧系统（GitHub 上的 macOS）和 CLDR 49 不一样，两种都是苹果自己答的
                let older = fields[index].replace("568\u{a0}Ft", "567,89\u{a0}Ft");
                if ![fields[index], &older].contains(&actual.as_deref().unwrap_or_default()) {
                    differences.push(format!("{locale} 第 {} 栏 {actual:?}，CLDR {:?}", index + 1, fields[index]));
                }
            }
        }
        assert_eq!(languages, crate::texts::BUNDLED.map(|(lang, _)| lang).into_iter().collect());
        assert!(differences.is_empty(), "{}", differences.join("\n"));
        assert_eq!(Currency(1, 0).display("en"), None);
        assert_eq!(Number(1, 255).display("en-US"), None);
        assert_eq!(Day(0).display("ar\0EG"), None);
    }
}
