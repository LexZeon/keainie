//! 环境：一个隔离的「虚拟 Windows」，通常一个游戏或一个启动器（比如 Steam）一份。
//!
//! 目录 `envs/<名字>/` 下有：
//! - `keainie.json`：这个环境的配置（本文件定义的 [`EnvConfig`]）。
//! - `prefix/`：运行时自己的数据（Wine 的话就是 C 盘和注册表）。
//!
//! 配置文件带 `schema` 版本号，以后改格式时按版本迁移，不悄悄改旧文件的含义。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};

use crate::paths::validate_name;
use crate::runlog::fill;
use crate::{GraphicsBackend, Home};

pub const SCHEMA: u32 = 1;
pub const CONFIG_FILE: &str = "keainie.json";

/// Windows 的默认 DPI（100%）。Wine 没设过 DPI 的环境就是这个值。
pub const DEFAULT_DPI: u32 = 96;
/// 开着 Retina 时的 DPI（200%）。Wine Mac 驱动的 Retina 模式里 Windows 的一个像素是半个点（所有屏幕都一样），
/// 按 96 画的话窗口和字只有 Mac 上的一半大（B34，ADR 0033）。
pub const RETINA_DPI: u32 = 192;
/// 允许设的 DPI 范围（100%～500%）。
pub const DPI_RANGE: std::ops::RangeInclusive<u32> = 96..=480;

/// 程序都退出后，环境的会话再留几秒（ADR 0210）：这期间再启动不用等会话重新开机（约 1 秒），代价是这几秒里
/// Wine 的服务端和几个服务还占着内存（约 97 MB）。0 是不留，和以前一样（Wine 自己留 3 秒）。
pub const DEFAULT_LINGER: u32 = 30;
pub const LINGER_RANGE: std::ops::RangeInclusive<u32> = 0..=600;

fn default_linger() -> u32 {
    DEFAULT_LINGER
}

/// 环境配置出错时说的话（ADR 0213 第二十轮）：默认是中文原文，命令行照用户的语言换（`keainie` 的 `texts::env_words`）。
/// `%@`、`%1$@` 是占位，用 [`crate::runlog::fill`] 填；`%%` 是百分号。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Words {
    /// %@ 是输入的
    pub linger_number: String,
    /// %1$@、%2$@ 是范围，%3$@ 是输入的
    pub linger_range: String,
    pub dpi_number: String,
    pub dpi_range: String,
    /// %@ 是带引号的名字
    pub invalid_username: String,
    /// 以下 %@ 是路径
    pub read: String,
    pub invalid_format: String,
    /// %1$@ 是路径，%2$@ 是 schema
    pub newer_schema: String,
    pub create_dir: String,
    pub write: String,
    pub save: String,
    /// %1$@ 是路径，%2$@ 是 Mac 说的错误
    pub read_folder: String,
    pub read_entry: String,
    pub read_metadata: String,
}

impl Default for Words {
    fn default() -> Self {
        let owned = |s: &str| s.to_string();
        Self {
            linger_number: owned("留几秒要是数字，不是 %@"),
            linger_range: owned("留几秒要在 %1$@ 到 %2$@ 之间（0 是不留），不是 %3$@"),
            dpi_number: owned("DPI 要是数字，不是 %@"),
            dpi_range: owned("DPI 要在 %1$@ 到 %2$@ 之间（96 是 100%%，192 是 200%%），不是 %3$@"),
            invalid_username: owned(
                "用户名 %@ 不能用：要 1～20 个字符，不能有 \"/\\[]:;|=,+*?<>@，不能以空格开头或结尾、不能以 . 结尾",
            ),
            read: owned("读取 %@ 失败"),
            invalid_format: owned("%@ 格式不对"),
            newer_schema: owned("%1$@ 是更新版本的 Keainie 写的（schema %2$@），请先升级 Keainie"),
            create_dir: owned("创建 %@ 失败"),
            write: owned("写入 %@ 失败"),
            save: owned("保存 %@ 失败"),
            read_folder: owned("读取环境目录 %1$@ 失败：%2$@"),
            read_entry: owned("读取 %1$@ 内的条目失败：%2$@"),
            read_metadata: owned("读取 %1$@ 失败：%2$@"),
        }
    }
}

