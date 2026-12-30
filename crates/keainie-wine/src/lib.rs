//! Wine 运行时。
//!
//! Wine 是 LGPL 的开源项目，用净室方式重新实现 Windows 接口。Keainie 不打包 Wine：
//! 它装在用户机器的 `runtimes/<id>/` 下，由安装命令从官方渠道下载（钉死版本和校验和）；
//! 也可以用 `KEAINIE_WINE=<wine 可执行文件>` 指定用户自己装的那份；`KEAINIE_DXMT=<目录>` 指定自建的 DXMT（开发用）。
//!
//! 现状（2026-12-11，M2 Max / macOS 27.2.1 / wine-stable-11.0_1 实测）：安装、版本探测、`init_env`、
//! `launch` 都跑通了，64 位和 32 位（WoW64）程序都能运行，记事本能弹出原生窗口。
//!
//! 图形后端：`wined3d` 是 Wine 自带的；`dxmt` 需要运行时具备 [`Features::dxmt`]（Keainie 从 CrossOver
//! 源码自建的 Wine，见 scripts/build-wine.sh）并装好 DXMT 组件。

pub mod addons;
pub mod base;
pub mod chromium;
pub mod components;
pub mod download;
pub mod features;
pub mod folders;
pub mod fonts;
pub mod gstreamer;
pub mod install;
pub mod pins;
pub mod procs;
pub mod profile;
pub mod shader_cache;
pub mod vc_runtime;

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use anyhow::{bail, Context, Result};
use base::Base;
use keainie_core::macho;
use keainie_core::runlog::fill;
use keainie_core::{
    EnvConfig, Features, GraphicsBackend, Home, LaunchRequest, Runtime, RuntimeInfo, RuntimeKind, RuntimeManifest,
    SyncMode,
};

/// 写进环境的一项固定设置。
pub struct PrefixSetting {
    pub rev: u32,
    pub what: &'static str,
    /// 在环境里运行的命令（`wine` 后面的参数）。
    pub args: &'static [&'static str],
    /// 运行时得带齐 Mono 和 Gecko 才做；不满足时停在这一版之前，等换了满足条件的运行时再做。
    pub needs_addons: bool,
    /// 新建环境时的 `wineboot --init` 已经包含这一步，新环境直接记为做过。
    pub done_by_init: bool,
}

/// 写进环境的固定设置，按版本累加。**只能在末尾加新版本，不能改旧的**：已有环境靠 `prefix_rev` 知道还差哪几版。
pub const PREFIX_SETTINGS: &[PrefixSetting] = &[
    PrefixSetting {
        rev: 1,
        what: "关掉崩溃对话框：程序崩溃时 winedbg 把调用栈写进日志后结束进程，不等人点（否则 keainie run 会一直卡住）",
        args: &[
            "reg",
            "add",
            r"HKCU\Software\Wine\WineDbg",
            "/v",
            "ShowCrashDialog",
            "/t",
            "REG_DWORD",
            "/d",
            "0",
            "/f",
        ],
        needs_addons: false,
        done_by_init: false,
    },
    PrefixSetting {
        rev: 2,
        what: "启用 Mono 和 Gecko：旧环境是禁用它们初始化的，重新跑一遍环境更新，把 .NET 和网页控件注册上\
               （不跑的话网页控件能用，但程序退出时会崩溃）",
        args: &["wineboot", "-u"],
        needs_addons: true,
        done_by_init: true,
    },
    PrefixSetting {
        rev: 3,
        what: "Chromium 做界面的程序（先只有 Steam 的 steamwebhelper）在浏览器进程里做 GPU 的活：Wine 的 Mac 驱动\
               不支持跨进程往窗口上画，不这样窗口是黑的（ADR 0035；运行时要带 Keainie 的 kernelbase 补丁才生效）",
        args: &[
            "reg",
            "add",
            r"HKCU\Software\Keainie\InProcessGpu",
            "/v",
            "steamwebhelper.exe",
            "/t",
            "REG_DWORD",
            "/d",
            "1",
            "/f",
        ],
        needs_addons: false,
        done_by_init: false,
    },
    PrefixSetting {
        rev: 4,
        what:
            "米哈游的 HoYoPlay 启动器（HYP.exe，绝区零等游戏的 Steam 版带的）也用 Chromium 做界面，同样在浏览器进程里\
               做 GPU 的活：不这样它的 GPU 进程要往别的进程的窗口上画，DXMT 不支持，窗口是白的（ADR 0084）",
        args: &[
            "reg",
            "add",
            r"HKCU\Software\Keainie\InProcessGpu",
            "/v",
            "HYP.exe",
            "/t",
            "REG_DWORD",
            "/d",
            "1",
            "/f",
        ],
        needs_addons: false,
        done_by_init: false,
    },
];

/// 当前最新的设置版本。
pub fn latest_prefix_rev() -> u32 {
    PREFIX_SETTINGS.last().map(|s| s.rev).unwrap_or(0)
}

/// `from` 之后还没写进环境的设置。
pub fn pending_settings(from: u32) -> impl Iterator<Item = &'static PrefixSetting> {
    PREFIX_SETTINGS.iter().filter(move |s| s.rev > from)
}

/// 环境里的 Retina、DPI、外壳和配置不一样的那几项，写成 `reg add` 参数。
/// 默认的 Wine 调试输出：只留 err（Wine 自己认定的错误），查程序为什么没跑起来要靠它；fixme、trace 都关。
/// 实测打开 err 对启动时间没有影响（冷启动 1.69→1.70 秒、热启动 0.67→0.67 秒），日志多一两行（B88，ADR 0088）。
pub const DEFAULT_WINEDEBUG: &str = "-all,err+all";

/// `sdl`：运行时带 libSDL2。没有 SDL 时手柄只能原样（关掉原样模式手柄会整个消失），按原样写。
pub fn config_adds(cfg: &EnvConfig, sdl: bool) -> Vec<Vec<String>> {
    let mut adds = Vec::new();
    if cfg.shell_applied != cfg.shell {
        adds.push(shell_args(cfg.shell));
    }
    if cfg.retina_applied != cfg.retina {
        adds.push(retina_args(cfg.retina));
    }
    if cfg.dpi_applied != cfg.dpi {
        adds.push(dpi_args(cfg.dpi));
    }
    add_modifier_keys(&mut adds, cfg, cfg.option_alt_applied, cfg.command_ctrl_applied);
    let raw = cfg.gamepad_raw || !sdl;
    if cfg.gamepad_raw_applied != raw {
        adds.push(gamepad_args(raw));
    }
    adds
}

/// Mac 驱动启动时读取字符串值。用户开关同时作用于左右两侧。
fn add_modifier_keys(batch: &mut Vec<Vec<String>>, cfg: &EnvConfig, old_option: bool, old_command: bool) {
    for (on, old, keys) in [
        (cfg.option_alt, old_option, ["LeftOptionIsAlt", "RightOptionIsAlt"]),
        (cfg.command_ctrl, old_command, ["LeftCommandIsCtrl", "RightCommandIsCtrl"]),
    ] {
        if on != old {
            for key in keys {
                let value = if on { "Y" } else { "N" };
                batch.push(
                    ["reg", "add", r"HKCU\Software\Wine\Mac Driver", "/v", key, "/d", value, "/f"]
                        .map(String::from)
                        .into(),
                );
            }
        }
    }
}

/// 手柄模式（ADR 0086）。Wine 的 winebus 默认把索尼的手柄（DualShock 4、DualSense，厂商号 054c）照原样交给游戏：
/// 只有自己解析 DualSense 报文的游戏认，只认 XInput 的游戏看不到手柄。`Hidraw=0` 让它改走 SDL，
/// 映射成 XInput 手柄（实测 XInput 槽 0 有了；HID 报文从 64 字节变成 Wine 通用的 15 字节）。
/// 只管索尼：Wine 对方向盘、踏板这些也优先原样，它们本来就该原样。winebus 在环境启动时读一次。
pub fn gamepad_args(raw: bool) -> Vec<String> {
    let value = if raw { "1" } else { "0" };
    [
        "reg",
        "add",
        r"HKLM\System\CurrentControlSet\Services\WineBus\Devices\054c",
        "/v",
        "Hidraw",
        "/t",
        "REG_DWORD",
        "/d",
        value,
        "/f",
    ]
    .map(String::from)
    .into()
}

/// Windows 外壳的开关：程序默认进的桌面。叫 `shell` 的桌面带任务栏和开始菜单（Wine 的 explorer 认这个名字）；
/// Mac 驱动没有虚拟桌面，所以它不是一个窗口，而是屏幕底部的任务栏。`Default` 和没写一样。
pub fn shell_args(on: bool) -> Vec<String> {
    let desktop = if on { "shell" } else { "Default" };
    ["reg", "add", r"HKCU\Software\Wine\Explorer", "/v", "Desktop", "/d", desktop, "/f"].map(String::from).into()
}

/// 把 DPI 写进环境的命令参数（和 winecfg 写的是同一个值）。
pub fn dpi_args(dpi: u32) -> Vec<String> {
    let mut args: Vec<String> =
        ["reg", "add", r"HKCU\Control Panel\Desktop", "/v", "LogPixels", "/t", "REG_DWORD", "/d"]
            .map(String::from)
            .into();
    args.push(dpi.to_string());
    args.push("/f".into());
    args
}

/// 写 Retina 设置的命令参数。
pub fn retina_args(on: bool) -> Vec<String> {
    let mut args: Vec<String> =
        ["reg", "add", r"HKCU\Software\Wine\Mac Driver", "/v", "RetinaMode", "/d"].map(String::from).into();
    args.push(if on { "y" } else { "n" }.into());
    args.push("/f".into());
    args
}

/// 把一条 `reg add <键> /v <名字> [/t REG_SZ|REG_DWORD] /d <值> /f` 转成 .reg 文件里的一段；别的形式返回 None。
/// 新建环境时几次注册表写入合成一次 `reg import`：每启动一次 Wine 的程序约 0.45 秒（B35）。
pub fn reg_add_entry<S: AsRef<str>>(args: &[S]) -> Option<String> {
    let a: Vec<&str> = args.iter().map(|s| s.as_ref()).collect();
    let (key, rest) = match a.as_slice() {
        ["reg", "add", key, rest @ ..] => (*key, rest),
        _ => return None,
    };
    let (name, kind, data) = match rest {
        ["/v", name, "/d", data, "/f"] => (*name, "REG_SZ", *data),
        ["/v", name, "/t", kind, "/d", data, "/f"] => (*name, *kind, *data),
        _ => return None,
    };
    let root = match key.split_once('\\') {
        Some(("HKCU", sub)) => format!("HKEY_CURRENT_USER\\{sub}"),
        Some(("HKLM", sub)) => format!("HKEY_LOCAL_MACHINE\\{sub}"),
        _ => return None,
    };
    let quote = |s: &str| s.replace('\\', "\\\\").replace('"', "\\\"");
    let value = match kind {
        "REG_SZ" => format!("\"{}\"", quote(data)),
        "REG_DWORD" => format!("dword:{:08x}", data.parse::<u32>().ok()?),
        _ => return None,
    };
    Some(format!("[{root}]\r\n\"{}\"={value}\r\n", quote(name)))
}

/// Wine 从这个环境变量读「哪个 dll 先用原版、先用内置的、不许用」
const OVERRIDES_VAR: &str = "WINEDLLOVERRIDES";

/// 运行时缺 Mono 或 Gecko 时要禁用的 DLL。缺了还不禁用，Wine 会弹窗问要不要下载，弹窗没人点就一直卡着。
pub fn addon_overrides(f: &Features) -> Option<&'static str> {
    match (f.mono, f.gecko) {
        (true, true) => None,
        (false, true) => Some("mscoree="),
        (true, false) => Some("mshtml="),
        (false, false) => Some("mscoree,mshtml="),
    }
}

pub const USER_RUNTIME_ID: &str = "user";

pub struct WineRuntime {
    info: RuntimeInfo,
    /// DXMT 默认放着色器缓存的地方（[`shader_cache::old_root`]）：环境第一次用自己的文件夹时从这里复制。测试里是假的
    shader_cache_old: Option<PathBuf>,
    /// 应用可能装在哪几个文件夹（[`components::app_folders`]），找应用带的 D3D12 用。测试里是空的
    app_folders: Vec<PathBuf>,
    /// 给用户看的版本说明、启动时的提示用的字
    words: Words,
}

