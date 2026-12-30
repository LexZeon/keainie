// SPDX-License-Identifier: LGPL-2.1-or-later
//! `keainie-base` 这个命令做的事（ADR 0246）：`keainie-base [--ntdll-start] <ntdll.dll> <程序.exe> [参数…]`。
//! 程序可以写 Mac 的路径、这个环境里的 Windows 路径（`C:\…`），或者系统自带的名字（`cmd`，[`crate::run::Places::program`]）。
//!
//! 可执行文件（src/main.rs）只占住低地址、打开 `libbase_host.dylib`、叫 [`keainie_base_main`]。底座的代码都在 dylib 里：
//! 可执行文件里有占住前面 8 GB 的空段，Rosetta 不预先翻译它，里面的代码每走到一段新的都要现翻；dylib 是预先翻译的。

use crate::texts::say;
use base_nt::start::{command_line, Start, Startup};
use std::io::Write as _;
use std::path::Path;
use std::time::{Duration, Instant};

/// 可执行文件叫的入口：照命令行跑。跑起程序以后不返回（程序结束时整个进程退出）；没能运行时说为什么，返回 126
/// （和 shell 的习惯一样：找到了但不能执行），panic 时返回 101（和 Rust 程序 panic 的退出码一样，说明 panic 自己打过了）。
#[no_mangle]
pub extern "C" fn keainie_base_main() -> i32 {
    crate::calls::stage::stamp("进入底座");
    // M10 无窗口验收：每个进程一启动就记下自己的号，连另起的安装步骤也一样。只新建，不改已有文件。
    if let Some(dir) =
        std::env::var_os("KEAINIE_BASE_TEST_PIDS").filter(|_| std::env::var_os("KEAINIE_BASE_HEADLESS").is_some())
    {
        let path = std::path::PathBuf::from(dir).join(std::process::id().to_string());
        let _ = std::fs::File::create_new(path);
    }
    // 打开的文件够用（ADR 0268「后来」）：访达开的进程软上限只有 256；抬不了照旧跑
    let _ = crate::limits::more_open_files();
    let Ok(Err(error)) = std::panic::catch_unwind(start) else {
        return 101;
    };
    let why = error.downcast_ref::<crate::Error>().map_or_else(|| error.to_string(), |e| e.message(crate::texts::text));
    eprintln!("{}", say!("base.failed", why));
    126
}

