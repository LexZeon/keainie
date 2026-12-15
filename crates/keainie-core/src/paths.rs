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

use anyhow::Result;

/// 目录布局出错时说的话（ADR 0213 第二十一轮）。keainie_core 拿不到语言文件：默认是中文原文，
/// 命令行打印出错时取好用户语言的字，照 [`PathError::say`] 说（`texts::error_text`）。
/// `%@` 是占位，用 [`crate::runlog::fill`] 填
#[derive(Debug, Clone)]
pub struct Words {
    pub no_home: String,
    pub empty_home: String,
    /// 以下 %@ 是路径
    pub root_folder: String,
    pub outside: String,
    pub inside: String,
    pub symlink: String,
    pub check: String,
    /// %@ 是名字
    pub invalid_name: String,
    /// %@ 是路径（和环境配置共用 `core.io.create_dir`）
    pub create_dir: String,
}

impl Default for Words {
    fn default() -> Self {
        let owned = |s: &str| s.to_string();
        Self {
            no_home: owned("没有 HOME 环境变量，无法确定 ~/.keainie 在哪"),
            empty_home: owned("KEAINIE_HOME 为空，请指定 Keainie 的目录或取消这个设置"),
            root_folder: owned("Keainie 的根目录必须指向一个具体的文件夹：%@"),
            outside: owned("目标不在管理目录下"),
            inside: owned("目标必须在管理目录内：%@"),
            symlink: owned("%@ 是符号链接，请先确认管理目录的位置"),
            check: owned("检查 %@ 失败"),
            invalid_name: owned("名字「%@」不合法：只能用字母、数字、- _ .，不能以 . 或 - 开头，最长 64 个字符"),
            create_dir: owned("创建 %@ 失败"),
        }
    }
}

/// 目录布局的出错。这几个函数到处都在用，不一个个加带字的版本：出错带类型，
/// 打印的地方在出错链里找到它，再照用户的语言说（ADR 0213 第二十一轮）
#[derive(Debug)]
pub enum PathError {
    NoHome,
    EmptyHome,
    RootFolder(PathBuf),
    Outside,
    Inside(PathBuf),
    Symlink(PathBuf),
    /// Mac 说的原因放在 `source`，出错链里跟在后面
    Check {
        path: PathBuf,
        source: std::io::Error,
    },
    InvalidName(String),
    CreateDir {
        path: PathBuf,
        source: std::io::Error,
    },
}

impl PathError {
    /// 照 `words` 说这个出错（不带 Mac 说的原因）
    pub fn say(&self, words: &Words) -> String {
        use crate::runlog::fill;
        let shown = |p: &Path| p.display().to_string();
        match self {
            Self::NoHome => words.no_home.clone(),
            Self::EmptyHome => words.empty_home.clone(),
            Self::RootFolder(p) => fill(&words.root_folder, &[&shown(p)]),
            Self::Outside => words.outside.clone(),
            Self::Inside(p) => fill(&words.inside, &[&shown(p)]),
            Self::Symlink(p) => fill(&words.symlink, &[&shown(p)]),
            Self::Check { path, .. } => fill(&words.check, &[&shown(path)]),
            Self::InvalidName(name) => fill(&words.invalid_name, &[name]),
            Self::CreateDir { path, .. } => fill(&words.create_dir, &[&shown(path)]),
        }
    }
}

impl std::fmt::Display for PathError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.say(&Words::default()))
    }
}

impl std::error::Error for PathError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Check { source, .. } | Self::CreateDir { source, .. } => Some(source),
            _ => None,
        }
    }
}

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
                let home = std::env::var_os("HOME").filter(|v| !v.is_empty()).ok_or(PathError::NoHome)?;
                Self::configured(&Path::new(&home).join(".keainie"))
            }
        }
    }

    fn configured(dir: &Path) -> Result<Self> {
        if dir.as_os_str().is_empty() {
            return Err(PathError::EmptyHome.into());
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
            std::fs::create_dir_all(&dir).map_err(|source| PathError::CreateDir { path: dir.clone(), source })?;
        }
        Ok(())
    }
}

fn validate_root(root: &Path) -> Result<()> {
    if !root.is_absolute() || root.parent().is_none() || root.components().any(|c| c == Component::ParentDir) {
        return Err(PathError::RootFolder(root.to_path_buf()).into());
    }
    Ok(())
}