/// 运行时给用户看的版本说明和启动时的提示（ADR 0213 第二十五轮）：keainie_wine 拿不到语言文件，
/// 命令行按用户的语言取好了交给 [`discover_with`]、[`find_with`]、[`components::install_with`]。默认是中文原文，
/// 键是 `wine.version.*`、`wine.notice.*`、装组件出错的 `wine.install.*`（ADR 0213 第二十六轮）
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Words {
    pub cache: shader_cache::Words,
    /// %@ 是说明文件里的版本
    pub version_unverified: String,
    pub version_unknown_rosetta: String,
    /// %@ 是说明文件里的版本
    pub version_not_run: String,
    pub version_unknown_not_run: String,
    /// %@ 是跑 `wine --version` 出的错
    pub version_unknown: String,
    /// %@ 是环境名
    pub gamepad_pending: String,
    /// %1$@ 是环境名，%2$@ 是 Mac 上的文件夹，%3$@ 是盘符（一个字母）
    pub drive_mapped: String,
    /// %1$@ 是盘符（一个字母），%2$@ 是它原来指向的 Mac 文件夹
    pub drive_reclaimed: String,
    pub chromium_listed: String,
    /// %@ 是程序旁边认出来的文件
    pub chromium_files: String,
    /// %@ 是程序自己导出的函数名
    pub chromium_exports: String,
    /// %1$@ 是程序名，%2$@ 是认出来的原因（上面两句之一），%3$@ 是加的参数
    pub chromium_switch: String,
    /// 装组件、找 DXMT 出错（ADR 0213 第二十六轮）：%@ 是组件的文件夹
    pub exists_unknown: String,
    /// 装组件、找 DXMT 出错（ADR 0213 第二十六轮）：%1$@ 改名前，%2$@ 改名后
    pub rename_failed: String,
    /// 装组件、找 DXMT 出错（ADR 0213 第二十六轮）
    pub building_index: String,
    /// 装组件、找 DXMT 出错（ADR 0213 第二十六轮）：%@ 是程序（tar、pkgutil、ditto 或者 gst-inspect 的路径）
    pub run_failed: String,
    /// 装组件、找 DXMT 出错（ADR 0213 第二十六轮）：%1$@ 是下载的包，%2$@ 是 tar 退出的样子
    pub untar_failed: String,
    /// 装组件、找 DXMT 出错（ADR 0213 第二十六轮）
    pub no_arch_dir: String,
    /// 装组件、找 DXMT 出错（ADR 0213 第二十六轮）
    pub no_d3d11: String,
    /// 装组件、找 DXMT 出错（ADR 0213 第二十六轮）
    pub clean_index_failed: String,
    /// 装组件、找 DXMT 出错（ADR 0213 第二十六轮）
    pub index_incomplete: String,
    /// 装组件、找 DXMT 出错（ADR 0213 第二十六轮）
    pub commit_manifest_failed: String,
    /// 装组件、找 DXMT 出错（ADR 0213 第二十六轮）：%@ 是 KEAINIE_DXMT 给的文件夹
    pub dxmt_override_bad: String,
    /// 装组件、找 DXMT 出错（ADR 0213 第二十六轮）
    pub dxmt_missing: String,
    /// 装组件、找 DXMT 出错（ADR 0213 第二十六轮）：%@ 是文件
    pub read_failed: String,
    /// 装组件、找 DXMT 出错（ADR 0213 第二十六轮）：%@ 是文件
    pub write_failed: String,
    /// 装组件、找 DXMT 出错（ADR 0213 第二十六轮）：%1$@ 是安装包，%2$@ 是 pkgutil 退出的样子
    pub expand_failed: String,
    /// 装组件、找 DXMT 出错（ADR 0213 第二十六轮）：%1$@ 是子包的名字，%2$@ 是要找的文件夹
    pub no_subpackage: String,
    /// 装组件、找 DXMT 出错（ADR 0213 第二十六轮）：%1$@ 是子包的名字，%2$@ 是 ditto 退出的样子
    pub merge_failed: String,
    /// 装组件、找 DXMT 出错（ADR 0213 第二十六轮）：%@ 是该有的文件
    pub no_marker: String,
    /// 装组件、找 DXMT 出错（ADR 0213 第二十六轮）：%@ 是 gst-inspect 退出的样子
    pub index_failed: String,
    /// 装组件、找 DXMT 出错（ADR 0213 第二十六轮）
    pub index_timeout: String,
    /// 装组件、找 DXMT 出错（ADR 0213 第二十六轮）：%@ 是索引文件名
    pub index_missing: String,
    /// 准备环境、启动出错（ADR 0213 第二十七轮，下同）：%@ 是 Wine 程序的路径
    pub entry_missing: String,
    /// %1$@ 是文件夹，%2$@ 是出的错
    pub read_failed_why: String,
    pub dxmt_unsupported: String,
    pub dxmt_not_installed: String,
    /// 这份 Keainie 没带自己写的 D3D12
    pub own_d3d12_missing: String,
    /// %@ 是 `KEAINIE_D3D12` 指的文件夹
    pub own_d3d12_override_bad: String,
    /// 路径里有冒号，Wine 会拆成两段
    pub own_d3d12_colon: String,
    /// %@ 是图形后端的名字
    pub graphics_unknown: String,
    /// %@ 是日志文件
    pub log_open_failed: String,
    /// %1$@ 是第几版，%2$@ 是这一版做什么（[`Words::settings`]），%3$@ 是日志文件
    pub setting_failed: String,
    /// %@ 是那一条写入的参数
    pub reg_not_mergeable: String,
    /// %@ 是日志文件
    pub reg_import_failed: String,
    /// %@ 是日志文件
    pub config_failed: String,
    /// %@ 是原因。不拦着启动
    pub vc_runtime_pending: String,
    pub prefix_conflict: String,
    /// %@ 是日志文件
    pub log_create_failed: String,
    /// %@ 是日志文件
    pub wineboot_failed: String,
    pub unlink_folders_failed: String,
    /// %@ 是原因。不拦着启动
    pub fonts_failed: String,
    pub gamepad_wait_failed: String,
    pub stop_wait_failed: String,
    /// %@ 是秒数
    pub wait_timeout: String,
    /// %@ 是日志文件
    pub log_write_failed: String,
    /// %@ 是 Wine 程序
    pub start_failed: String,
    /// %@ 是文件或文件夹
    pub permission_failed: String,
    pub no_version: String,
    /// 底座少了要用的文件：%@ 是那个文件
    pub file_missing: String,
    /// 底座没能建好环境：%@ 是日志文件
    pub base_setup_failed: String,
    /// 环境用底座，选了只有 Wine 才有的图形后端：%1$@ 是运行时，%2$@ 是图形后端
    pub base_graphics: String,
    /// %@ 是退出码（被信号停掉的是退出的样子）
    pub exit_code: String,
    /// %@ 是秒数
    pub stopped_after: String,
    /// 找运行时时哪一个出了问题：%1$@ 是哪个（文件夹或运行时），%2$@ 是出的错
    pub problem_at: String,
    /// 读运行时的说明文件出错（ADR 0213 第二十八轮）：%@ 是说明文件，和环境配置共用键 `core.io.read`、`core.io.invalid_format`
    pub manifest_read: String,
    pub manifest_format: String,
    /// 装运行时、下载出错（ADR 0213 第二十九轮，下同）
    pub lock_failed: String,
    /// %@ 是那个路径
    pub not_staging: String,
    /// %@ 是运行时的目录
    pub exists_mismatch: String,
    /// %1$@ 是要装的运行时，%2$@ 是它依赖的
    pub dep_unpinned: String,
    /// %@ 是解压到的目录
    pub no_entry: String,
    /// %@ 是依赖库的目录
    pub no_libs: String,
    /// %1$@ 原来的名字，%2$@ 要改成的
    pub rename_taken: String,
    /// %@ 是运行时
    pub runtime_busy: String,
    /// %@ 是运行时的目录
    pub manifest_rewrite_failed: String,
    /// %@ 是文件
    pub delete_failed: String,
    /// %@ 是文件或文件夹
    pub copy_failed: String,
    pub bad_runtime_name: String,
    /// %@ 是运行时
    pub runtime_not_installed: String,
    /// %1$@ 是运行时，%2$@ 是读不了的那些（用 install_separator 连起来）
    pub envs_unreadable: String,
    /// %@ 是运行时
    pub default_runtime: String,
    /// %1$@ 是环境（用 install_list_separator 连起来），%2$@ 是运行时
    pub runtime_in_use: String,
    /// %1$@ 是目录，%2$@ 是退出码
    pub trash_failed: String,
    /// %1$@ 是下载地址，%2$@ 是退出码
    pub download_failed: String,
    /// 下到一半断了：%1$@、%2$@ 同上，%3$@ 是留着的有多少 MB
    pub download_cut: String,
    /// %1$@ 是包名，%2$@ 是已下载的整数百分比
    pub download_progress: String,
    pub no_file_name: String,
    /// %@ 是没下完的文件
    pub cleanup_failed: String,
    pub verify_failed: String,
    pub publish_failed: String,
    /// %1$@ 应为几个字节，%2$@ 实际几个
    pub size_wrong: String,
    /// %1$@ 应为的，%2$@ 实际的
    pub sha_wrong: String,
    /// %@ 是文件
    pub shasum_failed: String,
    /// %@ 是 shasum 的输出
    pub shasum_unreadable: String,
    /// 连起几条出的错
    pub install_separator: String,
    /// 连起几个名字
    pub install_list_separator: String,
    /// 每一版环境设置做什么（[`PREFIX_SETTINGS`] 的 `what`），按版本号：键是 `wine.setting.<版本>`，语言文件里没有的用代码里的中文
    pub settings: std::collections::BTreeMap<u32, String>,
}

impl Default for Words {
    fn default() -> Self {
        let owned = |s: &str| s.to_string();
        Self {
            cache: shader_cache::Words::default(),
            version_unverified: owned("%@（未运行验证：缺 Rosetta 2）"),
            version_unknown_rosetta: owned("未知（缺 Rosetta 2）"),
            version_not_run: owned("%@（没有运行它查）"),
            version_unknown_not_run: owned("未知（没有运行它查）"),
            version_unknown: owned("未知（%@）"),
            gamepad_pending: owned("（环境 %@ 的手柄设置改好了，环境里还有程序在运行，等它们都退出、下次启动时生效）"),
            drive_mapped: owned("（环境 %1$@ 里把 %2$@ 映射成 %3$@: 盘）"),
            drive_reclaimed: owned("（盘符都用完了，收回了 %1$@: 盘：它原来指向的 %2$@ 已经不在了）"),
            chromium_listed: owned(r"登记在 HKCU\Software\Keainie\InProcessGpu 里"),
            chromium_files: owned("旁边有 %@"),
            chromium_exports: owned("导出了 %@"),
            chromium_switch: owned("（%1$@ 是 Chromium 做的程序（%2$@），启动时加上 %3$@，不然窗口是黑的）"),
            exists_unknown: owned("%@ 已存在，无法确认是哪个版本；请先把该目录移到别处再装"),
            rename_failed: owned("把 %1$@ 改名为 %2$@ 失败"),
            building_index: owned("正在建 GStreamer 插件索引（一次性，约 1 分钟）…"),
            run_failed: owned("运行 %@ 失败"),
            untar_failed: owned("解压 %1$@ 失败（tar 退出码 %2$@）"),
            no_arch_dir: owned("解压出的文件里没有 x86_64-windows 目录"),
            no_d3d11: owned("解压出的 DXMT 目录缺少 d3d11.dll"),
            clean_index_failed: owned("清理上次的插件索引失败"),
            index_incomplete: owned("没有生成完整的 GStreamer 插件索引"),
            commit_manifest_failed: owned("提交 GStreamer 安装清单失败"),
            dxmt_override_bad: owned("KEAINIE_DXMT=%@ 里没有 x86_64-windows/d3d11.dll"),
            dxmt_missing: owned("还没装 DXMT"),
            read_failed: owned("读取 %@ 失败"),
            write_failed: owned("写入 %@ 失败"),
            expand_failed: owned("解开 %1$@ 失败（pkgutil 退出码 %2$@）"),
            no_subpackage: owned("安装包里没有子包 %1$@（%2$@）"),
            merge_failed: owned("合并子包 %1$@ 失败（ditto 退出码 %2$@）"),
            no_marker: owned("解开后没有 %@"),
            index_failed: owned("建 GStreamer 插件索引失败（gst-inspect 退出码 %@）"),
            index_timeout: owned("建 GStreamer 插件索引超过 10 分钟没结束，已停止"),
            index_missing: owned("gst-inspect 运行完了，但没有生成 %@"),
            entry_missing: owned("找不到 Wine 程序 %@"),
            read_failed_why: owned("读取 %1$@ 失败：%2$@"),
            dxmt_unsupported: owned("运行时 %@ 不支持 DXMT：需要 Keainie 从 CrossOver 源码自建的 Wine（导出 macdrv_functions、支持 WINEDLLPATH_PREPEND）"),
            dxmt_not_installed: owned("还没装 DXMT，先运行 keainie component install dxmt"),
            own_d3d12_missing: owned("这份 Keainie 没带自己写的 D3D12，用不了 keainie-d3d12 这个图形后端：把图形改回 auto 就能开（keainie env set <环境> --graphics auto）；从源码构建的先装 mingw-w64（brew install mingw-w64），再重跑 scripts/build-app.sh --install"),
            own_d3d12_override_bad: owned("KEAINIE_D3D12 指的文件夹里没有编好的 D3D12：%@"),
            own_d3d12_colon: owned("图形文件所在的路径里有冒号（访达里显示成「/」），用不了 keainie-d3d12 这个图形后端，把那个文件夹改个名字：%@"),
            graphics_unknown: owned("图形后端 %@ 还没实现，目前可以用 auto、dxmt、wined3d、keainie-d3d12"),
            log_open_failed: owned("打开日志 %@ 失败"),
            setting_failed: owned("写入环境设置第 %1$@ 版（%2$@）失败，日志：%3$@"),
            reg_not_mergeable: owned("不是能合并的注册表写入：%@"),
            reg_import_failed: owned("导入注册表设置失败，日志：%@"),
            config_failed: owned("写入环境显示、外壳或输入设置失败，日志：%@"),
            vc_runtime_pending: owned("没能把「VC 运行库先用原版」写进环境（%@），这次照常运行，下次启动再试"),
            prefix_conflict: owned("环境变量 WINEPREFIX 和所选环境不一致，请从环境的自定义变量中移除 WINEPREFIX"),
            log_create_failed: owned("创建日志 %@ 失败"),
            wineboot_failed: owned("wineboot 初始化环境失败，日志：%@"),
            unlink_folders_failed: owned("把用户文件夹换成环境里的文件夹失败"),
            fonts_failed: owned("没能把 Mac 的字体放进 C:\\windows\\Fonts（%@），自己找字体的程序可能显示成方块"),
            gamepad_wait_failed: owned("等待手柄设置生效失败，请关闭环境里的程序后重试"),
            stop_wait_failed: owned("等待环境里的程序退出失败"),
            wait_timeout: owned("等了 %@ 秒还没结束"),
            log_write_failed: owned("写日志 %@ 失败"),
            start_failed: owned("启动 %@ 失败"),
            permission_failed: owned("改不了 %@ 的权限"),
            no_version: owned("wine --version 没有给出版本"),
            file_missing: owned("找不到运行时的文件 %@"),
            base_setup_failed: owned("建环境失败，日志：%@"),
            base_graphics: owned("运行时 %1$@ 自己画，没有 %2$@ 这个图形后端：把图形改回 auto（keainie env set <环境> --graphics auto）"),
            exit_code: owned("退出码 %@"),
            stopped_after: owned("超过 %@ 秒没结束，已停止"),
            problem_at: owned("%1$@：%2$@"),
            manifest_read: owned("读取 %@ 失败"),
            manifest_format: owned("%@ 格式不对"),
            lock_failed: owned("等不到安装目录的锁"),
            not_staging: owned("%@ 不是安装预备目录"),
            exists_mismatch: owned("%@ 已存在，但和钉死的版本对不上；确认不需要后删掉这个目录再装（里面的 share/wine 是只读的，先 chmod -R u+w）"),
            dep_unpinned: owned("%1$@ 依赖的运行时 %2$@ 没有钉死版本"),
            no_entry: owned("在解压出的文件里没找到 wine 程序（%@）"),
            no_libs: owned("在 %@ 里没找到依赖库"),
            rename_taken: owned("没法把 %1$@ 改名：%2$@ 已经存在"),
            runtime_busy: owned("运行时 %@ 里有程序在运行：等它们结束后再运行一次，就会把它改成普通目录"),
            manifest_rewrite_failed: owned("改写 %@ 的 manifest 失败"),
            delete_failed: owned("删除 %@ 失败"),
            copy_failed: owned("复制 %@ 失败"),
            bad_runtime_name: owned("运行时名字必须是单个文件名"),
            runtime_not_installed: owned("没有装叫 %@ 的运行时（keainie runtime list 查看）"),
            envs_unreadable: owned("有环境的配置读不了，没法确认它们用不用 %1$@：%2$@。修好配置再删，或者确认不用以后加 --force"),
            default_runtime: owned("%@ 是默认运行时，新建环境都用它；确定要删就加 --force（以后可以用 keainie runtime install 重新装）"),
            runtime_in_use: owned("环境 %1$@ 还在用运行时 %2$@：先换运行时（keainie env set <名字> --runtime <id>）或者删掉这些环境"),
            trash_failed: owned("把 %1$@ 移到废纸篓失败（trash 退出码 %2$@）"),
            download_failed: owned("下载 %1$@ 失败（curl 退出码 %2$@）"),
            download_cut: owned("下载 %1$@ 断在半路（curl 退出码 %2$@）。下到的 %3$@ MB 留着，再来一次会接着下"),
            download_progress: owned("%1$@ 已下载 %2$@%%"),
            no_file_name: owned("下载地址里没有文件名"),
            cleanup_failed: owned("清理 %@ 失败"),
            verify_failed: owned("下载的文件没通过校验"),
            publish_failed: owned("发布已校验的下载缓存失败"),
            size_wrong: owned("大小不对：应为 %1$@ 字节，实际 %2$@ 字节"),
            sha_wrong: owned("sha256 不对：应为 %1$@，实际 %2$@"),
            shasum_failed: owned("shasum 计算 %@ 失败"),
            shasum_unreadable: owned("shasum 输出看不懂：%@"),
            install_separator: owned("；"),
            install_list_separator: owned("、"),
            settings: PREFIX_SETTINGS.iter().map(|s| (s.rev, s.what.to_string())).collect(),
        }
    }
}

/// 找出所有 Wine 运行时，每个都跑一次 `wine --version`、查一遍能力。第二个返回值是没能加载的运行时和原因
/// （不让一个坏掉的运行时挡住其他的）。只要一个运行时（启动程序、改环境）用 [`find`]。
pub fn discover(home: &Home, rosetta: bool) -> (Vec<WineRuntime>, Vec<String>) {
    discover_with(home, rosetta, &Words::default())
}

/// 同 [`discover`]，版本说明和启动时的提示照 `words` 说
pub fn discover_with(home: &Home, rosetta: bool, words: &Words) -> (Vec<WineRuntime>, Vec<String>) {
    let (candidates, mut problems) = candidates(home, words);
    let mut found = Vec::new();
    for c in candidates {
        match c.load(rosetta, true, words) {
            Ok(rt) => found.push(rt),
            Err(e) => problems.push(fill(&words.problem_at, &[&c.label, &format!("{e:#}")])),
        }
    }
    (found, problems)
}

/// 要用的那一个运行时：指定了就找这个 id，没指定就用默认运行时，没装默认的就用第一个能用的（和在 [`discover`] 的结果里挑一样）。
/// 别的运行时只读说明文件、看入口程序是哪种 CPU 的；只有挑中的才查能力（ADR 0155）。
/// `run_version` 为 false 时不跑 `wine --version`，版本照说明文件写：启动程序用不着版本号，跑一次要经过 Rosetta。
pub fn find(home: &Home, rosetta: bool, wanted: Option<&str>, run_version: bool) -> (Option<WineRuntime>, Vec<String>) {
    find_with(home, rosetta, wanted, run_version, &Words::default())
}

/// 同 [`find`]，版本说明和启动时的提示照 `words` 说
pub fn find_with(
    home: &Home,
    rosetta: bool,
    wanted: Option<&str>,
    run_version: bool,
    words: &Words,
) -> (Option<WineRuntime>, Vec<String>) {
    let (candidates, mut problems) = candidates(home, words);
    let mut usable = Vec::new();
    for c in candidates {
        match c.needs_rosetta(words) {
            Ok(needs) if needs && !rosetta => {}
            Ok(_) => usable.push(c),
            Err(e) => problems.push(fill(&words.problem_at, &[&c.label, &format!("{e:#}")])),
        }
    }
    let chosen = match wanted {
        Some(id) => usable.into_iter().find(|c| c.id == id),
        None => {
            // 默认的没装时还是先用 Wine 的：底座要用户自己选（ADR 0320），不能因为文件夹名排在前面就换上它
            let wine = || usable.iter().position(|c| c.kind == RuntimeKind::Wine);
            let i = usable.iter().position(|c| c.id == pins::DEFAULT).or_else(wine).unwrap_or(0);
            usable.into_iter().nth(i)
        }
    };
    let rt = chosen.and_then(|c| {
        c.load(rosetta, run_version, words)
            .map_err(|e| problems.push(fill(&words.problem_at, &[&c.label, &format!("{e:#}")])))
            .ok()
    });
    (rt, problems)
}

