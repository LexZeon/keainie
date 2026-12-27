//! 钉死版本的 Wine 运行时：Gcenx 构建（社区维护的上游 Wine macOS 构建），以及 Keainie 自建的 Wine（见下面 `deps_from`）。
//!
//! 来源：WineHQ 维基（gitlab.winehq.org/wine/wine/-/wikis/MacOS）推荐的 Homebrew 包（wine-stable 等），
//! 它的下载地址指向 Gcenx/macOS_Wine_builds 的 GitHub 发布页（包里注明这些是新维护者的包，以后会推回 WineHQ）。
//! 那个仓库自称「WineHQ 的 macOS 包」，实际由 Gcenx 个人维护、不是 WineHQ 自己发布的，所以这里叫「Gcenx 构建」，
//! 不叫官方（B57，ADR 0064）。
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
    /// Keainie 自建的 Wine 只发布我们自己从 LGPL 源码编出来的部分，不重新分发第三方依赖库（gnutls、freetype、
    /// MoltenVK 等）。安装时从这里指定的 Gcenx 构建里把 `lib/*.dylib` 复制过来（没装就先装上）。Gcenx 构建为 `None`。
    pub deps_from: Option<&'static str>,
}

/// Gcenx 构建的下载地址前缀。
pub const GCENX_PREFIX: &str = "https://github.com/Gcenx/macOS_Wine_builds/releases/download/";
/// Keainie 自建 Wine 的下载地址前缀（CI 推送 `wine-cx*` 标签时发布，见 .github/workflows/wine.yml）。
pub const KEAINIE_PREFIX: &str = "https://github.com/LexZeon/keainie/releases/download/wine-cx";
/// 底座（Keainie 自己写的运行时，见 base/）的下载地址前缀。一包齐全，不从别处取依赖库；附件见 [`crate::addons`]。
pub const BASE_PREFIX: &str = "https://github.com/LexZeon/keainie/releases/download/keainie-base-";

/// 默认运行时：Keainie Wine（DXMT + msync，ADR 0013、0016；k2 起 32 位部分用 SSE 做浮点，ADR 0023；
/// k3 起带 winegstreamer，装上 GStreamer 组件就能放视频，ADR 0027；k4 起 Chromium 程序的窗口不再是黑的，ADR 0035；
/// k5 起有 Windows 任务栏（ADR 0037）、按环境设 Windows 用户名（ADR 0039）、简单的 D3D12 程序能跑（ADR 0042）；
/// k6 起 Chromium 程序按 exe 旁边的特征文件认、多 23 个内核接口，ADR 0115；k7 起看得见的地方没有 CrossOver 字样，ADR 0124；
/// k8 起窗口等第一张画面到了才露出来，Steam 的菜单不闪黑，B124；
/// k9 起删文件夹、改名碰到 Mac 的链接只动链接本身，全新环境里头一次开火狐有反应、打得进字）。
/// 装它时会先装好它依赖的 Gcenx 构建。已有环境不会自动换到新版本，用 `env set --runtime` 换。
pub const DEFAULT: &str = "keainie-wine-cx26.3.0-k9";

