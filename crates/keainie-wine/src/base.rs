//! 底座（`keainie-base`）当运行时（ADR 0320）：直接叫它，环境的 `prefix` 就是它的家。
//!
//! Wine 要的那一套这里都没有：没有服务端进程，不跑 wineboot，不设 `WINE*` 环境变量；登记项、字体、共享的数据底座第一次开程序时自己备好。
//! 盘符和 Wine 的环境一样放在 `dosdevices`，所以换路径、配盘符（[`keainie_core::winpath`]）两种运行时共用。

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant, SystemTime};

use anyhow::{bail, Context, Result};
use keainie_core::runlog::fill;
use keainie_core::runtime::{Staying, StillOpen};
use keainie_core::{winpath, RuntimeKind};

use crate::{procs, run_to_end, Words};

/// 说环境在哪的变量
const HOME: &str = "KEAINIE_BASE_HOME";
/// 设成 1：程序的输出接去记日志了，没有终端
pub(crate) const LOGGED: &str = "KEAINIE_BASE_LOGGED";

/// ADR 0133、0320：单独交出用户明写的「名=值」，底座不用拿名字去查 Mac 的环境。
/// 每项前面是十进制 UTF-8 字节数和冒号，值含换行、等号也照收。不经命令行，旧底座不认识也能照旧开。
const CONFIGURED: &str = "KEAINIE_BASE_ENV_V1";

pub(crate) fn configure(cmd: &mut Command, vars: &std::collections::BTreeMap<String, String>) -> Result<()> {
    let mut packed = String::new();
    for (name, value) in vars {
        // 微软 CreateProcessW 的环境块：等号分隔名字和值，零结尾。坏名字不能变成别的变量。
        if name.is_empty() || name.contains(['=', '\0']) || value.contains('\0') {
            return Err(std::io::Error::from(std::io::ErrorKind::InvalidInput).into());
        }
        if name != HOME && name != CONFIGURED {
            cmd.env(name, value);
        }
        if !name.to_ascii_uppercase().starts_with("KEAINIE_") {
            packed.push_str(&format!("{}:{name}={value}", name.len() + 1 + value.len()));
        }
    }
    if !packed.is_empty() {
        cmd.env(CONFIGURED, packed);
    }
    Ok(())
}

/// 底座管一个环境用的
pub(crate) struct Base<'a> {
    /// `keainie-base`。它借的 dll 在旁边的 `../lib/wine`，和 Wine 的摆法一样
    pub entry: &'a Path,
    pub words: &'a Words,
}

/// 底座开程序时第一个装的 ntdll.dll；别的 dll 它到同一个文件夹里找
pub(crate) fn ntdll(entry: &Path) -> Option<PathBuf> {
    Some(entry.parent()?.parent()?.join("lib/wine/x86_64-windows/ntdll.dll"))
}

/// 这个环境的 C 盘是哪一种运行时建的；还没建好、认不出来的是 None。两边的登记项放在不同的文件里，互相看不到，
/// 换过去等于装过的程序都没装过（ADR 0320），所以不能换
pub fn made_by(prefix: &Path) -> Option<RuntimeKind> {
    let has = |name: &str| prefix.join(name).is_file();
    if has("system.reg") {
        return Some(RuntimeKind::Wine);
    }
    has("runtime-registry.seed").then_some(RuntimeKind::Base)
}

/// `program` 不是 Windows 程序（快捷方式、批处理、文档）：交给 Windows 自带的 start.exe，和在 Windows 里双击一样。
/// 返回它的 Windows 路径。读不了的、找不到的当成程序，让底座去说为什么
fn document(prefix: &Path, program: &str) -> Option<String> {
    use std::io::Read as _;
    let path = Path::new(program);
    let mac = if path.is_absolute() { path.to_path_buf() } else { winpath::to_mac(prefix, program)? };
    let mut start = Vec::new();
    std::fs::File::open(&mac).ok()?.take(2).read_to_end(&mut start).ok()?;
    if start == b"MZ" {
        return None;
    }
    if path.is_absolute() {
        winpath::to_windows(prefix, path)
    } else {
        Some(program.to_string())
    }
}