/// 找到的一个运行时：只读了说明文件，还没看入口程序。
struct Candidate {
    id: String,
    kind: RuntimeKind,
    manifest_version: Option<String>,
    entry: PathBuf,
    source: String,
    /// 出错时说的是谁：`KEAINIE_WINE` 或运行时的文件夹
    label: String,
}

impl Candidate {
    fn needs_rosetta(&self, words: &Words) -> Result<bool> {
        if !self.entry.is_file() {
            bail!(fill(&words.entry_missing, &[&self.entry.display().to_string()]));
        }
        let kind = macho::inspect(&self.entry)
            .with_context(|| fill(&words.read_failed, &[&self.entry.display().to_string()]))?;
        Ok(kind.needs_rosetta())
    }

    fn load(&self, rosetta: bool, run_version: bool, words: &Words) -> Result<WineRuntime> {
        WineRuntime::from_parts(
            (&self.id, self.kind),
            self.manifest_version.as_deref(),
            &self.entry,
            self.source.clone(),
            (rosetta, run_version),
            words,
        )
    }
}

/// `KEAINIE_WINE` 指的（有的话）在最前，再是装好的，按文件夹名排序。只读说明文件。
fn candidates(home: &Home, words: &Words) -> (Vec<Candidate>, Vec<String>) {
    let mut found = Vec::new();
    let mut problems = Vec::new();
    if let Some(path) = std::env::var_os("KEAINIE_WINE").filter(|v| !v.is_empty()) {
        let entry = PathBuf::from(path);
        found.push(Candidate {
            id: USER_RUNTIME_ID.to_string(),
            kind: RuntimeKind::Wine,
            manifest_version: None,
            source: format!("user:{}", entry.display()),
            entry,
            label: "KEAINIE_WINE".to_string(),
        });
    }
    discover_installed(&home.runtimes(), &mut found, &mut problems, words);
    (found, problems)
}

fn discover_installed(root: &Path, found: &mut Vec<Candidate>, problems: &mut Vec<String>, words: &Words) {
    let rd = match std::fs::read_dir(root) {
        Ok(rd) => rd,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return,
        Err(e) => {
            problems.push(fill(&words.read_failed_why, &[&root.display().to_string(), &e.to_string()]));
            return;
        }
    };
    let mut dirs = Vec::new();
    for entry in rd {
        match entry {
            Ok(e) => match std::fs::metadata(e.path()) {
                Ok(m) if m.is_dir() => dirs.push(e.path()),
                Ok(_) => {}
                Err(err) => {
                    problems.push(fill(&words.problem_at, &[&e.path().display().to_string(), &err.to_string()]))
                }
            },
            Err(e) => problems.push(fill(&words.problem_at, &[&root.display().to_string(), &e.to_string()])),
        }
    }
    dirs.sort();
    for dir in dirs {
        match load_installed(&dir, words) {
            Ok(Some(c)) => found.push(c),
            Ok(None) => {}
            Err(e) => problems.push(fill(&words.problem_at, &[&dir.display().to_string(), &format!("{e:#}")])),
        }
    }
}

fn load_installed(dir: &Path, words: &Words) -> Result<Option<Candidate>> {
    if install::is_staging(dir) || !dir.join(keainie_core::runtime::MANIFEST_FILE).try_exists()? {
        return Ok(None);
    }
    let m = RuntimeManifest::load_with(dir, &words.manifest_read, &words.manifest_format)?;
    if m.kind == RuntimeKind::Vm {
        return Ok(None);
    }
    Ok(Some(Candidate {
        entry: dir.join(&m.entry),
        source: format!("pinned:{}", m.source),
        label: dir.display().to_string(),
        id: m.id,
        kind: m.kind,
        manifest_version: Some(m.version),
    }))
}

impl WineRuntime {
    fn from_parts(
        (id, kind): (&str, RuntimeKind),
        manifest_version: Option<&str>,
        entry: &Path,
        source: String,
        (rosetta, run_version): (bool, bool),
        words: &Words,
    ) -> Result<Self> {
        if !entry.is_file() {
            bail!(fill(&words.entry_missing, &[&entry.display().to_string()]));
        }
        let cpu = macho::inspect(entry).with_context(|| fill(&words.read_failed, &[&entry.display().to_string()]))?;
        let needs_rosetta = cpu.needs_rosetta();
        let is_base = kind == RuntimeKind::Base;
        if let Some(gone) = base::ntdll(entry).filter(|ntdll| is_base && !ntdll.is_file()) {
            bail!(fill(&words.file_missing, &[&gone.display().to_string()]));
        }
        let version = if is_base {
            // 底座没有自己报的版本，说明文件写的就是
            manifest_version.unwrap_or_default().to_string()
        } else if needs_rosetta && !rosetta {
            // 没有 Rosetta 跑不了它，只能信说明文件里的版本。
            manifest_version
                .map(|v| fill(&words.version_unverified, &[v]))
                .unwrap_or_else(|| fill(&words.version_unknown_rosetta, &[]))
        } else if !run_version {
            manifest_version
                .map(|v| fill(&words.version_not_run, &[v]))
                .unwrap_or_else(|| fill(&words.version_unknown_not_run, &[]))
        } else {
            probe_version(entry, words).unwrap_or_else(|e| fill(&words.version_unknown, &[&format!("{e:#}")]))
        };
        Ok(Self {
            info: RuntimeInfo {
                id: id.to_string(),
                kind,
                version,
                entry: entry.to_path_buf(),
                archs: cpu.archs().iter().map(|s| s.to_string()).collect(),
                needs_rosetta,
                source,
                // 说的都是 Wine 有没有哪个补丁、组件
                features: if is_base { Features::default() } else { features::probe(entry) },
            },
            shader_cache_old: shader_cache::old_root(),
            app_folders: components::app_folders(),
            words: words.clone(),
        })
    }

