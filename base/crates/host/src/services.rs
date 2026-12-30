// SPDX-License-Identifier: LGPL-2.1-or-later
//! 服务管理器（文档「Service Control Manager」）按需开，和「后台的进程」什么时候收场。
//!
//! 真 Windows 开机时就有一个服务管理器，程序经 RPC 问它，走命名管道 `\PIPE\svcctl`（[MS-SCMR] 2.1）。底座没有开机这一步：
//! 头一个去开这条管道的进程，发现没有人建过，就在旁边开一个（借来的 services.exe），等它把管道建好再接着开。
//! 不碰服务的程序什么都不多做，冷启动不变。它不是谁的子进程：不进作业，不接谁的标准输入输出，自己一个 Mac 进程组。
//! 它说的话（没做的调用这些）写在底座文件夹的 `services.err`，每次开都重写。
//!
//! 装着的自动启动的服务，也是这时候才跟着开（真 Windows 是开机时）。
//!
//! 收场：真 Windows 关机时才停服务；底座是平常的程序都走了就停，不然最后一个窗口关了还留着一串 Mac 进程。服务管理器和服务自己
//! 用 `NtSetInformationProcess` 第 1000 类（Wine 自己的号，include/winternl.h 的 ProcessWineMakeProcessSystem，只当接口线索）说
//! 「我是后台的」，拿到一个事件，平常的程序一个都没有了它就触发。谁还在看共用的表里的一把锁（[`crate::shared::Shared::count_me_in`]）：
//! 平常的进程都共享锁着它，进程没了 Mac 自己放；等的人要独占，拿到了就是都走了。不看进程号，也不用隔一会儿看一次。

use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// 服务管理器的管道（`\Device\NamedPipe\` 后面的名字）
const PIPE: &str = "svcctl";
/// 多久没建好管道就不等了。机器忙时开一个进程要好几秒
const READY_WITHIN: Duration = Duration::from_secs(60);
/// 平常的程序都走了以后再等一会儿：安装程序退了、装好的程序马上开，不用停了又开
const LINGER: Duration = Duration::from_secs(2);

/// 开它的命令行参数：`keainie-base --services <ntdll.dll>`
pub(crate) const FLAG: &str = "--services";

/// 名字和大小写无关（`\\.\pipe\SVCCTL` 也是它）
pub(crate) fn is_its_pipe(name: &[u16]) -> bool {
    name.len() == PIPE.len() && name.iter().zip(PIPE.bytes()).all(|(&unit, byte)| (unit | 0x20) == u16::from(byte))
}

/// 服务管理器的程序：运行时里和 ntdll.dll 放在一起的，程序看到的是 `C:\windows\system32\services.exe`
pub(crate) fn program(ntdll: &Path) -> PathBuf {
    ntdll.with_file_name("services.exe")
}

/// 没有服务管理器就开一个。`there` 答管道有没有。开好了、已经有了答 true；开不了（运行时里没有它、它自己退了、
/// 太久没好）答 false，说一声
pub(crate) fn wake(folder: &Path, ntdll: &Path, there: &dyn Fn() -> bool) -> bool {
    wake_with(folder, there, &|log| {
        let program = program(ntdll);
        if !program.is_file() {
            return Err(io::Error::new(io::ErrorKind::NotFound, program.display().to_string()));
        }
        use std::os::unix::process::CommandExt;
        let mut command = Command::new(crate::shells::original()?);
        command.arg(FLAG).arg(ntdll).process_group(0).env_remove(crate::configured::CONFIGURED);
        // 键鼠脚本、截图台子是给开着窗口的程序的
        for name in ["KEAINIE_BASE_STAGE", "KEAINIE_BASE_FAKE_INPUT", "KEAINIE_BASE_FAKE_INPUT_CHILD"] {
            command.env_remove(name);
        }
        command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(log);
        crate::child::spawn(command, Vec::new())
    })
}

/// [`wake`]，怎么开交给 `open`（测试换成别的）
fn wake_with(
    folder: &Path,
    there: &dyn Fn() -> bool,
    open: &dyn Fn(std::fs::File) -> io::Result<std::process::Child>,
) -> bool {
    let start = || -> io::Result<bool> {
        // 几个进程同时要：一个去开，别的在这里等它开好。锁跟着打开的文件走，开的那个没了 Mac 自己放
        let gate =
            std::fs::File::options().create(true).truncate(false).write(true).open(folder.join("services.lock"))?;
        gate.lock()?;
        if there() {
            return Ok(true);
        }
        let mut manager = open(std::fs::File::create(folder.join("services.err"))?)?;
        let since = Instant::now();
        let ready = loop {
            if there() {
                break true;
            }
            if manager.try_wait()?.is_some() || since.elapsed() > READY_WITHIN {
                break false;
            }
            std::thread::sleep(Duration::from_millis(2));
        };
        // 它比这个进程先结束的话有人收（不收的话进程号一直占着，看着像还在）
        std::thread::Builder::new().name("keainie-services".into()).spawn(move || manager.wait())?;
        Ok(ready)
    };
    match start() {
        Ok(true) => true,
        Ok(false) => {
            diagnostic!("底座：服务管理器没开起来，它说的话在 {}", folder.join("services.err").display());
            false
        }
        Err(error) => {
            diagnostic!("底座：开不了服务管理器：{error}");
            false
        }
    }
}