impl Base<'_> {
    /// 底座自己的开关（`--list` 这些），或者开程序的命令的开头
    fn command(&self, prefix: &Path) -> Result<Command> {
        self.command_from(self.entry, prefix)
    }

    fn command_from(&self, executable: &Path, prefix: &Path) -> Result<Command> {
        let mut cmd = Command::new(executable);
        // 底座不认相对路径
        cmd.env(HOME, std::path::absolute(prefix)?).env_remove(CONFIGURED);
        Ok(cmd)
    }

    /// 从哪个可执行文件开：底座给有窗口的程序在环境里摆了壳（`dock-1`，见底座的 shells.rs），程序坞里才有它自己的名字和图标。
    /// 有就直接从壳里开，省得底座开起来再换过去（十几毫秒）；没有的从底座开，它自己会摆好。
    /// 壳用哪个运行时，整个环境写在一处（`dock-1/runtime`）：是别的，也从底座开，它会改过来
    fn executable(&self, prefix: &Path, program: &str) -> PathBuf {
        let shell = || {
            let mac = if Path::new(program).is_absolute() { program.into() } else { winpath::to_mac(prefix, program)? };
            let dock = prefix.join("dock-1");
            if std::fs::read_link(dock.join("runtime")).ok()? != self.entry.parent()? {
                return None;
            }
            let own = dock.join(shell_id(&mac.canonicalize().ok()?));
            // 里面只有一个链接，指着壳里的可执行文件，名字是哪一版。壳自己说的对不上的（摆到一半被杀了、缺了东西），底座会重摆
            let link = std::fs::read_dir(&own).ok()?.flatten().find(|e| e.file_type().is_ok_and(|t| t.is_symlink()))?;
            let shell = own.join(std::fs::read_link(link.path()).ok()?);
            let said = |name: &str| std::fs::read_link(shell.parent()?.parent()?.join("Resources").join(name)).ok();
            (shell.is_file() && said("version")?.as_os_str() == link.file_name() && said("home").is_some())
                .then_some(shell)
        };
        shell().unwrap_or_else(|| self.entry.to_path_buf())
    }

    /// 在环境里开 `program`（Mac 路径、Windows 路径，或者 `reg` 这样系统自带的名字）
    pub fn program(&self, prefix: &Path, program: &str, args: &[String]) -> Result<Command> {
        let ntdll = ntdll(self.entry).with_context(|| self.missing(self.entry))?;
        let document = document(prefix, program);
        let from = if document.is_some() { self.entry.to_path_buf() } else { self.executable(prefix, program) };
        let mut cmd = self.command_from(&from, prefix)?;
        cmd.arg("--ntdll-start").arg(ntdll);
        match document {
            // 等它结束、把它的退出码交回来
            Some(document) => cmd.args(["start", "/wait", &document]),
            None => cmd.arg(program),
        };
        cmd.args(args);
        Ok(cmd)
    }

    /// `cmd` 是从壳里开的，当场没开起来（没权限、只剩半截）：换成从底座自己开，它会把壳重新摆好。本来就从底座开的没有别的路
    pub fn without_shell(&self, cmd: &Command) -> Option<Command> {
        if cmd.get_program() == self.entry {
            return None;
        }
        let mut again = Command::new(self.entry);
        again.args(cmd.get_args());
        for (name, value) in cmd.get_envs() {
            match value {
                Some(value) => again.env(name, value),
                None => again.env_remove(name),
            };
        }
        if let Some(folder) = cmd.get_current_dir() {
            again.current_dir(folder);
        }
        Some(again)
    }

    pub fn missing(&self, file: &Path) -> String {
        fill(&self.words.file_missing, &[&file.display().to_string()])
    }

    /// 建好环境：C 盘、`dosdevices` 里的 `c:`（有这个文件夹，底座就只给它列着的盘，不露整个 Mac，ADR 0075），再开一次最小的程序，
    /// 登记项这些由它备好。已经建好的再来一次，什么也不丢
    pub fn make(&self, prefix: &Path, log_path: &Path) -> Result<()> {
        std::fs::create_dir_all(prefix.join("drive_c"))?;
        let drives = prefix.join("dosdevices");
        std::fs::create_dir_all(&drives)?;
        match std::os::unix::fs::symlink("../drive_c", drives.join("c:")) {
            Err(e) if e.kind() != std::io::ErrorKind::AlreadyExists => return Err(e.into()),
            _ => {}
        }
        let log = std::fs::File::create(log_path)
            .with_context(|| fill(&self.words.log_create_failed, &[&log_path.display().to_string()]))?;
        let mut first = self.program(prefix, "cmd", &["/c".into(), "exit".into()])?;
        first.current_dir(prefix.join("drive_c")).stdout(log.try_clone()?).stderr(log);
        run_to_end(&mut first, Duration::from_secs(300), self.words)
            .with_context(|| fill(&self.words.base_setup_failed, &[&log_path.display().to_string()]))
    }

    /// 刚装好、刚选用：先备一遍（底座的 `--prepare`）。登记项备一份随运行时放着，建环境时直接拿；底座自己的库也由 Rosetta 翻好。
    /// 不备也开得了，只是都要用户在头一回双击的时候等。机器忙、卡过一次就可能没备成，所以没成的自己再来一回，不叫用户去弄
    pub fn prepare(&self) -> Result<()> {
        self.prepare_once().or_else(|_| self.prepare_once())
    }

    fn prepare_once(&self) -> Result<()> {
        let ntdll = ntdll(self.entry).with_context(|| self.missing(self.entry))?;
        let run = || fill(&self.words.run_failed, &[&self.entry.display().to_string()]);
        let mut command = Command::new(self.entry);
        let out = command.arg("--prepare").arg(ntdll).stdin(Stdio::null()).output().with_context(run)?;
        if !out.status.success() {
            bail!("{}\n{}", run(), String::from_utf8_lossy(&out.stderr).trim());
        }
        Ok(())
    }

    /// 刚给 `programs` 建了图标：程序坞的壳先摆好、从里面跑一次（底座的 `--shell`）。系统头一回从一个地方跑可执行文件要多花
    /// 两百多毫秒，不先跑就是用户头一回点图标的时候等
    pub fn warm(&self, prefix: &Path, programs: &[PathBuf]) -> Result<()> {
        let run = || fill(&self.words.run_failed, &[&self.entry.display().to_string()]);
        let out =
            self.command(prefix)?.arg("--shell").args(programs).stdin(Stdio::null()).output().with_context(run)?;
        if !out.status.success() {
            bail!("{}\n{}", run(), String::from_utf8_lossy(&out.stderr).trim());
        }
        Ok(())
    }

    /// 环境换给这个底座了：留在程序坞里的图标点了用的是它，旧的运行时删了也开得了（底座的 `--adopt`）
    pub fn adopt(&self, prefix: &Path) -> Result<()> {
        match self.settled(prefix, &["--adopt"])? {
            true => Ok(()),
            false => bail!(fill(&self.words.run_failed, &[&self.entry.display().to_string()])),
        }
    }

    /// 等环境里的程序都结束，到点还有就报错
    pub fn wait(&self, prefix: &Path, limit: Duration) -> Result<()> {
        if !self.settled(prefix, &["--wait", &limit.as_secs_f64().to_string()])? {
            bail!(fill(&self.words.wait_timeout, &[&limit.as_secs().to_string()]));
        }
        Ok(())
    }

    /// 停掉环境里的程序：先请有窗口的走，它们问用户「存不存」的时候一直等。有不走的一个也不动，答 [`StillOpen`]。
    /// `force`：用户已经定了，30 秒还不走的强行结束。答应了走、正在存盘的，真 Windows 强制关机时等的也是这么久
    /// （微软文档「Application Shutdown Changes in Windows Vista」表 2）
    pub fn stop(&self, prefix: &Path, force: bool) -> Result<()> {
        // 底座等着的时候隔 10 秒说一句在等谁：用户对着「存不存」想多久都行，一句话也没有的是卡住了
        const QUIET: Duration = Duration::from_secs(60);
        let args = if force { &["--stop", "30"][..] } else { &["--stop"] };
        let mut command = self.command(prefix)?;
        match self.answer(heard(command.args(args), QUIET))? {
            Some((0, _)) => Ok(()),
            Some((2, said)) => Err(still_open(&said).into()),
            None if !force => Err(self.unheard(prefix).into()),
            _ => bail!(self.words.stop_wait_failed.clone()),
        }
    }

    /// 底座停不下来、又说不出是谁：还开着的都算不理人，由用户定要不要强行结束
    fn unheard(&self, prefix: &Path) -> StillOpen {
        let names =
            self.running(prefix).into_iter().filter_map(|(_, image)| Some(image.rsplit('\\').next()?.to_string()));
        let mut programs: Vec<String> = names.collect();
        programs.sort();
        programs.dedup();
        StillOpen { why: Staying::Silent, programs }
    }

    /// `--wait`、`--adopt`：做成了没有（环境空了没有）
    fn settled(&self, prefix: &Path, args: &[&str]) -> Result<bool> {
        let out = self.command(prefix)?.args(args).stdin(Stdio::null()).output();
        Ok(self.answer(out.map(Some))?.is_some_and(|(code, _)| code == 0))
    }

    /// 退出码（0 是空了，1 是还有，2 是有不走的）和它说的，`None` 是没听到答话（[`heard`]）。底座没能照做的（126 这些）是出错
    fn answer(&self, out: std::io::Result<Option<Output>>) -> Result<Option<(i32, String)>> {
        let run = || fill(&self.words.run_failed, &[&self.entry.display().to_string()]);
        let Some(out) = out.with_context(run)? else { return Ok(None) };
        match out.status.code() {
            Some(code @ 0..=2) => Ok(Some((code, String::from_utf8_lossy(&out.stdout).into_owned()))),
            _ => bail!("{}\n{}", run(), String::from_utf8_lossy(&out.stderr).trim()),
        }
    }

    /// 环境里现在开着的：Mac 的进程号和程序的 Windows 路径
    pub fn running(&self, prefix: &Path) -> Vec<(u32, String)> {
        let out = self.command(prefix).and_then(|mut c| Ok(c.arg("--list").stdin(Stdio::null()).output()?));
        out.map(|out| listed(&String::from_utf8_lossy(&out.stdout))).unwrap_or_default()
    }

    /// 等刚开的 `child` 在 [`Base::running`] 里露面，或者没开成已经走了。开门有几毫秒谁也看不见它：
    /// 趁这时候放开环境的锁，删环境的以为没有程序在跑。最多两秒，过了照旧
    pub fn shown(&self, prefix: &Path, child: &mut Child) {
        let until = Instant::now() + Duration::from_secs(2);
        while matches!(child.try_wait(), Ok(None)) && Instant::now() < until {
            if self.running(prefix).iter().any(|(mac, _)| *mac == child.id()) {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// 环境里 `since` 以后才开始的、和 `program` 同名的
    pub fn instances_since(&self, prefix: &Path, program: &str, since: SystemTime) -> Vec<u32> {
        let stem = procs::exe_stem(program);
        let same = self.running(prefix).into_iter().filter(|(_, image)| procs::exe_stem(image) == stem);
        same.map(|(pid, _)| pid).filter(|pid| procs::started_since(*pid, since)).collect()
    }
}

/// 用户点的图标把 `program`（Mac 上的路径）叫作 `name`：告诉底座，程序坞里也这么叫（底座的 shells.rs 的 `NAMES`）
pub fn call(prefix: &Path, program: &Path, name: &str) -> std::io::Result<()> {
    let names = prefix.join("dock-names");
    std::fs::create_dir_all(&names)?;
    let link = names.join(shell_id(&program.canonicalize()?));
    match std::fs::remove_file(&link) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => std::os::unix::fs::symlink(name, link),
    }
}

/// 底座给壳起的名字：程序在 Mac 上的路径的 FNV-1a（和底座的 shells.rs 一样）
fn shell_id(program: &Path) -> String {
    use std::os::unix::ffi::OsStrExt as _;
    let hash = program
        .as_os_str()
        .as_bytes()
        .iter()
        .fold(0xcbf2_9ce4_8422_2325_u64, |hash, &byte| (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3));
    format!("{hash:016x}")
}

/// 跑完 `command`，答它说的。这么久（`quiet`）一个字也没说、也没走完的，停掉它，答 `None`
fn heard(command: &mut Command, quiet: Duration) -> std::io::Result<Option<Output>> {
    use std::io::Read as _;
    let mut child = command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
    let (said, listens) = std::sync::mpsc::channel();
    let mut out = child.stdout.take();
    std::thread::spawn(move || {
        let mut some = [0; 4096];
        while let Some(count) = out.as_mut().and_then(|out| out.read(&mut some).ok()).filter(|count| *count > 0) {
            let _ = said.send(some[..count].to_vec());
        }
    });
    let mut err = child.stderr.take();
    let complains = std::thread::spawn(move || {
        let mut all = Vec::new();
        let _ = err.as_mut().map(|err| err.read_to_end(&mut all));
        all
    });
    let mut stdout = Vec::new();
    loop {
        match listens.recv_timeout(quiet) {
            Ok(some) => stdout.extend(some),
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                child.kill()?;
                child.wait()?;
                return Ok(None);
            }
        }
    }
    let status = child.wait()?;
    Ok(Some(Output { status, stdout, stderr: complains.join().unwrap_or_default() }))
}