/// 检查用户给的留几秒。
pub fn parse_linger(s: &str) -> Result<u32> {
    parse_linger_with(s, &Words::default())
}

/// 同 [`parse_linger`]，出错照 `words` 说
pub fn parse_linger_with(s: &str, words: &Words) -> Result<u32> {
    let secs: u32 = s.parse().with_context(|| fill(&words.linger_number, &[s]))?;
    if !LINGER_RANGE.contains(&secs) {
        let (low, high) = (LINGER_RANGE.start().to_string(), LINGER_RANGE.end().to_string());
        bail!(fill(&words.linger_range, &[&low, &high, &secs.to_string()]));
    }
    Ok(secs)
}

fn default_true() -> bool {
    true
}

fn default_dpi() -> u32 {
    DEFAULT_DPI
}

/// 检查用户给的 DPI。
pub fn parse_dpi(s: &str) -> Result<u32> {
    parse_dpi_with(s, &Words::default())
}

/// 同 [`parse_dpi`]，出错照 `words` 说
pub fn parse_dpi_with(s: &str, words: &Words) -> Result<u32> {
    let dpi: u32 = s.parse().with_context(|| fill(&words.dpi_number, &[s]))?;
    if !DPI_RANGE.contains(&dpi) {
        let (low, high) = (DPI_RANGE.start().to_string(), DPI_RANGE.end().to_string());
        bail!(fill(&words.dpi_range, &[&low, &high, &dpi.to_string()]));
    }
    Ok(dpi)
}

/// 线程同步原语怎么实现。对游戏帧率影响很大。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SyncMode {
    /// 运行时支持什么就用最快的那个。
    Auto,
    /// 基于 Mach 信号量的 msync（只有带这个补丁的 Wine 构建才有）。
    Msync,
    /// 基于事件文件描述符的 esync。
    Esync,
    /// Wine 上游默认：所有同步都经过 wineserver，最慢但最稳。
    Server,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnvConfig {
    pub schema: u32,
    pub name: String,
    /// 用哪个运行时（`runtimes/<id>`）。
    pub runtime: String,
    pub graphics: GraphicsBackend,
    pub sync: SyncMode,
    /// Retina 屏按实际像素渲染，而不是按点数放大。新环境按主屏定（ADR 0036），可以用 `env set --retina` 改。
    pub retina: bool,
    /// 已经写进环境的 Retina 设置。和 `retina` 不一样时（刚用 `env set --retina` 改过），启动程序前运行时会写进去。
    /// 旧配置没有这个字段：它们建环境时都写过 Retina 开，当作 true。
    #[serde(default = "default_true")]
    pub retina_applied: bool,
    /// 让 Rosetta 向程序声明支持 AVX/AVX2。新环境默认不声明：Rosetta 下 AVX 代码比 SSE 慢很多
    /// （.NET 的标量浮点慢 44%），只有检查到没有 AVX 就拒绝启动的程序才需要打开（ADR 0026，docs/research/rosetta-avx.md）。
    /// 旧配置里都显式存着这个值，改默认不影响已有环境。
    pub advertise_avx: bool,
    /// 额外的环境变量，按游戏调参用。
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    /// 运行时已经写进这个环境的固定设置到第几版（各运行时自己定义每一版是什么）。
    /// 旧配置没有这个字段，当作 0；启动程序前运行时会把缺的设置补上。
    #[serde(default)]
    pub prefix_rev: u32,
    /// Windows 里的 DPI。新环境开着 Retina 时是 192；旧配置没有这个字段，当作 96（和它们一直以来的一样，不悄悄改）。
    #[serde(default = "default_dpi")]
    pub dpi: u32,
    /// 已经写进环境的 DPI。和 `dpi` 不一样时（比如刚用 `env set --dpi` 改过），启动程序前运行时会写进去。
    #[serde(default = "default_dpi")]
    pub dpi_applied: u32,
    /// Windows 外壳：Mac 屏幕底部出一条 Windows 任务栏，有开始菜单，环境里的程序在上面有按钮（ADR 0037）。默认关。
    #[serde(default)]
    pub shell: bool,
    /// 已经写进环境的外壳设置。环境里没写过等于关。
    #[serde(default)]
    pub shell_applied: bool,
    /// 手柄的原样模式（ADR 0086）：PlayStation 手柄照原样交给游戏，游戏自己支持 DualSense 时（自适应扳机、PS 按键图标）用。
    /// 默认关：经 SDL 映射成 XInput 手柄，只认 XInput 的游戏（大多数）也能用。
    #[serde(default)]
    pub gamepad_raw: bool,
    /// 已经写进环境的手柄模式。环境里没写过等于 Wine 的默认：原样（所以旧环境、新环境都会在下次启动时写一次）。
    #[serde(default = "default_true")]
    pub gamepad_raw_applied: bool,
    /// 左右 Option 是否都作为 Alt，左右 Command 是否都作为 Ctrl。旧配置沿用驱动默认值。
    #[serde(default)]
    pub option_alt: bool,
    #[serde(default)]
    pub command_ctrl: bool,
    /// 上一次成功写入键盘映射时的值。
    #[serde(default)]
    pub option_alt_applied: bool,
    #[serde(default)]
    pub command_ctrl_applied: bool,
    /// 程序都退出后会话再留几秒（[`DEFAULT_LINGER`]）。以前的配置没有这项，也按默认的 30 秒。
    #[serde(default = "default_linger")]
    pub linger: u32,
    /// Windows 里的用户名（ADR 0039），建环境时定，之后不改：用户目录 `C:\users\<名字>` 里有存档。
    /// `None` 是运行时自己的默认：CrossOver 系写死的 crossover。以前建的环境、在不支持改名的运行时上建的环境都是它。
    #[serde(default)]
    pub username: Option<String>,
    /// `keainie open` 为哪个程序新建的这个环境（Mac 上的完整路径）。下次打开同一个程序时用同一个环境（ADR 0047）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opened_from: Option<PathBuf>,
}