/// 这个进程算后台的了。平常的程序都走了（再等一会儿也没有新的）就叫 `alone`，只叫一次
pub(crate) fn step_back(
    shared: &'static crate::shared::Shared,
    alone: impl FnOnce() + Send + 'static,
) -> io::Result<()> {
    shared.count_me_out();
    let wait = move || {
        while !left_alone(shared, LINGER) {}
        alone();
    };
    std::thread::Builder::new().name("keainie-alone".into()).spawn(wait).map(drop)
}

/// 等到平常的程序都走了，再过 `linger` 看还是不是。不是（又来了新的，或者锁不了）答 false，每回至少隔 `linger`
fn left_alone(shared: &crate::shared::Shared, linger: Duration) -> bool {
    let alone = shared.wait_until_alone();
    std::thread::sleep(linger);
    alone && shared.is_alone()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

    /// 测试自己的文件夹，用完就删
    struct Folder(PathBuf);
    impl Folder {
        fn new(name: &str) -> Folder {
            let path = std::env::temp_dir().join(format!("keainie-services-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).unwrap();
            Folder(path)
        }
    }
    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().collect()
    }

    #[test]
    fn only_the_service_control_pipe_counts() {
        assert!(is_its_pipe(&wide("svcctl")) && is_its_pipe(&wide("SvcCtl")));
        for other in ["", "svcct", "svcctl2", "lsarpc", "net\\svcctl", "svcct\u{14c}"] {
            assert!(!is_its_pipe(&wide(other)), "{other}");
        }
    }

    /// 几个一起要，只开一个，都等到它好了才走
    #[test]
    fn many_at_once_open_one() {
        let folder = Folder::new("many");
        let (opened, ready) = (AtomicU32::new(0), AtomicBool::new(false));
        std::thread::scope(|scope| {
            for _ in 0..8 {
                scope.spawn(|| {
                    let open = |_log| {
                        opened.fetch_add(1, Ordering::SeqCst);
                        scope.spawn(|| {
                            std::thread::sleep(Duration::from_millis(30));
                            ready.store(true, Ordering::SeqCst);
                        });
                        Command::new("/bin/sleep").arg("1").spawn()
                    };
                    assert!(wake_with(&folder.0, &|| ready.load(Ordering::SeqCst), &open));
                    assert!(ready.load(Ordering::SeqCst));
                });
            }
        });
        assert_eq!(opened.load(Ordering::SeqCst), 1);
    }

    /// 开了就退的、开不了的：马上答没有，不等满一分钟；下一回再试
    #[test]
    fn one_that_dies_is_not_waited_for() {
        let folder = Folder::new("dies");
        let since = Instant::now();
        for _ in 0..2 {
            assert!(!wake_with(&folder.0, &|| false, &|_| Command::new("/usr/bin/false").spawn()));
            assert!(!wake_with(&folder.0, &|| false, &|_| Err(io::ErrorKind::NotFound.into())));
        }
        assert!(since.elapsed() < Duration::from_secs(20));
    }

    /// 平常的进程都走了才算没有人；两个后台的互相不碍事；后来又来的也算
    #[test]
    fn the_last_ordinary_process_to_leave_ends_the_wait() {
        let folder = Folder::new("last");
        let open = || crate::shared::Shared::open(&folder.0.join("table")).unwrap();
        let (one, two, back, other) = (open(), open(), open(), open());
        for process in [&one, &two, &back, &other] {
            process.count_me_in();
        }
        back.count_me_out();
        other.count_me_out();
        assert!(!back.is_alone());
        let done = AtomicU32::new(0);
        std::thread::scope(|scope| {
            for waiting in [&back, &other] {
                scope.spawn(|| {
                    assert!(waiting.wait_until_alone());
                    done.fetch_add(1, Ordering::SeqCst);
                });
            }
            std::thread::sleep(Duration::from_millis(30));
            drop(one);
            std::thread::sleep(Duration::from_millis(30));
            assert_eq!(done.load(Ordering::SeqCst), 0, "还有一个在");
            drop(two);
        });
        assert_eq!(done.load(Ordering::SeqCst), 2);
        assert!(back.is_alone() && other.is_alone());
        // 再等的那一会儿里又来了一个：不算走光；它走了才算
        let late = open();
        std::thread::scope(|scope| {
            let waiting = scope.spawn(|| left_alone(&back, Duration::from_millis(300)));
            std::thread::sleep(Duration::from_millis(50));
            late.count_me_in();
            assert!(!back.is_alone());
            assert!(!waiting.join().unwrap(), "来了新的");
        });
        drop(late);
        assert!(left_alone(&back, Duration::from_millis(5)));
    }
}
