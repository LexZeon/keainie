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

use std::path::{Component, Path, PathBuf};

use anyhow::{bail, Context, Result};

#[derive(Debug, Clone)]
pub struct Home {
    root: PathBuf,
}

impl Home {
    /// 按 `KEAINIE_HOME`、`$HOME/.keainie` 的顺序决定根目录。不创建任何东西。
    pub fn resolve() -> Result<Self> {
        match std::env::var_os("KEAINIE_HOME") {
            Some(dir) => Self::configured(Path::new(&dir)),
            None => {
                let home = std::env::var_os("HOME")
                    .filter(|v| !v.is_empty())
                    .context("没有 HOME 环境变量，无法确定 ~/.keainie 在哪")?;
                Self::configured(&Path::new(&home).join(".keainie"))
            }
        }
    }

    fn configured(dir: &Path) -> Result<Self> {
        if dir.as_os_str().is_empty() {
            bail!("KEAINIE_HOME 为空，请指定 Keainie 的目录或取消这个设置");
        }
        // 保留相对目录的用法，先将它固定在启动时的工作目录。
        let root: PathBuf = std::path::absolute(dir)?.components().collect();
        validate_root(&root)?;
        Ok(Self::at(root))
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
            check_managed_path(self.root(), &dir)?;
            std::fs::create_dir_all(&dir).with_context(|| format!("创建 {} 失败", dir.display()))?;
        }
        Ok(())
    }
}

fn validate_root(root: &Path) -> Result<()> {
    if !root.is_absolute() || root.parent().is_none() || root.components().any(|c| c == Component::ParentDir) {
        bail!("Keainie 的根目录必须指向一个具体的文件夹：{}", root.display());
    }
    Ok(())
}

/// 检查根目录以内的每一段。尚未创建的普通子路径可以使用，已有的链接（包括断链）交给用户处理。
/// 根目录本身可以是链接（用户把整个 Keainie 目录放到外接盘上，再从 ~/.keainie 链过去），
/// 删除时也只会删到链接所指的那个目录里面；系统的 /var、/tmp 等路径别名也仍可使用。
pub fn check_managed_path(root: &Path, path: &Path) -> Result<()> {
    validate_root(root)?;
    let relative = path.strip_prefix(root).context("目标不在管理目录下")?;
    if relative.as_os_str().is_empty() || relative.components().any(|c| !matches!(c, Component::Normal(_))) {
        bail!("目标必须在管理目录内：{}", path.display());
    }
    let mut current: PathBuf = root.components().collect();
    for part in relative.iter() {
        current.push(part);
        match std::fs::symlink_metadata(&current) {
            Ok(m) if m.is_symlink() => bail!("{} 是符号链接，请先确认管理目录的位置", current.display()),
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => break,
            Err(e) => return Err(e).with_context(|| format!("检查 {} 失败", current.display())),
        }
    }
    Ok(())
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
    fn cleanup_checks_root_and_each_child() {
        for root in ["", "/", "/tmp/.."] {
            assert!(Home::configured(Path::new(root)).is_err(), "{root:?}");
        }
        let configured = Home::configured(Path::new("relative-home")).unwrap();
        assert_eq!(configured.root(), std::env::current_dir().unwrap().join("relative-home"));
        let root = std::env::temp_dir().join(format!("keainie-managed-path-{}", std::process::id()));
        let home = Home::at(root.join("home"));
        home.ensure().unwrap();
        let dir = home.env_dir("demo").unwrap();
        assert!(check_managed_path(home.root(), &dir.join("prefix")).is_ok());
        assert!(check_managed_path(home.root(), home.root()).is_err());
        assert!(check_managed_path(home.root(), &root.join("another")).is_err());
        assert!(check_managed_path(home.root(), &home.root().join("missing/../cache")).is_err());
        std::fs::create_dir(&dir).unwrap();
        std::os::unix::fs::symlink("missing", dir.join("prefix")).unwrap();
        assert!(check_managed_path(home.root(), &dir.join("prefix/drive_c")).is_err());
        // 根目录本身是链接可以；链接后面的子目录照样逐段检查
        let alias = root.join("alias");
        std::os::unix::fs::symlink(home.root(), &alias).unwrap();
        assert!(check_managed_path(&alias, &alias.join("cache")).is_ok());
        assert!(Home::at(&alias).ensure().is_ok());
        assert!(check_managed_path(&alias, &alias.join("envs/demo/prefix/drive_c")).is_err());
        std::fs::remove_dir_all(root).unwrap();
    }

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