/// 新环境的 Windows 用户名：中性的名字，不用 Mac 的账户名（常常是真名，游戏和遥测会看到）。
pub const NEW_ENV_USERNAME: &str = "user";

/// Windows 账户名的规则（和补丁 0005 一样）：1～20 个字符，不能有控制字符和 `"/\[]:;|=,+*?<>@`，不能以 `.` 结尾。
pub fn parse_username(s: &str) -> Result<String> {
    parse_username_with(s, &Words::default())
}

/// 同 [`parse_username`]，出错照 `words` 说
pub fn parse_username_with(s: &str, words: &Words) -> Result<String> {
    let n = s.chars().count();
    let bad = s.chars().any(|c| (c as u32) < 0x20 || "\"/\\[]:;|=,+*?<>@".contains(c));
    if n == 0 || n > 20 || bad || s.ends_with('.') || s.trim() != s {
        bail!(fill(&words.invalid_username, &[&format!("{s:?}")]));
    }
    Ok(s.to_string())
}

impl EnvConfig {
    pub fn new(name: &str, runtime: &str) -> Result<Self> {
        validate_name(name)?;
        Ok(Self {
            schema: SCHEMA,
            name: name.to_string(),
            runtime: runtime.to_string(),
            graphics: GraphicsBackend::Auto,
            sync: SyncMode::Auto,
            retina: true,
            // 还没初始化：环境里没有这项设置，Wine 默认是关着的
            retina_applied: false,
            advertise_avx: false,
            env: BTreeMap::new(),
            prefix_rev: 0,
            // retina 默认开着，所以新环境默认 192。
            dpi: RETINA_DPI,
            dpi_applied: DEFAULT_DPI,
            shell: false,
            shell_applied: false,
            gamepad_raw: false,
            gamepad_raw_applied: true,
            option_alt: false,
            command_ctrl: false,
            option_alt_applied: false,
            command_ctrl_applied: false,
            linger: DEFAULT_LINGER,
            username: None,
            opened_from: None,
        })
    }

    pub fn prefix_dir(env_dir: &Path) -> PathBuf {
        env_dir.join("prefix")
    }

    pub fn load(env_dir: &Path) -> Result<Self> {
        Self::load_with(env_dir, &Words::default())
    }

    /// 同 [`EnvConfig::load`]，出错照 `words` 说
    pub fn load_with(env_dir: &Path, words: &Words) -> Result<Self> {
        let path = env_dir.join(CONFIG_FILE);
        let shown = path.display().to_string();
        let text = std::fs::read_to_string(&path).with_context(|| fill(&words.read, &[&shown]))?;
        let cfg: Self = serde_json::from_str(&text).with_context(|| fill(&words.invalid_format, &[&shown]))?;
        if cfg.schema > SCHEMA {
            bail!(fill(&words.newer_schema, &[&shown, &cfg.schema.to_string()]));
        }
        Ok(cfg)
    }