/// `keainie-base --list` 的输出，一行一个：进程号、制表符、Windows 路径
fn listed(text: &str) -> Vec<(u32, String)> {
    text.lines()
        .filter_map(|line| {
            let (pid, image) = line.split_once('\t')?;
            Some((pid.parse().ok()?, image.to_string()))
        })
        .collect()
}

/// `--stop` 说的谁没走：一行一个 `refused`（用户说不）或 `silent`（不理人）、进程号、名字；`asking` 是半路上在等谁，不算。
/// 有一个用户说了不的，整件事就停
fn still_open(said: &str) -> StillOpen {
    let lines: Vec<Vec<&str>> = said.lines().map(|line| line.splitn(3, '\t').collect()).collect();
    let why = if lines.iter().any(|line| line[0] == "refused") { Staying::Refused } else { Staying::Silent };
    let of = if why == Staying::Refused { "refused" } else { "silent" };
    let names =
        lines.iter().filter(|line| line[0] == of).filter_map(|line| line.get(2).filter(|name| !name.is_empty()));
    let mut programs: Vec<String> = names.map(|name| name.to_string()).collect();
    programs.sort();
    programs.dedup();
    StillOpen { why, programs }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{find, pins, WineRuntime};
    use keainie_core::{EnvConfig, Features, GraphicsBackend, Home, LaunchRequest, Runtime, RuntimeInfo};
    use std::os::unix::fs::PermissionsExt;

    /// 假的 `keainie-base`：记下收到的参数（一行一个）和环境变量；`says` 文件是它要打印的，`code` 文件是退出码
    struct FakeBase {
        home: Home,
        rt: WineRuntime,
    }

    const FAKE: &str = r#"#!/bin/sh
cd "$(dirname "$0")"
[ -e slow ] && case $1 in
--list) echo >> looks; [ "$(wc -l < looks)" -lt 3 ] || printf '%s\tC:\\a.exe\n' "$(cat slow)"; exit ;;
*) echo $$ > slow; sleep 1 ;;
esac
[ "$1" = --list ] && [ ! -e says ] && exit
printf '%s\n' "$@" > args; env > env; pwd -P > where
[ -e says ] && cat says; [ -e errs ] && cat errs >&2
[ -e once ] && rm once && exit 1
exit "$(cat code 2>/dev/null || echo 0)"
"#;

    impl FakeBase {
        fn new(tag: &str) -> Self {
            let root = std::env::temp_dir().join(format!("keainie-base-{tag}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&root);
            std::fs::create_dir(&root).unwrap();
            let root = root.canonicalize().unwrap();
            let bin = root.join("rt/bin");
            std::fs::create_dir_all(&bin).unwrap();
            let entry = bin.join("keainie-base");
            std::fs::write(&entry, FAKE).unwrap();
            std::fs::set_permissions(&entry, std::fs::Permissions::from_mode(0o700)).unwrap();
            let info = RuntimeInfo {
                id: "own".into(),
                kind: RuntimeKind::Base,
                version: "1".into(),
                entry,
                archs: vec![],
                needs_rosetta: false,
                source: "test".into(),
                features: Features::default(),
            };
            let rt = WineRuntime { info, shader_cache_old: None, app_folders: vec![], words: Words::default() };
            Self { home: Home::at(root), rt }
        }

        fn bin(&self, name: &str) -> PathBuf {
            self.home.root().join("rt/bin").join(name)
        }
        fn read(&self, name: &str) -> String {
            std::fs::read_to_string(self.bin(name)).unwrap_or_default()
        }
        fn args(&self) -> Vec<String> {
            self.read("args").lines().map(str::to_string).collect()
        }
        /// 从头开始记
        fn forget(&self) {
            for name in ["args", "env"] {
                let _ = std::fs::remove_file(self.bin(name));
            }
        }
        fn prefix(&self) -> PathBuf {
            EnvConfig::prefix_dir(&self.home.env_dir("game").unwrap())
        }
        fn ntdll(&self) -> String {
            self.home.root().join("rt/lib/wine/x86_64-windows/ntdll.dll").display().to_string()
        }
        fn made(&self) -> EnvConfig {
            let mut cfg = EnvConfig::new("game", "own").unwrap();
            self.rt.init_env(&self.home, &mut cfg).unwrap();
            cfg
        }
        /// 像双击那样开一个程序（它在的文件夹是用户给的），等它结束，返回底座收到的参数里程序那一段
        fn launch(&self, cfg: &EnvConfig, program: &str, args: &[&str]) -> Vec<String> {
            let args = args.iter().map(|a| a.to_string()).collect();
            let share = Path::new(program).parent().filter(|folder| folder.is_absolute());
            let share = share.map(Path::to_path_buf).into_iter().collect();
            let req = LaunchRequest { program: program.into(), args, share, ..Default::default() };
            self.rt.launch(&self.home, cfg, &req).unwrap().wait().unwrap();
            let all = self.args();
            assert_eq!(all[..2], ["--ntdll-start".to_string(), self.ntdll()]);
            all[2..].to_vec()
        }
    }

    impl Drop for FakeBase {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(self.home.root());
        }
    }

    /// 建环境：C 盘和 `c:` 摆好，没有 `z:`（不露整个 Mac），只开一次最小的程序，不设 Wine 的变量。再建一次不丢东西
    #[test]
    fn making_an_environment_gives_it_only_its_own_drive() {
        let base = FakeBase::new("make");
        let cfg = base.made();
        assert_eq!(base.args(), ["--ntdll-start", &base.ntdll(), "cmd", "/c", "exit"]);
        let env = base.read("env");
        assert!(env.lines().any(|l| l == format!("KEAINIE_BASE_HOME={}", base.prefix().display())), "{env}");
        assert!(!env.lines().any(|l| l.starts_with("WINEPREFIX=") || l.starts_with("WINEMSYNC=")), "{env}");
        let drives = || -> Vec<_> {
            let all = std::fs::read_dir(base.prefix().join("dosdevices")).unwrap();
            all.map(|e| e.unwrap()).map(|e| (e.file_name(), std::fs::read_link(e.path()).unwrap())).collect()
        };
        assert_eq!(drives(), [("c:".into(), PathBuf::from("../drive_c"))]);
        std::fs::write(base.prefix().join("drive_c/save.txt"), "x").unwrap();
        base.made();
        assert_eq!(drives().len(), 1);
        assert!(base.prefix().join("drive_c/save.txt").is_file());
        // 没有要补的设置、没有要留的服务端：什么都不跑
        base.forget();
        let mut cfg = cfg;
        assert!(!base.rt.upgrade_env(&base.home, &mut cfg).unwrap());
        assert!(!base.rt.keep_session(&base.home, &cfg).unwrap());
        assert_eq!(base.read("args"), "");
        // 建不成：说日志在哪，底座说的话在日志里
        std::fs::write(base.bin("code"), "126").unwrap();
        std::fs::write(base.bin("errs"), "没能运行：某某").unwrap();
        let e = format!("{:#}", base.rt.init_env(&base.home, &mut cfg).unwrap_err());
        assert!(e.contains("game-init.log") && e.contains("126"), "{e}");
        assert!(std::fs::read_to_string(base.home.logs().join("game-init.log")).unwrap().contains("某某"));
    }

    /// 环境外的程序先配盘符，参数里的 Mac 路径换成那个盘上的；快捷方式、批处理交给 start.exe；系统自带的名字照原样
    #[test]
    fn programs_and_documents_are_opened_like_a_double_click() {
        let base = FakeBase::new("open");
        let mut cfg = base.made();
        let outside = base.home.root().join("下载");
        std::fs::create_dir(&outside).unwrap();
        let put = |path: PathBuf, bytes: &[u8]| {
            std::fs::write(&path, bytes).unwrap();
            path.display().to_string()
        };
        let setup = put(outside.join("a b.exe"), b"MZ\x90\0");
        assert_eq!(base.launch(&cfg, &setup, &["/S", "两个 字"]), [setup.as_str(), "/S", "两个 字"]);
        assert_eq!(std::fs::read_link(base.prefix().join("dosdevices/y:")).unwrap(), outside);
        let batch = put(outside.join("a.bat"), b"@echo off\r\n");
        assert_eq!(base.launch(&cfg, &batch, &["1"]), ["start", "/wait", r"Y:\a.bat", "1"]);
        put(base.prefix().join("drive_c/G.lnk"), b"L\0\0\0");
        assert_eq!(base.launch(&cfg, r"C:\G.lnk", &[]), ["start", "/wait", r"C:\G.lnk"]);
        put(base.prefix().join("drive_c/G.exe"), b"MZ");
        assert_eq!(base.launch(&cfg, r"C:\G.exe", &[]), [r"C:\G.exe"]);
        // 底座给它摆了壳的，从壳里开；那个壳是别的运行时摆的，照旧从底座开
        let program = base.prefix().join("drive_c/G.exe").canonicalize().unwrap();
        assert_eq!(shell_id(Path::new("/a")), "07d66707b49cd92d", "底座的 shells.rs 有一样的一条");
        let own = base.prefix().join("dock-1").join(shell_id(&program));
        let contents = own.join("G.app/Contents");
        std::fs::create_dir_all(contents.join("MacOS")).unwrap();
        std::fs::copy(base.bin("keainie-base"), contents.join("MacOS/G")).unwrap();
        std::os::unix::fs::symlink("G.app/Contents/MacOS/G", own.join("0123")).unwrap();
        std::fs::create_dir(contents.join("Resources")).unwrap();
        let version = contents.join("Resources/version");
        std::os::unix::fs::symlink(base.prefix(), contents.join("Resources/home")).unwrap();
        std::os::unix::fs::symlink("0123", &version).unwrap();
        let runtime = base.prefix().join("dock-1/runtime");
        std::os::unix::fs::symlink("/elsewhere/bin", &runtime).unwrap();
        base.forget();
        assert_eq!(base.launch(&cfg, r"C:\G.exe", &[]), [r"C:\G.exe"]);
        std::fs::remove_file(&runtime).unwrap();
        std::os::unix::fs::symlink(base.bin(""), &runtime).unwrap();
        base.forget();
        let req = LaunchRequest { program: r"C:\G.exe".into(), ..Default::default() };
        base.rt.launch(&base.home, &cfg, &req).unwrap().wait().unwrap();
        assert!(base.args().is_empty(), "从壳里开的");
        assert!(std::fs::read_to_string(contents.join("MacOS/args")).unwrap().ends_with("C:\\G.exe\n"));
        // 壳说自己是别的版本的（换到一半被杀了）：从底座开，它会重摆
        std::fs::remove_file(&version).unwrap();
        std::os::unix::fs::symlink("4567", &version).unwrap();
        base.forget();
        assert_eq!(base.launch(&cfg, r"C:\G.exe", &[]), [r"C:\G.exe"]);
        std::fs::remove_file(&version).unwrap();
        std::os::unix::fs::symlink("0123", &version).unwrap();
        // 壳坏了，当场开不起来的：从底座开，参数、环境都一样
        let shell = contents.join("MacOS/G");
        let log = base.home.logs().join("broken.log");
        let req = || LaunchRequest {
            program: r"C:\G.exe".into(),
            args: vec!["存档 1".into()],
            cwd: Some(base.home.root().into()),
            log: Some(log.clone()),
            ..Default::default()
        };
        for mode in [0o000, 0o400] {
            std::fs::set_permissions(&shell, std::fs::Permissions::from_mode(mode)).unwrap();
            base.forget();
            base.rt.launch(&base.home, &cfg, &req()).unwrap().wait().unwrap();
            assert_eq!(base.args()[2..], [r"C:\G.exe", "存档 1"], "{mode:o}");
            assert!(base.read("env").contains(&format!("{HOME}={}", base.prefix().display())));
            assert_eq!(base.read("where").trim(), base.bin("").to_str().unwrap().trim_end_matches('/'));
            assert!(log.is_file());
        }
        // 底座自己也开不起来：说的是真正开的那个
        std::fs::set_permissions(base.bin("keainie-base"), std::fs::Permissions::from_mode(0o600)).unwrap();
        let error = base.rt.launch(&base.home, &cfg, &req()).unwrap_err().to_string();
        assert!(error.contains(base.bin("keainie-base").to_str().unwrap()), "{error}");
        std::fs::set_permissions(base.bin("keainie-base"), std::fs::Permissions::from_mode(0o700)).unwrap();
        std::fs::remove_dir_all(own).unwrap();
        // 图标叫什么，记在底座看的那个地方；改了名的换成新的
        for name in ["游戏", "Game"] {
            call(&base.prefix(), &base.prefix().join("drive_c/G.exe"), name).unwrap();
            let link = base.prefix().join("dock-names").join(shell_id(&program));
            assert_eq!(std::fs::read_link(link).unwrap(), Path::new(name));
        }
        // 建了图标：先备好
        let program = base.prefix().join("drive_c/G.exe");
        base.rt.warm(&base.prefix(), std::slice::from_ref(&program)).unwrap();
        assert_eq!(base.args(), ["--shell", program.to_str().unwrap()]);
        // 环境换了运行时：告诉新的那个
        base.rt.adopt(&base.home, &cfg).unwrap();
        assert_eq!(base.args(), ["--adopt"]);
        // 找不到的也交给底座：它知道怎么说
        for name in ["reg", r"C:\none.exe", r"Q:\none.lnk"] {
            assert_eq!(base.launch(&cfg, name, &["import"]), [name, "import"]);
        }
        // Chromium 的程序不加开关：底座画得了它们的窗口
        std::fs::write(base.prefix().join("drive_c/libcef.dll"), b"MZ").unwrap();
        assert_eq!(base.launch(&cfg, r"C:\G.exe", &[]), [r"C:\G.exe"]);
        // 给环境设的变量底座收得到，但改不了环境在哪
        cfg.env = [("KEAINIE_BASE_LANG", "ja-JP"), (HOME, "/tmp/other")].map(|(k, v)| (k.into(), v.into())).into();
        base.launch(&cfg, "cmd", &[]);
        let env = base.read("env");
        assert!(env.contains("KEAINIE_BASE_LANG=ja-JP") && !env.contains("/tmp/other"), "{env}");
    }

    #[test]
    fn only_explicit_program_settings_travel_with_the_command() -> Result<()> {
        let base = Base { entry: Path::new("/base"), words: &Words::default() };
        let mut cmd = base.command_from(Path::new("/shell"), Path::new("/game"))?;
        let vars =
            [(HOME, "/other"), (CONFIGURED, "3:A=B"), ("KEAINIE_BASE_LANG", "ja-JP"), ("Mode", "中文=\n"), ("V", "")];
        let vars = vars.map(|(k, v)| (k.to_owned(), v.to_owned())).into();
        configure(&mut cmd, &vars)?;
        let again = base.without_shell(&cmd).unwrap();
        for cmd in [&cmd, &again] {
            let get = |key: &str| cmd.get_envs().find(|(name, _)| *name == key).map(|(_, v)| v);
            assert_eq!(get(HOME), Some(Some("/game".as_ref())));
            assert_eq!(get(CONFIGURED), Some(Some("13:Mode=中文=\n2:V=".as_ref())));
            assert_eq!(get("KEAINIE_BASE_LANG"), Some(Some("ja-JP".as_ref())));
            assert_eq!(cmd.get_args().count(), 0);
        }
        let mut plain = base.command(Path::new("/game"))?;
        configure(&mut plain, &Default::default())?;
        assert!(plain.get_envs().any(|(name, v)| name == CONFIGURED && v.is_none()));
        for key in ["", "Bad=key", "A\0B"] {
            assert!(configure(&mut plain, &[(key.into(), "v".into())].into()).is_err());
        }
        Ok(())
    }

    /// ADR 0320，配套底座跑 base/tests/configured.c。只用测试家和自己编的题，见研究 configured。
    #[test]
    #[ignore = "要有配套底座和两种位数的题"]
    fn configured_variables_reach_the_program() -> Result<()> {
        let work = PathBuf::from(std::env::var_os("KN_CONFIGURED_TEST").context("KN_CONFIGURED_TEST")?);
        let mut base = FakeBase::new("configured");
        base.rt.info.entry = work.join("bin/keainie-base");
        let mut cfg = base.made();
        std::fs::create_dir(base.prefix().join("drive_c/custom"))?;
        let family = std::env::var_os("KN_CONFIGURED_FAMILY").map(|_| "family");
        for bits in [64, 32] {
            let name = format!("configured{bits}.exe");
            std::fs::copy(work.join(&name), base.prefix().join("drive_c").join(&name))?;
            for mode in ["on", "off"].into_iter().chain(family) {
                cfg.env.clear();
                if mode != "off" {
                    for (name, value) in [
                        ("KEAINIE_BASE_LANG", "ja-JP"),
                        ("KNCHOICE", "old"),
                        ("KnChoice", "中文=\n%TEMP%"),
                        ("KnEmpty", ""),
                        ("Temp", r"C:\custom"),
                    ] {
                        cfg.env.insert(name.into(), value.into());
                    }
                }
                let req =
                    LaunchRequest { program: format!(r"C:\{name}"), args: vec![mode.into()], ..Default::default() };
                let status = base.rt.launch(&base.home, &cfg, &req)?.wait()?;
                assert!(status.success(), "{bits} {mode} {status}");
            }
        }
        Ok(())
    }

    /// 开了的程序要看得见了才算开好：环境的锁这以后才放，不然停环境的、删环境的看不到它
    #[test]
    fn a_launched_program_is_visible_before_anyone_else_gets_the_environment() {
        let base = FakeBase::new("shown");
        let cfg = base.made();
        std::fs::write(base.bin("slow"), "0").unwrap();
        let req = LaunchRequest { program: "cmd".into(), ..Default::default() };
        let mut child = base.rt.launch(&base.home, &cfg, &req).unwrap();
        assert!(child.try_wait().unwrap().is_none(), "不等它跑完");
        assert_eq!(base.read("looks").lines().count(), 3, "头三回看，第三回才有它");
        child.wait().unwrap();
    }

    /// 日志开头只写和底座有关的，没有 WINEDEBUG 那一行；程序说的话接在后面
    #[test]
    fn the_run_log_says_nothing_about_wine() {
        let base = FakeBase::new("log");
        let cfg = base.made();
        std::fs::write(base.bin("says"), "程序的话\n").unwrap();
        let log = base.home.logs().join("game-1.log");
        let req = LaunchRequest { program: "cmd".into(), log: Some(log.clone()), ..Default::default() };
        base.rt.launch(&base.home, &cfg, &req).unwrap().wait().unwrap();
        let text = std::fs::read_to_string(log).unwrap();
        assert!(text.contains("设置：运行时 own，环境 game\n") && text.ends_with("程序的话\n"), "{text}");
        assert!(!text.contains("WINEDEBUG") && !text.contains("DPI"), "{text}");
    }

    /// 图形后端是换 Wine 的 dll 用的：auto 以外的说清楚，不悄悄不理
    #[test]
    fn only_the_automatic_graphics_backend_is_accepted() {
        let base = FakeBase::new("graphics");
        let mut cfg = base.made();
        assert_eq!(base.rt.resolve_graphics(&base.home, &cfg).unwrap(), GraphicsBackend::Auto);
        cfg.graphics = GraphicsBackend::Dxmt;
        let e = base.rt.resolve_graphics(&base.home, &cfg).unwrap_err().to_string();
        assert!(e.contains("own") && e.contains("dxmt") && e.contains("--graphics auto"), "{e}");
        base.forget();
        let req = LaunchRequest { program: "cmd".into(), ..Default::default() };
        assert!(base.rt.launch(&base.home, &cfg, &req).is_err());
        assert_eq!(base.read("args"), "");
    }

    /// 停、等交给底座：退出码 0 是空了，1 是到点还有，别的是没做成（把它说的话带上）
    #[test]
    fn stopping_and_waiting_tell_still_running_from_failed() {
        let base = FakeBase::new("stop");
        let cfg = base.made();
        let wait = || base.rt.wait_idle(&base.home, &cfg, Duration::from_secs(15));
        wait().unwrap();
        assert_eq!(base.args(), ["--wait", "15"]);
        let stop = |force| base.rt.stop_env(&base.home, &cfg, force);
        stop(false).unwrap();
        assert_eq!(base.args(), ["--stop"]);
        // 用户定了强行结束的才说几秒
        stop(true).unwrap();
        assert_eq!(base.args(), ["--stop", "30"]);
        // 有不走的：说得出是谁、为什么。有一个用户说了不的，先说它
        std::fs::write(base.bin("code"), "2").unwrap();
        let stays = |said: &str| {
            std::fs::write(base.bin("says"), said).unwrap();
            let open = stop(false).unwrap_err().downcast::<StillOpen>().unwrap();
            (open.why, open.programs.join("、"))
        };
        assert_eq!(stays("silent\t7\t记事本\nsilent\t8\t\nsilent\t9\t记事本\n"), (Staying::Silent, "记事本".into()));
        assert_eq!(stays("asking\t8\tb.exe\nsilent\t7\ta.exe\n"), (Staying::Silent, "a.exe".into()));
        assert_eq!(stays("silent\t7\ta.exe\nrefused\t8\t记 事\t本\n"), (Staying::Refused, "记 事\t本".into()));
        std::fs::remove_file(base.bin("says")).unwrap();
        std::fs::write(base.bin("code"), "1").unwrap();
        assert_eq!(wait().unwrap_err().to_string(), "等了 15 秒还没结束");
        assert_eq!(stop(false).unwrap_err().to_string(), base.rt.words.stop_wait_failed);
        std::fs::write(base.bin("code"), "126").unwrap();
        std::fs::write(base.bin("errs"), "没能运行：某某").unwrap();
        for e in [wait().unwrap_err(), stop(false).unwrap_err()] {
            assert!(e.to_string().contains("某某"), "{e}");
        }
        // 还没建好的环境：没有要停的，也不替它建
        std::fs::remove_dir_all(base.prefix()).unwrap();
        stop(false).unwrap();
        wait().unwrap();
        assert!(!base.prefix().exists());
    }

    /// 隔一会儿说一句的等到底，一个字也没说的不等
    #[test]
    fn a_silent_answer_is_not_waited_for() {
        let of = |script: &str| {
            let quiet = Duration::from_millis(600);
            heard(Command::new("/bin/sh").args(["-c", script]), quiet).unwrap().map(|out| {
                let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
                (out.status.code(), text(&out.stdout), text(&out.stderr))
            })
        };
        let talks = "for i in 1 2 3 4 5; do echo $i; sleep 0.2; done; echo bad >&2; exit 2";
        assert_eq!(of(talks), Some((Some(2), "1\n2\n3\n4\n5\n".into(), "bad\n".into())));
        let began = Instant::now();
        assert_eq!(of("echo 1; exec sleep 30"), None);
        assert!(began.elapsed() < Duration::from_secs(10));
    }

    /// 选用的时候先备一遍；没备成的自己再来一回，还不成才说为什么
    #[test]
    fn a_chosen_runtime_is_made_ready() {
        let base = FakeBase::new("prepare");
        base.rt.prepare().unwrap();
        assert_eq!(base.args(), ["--prepare", &base.ntdll()]);
        std::fs::write(base.bin("once"), "").unwrap();
        base.rt.prepare().unwrap();
        assert!(!base.bin("once").exists());
        std::fs::write(base.bin("code"), "1").unwrap();
        std::fs::write(base.bin("errs"), "盘满了").unwrap();
        assert!(base.rt.prepare().unwrap_err().to_string().contains("盘满了"));
    }

    /// 接手的进程：底座列出来的里面同名的、这次启动以后才开始的
    #[test]
    fn a_replacement_is_a_newer_process_with_the_same_name() {
        let base = FakeBase::new("list");
        base.made();
        let me = std::process::id();
        std::fs::write(base.bin("says"), format!("{me}\tC:\\新 夹\\Game.EXE\n坏的一行\n1\tC:\\other.exe\n")).unwrap();
        let since = |program: &str, t| base.rt.instances_since(&base.prefix(), program, t);
        assert_eq!(since(r"D:\x\game.exe", SystemTime::UNIX_EPOCH), [me]);
        assert_eq!(base.args(), ["--list"]);
        assert!(since("game", SystemTime::now() + Duration::from_secs(60)).is_empty());
        assert!(since("gam", SystemTime::UNIX_EPOCH).is_empty());
        // 没有服务端要看
        assert!(base.rt.guard_server(&base.prefix(), me, Default::default()).is_none());
    }

    #[test]
    fn the_drive_tells_which_kind_made_it() {
        let base = FakeBase::new("kind");
        let prefix = base.prefix();
        std::fs::create_dir_all(&prefix).unwrap();
        assert_eq!(made_by(&prefix), None);
        std::fs::write(prefix.join("runtime-registry.seed"), "").unwrap();
        assert_eq!(made_by(&prefix), Some(RuntimeKind::Base));
        std::fs::remove_file(prefix.join("runtime-registry.seed")).unwrap();
        std::fs::write(prefix.join("system.reg"), "").unwrap();
        assert_eq!(made_by(&prefix), Some(RuntimeKind::Wine));
    }

    /// 装在 `runtimes` 里的：照说明文件的种类认；没指定用哪个时，不因为排在前面就替掉 Wine
    #[test]
    fn an_installed_base_is_used_only_when_asked_for() {
        let base = FakeBase::new("find");
        let home = &base.home;
        let put = |dir: &str, id: &str, kind: &str| {
            let d = home.runtimes().join(dir);
            std::fs::create_dir_all(d.join("bin")).unwrap();
            let manifest = serde_json::json!({ "id": id, "kind": kind, "version": "v5",
                "source": "https://example.invalid/", "sha256": "0", "entry": "bin/it" });
            std::fs::write(d.join(keainie_core::runtime::MANIFEST_FILE), manifest.to_string()).unwrap();
            // 只有 Mach-O 头、arm64 的假程序
            let mut head = 0xfeed_facfu32.to_le_bytes().to_vec();
            head.extend(0x0100_000cu32.to_le_bytes());
            head.extend([0u8; 24]);
            std::fs::write(d.join("bin/it"), head).unwrap();
        };
        put("a", "own", "base");
        put("b", "wine", "wine");
        put("c", "machine", "vm");
        // 少了借的 dll：说少了哪个
        let (rt, problems) = find(home, false, Some("own"), false);
        assert!(rt.is_none());
        assert!(problems.iter().any(|p| p.contains("找不到运行时的文件") && p.contains("ntdll.dll")), "{problems:?}");
        let dlls = home.runtimes().join("a/lib/wine/x86_64-windows");
        std::fs::create_dir_all(&dlls).unwrap();
        std::fs::write(dlls.join("ntdll.dll"), b"MZ").unwrap();
        let own = find(home, false, Some("own"), true).0.unwrap();
        assert_eq!((own.info().kind, own.info().version.as_str()), (RuntimeKind::Base, "v5"));
        assert_eq!(own.info().features, Features::default());
        assert!(find(home, false, Some("machine"), false).0.is_none());
        if std::env::var_os("KEAINIE_WINE").is_none() {
            let id = || find(home, false, None, false).0.map(|r| r.info().id.clone());
            assert_eq!(id().as_deref(), Some("wine"));
            put("d", pins::DEFAULT, "wine");
            assert_eq!(id().as_deref(), Some(pins::DEFAULT));
            for gone in ["b", "d"] {
                std::fs::remove_dir_all(home.runtimes().join(gone)).unwrap();
            }
            assert_eq!(id().as_deref(), Some("own"));
        }
    }
}