/// 检查根目录以内的每一段。尚未创建的普通子路径可以使用，已有的链接（包括断链）交给用户处理。
/// 根目录本身可以是链接（用户把整个 Keainie 目录放到外接盘上，再从 ~/.keainie 链过去），
/// 删除时也只会删到链接所指的那个目录里面；系统的 /var、/tmp 等路径别名也仍可使用。
pub fn check_managed_path(root: &Path, path: &Path) -> Result<()> {
    validate_root(root)?;
    let relative = path.strip_prefix(root).map_err(|_| PathError::Outside)?;
    if relative.as_os_str().is_empty() || relative.components().any(|c| !matches!(c, Component::Normal(_))) {
        return Err(PathError::Inside(path.to_path_buf()).into());
    }
    let mut current: PathBuf = root.components().collect();
    for part in relative.iter() {
        current.push(part);
        match std::fs::symlink_metadata(&current) {
            Ok(m) if m.is_symlink() => return Err(PathError::Symlink(current).into()),
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => break,
            Err(source) => return Err(PathError::Check { path: current, source }.into()),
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
        return Err(PathError::InvalidName(name.to_string()).into());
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

    /// ADR 0213 第二十一轮：出错带类型（[`PathError`]），默认照中文原文说、和以前一字不差，给了字就照字说。
    /// 到处都在用的这几个函数不再一个个加 `_with`：命令行打印出错时找到它再照用户的语言说（`texts::error_text`）
    #[test]
    fn path_errors_have_a_type_and_follow_words() {
        let root = std::env::temp_dir().join(format!("keainie-path-words-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let home = Home::at(root.join("home"));
        home.ensure().unwrap();
        std::fs::create_dir(home.envs().join("real")).unwrap();
        std::os::unix::fs::symlink(home.envs().join("real"), home.envs().join("link")).unwrap();
        let kind = |e: anyhow::Error| e.downcast::<PathError>().unwrap();
        let cases = [
            (
                kind(Home::configured(Path::new("")).unwrap_err()),
                "KEAINIE_HOME 为空，请指定 Keainie 的目录或取消这个设置",
            ),
            (kind(validate_root(Path::new("/")).unwrap_err()), "Keainie 的根目录必须指向一个具体的文件夹：/"),
            (kind(check_managed_path(home.root(), &root.join("x")).unwrap_err()), "目标不在管理目录下"),
            (
                kind(check_managed_path(home.root(), home.root()).unwrap_err()),
                &format!("目标必须在管理目录内：{}", home.root().display()),
            ),
            (
                kind(check_managed_path(home.root(), &home.envs().join("link/prefix")).unwrap_err()),
                &format!("{} 是符号链接，请先确认管理目录的位置", home.envs().join("link").display()),
            ),
            (
                kind(validate_name("a/b").unwrap_err()),
                "名字「a/b」不合法：只能用字母、数字、- _ .，不能以 . 或 - 开头，最长 64 个字符",
            ),
        ];
        let words = Words {
            no_home: "W-no-home".into(),
            empty_home: "W-empty".into(),
            root_folder: "W-root %@".into(),
            outside: "W-outside".into(),
            inside: "W-inside %@".into(),
            symlink: "W-link %@".into(),
            check: "W-check %@".into(),
            invalid_name: "W-name %@".into(),
            create_dir: "W-create %@".into(),
        };
        let said: Vec<String> = cases.iter().map(|(e, _)| e.say(&words)).collect();
        for ((error, chinese), said) in cases.iter().zip(&said) {
            assert_eq!(error.to_string(), *chinese);
            assert!(said.starts_with("W-"), "{said}");
        }
        assert_eq!(said[5], "W-name a/b");
        assert_eq!(PathError::NoHome.to_string(), "没有 HOME 环境变量，无法确定 ~/.keainie 在哪");
        assert_eq!(PathError::NoHome.say(&words), "W-no-home");
        // 检查、建文件夹出错：Mac 说的原因跟在后面（source），自己只说哪一步
        let io = || std::io::Error::from(std::io::ErrorKind::PermissionDenied);
        let check = PathError::Check { path: "/a".into(), source: io() };
        assert_eq!(check.to_string(), "检查 /a 失败");
        assert_eq!(check.say(&words), "W-check /a");
        assert!(std::error::Error::source(&check).is_some());
        let create = PathError::CreateDir { path: "/b".into(), source: io() };
        assert_eq!(create.to_string(), "创建 /b 失败");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn layout() {
        let h = Home::at("/tmp/k");
        assert_eq!(h.env_dir("x").unwrap(), PathBuf::from("/tmp/k/envs/x"));
        assert_eq!(h.runtimes(), PathBuf::from("/tmp/k/runtimes"));
        assert_eq!(h.components(), PathBuf::from("/tmp/k/components"));
    }
}
