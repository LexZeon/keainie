// SPDX-License-Identifier: LGPL-2.1-or-later
//! 这台 Mac 的时区换成 [`base_nt::zone::Zone`]：照 Mac 的 localtime_r（POSIX「localtime」：tm_gmtoff 是本地减 UTC 的秒数、
//! tm_isdst 是不是夏令时）在今年里找换时间的两刻。每天看一次，变了再二分到秒

use base_nt::zone::{key_name, Daylight, Rule, Zone};

/// 这一刻（1970 年起的秒）的本地减 UTC 秒数、是不是夏令时
fn local(at: i64) -> (i64, bool) {
    let t = at as libc::time_t;
    // 安全：tm 全 0 是合法的值；localtime_r 只写它
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    // 安全：两个指针都指着活着的值
    if unsafe { libc::localtime_r(&t, &mut tm) }.is_null() {
        return (0, false);
    }
    (tm.tm_gmtoff, tm.tm_isdst > 0)
}

/// 这一刻按 UTC 拆开：年、月（1～12）、日、星期几（0 是星期天）、时、分
fn fields(at: i64) -> (i32, u16, u16, u16, u16, u16) {
    let t = at as libc::time_t;
    // 安全：同上
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    // 安全：同上
    unsafe { libc::gmtime_r(&t, &mut tm) };
    (tm.tm_year + 1900, tm.tm_mon as u16 + 1, tm.tm_mday as u16, tm.tm_wday as u16, tm.tm_hour as u16, tm.tm_min as u16)
}

