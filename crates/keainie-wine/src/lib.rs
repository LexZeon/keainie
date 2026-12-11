//! Wine 运行时。
//!
//! Wine 是 LGPL 的开源项目，用净室方式重新实现 Windows 接口。Keainie 不打包 Wine：
//! 它装在用户机器的 `runtimes/<id>/` 下，由安装命令从官方渠道下载（钉死版本和校验和）；
//! 也可以用 `KEAINIE_WINE=<wine 可执行文件>` 指定用户自己装的那份。
//!
//! 现状（2026-12-11，M2 Max / macOS 27.2.1 / wine-stable-11.0_1 实测）：安装、版本探测、`init_env`、
//! `launch` 都跑通了，64 位和 32 位（WoW64）程序都能运行，记事本能弹出原生窗口。

pub mod install;
pub mod pins;

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use anyhow::{bail, Context, Result};
use keainie_core::macho;
use keainie_core::{
    EnvConfig, GraphicsBackend, Home, LaunchRequest, Runtime, RuntimeInfo, RuntimeKind, RuntimeManifest, SyncMode,
};

/// 用户自己指定 Wine 时用的运行时 id。
pub const USER_RUNTIME_ID: &str = "user";

pub struct WineRuntime {
    info: RuntimeInfo,
}

/// 找出所有 Wine 运行时。第二个返回值是没能加载的运行时和原因（不让一个坏掉的运行时挡住其他的）。
pub fn discover(home: &Home, rosetta: bool) -> (Vec<WineRuntime>, Vec<String>) {
    let mut found = Vec::new();
    let mut problems = Vec::new();

    if let Some(path) = std::env::var_os("KEAINIE_WINE").filter(|v| !v.is_empty()) {
        let entry = PathBuf::from(path);
        match WineRuntime::from_parts(USER_RUNTIME_ID, None, &entry, format!("user:{}", entry.display()), rosetta) {
            Ok(rt) => found.push(rt),
            Err(e) => problems.push(format!("KEAINIE_WINE：{e:#}")),
        }
    }

    if let Ok(rd) = std::fs::read_dir(home.runtimes()) {
        let mut dirs: Vec<PathBuf> = rd.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
        dirs.sort();
        for dir in dirs {
            match load_installed(&dir, rosetta) {
                Ok(Some(rt)) => found.push(rt),
                Ok(None) => {}
                Err(e) => problems.push(format!("{}：{e:#}", dir.display())),
            }
        }
    }
    (found, problems)
}

fn load_installed(dir: &Path, rosetta: bool) -> Result<Option<WineRuntime>> {
    if !dir.join(keainie_core::runtime::MANIFEST_FILE).exists() {
        return Ok(None);
    }
    let m = RuntimeManifest::load(dir)?;
    if m.kind != RuntimeKind::Wine {
        return Ok(None);
    }
    let rt = WineRuntime::from_parts(
        &m.id,
        Some(&m.version),
        &dir.join(&m.entry),
        format!("official:{}", m.source),
        rosetta,
    )?;
    Ok(Some(rt))
}

impl WineRuntime {
    fn from_parts(
        id: &str,
        manifest_version: Option<&str>,
        entry: &Path,
        source: String,
        rosetta: bool,
    ) -> Result<Self> {
        if !entry.is_file() {
            bail!("找不到 Wine 程序 {}", entry.display());
        }
        let kind = macho::inspect(entry).with_context(|| format!("读取 {} 失败", entry.display()))?;
        let needs_rosetta = kind.needs_rosetta();
        let version = if needs_rosetta && !rosetta {
            // 没有 Rosetta 跑不了它，只能信说明文件里的版本。
            manifest_version
                .map(|v| format!("{v}（未运行验证：缺 Rosetta 2）"))
                .unwrap_or_else(|| "未知（缺 Rosetta 2）".into())
        } else {
            probe_version(entry).unwrap_or_else(|e| format!("未知（{e:#}）"))
        };
        Ok(Self {
            info: RuntimeInfo {
                id: id.to_string(),
                kind: RuntimeKind::Wine,
                version,
                entry: entry.to_path_buf(),
                archs: kind.archs().iter().map(|s| s.to_string()).collect(),
                needs_rosetta,
                source,
            },
        })
    }

    /// 运行这个运行时的程序：带上环境的 WINEPREFIX 和按配置算出的环境变量。
    fn command(&self, home: &Home, cfg: &EnvConfig) -> Result<Command> {
        let env_dir = home.env_dir(&cfg.name)?;
        let mut cmd = Command::new(&self.info.entry);
        cmd.env("WINEPREFIX", EnvConfig::prefix_dir(&env_dir));
        if std::env::var_os("WINEDEBUG").is_none() {
            cmd.env("WINEDEBUG", "-all");
        }
        for (k, v) in launch_env(cfg) {
            cmd.env(k, v);
        }
        Ok(cmd)
    }
}

