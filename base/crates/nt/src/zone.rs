// SPDX-License-Identifier: LGPL-2.1-or-later
//! 时间和时区（里程碑 M5：kernel32 的 FileTimeToLocalFileTime 经 ntdll 的 RtlSystemTimeToLocalTime 拿第 3 类的偏差换本地时间；
//! GetTimeZoneInformation、GetDynamicTimeZoneInformation 拿第 44、102 类）。
//!
//! 结构照文档「TIME_ZONE_INFORMATION」「DYNAMIC_TIME_ZONE_INFORMATION」「SYSTEMTIME」：Bias（UTC 减本地，分钟）、StandardName[32]、
//! StandardDate、StandardBias、DaylightName[32]、DaylightDate、DaylightBias，动态的再接 TimeZoneKeyName[128]、DynamicDaylightTimeDisabled。
//! 日期是「哪个月第几个星期几」的写法：wYear 0，wDay 1～5，5 是最后一个（文档「TIME_ZONE_INFORMATION」的 StandardDate）。
//! 第 3 类文档说是不公开的 48 字节，字段的位置照真 Windows 的 `NtQuerySystemInformation/time_of_day_*`。
//! 时区的名字（Windows 自己的叫法，比如 China Standard Time）按 IANA 的名字查 [`names`]。没有名字时借来的 kernelbase 打不开
//! 注册表里 `Time Zones` 下面那个键，GetTimeZoneInformationForYear 就失败：不少程序当它不会失败（Rust 的 chrono 直接停掉程序），
//! 从名字找 IANA 时区的（ICU）也找不到。

mod names;

/// 第 3 类（SystemTimeOfDayInformation）
pub const SYSTEM_TIME_OF_DAY_INFORMATION: u32 = 3;
/// 第 44 类（SystemCurrentTimeZoneInformation）
pub const SYSTEM_CURRENT_TIME_ZONE_INFORMATION: u32 = 44;
/// 第 102 类（SystemDynamicTimeZoneInformation）
pub const SYSTEM_DYNAMIC_TIME_ZONE_INFORMATION: u32 = 102;

/// 第 3 类有多大
pub const TIME_OF_DAY_SIZE: usize = 0x30;
/// 文档「TIME_ZONE_INFORMATION」有多大
pub const ZONE_SIZE: usize = 0xac;
/// 文档「DYNAMIC_TIME_ZONE_INFORMATION」有多大
pub const DYNAMIC_ZONE_SIZE: usize = 0x1b0;

/// 一分钟有多少个 100 纳秒
const MINUTE: i64 = 600_000_000;

/// 一年里换一次时间的规则：几月、第几个（1～5，5 是最后一个）星期几（0 是星期天）、几点几分（换以前的本地时间）
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rule {
    pub month: u16,
    pub week: u16,
    pub weekday: u16,
    pub hour: u16,
    pub minute: u16,
}

impl Rule {
    /// 某一天换时间：几月几号、星期几、那个月有几天、几点几分。第几个照日子算，再往后 7 天出了这个月就是最后一个（5）
    pub fn on(month: u16, day: u16, weekday: u16, days_in_month: u16, hour: u16, minute: u16) -> Rule {
        let week = if day + 7 > days_in_month { 5 } else { (day - 1) / 7 + 1 };
        Rule { month, week, weekday, hour, minute }
    }

    /// 注册表 `TimeZoneInformation` 里的写法：年、月、第几个、时、分、秒、毫秒、星期几，各 2 字节
    /// （真 Windows 2025：柏林的 DaylightStart 是 `0000 0300 0500 0200 …`，和 SYSTEMTIME 的次序不一样）
    pub(crate) fn registry_bytes(&self) -> [u8; 16] {
        let mut b = [0u8; 16];
        for (i, v) in [0, self.month, self.week, self.hour, self.minute, 0, 0, self.weekday].iter().enumerate() {
            b[i * 2..i * 2 + 2].copy_from_slice(&v.to_le_bytes());
        }
        b
    }

