// SPDX-License-Identifier: LGPL-2.1-or-later
//! 第 ① 关：一个自己写的 exe（tools/nt-answers/hello.c）打印一行字，退出码 0。同一个 exe 在真 Windows 上也这样
//! （.github/workflows/answers.yml）。不经过 ntdll.dll 自己的启动流程（ADR 0133）。
#![cfg(target_arch = "x86_64")]

use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const LINE: &str = "Hello from a Windows program\r\n";

fn exe(name: &str, source: &str, options: &[&str]) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    let (c, exe) = (dir.join(format!("{name}.c")), dir.join(format!("{name}.exe")));
    fs::write(&c, source).unwrap();
    let status = Command::new("x86_64-w64-mingw32-gcc").arg("-O2").arg("-o").arg(&exe).arg(&c).args(options).status();
    assert!(status.expect("没有 x86_64-w64-mingw32-gcc（brew install mingw-w64）").success());
    exe
}

const PLAIN: &[&str] = &["-nostdlib", "-Wl,-e,start", "-lntdll"];

fn hello(name: &str) -> PathBuf {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../tools/nt-answers/hello.c");
    exe(name, &fs::read_to_string(source).unwrap(), PLAIN)
}

fn run(exe: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_keainie-base"));
    command.arg(std::env::var_os("KEAINIE_BASE_NTDLL").expect("KEAINIE_BASE_NTDLL")).arg(exe);
    command
}

/// 退出码、标准输出、标准错误
fn seen(output: Output) -> (Option<i32>, String, String) {
    let text = |b| String::from_utf8(b).unwrap();
    (output.status.code(), text(output.stdout), text(output.stderr))
}

#[test]
#[ignore = "要本机装了钉死的运行时，scripts/check-base.sh 会带上"]
fn a_tiny_exe_prints_one_line_and_exits_with_zero() {
    let exe = hello("hello");
    assert_eq!(seen(run(&exe).output().unwrap()), (Some(0), LINE.into(), String::new()));

    // 写进文件：接着前面的内容写，后来的也接在它后面
    let path = exe.with_extension("txt");
    let mut file = File::create(&path).unwrap();
    file.write_all(b"before\n").unwrap();
    assert!(run(&exe).stdout(file.try_clone().unwrap()).status().unwrap().success());
    file.write_all(b"after\n").unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), format!("before\n{LINE}after\n"));

    // 没人读的管道：写不进去，程序知道，退出码是失败（C00000B1 的低 8 位），不会被信号结束
    let (reader, writer) = std::io::pipe().unwrap();
    drop(reader);
    assert_eq!(run(&exe).stdout(writer).status().unwrap().code(), Some(0xb1));
}

