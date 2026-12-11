//! 目录布局。
//!
//! 所有东西都在一个根目录下（默认 `~/.keainie`，可以用 `KEAINIE_HOME` 换）：
//!
//! ```text
//! ~/.keainie/
//!   runtimes/<id>/     从官方渠道下载的运行时（Wine 等），每个带一份 keainie-runtime.json
//!   components/<id>/   从官方渠道下载的组件（DXMT 等图形后端），按环境启用
//!   envs/<名字>/        一个隔离环境：keainie.json 是配置，prefix/ 是 Wine 的 C 盘
//!   cache/             下载缓存
//!   logs/              每次启动的日志
//! ```
//!
//! 不放在 ~/Documents、~/Downloads 下面：launchd 拉起的进程读不了那两个目录（TCC 限制）。

use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};

#[derive(Debug, Clone)]
pub struct Home {
    root: PathBuf,
}

impl Home {
    /// 按 `KEAINIE_HOME`、`$HOME/.keainie` 的顺序决定根目录。不创建任何东西。
    pub fn resolve() -> Result<Self> {
        if let Some(dir) = std::env::var_os("KEAINIE_HOME").filter(|v| !v.is_empty()) {
            return Ok(Self::at(PathBuf::from(dir)));
        }
        let home = std::env::var_os("HOME").context("没有 HOME 环境变量，无法确定 ~/.keainie 在哪")?;
        Ok(Self::at(PathBuf::from(home).join(".keainie")))
    }

    pub fn at(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }
    pub fn runtimes(&self) -> PathBuf {
        self.root.join("runtimes")
    }
    pub fn components(&self) -> PathBuf {
        self.root.join("components")
    }
    pub fn envs(&self) -> PathBuf {
        self.root.join("envs")
    }
    pub fn cache(&self) -> PathBuf {
        self.root.join("cache")
    }
    pub fn logs(&self) -> PathBuf {
        self.root.join("logs")
    }

    /// 一个环境的目录。名字只允许字母、数字、`-`、`_`、`.`，避免路径穿越和 shell 转义问题。
    pub fn env_dir(&self, name: &str) -> Result<PathBuf> {
        validate_name(name)?;
        Ok(self.envs().join(name))
    }

    /// 建好所有一级目录。重复调用没有副作用。
    pub fn ensure(&self) -> Result<()> {
        for dir in [self.runtimes(), self.components(), self.envs(), self.cache(), self.logs()] {
            std::fs::create_dir_all(&dir).with_context(|| format!("创建 {} 失败", dir.display()))?;
        }
        Ok(())
    }
}

pub fn validate_name(name: &str) -> Result<()> {
    let ok = !name.is_empty()
        && name.len() <= 64
        && !name.starts_with('.')
        // 以 - 开头的会被当成选项（比如 `env create --help` 曾经建出一个叫 --help 的环境）。
        && !name.starts_with('-')
        && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'));
    if !ok {
        bail!("名字「{name}」不合法：只能用字母、数字、- _ .，不能以 . 或 - 开头，最长 64 个字符");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert!(validate_name("steam").is_ok());
        assert!(validate_name("elden-ring_1.2").is_ok());
        assert!(validate_name("").is_err());
        assert!(validate_name("..").is_err());
        assert!(validate_name("a/b").is_err());
        assert!(validate_name("游戏").is_err());
        assert!(validate_name("--help").is_err());
        assert!(validate_name("-x").is_err());
    }

    #[test]
    fn layout() {
        let h = Home::at("/tmp/k");
        assert_eq!(h.env_dir("x").unwrap(), PathBuf::from("/tmp/k/envs/x"));
        assert_eq!(h.runtimes(), PathBuf::from("/tmp/k/runtimes"));
        assert_eq!(h.components(), PathBuf::from("/tmp/k/components"));
    }
}
