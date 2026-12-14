// SPDX-License-Identifier: LGPL-2.1-or-later
//! 给它一个 exe 就跑：`keainie-base [--ntdll-start] <ntdll.dll> <程序.exe> [参数…]`。开发底座用的，不是给用户的命令。
//!
//! `--ntdll-start`：走 ntdll.dll 自己的启动流程（ADR 0162），还在做；不带就走第 ① 关的近路。

#[cfg(all(target_os = "macos", target_arch = "x86_64"))]
fn main() -> std::process::ExitCode {
    let Err(error) = start();
    eprintln!("没能运行：{error}");
    // 和 shell 的习惯一样：126 是找到了但不能执行
    126.into()
}

#[cfg(not(all(target_os = "macos", target_arch = "x86_64")))]
fn main() -> std::process::ExitCode {
    eprintln!("只能编译成 Mac 的 x86_64 程序：Windows 程序是 x86_64 的，底座和它在同一个进程里");
    126.into()
}

#[cfg(all(target_os = "macos", target_arch = "x86_64"))]
fn start() -> Result<std::convert::Infallible, Box<dyn std::error::Error>> {
    use base_nt::start::{command_line, windows_path, Start};
    let arguments = std::env::args_os().skip(1).map(|a| a.into_string());
    let mut arguments = arguments.collect::<Result<Vec<String>, _>>().map_err(|a| format!("参数不是 UTF-8：{a:?}"))?;
    // 别的底座开的子进程（ADR 0211）：程序看到的东西从通道拿
    if arguments.first().is_some_and(|a| a == "--child") {
        let [_, ntdll, exe] = &arguments[..] else {
            return Err("用法：keainie-base --child <ntdll.dll> <程序.exe>".into());
        };
        let (launch, fds) = base_host::child::take_channel()?;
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
        };
        let inherited = launch.handles.iter().copied().zip(fds).collect();
        let Err(error) = base_host::run::run_in_ntdll(ntdll.as_ref(), exe.as_ref(), start, inherited);
        base_host::child::report_failure(base_host::child::status_of(&error));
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
        let name = path.to_str().and_then(windows_path);
        name.ok_or_else(|| format!("路径里有 Windows 不许用的字：{}", path.display()))
    };
    // 找不到文件时在这里就说清楚（以前先读文件，说的是「读不了」）
    let image = windows(std::fs::canonicalize(exe).map_err(|e| format!("读不了 {exe}：{e}"))?)?;
    let mut directory = windows(std::env::current_dir()?)?;
    if !directory.ends_with('\\') {
        directory.push('\\');
    }
    // 照真 Windows 的默认环境造，Mac 这边的环境变量不给：里面可能有密钥（ADR 0133、0215）
    let environment = base_host::run::default_environment()?;
    let start = Start {
        image: &image,
        directory: &directory,
        command_line: &command_line(&image, rest),
        environment: &environment,
        input: 0,
        output: 0,
        error: 0,
    };
    if in_ntdll {
        match base_host::run::run_in_ntdll(ntdll.as_ref(), exe.as_ref(), start, Vec::new())? {}
    }
    match base_host::run::run(ntdll.as_ref(), exe.as_ref(), start)? {}
}