fn days_in_month(year: i32, month: u16) -> u16 {
    match month {
        2 if (year % 4 == 0 && year % 100 != 0) || year % 400 == 0 => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// 换时间那一刻按换以前的本地时间写成规则
fn rule(at: i64, before: i64) -> Rule {
    let (year, month, day, weekday, hour, minute) = fields(at + before);
    Rule::on(month, day, weekday, days_in_month(year, month), hour, minute)
}

/// 这台 Mac 的时区叫什么（IANA 的名字）：照 `man tzset`，先看环境变量 TZ（开头的冒号不算），没有就看 /etc/localtime
/// 指着时区库里的哪个文件。认不出来答空的
fn iana_name() -> String {
    let from_path = |path: &str| path.split_once("/zoneinfo/").map(|(_, name)| name.to_owned());
    if let Some(tz) = std::env::var("TZ").ok().filter(|tz| !tz.is_empty()) {
        let tz = tz.trim_start_matches(':');
        return from_path(tz).unwrap_or_else(|| tz.to_owned());
    }
    std::fs::read_link("/etc/localtime").ok().and_then(|to| from_path(to.to_str()?)).unwrap_or_default()
}

// POSIX localtime_r、微软 DYNAMIC_TIME_ZONE_INFORMATION。装载器先问第 102 类，
// 紧接着为 TimeZoneInformation 再问一次。只共享启动这一小段，时区、年份、
// 当下的偏差和夏令时状态每次都问，跨了换钟那一秒也不能答旧的。
#[derive(Clone, PartialEq, Eq)]
struct Sample {
    year: i32,
    name: String,
    local: (i64, bool),
}

impl Sample {
    fn at(now: i64) -> Self {
        Self { year: fields(now).0, name: iana_name(), local: local(now) }
    }
}

struct First {
    when: std::time::Instant,
    sample: Sample,
    zone: Zone,
}

impl First {
    fn reuse(&self, sample: &Sample, age: std::time::Duration) -> Option<Zone> {
        (age.as_secs() == 0 && self.sample == *sample).then_some(self.zone)
    }
}

/// ADR 0162。按日找规则和装入 DLL 互不依赖。只开一次，开不成就在第一次问时算。
#[cfg(target_arch = "x86_64")]
pub(crate) fn prepare() {
    let _ = std::thread::Builder::new().spawn(|| {
        current((crate::calls::now() / 10_000_000) as i64 - 11_644_473_600);
    });
}

/// 现在（1970 年起的秒）的时区。OnceLock 只管第一次按日查表，里面不调程序。
pub fn current(now: i64) -> Zone {
    static FIRST: std::sync::OnceLock<First> = std::sync::OnceLock::new();
    let sample = Sample::at(now);
    let first = FIRST.get_or_init(|| First {
        when: std::time::Instant::now(),
        zone: scan(now, &sample),
        sample: sample.clone(),
    });
    first.reuse(&sample, first.when.elapsed()).unwrap_or_else(|| scan(now, &sample))
}

fn scan(now: i64, sample: &Sample) -> Zone {
    let (offset, in_daylight) = sample.local;
    // 今年 1 月 1 日 0 点（UTC）起，每天看一次，看到明年 1 月 1 日
    let year = sample.year;
    let start = now - (now.rem_euclid(86_400)) - 86_400 * i64::from(day_of_year(now) - 1);
    let days = if (year % 4 == 0 && year % 100 != 0) || year % 400 == 0 { 366 } else { 365 };
    let mut changes = Vec::new();
    let mut before = local(start);
    for day in 1..=days {
        let at = start + day * 86_400;
        let after = local(at);
        if after != before {
            let (mut low, mut high) = (at - 86_400, at);
            while high - low > 1 {
                let mid = low + (high - low) / 2;
                if local(mid) == before {
                    low = mid;
                } else {
                    high = mid;
                }
            }
            changes.push((high, before, after));
        }
        before = after;
    }
    let starts = changes.iter().find(|(_, from, to)| !from.1 && to.1);
    let ends = changes.iter().find(|(_, from, to)| from.1 && !to.1);
    let named = |bias: i32| key_name(&sample.name, bias);
    match (starts, ends) {
        (Some(&(on, standard, daylight)), Some(&(off, _, _))) => Zone {
            bias: -(standard.0 / 60) as i32,
            daylight: Some(Daylight {
                bias: -((daylight.0 - standard.0) / 60) as i32,
                starts: rule(on, standard.0),
                ends: rule(off, daylight.0),
            }),
            in_daylight,
            key: named(-(standard.0 / 60) as i32),
        },
        _ => {
            let bias = -(offset / 60) as i32;
            Zone { bias, daylight: None, in_daylight: false, key: named(bias) }
        }
    }
}

/// 这一刻（UTC）是一年里的第几天，从 1 起
fn day_of_year(at: i64) -> i32 {
    let t = at as libc::time_t;
    // 安全：同上
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    // 安全：同上
    unsafe { libc::gmtime_r(&t, &mut tm) };
    tm.tm_yday + 1
}

#[cfg(test)]
mod tests {
    // DYNAMIC_TIME_ZONE_INFORMATION：换年、换同偏差的时区、换钟或只换夏令时标志都得重算。
    #[test]
    fn only_share_the_same_startup_rules() {
        use super::{First, Sample, Zone};
        use std::time::{Duration, Instant};
        let zone = Zone { bias: 0, daylight: None, in_daylight: false, key: "UTC" };
        let same = || Sample { year: 2026, name: "UTC".into(), local: (0, false) };
        let first = First { when: Instant::now(), sample: same(), zone };
        assert_eq!(first.reuse(&same(), Duration::from_millis(999)), Some(zone));
        assert_eq!(first.reuse(&same(), Duration::from_secs(1)), None);
        for changed in [
            Sample { year: 2027, ..same() },
            Sample { name: "Europe/London".into(), ..same() },
            Sample { local: (3600, false), ..same() },
            Sample { local: (0, true), ..same() },
        ] {
            assert_eq!(first.reuse(&changed, Duration::ZERO), None);
        }
    }

    #[test]
    fn this_machine_has_a_sensible_zone() {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64;
        let zone = super::current(now);
        // 时区偏差在 ±14 小时以内、是 15 分钟的倍数；有夏令时的两条规则在不同的月
        assert!(zone.bias.abs() <= 14 * 60 && zone.bias % 15 == 0, "{zone:?}");
        if let Some(d) = zone.daylight {
            assert_ne!(d.starts.month, d.ends.month);
            assert!((1..=5).contains(&d.starts.week) && (1..=5).contains(&d.ends.week));
        }
    }

    /// 带 TZ 跑时看几个已知的时区（文档「TIME_ZONE_INFORMATION」的写法：几月、第几个星期几、几点）；没带的什么都不查
    #[test]
    fn known_zones_have_their_rules() {
        use base_nt::zone::{Daylight, Rule};
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64;
        let zone = super::current(now);
        let rule = |month, week, hour| Rule { month, week, weekday: 0, hour, minute: 0 };
        let expected = match std::env::var("TZ").as_deref() {
            Ok("America/New_York") => (300, Some(Daylight { bias: -60, starts: rule(3, 2, 2), ends: rule(11, 1, 2) })),
            Ok("Europe/London") => (0, Some(Daylight { bias: -60, starts: rule(3, 5, 1), ends: rule(10, 5, 2) })),
            Ok("Australia/Sydney") => (-600, Some(Daylight { bias: -60, starts: rule(10, 1, 2), ends: rule(4, 1, 3) })),
            Ok("Asia/Kolkata") => (-330, None),
            _ => return,
        };
        assert_eq!((zone.bias, zone.daylight), expected);
    }
}