    /// 这个运行时是底座时，叫它用的（ADR 0320）
    fn base(&self) -> Option<Base<'_>> {
        (self.info.kind == RuntimeKind::Base).then(|| Base { entry: &self.info.entry, words: &self.words })
    }

    /// ADR 0320、微软 WM_QUERYENDSESSION：保留环境，底座先问有窗口的程序能不能走。
    /// Wine 的 -k 不问，只按 ADR 0210、0212 收连续确认空闲的会话，不走删除前的直接结束。
    pub fn stop_session(&self, home: &Home, cfg: &EnvConfig) -> Result<()> {
        if self.base().is_some() {
            return self.stop_env(home, cfg, false);
        }
        Self::check_programs(&EnvConfig::prefix_dir(&home.env_dir(&cfg.name)?))?;
        self.wait_idle(home, cfg, Duration::from_secs(15))
    }

    fn check_programs(prefix: &Path) -> Result<()> {
        let programs = procs::programs(prefix);
        if !programs.is_empty() {
            return Err(keainie_core::runtime::StillOpen { why: keainie_core::runtime::Staying::Open, programs }.into());
        }
        Ok(())
    }

    /// 刚装好、刚选用的先备一遍，头一回打开软件不用等（[`Base::prepare`]）。Wine 的没有要备的
    pub fn prepare(&self) -> Result<()> {
        self.base().map_or(Ok(()), |base| base.prepare())
    }

    /// 刚给环境里的 `programs`（Mac 上的路径）建了图标：头一回点也不用等（[`Base::warm`]）。Wine 的没有要做的
    pub fn warm(&self, prefix: &Path, programs: &[PathBuf]) -> Result<()> {
        self.base().map_or(Ok(()), |base| base.warm(prefix, programs))
    }

    /// 环境换给这个运行时了：留在程序坞里的图标跟着换（[`Base::adopt`]）。Wine 的没有
    pub fn adopt(&self, home: &Home, cfg: &EnvConfig) -> Result<()> {
        let prefix = EnvConfig::prefix_dir(&home.env_dir(&cfg.name)?);
        self.base().map_or(Ok(()), |base| base.adopt(&prefix))
    }

    /// 环境里 `since` 以后才开始的、和 `program` 同名的进程（[`procs::instances_since`]）
    pub fn instances_since(&self, prefix: &Path, program: &str, since: std::time::SystemTime) -> Vec<u32> {
        match self.base() {
            Some(base) => base.instances_since(prefix, program, since),
            None => procs::instances_since(prefix, program, since),
        }
    }

    /// 看着环境的服务端（[`procs::guard_server`]）。底座没有服务端，没有要看的
    pub fn guard_server(
        &self,
        prefix: &Path,
        child: u32,
        done: std::sync::Arc<std::sync::atomic::AtomicBool>,
    ) -> Option<std::thread::JoinHandle<bool>> {
        self.base().is_none().then(|| procs::guard_server(prefix.to_path_buf(), child, done))
    }

    /// 环境实际要用的图形后端。`auto`：运行时支持而且装了 DXMT 就用 DXMT，否则用 wined3d。
    pub fn resolve_graphics(&self, home: &Home, cfg: &EnvConfig) -> Result<GraphicsBackend> {
        if self.base().is_some() {
            // 图形后端是给 Wine 换 dll 用的；底座自己定怎么画
            return match cfg.graphics {
                GraphicsBackend::Auto => Ok(GraphicsBackend::Auto),
                asked => bail!(fill(&self.words.base_graphics, &[&self.info.id, asked.id()])),
            };
        }
        let dxmt_ready = components::active_dxmt(home, &self.words)?.is_some();
        match cfg.graphics {
            GraphicsBackend::Auto if self.info.features.dxmt() && dxmt_ready => Ok(GraphicsBackend::Dxmt),
            GraphicsBackend::Auto | GraphicsBackend::Wined3d => Ok(GraphicsBackend::Wined3d),
            // 自己写的 D3D12 要的和 DXMT 一样（窗口上的 Metal 层、按环境换 dll），D3D10/11 也还是交给 DXMT
            asked @ (GraphicsBackend::Dxmt | GraphicsBackend::KeainieD3d12) => {
                if !self.info.features.dxmt() {
                    bail!(fill(&self.words.dxmt_unsupported, &[&self.info.id]));
                }
                if !dxmt_ready {
                    bail!(self.words.dxmt_not_installed.clone());
                }
                if asked == GraphicsBackend::KeainieD3d12
                    && components::own_d3d12(&self.app_folders, &self.words)?.is_none()
                {
                    bail!(self.words.own_d3d12_missing.clone());
                }
                Ok(asked)
            }
            other => bail!(fill(&self.words.graphics_unknown, &[other.id()])),
        }
    }

    /// 按图形后端准备环境，返回要额外设的环境变量。
    /// 图形层要的环境变量。`req` 是要启动的程序时，DXMT 的着色器缓存放进环境自己的文件夹（B117，ADR 0278），
    /// 第一次时把旧位置的复制过来，说一句
    fn graphics_env(&self, home: &Home, cfg: &EnvConfig, req: Option<&LaunchRequest>) -> Result<Vec<(String, String)>> {
        match self.resolve_graphics(home, cfg)? {
            chosen @ (GraphicsBackend::Dxmt | GraphicsBackend::KeainieD3d12) => {
                let dir = components::active_dxmt(home, &self.words)?.context(self.words.dxmt_missing.clone())?;
                let env_dir = home.env_dir(&cfg.name)?;
                let prefix = EnvConfig::prefix_dir(&env_dir);
                components::place_dxmt_stubs(&dir, &prefix, &self.words)?;
                let mut folders = dir.display().to_string();
                if chosen == GraphicsBackend::KeainieD3d12 {
                    // 我们的 dxgi、d3d12 排前面；那边没有的（d3d11、32 位的）接着往后找，还是 DXMT 的
                    let own = components::own_d3d12(&self.app_folders, &self.words)?
                        .context(self.words.own_d3d12_missing.clone())?;
                    folders = components::own_d3d12_folders(&own, &dir, &prefix, &self.words)?;
                }
                let mut vars = vec![("WINEDLLPATH_PREPEND".into(), folders)];
                if let Some(req) = req {
                    let user = |name: &str| cfg.env.get(name).cloned().or_else(|| std::env::var(name).ok());
                    let old = self.shader_cache_old.as_deref();
                    let prepared =
                        shader_cache::prepare_with(&env_dir, &prefix, &req.program, user, old, &self.words.cache);
                    let words = &req.log_words;
                    match &prepared.outcome {
                        shader_cache::Outcome::Copied { programs, entries } => eprintln!(
                            "{}",
                            keainie_core::runlog::fill(
                                &words.shader_cache_copied,
                                &[&programs.to_string(), &entries.to_string()]
                            )
                        ),
                        shader_cache::Outcome::Failed(why) => {
                            eprintln!("{}", keainie_core::runlog::fill(&words.shader_cache_failed, &[why]))
                        }
                        _ => {}
                    }
                    vars.extend(prepared.value.map(|v| (shader_cache::VAR.to_string(), v)));
                }
                Ok(vars)
            }
            _ => Ok(Vec::new()),
        }
    }

    /// 把 `cfg.prefix_rev` 之后的固定设置逐版写进环境，每写完一版就更新 `cfg.prefix_rev`。
    /// `fresh`：环境刚用 `wineboot --init` 初始化过，标着 `done_by_init` 的设置不用再做。
    /// `batch` 不为空时是新建环境：`reg add` 形式的设置不单独运行，放进 `batch`，由调用方合成一次导入
    /// （所以新建环境时，注册表设置和其他设置之间不能依赖先后顺序）。
    fn apply_settings(
        &self,
        home: &Home,
        cfg: &mut EnvConfig,
        log_path: &Path,
        mut batch: Option<&mut Vec<Vec<String>>>,
    ) -> Result<()> {
        let fresh = batch.is_some();
        let log = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(log_path)
            .with_context(|| fill(&self.words.log_open_failed, &[&log_path.display().to_string()]))?;
        let addons = self.info.features.mono && self.info.features.gecko;
        for s in pending_settings(cfg.prefix_rev) {
            if s.needs_addons && !addons {
                // 版本号只能一版一版往上走：停在这里，换了带齐 Mono 和 Gecko 的运行时后再接着做。
                break;
            }
            if fresh && s.done_by_init {
                // 初始化已经做了
            } else if let Some(b) = batch.as_deref_mut().filter(|_| reg_add_entry(s.args).is_some()) {
                b.push(s.args.iter().map(|a| a.to_string()).collect());
            } else {
                let mut cmd = self.command(home, cfg)?;
                cmd.args(s.args).stdout(log.try_clone()?).stderr(log.try_clone()?);
                run_to_end(&mut cmd, Duration::from_secs(300), &self.words).with_context(|| {
                    let what = self.words.settings.get(&s.rev).map_or(s.what, String::as_str);
                    fill(&self.words.setting_failed, &[&s.rev.to_string(), what, &log_path.display().to_string()])
                })?;
            }
            cfg.prefix_rev = s.rev;
        }
        Ok(())
    }

    /// 把几条 `reg add` 合成一个 .reg 文件，用一次 `reg import` 写进环境。
    fn import_reg(&self, home: &Home, cfg: &EnvConfig, adds: &[Vec<String>], log_path: &Path) -> Result<()> {
        let mut text = String::from("Windows Registry Editor Version 5.00\r\n");
        for a in adds {
            let entry = reg_add_entry(a).with_context(|| fill(&self.words.reg_not_mergeable, &[&a.join(" ")]))?;
            text.push_str("\r\n");
            text.push_str(&entry);
        }
        // 放在环境自己的 C 盘里，用 C: 路径传给 reg：不依赖 Z: 盘的映射，路径里有空格也没关系。
        let prefix = EnvConfig::prefix_dir(&home.env_dir(&cfg.name)?);
        let dir = prefix.join("drive_c/windows/temp");
        let file = dir.join("keainie-init.reg");
        keainie_core::paths::check_managed_path(home.root(), &file)?;
        std::fs::create_dir_all(&dir)?;
        std::fs::write(&file, text).with_context(|| fill(&self.words.write_failed, &[&file.display().to_string()]))?;
        let log = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(log_path)
            .with_context(|| fill(&self.words.log_open_failed, &[&log_path.display().to_string()]))?;
        let mut cmd = self.command(home, cfg)?;
        cmd.args(["reg", "import", r"C:\windows\temp\keainie-init.reg"]).stdout(log.try_clone()?).stderr(log);
        let done = run_to_end(&mut cmd, Duration::from_secs(60), &self.words);
        let _ = std::fs::remove_file(&file);
        done.with_context(|| fill(&self.words.reg_import_failed, &[&log_path.display().to_string()]))
    }

    /// `cfg.dpi` 和已经写进环境的不一样时写进去。写了返回 true，调用方负责保存配置。
    /// Wine 的每个进程启动时读一次 DPI，所以只对之后启动的程序生效。
    /// 把改过的 Retina、DPI、外壳设置写进环境（一次 `reg import`），返回有没有写。
    /// VC 运行库先用原版（`vc_runtime.rs`）没写过的也在这一次里写。它只是个偏好，少了程序照旧能开：
    /// 只剩它要写而没写成时提醒一句，不记成写过，下次再试，不拦着启动。
    fn apply_config(&self, home: &Home, cfg: &mut EnvConfig, log_path: &Path) -> Result<bool> {
        let prefix = EnvConfig::prefix_dir(&home.env_dir(&cfg.name)?);
        let mut adds = config_adds(cfg, self.sdl());
        let only_vc_runtime = adds.is_empty();
        adds.extend(vc_runtime::adds(&prefix));
        if !adds.is_empty() {
            let done = self.import_reg(home, cfg, &adds, log_path);
            if let (true, Err(e)) = (only_vc_runtime, &done) {
                eprintln!("{}", fill(&self.words.vc_runtime_pending, &[&e.to_string()]));
                return Ok(false);
            }
            done.with_context(|| fill(&self.words.config_failed, &[&log_path.display().to_string()]))?;
        }
        self.settle_vc_runtime(&prefix)?;
        cfg.retina_applied = cfg.retina;
        cfg.dpi_applied = cfg.dpi;
        cfg.shell_applied = cfg.shell;
        cfg.option_alt_applied = cfg.option_alt;
        cfg.command_ctrl_applied = cfg.command_ctrl;
        cfg.gamepad_raw_applied = cfg.gamepad_raw || !self.sdl();
        Ok(!adds.is_empty())
    }

    /// Mac 的字体链进 `C:\windows\Fonts`、登记进注册表（fonts.rs）。直接改注册表文件，只在 wineserver 没开着的时候叫；
    /// 没做成不拦着启动
    fn sync_fonts(&self, prefix: &Path) {
        if let Err(e) = fonts::sync_prefix(prefix, &prefix.with_file_name(fonts::STAMP)) {
            eprintln!("{}", fill(&self.words.fonts_failed, &[&e.to_string()]));
        }
    }

    /// 记下 VC 运行库的装载次序写过了，以后用户改了、删了都听用户的
    fn settle_vc_runtime(&self, prefix: &Path) -> Result<()> {
        vc_runtime::settle(prefix)
            .with_context(|| fill(&self.words.write_failed, &[&vc_runtime::stamp(prefix).display().to_string()]))
    }

    /// 运行日志的开头：时间、程序、参数（抹掉凭证）、设置、WINEDEBUG（B88，ADR 0088）。字按 `req.log_words`（ADR 0213 第十六轮）。
    fn log_header(&self, home: &Home, cfg: &EnvConfig, req: &LaunchRequest) -> String {
        use keainie_core::runlog;
        let words = &req.log_words;
        let cwd = req.cwd.as_ref().map(|d| d.display().to_string());
        let header = |settings: &str, winedebug: Option<&str>| {
            runlog::header(&runlog::Header {
                when: &runlog::now_text(words),
                program: &req.program,
                args: &req.args,
                cwd: cwd.as_deref(),
                settings,
                vars: &cfg.env,
                winedebug,
                words,
            })
        };
        if self.base().is_some() {
            // 别的设置都是 Wine 的
            return header(&fill(&words.settings_base, &[&self.info.id, &cfg.name]), None);
        }
        let graphics = match self.resolve_graphics(home, cfg) {
            Ok(g) if g == cfg.graphics => g.id().to_string(),
            Ok(g) => fill(&words.graphics_chosen, &[g.id(), cfg.graphics.id()]),
            Err(_) => cfg.graphics.id().to_string(),
        };
        let on = |b: bool| if b { words.on.as_str() } else { words.off.as_str() };
        let sync = serde_json::to_value(cfg.sync).ok().and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default();
        let settings = fill(
            &words.settings_line,
            &[
                &self.info.id,
                &cfg.name,
                &graphics,
                &sync,
                if cfg.advertise_avx { &words.avx_on } else { &words.avx_off },
                on(cfg.retina),
                &cfg.dpi.to_string(),
                on(cfg.shell),
                if cfg.gamepad_raw { &words.gamepad_raw } else { "XInput" },
            ],
        );
        let winedebug = cfg
            .env
            .get("WINEDEBUG")
            .cloned()
            .or_else(|| std::env::var("WINEDEBUG").ok())
            .unwrap_or_else(|| DEFAULT_WINEDEBUG.to_string());
        header(&settings, Some(&winedebug))
    }

    /// 用户给的 Mac 文件夹都让环境看得到：没有盘符的配一个；自己敲的参数里的 Mac 路径换成 Windows 路径。返回换好的请求。
    /// 配盘符只在这里和「用某个程序打开」那里（`open --with`）：别人写的文件夹走不到这一步（[`LaunchRequest::share`]）
    fn within_reach(&self, home: &Home, cfg: &EnvConfig, prefix: &Path, req: &LaunchRequest) -> Result<LaunchRequest> {
        // 新环境没有整盘的 Z:：Mac 上的程序（比如下载的安装包）和工作目录要先有盘符（ADR 0075）。
        // 自己敲的程序写成 Mac 路径才算给了一个 Mac 文件夹：写成 `C:\…` 的，那里可能是指到外面的链接。
        let program = Path::new(&req.program);
        let own = program.parent().filter(|_| req.typed && program.is_absolute());
        let mac_home = std::env::var_os("HOME").filter(|h| !h.is_empty()).map(PathBuf::from);
        for f in req.share.iter().map(PathBuf::as_path).chain(own) {
            // 程序自己的那个文件夹：在 `bin` 里的给到软件那一层
            let whole = mac_home
                .as_deref()
                .filter(|_| Some(f) == program.parent() && keainie_core::winpath::to_windows(prefix, f).is_none())
                .map(|mac_home| keainie_core::share::software_folder(home, mac_home, f));
            let f = whole.as_deref().unwrap_or(f);
            if let Some(mapped) = keainie_core::winpath::map_folder(prefix, f)? {
                let letter = mapped.letter;
                let letter = letter.to_string();
                eprintln!("{}", fill(&self.words.drive_mapped, &[&cfg.name, &f.display().to_string(), &letter]));
                if let Some(gone) = mapped.reclaimed {
                    eprintln!("{}", fill(&self.words.drive_reclaimed, &[&letter, &gone.display().to_string()]));
                }
            }
        }
        let sees = |folder: &&Path| keainie_core::winpath::to_windows(prefix, folder).is_some();
        let folder = keainie_core::winpath::to_mac(prefix, &req.program).unwrap_or_else(|| req.program.clone().into());
        let own = folder.parent().filter(|_| folder.is_file());
        let cwd = req.cwd.as_deref().filter(sees).or_else(|| own.filter(sees)).map(Path::to_path_buf);
        if !req.typed {
            return Ok(LaunchRequest { cwd, ..req.clone() });
        }
        // 参数里的 Mac 路径换成环境里看得到的 Windows 路径，所在的文件夹没有盘符就配一个（v5-4）。配不上盘符（都占满了、
        // 收不回来）不拦着启动，照原样给程序。日志的开头照换过的写
        let may_map = |folder: &Path| {
            mac_home.as_deref().is_some_and(|mac_home| keainie_core::share::shareable(home, mac_home, folder).is_ok())
        };
        let mut args = Vec::with_capacity(req.args.len());
        for arg in &req.args {
            match keainie_core::winpath::mac_path_argument(prefix, arg, may_map).ok().flatten() {
                Some((windows, mapped)) => {
                    if let Some(mapped) = mapped {
                        let path = Path::new(arg);
                        let folder = if path.is_dir() { path } else { path.parent().unwrap_or(path) };
                        let letter = mapped.letter.to_string();
                        eprintln!(
                            "{}",
                            fill(&self.words.drive_mapped, &[&cfg.name, &folder.display().to_string(), &letter])
                        );
                        if let Some(gone) = mapped.reclaimed {
                            eprintln!("{}", fill(&self.words.drive_reclaimed, &[&letter, &gone.display().to_string()]));
                        }
                    }
                    args.push(windows);
                }
                None => args.push(arg.clone()),
            }
        }
        Ok(LaunchRequest { args, cwd, ..req.clone() })
    }

    /// 用 Wine 开 `req` 说的程序的命令：图形层、环境变量都配好；Chromium 的程序要的开关加进 `req` 的参数里
    fn wine_program(&self, home: &Home, cfg: &EnvConfig, prefix: &Path, req: &mut LaunchRequest) -> Result<Command> {
        // 直接启动的 Chromium 程序补上 --in-process-gpu，不然窗口是黑的（B96，ADR 0138）。日志的开头照实际的参数写
        if let Some(why) = chromium::needs_switch(prefix, &req.program, &req.args) {
            let name = req.program.rsplit(['\\', '/']).next().unwrap_or(&req.program);
            let why = match why {
                chromium::Why::Listed => fill(&self.words.chromium_listed, &[]),
                chromium::Why::Files(files) => fill(&self.words.chromium_files, &[files]),
                chromium::Why::Pair(a, b) => {
                    fill(&self.words.chromium_files, &[&[a, b].join(&self.words.install_list_separator)])
                }
                chromium::Why::Exports(function) => fill(&self.words.chromium_exports, &[function]),
            };
            eprintln!("{}", fill(&self.words.chromium_switch, &[name, &why, chromium::SWITCH]));
            req.args.insert(0, chromium::SWITCH.to_string());
        }
        let graphics = self.graphics_env(home, cfg, Some(req))?;
        let mut cmd = self.command(home, cfg)?;
        // 用户在环境里自己设的同名变量优先。
        for (k, v) in graphics {
            if !cfg.env.contains_key(&k) {
                cmd.env(k, v);
            }
        }
        cmd.arg(&req.program).args(&req.args);
        Ok(cmd)
    }

    /// 运行时带 libSDL2（winebus 靠它把手柄映射成 XInput，ADR 0086）。
    fn sdl(&self) -> bool {
        self.info
            .entry
            .parent()
            .and_then(Path::parent)
            .is_some_and(|root| root.join("lib/libSDL2-2.0.0.dylib").is_file())
    }

    pub fn features(&self) -> Features {
        self.info.features
    }

    /// 运行这个运行时的程序：带上环境的 WINEPREFIX 和按配置算出的环境变量。
    /// 新环境的 Z: 指向这份运行时的 share/wine（换了运行时跟着改；旧环境的 Z: → / 不动，ADR 0075）。
    fn data_drive(&self, home: &Home, prefix: &Path) -> Result<()> {
        keainie_core::paths::check_managed_path(home.root(), &prefix.join("dosdevices"))?;
        let Some(root) = self.info.entry.parent().and_then(Path::parent) else { return Ok(()) };
        let data = root.join("share/wine");
        if data.is_dir() {
            keainie_core::winpath::set_data_drive(prefix, &data, &home.runtimes())?;
            // 所有环境共用这份数据：设成只读，一个环境里的程序经 Z: 改不了别的环境要加载的 Gecko、Mono（顾问审查 e630e2d）
            if data_writable(&data) {
                lock_data_with(&data, &self.words)?;
            }
        }
        Ok(())
    }

    fn command(&self, home: &Home, cfg: &EnvConfig) -> Result<Command> {
        let env_dir = home.env_dir(&cfg.name)?;
        let prefix = EnvConfig::prefix_dir(&env_dir);
        if cfg.env.get("WINEPREFIX").is_some_and(|p| Path::new(p) != prefix) {
            bail!(self.words.prefix_conflict.clone());
        }
        self.data_drive(home, &prefix)?;
        let mut cmd = Command::new(&self.info.entry);
        cmd.env("WINEPREFIX", &prefix);
        if std::env::var_os("WINEDEBUG").is_none() {
            cmd.env("WINEDEBUG", DEFAULT_WINEDEBUG);
        }
        let gst = if self.info.features.gstreamer { components::installed_gstreamer(home) } else { None };
        let mut vars = launch_env(cfg, &self.info.features, gst.as_deref());
        // 用户给这个环境设了 WINEDLLOVERRIDES 就只听那个；没设，终端里设的接在我们的后面
        let said = vars.iter().position(|(k, _)| k == OVERRIDES_VAR).map(|at| vars.remove(at).1);
        let shell = std::env::var(OVERRIDES_VAR).ok().filter(|_| !cfg.env.contains_key(OVERRIDES_VAR));
        vars.extend(vc_runtime::overrides(said, shell).map(|v| (OVERRIDES_VAR.to_string(), v)));
        for (k, v) in vars {
            cmd.env(k, v);
        }
        Ok(cmd)
    }
}

/// 按环境配置和运行时的能力算出要设的环境变量。单独拿出来是为了能测试。
///
/// 这些变量名来自各 Wine 分支和 Rosetta 的公开说明，是否生效取决于具体构建，以 docs/research 的实测为准。
///
/// `gst` 是装好的 GStreamer 组件目录（运行时有 winegstreamer 时才传），设上让 winegstreamer 找到它的变量。
pub fn launch_env(cfg: &EnvConfig, features: &Features, gst: Option<&Path>) -> Vec<(String, String)> {
    // 运行时缺 Mono（.NET）或 Gecko（网页控件）时禁用对应的 DLL：初始化和运行时升级后的自动更新都会
    // 弹窗问要不要下载它们，弹窗没人点就一直卡着。带齐了就不禁用，.NET 程序和网页控件都能用。
    let mut out: Vec<(String, String)> = Vec::new();
    // Windows 用户名：每个进程都要拿到同一个名字（会话开始时 wineboot 按它写 USERNAME、USERPROFILE）。
    if let Some(user) = &cfg.username {
        out.push((features::USER_NAME_VAR.into(), user.clone()));
    }
    if let Some(dlls) = addon_overrides(features) {
        out.push((OVERRIDES_VAR.into(), dlls.into()));
    }
    match cfg.sync {
        SyncMode::Auto | SyncMode::Msync => out.push(("WINEMSYNC".into(), "1".into())),
        SyncMode::Esync => out.push(("WINEESYNC".into(), "1".into())),
        SyncMode::Server => {}
    }
    // Rosetta 2 不管声不声明都能执行 AVX/AVX2 指令，这个变量只决定 cpuid 报不报 AVX。声明了，要求 AVX 的
    // 游戏才肯启动；但按 cpuid 选代码的程序（.NET 的 JIT、视频编解码）会改用 VEX 编码的指令，在 Rosetta 下
    // 比 SSE 慢得多（docs/research/rosetta-avx.md）。所以新环境默认不声明（ADR 0026）。
    // 关的时候明确设成 0，免得调用 keainie 的终端里设过的值漏进来。
    out.push(("ROSETTA_ADVERTISE_AVX".into(), if cfg.advertise_avx { "1" } else { "0" }.into()));
    // 32 位程序只能经 WoW64 跑的 Wine：不设的话，Wine 先去找不存在的 32 位加载器，找不到再经 `start.exe /exec`
    // 另开一个进程。多绕这一道，程序收到的命令行末尾多一个空格、盘符变小写，启动慢约 180 毫秒（B107、ADR 0178）。
    if features.wow64 {
        out.push(("WINEARCH".into(), "wow64".into()));
    }
    if let Some(dir) = gst {
        out.extend(gstreamer::launch_vars(dir));
    }
    // 用户为单个环境设的变量放在最后，可以覆盖上面的默认值。
    for (k, v) in &cfg.env {
        out.retain(|(ek, _)| ek != k);
        out.push((k.clone(), v.clone()));
    }
    out
}

impl Runtime for WineRuntime {
    fn info(&self) -> &RuntimeInfo {
        &self.info
    }