/// 管一个环境的三个开关（ADR 0320）；环境是 [`crate::run::base_folder`] 说的那个，只看得到、碰得到它的程序。
/// - `--list`：还开着的，一行一个：Mac 的进程号、制表符、程序的 Windows 路径；
/// - `--wait [秒]`：等到一个都没有。到点还有，退出码 1；
/// - `--stop`：先请有窗口的走，它们问用户「存不存」时一直等；都答应了才一起走，再收没有窗口的。有不走的就作罢，一个也不强行结束，
///   一行一个写出来：`refused`（用户说了不走）或 `silent`（不理人）、进程号、名字，制表符隔开，退出码 2；
/// - `--stop <秒>`：硬停，到点还不走的强行结束。真有收不掉的，退出码 1。
///
/// `--adopt`：这个环境换给这个底座了，留在程序坞里的图标跟着换（[`crate::shells::adopt`]）。
/// `--shell <程序>…`：刚建好图标的程序，把程序坞的壳先摆好（[`crate::shells::warm`]）。
///
/// `--end-session`：程序叫 `ExitWindowsEx` 注销、关机、重启时底座自己开的（[`crate::reboot::end_session`]），和 `--stop` 是同一套。
///
/// 还有一个不管环境的：`--prepare <ntdll.dll>`，刚装好、刚选用的运行时先备一遍（[`crate::runtime_registry::prepare`]）。
/// 它备好以后另起一个 `--translate <ntdll.dll>`，在后台把运行时的库都载入一遍（[`crate::unix_libraries::translate`]）。
///
/// 答退出码；不是这几个的 None
fn environment(arguments: &[String]) -> Result<Option<i32>, Box<dyn std::error::Error>> {
    if let [what] = arguments {
        if what == "--tty-guard" {
            crate::conpty::tty::guard()?;
            return Ok(Some(0));
        }
        if what == "--adopt" {
            crate::shells::adopt(&crate::run::base_folder()?)?;
            return Ok(Some(0));
        }
    }
    // [`crate::reboot::ask_everyone`] 开的
    if let Some(("--end-session", what)) = arguments.split_first().map(|(what, rest)| (what.as_str(), rest)) {
        return Ok(Some(crate::reboot::end_session(what)));
    }
    if let Some(("--shell", programs @ [_, ..])) = arguments.split_first().map(|(what, rest)| (what.as_str(), rest)) {
        crate::shells::warm(programs)?;
        return Ok(Some(0));
    }
    if let [what, ntdll] = arguments {
        if what == "--pack-seed" {
            crate::runtime_registry::prepare_in(&std::path::absolute(ntdll)?, true)?;
            return Ok(Some(0));
        }
        if what == "--prepare" {
            crate::runtime_registry::prepare(&std::path::absolute(ntdll)?)?;
            return Ok(Some(0));
        }
        if what == "--translate" {
            crate::unix_libraries::translate(&std::path::absolute(ntdll)?);
            return Ok(Some(0));
        }
    }
    let Some(what @ ("--list" | "--wait" | "--stop")) = arguments.first().map(String::as_str) else { return Ok(None) };
    let within = match &arguments[1..] {
        [] => None,
        [seconds] if what != "--list" => {
            let seconds = seconds.parse::<f64>().ok().and_then(|s| Duration::try_from_secs_f64(s).ok());
            Some(seconds.ok_or_else(|| crate::texts::say!("base.seconds"))?)
        }
        _ => return Err(crate::texts::say!("base.session_usage").into()),
    };
    let folder = crate::run::base_folder()?;
    let until = |within: Duration| Instant::now().checked_add(within);
    // ADR 0244、0320。两版的打开记录互不可见，不能替旧版判定存盘已经结束。
    if what == "--stop" && crate::shared::previous_busy(&folder) {
        let old = crate::shared::previous_processes(&folder);
        if within.is_some() || old.is_empty() {
            return Ok(Some(1));
        }
        for mac in old {
            println!("silent\t{mac}\t"); // 不是界面文字
        }
        return Ok(Some(2));
    }
    let done = match what {
        "--list" => {
            let all = crate::peer::running(&folder);
            let images = crate::peer::images(&all.iter().collect::<Vec<_>>());
            let mut old = crate::shared::previous_processes(&folder);
            for (one, image) in all.iter().zip(images) {
                old.remove(&one.mac);
                println!("{}\t{}", one.mac, image.unwrap_or_default());
            }
            for mac in old {
                println!("{mac}\t");
            }
            true
        }
        "--wait" => wait(&folder, within.and_then(until)),
        _ => return Ok(Some(stop(&folder, within))),
    };
    Ok(Some(i32::from(!done)))
}

/// 等到一个都没有。一个个等它结束，不隔一阵看一眼：等着的时候不费电，最后一个一走马上知道
fn wait(folder: &Path, until: Option<Instant>) -> bool {
    loop {
        let Some(one) = crate::peer::running(folder).pop() else {
            // ADR 0320。只看得到旧表的锁时和 Running::wait 连不上时一样等。
            match crate::shared::arrival::busy(folder, None) {
                Ok(false) if !crate::shared::previous_busy(folder) => return true,
                Err(_) => return false,
                _ => {}
            }
            let left = until.map_or(Duration::MAX, |end| end.saturating_duration_since(Instant::now()));
            if left.is_zero() {
                return false;
            }
            std::thread::sleep(left.min(Duration::from_millis(50)));
            continue;
        };
        if !one.wait(until) {
            return false;
        }
    }
}

