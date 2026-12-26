//! 运行时接口：「怎么在 Mac 上执行一个 Windows 程序」。
//!
//! 主线实现是 Wine 和底座（都在 keainie-wine）。以后可选的 QEMU 虚拟机也实现同一个接口：
//! 命令行、MCP、启动器只通过 [`Runtime`] 操作，不关心底下是哪一种。
//!
//! 每个运行时装在 `runtimes/<id>/` 下，带一份 `keainie-runtime.json`（[`RuntimeManifest`]），
//! 记录它从哪个钉死的地址下载、校验和是多少、入口程序在哪。这样版本是钉死的，不会自己跟着升级。

use std::path::{Path, PathBuf};
use std::process::Child;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::runlog::fill;
use crate::{EnvConfig, Home};

pub const MANIFEST_FILE: &str = "keainie-runtime.json";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RuntimeKind {
    /// 兼容层：Wine 重新实现 Windows 接口，不需要微软的任何文件。
    Wine,
    /// 底座：Keainie 从零写的，直接叫 `keainie-base`，没有服务端进程（ADR 0320）。
    Base,
    /// 可选：跑真正的 Windows 的虚拟机，需要用户自己的 Windows 许可证。
    Vm,
}

/// 装在 `runtimes/<id>/keainie-runtime.json` 里的说明。路径都相对于运行时目录。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuntimeManifest {
    pub id: String,
    pub kind: RuntimeKind,
    pub version: String,
    /// 下载地址（必须是项目官方渠道）。
    pub source: String,
    pub sha256: String,
    /// 入口程序，相对于运行时目录，比如 `Wine Stable/Contents/Resources/wine/bin/wine`（Gcenx 构建的应用包去掉了 `.app`，ADR 0052）。
    pub entry: PathBuf,
}

impl RuntimeManifest {
    /// 读 `dir` 里的说明，出错用中文原文说；要照用户的语言说用 [`RuntimeManifest::load_with`]
    pub fn load(dir: &Path) -> Result<Self> {
        let words = crate::env::Words::default();
        Self::load_with(dir, &words.read, &words.invalid_format)
    }

    /// 同 [`RuntimeManifest::load`]，出错照给的字说：`read`、`invalid_format` 里的 %@ 是说明文件的路径
    /// （和环境配置共用的键 `core.io.read`、`core.io.invalid_format`，ADR 0213 第二十八轮）
    pub fn load_with(dir: &Path, read: &str, invalid_format: &str) -> Result<Self> {
        let path = dir.join(MANIFEST_FILE);
        let shown = path.display().to_string();
        let text = std::fs::read_to_string(&path).with_context(|| fill(read, &[&shown]))?;
        serde_json::from_str(&text).with_context(|| fill(invalid_format, &[&shown]))
    }
}

/// 一个可用运行时的描述，给 `runtime list --json` 和自检用。
#[derive(Debug, Clone, Serialize)]
pub struct RuntimeInfo {
    pub id: String,
    pub kind: RuntimeKind,
    /// 运行时自己报的版本；没法运行它（比如缺 Rosetta）时用说明里的版本。
    pub version: String,
    pub entry: PathBuf,
    /// 入口程序包含的 CPU 架构。
    pub archs: Vec<String>,
    /// 只有 x86_64、要靠 Rosetta 2 才能跑。
    pub needs_rosetta: bool,
    /// `pinned:<下载地址>`（钉死版本、从发布页装的，Keainie Wine 和 Gcenx 构建都是），或用户自己指定的 `user:<路径>`。
    pub source: String,
    pub features: Features,
}

/// 运行时实际具备的能力。直接检查它的文件得出，不信名字和版本号。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct Features {
    /// msync：用 macOS 的 Mach 信号量做线程同步，比 wineserver 往返快得多。CrossOver 系的 Wine 才有。
    pub msync: bool,
    /// Mac 驱动导出了 `macdrv_functions`，DXMT 靠它把 Metal 画面放进游戏窗口。CrossOver 系的 Wine 才有。
    pub dxmt_hooks: bool,
    /// 支持 `WINEDLLPATH_PREPEND`（Keainie 的补丁），可以按环境换掉 d3d11 这类内置 DLL。
    pub dllpath_prepend: bool,
    /// 带着这份 Wine 要求的那个版本的 Mono（`share/wine/mono/wine-mono-<版本>`），.NET 程序要用。
    pub mono: bool,
    /// 带着这份 Wine 要求的那个版本的 Gecko（`share/wine/gecko/`，64 位和 32 位都有），网页控件要用。
    pub gecko: bool,
    /// 有 winegstreamer（音视频解码），还要装 GStreamer 组件才能用。
    pub gstreamer: bool,
    /// kernelbase 带 Keainie 的补丁：注册表 `HKCU\Software\Keainie\InProcessGpu` 列出的 Chromium 程序启动浏览器进程时
    /// 加 `--in-process-gpu`，否则它们的窗口是黑的（ADR 0035，k4 起）。
    pub in_process_gpu: bool,
    /// 补丁 0003 不用登记也认得出 Chromium 程序：exe 旁边有 libcef.dll、chrome_elf.dll、resources\app.asar，
    /// 或者 resources.pak 加 icudtl.dat（ADR 0089，k6 起）。登记成 0 的不加。
    pub in_process_gpu_auto: bool,
    /// Windows 外壳（任务栏、开始菜单）能在 Mac 桌面上直接用，不用建虚拟桌面（Keainie 补丁 0004，ADR 0037）。
    pub shell_taskbar: bool,
    /// Windows 用户名按环境设（`KEAINIE_USERNAME`，Keainie 补丁 0005，ADR 0039）；没有的话一律是 crossover。
    pub user_name: bool,
    /// `GetUserName` 固定返回 crossover（CrossOver 系，Hack 12735）；上游 Wine 用 Mac 的用户名（B46）。
    pub crossover_user: bool,
    /// 32 位程序只能在 64 位进程里经 WoW64 跑（没有 `lib/wine/i386-unix/wine`），而且 Wine 认 `WINEARCH=wow64`。
    /// 设上它，32 位程序就在 Keainie 启动的那个进程里跑，不再找不到 32 位加载器、退回 `start.exe /exec` 多开一个进程
    /// （命令行末尾会多一个空格，启动慢约 180 毫秒，B107、ADR 0178）。
    pub wow64: bool,
}