pub const PINS: &[Pin] = &[
    Pin {
        id: "wine-stable-11.0_1",
        version: "11.0_1",
        url: "https://github.com/Gcenx/macOS_Wine_builds/releases/download/11.0_1/wine-stable-11.0_1-macos-x64.tar.xz",
        sha256: "b50dc50ec7f41d58b115a6b685d4d1315ba3c797bd3aa0f49213f2703cb82388",
        size_bytes: 185_303_032,
        note: "Wine 稳定版",
        deps_from: None,
    },
    Pin {
        id: "wine-devel-11.23",
        version: "11.23",
        url: "https://github.com/Gcenx/macOS_Wine_builds/releases/download/11.23/wine-devel-11.23-macos-x64.tar.xz",
        sha256: "65b8b5c9a3efce2c9048e3f1210d2e16800266fd641b4ed608a74332fad23a40",
        size_bytes: 225_802_776,
        note: "Wine 开发版：更新，对新游戏可能更好，未经长期验证",
        deps_from: None,
    },
    Pin {
        id: "keainie-wine-cx26.3.0-k1",
        version: "cx26.3.0-k1",
        url: "https://github.com/LexZeon/keainie/releases/download/wine-cx26.3.0-k1/keainie-wine-cx26.3.0-k1.tar.xz",
        sha256: "8ab2d39666b0e71be6ec1b2ed023b117dc154d0b3ca104803485d51a39b2d410",
        size_bytes: 78_252_952,
        note: "Keainie Wine：从 CrossOver 26.3.0 的 LGPL 源码自建（基于 Wine 11.0），支持 DXMT（D3D10/11 → Metal）和 msync",
        deps_from: Some("wine-stable-11.0_1"),
    },
    Pin {
        id: "keainie-wine-cx26.3.0-k2",
        version: "cx26.3.0-k2",
        url: "https://github.com/LexZeon/keainie/releases/download/wine-cx26.3.0-k2/keainie-wine-cx26.3.0-k2.tar.xz",
        sha256: "a49bf7f618a9b79156b82887b8eeadc7c82d1942de7c66a4e91d8f8b27fd10c7",
        size_bytes: 78_609_360,
        note: "Keainie Wine：从 CrossOver 26.3.0 的 LGPL 源码自建（基于 Wine 11.0），支持 DXMT（D3D10/11 → Metal）和 msync；\
               32 位部分用 SSE 做浮点（老游戏常用的 d3dx9、msvcrt 数学函数快几十到几百倍）",
        deps_from: Some("wine-stable-11.0_1"),
    },
    Pin {
        id: "keainie-wine-cx26.3.0-k3",
        version: "cx26.3.0-k3",
        url: "https://github.com/LexZeon/keainie/releases/download/wine-cx26.3.0-k3/keainie-wine-cx26.3.0-k3.tar.xz",
        sha256: "107dcd63bad9b78d7358fd942bbb8c0cb3e07fdd9bdd431e75706f9a21f958f5",
        size_bytes: 78_953_480,
        note: "Keainie Wine：从 CrossOver 26.3.0 的 LGPL 源码自建（基于 Wine 11.0），支持 DXMT（D3D10/11 → Metal）和 msync；\
               32 位部分用 SSE 做浮点；带 winegstreamer（装上 GStreamer 组件后能放游戏里的视频）",
        deps_from: Some("wine-stable-11.0_1"),
    },
    Pin {
        id: "keainie-wine-cx26.3.0-k4",
        version: "cx26.3.0-k4",
        url: "https://github.com/LexZeon/keainie/releases/download/wine-cx26.3.0-k4/keainie-wine-cx26.3.0-k4.tar.xz",
        sha256: "dc03153ed5d33566e40b681adfd059873046f45b3355177185ccffb9bd0b8e5c",
        size_bytes: 78_958_520,
        note: "Keainie Wine：从 CrossOver 26.3.0 的 LGPL 源码自建（基于 Wine 11.0），支持 DXMT（D3D10/11 → Metal）和 msync；\
               32 位部分用 SSE 做浮点；带 winegstreamer；Steam 等 Chromium 做界面的程序窗口不再是黑的",
        deps_from: Some("wine-stable-11.0_1"),
    },
    Pin {
        id: "keainie-wine-cx26.3.0-k5",
        version: "cx26.3.0-k5",
        url: "https://github.com/LexZeon/keainie/releases/download/wine-cx26.3.0-k5/keainie-wine-cx26.3.0-k5.tar.xz",
        sha256: "c9a31fbe8c33ec7a3177a765cc268d3d6fe4650f6dc1215dae202480e11e1c02",
        size_bytes: 78_953_060,
        note: "Keainie Wine：从 CrossOver 26.3.0 的 LGPL 源码自建（基于 Wine 11.0），支持 DXMT（D3D10/11 → Metal）和 msync；\
               32 位部分用 SSE 做浮点；带 winegstreamer；Chromium 程序窗口不黑；有 Windows 任务栏、可以按环境设 Windows 用户名、\
               简单的 D3D12 程序能跑（图形后端用 wined3d）",
        deps_from: Some("wine-stable-11.0_1"),
    },
    Pin {
        id: "keainie-wine-cx26.3.0-k6",
        version: "cx26.3.0-k6",
        url: "https://github.com/LexZeon/keainie/releases/download/wine-cx26.3.0-k6/keainie-wine-cx26.3.0-k6.tar.xz",
        sha256: "e6df4594423bcd1180806ab7b6e1a868b1b5d5291b3e21608748b4374108c44d",
        size_bytes: 78_967_260,
        note: "Keainie Wine：从 CrossOver 26.3.0 的 LGPL 源码自建（基于 Wine 11.0），在 k5 的基础上：Chromium 程序按 exe 旁边的特征文件认，\
               命令行里有 \" -- \" 时也不黑屏；带上游 Wine 移植来的 23 个内核接口（驱动用；还残留 CrossOver 字样，k7 去掉）",
        deps_from: Some("wine-stable-11.0_1"),
    },
    Pin {
        id: "keainie-wine-cx26.3.0-k7",
        version: "cx26.3.0-k7",
        url: "https://github.com/LexZeon/keainie/releases/download/wine-cx26.3.0-k7/keainie-wine-cx26.3.0-k7.tar.xz",
        sha256: "71fa32a2ac4e23acfff8238c7d9bb8e84d21055cda78e03340a8cf295c4de454",
        size_bytes: 78_989_940,
        note: "Keainie Wine：从 CrossOver 26.3.0 的 LGPL 源码自建（基于 Wine 11.0），在 k6 的基础上：看得见的地方不再有 CrossOver 字样；\
               驱动查内核模块列表时拿到真实的列表，能取到进程和线程的令牌对象",
        deps_from: Some("wine-stable-11.0_1"),
    },
    Pin {
        id: "keainie-wine-cx26.3.0-k8",
        version: "cx26.3.0-k8",
        url: "https://github.com/LexZeon/keainie/releases/download/wine-cx26.3.0-k8/keainie-wine-cx26.3.0-k8.tar.xz",
        sha256: "8f97ec07c21e263078517fa2113665331c47b94d74394cddb7303ed2aaea41a1",
        size_bytes: 78_979_772,
        note: "Keainie Wine：从 CrossOver 26.3.0 的 LGPL 源码自建（基于 Wine 11.0），在 k7 的基础上：窗口等第一张画面真上了屏才露出来，\
               Steam 顶上的菜单划过时不再闪黑；程序所在的 Mac 文件夹不在任何盘上时也开得起来",
        deps_from: Some("wine-stable-11.0_1"),
    },
    Pin {
        id: "keainie-wine-cx26.3.0-k9",
        version: "cx26.3.0-k9",
        url: "https://github.com/LexZeon/keainie/releases/download/wine-cx26.3.0-k9/keainie-wine-cx26.3.0-k9.tar.xz",
        sha256: "a70e0c41bfdcb9b328949c32ca6e07a6335e521b8aa0202486f826f62ef0db12",
        size_bytes: 79_058_016,
        note: "Keainie Wine：从 CrossOver 26.3.0 的 LGPL 源码自建（基于 Wine 11.0），在 k8 的基础上：删文件夹、改名碰到 Mac 的链接时和真 Windows 一样只动链接本身；\
               全新环境里头一次开火狐不再没反应，火狐里打得进字；\
               多线程用字体、查模块不再崩",
        deps_from: Some("wine-stable-11.0_1"),
    },
    Pin {
        id: "keainie-base-0.1.0",
        version: "0.1.0",
        url: "https://github.com/LexZeon/keainie/releases/download/keainie-base-0.1.0/keainie-base-0.1.0.tar.xz",
        sha256: "b2915d876f33bd2a5be7209335e6c4d0ae67b71c16b5bf8b00fe03776c2c60e9",
        size_bytes: 73_465_004,
        note: "Keainie 自己写的运行时（试验）：不经 Wine 的服务进程，开得快、占得少；常用软件二十五款里做得完平常事的 22 款。\
               .NET 和网页控件的附件用到时另外下",
        deps_from: None,
    },
];