/// 按环境配置算出要设的环境变量。单独拿出来是为了能测试。
///
/// 这些变量名来自各 Wine 分支和 Rosetta 的公开说明，是否生效取决于具体构建，以 docs/research 的实测为准。
pub fn launch_env(cfg: &EnvConfig) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    match cfg.sync {
        SyncMode::Auto | SyncMode::Msync => out.push(("WINEMSYNC".into(), "1".into())),
        SyncMode::Esync => out.push(("WINEESYNC".into(), "1".into())),
        SyncMode::Server => {}
    }
    if cfg.advertise_avx {
        out.push(("ROSETTA_ADVERTISE_AVX".into(), "1".into()));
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

    fn init_env(&self, home: &Home, cfg: &EnvConfig) -> Result<()> {
        let env_dir = home.env_dir(&cfg.name)?;
        std::fs::create_dir_all(EnvConfig::prefix_dir(&env_dir))?;
        // 初始化时 Wine 会打印大量信息（比如 Vulkan 扩展列表），写进日志，不刷屏。
        std::fs::create_dir_all(home.logs())?;
        let log_path = home.logs().join(format!("{}-init.log", cfg.name));
        let log = std::fs::File::create(&log_path).with_context(|| format!("创建日志 {} 失败", log_path.display()))?;
        let to_log = |cmd: &mut Command| -> Result<()> {
            cmd.stdout(log.try_clone()?).stderr(log.try_clone()?);
            Ok(())
        };
        // 新环境第一次初始化时，Wine 会弹窗问要不要下载 Mono（.NET）和 Gecko（网页控件），弹窗会卡住自动化。
        // 初始化时先禁用这两个组件；需要它们的游戏以后用单独的组件安装命令从 WineHQ 官方下载。
        let mut boot = self.command(home, cfg)?;
        boot.env("WINEDLLOVERRIDES", "mscoree,mshtml=").args(["wineboot", "--init"]);
        to_log(&mut boot)?;
        run_to_end(&mut boot, Duration::from_secs(300))
            .with_context(|| format!("wineboot 初始化环境失败，日志：{}", log_path.display()))?;
        let retina = if cfg.retina { "y" } else { "n" };
        let mut reg = self.command(home, cfg)?;
        to_log(&mut reg)?;
        run_to_end(
            reg.args(["reg", "add", r"HKCU\Software\Wine\Mac Driver", "/v", "RetinaMode", "/d", retina, "/f"]),
            Duration::from_secs(60),
        )
        .context("写入 Retina 设置失败")?;
        Ok(())
    }

    fn launch(&self, home: &Home, cfg: &EnvConfig, req: &LaunchRequest) -> Result<Child> {
        if !matches!(cfg.graphics, GraphicsBackend::Auto | GraphicsBackend::Wined3d) {
            bail!("图形后端 {} 还没实现，目前只能用 auto（等同 wined3d）", cfg.graphics.id());
        }
        let mut cmd = self.command(home, cfg)?;
        cmd.arg(&req.program).args(&req.args);
        if let Some(dir) = &req.cwd {
            cmd.current_dir(dir);
        }
        if let Some(log) = &req.log {
            if let Some(parent) = log.parent() {
                std::fs::create_dir_all(parent)?;
            }
            let f = std::fs::File::create(log).with_context(|| format!("创建日志 {} 失败", log.display()))?;
            cmd.stdout(f.try_clone()?).stderr(f);
        }
        cmd.spawn().with_context(|| format!("启动 {} 失败", self.info.entry.display()))
    }
}

fn probe_version(entry: &Path) -> Result<String> {
    let out = Command::new(entry).arg("--version").stdin(Stdio::null()).output()?;
    let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if !out.status.success() || text.is_empty() {
        bail!("wine --version 没有给出版本");
    }
    Ok(text)
}

/// 运行到结束，超时就杀掉。Wine 的初始化偶尔会卡在弹窗上，不能无限等。
fn run_to_end(cmd: &mut Command, limit: Duration) -> Result<()> {
    let mut child = cmd.stdin(Stdio::null()).spawn()?;
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            if !status.success() {
                bail!("退出码 {status}");
            }
            return Ok(());
        }
        if start.elapsed() > limit {
            let _ = child.kill();
            let _ = child.wait();
            bail!("超过 {} 秒没结束，已停止", limit.as_secs());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn env_vars_follow_config() {
        let mut cfg = EnvConfig::new("g", "r").unwrap();
        assert_eq!(
            launch_env(&cfg),
            vec![("WINEMSYNC".to_string(), "1".to_string()), ("ROSETTA_ADVERTISE_AVX".to_string(), "1".to_string())]
        );
        cfg.sync = SyncMode::Server;
        cfg.advertise_avx = false;
        assert!(launch_env(&cfg).is_empty());
        cfg.sync = SyncMode::Esync;
        cfg.env.insert("WINEESYNC".into(), "0".into());
        assert_eq!(launch_env(&cfg), vec![("WINEESYNC".to_string(), "0".to_string())]);
    }

    #[test]
    fn missing_user_wine_is_reported() {
        let home = Home::at(std::env::temp_dir().join("keainie-wine-none"));
        let rt = WineRuntime::from_parts(USER_RUNTIME_ID, None, Path::new("/nonexistent/wine"), "user:x".into(), true);
        assert!(rt.is_err());
        let (found, _) = discover(&home, true);
        assert!(found.iter().all(|r| r.info().id == USER_RUNTIME_ID));
    }
}