impl Features {
    /// 能不能按环境启用 DXMT。
    pub fn dxmt(&self) -> bool {
        self.dxmt_hooks && self.dllpath_prepend
    }
}

/// 在环境里启动程序的请求。
#[derive(Debug, Clone, Default)]
pub struct LaunchRequest {
    /// 程序：Mac 上的路径（比如下载的安装包），或环境里的 Windows 路径（`C:\...`）。
    pub program: String,
    pub args: Vec<String>,
    /// 从哪个文件夹开始。环境看不到它的当没写，从程序自己的文件夹开始
    pub cwd: Option<PathBuf>,
    /// 用户自己给的 Mac 文件夹（双击的文件在的那个、插上的光盘）：环境看不到的配一个盘符。
    /// 程序、起始文件夹、参数里写的不算给：那些可能是安装包写的（快捷方式、autorun.inf），带不进新盘符（ADR 0075、0320）
    pub share: Vec<PathBuf>,
    /// 程序和参数都是用户自己在命令行里敲的：它们在的 Mac 文件夹也算给，参数里的 Mac 路径换成 Windows 的
    pub typed: bool,
    /// 标准输出和错误写到这里；不给就继承当前终端。
    pub log: Option<PathBuf>,
    /// 日志开头的启动记录用的字，调用方按用户的语言取好；默认中文原文（ADR 0213 第十六轮）
    pub log_words: crate::runlog::Words,
}

/// 停一个环境时有程序没走（[`Runtime::stop_env`]），一个也没强行结束。`programs` 是它们的名字，说不出的不在里面
#[derive(Debug)]
pub struct StillOpen {
    pub why: Staying,
    pub programs: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Staying {
    /// 用户答了不关（在「存不存」那里点了取消）
    Refused,
    /// 不理人，问不了它
    Silent,
    /// 还开着。这个运行时没法请程序自己走
    Open,
}

impl std::fmt::Display for StillOpen {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?}: {}", self.why, self.programs.join(", "))
    }
}

impl std::error::Error for StillOpen {}

pub trait Runtime {
    fn info(&self) -> &RuntimeInfo;

    /// 第一次初始化环境（建 C 盘、写默认设置），会更新 `cfg.prefix_rev`，调用方负责保存配置。
    /// 对已经初始化过的环境重复调用要安全。
    fn init_env(&self, home: &Home, cfg: &mut EnvConfig) -> Result<()>;

    /// 把旧环境缺的固定设置补上（按 `cfg.prefix_rev`）。改了配置返回 true，调用方负责保存。
    fn upgrade_env(&self, home: &Home, cfg: &mut EnvConfig) -> Result<bool>;

    /// 在环境里启动一个程序，立即返回子进程，不等它结束。
    fn launch(&self, home: &Home, cfg: &EnvConfig, req: &LaunchRequest) -> Result<Child>;

    /// 停掉环境里所有正在运行的程序（删除环境前用）。没有在运行的也算成功。先请程序自己走，它在问用户「存不存」的一直等；
    /// 有不走的答 [`StillOpen`]。`force`：不走的强行结束
    fn stop_env(&self, home: &Home, cfg: &EnvConfig, force: bool) -> Result<()>;

    /// 等环境里的会话结束。只剩留着的服务端和 Wine 自带的服务时先停掉它们（ADR 0210）；还有程序在运行就不动，
    /// 超过 `limit` 还没结束就返回错误。
    fn wait_idle(&self, home: &Home, cfg: &EnvConfig, limit: std::time::Duration) -> Result<()>;

    /// 正常启动程序前调用：环境里还没有会话时先起服务端，让它在程序都退出后再留 `cfg.linger` 秒，
    /// 这期间再启动就不用等会话重新开机（ADR 0210）。已经有会话、或者 `linger` 是 0 时什么都不做。返回起没起。
    fn keep_session(&self, home: &Home, cfg: &EnvConfig) -> Result<bool>;
}