    fn init_env(&self, home: &Home, cfg: &mut EnvConfig) -> Result<()> {
        let env_dir = home.env_dir(&cfg.name)?;
        std::fs::create_dir_all(EnvConfig::prefix_dir(&env_dir))?;
        // 初始化时 Wine 会打印大量信息（比如 Vulkan 扩展列表），写进日志，不刷屏。
        std::fs::create_dir_all(home.logs())?;
        let log_path = home.logs().join(format!("{}-init.log", cfg.name));
        if let Some(base) = self.base() {
            return base.make(&EnvConfig::prefix_dir(&env_dir), &log_path);
        }
        let log = std::fs::File::create(&log_path)
            .with_context(|| fill(&self.words.log_create_failed, &[&log_path.display().to_string()]))?;
        let to_log = |cmd: &mut Command| -> Result<()> {
            cmd.stdout(log.try_clone()?).stderr(log.try_clone()?);
            Ok(())
        };
        // 运行时带齐 Mono（.NET）和 Gecko（网页控件）时，初始化会顺便装好它们（多花约 10 秒）；
        // 缺了就禁用对应的 DLL，否则 Wine 会弹窗问要不要下载，卡住自动化。见 launch_env。
        // 不带 --init：新环境里第一个程序启动时，Wine 自己会先跑一次 `wineboot --init` 建好环境、启动服务管理器
        // （ntdll 的 run_wineboot）。再明确要 --init 的话，第二个 wineboot 会不管已经在运行的那个，再启动一个
        // services.exe；两个服务管理器同时接请求，服务的启动确认会送到另一个那里，后面的程序启动 RPC 服务要等 40 秒
        // 超时（B20，docs/research/mono-gecko.md）。
        let mut boot = self.command(home, cfg)?;
        boot.arg("wineboot");
        to_log(&mut boot)?;
        run_to_end(&mut boot, Duration::from_secs(300), &self.words)
            .with_context(|| fill(&self.words.wineboot_failed, &[&log_path.display().to_string()]))?;
        // Retina、固定设置里的注册表项、DPI 合成一次导入（每多启动一次 Wine 的程序约多 0.45 秒，B35）。
        let mut batch = vec![retina_args(cfg.retina)];
        cfg.prefix_rev = 0;
        self.apply_settings(home, cfg, &log_path, Some(&mut batch))?;
        // 新建的 C 盘里没有设过 DPI，是 Wine 的默认 96。
        if cfg.dpi != keainie_core::env::DEFAULT_DPI {
            batch.push(dpi_args(cfg.dpi));
        }
        if cfg.shell {
            batch.push(shell_args(true));
        }
        add_modifier_keys(&mut batch, cfg, false, false);
        let raw = cfg.gamepad_raw || !self.sdl();
        batch.push(gamepad_args(raw));
        let prefix = EnvConfig::prefix_dir(&env_dir);
        batch.extend(vc_runtime::adds(&prefix));
        self.import_reg(home, cfg, &batch, &log_path)?;
        self.settle_vc_runtime(&prefix)?;
        cfg.retina_applied = cfg.retina;
        cfg.dpi_applied = cfg.dpi;
        cfg.shell_applied = cfg.shell;
        cfg.option_alt_applied = cfg.option_alt;
        cfg.command_ctrl_applied = cfg.command_ctrl;
        cfg.gamepad_raw_applied = raw;
        // 结束初始化的会话（约 0.2 秒，注册表照常存盘）：它的桌面进程是在写 Retina 之前启动的，
        // 会话没结束时接着运行的程序拿到的是旧的屏幕大小（Retina 屏上报成一半，实测 1280x720 而不是 2560x1440）。
        // 自己等它退出要 3.5 秒。
        self.stop_env(home, cfg, true)?;
        // 文稿、下载等文件夹不链到 Mac 上的真实文件夹，存档留在环境里（ADR 0040）。会话结束后再改。
        keainie_core::paths::check_managed_path(home.root(), &prefix.join("drive_c/users"))?;
        folders::unlink_host_folders(&prefix).with_context(|| self.words.unlink_folders_failed.clone())?;
        // 会话已经结束，改得了注册表文件
        self.sync_fonts(&prefix);
        // 不把整个 Mac 文件系统映射成 Z:，环境外的程序要用时只映射它所在的文件夹；
        // Z: 改成指向运行时的 share/wine，Gecko、Mono 靠它找到（ADR 0075）
        keainie_core::paths::check_managed_path(home.root(), &prefix.join("dosdevices"))?;
        if keainie_core::winpath::remove_root_drive(&prefix)? {
            self.data_drive(home, &prefix)?;
        }
        Ok(())
    }

    fn upgrade_env(&self, home: &Home, cfg: &mut EnvConfig) -> Result<bool> {
        // 要补的都是 Wine 的登记项和 dll，底座的环境没有要补的
        if self.base().is_some() {
            return Ok(false);
        }
        let sdl = self.sdl();
        let prefix = EnvConfig::prefix_dir(&home.env_dir(&cfg.name)?);
        if cfg.prefix_rev >= latest_prefix_rev() && config_adds(cfg, sdl).is_empty() && vc_runtime::settled(&prefix) {
            return Ok(false);
        }
        std::fs::create_dir_all(home.logs())?;
        let log_path = home.logs().join(format!("{}-upgrade.log", cfg.name));
        let before = cfg.prefix_rev;
        // 手柄模式 winebus 只在环境启动时读：写注册表时启动的会话里它已经按旧设置起来了。环境本来空着时，
        // 写完等会话自然退出，避免误停检查之后启动的程序，接着启动的程序就是新设置；本来有程序在运行就不动它，下次环境重启时生效。
        // 只剩上次留着的服务端也算空着：先停掉它（ADR 0210），不然它让环境看着不空，新设置要等它自己退出才生效。
        let restart = (cfg.gamepad_raw || !sdl) != cfg.gamepad_raw_applied
            && procs::session(&prefix) != procs::Session::Busy
            && self.wait_idle(home, cfg, Duration::from_secs(10)).is_ok()
            && procs::in_prefix(&prefix).is_empty();
        let pending = (cfg.gamepad_raw || !sdl) != cfg.gamepad_raw_applied && !restart;
        self.apply_settings(home, cfg, &log_path, None)?;
        let config = self.apply_config(home, cfg, &log_path)?;
        // 手柄的新设置写好了，但这次没重启会话（还有程序在用、等不到它空着）：说一声，不然以为已经生效了（Codex T-221）
        if pending {
            eprintln!("{}", fill(&self.words.gamepad_pending, &[&cfg.name]));
        }
        if restart {
            self.wait_idle(home, cfg, Duration::from_secs(15))
                .with_context(|| self.words.gamepad_wait_failed.clone())?;
        }
        Ok(cfg.prefix_rev != before || config)
    }

    fn stop_env(&self, home: &Home, cfg: &EnvConfig, force: bool) -> Result<()> {
        let prefix = EnvConfig::prefix_dir(&home.env_dir(&cfg.name)?);
        if !prefix.is_dir() {
            return Ok(());
        }
        if let Some(base) = self.base() {
            return base.stop(&prefix, force);
        }
        // wineserver -k 一声不问就结束它们：没存的就没了，所以还开着的先告诉用户
        if !force {
            Self::check_programs(&prefix)?;
        }
        let server = self.info.entry.with_file_name("wineserver");
        // -k：结束这个环境的 wineserver 和它管的所有进程。没有在运行时它返回非零，不算错。
        let _ = Command::new(&server)
            .env("WINEPREFIX", &prefix)
            .arg("-k")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .with_context(|| fill(&self.words.run_failed, &[&server.display().to_string()]))?;
        self.wait_idle(home, cfg, Duration::from_secs(30)).with_context(|| self.words.stop_wait_failed.clone())
    }

    fn wait_idle(&self, home: &Home, cfg: &EnvConfig, limit: Duration) -> Result<()> {
        let prefix = EnvConfig::prefix_dir(&home.env_dir(&cfg.name)?);
        if !prefix.is_dir() {
            return Ok(());
        }
        if let Some(base) = self.base() {
            return base.wait(&prefix, limit);
        }
        // 以前用 `wineserver -w` 等服务端自己退出（程序都结束后它只留 3 秒）。现在它可能留着等下次启动（ADR 0210）：
        // 连续几次都只剩它和 Wine 自带的服务时停掉它；还有程序、说不准就只等（ADR 0212）。
        let start = Instant::now();
        let gone = procs::settle(
            || procs::session(&prefix),
            || {
                // 停也算在总的时限里：剩下的不够就不停了，最后再看一次（Codex T-221）
                let left = limit.saturating_sub(start.elapsed()).min(Duration::from_secs(10));
                if left.is_zero() {
                    return;
                }
                let mut kill = Command::new(self.info.entry.with_file_name("wineserver"));
                kill.env("WINEPREFIX", &prefix).arg("-k").stdout(Stdio::null()).stderr(Stdio::null());
                // 这期间服务端自己退出了的话 -k 返回非零，不算错；结果看下一次扫描
                let _ = run_to_end(&mut kill, left, &self.words);
            },
            || {
                std::thread::sleep(Duration::from_millis(100));
                start.elapsed() <= limit
            },
        );
        if !gone {
            bail!(fill(&self.words.wait_timeout, &[&limit.as_secs().to_string()]));
        }
        Ok(())
    }

    fn keep_session(&self, home: &Home, cfg: &EnvConfig) -> Result<bool> {
        let prefix = EnvConfig::prefix_dir(&home.env_dir(&cfg.name)?);
        // 底座没有服务端，开一次本来就快，没有要留的
        if self.base().is_some() || !prefix.is_dir() || procs::server_pid(&prefix).is_some() {
            return Ok(false);
        }
        // 趁服务端还没起来：它一起来就把注册表文件读进去了
        self.sync_fonts(&prefix);
        if cfg.linger == 0 {
            return Ok(false);
        }
        // 服务端拿到的环境变量和 wine 自己起它时一样（前缀、同步方式这些两边要一致）
        let wine = self.command(home, cfg)?;
        let mut server = Command::new(self.info.entry.with_file_name("wineserver"));
        for (key, value) in wine.get_envs() {
            match value {
                Some(v) => server.env(key, v),
                None => server.env_remove(key),
            };
        }
        // -p 秒数：没有程序以后再留这么久（Wine 默认 3 秒）。它准备好才返回、自己转到后台。
        // 输出不接 keainie 的：它留在后台拿着管道的写端，读的一方（Keainie.app）就等不到结束（ADR 0207）
        server.arg(format!("-p{}", cfg.linger)).stdout(Stdio::null()).stderr(Stdio::null());
        // 起不来（比如这时另一个刚起来）不要紧：wine 会照常自己起一个
        Ok(run_to_end(&mut server, Duration::from_secs(10), &self.words).is_ok())
    }

    fn launch(&self, home: &Home, cfg: &EnvConfig, req: &LaunchRequest) -> Result<Child> {
        let prefix = EnvConfig::prefix_dir(&home.env_dir(&cfg.name)?);
        let mut req = self.within_reach(home, cfg, &prefix, req)?;
        let mut cmd = match self.base() {
            Some(base) => {
                self.resolve_graphics(home, cfg)?;
                let mut cmd = base.program(&prefix, &req.program, &req.args)?;
                base::configure(&mut cmd, &cfg.env)?;
                cmd
            }
            None => self.wine_program(home, cfg, &prefix, &mut req)?,
        };
        if let Some(dir) = &req.cwd {
            cmd.current_dir(dir);
        } else if std::env::current_dir().ok().and_then(|d| keainie_core::winpath::to_windows(&prefix, &d)).is_none() {
            // 继承来的当前文件夹（比如终端所在的文件夹）环境里看不到：从 C 盘开始，不为它映射盘符
            cmd.current_dir(prefix.join("drive_c"));
        }
        let mut output = None;
        if let Some(log) = &req.log {
            if let Some(parent) = log.parent() {
                std::fs::create_dir_all(parent)?;
            }
            // 追加方式打开：程序退出后还在运行的进程（wineserver、子进程）和 keainie 写的结尾都接在文件末尾，谁也不盖掉谁
            let mut f = std::fs::File::options()
                .create(true)
                .append(true)
                .open(log)
                .with_context(|| fill(&self.words.log_create_failed, &[&log.display().to_string()]))?;
            use std::io::Write as _;
            f.write_all(self.log_header(home, cfg, &req).as_bytes())
                .with_context(|| fill(&self.words.log_write_failed, &[&log.display().to_string()]))?;
            output = Some(f);
        }
        let start = |cmd: &mut Command| -> Result<Child> {
            if let Some(log) = &output {
                cmd.stdout(log.try_clone()?).stderr(log.try_clone()?);
                if self.base().is_some() {
                    // 接去记日志的不是用户转走的：窗口程序照双击开的，没有标准输入输出
                    cmd.env(base::LOGGED, "1");
                }
            }
            let from = Path::new(cmd.get_program()).display().to_string();
            cmd.spawn().with_context(|| fill(&self.words.start_failed, &[&from]))
        };
        let mut child =
            start(&mut cmd).or_else(|error| match self.base().and_then(|base| base.without_shell(&cmd)) {
                Some(mut again) => start(&mut again),
                None => Err(error),
            })?;
        if let Some(base) = self.base() {
            base.shown(&prefix, &mut child);
        }
        Ok(child)
    }
}

/// 运行时的数据文件夹（`share/wine`）还能不能写：只看它自己的权限（[`lock_data`] 最后才改它）。
pub fn data_writable(data: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::symlink_metadata(data).is_ok_and(|m| m.permissions().mode() & 0o222 != 0)
}

/// 把运行时的数据文件夹连同里面的文件、文件夹都去掉写权限（ADR 0075 补充）。符号链接不动。先改里面的，
/// 最后改它自己，中途失败下次还会重来。已经只读时什么也不做，返回 false。
/// Wine 运行时不往这里写（实测所有装好的运行时，安装以后都没有改动过的文件）。删运行时前要先 `chmod -R u+w`。
pub fn lock_data(data: &Path) -> Result<bool> {
    lock_data_with(data, &Words::default())
}

/// 同 [`lock_data`]，出错照 `words` 说
pub fn lock_data_with(data: &Path, words: &Words) -> Result<bool> {
    use std::os::unix::fs::PermissionsExt;
    fn strip(p: &Path, words: &Words) -> Result<()> {
        let m = std::fs::symlink_metadata(p)?;
        if m.file_type().is_symlink() {
            return Ok(());
        }
        if m.is_dir() {
            for e in std::fs::read_dir(p)? {
                strip(&e?.path(), words)?;
            }
        }
        let mut perm = m.permissions();
        perm.set_mode(perm.mode() & !0o222);
        std::fs::set_permissions(p, perm).with_context(|| fill(&words.permission_failed, &[&p.display().to_string()]))
    }
    if !data_writable(data) {
        return Ok(false);
    }
    strip(data, words)?;
    Ok(true)
}

/// [`lock_data`] 的反过来：`dir` 连同里面的东西都加上自己的写权限（删运行时、往 share/wine 里补东西之前，顾问审查 938a38e）。
/// 符号链接不动。
pub fn unlock_data(dir: &Path) -> Result<()> {
    unlock_data_with(dir, &Words::default())
}

/// 同 [`unlock_data`]，出错照 `words` 说
pub fn unlock_data_with(dir: &Path, words: &Words) -> Result<()> {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    let m = std::fs::symlink_metadata(dir)?;
    // 多处共用同一个文件时，改权限会影响其它名字。只需父目录可写就能移走这里这一份。
    if m.file_type().is_symlink() || (m.is_file() && m.nlink() > 1) {
        return Ok(());
    }
    let mut perm = m.permissions();
    if perm.mode() & 0o200 == 0 {
        perm.set_mode(perm.mode() | 0o200);
        std::fs::set_permissions(dir, perm)
            .with_context(|| fill(&words.permission_failed, &[&dir.display().to_string()]))?;
    }
    if m.is_dir() {
        for e in std::fs::read_dir(dir)? {
            unlock_data_with(&e?.path(), words)?;
        }
    }
    Ok(())
}

/// `wine --version` 的输出里的版本号：`wine-11.0` → `[11, 0]`，`wine-10.0 (Staging)`、`wine-11.0-rc2` 只取数字部分。
/// 看不懂的返回 None（B56，ADR 0063）。
pub fn wine_version(text: &str) -> Option<Vec<u32>> {
    let rest = text.trim().strip_prefix("wine-")?;
    let end = rest.find(|c: char| !(c.is_ascii_digit() || c == '.')).unwrap_or(rest.len());
    rest[..end].split('.').map(|s| s.parse().ok()).collect()
}

/// `a` 比 `b` 低（缺的位数当 0：10 和 10.0 一样）。
pub fn version_lower(a: &[u32], b: &[u32]) -> bool {
    let n = a.len().max(b.len());
    let pad = |v: &[u32]| (0..n).map(|i| v.get(i).copied().unwrap_or(0)).collect::<Vec<_>>();
    pad(a) < pad(b)
}

fn probe_version(entry: &Path, words: &Words) -> Result<String> {
    let out = Command::new(entry).arg("--version").stdin(Stdio::null()).output()?;
    let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if !out.status.success() || text.is_empty() {
        bail!(words.no_version.clone());
    }
    Ok(text)
}