/// 底座最新的那一版，App 里可以下来试的就是它
pub fn newest_base() -> Option<&'static Pin> {
    PINS.iter().rfind(|p| p.url.starts_with(BASE_PREFIX))
}

pub fn find(id: &str) -> Option<&'static Pin> {
    PINS.iter().find(|p| p.id == id)
}

/// 装这个运行时一共要下载多少字节（包括它依赖的 Gcenx 构建）。
pub fn download_bytes(pin: &Pin) -> u64 {
    pin.size_bytes + pin.deps_from.and_then(find).map(|d| d.size_bytes).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn digits(s: &str) -> bool {
        !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
    }

    fn dotted(s: &str, parts: usize) -> bool {
        s.split('.').count() == parts && s.split('.').all(digits)
    }

    #[test]
    fn versions_match_runtime_ids() {
        for p in PINS {
            let version = p.version;
            if p.deps_from.is_some() {
                let (base, build) = version
                    .strip_prefix("cx")
                    .and_then(|v| v.split_once("-k"))
                    .unwrap_or_else(|| panic!("{}: {version}", p.id));
                assert!(dotted(base, 3) && digits(build), "{}: {version}", p.id);
                assert_eq!(p.id, format!("keainie-wine-{version}"));
            } else if p.url.starts_with(BASE_PREFIX) {
                assert!(dotted(version, 3), "{}: {version}", p.id);
                assert_eq!(p.id, format!("keainie-base-{version}"));
                assert_eq!(p.url, format!("{BASE_PREFIX}{version}/{}.tar.xz", p.id));
            } else {
                let (base, revision) = version.split_once('_').unwrap_or((version, "0"));
                assert!(dotted(base, 2) && digits(revision), "{}: {version}", p.id);
                let (_, suffix) = p.id.rsplit_once('-').unwrap();
                assert_eq!(suffix, version, "{}", p.id);
            }
        }
    }

    #[test]
    fn pins_are_well_formed() {
        assert_eq!(PINS.iter().filter(|p| p.id == DEFAULT).count(), 1);
        // 底座能选，不是默认的
        assert!(newest_base().is_some_and(|p| p.id != DEFAULT));
        let k = find("keainie-wine-cx26.3.0-k1").unwrap();
        assert_eq!(download_bytes(k), 78_252_952 + 185_303_032);
        assert_eq!(download_bytes(find(DEFAULT).unwrap()), 79_058_016 + 185_303_032);
        assert_eq!(download_bytes(find("wine-stable-11.0_1").unwrap()), 185_303_032);
        for p in PINS {
            match p.deps_from {
                None => assert!([GCENX_PREFIX, BASE_PREFIX].iter().any(|from| p.url.starts_with(from)), "{}", p.id),
                Some(dep) => {
                    assert!(p.url.starts_with(KEAINIE_PREFIX), "{}", p.id);
                    // 依赖库只能来自 Gcenx 构建，不能再套一层。
                    let d = find(dep).unwrap_or_else(|| panic!("{} 的 deps_from {dep} 不存在", p.id));
                    assert!(d.deps_from.is_none(), "{}", p.id);
                }
            }
            assert_eq!(p.sha256.len(), 64);
            assert!(p.sha256.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()));
            keainie_core::paths::validate_name(p.id).unwrap();
        }
    }
}
