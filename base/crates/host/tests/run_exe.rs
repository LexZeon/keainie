// SPDX-License-Identifier: LGPL-2.1-or-later
//! 第 ① 关：一个自己写的 exe（tools/nt-answers/hello.c）打印一行字，退出码 0。同一个 exe 在真 Windows 上也这样
//! （.github/workflows/answers.yml）。不经过 ntdll.dll 自己的启动流程（ADR 0133）。
//!
//! 跑的是不拆开的 `keainie-base-static`（ADR 0246）：cargo test 不把 `libbase_host.dylib` 放到 `keainie-base` 旁边。
//! 拆开的那一对由 scripts/check-base.sh 在测试以后编一次、跑一次。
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

/// ADR 0331、0339 和补丁 0425。无运行时的 CI 另跑 startup_without_a_display_query。
/// 有底座运行时时，要连 user32 的清单初始化一起看。用同一台机器的空进程作对照，
/// 不把某个 macOS 版本的库数写死。两边都提前装了 CoreGraphics 也算失败。
#[test]
fn loading_user32_keeps_the_empty_process_small() -> std::io::Result<()> {
    let Some(ntdll) = std::env::var_os("KEAINIE_BASE_PATCHED_NTDLL").map(PathBuf::from).or_else(|| {
        std::env::var_os("KEAINIE_BASE_RT").map(|rt| PathBuf::from(rt).join("lib/wine/x86_64-windows/ntdll.dll"))
    }) else {
        eprintln!("跳过载入 user32 的实测：没给底座运行时");
        return Ok(());
    };
    let source = r#"
        #include <windows.h>
        int main(int argc, char **argv) {
            if (argc < 2) return 0;
            HMODULE user = LoadLibraryW(L"user32.dll");
            if (!user) return 1;
            UINT (WINAPI *dpi)(void) = (void *)GetProcAddress(user, "GetDpiForSystem");
            if (!dpi || dpi() != 96) return 2;
            if (argv[1][0] == 'm') {
                int (WINAPI *metric)(int) = (void *)GetProcAddress(user, "GetSystemMetrics");
                if (!metric || metric(SM_CXSCREEN) <= 0) return 3;
            }
            return 0;
        }"#;
    let probe = exe("load-user32", source, &[]);
    let home = probe.with_extension("home");
    fs::create_dir_all(&home)?;
    let libraries = |arg: Option<&str>| -> std::io::Result<_> {
        let output = Command::new(env!("CARGO_BIN_EXE_keainie-base-static"))
            .arg("--ntdll-start")
            .arg(&ntdll)
            .arg(&probe)
            .args(arg)
            .env("KEAINIE_HOME", &home)
            .env_remove("KEAINIE_BASE_HOME")
            .env_remove("KEAINIE_BASE_STAGE")
            .env_remove("KEAINIE_BASE_SCALE")
            .env("KEAINIE_BASE_HEADLESS", "1")
            .env("KEAINIE_BASE_TEST_DISPLAYS", "auto")
            .env("DYLD_PRINT_LIBRARIES", "1")
            .output()?;
        let err = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{arg:?} {err}");
        let count = err.lines().filter(|line| line.starts_with("dyld[")).count();
        assert!(count > 0, "没读到 dyld 输出");
        Ok((count, err.contains("CoreGraphics.framework/")))
    };
    libraries(None)?; // 第一次建环境
    let empty = libraries(None)?;
    assert!(!empty.1);
    assert_eq!(libraries(Some("u"))?, empty);
    assert!(libraries(Some("m"))?.1, "确认测到了自动读屏的路径");
    Ok(())
}

fn hello(name: &str) -> PathBuf {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../tools/nt-answers/hello.c");
    exe(name, &fs::read_to_string(source).unwrap(), PLAIN)
}

fn run(exe: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_keainie-base-static"));
    command.arg(std::env::var_os("KEAINIE_BASE_NTDLL").expect("KEAINIE_BASE_NTDLL")).arg(exe);
    command
}

/// 退出码、标准输出、标准错误
fn seen(output: Output) -> (Option<i32>, String, String) {
    let text = |b| String::from_utf8(b).unwrap();
    (output.status.code(), text(output.stdout), text(output.stderr))
}