    /// 先写临时文件再改名，中途断电也不会留下写了一半的配置。
    pub fn save(&self, env_dir: &Path) -> Result<()> {
        self.save_with(env_dir, &Words::default())
    }

    /// 同 [`EnvConfig::save`]，出错照 `words` 说
    pub fn save_with(&self, env_dir: &Path, words: &Words) -> Result<()> {
        std::fs::create_dir_all(env_dir).with_context(|| fill(&words.create_dir, &[&env_dir.display().to_string()]))?;
        let path = env_dir.join(CONFIG_FILE);
        let tmp = env_dir.join(format!(".{CONFIG_FILE}.tmp"));
        let mut text = serde_json::to_string_pretty(self)?;
        text.push('\n');
        std::fs::write(&tmp, text).with_context(|| fill(&words.write, &[&tmp.display().to_string()]))?;
        std::fs::rename(&tmp, &path).with_context(|| fill(&words.save, &[&path.display().to_string()]))?;
        Ok(())
    }
}

/// 列出所有环境，按名字排序。读不了的目录跳过并在第二个返回值里说明原因。
pub fn list(home: &Home) -> (Vec<EnvConfig>, Vec<String>) {
    list_with(home, &Words::default())
}

/// 同 [`list`]，说明原因照 `words` 说
pub fn list_with(home: &Home, words: &Words) -> (Vec<EnvConfig>, Vec<String>) {
    let mut envs = Vec::new();
    let mut problems = Vec::new();
    use std::io::ErrorKind;
    let root = home.envs();
    let rd = match std::fs::read_dir(&root) {
        Ok(rd) => rd,
        Err(e) => {
            // 初次运行尚未建 envs。已有断链、上层不是目录或权限不足都要报出来。
            if e.kind() != ErrorKind::NotFound
                || !root.symlink_metadata().is_err_and(|e| e.kind() == ErrorKind::NotFound)
            {
                problems.push(fill(&words.read_folder, &[&root.display().to_string(), &e.to_string()]));
            }
            return (envs, problems);
        }
    };
    for entry in rd {
        let dir = match entry {
            Ok(entry) => entry.path(),
            Err(e) => {
                problems.push(fill(&words.read_entry, &[&root.display().to_string(), &e.to_string()]));
                continue;
            }
        };
        let config = dir.join(CONFIG_FILE);
        match config.symlink_metadata() {
            // 跳过尚无配置的目录以及 envs 下的无关普通文件。
            Err(e) if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => continue,
            Err(e) => {
                problems.push(fill(&words.read_metadata, &[&config.display().to_string(), &e.to_string()]));
                continue;
            }
            Ok(_) => {}
        }
        match EnvConfig::load_with(&dir, words) {
            Ok(cfg) => envs.push(cfg),
            Err(e) => problems.push(format!("{e:#}")),
        }
    }
    envs.sort_by(|a, b| a.name.cmp(&b.name));
    (envs, problems)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp_home(tag: &str) -> Home {
        let dir = std::env::temp_dir().join(format!("keainie-test-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        Home::at(dir)
    }

    #[test]
    fn save_load_list() {
        let home = tmp_home("env");
        home.ensure().unwrap();
        let mut a = EnvConfig::new("steam", "wine-x").unwrap();
        a.env.insert("DXMT_LOG_LEVEL".into(), "none".into());
        a.save(&home.env_dir("steam").unwrap()).unwrap();
        EnvConfig::new("alpha", "wine-x").unwrap().save(&home.env_dir("alpha").unwrap()).unwrap();

        assert_eq!(EnvConfig::load(&home.env_dir("steam").unwrap()).unwrap(), a);
        let (envs, problems) = list(&home);
        assert!(problems.is_empty());
        assert_eq!(envs.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), ["alpha", "steam"]);
        std::fs::remove_dir_all(home.root()).unwrap();
    }

    #[test]
    fn old_config_without_prefix_rev_loads_as_zero() {
        let home = tmp_home("rev");
        let dir = home.env_dir("old").unwrap();
        std::fs::create_dir_all(&dir).unwrap();
        // M1 时写的配置还没有 prefix_rev 字段。
        let old = r#"{"schema":1,"name":"old","runtime":"r","graphics":"auto","sync":"auto","retina":true,"advertise_avx":true,"env":{}}"#;
        std::fs::write(dir.join(CONFIG_FILE), old).unwrap();
        let cfg = EnvConfig::load(&dir).unwrap();
        assert_eq!(cfg.prefix_rev, 0);
        // 也没有 DPI 字段：当作 Wine 的默认 96，并且已经是这个值，不会去改它。
        assert_eq!((cfg.dpi, cfg.dpi_applied), (DEFAULT_DPI, DEFAULT_DPI));
        // 也没有 retina_applied：以前建环境时都写过 Retina 开
        assert!(cfg.retina && cfg.retina_applied);
        assert!(!cfg.shell && !cfg.shell_applied);
        // 也没有手柄模式：默认映射成 XInput 手柄；环境里没写过，等于 Wine 的默认（原样），下次启动时写进去（ADR 0086）
        assert!(!cfg.gamepad_raw && cfg.gamepad_raw_applied);
        let new = EnvConfig::new("n", "r").unwrap();
        assert!(!new.gamepad_raw && new.gamepad_raw_applied);
        // 也没有 username：用运行时默认的 crossover，存档在 C:\users\crossover
        assert_eq!(cfg.username, None);
        // 也没有 linger：和新环境一样留 30 秒（ADR 0210）
        assert_eq!((cfg.linger, new.linger), (DEFAULT_LINGER, DEFAULT_LINGER));
        std::fs::remove_dir_all(home.root()).unwrap();
    }

    #[test]
    fn usernames_follow_windows_rules() {
        assert_eq!(parse_username(NEW_ENV_USERNAME).unwrap(), "user");
        assert_eq!(parse_username("小明").unwrap(), "小明");
        assert!(parse_username("abcdefghij0123456789").is_ok());
        for bad in ["", "abcdefghij01234567890", "a/b", "a\\b", "a:b", "a*", "who?", "a@b", "end.", " lead", "tab\t"] {
            assert!(parse_username(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn new_env_wants_retina_dpi() {
        let cfg = EnvConfig::new("x", "r").unwrap();
        assert!(cfg.retina);
        assert_eq!(cfg.dpi, RETINA_DPI);
        // 还没写进环境：初始化时会写。
        assert_eq!(cfg.dpi_applied, DEFAULT_DPI);
    }

    #[test]
    fn dpi_parsing() {
        assert_eq!(parse_dpi("192").unwrap(), 192);
        assert_eq!(parse_dpi("96").unwrap(), 96);
        assert!(parse_dpi("95").is_err());
        assert!(parse_dpi("481").is_err());
        assert!(parse_dpi("big").is_err());
    }

    #[test]
    fn linger_parsing() {
        assert_eq!(parse_linger("0").unwrap(), 0);
        assert_eq!(parse_linger("30").unwrap(), 30);
        assert_eq!(parse_linger("600").unwrap(), 600);
        assert!(parse_linger("601").is_err());
        assert!(parse_linger("-1").is_err());
        assert!(parse_linger("half").is_err());
    }

    #[test]
    fn errors_follow_the_words() {
        let named = Words {
            linger_number: "<linger_number %@>".into(),
            linger_range: "<linger_range %1$@ %2$@ %3$@>".into(),
            dpi_number: "<dpi_number %@>".into(),
            dpi_range: "<dpi_range %1$@ %2$@ %3$@ 100%%>".into(),
            invalid_username: "<invalid_username %@>".into(),
            read: "<read %@>".into(),
            invalid_format: "<invalid_format %@>".into(),
            newer_schema: "<newer_schema %2$@ %1$@>".into(),
            create_dir: "<create_dir %@>".into(),
            write: "<write %@>".into(),
            save: "<save %@>".into(),
            read_folder: "<read_folder %1$@ %2$@>".into(),
            read_entry: "<read_entry %1$@ %2$@>".into(),
            read_metadata: "<read_metadata %1$@ %2$@>".into(),
        };
        let said = |e: anyhow::Error| e.to_string();
        let (low, high) = (DPI_RANGE.start(), DPI_RANGE.end());
        assert_eq!(said(parse_linger_with("x", &named).unwrap_err()), "<linger_number x>");
        assert_eq!(said(parse_linger_with("601", &named).unwrap_err()), "<linger_range 0 600 601>");
        assert_eq!(said(parse_dpi_with("x", &named).unwrap_err()), "<dpi_number x>");
        assert_eq!(said(parse_dpi_with("1", &named).unwrap_err()), format!("<dpi_range {low} {high} 1 100%>"));
        assert_eq!(said(parse_username_with("a/b", &named).unwrap_err()), "<invalid_username \"a/b\">");

        let home = tmp_home("words");
        let dir = home.env_dir("x").unwrap();
        let config = dir.join(CONFIG_FILE).display().to_string();
        assert_eq!(said(EnvConfig::load_with(&dir, &named).unwrap_err()), format!("<read {config}>"));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(CONFIG_FILE), "{").unwrap();
        assert_eq!(said(EnvConfig::load_with(&dir, &named).unwrap_err()), format!("<invalid_format {config}>"));
        let mut cfg = EnvConfig::new("x", "r").unwrap();
        cfg.schema = SCHEMA + 1;
        cfg.save(&dir).unwrap();
        let newer = format!("<newer_schema {} {config}>", SCHEMA + 1);
        assert_eq!(said(EnvConfig::load_with(&dir, &named).unwrap_err()), newer);

        // 存不了：上一层是个文件、临时文件的地方是个文件夹、配置的地方是个文件夹
        let blocked = dir.join(CONFIG_FILE).join("y");
        let shown = blocked.display().to_string();
        assert_eq!(said(cfg.save_with(&blocked, &named).unwrap_err()), format!("<create_dir {shown}>"));
        let other = home.env_dir("w").unwrap();
        let tmp = other.join(format!(".{CONFIG_FILE}.tmp"));
        std::fs::create_dir_all(&tmp).unwrap();
        assert_eq!(said(cfg.save_with(&other, &named).unwrap_err()), format!("<write {}>", tmp.display()));
        std::fs::remove_dir(&tmp).unwrap();
        std::fs::create_dir_all(other.join(CONFIG_FILE).join("占着")).unwrap();
        let target = other.join(CONFIG_FILE).display().to_string();
        assert_eq!(said(cfg.save_with(&other, &named).unwrap_err()), format!("<save {target}>"));

        // 列环境：读不了的配置照字说；环境目录是个文件
        let (_, problems) = list_with(&home, &named);
        assert!(problems.iter().any(|p| p == &newer), "{problems:?}");
        std::fs::remove_dir_all(home.root()).unwrap();
        std::fs::create_dir_all(home.root()).unwrap();
        std::fs::write(home.envs(), "").unwrap();
        let (_, problems) = list_with(&home, &named);
        assert_eq!(problems.len(), 1);
        assert!(problems[0].starts_with(&format!("<read_folder {} ", home.envs().display())), "{problems:?}");

        // 不带字的照旧是中文原文
        assert_eq!(
            said(parse_dpi("1").unwrap_err()),
            format!("DPI 要在 {low} 到 {high} 之间（96 是 100%，192 是 200%），不是 1")
        );
        assert_eq!(said(parse_linger("601").unwrap_err()), "留几秒要在 0 到 600 之间（0 是不留），不是 601");
        let bad =
            "用户名 \"a/b\" 不能用：要 1～20 个字符，不能有 \"/\\[]:;|=,+*?<>@，不能以空格开头或结尾、不能以 . 结尾";
        assert_eq!(said(parse_username("a/b").unwrap_err()), bad);
        let (_, problems) = list(&home);
        assert!(problems[0].starts_with(&format!("读取环境目录 {} 失败：", home.envs().display())), "{problems:?}");
        assert_eq!(said(EnvConfig::load(&dir).unwrap_err()), format!("读取 {config} 失败"));
        std::fs::remove_dir_all(home.root()).unwrap();
    }

    #[test]
    fn rejects_newer_schema() {
        let home = tmp_home("schema");
        let dir = home.env_dir("x").unwrap();
        let mut cfg = EnvConfig::new("x", "r").unwrap();
        cfg.schema = SCHEMA + 1;
        cfg.save(&dir).unwrap();
        assert!(EnvConfig::load(&dir).is_err());
        std::fs::remove_dir_all(home.root()).unwrap();
    }
}