/// 停环境（[`crate::leaving`]）。说了几秒的是硬停：到点还不走的强行结束。没说的只收走了的、没有窗口的：
/// 有不走的就停在这儿，写出是谁，退出码 2。等久了每 10 秒写一行 `asking`、在等谁：叫它的分得出是用户在想，还是这边卡住了
fn stop(folder: &Path, within: Option<Duration>) -> i32 {
    const EVERY: Duration = Duration::from_secs(10);
    let until = within.map(|within| Instant::now().checked_add(within).unwrap_or_else(Instant::now));
    let last = std::cell::Cell::new(Instant::now());
    let name = |one: &crate::peer::Running, image: Option<String>| {
        let file = image.and_then(|image| image.rsplit('\\').next().map(str::to_string));
        one.shell().or(file).unwrap_or_default()
    };
    let waiting = |one: &crate::peer::Running| {
        if last.get().elapsed() >= EVERY {
            last.set(Instant::now());
            let name = name(one, crate::peer::images(&[one]).pop().flatten());
            // 听的人没了照停不误
            let _ = writeln!(std::io::stdout(), "asking\t{}\t{name}", one.mac);
        }
    };
    // 没有人用过的环境没有门，不为它建文件夹
    let gate = folder.is_dir().then(|| crate::gate::Gate::open(folder).ok()).flatten();
    let left =
        match crate::leaving::stop(crate::leaving::Asking::new(folder, None, until).waiting(&waiting), gate.as_ref()) {
            Ok(left) if left.is_empty() => {
                if let Some(gate) = &gate {
                    gate.begin_ending();
                    crate::reboot::send_away(gate);
                }
                return 0;
            }
            Ok(left) => left,
            Err(_) => return 1,
        };
    let images = crate::peer::images(&left.iter().map(|(one, _)| one).collect::<Vec<_>>());
    for ((one, how), image) in left.iter().zip(images) {
        let how = if *how == base_nt::session::Leaving::Refused { "refused" } else { "silent" };
        println!("{how}\t{}\t{}", one.mac, name(one, image));
    }
    2
}