    /// 文档「SYSTEMTIME」：年、月、星期几、日、时、分、秒、毫秒，各 2 字节
    fn bytes(&self) -> [u8; 16] {
        let mut b = [0u8; 16];
        for (i, v) in [0, self.month, self.weekday, self.week, self.hour, self.minute].iter().enumerate() {
            b[i * 2..i * 2 + 2].copy_from_slice(&v.to_le_bytes());
        }
        b
    }
}

/// 夏令时：比标准时间多多少（DaylightBias，分钟，一般是 -60）、什么时候开始、什么时候结束
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Daylight {
    pub bias: i32,
    pub starts: Rule,
    pub ends: Rule,
}

/// 这台机器的时区
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Zone {
    /// 标准时间的 UTC 减本地，分钟（Bias）
    pub bias: i32,
    /// 没有夏令时的是 None
    pub daylight: Option<Daylight>,
    /// 现在是不是夏令时
    pub in_daylight: bool,
    /// 注册表 `Time Zones` 下面的键名（TimeZoneKeyName），见 [`key_name`]
    pub key: &'static str,
}

/// IANA 的名字（Asia/Shanghai）换成 Windows 的（China Standard Time）。表里没有的照 `bias`（标准时间的 UTC 减本地，分钟）
/// 挑一个整点的：CLDR 给 Etc/GMT±N 的那个；没有整点的答 UTC
pub fn key_name(iana: &str, bias: i32) -> &'static str {
    let find =
        |name: &str| names::NAMES.iter().find(|(_, all)| all.split(' ').any(|one| one == name)).map(|(key, _)| *key);
    find(iana)
        // Etc/GMT+7 是比 UTC 晚 7 小时（POSIX 的正负号，和 Bias 同向）
        .or_else(|| find(&format!("Etc/GMT{:+}", bias / 60)).filter(|_| bias % 60 == 0 && bias != 0))
        .unwrap_or("UTC")
}

/// 标准时间、夏令时的英文叫法：注册表的 Std、Dlt。键名里有 Standard 的把它换成 Daylight，别的（UTC-02 这些）两个一样
fn english_names(key: &str) -> (String, String) {
    match key {
        "UTC" => ("Coordinated Universal Time".into(), "Coordinated Universal Time".into()),
        _ => (key.into(), key.replacen("Standard", "Daylight", 1)),
    }
}

impl Zone {
    /// 时区状态（文档「GetTimeZoneInformation」的返回值）：没有夏令时 0（TIME_ZONE_ID_UNKNOWN），标准时间 1，夏令时 2
    pub fn id(&self) -> u32 {
        match (self.daylight, self.in_daylight) {
            (None, _) => 0,
            (Some(_), false) => 1,
            (Some(_), true) => 2,
        }
    }

    /// 现在的 UTC 减本地，分钟
    pub fn current_bias(&self) -> i32 {
        match self.daylight {
            Some(d) if self.in_daylight => self.bias + d.bias,
            _ => self.bias,
        }
    }

    /// 文档「DYNAMIC_TIME_ZONE_INFORMATION」（前 0xac 字节就是「TIME_ZONE_INFORMATION」）。夏令时不关
    pub fn dynamic(&self) -> [u8; DYNAMIC_ZONE_SIZE] {
        let mut b = [0u8; DYNAMIC_ZONE_SIZE];
        b[0..4].copy_from_slice(&self.bias.to_le_bytes());
        // 三个名字：各留一个字放结尾的 0，长的截掉
        let mut put = |at: usize, room: usize, text: &str| {
            for (i, unit) in text.encode_utf16().take(room - 1).enumerate() {
                b[at + i * 2..at + i * 2 + 2].copy_from_slice(&unit.to_le_bytes());
            }
        };
        let (standard, daylight) = english_names(self.key);
        put(0x04, 32, &standard);
        put(0x58, 32, &daylight);
        put(0xac, 128, self.key);
        if let Some(d) = self.daylight {
            b[0x44..0x54].copy_from_slice(&d.ends.bytes());
            b[0x98..0xa8].copy_from_slice(&d.starts.bytes());
            b[0xa8..0xac].copy_from_slice(&d.bias.to_le_bytes());
        } else if standard != daylight {
            // 不过夏令时、名字里有「Standard」的地方，真 Windows 的 DaylightBias 照样是 -60（中国、印度；UTC、UTC-02 是 0）
            b[0xa8..0xac].copy_from_slice(&(-60i32).to_le_bytes());
        }
        b
    }
}

