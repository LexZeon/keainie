//! 钉死版本的官方 Wine macOS 构建。
//!
//! 来源：WineHQ 维基（gitlab.winehq.org/wine/wine/-/wikis/MacOS）推荐的 Homebrew 官方包，
//! 它的下载地址指向 Gcenx/macOS_Wine_builds 的 GitHub 发布页（包里注明这些是新维护者的包，以后会并入 WineHQ）。
//! Homebrew 那几个包已在 2026-09-01 因过不了 Gatekeeper 检查被停用，所以 Keainie 直接从同一个发布页下载。
//! sha256 取自 GitHub 发布页给出的校验和；stable 的值与 Homebrew 包里写的一致。
//! 升级版本时：改这里、在真机上跑通 `env create` 和一个 x64 程序，再提交。没测过的版本不要设成默认。

pub struct Pin {
    pub id: &'static str,
    pub version: &'static str,
    pub url: &'static str,
    pub sha256: &'static str,
    pub size_bytes: u64,
    pub note: &'static str,
}

pub const DEFAULT: &str = "wine-stable-11.0_1";

pub const PINS: &[Pin] = &[
    Pin {
        id: "wine-stable-11.0_1",
        version: "11.0_1",
        url: "https://github.com/Gcenx/macOS_Wine_builds/releases/download/11.0_1/wine-stable-11.0_1-macos-x64.tar.xz",
        sha256: "b50dc50ec7f41d58b115a6b685d4d1315ba3c797bd3aa0f49213f2703cb82388",
        size_bytes: 185_303_032,
        note: "Wine 稳定版",
    },
    Pin {
        id: "wine-devel-11.23",
        version: "11.23",
        url: "https://github.com/Gcenx/macOS_Wine_builds/releases/download/11.23/wine-devel-11.23-macos-x64.tar.xz",
        sha256: "65b8b5c9a3efce2c9048e3f1210d2e16800266fd641b4ed608a74332fad23a40",
        size_bytes: 225_802_776,
        note: "Wine 开发版：更新，对新游戏可能更好，未经长期验证",
    },
];

pub fn find(id: &str) -> Option<&'static Pin> {
    PINS.iter().find(|p| p.id == id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pins_are_well_formed() {
        assert!(find(DEFAULT).is_some());
        for p in PINS {
            assert!(p.url.starts_with("https://github.com/Gcenx/macOS_Wine_builds/releases/download/"), "{}", p.id);
            assert_eq!(p.sha256.len(), 64);
            assert!(p.sha256.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()));
            assert!(p.id.ends_with(p.version));
            keainie_core::paths::validate_name(p.id).unwrap();
        }
    }
}