/// 运行到结束，超时就杀掉。Wine 的初始化偶尔会卡在弹窗上，不能无限等。
fn run_to_end(cmd: &mut Command, limit: Duration, words: &Words) -> Result<()> {
    let mut child = cmd.stdin(Stdio::null()).spawn()?;
    let start = Instant::now();
    // 先密后疏：1 毫秒起翻倍到 100 毫秒。`wineserver -p30` 约 29 毫秒就返回，每次睡 100 毫秒的话冷启动要白等七十来毫秒（ADR 0210）
    let mut nap = Duration::from_millis(1);
    loop {
        if let Some(status) = child.try_wait()? {
            if !status.success() {
                let code = status.code().map_or_else(|| status.to_string(), |c| c.to_string());
                bail!(fill(&words.exit_code, &[&code]));
            }
            return Ok(());
        }
        if start.elapsed() > limit {
            let _ = child.kill();
            let _ = child.wait();
            bail!(fill(&words.stopped_after, &[&limit.as_secs().to_string()]));
        }
        std::thread::sleep(nap);
        nap = (nap * 2).min(Duration::from_millis(100));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleanup_keeps_shared_file_permissions() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("keainie-shared-runtime-file-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let file = dir.join("file");
        let alias = dir.join("alias");
        std::fs::write(&file, b"x").unwrap();
        std::fs::hard_link(&file, &alias).unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o444)).unwrap();
        unlock_data(&dir).unwrap();
        assert_eq!(std::fs::metadata(&alias).unwrap().permissions().mode() & 0o777, 0o444);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn runtime_data_becomes_read_only() {
        use std::os::unix::fs::PermissionsExt;
        let root = std::env::temp_dir().join(format!("keainie-rodata-{}", std::process::id()));
        let data = root.join("rt/share/wine");
        std::fs::create_dir_all(data.join("gecko")).unwrap();
        std::fs::write(data.join("gecko/xul.dll"), b"x").unwrap();
        assert!(data_writable(&data));
        assert!(lock_data(&data).unwrap());
        assert!(!data_writable(&data));
        // 文件改不了，文件夹里加不了、删不了东西
        assert!(std::fs::write(data.join("gecko/xul.dll"), b"evil").is_err());
        assert!(std::fs::write(data.join("gecko/new.dll"), b"evil").is_err());
        assert!(std::fs::remove_file(data.join("gecko/xul.dll")).is_err());
        assert_eq!(std::fs::read(data.join("gecko/xul.dll")).unwrap(), b"x");
        // 已经是只读就不再动；运行时最外层还能整个移走（移到废纸篓）
        assert!(!lock_data(&data).unwrap());
        std::fs::rename(root.join("rt"), root.join("moved")).unwrap();
        // 清理：先恢复可写
        for e in walk(&root.join("moved")) {
            let mut perm = std::fs::symlink_metadata(&e).unwrap().permissions();
            perm.set_mode(perm.mode() | 0o200);
            std::fs::set_permissions(&e, perm).unwrap();
        }
        std::fs::remove_dir_all(&root).unwrap();
    }

    fn walk(dir: &Path) -> Vec<PathBuf> {
        let mut out = vec![dir.to_path_buf()];
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            if e.file_type().unwrap().is_dir() {
                out.extend(walk(&e.path()));
            } else {
                out.push(e.path());
            }
        }
        out
    }

    #[test]
    fn wine_versions() {
        assert_eq!(wine_version("wine-11.0"), Some(vec![11, 0]));
        assert_eq!(wine_version("wine-10.0 (Staging)\n"), Some(vec![10, 0]));
        assert_eq!(wine_version("wine-11.0-rc2"), Some(vec![11, 0]));
        assert_eq!(wine_version("wine-9.21"), Some(vec![9, 21]));
        assert_eq!(wine_version("wine-8.0.2"), Some(vec![8, 0, 2]));
        for bad in ["", "11.0", "wine-", "wine-x", "wine-.10", "wine-10..1", "wine-10.", "CrossOver 26"] {
            assert_eq!(wine_version(bad), None, "{bad}");
        }
        assert!(version_lower(&[10, 0], &[11, 0]));
        assert!(version_lower(&[9, 21], &[10]));
        assert!(version_lower(&[8, 0], &[8, 0, 2]));
        assert!(!version_lower(&[11], &[11, 0]) && !version_lower(&[11, 0], &[11]));
        assert!(!version_lower(&[11, 0], &[10, 9]));
    }

    fn recording_runtime(entry: PathBuf) -> WineRuntime {
        WineRuntime {
            info: RuntimeInfo {
                id: "fixture".into(),
                kind: RuntimeKind::Wine,
                version: "test".into(),
                entry,
                archs: vec![],
                needs_rosetta: false,
                source: "test".into(),
                features: Features::default(),
            },
            shader_cache_old: None,
            app_folders: vec![],
            words: Words::default(),
        }
    }

    #[test]
    fn conflicting_custom_prefix_is_reported_before_launch() {
        let home = Home::at(std::env::temp_dir().join(format!("keainie-prefix-test-{}", std::process::id())));
        let rt = recording_runtime(home.root().join("record"));
        let mut cfg = EnvConfig::new("game", "fixture").unwrap();
        cfg.env.insert("WINEPREFIX".into(), home.root().join("other").display().to_string());
        assert!(rt.command(&home, &cfg).is_err());
        cfg.env
            .insert("WINEPREFIX".into(), EnvConfig::prefix_dir(&home.env_dir("game").unwrap()).display().to_string());
        assert!(rt.command(&home, &cfg).is_ok());

        // 照交进来的字说（ADR 0213 第二十七轮）：英文的字报英文，默认是中文原文
        cfg.env.insert("WINEPREFIX".into(), home.root().join("other").display().to_string());
        let mut english = recording_runtime(home.root().join("record"));
        english.words.prefix_conflict = "WINEPREFIX does not match".into();
        assert_eq!(english.command(&home, &cfg).unwrap_err().to_string(), "WINEPREFIX does not match");
        assert!(rt.command(&home, &cfg).unwrap_err().to_string().starts_with("环境变量 WINEPREFIX 和所选环境不一致"));
    }

    /// 等程序结束超时、退出码不是 0 时的话照交进来的字说（ADR 0213 第二十七轮）
    #[test]
    fn waiting_errors_follow_the_words() {
        let mut words =
            Words { exit_code: "exit code %@".into(), stopped_after: "stopped after %@ s".into(), ..Words::default() };
        let failed = run_to_end(Command::new("/usr/bin/false").arg("x"), Duration::from_secs(10), &words);
        assert_eq!(failed.unwrap_err().to_string(), "exit code 1");
        let slow = run_to_end(Command::new("/bin/sleep").arg("5"), Duration::from_millis(200), &words);
        assert_eq!(slow.unwrap_err().to_string(), "stopped after 0 s");
        words = Words::default();
        let failed = run_to_end(Command::new("/usr/bin/false").arg("x"), Duration::from_secs(10), &words);
        assert_eq!(failed.unwrap_err().to_string(), "退出码 1");
    }

    /// 直接启动的 Chromium 程序：开关紧跟在程序名后面，日志开头写的参数也带着它（B96，ADR 0138）。
    #[test]
    fn launch_adds_the_switch_right_after_a_chromium_program() {
        use std::os::unix::fs::PermissionsExt;
        let root = std::env::temp_dir().join(format!("keainie-launch-chromium-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir(&root).unwrap();
        let root = root.canonicalize().unwrap();
        let home = Home::at(&root);
        let cfg = EnvConfig::new("game", "fixture").unwrap();
        let prefix = EnvConfig::prefix_dir(&home.env_dir(&cfg.name).unwrap());
        let dir = prefix.join("drive_c/Launcher");
        std::fs::create_dir_all(&dir).unwrap();
        let file = root.join("record-args");
        std::fs::write(&file, "#!/bin/sh\nprintf '实际参数=<%s>\\n' \"$@\"\n").unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o700)).unwrap();
        let rt = recording_runtime(file);
        let exe = dir.join("Launcher.exe");
        std::fs::write(&exe, b"MZ").unwrap();
        let run = |files: &[&str], args: &[&str]| -> String {
            for f in ["libcef.dll", "chrome_elf.dll"] {
                let _ = std::fs::remove_file(dir.join(f));
            }
            for f in files {
                std::fs::write(dir.join(f), b"").unwrap();
            }
            let log = home.logs().join(format!("launch-{}.log", files.len() * 10 + args.len()));
            let req = LaunchRequest {
                program: exe.display().to_string(),
                args: args.iter().map(|s| s.to_string()).collect(),
                cwd: Some(dir.clone()),
                log: Some(log.clone()),
                ..Default::default()
            };
            assert!(rt.launch(&home, &cfg, &req).unwrap().wait().unwrap().success());
            std::fs::read_to_string(&log).unwrap()
        };
        let program = format!("实际参数=<{}>\n", exe.display());
        let text = run(&["libcef.dll"], &["--url", "a -- b"]);
        assert!(
            text.contains(&format!("{program}实际参数=<--in-process-gpu>\n实际参数=<--url>\n实际参数=<a -- b>\n")),
            "{text}"
        );
        assert!(text.contains("--in-process-gpu --url"), "日志开头的参数也要带着：{text}");
        let text = run(&[], &["--url"]);
        assert!(text.contains(&format!("{program}实际参数=<--url>\n")) && !text.contains("in-process"), "{text}");
        let text = run(&["chrome_elf.dll"], &["--type=renderer"]);
        assert!(!text.contains("in-process"), "子进程不加：{text}");
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// [`programs_in_a_wine_environment_are_not_ended_unasked`] 开的那个程序：标准输入关了才走
    #[test]
    fn stays_open() {
        if std::env::var_os("KEAINIE_STAYS_OPEN").is_some() {
            let _ = std::io::read_to_string(std::io::stdin());
        }
    }

    /// Wine 的环境：还开着程序时先告诉用户是谁，什么也不动；用户定了强行结束，才叫 wineserver 去结束它们
    #[test]
    fn programs_in_a_wine_environment_are_not_ended_unasked() {
        use keainie_core::runtime::{Staying, StillOpen};
        use std::os::unix::fs::PermissionsExt;
        use std::os::unix::process::CommandExt;
        let root = std::env::temp_dir().join(format!("keainie-wine-stop-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("rt/bin")).unwrap();
        let root = root.canonicalize().unwrap();
        let home = Home::at(root.clone());
        let cfg = EnvConfig::new("game", "test").unwrap();
        let prefix = EnvConfig::prefix_dir(&home.env_dir("game").unwrap());
        std::fs::create_dir_all(&prefix).unwrap();
        let (wine, server, asked) = (root.join("rt/bin/wine"), root.join("rt/bin/wineserver"), root.join("asked"));
        std::fs::copy(std::env::current_exe().unwrap(), &wine).unwrap();
        std::fs::write(&server, format!("#!/bin/sh\necho \"$WINEPREFIX $*\" >> '{}'\n", asked.display())).unwrap();
        std::fs::set_permissions(&server, std::fs::Permissions::from_mode(0o700)).unwrap();
        let rt = recording_runtime(wine.clone());

        // 看上去和真的一样：映像是 Wine 的加载器，参数头一个是 Windows 路径，变量里写着是哪个环境
        let mut game = Command::new(&wine)
            .arg0(r"C:\app\Game.exe")
            .args(["--exact", "tests::stays_open"])
            .env("WINEPREFIX", &prefix)
            .env("KEAINIE_STAYS_OPEN", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let since = Instant::now();
        while procs::programs(&prefix).is_empty() && since.elapsed() < Duration::from_secs(10) {
            std::thread::sleep(Duration::from_millis(10));
        }
        for error in [rt.stop_session(&home, &cfg).unwrap_err(), rt.stop_env(&home, &cfg, false).unwrap_err()] {
            let open = error.downcast_ref::<StillOpen>().expect("说得出是谁");
            assert_eq!((open.why, &open.programs[..]), (Staying::Open, &["Game.exe".to_string()][..]));
        }
        assert!(!asked.exists() && game.try_wait().unwrap().is_none(), "什么也没动");
        // ADR 0210：另一环境连服务端也没有。单独停止不必发 -k，删除前的旧入口照旧。
        let other = EnvConfig::new("other", "test").unwrap();
        std::fs::create_dir_all(EnvConfig::prefix_dir(&home.env_dir("other").unwrap())).unwrap();
        rt.stop_session(&home, &other).unwrap();
        assert!(!asked.exists() && game.try_wait().unwrap().is_none());
        rt.stop_env(&home, &other, false).unwrap();
        assert!(std::fs::read_to_string(&asked).unwrap().ends_with("envs/other/prefix -k\n"));

        rt.stop_env(&home, &cfg, true).unwrap();
        assert!(std::fs::read_to_string(&asked).unwrap().ends_with("envs/game/prefix -k\n"));
        drop(game.stdin.take());
        game.wait().unwrap();
        rt.stop_env(&home, &cfg, false).unwrap();
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// ADR 0075、0320：新盘符只配给用户自己给的文件夹。别人写的程序、起始文件夹、参数（快捷方式、图标、光盘的 autorun.inf）
    /// 指到环境外面的，一个盘符也不加；参数原样给，从程序自己的文件夹开始
    #[test]
    fn only_folders_the_user_gave_become_drives() {
        use std::os::unix::fs::{symlink, PermissionsExt};
        // ADR 0075：不能向上共享主目录的 .keainie。临时目录本身可能在里面，给这道题单独的主目录。
        let temp = std::env::temp_dir();
        if std::env::var_os("HOME").as_deref() != Some(temp.as_os_str()) {
            let status = Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "tests::only_folders_the_user_gave_become_drives"])
                .env("HOME", &temp)
                .env("TMPDIR", &temp)
                .status()
                .unwrap();
            assert!(status.success());
            return;
        }
        let root = temp.join(format!("keainie-given-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let home = Home::at(root.join(".keainie"));
        let cfg = EnvConfig::new("game", "fixture").unwrap();
        let prefix = EnvConfig::prefix_dir(&home.env_dir(&cfg.name).unwrap());
        for folder in [prefix.join("drive_c/App"), prefix.join("dosdevices"), root.join("Documents")] {
            std::fs::create_dir_all(folder).unwrap();
        }
        let root = root.canonicalize().unwrap();
        symlink("../drive_c", prefix.join("dosdevices/c:")).unwrap();
        symlink(root.join("Documents"), prefix.join("drive_c/out")).unwrap();
        for file in [prefix.join("drive_c/App/a.exe"), root.join("Documents/a.exe"), root.join("Documents/secret.txt")]
        {
            std::fs::write(file, b"MZ").unwrap();
        }
        let file = root.join("record");
        std::fs::write(&file, "#!/bin/sh\nshift\nprintf '<%s>' \"$(pwd -P)\" \"$@\"\n").unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o700)).unwrap();
        let rt = recording_runtime(file);
        let run = |req: LaunchRequest| {
            let log = home.logs().join("given.log");
            let req = LaunchRequest { log: Some(log.clone()), ..req };
            assert!(rt.launch(&home, &cfg, &req).unwrap().wait().unwrap().success());
            let text = std::fs::read_to_string(&log).unwrap();
            let shown = text.lines().last().unwrap().replace(root.to_str().unwrap(), "~");
            let mut drives: Vec<_> =
                std::fs::read_dir(prefix.join("dosdevices")).unwrap().map(|e| e.unwrap().file_name()).collect();
            drives.sort();
            (shown, drives.iter().map(|d| d.to_str().unwrap()).collect::<Vec<_>>().join(" "))
        };
        let (secret, own) = (root.join("Documents/secret.txt"), "~/.keainie/envs/game/prefix/drive_c/App");
        let written = |cwd: &str| LaunchRequest {
            program: r"C:\App\a.exe".into(),
            args: vec![secret.display().to_string()],
            cwd: Some(cwd.into()),
            ..Default::default()
        };
        let link = prefix.join("dosdevices/c:/out");
        for cwd in ["/", root.to_str().unwrap(), root.join("Documents").to_str().unwrap(), link.to_str().unwrap()] {
            assert_eq!(run(written(cwd)), (format!("<{own}><~/Documents/secret.txt>"), "c:".into()), "{cwd}");
        }
        // 图标建好以后，程序的文件夹自己换成了链接
        std::fs::rename(prefix.join("drive_c/App"), prefix.join("drive_c/was")).unwrap();
        symlink(root.join("Documents"), prefix.join("drive_c/App")).unwrap();
        let moved = prefix.join("dosdevices/c:/App");
        assert_eq!(run(written(moved.to_str().unwrap())).1, "c:");
        std::fs::remove_file(prefix.join("drive_c/App")).unwrap();
        std::fs::rename(prefix.join("drive_c/was"), prefix.join("drive_c/App")).unwrap();
        // 用户双击的文件在的文件夹配一个；用户自己敲的，参数里的也配，换成 Windows 的
        let share = vec![root.join("Documents")];
        let opened =
            LaunchRequest { program: root.join("Documents/a.exe").display().to_string(), share, ..Default::default() };
        assert_eq!(run(opened), ("<~/Documents>".into(), "c: y:".into()));
        std::fs::remove_file(prefix.join("dosdevices/y:")).unwrap();
        std::fs::create_dir(root.join("Movies")).unwrap();
        std::fs::write(root.join("Movies/m.txt"), b"").unwrap();
        // 在 bin 里的，软件自己的整个文件夹都看得见
        std::fs::create_dir_all(root.join("Soft/bin")).unwrap();
        std::fs::write(root.join("Soft/bin/a.exe"), b"").unwrap();
        let deep = root.join("Soft/bin");
        let opened = LaunchRequest {
            program: deep.join("a.exe").display().to_string(),
            share: vec![deep],
            ..Default::default()
        };
        assert_eq!(run(opened).1, "c: y:");
        assert_eq!(std::fs::read_link(prefix.join("dosdevices/y:")).unwrap(), root.join("Soft"));
        std::fs::remove_file(prefix.join("dosdevices/y:")).unwrap();
        // 主目录这样的不给；它下面的给
        let typed = |arg: &str| LaunchRequest {
            args: vec![root.join(arg).display().to_string()],
            typed: true,
            ..written(own.replacen('~', root.to_str().unwrap(), 1).as_str())
        };
        assert_eq!(run(typed("Movies/m.txt")), (format!("<{own}><Y:\\m.txt>"), "c: y:".into()));
        // 敲的是 Windows 路径，不算给了 Mac 文件夹：那里是指到外面的链接，也不配
        std::fs::remove_file(prefix.join("dosdevices/y:")).unwrap();
        let through = LaunchRequest { program: r"C:\out\a.exe".into(), typed: true, ..written(link.to_str().unwrap()) };
        assert_eq!(run(LaunchRequest { args: vec![], ..through }).1, "c:");
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 下面三个测试用的假 Wine：把要导入的 .reg 接在 `seen` 后面；有 `fail` 这个文件时导入的退出码是 1
    struct FakeWine {
        home: Home,
        rt: WineRuntime,
    }

    impl FakeWine {
        fn new(tag: &str) -> Self {
            use std::os::unix::fs::PermissionsExt;
            let root = std::env::temp_dir().join(format!("keainie-vc-{tag}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&root);
            std::fs::create_dir(&root).unwrap();
            let root = root.canonicalize().unwrap();
            let import = r#"#!/bin/sh
[ "$1" = reg ] || exit 0
cd "$WINEPREFIX/../../.." && cat "$WINEPREFIX/drive_c/windows/temp/keainie-init.reg" >> seen && [ ! -e fail ]
"#;
            for (name, script) in [("wine", import), ("wineserver", "#!/bin/sh\n")] {
                std::fs::write(root.join(name), script).unwrap();
                std::fs::set_permissions(root.join(name), std::fs::Permissions::from_mode(0o700)).unwrap();
            }
            Self { rt: recording_runtime(root.join("wine")), home: Home::at(root) }
        }

        /// 别的设置都写过的已有环境，`reg` 是它的 user.reg
        fn env(&self, name: &str, reg: &str) -> EnvConfig {
            let mut cfg = EnvConfig::new(name, "fixture").unwrap();
            cfg.prefix_rev = latest_prefix_rev();
            (cfg.retina_applied, cfg.dpi_applied) = (cfg.retina, cfg.dpi);
            std::fs::create_dir_all(self.prefix(name).join("dosdevices")).unwrap();
            std::fs::write(self.prefix(name).join("user.reg"), reg).unwrap();
            cfg
        }

        fn prefix(&self, name: &str) -> PathBuf {
            EnvConfig::prefix_dir(&self.home.env_dir(name).unwrap())
        }

        fn settled(&self, name: &str) -> bool {
            vc_runtime::settled(&self.prefix(name))
        }

        fn fail(&self, on: bool) {
            let file = self.home.root().join("fail");
            if on { std::fs::write(file, "") } else { std::fs::remove_file(file) }.unwrap();
        }

        /// 上次看过以后导入了什么
        fn seen(&self) -> String {
            let file = self.home.root().join("seen");
            let text = std::fs::read_to_string(&file).unwrap_or_default();
            let _ = std::fs::remove_file(file);
            text
        }
    }

    impl Drop for FakeWine {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(self.home.root());
        }
    }

    /// 已有的环境第一次启动前把 VC 运行库的装载次序写进注册表，只写一次；用户都设过的不起 Wine，也算写过
    #[test]
    fn vc_runtime_preference_is_written_once() {
        let wine = FakeWine::new("upgrade");
        let head = "[Software\\\\Wine\\\\DllOverrides] 1\n";
        let mut cfg = wine.env("game", &format!("{head}\"msvcp140\"=\"builtin\"\n"));
        assert!(wine.rt.upgrade_env(&wine.home, &mut cfg).unwrap());
        let text = wine.seen();
        assert!(
            text.contains("[HKEY_CURRENT_USER\\Software\\Wine\\DllOverrides]\r\n\"vcruntime140\"=\"native,builtin\""),
            "{text}"
        );
        assert!(!text.contains("\"msvcp140\""), "用户设过的不写：{text}");
        assert!(!wine.rt.upgrade_env(&wine.home, &mut cfg).unwrap());
        assert_eq!(wine.seen(), "", "只写一次");

        let set: String = vc_runtime::LIBRARIES.iter().map(|l| format!("\"{l}\"=\"builtin\"\n")).collect();
        let mut cfg = wine.env("mine", &format!("{head}{set}"));
        assert!(!wine.rt.upgrade_env(&wine.home, &mut cfg).unwrap());
        assert_eq!(wine.seen(), "");
        assert!(wine.settled("mine"));
    }

    /// 新环境初始化时就写好、记下写过，第一次启动不再写；导入失败时报错，不记成写过
    #[test]
    fn vc_runtime_preference_is_written_into_a_new_environment() {
        let wine = FakeWine::new("init");
        let mut cfg = EnvConfig::new("game", "fixture").unwrap();
        wine.fail(true);
        assert!(wine.rt.init_env(&wine.home, &mut cfg).is_err());
        assert!(!wine.settled("game"));
        wine.fail(false);
        wine.seen();
        wine.rt.init_env(&wine.home, &mut cfg).unwrap();
        let text = wine.seen();
        for library in vc_runtime::LIBRARIES {
            assert!(text.contains(&format!("\"{library}\"=\"native,builtin\"\r\n")), "{library}：{text}");
        }
        assert!(wine.settled("game"));
        wine.rt.upgrade_env(&wine.home, &mut cfg).unwrap();
        assert_eq!(wine.seen(), "", "第一次启动不再写");
    }

    /// 已有的环境没写成：只剩它要写时提醒一句、照常往下走，和别的设置一起写时报错。都不记成写过，下次补上
    #[test]
    fn vc_runtime_preference_is_retried_after_a_failure() {
        // 提醒打在 stderr 上，另开一个测试进程才看得到
        let child = "KEAINIE_TEST_VC_RETRY";
        if std::env::var_os(child).is_none() {
            let name = "tests::vc_runtime_preference_is_retried_after_a_failure";
            let mut test = Command::new(std::env::current_exe().unwrap());
            let out = test.args(["--exact", name, "--nocapture"]).env(child, "1").output().unwrap();
            let said = String::from_utf8_lossy(&out.stderr);
            assert!(out.status.success(), "{said}");
            assert_eq!(said.matches("没能把「VC 运行库先用原版」写进环境（导入注册表设置失败").count(), 1, "{said}");
            return;
        }
        let wine = FakeWine::new("retry");
        let mut game = wine.env("game", "");
        let mut bigger = wine.env("bigger", "");
        bigger.dpi += 96;
        wine.fail(true);
        assert!(!wine.rt.upgrade_env(&wine.home, &mut game).unwrap());
        let error = wine.rt.upgrade_env(&wine.home, &mut bigger).unwrap_err().to_string();
        assert!(error.starts_with("写入环境显示、外壳或输入设置失败"), "{error}");
        assert_ne!(bigger.dpi_applied, bigger.dpi);
        wine.fail(false);
        wine.seen();
        for cfg in [&mut game, &mut bigger] {
            assert!(!wine.settled(&cfg.name), "{} 没写成，不能记成写过", cfg.name);
            assert!(wine.rt.upgrade_env(&wine.home, cfg).unwrap());
            assert!(wine.seen().contains("\"vcruntime140\"=\"native,builtin\""), "{} 没补上", cfg.name);
            assert!(wine.settled(&cfg.name));
        }
    }

    #[test]
    fn launch_records_the_effective_environment() {
        use std::os::unix::fs::PermissionsExt;
        // 三次独立的测试进程，避免修改并行用例看到的环境变量。
        let sample = "KEAINIE_TEST_WINEDEBUG_SCOPE";
        let Ok(mode) = std::env::var(sample) else {
            for mode in ["default", "process", "config"] {
                let mut child = Command::new(std::env::current_exe().unwrap());
                child.env_clear().env("PATH", "/usr/bin:/bin").env("TMPDIR", std::env::temp_dir()).env(sample, mode);
                if mode != "default" {
                    child.env("WINEDEBUG", "-all,+loaddll");
                    child.env("WINEDLLOVERRIDES", "*msvcp140=b");
                }
                assert!(child
                    .args(["--exact", "tests::launch_records_the_effective_environment"])
                    .status()
                    .unwrap()
                    .success());
            }
            return;
        };
        let root = std::env::temp_dir().join(format!("keainie-launch-vars-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        let root = root.canonicalize().unwrap();
        let home = Home::at(&root);
        let mut cfg = EnvConfig::new("game", "fixture").unwrap();
        let prefix = EnvConfig::prefix_dir(&home.env_dir(&cfg.name).unwrap());
        let cwd = prefix.join("drive_c/Games");
        std::fs::create_dir_all(&cwd).unwrap();
        let file = root.join("record-args");
        std::fs::write(
            &file,
            r#"#!/bin/sh
printf '实际变量=<%s>|<%s>|<%s>\n' "$WINEDEBUG" "$WINEPREFIX" "$WINEDLLOVERRIDES"
printf '图形路径=<%s>\n' "$WINEDLLPATH_PREPEND"
printf '着色器缓存=<%s>\n' "$DXMT_SHADER_CACHE_PATH"
printf '实际参数=<%s>\n' "$@"
pwd
"#,
        )
        .unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o700)).unwrap();
        let mut rt = recording_runtime(file);
        let debug = match mode.as_str() {
            "default" => DEFAULT_WINEDEBUG,
            "process" => "-all,+loaddll",
            "config" => {
                cfg.env.insert("WINEDEBUG".into(), "-all,+seh".into());
                cfg.env.insert("WINEDLLOVERRIDES".into(), "fixture=n;*vcomp140=b".into());
                "-all,+seh"
            }
            _ => unreachable!(),
        };
        let dlls = match mode.as_str() {
            "default" => "mscoree,mshtml=",
            "process" => "mscoree,mshtml=;*msvcp140=b;msvcp140=b",
            _ => "fixture=n;*vcomp140=b;vcomp140=b",
        };
        let log = home.logs().join("launch.log");
        let mut req = LaunchRequest {
            program: "Sample Game.exe".into(),
            args: vec!["one argument".into()],
            cwd: Some(cwd.clone()),
            log: Some(log.clone()),
            ..Default::default()
        };
        assert!(rt.launch(&home, &cfg, &req).unwrap().wait().unwrap().success());
        let text = std::fs::read_to_string(&log).unwrap();
        assert!(text.contains(&format!("WINEDEBUG：{debug}\n")));
        assert!(text.contains(&format!("实际变量=<{debug}>|<{}>|<{dlls}>", prefix.display())));
        assert!(text.contains("实际参数=<Sample Game.exe>\n实际参数=<one argument>\n"));
        assert!(text.lines().any(|line| line == cwd.to_str().unwrap()));
        assert!(text.contains("图形 wined3d（设置是 auto）"));
        cfg.graphics = GraphicsBackend::Dxmt;
        assert!(rt.resolve_graphics(&home, &cfg).is_err());
        rt.info.features.dxmt_hooks = true;
        rt.info.features.dllpath_prepend = true;
        assert!(rt.resolve_graphics(&home, &cfg).is_err());
        let pin = components::find("dxmt").unwrap();
        let dxmt = home.components().join(pin.id);
        std::fs::create_dir_all(dxmt.join("x86_64-windows")).unwrap();
        std::fs::write(dxmt.join("x86_64-windows/d3d11.dll"), b"fixture").unwrap();
        let manifest = components::ComponentManifest {
            id: pin.id.into(),
            version: pin.version.into(),
            source: pin.url.into(),
            sha256: pin.sha256.into(),
        };
        std::fs::write(dxmt.join(components::MANIFEST_FILE), serde_json::to_vec(&manifest).unwrap()).unwrap();
        assert_eq!(rt.resolve_graphics(&home, &cfg).unwrap(), GraphicsBackend::Dxmt);
        cfg.graphics = GraphicsBackend::Auto;
        assert_eq!(rt.resolve_graphics(&home, &cfg).unwrap(), GraphicsBackend::Dxmt);
        assert_eq!(
            rt.graphics_env(&home, &cfg, None).unwrap(),
            [("WINEDLLPATH_PREPEND".into(), dxmt.display().to_string())]
        );
        for leader in [dxmt.to_str().unwrap(), "custom-graphics"] {
            if leader == "custom-graphics" {
                cfg.env.insert("WINEDLLPATH_PREPEND".into(), leader.into());
            }
            std::fs::write(&log, "").unwrap();
            assert!(rt.launch(&home, &cfg, &req).unwrap().wait().unwrap().success());
            let text = std::fs::read_to_string(&log).unwrap();
            assert!(text.contains(&format!("图形路径=<{leader}>")));
            // DXMT 的着色器缓存放在环境自己的文件夹里（B117）
            let cache = shader_cache::folder(&home.env_dir(&cfg.name).unwrap());
            assert!(text.contains(&format!("着色器缓存=<{}/>", cache.display())), "{text}");
            assert!(cache.join(shader_cache::MARK).exists());
        }
        // 用户自己给了位置的照用户的
        cfg.env.insert(shader_cache::VAR.into(), "/somewhere/else/".into());
        std::fs::write(&log, "").unwrap();
        assert!(rt.launch(&home, &cfg, &req).unwrap().wait().unwrap().success());
        assert!(std::fs::read_to_string(&log).unwrap().contains("着色器缓存=</somewhere/else/>"));
        cfg.env.remove(shader_cache::VAR);
        cfg.graphics = GraphicsBackend::DxvkMoltenvk;
        assert!(rt.resolve_graphics(&home, &cfg).is_err());
        // 自己写的 D3D12：这个测试程序不在应用里，没带，如实说没带，不悄悄换成别的
        cfg.graphics = GraphicsBackend::KeainieD3d12;
        assert_eq!(rt.resolve_graphics(&home, &cfg).unwrap_err().to_string(), Words::default().own_d3d12_missing);
        cfg.graphics = GraphicsBackend::Wined3d;
        req.cwd = None;
        req.log = None;
        assert!(rt.launch(&home, &cfg, &req).unwrap().wait().unwrap().success());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn env_vars_follow_config() {
        let mut cfg = EnvConfig::new("g", "r").unwrap();
        let bare = Features::default();
        let pair = |k: &str, v: &str| (k.to_string(), v.to_string());
        assert_eq!(
            launch_env(&cfg, &bare, None),
            vec![
                pair("WINEDLLOVERRIDES", "mscoree,mshtml="),
                pair("WINEMSYNC", "1"),
                pair("ROSETTA_ADVERTISE_AVX", "0")
            ]
        );
        cfg.advertise_avx = true;
        assert!(launch_env(&cfg, &bare, None).contains(&pair("ROSETTA_ADVERTISE_AVX", "1")));
        cfg.username = Some("user".into());
        assert_eq!(launch_env(&cfg, &bare, None)[0], pair("KEAINIE_USERNAME", "user"));
        cfg.username = None;
        let with_gst = launch_env(&cfg, &bare, Some(Path::new("/g")));
        assert!(with_gst.contains(&pair("GST_REGISTRY_1_0", "/g/registry-x86_64.bin")));
        cfg.advertise_avx = false;
        cfg.sync = SyncMode::Server;
        cfg.advertise_avx = false;
        assert_eq!(
            launch_env(&cfg, &bare, None),
            vec![pair("WINEDLLOVERRIDES", "mscoree,mshtml="), pair("ROSETTA_ADVERTISE_AVX", "0")]
        );
        cfg.sync = SyncMode::Esync;
        cfg.env.insert("WINEESYNC".into(), "0".into());
        cfg.env.insert("WINEDLLOVERRIDES".into(), "mscoree=n".into());
        assert_eq!(
            launch_env(&cfg, &bare, None),
            vec![pair("ROSETTA_ADVERTISE_AVX", "0"), pair("WINEDLLOVERRIDES", "mscoree=n"), pair("WINEESYNC", "0")]
        );
    }

    #[test]
    fn wow64_is_forced_only_when_the_runtime_needs_it() {
        let mut cfg = EnvConfig::new("g", "r").unwrap();
        let arch = |cfg: &EnvConfig, f: Features| {
            launch_env(cfg, &f, None).into_iter().filter(|(k, _)| k == "WINEARCH").map(|(_, v)| v).collect::<Vec<_>>()
        };
        let wow64 = Features { wow64: true, ..Features::default() };
        assert_eq!(arch(&cfg, wow64), ["wow64"]);
        assert!(arch(&cfg, Features::default()).is_empty());
        // 用户给环境设的值说了算
        cfg.env.insert("WINEARCH".into(), "win64".into());
        assert_eq!(arch(&cfg, wow64), ["win64"]);
    }

    #[test]
    fn mono_and_gecko_are_disabled_only_when_missing() {
        let cfg = EnvConfig::new("g", "r").unwrap();
        let with = |mono, gecko| Features { mono, gecko, ..Features::default() };
        let overrides =
            |f: Features| launch_env(&cfg, &f, None).into_iter().find(|(k, _)| k == "WINEDLLOVERRIDES").map(|(_, v)| v);
        assert_eq!(overrides(with(true, true)), None);
        assert_eq!(overrides(with(false, true)).as_deref(), Some("mscoree="));
        assert_eq!(overrides(with(true, false)).as_deref(), Some("mshtml="));
        assert_eq!(overrides(with(false, false)).as_deref(), Some("mscoree,mshtml="));
    }

    #[test]
    fn prefix_settings_are_append_only_and_pending_by_rev() {
        // 版本号必须从 1 开始连续递增，否则旧环境会漏掉或重复设置。
        for (i, s) in PREFIX_SETTINGS.iter().enumerate() {
            assert_eq!(s.rev, i as u32 + 1, "{}", s.what);
            assert!(matches!(s.args.first(), Some(&"reg") | Some(&"wineboot")), "{}", s.what);
        }
        assert_eq!(pending_settings(0).count(), PREFIX_SETTINGS.len());
        assert_eq!(pending_settings(latest_prefix_rev()).count(), 0);
        let crash = pending_settings(0).find(|s| s.args.contains(&"ShowCrashDialog")).unwrap();
        assert!(crash.args.contains(&r"HKCU\Software\Wine\WineDbg"));
        // 旧环境补跑环境更新，只在运行时带齐 Mono 和 Gecko 时做；新环境初始化时已经包含。
        let addons = pending_settings(1).next().unwrap();
        assert_eq!(addons.args, ["wineboot", "-u"]);
        assert!(addons.needs_addons && addons.done_by_init);
        // Steam 的界面进程要在浏览器进程里做 GPU 的活（ADR 0035），新环境也合进那次 reg import
        let gpu = pending_settings(2).next().unwrap();
        assert_eq!(
            reg_add_entry(gpu.args).unwrap(),
            "[HKEY_CURRENT_USER\\Software\\Keainie\\InProcessGpu]\r\n\"steamwebhelper.exe\"=dword:00000001\r\n"
        );
        assert!(!gpu.needs_addons && !gpu.done_by_init);
        // 米哈游的 HoYoPlay 启动器（绝区零 Steam 版带的）也是 Chromium 做界面，不登记的话窗口是白的（ADR 0084）
        let hyp = pending_settings(3).next().unwrap();
        assert_eq!(
            reg_add_entry(hyp.args).unwrap(),
            "[HKEY_CURRENT_USER\\Software\\Keainie\\InProcessGpu]\r\n\"HYP.exe\"=dword:00000001\r\n"
        );
        assert!(!hyp.needs_addons && !hyp.done_by_init);
    }

    #[test]
    fn reg_adds_become_reg_file_entries() {
        assert_eq!(
            reg_add_entry(&retina_args(true)).unwrap(),
            "[HKEY_CURRENT_USER\\Software\\Wine\\Mac Driver]\r\n\"RetinaMode\"=\"y\"\r\n"
        );
        assert_eq!(
            reg_add_entry(&dpi_args(192)).unwrap(),
            "[HKEY_CURRENT_USER\\Control Panel\\Desktop]\r\n\"LogPixels\"=dword:000000c0\r\n"
        );
        // 字符串里的反斜杠和引号要转义
        let odd = ["reg", "add", r"HKLM\Software\X", "/v", "P", "/d", r#"C:\a "b""#, "/f"];
        assert_eq!(
            reg_add_entry(&odd).unwrap(),
            "[HKEY_LOCAL_MACHINE\\Software\\X]\r\n\"P\"=\"C:\\\\a \\\"b\\\"\"\r\n"
        );
        // 不认识的形式不合并
        assert!(reg_add_entry(&["wineboot", "-u"]).is_none());
        assert!(reg_add_entry(&["reg", "add", r"HKCU\X", "/v", "N", "/t", "REG_DWORD", "/d", "big", "/f"]).is_none());
        // 固定设置里所有 reg add 都能合并（新建环境时它们走一次导入）
        for s in PREFIX_SETTINGS.iter().filter(|s| s.args.first() == Some(&"reg")) {
            assert!(reg_add_entry(s.args).is_some(), "{}", s.what);
        }
    }

    #[test]
    fn display_changes_are_written_together() {
        let mut cfg = EnvConfig::new("g", "r").unwrap();
        (cfg.retina_applied, cfg.dpi_applied, cfg.gamepad_raw_applied) = (cfg.retina, cfg.dpi, cfg.gamepad_raw);
        assert!(config_adds(&cfg, true).is_empty());
        // 换到普通显示器：Retina 关、DPI 96，两项一起写
        (cfg.retina, cfg.dpi) = (false, 96);
        assert_eq!(config_adds(&cfg, true), vec![retina_args(false), dpi_args(96)]);
        cfg.retina_applied = false;
        assert_eq!(config_adds(&cfg, true), vec![dpi_args(96)]);
        // 外壳：开和关都是写同一个值，能合进 reg import
        cfg.dpi_applied = 96;
        cfg.shell = true;
        assert_eq!(config_adds(&cfg, true), vec![shell_args(true)]);
        assert_eq!(
            reg_add_entry(&shell_args(true)).unwrap(),
            "[HKEY_CURRENT_USER\\Software\\Wine\\Explorer]\r\n\"Desktop\"=\"shell\"\r\n"
        );
        assert!(shell_args(false).contains(&"Default".to_string()));
    }

    #[test]
    fn modifier_reg_values_follow_only_pending_changes() {
        // 从 JSON 读，兼顾旧版没有这些字段的配置。
        let mut json = serde_json::to_value(EnvConfig::new("g", "r").unwrap()).unwrap();
        for key in ["option_alt", "option_alt_applied", "command_ctrl", "command_ctrl_applied"] {
            json.as_object_mut().unwrap().remove(key);
        }
        let rows = |value: &serde_json::Value| {
            let cfg: EnvConfig = serde_json::from_value(value.clone()).unwrap();
            config_adds(&cfg, true)
                .iter()
                .filter(|a| a.iter().any(|v| v.ends_with("OptionIsAlt") || v.ends_with("CommandIsCtrl")))
                .map(|a| reg_add_entry(a).unwrap())
                .collect::<Vec<_>>()
        };
        assert!(rows(&json).is_empty());
        for (key, applied, left, right) in [
            ("option_alt", "option_alt_applied", "LeftOptionIsAlt", "RightOptionIsAlt"),
            ("command_ctrl", "command_ctrl_applied", "LeftCommandIsCtrl", "RightCommandIsCtrl"),
        ] {
            for (expected, state) in [("Y", true), ("N", false)] {
                json[key] = state.into();
                let actual = rows(&json);
                assert_eq!(actual.len(), 2);
                for (r, name) in actual.iter().zip([left, right]) {
                    assert!(r.contains(r"[HKEY_CURRENT_USER\Software\Wine\Mac Driver]"));
                    assert!(r.contains(&format!("\"{name}\"=\"{expected}\"")));
                }
                json[applied] = state.into();
                assert!(rows(&json).is_empty());
            }
        }
    }

    #[test]
    fn gamepads_become_xinput_unless_raw() {
        // 默认：PlayStation 手柄（索尼 054c）改走 SDL，映射成 XInput 手柄（ADR 0086）
        let cfg = EnvConfig::new("g", "r").unwrap();
        assert!(config_adds(&cfg, true).contains(&gamepad_args(false)));
        assert_eq!(
            reg_add_entry(&gamepad_args(false)).unwrap(),
            "[HKEY_LOCAL_MACHINE\\System\\CurrentControlSet\\Services\\WineBus\\Devices\\054c]\r\n\"Hidraw\"=dword:00000000\r\n"
        );
        assert!(reg_add_entry(&gamepad_args(true)).unwrap().ends_with("\"Hidraw\"=dword:00000001\r\n"));
        // 写过了就不再写；改成原样模式再写
        let mut cfg = cfg;
        cfg.gamepad_raw_applied = false;
        assert!(!config_adds(&cfg, true).iter().any(|a| a.contains(&"Hidraw".to_string())));
        cfg.gamepad_raw = true;
        assert_eq!(config_adds(&cfg, true).last(), Some(&gamepad_args(true)));
        // 运行时没有 SDL：映射不了，按原样写，不然 winebus 两边都不接手柄，手柄整个消失
        cfg.gamepad_raw = false;
        assert_eq!(config_adds(&cfg, false).last(), Some(&gamepad_args(true)));
        cfg.gamepad_raw_applied = true;
        assert!(!config_adds(&cfg, false).iter().any(|a| a.contains(&"Hidraw".to_string())));
    }

    #[test]
    fn dpi_goes_where_winecfg_puts_it() {
        let args = dpi_args(192);
        assert_eq!(
            args,
            ["reg", "add", r"HKCU\Control Panel\Desktop", "/v", "LogPixels", "/t", "REG_DWORD", "/d", "192", "/f"]
        );
    }

    #[test]
    fn runtime_scan_reports_invalid_directory() {
        let root = std::env::temp_dir().join(format!("keainie-scan-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        let path = root.join("runtimes");
        let mut problems = Vec::new();
        discover_installed(&path, &mut Vec::new(), &mut problems, &Words::default());
        assert!(problems.is_empty());
        std::fs::write(&path, b"").unwrap();
        discover_installed(&path, &mut Vec::new(), &mut problems, &Words::default());
        assert_eq!(problems.len(), 1);
        assert!(problems[0].contains("runtimes"));
        // 运行时的说明文件坏了：照给的字说（ADR 0213 第二十八轮），默认是中文原文
        std::fs::remove_file(&path).unwrap();
        let broken = path.join("broken");
        std::fs::create_dir_all(&broken).unwrap();
        std::fs::write(broken.join(keainie_core::runtime::MANIFEST_FILE), b"{").unwrap();
        let english = Words { manifest_format: "%@ has an invalid format".into(), ..Words::default() };
        let mut problems = Vec::new();
        discover_installed(&path, &mut Vec::new(), &mut problems, &english);
        assert_eq!(problems.len(), 1);
        assert!(problems[0].contains("keainie-runtime.json has an invalid format"), "{}", problems[0]);
        let mut problems = Vec::new();
        discover_installed(&path, &mut Vec::new(), &mut problems, &Words::default());
        assert!(problems[0].contains("keainie-runtime.json 格式不对"), "{}", problems[0]);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn missing_user_wine_is_reported() {
        let home = Home::at(std::env::temp_dir().join("keainie-wine-none"));
        let wine = Path::new("/nonexistent/wine");
        let rt = WineRuntime::from_parts(
            (USER_RUNTIME_ID, RuntimeKind::Wine),
            None,
            wine,
            "user:x".into(),
            (true, true),
            &Words::default(),
        );
        assert!(rt.is_err());
        let (found, _) = discover(&home, true);
        assert!(found.iter().all(|r| r.info().id == USER_RUNTIME_ID));
    }

    /// 只有 Mach-O 头的假 `wine`：能看出是哪种 CPU 的，真要运行就失败
    fn fake_wine(cpu: u32) -> Vec<u8> {
        let mut v = 0xfeed_facfu32.to_le_bytes().to_vec();
        v.extend(cpu.to_le_bytes());
        v.extend([0u8; 24]);
        v
    }

    #[test]
    fn find_picks_like_discover_and_runs_nothing() {
        const ARM64: u32 = 0x0100_000c;
        const X86_64: u32 = 0x0100_0007;
        let root = std::env::temp_dir().join(format!("keainie-find-{}", std::process::id()));
        let home = Home::at(&root);
        let put = |dir: &str, id: &str, wine: Option<u32>| {
            let d = home.runtimes().join(dir);
            std::fs::create_dir_all(d.join("bin")).unwrap();
            let manifest = serde_json::json!({ "id": id, "kind": "wine", "version": format!("v-{id}"),
                "source": "https://example.invalid/", "sha256": "0", "entry": "bin/wine" });
            std::fs::write(d.join(keainie_core::runtime::MANIFEST_FILE), manifest.to_string()).unwrap();
            if let Some(cpu) = wine {
                std::fs::write(d.join("bin/wine"), fake_wine(cpu)).unwrap();
            }
        };
        put("a", "a", Some(ARM64));
        put("b", pins::DEFAULT, Some(ARM64));
        put("c", "intel", Some(X86_64));
        put("d", "broken", None);
        let id = |rt: Option<WineRuntime>| rt.map(|r| r.info().id.clone());

        // 没指定：用默认的；坏掉的说出来，不挡别的
        let (rt, problems) = find(&home, false, None, false);
        assert_eq!(id(rt).as_deref(), Some(pins::DEFAULT));
        assert!(problems.iter().any(|p| p.contains("找不到 Wine 程序")), "{problems:?}");
        assert_eq!(id(find(&home, false, Some("a"), false).0).as_deref(), Some("a"));
        assert!(find(&home, false, Some("nobody"), false).0.is_none());
        // 只有 x86_64 的：没有 Rosetta 不能用，有就能用
        assert!(find(&home, false, Some("intel"), false).0.is_none());
        let intel = find(&home, true, Some("intel"), false).0.unwrap();
        // 没跑它：版本照说明文件写（跑了的话，假 wine 起不来，是「未知」）
        assert_eq!(intel.info().version, "v-intel（没有运行它查）");
        assert!(find(&home, true, Some("intel"), true).0.unwrap().info().version.starts_with("未知"));
        // 版本说明照给的字说（ADR 0213 第二十五轮）：命令行按用户的语言取好了给
        let english = Words {
            version_not_run: "%@ (not run to check)".into(),
            version_unknown: "unknown (%@)".into(),
            ..Words::default()
        };
        let intel = find_with(&home, true, Some("intel"), false, &english).0.unwrap();
        assert_eq!(intel.info().version, "v-intel (not run to check)");
        assert_eq!(intel.words, english);
        let (all, _) = discover_with(&home, true, &english);
        assert!(all
            .iter()
            .filter(|r| r.info().id != USER_RUNTIME_ID)
            .all(|r| r.info().version.starts_with("unknown (")));
        let (all, _) = discover(&home, true);
        // 列出运行时要真跑（假 wine 起不来，所以是「未知」）
        assert!(all.iter().filter(|r| r.info().id != USER_RUNTIME_ID).all(|r| r.info().version.starts_with("未知")));
        let mut ids: Vec<_> = all.iter().map(|r| r.info().id.as_str()).filter(|i| *i != USER_RUNTIME_ID).collect();
        ids.sort();
        assert_eq!(ids, ["a", "intel", pins::DEFAULT]);
        // 默认的装了但坏了：挑出来的和以前（在 discover 的结果里挑）一样（ADR 0155）。
        // 入口程序没了：换下一个能用的，坏的那个说出来；入口不是 Mac 程序：以前也当它能用，挑的还是它，启动时才报
        let old_pick = || {
            let usable: Vec<_> = discover(&home, false).0.into_iter().filter(|r| !r.info().needs_rosetta).collect();
            let i = usable.iter().position(|r| r.info().id == pins::DEFAULT).unwrap_or(0);
            usable.get(i).map(|r| r.info().id.clone())
        };
        let default_wine = home.runtimes().join("b/bin/wine");
        for broken in [None, Some(&b"not a program"[..])] {
            match broken {
                None => std::fs::remove_file(&default_wine).unwrap(),
                Some(bytes) => std::fs::write(&default_wine, bytes).unwrap(),
            }
            let (rt, problems) = find(&home, false, None, false);
            let picked = id(rt);
            assert_eq!(picked, old_pick(), "{broken:?}");
            if broken.is_none() {
                assert_ne!(picked.as_deref(), Some(pins::DEFAULT));
                assert!(problems.iter().any(|p| p.contains(&default_wine.display().to_string())), "{problems:?}");
            }
        }
        std::fs::write(&default_wine, fake_wine(ARM64)).unwrap();
        assert_eq!(id(find(&home, false, None, false).0).as_deref(), Some(pins::DEFAULT));
        // 没装默认的：第一个能用的
        std::fs::remove_dir_all(home.runtimes().join("b")).unwrap();
        if std::env::var_os("KEAINIE_WINE").is_none() {
            assert_eq!(id(find(&home, false, None, false).0).as_deref(), Some("a"));
        }
        std::fs::remove_dir_all(root).unwrap();
    }
}