/// 第 3 类：开机时间、现在（1601 年起的 100 纳秒）、现在的偏差（100 纳秒）、时区状态，后面 20 字节是 0
pub fn time_of_day(boot: u64, now: u64, zone: &Zone) -> [u8; TIME_OF_DAY_SIZE] {
    let mut b = [0u8; TIME_OF_DAY_SIZE];
    b[0..8].copy_from_slice(&boot.to_le_bytes());
    b[8..16].copy_from_slice(&now.to_le_bytes());
    b[16..24].copy_from_slice(&(i64::from(zone.current_bias()) * MINUTE).to_le_bytes());
    b[24..28].copy_from_slice(&zone.id().to_le_bytes());
    b
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 美国东部：标准时间 UTC-5，三月第二个星期天 2 点开始、十一月第一个星期天 2 点结束（2026 年是 3 月 8 日、11 月 1 日）
    fn eastern(in_daylight: bool) -> Zone {
        Zone {
            bias: 300,
            daylight: Some(Daylight {
                bias: -60,
                starts: Rule::on(3, 8, 0, 31, 2, 0),
                ends: Rule::on(11, 1, 0, 30, 2, 0),
            }),
            in_daylight,
            key: "Eastern Standard Time",
        }
    }

    /// 从 `at` 起、最多 `room` 个字、以 0 结尾的
    fn text(b: &[u8], at: usize, room: usize) -> String {
        let units = b[at..at + room * 2].as_chunks::<2>().0.iter().map(|p| u16::from_le_bytes(*p));
        String::from_utf16_lossy(&units.take_while(|&u| u != 0).collect::<Vec<_>>())
    }

    #[test]
    fn iana_names_have_windows_names() {
        for (iana, bias, key) in [
            ("Asia/Shanghai", -480, "China Standard Time"),
            ("Asia/Singapore", -480, "Singapore Standard Time"),
            ("America/Los_Angeles", 480, "Pacific Standard Time"),
            ("Europe/Kyiv", -120, "FLE Standard Time"),
            ("Europe/Kiev", -120, "FLE Standard Time"),
            ("Asia/Kolkata", -330, "India Standard Time"),
            ("Etc/UTC", 0, "UTC"),
            ("Europe/London", 0, "GMT Standard Time"),
            // 表里没有的：整点的照偏差挑，挑不出来是 UTC
            ("Mars/Olympus", 420, "US Mountain Standard Time"),
            ("Mars/Olympus", -480, "Singapore Standard Time"),
            ("Mars/Olympus", 0, "UTC"),
            ("", 97, "UTC"),
        ] {
            assert_eq!(key_name(iana, bias), key, "{iana} {bias}");
        }
        // 每个 IANA 名字只在一行里；键名放得进 TimeZoneKeyName
        let all: Vec<&str> = names::NAMES.iter().flat_map(|(_, all)| all.split(' ')).collect();
        assert_eq!(all.iter().collect::<std::collections::BTreeSet<_>>().len(), all.len());
        assert!(names::NAMES.iter().all(|(key, _)| key.encode_utf16().count() < 32), "名字放得进 StandardName");
    }

    #[test]
    fn the_names_are_filled_in() {
        let b = eastern(true).dynamic();
        assert_eq!(text(&b, 0x04, 32), "Eastern Standard Time");
        assert_eq!(text(&b, 0x58, 32), "Eastern Daylight Time");
        assert_eq!(text(&b, 0xac, 128), "Eastern Standard Time");
        let b = Zone { bias: 0, daylight: None, in_daylight: false, key: "UTC" }.dynamic();
        assert_eq!((text(&b, 0x04, 32).as_str(), text(&b, 0xac, 128).as_str()), ("Coordinated Universal Time", "UTC"));
    }

    #[test]
    fn rules_count_the_week_and_the_last_one() {
        assert_eq!(Rule::on(3, 8, 0, 31, 2, 0).week, 2);
        assert_eq!(Rule::on(11, 1, 0, 30, 2, 0).week, 1);
        // 欧洲：三月最后一个星期天（2026 年是 29 日，2029 年是 25 日，都是 5）
        assert_eq!(Rule::on(3, 29, 0, 31, 1, 0).week, 5);
        assert_eq!(Rule::on(3, 25, 0, 31, 1, 0).week, 5);
        assert_eq!(Rule::on(3, 24, 0, 31, 1, 0).week, 4);
    }

    #[test]
    fn zones_are_laid_out_like_the_documents() {
        let b = eastern(true).dynamic();
        assert_eq!(i32::from_le_bytes(b[0..4].try_into().unwrap()), 300);
        // StandardDate：十一月第一个星期天 2 点
        let word = |at: usize| u16::from_le_bytes([b[at], b[at + 1]]);
        assert_eq!([0x44, 0x46, 0x48, 0x4a, 0x4c].map(&word), [0, 11, 0, 1, 2]);
        // DaylightDate：三月第二个星期天 2 点；DaylightBias -60
        assert_eq!([0x98, 0x9a, 0x9c, 0x9e, 0xa0].map(&word), [0, 3, 0, 2, 2]);
        assert_eq!(i32::from_le_bytes(b[0xa8..0xac].try_into().unwrap()), -60);
        // 没有夏令时的：两个日期都是 0（中国 UTC+8 是 -480）
        let china = Zone { bias: -480, daylight: None, in_daylight: false, key: "China Standard Time" };
        let b = china.dynamic();
        assert_eq!(i32::from_le_bytes(b[0..4].try_into().unwrap()), -480);
        assert!(b[0x44..0x58].iter().chain(&b[0x98..0xa8]).all(|&x| x == 0));
    }

    #[test]
    fn time_of_day_carries_the_current_bias() {
        let b = time_of_day(10, 20, &eastern(true));
        let long = |at: usize| i64::from_le_bytes(b[at..at + 8].try_into().unwrap());
        assert_eq!([long(0), long(8), long(16)], [10, 20, 240 * MINUTE]);
        assert_eq!(u32::from_le_bytes(b[24..28].try_into().unwrap()), 2);
        assert_eq!(long(16) / MINUTE, i64::from(eastern(false).current_bias()) - 60);
        assert_eq!(eastern(false).id(), 1);
        assert_eq!(Zone { bias: -480, daylight: None, in_daylight: false, key: "" }.id(), 0);
        assert!(b[28..].iter().all(|&x| x == 0));
    }

    /// 真 Windows 设成这几个时区以后问回来的名字和 DaylightBias（windows-2022、2025 一样）
    #[test]
    fn a_zone_without_daylight_time_still_names_one() {
        let zone = |key| Zone { bias: 0, daylight: None, in_daylight: false, key }.dynamic();
        for (key, standard, daylight, bias) in [
            ("China Standard Time", "China Standard Time", "China Daylight Time", -60),
            ("India Standard Time", "India Standard Time", "India Daylight Time", -60),
            ("UTC-02", "UTC-02", "UTC-02", 0),
            ("UTC", "Coordinated Universal Time", "Coordinated Universal Time", 0),
        ] {
            let b = zone(key);
            assert_eq!((text(&b, 4, 32), text(&b, 0x58, 32)), (standard.into(), daylight.into()), "{key}");
            assert_eq!(b[0xa8..0xac], i32::to_le_bytes(bias), "{key}");
        }
    }
}
