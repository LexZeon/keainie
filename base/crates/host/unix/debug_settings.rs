// SPDX-License-Identifier: LGPL-2.1-or-later
// Wine 打日志的开关照什么开：替身（unix/ntdll_so.rs）管 Mac 那一侧的库，底座（src/unix.rs）管 Windows 那一侧的 dll，
// 两边都 include! 这一份。默认全关；`KEAINIE_BASE_VERBOSE` 打开时打 err、fixme；`WINEDEBUG` 照 Wine 的写法再开关。

/// `enum __wine_debug_class` 的次序
const CLASSES: [&str; 4] = ["fixme", "err", "warn", "trace"];

/// 没点名的频道开哪几类，点了名的频道各自开、关哪几类
pub struct Settings {
    pub all: u8,
    named: Vec<(String, bool, u8)>,
}

pub fn settings() -> &'static Settings {
    static SETTINGS: OnceLock<Settings> = OnceLock::new();
    SETTINGS.get_or_init(|| {
        let all = if std::env::var_os("KEAINIE_BASE_VERBOSE").is_some() { 0b11 } else { 0 };
        parse(&std::env::var("WINEDEBUG").unwrap_or_default(), all)
    })
}

fn parse(text: &str, mut all: u8) -> Settings {
    let mut named = Vec::new();
    for item in text.split(',') {
        let Some(at) = item.find(['+', '-']) else { continue };
        let (class, rest) = item.split_at(at);
        let bits = match CLASSES.iter().position(|c| *c == class) {
            Some(which) => 1 << which,
            None if class.is_empty() => 0b1111,
            None => continue,
        };
        let (on, name) = (rest.starts_with('+'), &rest[1..]);
        match name {
            "all" if on => all |= bits,
            "all" => all &= !bits,
            _ => named.push((name.to_owned(), on, bits)),
        }
    }
    Settings { all, named }
}

impl Settings {
    /// 这个频道开哪几类
    fn flags(&self, name: &str) -> u8 {
        let mut flags = self.all;
        for (_, on, bits) in self.named.iter().filter(|(n, _, _)| n == name) {
            flags = if *on { flags | bits } else { flags & !bits };
        }
        flags
    }
}