fn start() -> Result<std::convert::Infallible, Box<dyn std::error::Error>> {
    let arguments = std::env::args_os().skip(1).map(|a| a.into_string());
    let mut arguments =
        arguments.collect::<Result<Vec<String>, _>>().map_err(|a| say!("base.argument", format!("{a:?}")))?;
    // 别的底座开的子进程（ADR 0211）：程序看到的东西从通道拿
    if arguments.first().is_some_and(|a| a == "--child") {
        let [_, ntdll, exe] = &arguments[..] else {
            return Err(crate::texts::say!("base.child_usage").into());
        };
        let (mut launch, mut fds) = crate::child::take_channel()?;
        let arrival = crate::shared::arrival::take(crate::child::FIRST_INHERITED_FD + fds.len() as i32)?;
        crate::conpty::arrive(launch.pseudo, &mut fds, ntdll.as_ref(), launch.oem)?;
        let view = if launch.pseudo == crate::conpty::VIEW {
            let fd = fds.pop().ok_or_else(|| crate::texts::say!("base.channel"))?;
            let pipes = crate::conpty::view(fd, ntdll.as_ref(), launch.oem, &launch.startup)?;
            launch.image = r"C:\windows\system32\keainie-console.exe".into();
            launch.command_line = launch.image.clone();
            Some(pipes)
        } else {
            None
        };
        base_nt::tuning::PROCESS.start_as(launch.look);
        crate::calls::procinfo::start_with_errors(launch.errors);
        // 三个标准句柄是父进程给的号码，交过来了就照用（ADR 0211「后来」）
        let [input, output, error] = launch.standard.map(|handle| handle as i64);
        let start = Start {
            image: &launch.image,
            directory: &launch.directory,
            command_line: &launch.command_line,
            environment: &launch.environment,
            input,
            output,
            error,
            startup: &launch.startup,
        };
        base_nt::process::set_parent_id(launch.parent);
        let token = base_nt::token::Token::decode(&launch.token).ok_or_else(|| crate::texts::say!("base.token"))?;
        token.is_mine();
        let parent = crate::run::FromParent {
            arrival,
            view,
            inherited: launch.handles.clone(),
            fds,
            desktop: launch.desktop.clone(),
            token: Some(token),
            console: Some(launch.console),
        };
        let Err(error) = crate::run::run_in_ntdll(ntdll.as_ref(), exe.as_ref(), start, parent);
        crate::child::report_failure(crate::child::status_of(&error));
        return Err(error.into());
    }
    if arguments.is_empty() {
        // 用户在程序坞里点了留着的那个（[`crate::shells`]）：开的是它
        if let Some(opened) = crate::shells::pinned() {
            let (home, [ntdll, program]) = opened?;
            std::env::set_var("KEAINIE_BASE_HOME", home);
            if let Some(folder) = program.parent() {
                std::env::set_current_dir(folder)?;
            }
            let text = |path: std::path::PathBuf| path.into_os_string().into_string().map_err(|p| format!("{p:?}"));
            arguments = vec!["--ntdll-start".into(), text(ntdll)?, text(program)?];
        }
    }
    if let Some(done) = environment(&arguments)? {
        std::process::exit(done);
    }
    // 没有服务管理器时底座自己开的那个（[`crate::services`]）
    if arguments.first().is_some_and(|a| a == crate::services::FLAG) {
        let [_, ntdll] = &arguments[..] else {
            return Err(crate::texts::say!("base.services_usage").into());
        };
        let arrival = crate::shared::arrival::take(crate::child::CHANNEL_FD)?;
        let parent = crate::run::FromParent { arrival, ..Default::default() };
        let image = r"C:\windows\system32\services.exe";
        let start = Start {
            image,
            directory: "C:\\windows\\system32\\",
            command_line: image,
            environment: &crate::run::default_environment()?,
            input: 0,
            output: 0,
            error: 0,
            startup: &Startup::of_the_first(image),
        };
        let program = crate::services::program(ntdll.as_ref());
        match crate::run::run_in_ntdll(ntdll.as_ref(), &program, start, parent)? {}
    }
    let in_ntdll = arguments.first().is_some_and(|a| a == "--ntdll-start");
    if in_ntdll {
        arguments.remove(0);
    }
    let [ntdll, exe, rest @ ..] = &arguments[..] else {
        return Err(crate::texts::say!("base.usage").into());
    };
    // ADR 0244。切换前要先退出旧版，不能在另一张表上开始重启、替换文件。
    if crate::shared::previous_busy(&crate::run::base_folder()?) {
        return Err(std::io::Error::from_raw_os_error(libc::EBUSY).into());
    }
    let places = crate::run::Places::of(ntdll.as_ref())?;
    let nameless = |path: &std::path::Path| match crate::run::windows_name(path) {
        None => say!("base.path", path.display()),
        Some(_) => say!("base.drive", path.display()),
    };
    // 找不到文件时在这里就说清楚（以前先读文件，说的是「读不了」）
    if in_ntdll {
        crate::reboot::arrive(ntdll.as_ref());
    }
    let path = match places.program(exe) {
        Err(_) if in_ntdll => {
            crate::reboot::make_up_for_it(ntdll.as_ref());
            places.program(exe)
        }
        found => found,
    };
    let exe = &path.map_err(|e| say!("base.read", exe, e))?;
    if in_ntdll {
        let program = exe.to_str().ok_or_else(|| nameless(exe))?.to_string();
        crate::shells::move_in(exe, ["--ntdll-start".to_string(), ntdll.clone(), program].iter().chain(rest));
    }
    let image = places.name(exe).ok_or_else(|| nameless(exe))?;
    let here = std::env::current_dir()?;
    let mut directory = places.directory(&here).ok_or_else(|| nameless(&here))?;
    if !directory.ends_with('\\') {
        directory.push('\\');
    }
    // 照真 Windows 的默认环境造，Mac 这边的环境变量不给：里面可能有密钥（ADR 0133、0215）
    let environment = crate::run::default_environment()?;
    let start = Start {
        image: &image,
        directory: &directory,
        command_line: &command_line(&image, rest),
        environment: &environment,
        input: 0,
        output: 0,
        error: 0,
        startup: &Startup::of_the_first(&image),
    };
    if in_ntdll {
        // 只在首进程还原答题宿主，子进程照常按 Nested Jobs 继承。
        if std::env::var_os("KEAINIE_BASE_BATCH").is_some() {
            crate::calls::procinfo::batch_start().map_err(crate::Error::Status)?;
        }
        match crate::run::run_in_ntdll(ntdll.as_ref(), exe.as_ref(), start, Default::default())? {}
    }
    match crate::run::run(ntdll.as_ref(), exe.as_ref(), start)? {}
}

