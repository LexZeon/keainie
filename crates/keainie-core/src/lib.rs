//! Keainie 的公共部分。
//!
//! 这里只放和具体运行方式无关的东西：目录布局、本机信息、环境（每个游戏一份的隔离环境）的配置、
//! 自检报告的格式，以及「运行时」接口。Wine 和以后可选的虚拟机都是运行时接口的实现，
//! 命令行和 MCP 只依赖这里的类型，所以换运行时不用动上层。

pub mod check;
pub mod display;
pub mod env;
pub mod graphics;
pub mod host;
pub mod keyboard;
pub mod lnk;
pub mod macho;
pub mod msi;
pub mod paths;
pub mod pe;
pub mod regfile;
pub mod runlog;
pub mod runtime;
pub mod sha256;
pub mod share;
pub mod vdf;
pub mod winpath;

pub use check::{Check, Fix, FixBy, Level, Report};
pub use env::{EnvConfig, SyncMode};
pub use graphics::GraphicsBackend;
pub use host::HostInfo;
pub use paths::Home;
pub use runtime::{Features, LaunchRequest, Runtime, RuntimeInfo, RuntimeKind, RuntimeManifest};
