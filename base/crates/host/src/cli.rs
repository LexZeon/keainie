// SPDX-License-Identifier: LGPL-2.1-or-later
//! `keainie-base` 这个命令做的事（ADR 0246）：`keainie-base [--ntdll-start] <ntdll.dll> <程序.exe> [参数…]`。
//! 程序可以写 Mac 的路径、这个环境里的 Windows 路径（`C:\…`），或者系统自带的名字（`cmd`，[`crate::run::Places::program`]）。
//!
//! 可执行文件（src/main.rs）只占住低地址、打开 `libbase_host.dylib`、叫 [`keainie_base_main`]。底座的代码都在 dylib 里：
//! 可执行文件里有占住前面 8 GB 的空段，Rosetta 不预先翻译它，里面的代码每走到一段新的都要现翻；dylib 是预先翻译的。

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
    eprintln!("没能运行：{error}");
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
            Some(seconds.ok_or("要写几秒")?)
        }
        _ => return Err("用法：keainie-base --list | --wait [秒] | --stop [秒]".into()),
    };
    let folder = crate::run::base_folder()?;
    let until = |within: Duration| Instant::now().checked_add(within);
    let done = match what {
        "--list" => {
            let all = crate::peer::running(&folder);
            let images = crate::peer::images(&all.iter().collect::<Vec<_>>());
            for (one, image) in all.iter().zip(images) {
                println!("{}\t{}", one.mac, image.unwrap_or_default());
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
        let Some(one) = crate::peer::running(folder).pop() else { return true };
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
    let mut arguments = arguments.collect::<Result<Vec<String>, _>>().map_err(|a| format!("参数不是 UTF-8：{a:?}"))?;
    // 别的底座开的子进程（ADR 0211）：程序看到的东西从通道拿
    if arguments.first().is_some_and(|a| a == "--child") {
        let [_, ntdll, exe] = &arguments[..] else {
            return Err("用法：keainie-base --child <ntdll.dll> <程序.exe>".into());
        };
        let (mut launch, mut fds) = crate::child::take_channel()?;
        crate::conpty::arrive(launch.pseudo, &mut fds, ntdll.as_ref(), launch.oem)?;
        let view = if launch.pseudo == crate::conpty::VIEW {
            let fd = fds.pop().ok_or("窗口没有收到通道")?;
            let pipes = crate::conpty::view(fd, ntdll.as_ref(), launch.oem, &launch.startup)?;
            launch.image = r"C:\windows\system32\keainie-console.exe".into();
            launch.command_line = launch.image.clone();
            Some(pipes)
        } else {
            None
        };
        base_nt::tuning::PROCESS.start_as(launch.look);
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
        let token = base_nt::token::Token::decode(&launch.token).ok_or("父进程交过来的令牌不对")?;
        token.is_mine();
        let parent = crate::run::FromParent {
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
            return Err("用法：keainie-base --services <ntdll.dll>".into());
        };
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
        match crate::run::run_in_ntdll(ntdll.as_ref(), &program, start, Default::default())? {}
    }
    let in_ntdll = arguments.first().is_some_and(|a| a == "--ntdll-start");
    if in_ntdll {
        arguments.remove(0);
    }
    let [ntdll, exe, rest @ ..] = &arguments[..] else {
        return Err("用法：keainie-base [--ntdll-start] <ntdll.dll> <程序.exe> [参数…]".into());
    };
    let places = crate::run::Places::of(ntdll.as_ref())?;
    let nameless = |path: &std::path::Path| match crate::run::windows_name(path) {
        None => format!("路径里有 Windows 不许用的字：{}", path.display()),
        Some(_) => format!("这个环境没有哪个盘够得着 {}", path.display()),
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
    let exe = &path.map_err(|e| format!("读不了 {exe}：{e}"))?;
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
        match crate::run::run_in_ntdll(ntdll.as_ref(), exe.as_ref(), start, Default::default())? {}
    }
    match crate::run::run(ntdll.as_ref(), exe.as_ref(), start)? {}
}