#[cfg(test)]
mod arrivals {
    use super::*;
    use crate::shared::{table_in, Present, Shared};

    // ADR 0320、fcntl(2)：复制给孩子的打开还在，父程序的在场锁已放。名单里不能编一个进程号。
    fn between(name: &str) -> std::io::Result<(std::path::PathBuf, std::fs::File)> {
        let folder = std::env::temp_dir().join(format!("arrival-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&folder)?;
        let path = table_in(&folder);
        let parent = Shared::open(&path)?;
        parent.here_as(10);
        let pending = parent.pending_child()?;
        let inherited = pending.try_clone()?;
        drop((parent, pending));
        // 别的测试正好在开子进程时，子进程换成别的程序以前那一瞬间也拿着父程序的锁，要多等一会儿
        let until = Instant::now() + Duration::from_secs(5);
        while !Present::at(&folder).everyone().is_empty() {
            assert!(Instant::now() < until, "父程序走了还在名单里");
            std::thread::sleep(Duration::from_millis(1));
        }
        Ok((folder, inherited))
    }

    #[test]
    fn wait_in_the_gap() -> std::io::Result<()> {
        let (folder, inherited) = between("wait")?;
        let before = wait(&folder, Some(Instant::now()));
        drop(inherited);
        assert!(wait(&folder, Some(Instant::now() + Duration::from_secs(1))));
        std::fs::remove_dir_all(folder)?;
        assert!(!before, "孩子还没有登记");
        Ok(())
    }

    #[test]
    fn stop_in_the_gap() -> std::io::Result<()> {
        use crate::leaving::{Asking, Ending};
        let (folder, inherited) = between("stop")?;
        let mut pending = Some(inherited);
        let mut looks = 0;
        let done = Asking::new(&folder, None, None)
            .when_stuck(|_, _| {
                looks += 1;
                if looks == 2 {
                    drop(pending.take());
                }
                true
            })
            .end();
        std::fs::remove_dir_all(folder)?;
        assert!(matches!(done, Ending::Over));
        assert!(looks >= 2, "看了一次就说停完了");
        Ok(())
    }

    // ADR 0399：有时限的等和停都不能在还没登记时答成功。没有进程号的记号不交给强停。
    #[test]
    fn no_process_number_at_the_deadline() -> std::io::Result<()> {
        let (folder, inherited) = between("deadline")?;
        assert!(!wait(&folder, Some(Instant::now() + Duration::from_millis(10))));
        assert_eq!(stop(&folder, Some(Duration::ZERO)), 1);
        drop(inherited);
        assert_eq!(stop(&folder, None), 0);
        std::fs::remove_dir_all(folder)
    }

    #[test]
    fn wait_until_the_last_copy_closes() -> std::io::Result<()> {
        let (folder, inherited) = between("last")?;
        let closed = std::sync::atomic::AtomicBool::new(false);
        std::thread::scope(|scope| {
            let mark = &closed;
            scope.spawn(move || {
                std::thread::sleep(Duration::from_millis(20));
                mark.store(true, std::sync::atomic::Ordering::Release);
                drop(inherited);
            });
            assert!(wait(&folder, Some(Instant::now() + Duration::from_secs(2))));
            assert!(closed.load(std::sync::atomic::Ordering::Acquire));
        });
        std::fs::remove_dir_all(folder)
    }
}