#[test]
#[ignore = "要本机装了钉死的运行时，scripts/check-base.sh 会带上"]
fn the_entry_can_return_and_sees_its_command_line() {
    // 把命令行原样写到标准错误，然后从入口返回 7
    let source = r#"
        #include <windows.h>
        __declspec(dllimport) LONG NTAPI NtWriteFile(HANDLE, HANDLE, void *, void *, void *, const void *, ULONG, void *, void *);
        int start(void) {
            const BYTE *p = *(const BYTE *const *)(*(const BYTE *const *)(__readgsqword(0x30) + 0x60) + 0x20);
            ULONG_PTR io[2];
            NtWriteFile(*(const HANDLE *)(p + 0x30), 0, 0, 0, io, *(const void *const *)(p + 0x78), *(const USHORT *)(p + 0x70), 0, 0);
            return 7;
        }"#;
    let exe = exe("command line", source, PLAIN);
    let output = run(&exe).args(["two words", "", "表情😀", r#"a\"b"#]).output().unwrap();
    assert_eq!((output.status.code(), output.stdout.len()), (Some(7), 0));
    let line: Vec<u16> = output.stderr.as_chunks::<2>().0.iter().map(|b| u16::from_le_bytes(*b)).collect();
    let line = String::from_utf16(&line).unwrap();
    let path = fs::canonicalize(&exe).unwrap().to_str().unwrap().replace('/', r"\");
    assert_eq!(line, format!(r#""Z:{path}" "two words" "" 表情😀 "a\\\"b""#));
}

#[test]
#[ignore = "要本机装了钉死的运行时，scripts/check-base.sh 会带上"]
fn what_cannot_run_says_why() {
    let refused = |command: &mut Command, why: &str| {
        let (code, out, err) = seen(command.output().unwrap());
        assert_eq!((code, out.as_str()), (Some(126), ""), "{err}");
        assert!(err.starts_with("没能运行：") && err.contains(why), "{err}");
    };
    // 普通程序都要 kernel32.dll 和 C 运行时，还有线程局部变量
    refused(&mut run(&exe("ordinary", "int main(void) { return 0; }", &[])), "TLS");
    let other = "#include <windows.h>\nint start(void) { return Beep(1, 1); }";
    refused(&mut run(&exe("other-dll", other, &["-nostdlib", "-Wl,-e,start", "-lkernel32"])), "KERNEL32.dll");
    refused(
        &mut run(&exe("library", "int start(void) { return 1; }", &["-shared", "-nostdlib", "-Wl,-e,start"])),
        "dll",
    );
    refused(&mut run(Path::new("/etc/hosts")), "不是 Windows 的 exe");
    refused(&mut run(Path::new("/没有这个文件.exe")), "读不了");
    refused(&mut Command::new(env!("CARGO_BIN_EXE_keainie-base")), "用法");
    // 给的 ntdll.dll 不对
    let mut command = Command::new(env!("CARGO_BIN_EXE_keainie-base"));
    refused(command.arg("/etc/hosts").arg(hello("hello2")), "不是 Windows 的 exe 或 dll");
}

#[test]
#[ignore = "要本机装了钉死的运行时，scripts/check-base.sh 会带上"]
fn a_crash_says_where_it_happened() {
    // 底座处理不了的坏地址：进程照常被信号结束，结束前在终端说一句在哪条指令、碰了哪个地址（ADR 0162 里查崩溃全靠它）
    let source = "int start(void) { return *(volatile int *)0; }";
    let output = run(&exe("crash", source, PLAIN)).output().unwrap();
    let (code, out, err) = seen(output);
    assert_eq!((code, out.as_str()), (None, ""), "{err}");
    assert!(err.starts_with("底座：程序在 0x") && err.contains(" 读或执行 0x0 时出错"), "{err}");
}

#[test]
#[ignore = "要本机装了钉死的运行时，scripts/check-base.sh 会带上"]
fn through_ntdlls_own_start_it_finds_kernel32_in_system32() {
    // 第 ② 关走到哪了（ADR 0162、0164）：ntdll.dll 自己的初始化走完，在 C:\windows\system32（挂的是 ntdll.dll 所在的文件夹）
    // 找到了 kernel32.dll。钉死的 k6 ntdll.dll 打开它时只要了读权限，再建能执行的映像 section：真 Windows 不给
    // （NtCreateSection/image_file_read），底座也不给，ntdll.dll 照规矩说一句、退出（c0000022 的低 8 位）。
    // 不崩，也不卡：卡住 30 秒就算错
    let mut command = Command::new(env!("CARGO_BIN_EXE_keainie-base"));
    command.arg("--ntdll-start").arg(std::env::var_os("KEAINIE_BASE_NTDLL").expect("KEAINIE_BASE_NTDLL"));
    command.arg(hello("hello-ntdll")).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped());
    let mut child = command.spawn().unwrap();
    let started = std::time::Instant::now();
    while child.try_wait().unwrap().is_none() {
        if started.elapsed() > std::time::Duration::from_secs(30) {
            child.kill().unwrap();
            panic!("卡住了");
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    let (code, out, err) = seen(child.wait_with_output().unwrap());
    assert_eq!((code, out.as_str()), (Some(0x22), ""), "{err}");
    assert!(err.contains("could not load kernel32.dll, status c0000022"), "{err}");
    // 盘配好了：程序所在的 Z: 能打开（以前说「could not open working directory」）
    assert!(!err.contains("working directory"), "{err}");
    // API 集合表放进了 PEB（ADR 0165）
    assert!(!err.contains("API 集合表"), "{err}");
    // 找到了 NLS 表的文件夹（ADR 0166）
    assert!(!err.contains("NLS"), "{err}");
}

#[test]
#[ignore = "要带了 base/wine-patches 里两处改动的 ntdll.dll，KEAINIE_BASE_PATCHED_NTDLL 指着它（ADR 0167）"]
fn through_a_patched_ntdlls_own_start_a_tiny_exe_runs_to_the_end() {
    // 第 ② 关的半路（ADR 0167）：ntdll.dll 自己的启动流程走完（装 kernel32、kernelbase，放 API 集合表和 NLS 表），
    // 用 NtContinue 进 RtlUserThreadStart，exe 的入口打印一行、退出码 0。钉死的 k6 ntdll.dll 还停在 c0000022（上一个测试），
    // 要 base/wine-patches 里的两处改动；运行时的摆法要一样（NLS 表在 ntdll.dll 往上三层的 share/wine/nls）。
    let Some(ntdll) = std::env::var_os("KEAINIE_BASE_PATCHED_NTDLL") else {
        eprintln!("跳过：没给 KEAINIE_BASE_PATCHED_NTDLL");
        return;
    };
    let mut command = Command::new(env!("CARGO_BIN_EXE_keainie-base"));
    command.arg("--ntdll-start").arg(ntdll).arg(hello("hello-patched"));
    command.stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped());
    let mut child = command.spawn().unwrap();
    let started = std::time::Instant::now();
    while child.try_wait().unwrap().is_none() {
        if started.elapsed() > std::time::Duration::from_secs(30) {
            child.kill().unwrap();
            panic!("卡住了");
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    let (code, out, err) = seen(child.wait_with_output().unwrap());
    assert_eq!((code, out.as_str()), (Some(0), LINE), "{err}");
    assert!(!err.contains("NtContinue"), "{err}");
}