#[test]
fn alone_it_says_where_its_library_goes() {
    // keainie-base 只占住低地址、打开旁边的 libbase_host.dylib（ADR 0246）：单独拷走的说清楚，不往下跑
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("alone");
    fs::create_dir_all(&dir).unwrap();
    let alone = dir.join("keainie-base");
    fs::copy(env!("CARGO_BIN_EXE_keainie-base"), &alone).unwrap();
    let (code, out, err) = seen(Command::new(&alone).env("KEAINIE_LANGUAGE", "zh-Hans").output().unwrap());
    assert_eq!((code, out.as_str()), (Some(126), ""), "{err}");
    assert!(err.starts_with("没能运行：打不开底座") && err.contains("libbase_host.dylib"), "{err}");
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
        let (code, out, err) = seen(command.env("KEAINIE_LANGUAGE", "zh-Hans").output().unwrap());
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
    refused(&mut Command::new(env!("CARGO_BIN_EXE_keainie-base-static")), "用法");
    // 给的 ntdll.dll 不对
    let mut command = Command::new(env!("CARGO_BIN_EXE_keainie-base-static"));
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

/// fail-fast（ADR 0265，整卷的 fastfail/）：`int 0x29` 不叫任何处理，整个进程马上以 STATUS_STACK_BUFFER_OVERRUN 结束，
/// 给的代码是几都一样（C0000409，Mac 的退出码留低 8 位：9）。`NtRaiseException` 第二次机会：整个进程以记录里的代码结束
/// （E0000042 → 0x42）；记录读不了答 STATUS_ACCESS_VIOLATION，不结束（没量过，照底座读不了参数时的一贯答法）
#[test]
#[ignore = "要本机装了钉死的运行时，scripts/check-base.sh 会带上"]
fn fail_fast_ends_the_process_at_once() {
    for code in [0, 7, 0x1234_5678u32] {
        let source =
            format!("int start(void) {{ __asm__ volatile(\"int $0x29\" : : \"c\"({code}u) : \"memory\"); return 1; }}");
        let (exit, out, err) = seen(run(&exe(&format!("fastfail-{code}"), &source, PLAIN)).output().unwrap());
        assert_eq!((exit, out.as_str(), err.as_str()), (Some(9), "", ""), "代码 {code}");
    }
    let raise = r#"
        #include <windows.h>
        __declspec(dllimport) LONG NTAPI NtRaiseException(EXCEPTION_RECORD *, CONTEXT *, BOOLEAN);
        static EXCEPTION_RECORD record; static CONTEXT context;
        int start(void) {
            if (NtRaiseException((EXCEPTION_RECORD *)8, &context, FALSE) != (LONG)0xC0000005) return 3;
            record.ExceptionCode = 0xE0000042; record.ExceptionFlags = EXCEPTION_NONCONTINUABLE;
            NtRaiseException(&record, &context, FALSE);
            return 4;
        }"#;
    let (exit, out, err) = seen(run(&exe("raise-second-chance", raise, PLAIN)).output().unwrap());
    assert_eq!((exit, out.as_str(), err.as_str()), (Some(0x42), "", ""));
}

#[test]
#[ignore = "要本机装了钉死的运行时，scripts/check-base.sh 会带上"]
fn through_ntdlls_own_start_it_finds_kernel32_in_system32() {
    // 第 ② 关走到哪了（ADR 0162、0164）：ntdll.dll 自己的初始化走完，在 C:\windows\system32（挂的是 ntdll.dll 所在的文件夹）
    // 找到了 kernel32.dll。钉死的 k6 ntdll.dll 打开它时只要了读权限，再建能执行的映像 section：真 Windows 不给
    // （NtCreateSection/image_file_read），底座也不给，ntdll.dll 照规矩说一句、退出（c0000022 的低 8 位）。
    // 不崩，也不卡：卡住 30 秒就算错
    let mut command = Command::new(env!("CARGO_BIN_EXE_keainie-base-static"));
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
    let mut command = Command::new(env!("CARGO_BIN_EXE_keainie-base-static"));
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

/// 程序自己碰保护页（ADR 0175）：收到 STATUS_GUARD_PAGE_VIOLATION，两个参数（读 0、写 1，碰的地址），保护去掉、只报一次，
/// 处理函数说接着执行，那一次读写照样完成。照真 Windows 的答案 `NtProtectVirtualMemory/guard_touch_read`、`guard_touch_write`。
const GUARD_TOUCH: &str = r#"
#include <windows.h>
#include <stdio.h>
static volatile LONG hits; static ULONG_PTR kind, at; static DWORD params;
static LONG CALLBACK on_guard(EXCEPTION_POINTERS *e)
{
    EXCEPTION_RECORD *r = e->ExceptionRecord;
    if (r->ExceptionCode != 0x80000001) return EXCEPTION_CONTINUE_SEARCH;
    hits++; params = r->NumberParameters; kind = r->ExceptionInformation[0]; at = r->ExceptionInformation[1];
    return EXCEPTION_CONTINUE_EXECUTION;
}
static volatile char *guarded(void)
{
    char *p = VirtualAlloc(NULL, 0x2000, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE); DWORD old;
    VirtualProtect(p + 0x1000, 0x1000, PAGE_READWRITE | PAGE_GUARD, &old);
    hits = 0; kind = 99; at = 0; params = 0;
    return p + 0x1000;
}
static DWORD now(volatile char *g)
{
    MEMORY_BASIC_INFORMATION m;
    return VirtualQuery((void *)g, &m, sizeof(m)) ? m.Protect : 0;
}
/* 栈顶挪到离 StackLimit 只剩 0x100 字节再碰：摆异常记录要先把栈往下长（真 Windows 交异常时也在这个栈上摆） */
static void deep(void)
{
    NT_TIB *tib = (NT_TIB *)NtCurrentTeb();
    volatile char *g = guarded(), *pad; char here; ULONG_PTR before = (ULONG_PTR)tib->StackLimit;
    pad = __builtin_alloca((char *)&here - (char *)tib->StackLimit - 0x100);
    pad[0] = 1;
    g[0x10] = 7;
    printf("deep hits=%ld kind=%lu moved=%d value=%d\n", hits, (unsigned long)kind, (ULONG_PTR)tib->StackLimit < before, g[0x10]);
}
int main(void)
{
    volatile char *g; char c; LONG first;
    AddVectoredExceptionHandler(1, on_guard);
    g = guarded();
    c = g[0x10]; first = hits; c += g[0x20];
    printf("read hits=%ld params=%lu kind=%lu at_ok=%d now=%lx again=%ld value=%d\n", first, params, (unsigned long)kind,
           at == (ULONG_PTR)(g + 0x10), now(g), hits - first, c);
    g = guarded();
    g[0x10] = 7; first = hits; g[0x11] = 8;
    printf("write hits=%ld params=%lu kind=%lu at_ok=%d now=%lx again=%ld value=%d\n", first, params, (unsigned long)kind,
           at == (ULONG_PTR)(g + 0x10), now(g), hits - first, g[0x10] + g[0x11]);
    deep();
    return 0;
}
"#;

/// 经带改动的 ntdll.dll 自己的启动流程跑一个 exe（ADR 0167），最多 30 秒。没给 KEAINIE_BASE_PATCHED_NTDLL 就跳过，返回 None。
fn through_patched_ntdll(name: &str, source: &str) -> Option<(Option<i32>, String, String)> {
    let Some(ntdll) = std::env::var_os("KEAINIE_BASE_PATCHED_NTDLL") else {
        eprintln!("跳过：没给 KEAINIE_BASE_PATCHED_NTDLL");
        return None;
    };
    let mut command = Command::new(env!("CARGO_BIN_EXE_keainie-base-static"));
    command.arg("--ntdll-start").arg(ntdll).arg(exe(name, source, &[]));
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
    Some(seen(child.wait_with_output().unwrap()))
}

#[test]
#[ignore = "要带了 base/wine-patches 里两处改动的 ntdll.dll，KEAINIE_BASE_PATCHED_NTDLL 指着它（ADR 0167）"]
fn through_a_patched_ntdll_the_program_gets_its_guard_page_exceptions() {
    let Some((code, out, err)) = through_patched_ntdll("guard-touch", GUARD_TOUCH) else { return };
    let want = "read hits=1 params=2 kind=0 at_ok=1 now=4 again=0 value=0\r\n\
                write hits=1 params=2 kind=1 at_ok=1 now=4 again=0 value=15\r\n\
                deep hits=1 kind=1 moved=1 value=7\r\n";
    assert_eq!((code, out.as_str()), (Some(0), want), "{err}");
}

/// 程序自己读写坏地址、跳进不能执行的页（ADR 0189）：收到 STATUS_ACCESS_VIOLATION，两个参数是读 0、写 1、执行 8 和碰的地址，
/// 执行时出错的地址就是那一页（文档「EXCEPTION_RECORD」，真 Windows 的答案 `exception/read_reserved`、`write_readonly`、
/// `call_no_execute`）。处理函数把那页改成能用的、说接着执行，出错的那一句再执行一次就成了。
const ACCESS_VIOLATION: &str = r#"
#include <windows.h>
#include <stdio.h>
/* 都要 volatile：不然编译器可以把 reset 里的写挪到出错的那一句后面，处理函数看到的还是旧的 */
static volatile LONG hits; static volatile DWORD code, params, fix; static volatile ULONG_PTR kind, at; static void *volatile pc;
static LONG CALLBACK on_fault(EXCEPTION_POINTERS *e)
{
    EXCEPTION_RECORD *r = e->ExceptionRecord; MEMORY_BASIC_INFORMATION m; DWORD old; void *page;
    if (r->ExceptionCode != 0xC0000005 || hits) return EXCEPTION_CONTINUE_SEARCH; /* 改了还错就不管了，免得一直转 */
    hits++; code = r->ExceptionCode; params = r->NumberParameters; pc = r->ExceptionAddress;
    kind = r->ExceptionInformation[0]; at = r->ExceptionInformation[1];
    page = (void *)(at & ~(ULONG_PTR)0xfff);
    if (VirtualQuery(page, &m, sizeof(m)) && m.State == MEM_RESERVE) VirtualAlloc(page, 0x1000, MEM_COMMIT, fix);
    else VirtualProtect(page, 0x1000, fix, &old);
    return EXCEPTION_CONTINUE_EXECUTION;
}
static void reset(DWORD to) { hits = 0; code = 0; params = 0; kind = 99; at = 0; pc = NULL; fix = to; }
int main(void)
{
    char *p; char c;
    setvbuf(stdout, NULL, _IONBF, 0); /* 中途被结束也看得到走到哪 */
    AddVectoredExceptionHandler(1, on_fault);
    p = VirtualAlloc(NULL, 0x10000, MEM_RESERVE, PAGE_NOACCESS); reset(PAGE_READWRITE);
    c = *(volatile char *)(p + 0x10);
    printf("read hits=%ld code=%lx params=%lu kind=%lu at_ok=%d value=%d\n", hits, code, params, (unsigned long)kind,
           at == (ULONG_PTR)(p + 0x10), c);
    p = VirtualAlloc(NULL, 0x1000, MEM_RESERVE | MEM_COMMIT, PAGE_READONLY); reset(PAGE_READWRITE);
    *(volatile char *)(p + 0x20) = 7;
    printf("write hits=%ld code=%lx params=%lu kind=%lu at_ok=%d value=%d\n", hits, code, params, (unsigned long)kind,
           at == (ULONG_PTR)(p + 0x20), p[0x20]);
    p = VirtualAlloc(NULL, 0x1000, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE); p[0] = (char)0xc3; reset(PAGE_EXECUTE_READ);
    ((void (*)(void))p)();
    printf("execute hits=%ld code=%lx params=%lu kind=%lu at_ok=%d pc_ok=%d\n", hits, code, params, (unsigned long)kind,
           at == (ULONG_PTR)p, pc == (void *)p);
    return 0;
}
"#;

#[test]
#[ignore = "要带了 base/wine-patches 里两处改动的 ntdll.dll，KEAINIE_BASE_PATCHED_NTDLL 指着它（ADR 0167）"]
fn through_a_patched_ntdll_the_program_gets_its_access_violations() {
    let Some((code, out, err)) = through_patched_ntdll("access-violation", ACCESS_VIOLATION) else { return };
    let want = "read hits=1 code=c0000005 params=2 kind=0 at_ok=1 value=0\r\n\
                write hits=1 code=c0000005 params=2 kind=1 at_ok=1 value=7\r\n\
                execute hits=1 code=c0000005 params=2 kind=8 at_ok=1 pc_ok=1\r\n";
    assert_eq!((code, out.as_str()), (Some(0), want), "{err}");
}

/// 除以零、断点、坏指令、特权指令（ADR 0191）：出错的那句用汇编里的标号取地址，处理函数跳到下一句接着执行
const TRAPS: &str = r#"
#include <windows.h>
#include <stdio.h>
static volatile LONG hits; static volatile DWORD code, params; static volatile ULONG_PTR info0, insn, next, address, pc;
/* 内存里的除数（汇编里按名字找，所以不能是 static） */
volatile int zero = 0, minus_one = -1;
static LONG CALLBACK on_trap(EXCEPTION_POINTERS *e)
{
    EXCEPTION_RECORD *r = e->ExceptionRecord;
    if (!next || hits) return EXCEPTION_CONTINUE_SEARCH;
    hits++; code = r->ExceptionCode; params = r->NumberParameters; info0 = params ? r->ExceptionInformation[0] : 99;
    address = (ULONG_PTR)r->ExceptionAddress; pc = e->ContextRecord->Rip;
    e->ContextRecord->Rip = next; next = 0;
    return EXCEPTION_CONTINUE_EXECUTION;
}
/* 出错前 ecx=0、edx=0、eax=5，再执行 before；before 可以用 r8 */
#define TRAP(name, before, text) do { \
    hits = 0; code = 0; params = 0; info0 = 0; address = 0; pc = 0; \
    __asm__ volatile("lea 1f(%%rip), %%rax\n\tmov %%rax, %0\n\tlea 2f(%%rip), %%rax\n\tmov %%rax, %1\n\t" \
                     "xor %%ecx, %%ecx\n\txor %%edx, %%edx\n\tmov $5, %%eax\n\t" before "1:\t" text "\n2:\n" \
                     : "=m"(insn), "=m"(next) : : "rax", "rcx", "rdx", "r8", "memory"); \
    printf("%s hits=%ld code=%lx params=%lu info0=%lu address_ok=%d pc_ok=%d\n", name, hits, code, params, \
           (unsigned long)info0, address == insn, pc == insn); \
} while (0)
int main(void)
{
    setvbuf(stdout, NULL, _IONBF, 0);
    AddVectoredExceptionHandler(1, on_trap);
    TRAP("divide", "", "divl %%ecx");
    TRAP("breakpoint", "", "int3");
    TRAP("illegal", "", "ud2");
    TRAP("hlt", "", "hlt");
    TRAP("control", "", ".byte 0x0f, 0x20, 0xc0");
    TRAP("msr", "", ".byte 0x0f, 0x32");
    /* 商放不下（ADR 0192）：-2^31 / -1；除数在寄存器、在内存（相对 rip；r8 加 rcx*4 再减 4），8 位的除数在 ch 里 */
    TRAP("overflow", "mov $0x80000000, %%eax\n\tmov $-1, %%edx\n\tmov $-1, %%ecx\n\t", "idivl %%ecx");
    TRAP("overflow_memory", "mov $0x80000000, %%eax\n\tmov $-1, %%edx\n\t", "idivl minus_one(%%rip)");
    TRAP("overflow_indexed", "mov $0x80000000, %%eax\n\tmov $-1, %%edx\n\tlea minus_one(%%rip), %%r8\n\tmov $1, %%ecx\n\t",
         "idivl -4(%%r8,%%rcx,4)");
    TRAP("overflow_byte", "mov $0x1000, %%eax\n\tmov $1, %%ch\n\t", "divb %%ch");
    TRAP("divide_memory", "", "divl zero(%%rip)");
    return 0;
}
"#;

#[test]
#[ignore = "要带了 base/wine-patches 里两处改动的 ntdll.dll，KEAINIE_BASE_PATCHED_NTDLL 指着它（ADR 0167）"]
fn through_a_patched_ntdll_the_program_gets_its_traps() {
    let Some((code, out, err)) = through_patched_ntdll("traps", TRAPS) else { return };
    // 照标准答案（exception/divide_by_zero、divide_overflow、breakpoint、illegal_instruction、privileged_*）：断点带一个参数 0，
    // 别的都不带；出错的地址和接着执行的地址都指着出错的那句，断点也是
    let want = "divide hits=1 code=c0000094 params=0 info0=99 address_ok=1 pc_ok=1\r\n\
                breakpoint hits=1 code=80000003 params=1 info0=0 address_ok=1 pc_ok=1\r\n\
                illegal hits=1 code=c000001d params=0 info0=99 address_ok=1 pc_ok=1\r\n\
                hlt hits=1 code=c0000096 params=0 info0=99 address_ok=1 pc_ok=1\r\n\
                control hits=1 code=c0000096 params=0 info0=99 address_ok=1 pc_ok=1\r\n\
                msr hits=1 code=c0000096 params=0 info0=99 address_ok=1 pc_ok=1\r\n\
                overflow hits=1 code=c0000095 params=0 info0=99 address_ok=1 pc_ok=1\r\n\
                overflow_memory hits=1 code=c0000095 params=0 info0=99 address_ok=1 pc_ok=1\r\n\
                overflow_indexed hits=1 code=c0000095 params=0 info0=99 address_ok=1 pc_ok=1\r\n\
                overflow_byte hits=1 code=c0000095 params=0 info0=99 address_ok=1 pc_ok=1\r\n\
                divide_memory hits=1 code=c0000094 params=0 info0=99 address_ok=1 pc_ok=1\r\n";
    assert_eq!((code, out.as_str()), (Some(0), want), "{err}");
}

/// 线程把栈用完（ADR 0247，整卷的 exception/stack_overflow）：预留 256 KB，一直递归。碰到离预留的底只剩「1 + 保底」页的保护页时，
/// 程序收到一次 STATUS_STACK_OVERFLOW（两个参数：写、碰的地址），StackLimit 离底 1 页，保底那几页提交了、最底下一页只预留。
/// 处理函数把线程换到另一块栈上、等主线程看完再退出（退出码 77）。再来一次，这回线程先设保底 0x5000（5 页）：
/// 两次之间事件要复位（ResetEvent，`NtResetEvent`），复位不了第二次就看不到。
const OVERFLOW: &str = r#"
#include <windows.h>
#include <stdio.h>
static HANDLE done, checked;
static volatile LONG hits; static volatile DWORD code; static volatile ULONG_PTR params, info0, at, limit;
static char spare[0x10000] __attribute__((aligned(16)));
static void leave(void) { SetEvent(done); WaitForSingleObject(checked, 10000); ExitThread(77); }
static LONG WINAPI on_overflow(EXCEPTION_POINTERS *e)
{
    EXCEPTION_RECORD *r = e->ExceptionRecord;
    if (r->ExceptionCode != EXCEPTION_STACK_OVERFLOW) return EXCEPTION_CONTINUE_SEARCH;
    hits++; code = r->ExceptionCode; params = r->NumberParameters;
    info0 = params > 0 ? r->ExceptionInformation[0] : 99; at = params > 1 ? r->ExceptionInformation[1] : 0;
    limit = (ULONG_PTR)((NT_TIB *)NtCurrentTeb())->StackLimit;
    e->ContextRecord->Rsp = (ULONG_PTR)(spare + sizeof(spare) - 0x108);
    e->ContextRecord->Rip = (ULONG_PTR)leave;
    return EXCEPTION_CONTINUE_EXECUTION;
}
static volatile int on = 1;
static int deep(int n) { volatile char pad[0x400]; pad[0] = (char)n; return on ? deep(n + 1) + pad[0] : pad[0]; }
static DWORD WINAPI body(void *p) { ULONG g = (ULONG)(ULONG_PTR)p; if (g) SetThreadStackGuarantee(&g); return (DWORD)deep(0); }
static int once(ULONG guarantee)
{
    MEMORY_BASIC_INFORMATION m; ULONG_PTR bottom; char pages[9] = "--------"; DWORD exit = 0; int i; HANDLE t;
    hits = 0; code = 0; params = 0; info0 = 0; at = 0; limit = 0; ResetEvent(done); ResetEvent(checked);
    t = CreateThread(NULL, 0x40000, body, (void *)(ULONG_PTR)guarantee, STACK_SIZE_PARAM_IS_A_RESERVATION, NULL);
    if (!t || WaitForSingleObject(done, 10000) != WAIT_OBJECT_0 || !VirtualQuery((void *)limit, &m, sizeof(m))) {
        printf("not_done hits=%ld\n", hits); return 1;
    }
    bottom = (ULONG_PTR)m.AllocationBase;
    for (i = 0; i < 8; i++)
        if (VirtualQuery((char *)bottom + i * 0x1000, &m, sizeof(m)))
            pages[i] = m.State == MEM_RESERVE ? 'r' : m.State != MEM_COMMIT ? '?' : m.Protect & PAGE_GUARD ? 'g' : m.Protect == PAGE_READWRITE ? 'c' : 'x';
    SetEvent(checked);
    WaitForSingleObject(t, 10000); GetExitCodeThread(t, &exit);
    printf("hits=%ld code=%lx params=%lu info0=%lu fault_left=%llx limit_left=%llx exit=%lu pages=%s\n", hits, code,
           (unsigned long)params, (unsigned long)info0, (unsigned long long)((at & ~(ULONG_PTR)0xfff) - bottom),
           (unsigned long long)(limit - bottom), exit, pages);
    CloseHandle(t);
    return 0;
}
int main(void)
{
    setvbuf(stdout, NULL, _IONBF, 0);
    done = CreateEventW(NULL, TRUE, FALSE, NULL); checked = CreateEventW(NULL, TRUE, FALSE, NULL);
    AddVectoredExceptionHandler(1, on_overflow);
    return once(0) || once(0x5000);
}
"#;

#[test]
#[ignore = "要带了 base/wine-patches 里两处改动的 ntdll.dll，KEAINIE_BASE_PATCHED_NTDLL 指着它（ADR 0167）"]
fn through_a_patched_ntdll_a_thread_that_uses_up_its_stack_gets_stack_overflow() {
    let Some((code, out, err)) = through_patched_ntdll("overflow", OVERFLOW) else { return };
    // 真 Windows 64 位的答案（exception/stack_overflow、stack_overflow_pages；stack_overflow_guarantee_20k），保底默认 2 页
    let want = "hits=1 code=c00000fd params=2 info0=1 fault_left=3000 limit_left=1000 exit=77 pages=rccccccc\r\n\
                hits=1 code=c00000fd params=2 info0=1 fault_left=6000 limit_left=1000 exit=77 pages=rccccccc\r\n";
    assert_eq!((code, out.as_str()), (Some(0), want), "{err}");
}

/// 程序开第二条线程（ADR 0194）：`CreateThread` 在 Wine 的 kernelbase 里先建成挂起的、再 `NtResumeThread`，线程号经属性表带回；
/// 线程返回时 ntdll.dll 问自己是不是最后一条、再 `NtTerminateThread`；主线程等得到它结束、取得到退出码（文档「CreateThread」
/// 「ResumeThread」「GetExitCodeThread」：还在跑时是 STILL_ACTIVE 0x103，挂起的恢复时答原来挂起几次）。
/// 最后一行是整卷的 `exception/stack_guarantee_after_set`：新线程里设 0x2345，按页向上取整，真 Windows 64 位答 3000。
const THREADS: &str = r#"
#include <windows.h>
#include <stdio.h>
static volatile LONG ran; static volatile DWORD seen_id, seen_pid;
static DWORD WINAPI body(void *p) { ran = (LONG)(ULONG_PTR)p; seen_id = GetCurrentThreadId(); seen_pid = GetCurrentProcessId(); return 42; }
static HANDLE go;
/* 一直等事件：主线程 SetEvent（NtSetEvent）以后才醒（ADR 0195） */
static DWORD WINAPI waiter(void *p) { (void)p; return WaitForSingleObject(go, INFINITE) == WAIT_OBJECT_0 ? 5 : 6; }
static DWORD WINAPI guarantee(void *p)
{
    ULONG g = 0x2345;
    (void)p;
    if (!SetThreadStackGuarantee(&g)) return 0xeeeeeeee;
    g = 0;
    return SetThreadStackGuarantee(&g) ? g : 0xffffffff;
}
int main(void)
{
    DWORD id = 0, code = 0, still = 0, wait, resumed; LONG before; HANDLE t;
    setvbuf(stdout, NULL, _IONBF, 0);
    t = CreateThread(NULL, 0, body, (void *)7, 0, &id);
    wait = WaitForSingleObject(t, 10000);
    GetExitCodeThread(t, &code);
    printf("made=%d wait=%lu ran=%ld exit=%lu id_ok=%d\n", t != NULL, wait, ran, code,
           id && id == seen_id && id != GetCurrentThreadId());
    CloseHandle(t);
    /* 进程号不是 0、是 4 的倍数，和线程号不重，两条线程看到的一样（ADR 0196）；kernel32 查掩码、优先级类别走第 21、18 类 */
    {
        DWORD pid = GetCurrentProcessId(); DWORD_PTR mine = 0, system = 0; BOOL masks = GetProcessAffinityMask(GetCurrentProcess(), &mine, &system);
        printf("ids pid_ok=%d same_in_thread=%d masks=%d mine_is_system=%d priority=%lx\n", pid && pid % 4 == 0 && pid != id && pid != GetCurrentThreadId(),
               pid == seen_pid, masks, masks && mine && mine == system, GetPriorityClass(GetCurrentProcess()));
    }
    ran = 0;
    t = CreateThread(NULL, 0, body, (void *)9, CREATE_SUSPENDED, NULL);
    Sleep(50); before = ran; GetExitCodeThread(t, &still);
    resumed = ResumeThread(t);
    wait = WaitForSingleObject(t, 10000);
    printf("suspended before=%ld still=%lx resumed=%lu wait=%lu after=%ld\n", before, still, resumed, wait, ran);
    CloseHandle(t);
    t = CreateThread(NULL, 0, guarantee, NULL, 0, NULL);
    WaitForSingleObject(t, 10000); GetExitCodeThread(t, &code); CloseHandle(t);
    printf("guarantee=%lx\n", code);
    go = CreateEventW(NULL, TRUE, FALSE, NULL);
    t = CreateThread(NULL, 0, waiter, NULL, 0, NULL);
    Sleep(50); GetExitCodeThread(t, &still);
    resumed = SetEvent(go);
    wait = WaitForSingleObject(t, 10000); GetExitCodeThread(t, &code); CloseHandle(t);
    printf("event still=%lx set=%lu wait=%lu exit=%lu\n", still, resumed, wait, code);
    return 0;
}
"#;

#[test]
#[ignore = "要带了 base/wine-patches 里两处改动的 ntdll.dll，KEAINIE_BASE_PATCHED_NTDLL 指着它（ADR 0167）"]
fn through_a_patched_ntdll_the_program_runs_a_second_thread() {
    let Some((code, out, err)) = through_patched_ntdll("threads", THREADS) else { return };
    let want = "made=1 wait=0 ran=7 exit=42 id_ok=1\r\n\
                ids pid_ok=1 same_in_thread=1 masks=1 mine_is_system=1 priority=20\r\n\
                suspended before=0 still=103 resumed=1 wait=0 after=9\r\n\
                guarantee=3000\r\n\
                event still=103 set=1 wait=0 exit=5\r\n";
    assert_eq!((code, out.as_str()), (Some(0), want), "{err}");
}

/// 运行时自己的 unix 库要替身里的字符串小函数（ADR 0266）：加密连接（secur32 的 unix 那一半）以前装不上，
/// 拿凭据答 SEC_E_SECPKG_NOT_FOUND。微软文档（Creating a Secure Connection Using Schannel）：拿到凭据答 SEC_E_OK，
/// 握手第一步答 SEC_I_CONTINUE_NEEDED 并给出要发给对方的令牌。第一步在本机生成，不用联网。
/// 带 C 运行库的程序要经运行时 ntdll.dll 自己的启动流程跑，k6 的 ntdll 走不到 kernel32（上面那道），所以和那几道一样要
/// KEAINIE_BASE_PATCHED_NTDLL；tools/base-round/round.sh 每轮拿当时的运行时跑
#[test]
#[ignore = "要能走完 ntdll.dll 自己启动流程的运行时，KEAINIE_BASE_PATCHED_NTDLL 指着它（tools/base-round/round.sh 会带上）"]
fn through_a_patched_ntdll_a_secure_connection_gets_its_first_message() {
    let Some(ntdll) = std::env::var_os("KEAINIE_BASE_PATCHED_NTDLL") else {
        return eprintln!("跳过：没给 KEAINIE_BASE_PATCHED_NTDLL");
    };
    let source = r#"
#define SECURITY_WIN32
#include <windows.h>
#include <security.h>
#include <schannel.h>
#include <stdio.h>
int main(void)
{
    CredHandle cred; CtxtHandle ctx; TimeStamp expiry; SCHANNEL_CRED sc = { 0 };
    SecBuffer buf = { 0, SECBUFFER_TOKEN, NULL }; SecBufferDesc out = { SECBUFFER_VERSION, 1, &buf }; ULONG attrs = 0;
    SECURITY_STATUS got, hello = 0;
    sc.dwVersion = SCHANNEL_CRED_VERSION;
    got = AcquireCredentialsHandleW(NULL, (WCHAR *)UNISP_NAME_W, SECPKG_CRED_OUTBOUND, NULL, &sc, NULL, NULL, &cred, &expiry);
    if (got == SEC_E_OK)
        hello = InitializeSecurityContextW(&cred, NULL, (WCHAR *)L"example.com", ISC_REQ_ALLOCATE_MEMORY | ISC_REQ_CONFIDENTIALITY,
                                           0, 0, NULL, 0, &ctx, &out, &attrs, &expiry);
    printf("credentials=%08lx hello=%08lx token=%s\n", (unsigned long)got, (unsigned long)hello, buf.cbBuffer ? "yes" : "no");
    return 0;
}
"#;
    // 带 C 运行库的程序走运行时 ntdll.dll 自己的启动流程；底座文件夹用这道测试自己的，不碰 ~/.keainie
    let home = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("schannel-home");
    let mut command = Command::new(env!("CARGO_BIN_EXE_keainie-base-static"));
    command.arg("--ntdll-start").arg(ntdll).arg(exe("schannel", source, &["-lsecur32"])).env("KEAINIE_HOME", &home);
    let (exit, out, err) = seen(command.output().unwrap());
    assert_eq!(
        (exit, out.replace('\r', "").as_str()),
        (Some(0), "credentials=00000000 hello=00090312 token=yes\n"),
        "{err}"
    );
    let _ = fs::remove_dir_all(&home);
}

/// 头一回启动真的叫运行时的 dll 登记自己（ADR 0262），种子里的路径要是 Windows 的：真 Windows 上 CLSID 的 InprocServer32 是
/// `C:\Windows\System32\windowscodecs.dll` 这样的。以前 198 处写成 `Z:\<运行时在 Mac 上的文件夹>\…`，程序按完整路径就找不到装着的 dll
#[test]
#[ignore = "要能走完 ntdll.dll 自己启动流程的运行时，KEAINIE_BASE_PATCHED_NTDLL 指着它（tools/base-round/round.sh 会带上）"]
fn through_a_patched_ntdll_the_registered_classes_have_windows_paths() {
    let Some(ntdll) = std::env::var_os("KEAINIE_BASE_PATCHED_NTDLL") else {
        return eprintln!("跳过：没给 KEAINIE_BASE_PATCHED_NTDLL");
    };
    let home = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("registered-home");
    let _ = fs::remove_dir_all(&home);
    let mut command = Command::new(env!("CARGO_BIN_EXE_keainie-base-static"));
    command.arg("--ntdll-start").arg(&ntdll).arg(hello("hello-registered")).env("KEAINIE_HOME", &home);
    let (_, _, err) = seen(command.output().unwrap());
    assert!(!err.contains("没登记上"), "{err}");
    let seed = fs::read(home.join("base").join("runtime-registry.seed")).unwrap();
    let count = |text: &str| {
        let bytes: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
        seed.windows(bytes.len()).filter(|w| *w == bytes).count()
    };
    let mac = PathBuf::from(&ntdll).parent().unwrap().to_string_lossy().replace('/', "\\");
    assert_eq!((count("Z:\\"), count(&mac)), (0, 0));
    assert!(count("C:\\windows\\system32\\windowscodecs.dll") > 0);
    let _ = fs::remove_dir_all(&home);
}

/// .NET 程序、运行时里又没有 Mono：借来的 mscoree 什么都不说、退出码 255，用户只看到「点了没反应」。要说得出缺什么。
/// 只读到 exe 的头就拦下，所以头是手写的（文档「PE Format」：第 15 个数据目录是 CLR 的头），运行时是空架子
#[test]
fn a_dotnet_program_without_mono_says_what_is_missing() {
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("no-mono");
    let _ = fs::remove_dir_all(&root);
    let system = root.join("lib").join("wine").join("x86_64-windows");
    fs::create_dir_all(&system).unwrap();
    fs::write(system.join("ntdll.dll"), "").unwrap();
    let mut pe = vec![0u8; 0x400];
    let mut put = |at: usize, bytes: &[u8]| pe[at..at + bytes.len()].copy_from_slice(bytes);
    put(0, b"MZ");
    put(0x3c, &0x40u32.to_le_bytes());
    put(0x40, b"PE\0\0");
    // 处理器、节数、可选头多长、特征
    put(0x44, &0x8664u16.to_le_bytes());
    put(0x46, &1u16.to_le_bytes());
    put(0x54, &240u16.to_le_bytes());
    put(0x56, &0x22u16.to_le_bytes());
    let optional = 0x58;
    put(optional, &0x20bu16.to_le_bytes());
    put(optional + 24, &0x1_4000_0000u64.to_le_bytes());
    put(optional + 32, &0x1000u32.to_le_bytes());
    put(optional + 36, &0x200u32.to_le_bytes());
    for version in [40, 48] {
        put(optional + version, &6u16.to_le_bytes());
    }
    put(optional + 56, &0x2000u32.to_le_bytes());
    put(optional + 60, &0x200u32.to_le_bytes());
    put(optional + 68, &3u16.to_le_bytes());
    put(optional + 108, &16u32.to_le_bytes());
    let clr = optional + 112 + 14 * 8;
    put(clr, &0x1000u32.to_le_bytes());
    put(clr + 4, &72u32.to_le_bytes());
    let section = optional + 240;
    put(section, b".text");
    for (at, value) in [(8, 0x200u32), (12, 0x1000), (16, 0x200), (20, 0x200), (36, 0x6000_0020)] {
        put(section + at, &value.to_le_bytes());
    }
    let exe = root.join("managed.exe");
    fs::write(&exe, &pe).unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_keainie-base-static"));
    command
        .env("KEAINIE_LANGUAGE", "zh-Hans")
        .arg("--ntdll-start")
        .arg(system.join("ntdll.dll"))
        .arg(&exe)
        .env("KEAINIE_HOME", root.join("home"));
    let (code, out, err) = seen(command.output().unwrap());
    assert_eq!((code, out.as_str()), (Some(126), ""), "{err}");
    assert!(err.contains("没能运行：没有程序要用的 .NET") && err.contains("share/wine/mono"), "{err}");
    fs::remove_dir_all(&root).unwrap();
}
