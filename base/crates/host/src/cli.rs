// SPDX-License-Identifier: LGPL-2.1-or-later
//! `keainie-base` 这个命令做的事（ADR 0246）：`keainie-base [--ntdll-start] <ntdll.dll> <程序.exe> [参数…]`。
//!
//! 可执行文件（src/main.rs）只占住低地址、打开 `libbase_host.dylib`、叫 [`keainie_base_main`]。底座的代码都在 dylib 里：
//! 可执行文件里有占住前面 8 GB 的空段，Rosetta 不预先翻译它，里面的代码每走到一段新的都要现翻；dylib 是预先翻译的。

use base_nt::start::{command_line, Start, Startup};

/// 可执行文件叫的入口：照命令行跑。跑起程序以后不返回（程序结束时整个进程退出）；没能运行时说为什么，返回 126
/// （和 shell 的习惯一样：找到了但不能执行），panic 时返回 101（和 Rust 程序 panic 的退出码一样，说明 panic 自己打过了）。
#[no_mangle]
pub extern "C" fn keainie_base_main() -> i32 {
    // 打开的文件够用（ADR 0268「后来」）：访达开的进程软上限只有 256；抬不了照旧跑
    let _ = crate::limits::more_open_files();
    let Ok(Err(error)) = std::panic::catch_unwind(start) else {
        return 101;
    };
    eprintln!("没能运行：{error}");
    126
}

fn start() -> Result<std::convert::Infallible, Box<dyn std::error::Error>> {
    let arguments = std::env::args_os().skip(1).map(|a| a.into_string());
    let mut arguments = arguments.collect::<Result<Vec<String>, _>>().map_err(|a| format!("参数不是 UTF-8：{a:?}"))?;
    // 别的底座开的子进程（ADR 0211）：程序看到的东西从通道拿
    if arguments.first().is_some_and(|a| a == "--child") {
        let [_, ntdll, exe] = &arguments[..] else {
            return Err("用法：keainie-base --child <ntdll.dll> <程序.exe>".into());
        };
        let (launch, fds) = crate::child::take_channel()?;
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
            inherited: launch.handles.clone(),
            fds,
            desktop: launch.desktop.clone(),
            token: Some(token),
        };
        let Err(error) = crate::run::run_in_ntdll(ntdll.as_ref(), exe.as_ref(), start, parent);
        crate::child::report_failure(crate::child::status_of(&error));
        return Err(error.into());
    }
    let in_ntdll = arguments.first().is_some_and(|a| a == "--ntdll-start");
    if in_ntdll {
        arguments.remove(0);
    }
    let [ntdll, exe, rest @ ..] = &arguments[..] else {
        return Err("用法：keainie-base [--ntdll-start] <ntdll.dll> <程序.exe> [参数…]".into());
    };
    let windows = |path: std::path::PathBuf| {
        let name = crate::run::windows_name(&path);
        name.ok_or_else(|| format!("路径里有 Windows 不许用的字：{}", path.display()))
    };
    // 找不到文件时在这里就说清楚（以前先读文件，说的是「读不了」）
    let image = windows(std::fs::canonicalize(exe).map_err(|e| format!("读不了 {exe}：{e}"))?)?;
    let mut directory = windows(std::env::current_dir()?)?;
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
