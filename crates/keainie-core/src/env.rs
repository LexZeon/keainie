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
use crate::{GraphicsBackend, Home};

pub const SCHEMA: u32 = 1;
pub const CONFIG_FILE: &str = "keainie.json";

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
    /// Retina 屏按实际像素渲染，而不是按点数放大。
    pub retina: bool,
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
            advertise_avx: false,
            env: BTreeMap::new(),
            prefix_rev: 0,
        })
    }

    pub fn prefix_dir(env_dir: &Path) -> PathBuf {
        env_dir.join("prefix")
    }

    pub fn load(env_dir: &Path) -> Result<Self> {
        let path = env_dir.join(CONFIG_FILE);
        let text = std::fs::read_to_string(&path).with_context(|| format!("读取 {} 失败", path.display()))?;
        let cfg: Self = serde_json::from_str(&text).with_context(|| format!("{} 格式不对", path.display()))?;
        if cfg.schema > SCHEMA {
            bail!("{} 是更新版本的 Keainie 写的（schema {}），请先升级 Keainie", path.display(), cfg.schema);
        }
        Ok(cfg)
    }

    /// 先写临时文件再改名，中途断电也不会留下写了一半的配置。
    pub fn save(&self, env_dir: &Path) -> Result<()> {
        std::fs::create_dir_all(env_dir).with_context(|| format!("创建 {} 失败", env_dir.display()))?;
        let path = env_dir.join(CONFIG_FILE);
        let tmp = env_dir.join(format!(".{CONFIG_FILE}.tmp"));
        let mut text = serde_json::to_string_pretty(self)?;
        text.push('\n');
        std::fs::write(&tmp, text).with_context(|| format!("写入 {} 失败", tmp.display()))?;
        std::fs::rename(&tmp, &path).with_context(|| format!("保存 {} 失败", path.display()))?;
        Ok(())
    }
}

/// 列出所有环境，按名字排序。读不了的目录跳过并在第二个返回值里说明原因。
pub fn list(home: &Home) -> (Vec<EnvConfig>, Vec<String>) {
    let mut envs = Vec::new();
    let mut problems = Vec::new();
    let Ok(rd) = std::fs::read_dir(home.envs()) else { return (envs, problems) };
    for entry in rd.flatten() {
        let dir = entry.path();
        if !dir.join(CONFIG_FILE).exists() {
            continue;
        }
        match EnvConfig::load(&dir) {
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
        assert_eq!(EnvConfig::load(&dir).unwrap().prefix_rev, 0);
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
