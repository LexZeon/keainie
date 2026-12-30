// SPDX-License-Identifier: LGPL-2.1-or-later
//! 把 tools/nt-answers 的「单题」源码编成 Mac 程序，直接考底座，逐题和真 Windows 的答案比。文件、管道、终端、子进程都是真的。
//!
//! 有两种考法（ADR 0130）：
//! - 把题目编成 Mac 程序，直接叫底座的规则。没有 Windows 代码，arm64 上也能跑，不算分，只保证规则写对了；
//! - 「单题」：题目编成真的 Windows dll，从真的 ntdll.dll 的入口进来。只有 x86_64 能跑，对了才算分。
#![cfg(target_os = "macos")]

mod answers;

use base_host::calls::{Arguments, Calls};
use base_host::files::{self, MacFile};
use base_host::memory::ProgramMemory;
use base_host::pages::MacPages;
use base_nt::file::{self, File, Write};
use base_nt::handles::{Handle, Handles, Opened, CURRENT_PROCESS, CURRENT_THREAD};
use base_nt::info;
use base_nt::names::{Name, OBJ_CASE_INSENSITIVE, OBJ_OPENIF};
use base_nt::process::{mac_exit_code, Process, ThisProcess};
use base_nt::section::SECTION_ALL_ACCESS;
use base_nt::space;
use base_nt::start::{command_line, fill_peb, Start};
use base_nt::thread::Thread as WindowsThread;
use base_nt::{Host, Memory, Object, Status};
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::io::{Read, Write as _};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::ptr::null_mut;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock};
use std::thread::JoinHandle;

/// 子进程：真的另开一个这个测试程序。Mac 的退出码只有 8 位，完整的由它自己打印出来。
enum TestProcess {
    Ours,
    Child(Mutex<(Child, Option<u32>)>),
}

impl TestProcess {
    /// 等它结束，读出退出码。
    fn wait(child: &mut Child) -> u32 {
        let mut said = String::new();
        child.stdout.as_mut().unwrap().read_to_string(&mut said).unwrap();
        let code = said.rsplit_once(EXIT_MARK).and_then(|(_, c)| u32::from_str_radix(c.trim(), 16).ok());
        let code = code.unwrap_or_else(|| panic!("子进程没说退出码：{said}"));
        assert_eq!(child.wait().unwrap().code(), Some(mac_exit_code(code).into()));
        code
    }
}

impl Process for TestProcess {
    fn is_this_process(&self) -> bool {
        matches!(self, TestProcess::Ours)
    }
    fn this() -> Option<Self> {
        Some(TestProcess::Ours)
    }
    fn end(&self, code: u32) -> Result<(), Status> {
        let TestProcess::Child(child) = self else { unreachable!() };
        let (child, ended) = &mut *child.lock().unwrap();
        if ended.is_some() {
            return Err(Status::PROCESS_IS_TERMINATING);
        }
        child.kill().unwrap();
        child.wait().unwrap();
        *ended = Some(code);
        Ok(())
    }
}

const EXIT_MARK: &str = "Windows 退出码 ";

/// 一条停着不动的线程，直到有人叫它结束。`handle` 是底座里指着它的句柄。
struct Resting {
    handle: Handle,
    ended: Arc<(Mutex<Option<u32>>, Condvar)>,
    thread: Option<JoinHandle<()>>,
}

impl Resting {
    /// 叫它结束，退出码是 `code`（已经结束的不变），等它真的结束。
    fn end(&mut self, code: u32) {
        self.ended.0.lock().unwrap().get_or_insert(code);
        self.ended.1.notify_all();
        if let Some(thread) = self.thread.take() {
            thread.join().unwrap();
        }
    }
}

/// 题目里开的线程。
#[derive(Default)]
struct Threads(Mutex<Vec<Resting>>);

impl ThisProcess for Threads {
    fn end_other_threads(&self, code: u32) {
        for resting in self.0.lock().unwrap().iter_mut() {
            resting.end(code);
        }
    }
    fn exit(&self, code: u32) -> ! {
        assert!(std::env::var_os(CHILD).is_some(), "题目要结束测试程序自己");
        println!("\n{EXIT_MARK}{code:x}");
        std::process::exit(mac_exit_code(code).into())
    }
}

struct TestHost;

impl Host for TestHost {
    type File = MacFile;
    type Process = TestProcess;
    type Pages = MacPages;
}

/// arm64 的 Mac 程序不许用低 4 GB，那里只能放弃低地址。
fn pages() -> MacPages {
    #[cfg(target_arch = "x86_64")]
    return MacPages::new().unwrap();
    #[cfg(not(target_arch = "x86_64"))]
    MacPages::without_low()
}

struct World {
    calls: Arc<Calls<TestHost, Threads>>,
    text: CString,
    pipe_reader: Handle,
    /// 终端的另一头，和到现在为止显示的字
    screen: Option<(std::fs::File, Vec<u8>)>,
    answers: Vec<(String, String)>,
}

impl World {
    fn new() -> World {
        let calls = Arc::new(Calls::new(Threads::default(), pages()));
        calls.watch_faults();
        known_ntdll(&calls);
        // 这里没有真的 PEB：放一个程序拿不到的地址，只看查到的和放的一样（NtQueryInformationProcess/basic_fields）
        calls.set_peb(0x7ffd_e000);
        // 测试文件在 target 里的 tmp 文件夹：target 当 Q: 盘（ADR 0157）
        calls.drives.set(b'Q', test_file().parent().unwrap().parent().unwrap().to_path_buf());
        World { calls, text: CString::default(), pipe_reader: 0, screen: None, answers: Vec::new() }
    }
}

/// 系统启动时放进 `\KnownDlls` 的 ntdll.dll（ADR 0147）。这里的 ntdll 是测试自己的一张表，没有映像，放一块只读的共享内存代替：
/// 题目只问打不打得开（NtOpenSection/known_dll*）。真底座启动时放 ntdll.dll 真的映像（ADR 0184，`Calls::keep_known_image`）。
fn known_ntdll(calls: &Calls<TestHost, Threads>) {
    let (mut handle, size): (Handle, i64) = (0, 0x1000);
    let arguments =
        [&raw mut handle as u64, u64::from(SECTION_ALL_ACCESS), 0, &raw const size as u64, 2, 0x800_0000, 0];
    let create = Calls::<TestHost, Threads>::named("NtCreateSection").unwrap();
    assert_eq!(create(calls, &unsafe { Arguments::new(arguments.as_ptr()) }), Status::SUCCESS);
    calls.keep_known_dll("ntdll.dll", handle).unwrap();
    assert_eq!(calls.handles.close(handle), Status::SUCCESS);
}

/// 题目通过 C 函数指针回来找底座，只能放在全局。几个测试轮流用。
static WORLD: Mutex<Option<World>> = Mutex::new(None);
static TURN: Mutex<()> = Mutex::new(());

/// 排队：这个文件里的测试一个一个跑，轮流用 [`WORLD`]。
fn turn() -> MutexGuard<'static, ()> {
    TURN.lock().unwrap_or_else(|e| e.into_inner())
}

fn with<R>(f: impl FnOnce(&mut World) -> R) -> R {
    f(WORLD.lock().unwrap().as_mut().unwrap())
}

/// 文档「File Security and Access Rights」：通用权限对应哪些文件权限。
fn file_access(desired: u32) -> u32 {
    let generic = [(0x8000_0000, 0x0012_0089), (0x4000_0000, 0x0012_0116), (0x2000_0000, 0x0012_00a0)];
    generic.iter().filter(|(bit, _)| desired & bit != 0).fold(desired & 0x0fff_ffff, |access, (_, more)| access | more)
}
const EVENT_ALL_ACCESS: u32 = 0x001f_0003;

/// 把参数连成一排，和从 ntdll.dll 的入口进来时一样。
fn call(name: &str, arguments: &[u64]) -> i32 {
    let calls = with(|w| w.calls.clone());
    let handler = Calls::<TestHost, Threads>::named(name).unwrap();
    handler(&calls, &unsafe { Arguments::new(arguments.as_ptr()) }).0 as i32
}
extern "efiapi" fn nt_close(h: Handle) -> i32 {
    call("NtClose", &[h as u64])
}
/// 32 位的参数在 8 个字节里只占一半，另一半是什么都有可能。
const JUNK: u64 = 0x5a5a_5a5a_0000_0000;
#[allow(clippy::too_many_arguments)]
extern "efiapi" fn nt_write_file(
    file: Handle,
    event: Handle,
    apc: u64,
    apc_context: u64,
    io_status_block: u64,
    data: u64,
    length: u32,
    byte_offset: u64,
    key: u64,
) -> i32 {
    let length = JUNK | u64::from(length);
    call("NtWriteFile", &[file as u64, event as u64, apc, apc_context, io_status_block, data, length, byte_offset, key])
}
#[allow(clippy::too_many_arguments)]
extern "efiapi" fn nt_read_file(
    file: Handle,
    event: Handle,
    apc: u64,
    apc_context: u64,
    io_status_block: u64,
    buffer: u64,
    length: u32,
    byte_offset: u64,
    key: u64,
) -> i32 {
    let length = JUNK | u64::from(length);
    call(
        "NtReadFile",
        &[file as u64, event as u64, apc, apc_context, io_status_block, buffer, length, byte_offset, key],
    )
}
#[allow(clippy::too_many_arguments)]
extern "efiapi" fn nt_create_named_pipe_file(
    handle: u64,
    access: u32,
    attributes: u64,
    io_status_block: u64,
    share: u32,
    disposition: u32,
    options: u32,
    pipe_type: u32,
    read_mode: u32,
    completion: u32,
    most: u32,
    inbound: u32,
    outbound: u32,
    timeout: u64,
) -> i32 {
    let junk = |n: u32| JUNK | u64::from(n);
    let numbers = [share, disposition, options, pipe_type, read_mode, completion, most, inbound, outbound].map(junk);
    let mut all = vec![handle, junk(access), attributes, io_status_block];
    all.extend(numbers);
    all.push(timeout);
    call("NtCreateNamedPipeFile", &all)
}
extern "efiapi" fn nt_terminate_process(process: Handle, code: u32) -> i32 {
    call("NtTerminateProcess", &[process as u64, JUNK | u64::from(code)])
}
extern "efiapi" fn nt_allocate(process: Handle, base: u64, zero: u64, size: u64, kind: u32, protect: u32) -> i32 {
    let [kind, protect] = [kind, protect].map(|v| JUNK | u64::from(v));
    call("NtAllocateVirtualMemory", &[process as u64, base, zero, size, kind, protect])
}
extern "efiapi" fn nt_free(process: Handle, base: u64, size: u64, kind: u32) -> i32 {
    call("NtFreeVirtualMemory", &[process as u64, base, size, JUNK | u64::from(kind)])
}
extern "efiapi" fn nt_protect(process: Handle, base: u64, size: u64, protect: u32, old: u64) -> i32 {
    call("NtProtectVirtualMemory", &[process as u64, base, size, JUNK | u64::from(protect), old])
}
extern "efiapi" fn nt_query(process: Handle, at: u64, class: u32, buffer: u64, size: u64, got: u64) -> i32 {
    call("NtQueryVirtualMemory", &[process as u64, at, JUNK | u64::from(class), buffer, size, got])
}
extern "efiapi" fn nt_create_section(
    to: u64,
    access: u32,
    attributes: u64,
    size: u64,
    protect: u32,
    kind: u32,
    file: Handle,
) -> i32 {
    let [access, protect, kind] = [access, protect, kind].map(|v| JUNK | u64::from(v));
    call("NtCreateSection", &[to, access, attributes, size, protect, kind, file as u64])
}
#[allow(clippy::too_many_arguments)]
extern "efiapi" fn nt_map_view(
    section: Handle,
    process: Handle,
    base: u64,
    zero: u64,
    commit: u64,
    offset: u64,
    size: u64,
    inherit: u32,
    kind: u32,
    protect: u32,
) -> i32 {
    let [inherit, kind, protect] = [inherit, kind, protect].map(|v| JUNK | u64::from(v));
    let arguments = [section as u64, process as u64, base, zero, commit, offset, size, inherit, kind, protect];
    call("NtMapViewOfSection", &arguments)
}
extern "efiapi" fn nt_unmap_view(process: Handle, at: u64) -> i32 {
    call("NtUnmapViewOfSection", &[process as u64, at])
}
extern "efiapi" fn nt_query_section(section: Handle, class: u32, buffer: u64, size: u64, got: u64) -> i32 {
    call("NtQuerySection", &[section as u64, JUNK | u64::from(class), buffer, size, got])
}

extern "efiapi" fn nt_open_directory(handle: u64, access: u32, attributes: u64) -> i32 {
    call("NtOpenDirectoryObject", &[handle, JUNK | u64::from(access), attributes])
}
extern "efiapi" fn nt_open_section(handle: u64, access: u32, attributes: u64) -> i32 {
    call("NtOpenSection", &[handle, JUNK | u64::from(access), attributes])
}
extern "efiapi" fn nt_open_symbolic_link(handle: u64, access: u32, attributes: u64) -> i32 {
    call("NtOpenSymbolicLinkObject", &[handle, JUNK | u64::from(access), attributes])
}
/// 文档「ZwQuerySymbolicLinkObject」：句柄、放目标的 UNICODE_STRING、实际多长放在哪
extern "efiapi" fn nt_query_symbolic_link(handle: Handle, target: u64, returned: u64) -> i32 {
    call("NtQuerySymbolicLinkObject", &[handle as u64, target, returned])
}

/// 文档「NtQueryInformationProcess」「NtQuerySystemInformation」「NtQuerySystemTime」：查什么是 32 位的，长度是 ULONG
extern "efiapi" fn nt_query_process(process: Handle, class: u32, buffer: u64, size: u32, need: u64) -> i32 {
    call("NtQueryInformationProcess", &[process as u64, JUNK | u64::from(class), buffer, JUNK | u64::from(size), need])
}
/// 文档「NtQueryInformationFile」「NtSetInformationFile」：句柄、IOSB、放在哪（从哪拿）、多大、查（设）什么；后两个是 32 位的
extern "efiapi" fn nt_query_information_file(
    file: Handle,
    io_status_block: u64,
    buffer: u64,
    size: u32,
    class: u32,
) -> i32 {
    let arguments = [file as u64, io_status_block, buffer, JUNK | u64::from(size), JUNK | u64::from(class)];
    call("NtQueryInformationFile", &arguments)
}
/// 文档「NtQueryDirectoryFile」：句柄、事件、APC、APC 上下文、IOSB、放在哪、长度、第几类、只要一条、查找条件、重来
#[allow(clippy::too_many_arguments)]
extern "efiapi" fn nt_query_directory_file(
    file: Handle,
    event: Handle,
    apc: u64,
    context: u64,
    io_status_block: u64,
    buffer: u64,
    length: u32,
    class: u32,
    single: u8,
    mask: u64,
    restart: u8,
) -> i32 {
    let arguments = [
        file as u64,
        event as u64,
        apc,
        context,
        io_status_block,
        buffer,
        JUNK | u64::from(length),
        JUNK | u64::from(class),
        JUNK | u64::from(single),
        mask,
        JUNK | u64::from(restart),
    ];
    call("NtQueryDirectoryFile", &arguments)
}
extern "efiapi" fn nt_set_information_file(
    file: Handle,
    io_status_block: u64,
    buffer: u64,
    size: u32,
    class: u32,
) -> i32 {
    let arguments = [file as u64, io_status_block, buffer, JUNK | u64::from(size), JUNK | u64::from(class)];
    call("NtSetInformationFile", &arguments)
}
/// 文档「NtFsControlFile」：10 个参数，控制码和两个长度是 32 位的
#[allow(clippy::too_many_arguments)]
extern "efiapi" fn nt_fs_control_file(
    file: Handle,
    event: Handle,
    apc: u64,
    apc_context: u64,
    io_status_block: u64,
    code: u32,
    input: u64,
    input_length: u32,
    output: u64,
    output_length: u32,
) -> i32 {
    let arguments = [
        file as u64,
        event as u64,
        apc,
        apc_context,
        io_status_block,
        JUNK | u64::from(code),
        input,
        JUNK | u64::from(input_length),
        output,
        JUNK | u64::from(output_length),
    ];
    call("NtFsControlFile", &arguments)
}
/// 文档「KeDelayExecutionThread」的后两个：能不能被叫醒（BOOLEAN）、放睡多久的地方
extern "efiapi" fn nt_delay_execution(alertable: u8, interval: u64) -> i32 {
    call("NtDelayExecution", &[JUNK | u64::from(alertable), interval])
}
/// 文档「NtQueryObject」：句柄、类、放在哪、多大（ULONG，高 32 位放垃圾）、实际多大放在哪
extern "efiapi" fn nt_query_object(handle: Handle, class: u32, at: u64, length: u32, returned: u64) -> i32 {
    call("NtQueryObject", &[handle as u64, JUNK | u64::from(class), at, JUNK | u64::from(length), returned])
}
/// 和 NtQueryObject 的前 4 个一样
extern "efiapi" fn nt_set_information_object(handle: Handle, class: u32, at: u64, length: u32) -> i32 {
    call("NtSetInformationObject", &[handle as u64, JUNK | u64::from(class), at, JUNK | u64::from(length)])
}
/// 文档「NtWaitForSingleObject」：句柄、能不能被叫醒（BOOLEAN）、放超时的地方
extern "efiapi" fn nt_wait_for_single_object(handle: Handle, alertable: u8, timeout: u64) -> i32 {
    call("NtWaitForSingleObject", &[handle as u64, JUNK | u64::from(alertable), timeout])
}
extern "efiapi" fn nt_query_system(class: u32, buffer: u64, size: u32, need: u64) -> i32 {
    call("NtQuerySystemInformation", &[JUNK | u64::from(class), buffer, JUNK | u64::from(size), need])
}
/// 文档「NtOpenProcess」：放句柄的地方、要的权限（32 位）、OBJECT_ATTRIBUTES、CLIENT_ID
extern "efiapi" fn nt_open_process(handle: u64, access: u32, attributes: u64, client: u64) -> i32 {
    call("NtOpenProcess", &[handle, JUNK | u64::from(access), attributes, client])
}
/// 文档「ReadProcessMemory」：进程、从哪读、放在哪、多少、读了多少放在哪
extern "efiapi" fn nt_read_virtual_memory(process: Handle, from: u64, to: u64, size: u64, done: u64) -> i32 {
    call("NtReadVirtualMemory", &[process as u64, from, to, size, done])
}
extern "efiapi" fn nt_query_thread(thread: Handle, class: u32, buffer: u64, size: u32, need: u64) -> i32 {
    call("NtQueryInformationThread", &[thread as u64, JUNK | u64::from(class), buffer, JUNK | u64::from(size), need])
}
extern "efiapi" fn nt_query_token(token: Handle, class: u32, buffer: u64, size: u32, need: u64) -> i32 {
    call("NtQueryInformationToken", &[token as u64, JUNK | u64::from(class), buffer, JUNK | u64::from(size), need])
}
extern "efiapi" fn nt_open_process_token(process: Handle, access: u32, handle: u64) -> i32 {
    call("NtOpenProcessToken", &[process as u64, JUNK | u64::from(access), handle])
}
extern "efiapi" fn nt_open_process_token_ex(process: Handle, access: u32, attributes: u32, handle: u64) -> i32 {
    call("NtOpenProcessTokenEx", &[process as u64, JUNK | u64::from(access), JUNK | u64::from(attributes), handle])
}
extern "efiapi" fn nt_query_volume(file: Handle, iosb: u64, buffer: u64, size: u32, class: u32) -> i32 {
    call("NtQueryVolumeInformationFile", &[file as u64, iosb, buffer, JUNK | u64::from(size), JUNK | u64::from(class)])
}
extern "efiapi" fn nt_open_file(handle: u64, access: u64, attributes: u64, iosb: u64, share: u64, options: u64) -> i32 {
    call("NtOpenFile", &[handle, access, attributes, iosb, share, options])
}
#[allow(clippy::too_many_arguments)]
extern "efiapi" fn nt_create_file(
    handle: u64,
    access: u32,
    attributes: u64,
    iosb: u64,
    size: u64,
    file_attributes: u32,
    share: u32,
    disposition: u32,
    options: u32,
    ea: u64,
    ea_length: u32,
) -> i32 {
    let [access, file_attributes, share, disposition, options, ea_length] =
        [access, file_attributes, share, disposition, options, ea_length].map(|v| JUNK | u64::from(v));
    call(
        "NtCreateFile",
        &[handle, access, attributes, iosb, size, file_attributes, share, disposition, options, ea, ea_length],
    )
}
extern "efiapi" fn nt_duplicate_object(
    source_process: u64,
    source: u64,
    target_process: u64,
    target: u64,
    access: u32,
    attributes: u32,
    options: u32,
) -> i32 {
    let [access, attributes, options] = [access, attributes, options].map(|v| JUNK | u64::from(v));
    call("NtDuplicateObject", &[source_process, source, target_process, target, access, attributes, options])
}
extern "efiapi" fn nt_create_event(handle: u64, access: u32, attributes: u64, kind: u32, initial: u8) -> i32 {
    let [access, kind] = [access, kind].map(|v| JUNK | u64::from(v));
    call("NtCreateEvent", &[handle, access, attributes, kind, JUNK | u64::from(initial)])
}
extern "efiapi" fn nt_query_attributes(attributes: u64, buffer: u64) -> i32 {
    call("NtQueryAttributesFile", &[attributes, buffer])
}
extern "efiapi" fn nt_query_system_time(time: u64) -> i32 {
    call("NtQuerySystemTime", &[time])
}

extern "efiapi" fn nt_query_performance_counter(counter: u64, frequency: u64) -> i32 {
    call("NtQueryPerformanceCounter", &[counter, frequency])
}

extern "C" {
    fn vsnprintf();
    fn dlopen(path: *const c_char, mode: c_int) -> *mut c_void;
    fn dlsym(library: *mut c_void, name: *const c_char) -> *mut c_void;
}

extern "efiapi" fn ntdll(name: *const c_char) -> *const c_void {
    on_mac(|| match unsafe { CStr::from_ptr(name) }.to_str().unwrap() {
        #[cfg(target_arch = "x86_64")]
        name if real::now() => real::ntdll(name),
        "NtClose" => nt_close as *const c_void,
        "NtWriteFile" => nt_write_file as *const c_void,
        "NtReadFile" => nt_read_file as *const c_void,
        "NtQueryInformationFile" => nt_query_information_file as *const c_void,
        "NtQueryDirectoryFile" => nt_query_directory_file as *const c_void,
        "NtSetInformationFile" => nt_set_information_file as *const c_void,
        "NtWaitForSingleObject" => nt_wait_for_single_object as *const c_void,
        "NtFsControlFile" => nt_fs_control_file as *const c_void,
        "NtDelayExecution" => nt_delay_execution as *const c_void,
        "NtQueryObject" => nt_query_object as *const c_void,
        "NtSetInformationObject" => nt_set_information_object as *const c_void,
        "NtCreateNamedPipeFile" => nt_create_named_pipe_file as *const c_void,
        "NtTerminateProcess" => nt_terminate_process as *const c_void,
        "NtAllocateVirtualMemory" => nt_allocate as *const c_void,
        "NtFreeVirtualMemory" => nt_free as *const c_void,
        "NtProtectVirtualMemory" => nt_protect as *const c_void,
        "NtQueryVirtualMemory" => nt_query as *const c_void,
        "NtCreateSection" => nt_create_section as *const c_void,
        "NtMapViewOfSection" => nt_map_view as *const c_void,
        "NtUnmapViewOfSection" => nt_unmap_view as *const c_void,
        "NtQuerySection" => nt_query_section as *const c_void,
        "NtOpenDirectoryObject" => nt_open_directory as *const c_void,
        "NtOpenSection" => nt_open_section as *const c_void,
        "NtOpenSymbolicLinkObject" => nt_open_symbolic_link as *const c_void,
        "NtQuerySymbolicLinkObject" => nt_query_symbolic_link as *const c_void,
        "NtQueryInformationProcess" => nt_query_process as *const c_void,
        "NtQuerySystemInformation" => nt_query_system as *const c_void,
        "NtOpenProcess" => nt_open_process as *const c_void,
        "NtReadVirtualMemory" => nt_read_virtual_memory as *const c_void,
        "NtQuerySystemTime" => nt_query_system_time as *const c_void,
        "NtQueryPerformanceCounter" => nt_query_performance_counter as *const c_void,
        "NtQueryInformationThread" => nt_query_thread as *const c_void,
        "NtQueryInformationToken" => nt_query_token as *const c_void,
        "NtOpenProcessToken" => nt_open_process_token as *const c_void,
        "NtOpenProcessTokenEx" => nt_open_process_token_ex as *const c_void,
        "NtQueryVolumeInformationFile" => nt_query_volume as *const c_void,
        "NtQueryAttributesFile" => nt_query_attributes as *const c_void,
        "NtOpenFile" => nt_open_file as *const c_void,
        "NtCreateFile" => nt_create_file as *const c_void,
        "NtCreateEvent" => nt_create_event as *const c_void,
        "NtDuplicateObject" => nt_duplicate_object as *const c_void,
        "_vsnprintf" => vsnprintf as *const c_void,
        other => panic!("题目要用 {other}，测试没准备"),
    })
}
extern "efiapi" fn answer(question: *const c_char, answer: *const c_char) {
    on_mac(|| {
        let [question, answer] = [question, answer].map(|s| unsafe { CStr::from_ptr(s) }.to_str().unwrap().to_string());
        with(|w| w.answers.push((question, answer)));
    })
}
extern "efiapi" fn new_handle() -> Handle {
    on_mac(|| with(|w| w.calls.handles.insert(Object::Event(Arc::default()), EVENT_ALL_ACCESS)))
}
extern "efiapi" fn protect_handle(h: Handle, on: c_int) {
    on_mac(|| {
        with(|w| w.calls.handles.protect_from_close(h, on != 0)).unwrap();
    })
}
extern "efiapi" fn handle_is_open(h: Handle) -> c_int {
    on_mac(|| with(|w| w.calls.handles.get(h).is_ok()).into())
}
/// 探针里是 WaitForSingleObject(h, 0)：句柄不对、不是事件、没有 SYNCHRONIZE 权限都等不了，答 0（NtDuplicateObject/no_access）
extern "efiapi" fn event_is_set(h: Handle) -> c_int {
    const SYNCHRONIZE: u32 = 0x10_0000;
    on_mac(|| match with(|w| w.calls.handles.get(h)) {
        Ok(Opened { object: Object::Event(e), access }) if access & SYNCHRONIZE != 0 => e.is_set().into(),
        _ => 0,
    })
}
extern "efiapi" fn weaker_handle(h: Handle, access: u32) -> Handle {
    on_mac(|| {
        with(|w| {
            let object = match h {
                CURRENT_PROCESS => Object::Process(Arc::new(TestProcess::Ours)),
                CURRENT_THREAD => Object::Thread(WindowsThread::current().unwrap()),
                h => w.calls.handles.get(h).unwrap().object,
            };
            w.calls.handles.insert(object, access)
        })
    })
}
fn test_file() -> PathBuf {
    Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("w-{}.txt", std::process::id()))
}
extern "efiapi" fn set_file(text: *const c_char) {
    on_mac(|| {
        std::fs::write(test_file(), unsafe { CStr::from_ptr(text) }.to_bytes()).unwrap();
    })
}
fn insert(fd: impl Into<OwnedFd>, keeps_position: bool, access: u32) -> Handle {
    const SYNCHRONIZE: u32 = 0x0010_0000;
    let file = Arc::new(files::wrap(fd.into(), keeps_position).unwrap());
    with(|w| w.calls.handles.insert(Object::File(file), file_access(access | SYNCHRONIZE)))
}
const READ: u32 = 0x8000_0000;
const WRITE: u32 = 0x4000_0000;

extern "efiapi" fn open_file(access: u32, keeps_position: c_int) -> Handle {
    on_mac(|| {
        let file = std::fs::File::options().read(true).write(true).open(test_file()).unwrap();
        insert(file, keeps_position != 0, access)
    })
}
/// 一个新文件，打开以后就不要名字了。
extern "efiapi" fn new_image(bytes: *const u8, size: u32, access: u32) -> Handle {
    on_mac(|| {
        let path = test_file().with_extension("dll");
        let mut file = std::fs::File::options().read(true).write(true).create(true).truncate(true).open(&path).unwrap();
        std::fs::remove_file(path).unwrap();
        file.write_all(unsafe { std::slice::from_raw_parts(bytes, size as usize) }).unwrap();
        insert(file, true, access)
    })
}
fn file_of(h: Handle) -> Arc<File<MacFile>> {
    match with(|w| w.calls.handles.get(h)).unwrap().object {
        Object::File(f) => f,
        _ => panic!("这不是文件"),
    }
}
/// 给题目看的字。下一次叫之前都有效。
fn show(text: Vec<u8>) -> *const c_char {
    with(|w| {
        w.text = CString::new(text).unwrap();
        w.text.as_ptr()
    })
}
extern "efiapi" fn file_text() -> *const c_char {
    on_mac(|| show(std::fs::read(test_file()).unwrap().into_iter().map(|b| if b == 0 { b'.' } else { b }).collect()))
}
/// 真 Windows 上从 kernel32 的 SetFilePointerEx（挪 0、从当前位置算）看：先查当前位置、再设回去
/// （Wine 的 kernelbase 也这样，两个调用见 ADR 0177），有一步不行就算 -1
extern "efiapi" fn file_position(h: Handle) -> i64 {
    on_mac(|| {
        const POSITION: u32 = 14;
        let (mut io, mut at) = ([0u64; 2], 0i64);
        let arguments = [h as u64, io.as_mut_ptr() as u64, &raw mut at as u64, JUNK | 8, JUNK | u64::from(POSITION)];
        let ok = call("NtQueryInformationFile", &arguments) == 0 && call("NtSetInformationFile", &arguments) == 0;
        if ok {
            at
        } else {
            -1
        }
    })
}

/// 把现在有的都读出来，没有就算了。
fn read_now(from: &mut std::fs::File) -> Vec<u8> {
    unsafe { libc::fcntl(from.as_raw_fd(), libc::F_SETFL, libc::O_NONBLOCK) };
    let mut all = Vec::new();
    let _ = from.read_to_end(&mut all);
    all
}
/// 照借来的 kernelbase 的 CreatePipe（大小给 0）调底座：`NtCreateNamedPipeFile` 建读的一头，单向、字节、1 个实例、
/// 两个配额都是 4096（所以第 5 类的分配量是 0x2000，NtQueryInformationFile/standard_pipe），同步、默认超时 50 毫秒；
/// 再 `NtOpenFile` 打开写的一头。两头在底座里是一对 Mac 套接字（ADR 0173）
extern "efiapi" fn open_pipe() -> Handle {
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    const SYNCHRONIZE: u64 = 0x10_0000;
    const SYNC_IO: u64 = 0x20;
    on_mac(|| {
        let number = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let text: Vec<u16> =
            format!(r"\??\pipe\keainie-questions.{:08x}.{number:08x}", std::process::id()).encode_utf16().collect();
        let string = UnicodeString::new(&text);
        let attributes = ObjectAttributes::new(0, &string, OBJ_CASE_INSENSITIVE);
        let (mut reader, mut writer, mut io, timeout): (Handle, Handle, [u64; 2], i64) = (0, 0, [0; 2], -500_000);
        let read_end = u64::from(READ) | 0x100 | SYNCHRONIZE;
        let arguments = [
            &raw mut reader as u64,
            read_end,
            &raw const attributes as u64,
            &raw mut io as u64,
            2,
            3,
            SYNC_IO,
            0,
            0,
            0,
            1,
            4096,
            4096,
            &raw const timeout as u64,
        ];
        assert_eq!(call("NtCreateNamedPipeFile", &arguments), 0);
        let write_end = u64::from(WRITE) | 0x80 | SYNCHRONIZE;
        let arguments =
            [&raw mut writer as u64, write_end, &raw const attributes as u64, &raw mut io as u64, 0, SYNC_IO | 0x40];
        assert_eq!(call("NtOpenFile", &arguments), 0);
        with(|w| w.pipe_reader = reader);
        writer
    })
}
extern "efiapi" fn pipe_reader() -> Handle {
    on_mac(|| with(|w| w.pipe_reader))
}
extern "efiapi" fn pipe_text() -> *const c_char {
    on_mac(|| {
        let reader = unsafe { libc::dup(file_of(pipe_reader()).storage().as_raw_fd()) };
        show(read_now(&mut unsafe { std::fs::File::from_raw_fd(reader) }))
    })
}
fn new_terminal() -> (std::fs::File, OwnedFd) {
    let (mut screen, mut program) = (0, 0);
    assert_eq!(unsafe { libc::openpty(&mut screen, &mut program, null_mut(), null_mut(), null_mut()) }, 0);
    unsafe { (std::fs::File::from_raw_fd(screen), OwnedFd::from_raw_fd(program)) }
}
extern "efiapi" fn open_console() -> Handle {
    on_mac(|| {
        let (screen, program) = new_terminal();
        with(|w| w.screen = Some((screen, Vec::new())));
        insert(program, true, READ | WRITE)
    })
}
extern "efiapi" fn console_text(_: Handle) -> *const c_char {
    on_mac(|| {
        show(with(|w| {
            let (screen, text) = w.screen.as_mut().unwrap();
            text.extend(read_now(screen));
            text.clone()
        }))
    })
}
extern "efiapi" fn half_readable() -> *const u8 {
    on_mac(|| {
        static END: OnceLock<usize> = OnceLock::new();
        let end = *END.get_or_init(|| unsafe {
            let page = libc::sysconf(libc::_SC_PAGESIZE) as usize;
            let flags = libc::MAP_PRIVATE | libc::MAP_ANON;
            let start = libc::mmap(null_mut(), page * 2, libc::PROT_READ | libc::PROT_WRITE, flags, -1, 0);
            assert_ne!(start, libc::MAP_FAILED);
            // 后一页不还给系统，免得别人申请到，又能读了
            assert_eq!(libc::mprotect(start.add(page), page, libc::PROT_NONE), 0);
            let end = start.cast::<u8>().add(page);
            end.sub(4).copy_from(b"half".as_ptr(), 4);
            end as usize
        });
        (end - 4) as *const u8
    })
}

extern "efiapi" fn start_child(what: c_int) -> Handle {
    on_mac(|| {
        const PROCESS_ALL_ACCESS: u32 = 0x001f_ffff;
        let child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "child_process", "--ignored", "--nocapture"])
            .env(CHILD, what.to_string())
            .envs(real_child().map(|on| (REAL, on)))
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let process = Arc::new(TestProcess::Child(Mutex::new((child, None))));
        with(|w| w.calls.handles.insert(Object::Process(process), PROCESS_ALL_ACCESS))
    })
}
extern "efiapi" fn exit_code(h: Handle) -> u32 {
    on_mac(|| {
        let Object::Process(p) = with(|w| w.calls.handles.get(h)).unwrap().object else { panic!("这不是进程") };
        let TestProcess::Child(child) = &*p else { panic!("这是自己") };
        let (child, ended) = &mut *child.lock().unwrap();
        *ended.get_or_insert_with(|| TestProcess::wait(child))
    })
}
extern "efiapi" fn rest() {
    on_mac(|| {
        std::thread::sleep(std::time::Duration::from_secs(60));
    })
}
/// 题目不把线程句柄交给系统调用，所以这里给的只是第几条。
extern "efiapi" fn start_thread() -> Handle {
    on_mac(|| {
        let ended = Arc::new((Mutex::new(None), Condvar::new()));
        let thread = std::thread::spawn({
            let ended = ended.clone();
            move || drop(ended.1.wait_while(ended.0.lock().unwrap(), |e| e.is_none()).unwrap())
        });
        with(|w| {
            let object = Object::Thread(Arc::new(WindowsThread::new(THREAD_START)));
            let handle = w.calls.handles.insert(object, base_nt::thread::THREAD_ALL_ACCESS);
            w.calls.this.0.lock().unwrap().push(Resting { handle, ended, thread: Some(thread) });
            handle
        })
    })
}
/// 题目开的线程「从哪开始跑」：底座的测试里没有 Windows 代码，记一个程序拿不到的地址，只看查到的和记的一样
const THREAD_START: u64 = 0x7ffd_a000;
fn resting<T>(w: &World, handle: Handle, what: impl FnOnce(&mut Resting) -> T) -> T {
    let mut threads = w.calls.this.0.lock().unwrap();
    what(threads.iter_mut().find(|r| r.handle == handle).expect("不是题目开的线程"))
}
extern "efiapi" fn thread_start_address() -> u64 {
    THREAD_START
}
/// 照 probe.c：线程自己返回 3
/// 测试里的「exe 入口」：底座把它记成主线程从哪开始跑
const EXE_ENTRY: u64 = 0x1_4000_1000;
extern "efiapi" fn exe_entry() -> u64 {
    EXE_ENTRY
}
/// 测试文件的 NT 路径：target 当 Q: 盘（ADR 0157）
extern "efiapi" fn test_path() -> *const c_char {
    static PATH: std::sync::OnceLock<std::ffi::CString> = std::sync::OnceLock::new();
    let file = test_file();
    let folder = file.parent().unwrap().file_name().unwrap().to_str().unwrap().to_string();
    let name = file.file_name().unwrap().to_str().unwrap().to_string();
    PATH.get_or_init(|| std::ffi::CString::new(format!(r"\??\Q:\{folder}\{name}")).unwrap()).as_ptr()
}
/// NUL 设备：Mac 的 /dev/null
extern "efiapi" fn open_nul() -> Handle {
    on_mac(|| insert(std::fs::File::options().read(true).write(true).open("/dev/null").unwrap(), true, READ | WRITE))
}
/// 这个进程的令牌，只准这些操作
extern "efiapi" fn process_token(access: u32) -> Handle {
    on_mac(|| with(|w| w.calls.handles.insert(Object::Token(Arc::clone(&w.calls.token)), access)))
}
extern "efiapi" fn end_thread(which: Handle) {
    on_mac(|| with(|w| resting(w, which, |r| r.end(3))))
}
extern "efiapi" fn thread_exit_code(which: Handle) -> u32 {
    on_mac(|| {
        let ended = with(|w| resting(w, which, |r| r.ended.clone()));
        let code = ended.0.lock().unwrap();
        code.expect("线程还没结束")
    })
}

/// 名字空间的题（q_names.h、q_link.h）的准备动作。底座的会话号是 1（names.rs 的 `SESSION`，ADR 0185），
/// 「Local\」的名字在会话的 BaseNamedObjects 里。
const NAMED_OBJECTS: &CStr = c"\\Sessions\\1\\BaseNamedObjects";
extern "efiapi" fn named_objects() -> *const c_char {
    NAMED_OBJECTS.as_ptr()
}
fn named(name: *const c_char) -> String {
    format!("{}\\{}", NAMED_OBJECTS.to_str().unwrap(), unsafe { CStr::from_ptr(name) }.to_str().unwrap())
}
/// 照 kernelbase 的 CreateFileMapping 那样，带 OBJ_OPENIF 调底座的 `NtCreateSection`：4 KB、能读能写
extern "efiapi" fn named_section(name: *const c_char) -> Handle {
    on_mac(|| {
        let text: Vec<u16> = named(name).encode_utf16().collect();
        let string = UnicodeString::new(&text);
        let attributes = ObjectAttributes::new(0, &string, OBJ_CASE_INSENSITIVE | OBJ_OPENIF);
        let (mut handle, size): (Handle, i64) = (0, 0x1000);
        let arguments = [
            &raw mut handle as u64,
            u64::from(SECTION_ALL_ACCESS),
            &raw const attributes as u64,
            &raw const size as u64,
            4,
            0x800_0000,
            0,
        ];
        assert_eq!(call("NtCreateSection", &arguments), 0);
        handle
    })
}
/// 事件还不能带名字建（`NtCreateEvent` 还没写），由跑题的直接放进名字空间，和 new_handle 一样
extern "efiapi" fn named_event(name: *const c_char) -> Handle {
    on_mac(|| {
        let name = Name::absolute(&named(name), OBJ_CASE_INSENSITIVE);
        let event = Object::Event(Arc::default());
        with(|w| w.calls.names.insert(&w.calls.handles, &name, event, EVENT_ALL_ACCESS)).unwrap().0
    })
}

/// 程序给的 UNICODE_STRING、OBJECT_ATTRIBUTES（文档「OBJECT_ATTRIBUTES structure」），Mac 上的排法和 64 位 Windows 一样。
#[repr(C)]
struct UnicodeString {
    length: u16,
    maximum: u16,
    buffer: *const u16,
}
impl UnicodeString {
    fn new(text: &[u16]) -> UnicodeString {
        let length = u16::try_from(text.len() * 2).unwrap();
        UnicodeString { length, maximum: length, buffer: text.as_ptr() }
    }
}
#[repr(C)]
struct ObjectAttributes {
    length: u32,
    root: Handle,
    name: *const UnicodeString,
    attributes: u32,
    security: *const c_void,
    quality: *const c_void,
}
impl ObjectAttributes {
    fn new(root: Handle, name: *const UnicodeString, attributes: u32) -> ObjectAttributes {
        let length = size_of::<ObjectAttributes>() as u32;
        ObjectAttributes { length, root, name, attributes, security: std::ptr::null(), quality: std::ptr::null() }
    }
}

/// 顺序和 tools/nt-answers/host.h 的 `struct host` 一样。
#[repr(C)]
struct HostTable {
    ntdll: extern "efiapi" fn(*const c_char) -> *const c_void,
    answer: extern "efiapi" fn(*const c_char, *const c_char),
    new_handle: extern "efiapi" fn() -> Handle,
    protect_handle: extern "efiapi" fn(Handle, c_int),
    handle_is_open: extern "efiapi" fn(Handle) -> c_int,
    event_is_set: extern "efiapi" fn(Handle) -> c_int,
    weaker_handle: extern "efiapi" fn(Handle, u32) -> Handle,
    set_file: extern "efiapi" fn(*const c_char),
    open_file: extern "efiapi" fn(u32, c_int) -> Handle,
    file_text: extern "efiapi" fn() -> *const c_char,
    file_position: extern "efiapi" fn(Handle) -> i64,
    start_child: extern "efiapi" fn(c_int) -> Handle,
    exit_code: extern "efiapi" fn(Handle) -> u32,
    rest: extern "efiapi" fn(),
    start_thread: extern "efiapi" fn() -> Handle,
    thread_exit_code: extern "efiapi" fn(Handle) -> u32,
    open_pipe: extern "efiapi" fn() -> Handle,
    pipe_reader: extern "efiapi" fn() -> Handle,
    pipe_text: extern "efiapi" fn() -> *const c_char,
    open_console: extern "efiapi" fn() -> Handle,
    console_text: extern "efiapi" fn(Handle) -> *const c_char,
    half_readable: extern "efiapi" fn() -> *const u8,
    new_image: extern "efiapi" fn(*const u8, u32, u32) -> Handle,
    named_objects: extern "efiapi" fn() -> *const c_char,
    named_section: extern "efiapi" fn(*const c_char) -> Handle,
    named_event: extern "efiapi" fn(*const c_char) -> Handle,
    process_facts: extern "efiapi" fn(*mut u64),
    system_facts: extern "efiapi" fn(*mut u64),
    file_time: extern "efiapi" fn() -> i64,
    wait_ms: extern "efiapi" fn(u32),
    thread_start_address: extern "efiapi" fn() -> u64,
    end_thread: extern "efiapi" fn(Handle),
    exe_entry: extern "efiapi" fn() -> u64,
    process_token: extern "efiapi" fn(u32) -> Handle,
    test_path: extern "efiapi" fn() -> *const c_char,
    open_nul: extern "efiapi" fn() -> Handle,
}

static HOST: HostTable = HostTable {
    ntdll,
    answer,
    new_handle,
    protect_handle,
    handle_is_open,
    event_is_set,
    weaker_handle,
    set_file,
    open_file,
    file_text,
    file_position,
    start_child,
    exit_code,
    rest,
    start_thread,
    thread_exit_code,
    open_pipe,
    pipe_reader,
    pipe_text,
    open_console,
    console_text,
    half_readable,
    new_image,
    named_objects,
    named_section,
    named_event,
    process_facts,
    system_facts,
    file_time,
    wait_ms,
    thread_start_address,
    end_thread,
    exe_entry,
    process_token,
    test_path,
    open_nul,
};

/// 这个进程：PEB 在哪、进程号、处理器掩码、基本优先级。真 Windows 上从 kernel32 看（tools/nt-answers/probe.c），这里是底座定的
extern "efiapi" fn process_facts(out: *mut u64) {
    on_mac(|| {
        let (this, machine) = with(|w| (w.calls.this_process(), w.calls.machine));
        let facts = [this.peb, this.id.into(), machine.affinity(), info::NORMAL_PRIORITY];
        // 安全：题目给的是 4 格
        unsafe { facts.as_ptr().copy_to_nonoverlapping(out, facts.len()) };
    })
}
/// GetSystemInfo 会给的、物理内存几页、时钟中断间隔：底座给 Windows 程序定的；最后一格是处理器签名（CPUID 第 1 叶的 EAX）
extern "efiapi" fn system_facts(out: *mut u64) {
    on_mac(|| {
        let machine = with(|w| w.calls.machine);
        let facts = [
            info::PAGE,
            info::LOWEST,
            space::HIGHEST,
            machine.affinity(),
            machine.processors.into(),
            info::GRANULARITY,
            machine.physical_pages,
            info::TICK,
            info::PROCESSOR_ARCHITECTURE_AMD64,
            machine.level(),
            machine.revision(),
            machine.signature.into(),
        ];
        // 安全：题目给的是 12 格
        unsafe { facts.as_ptr().copy_to_nonoverlapping(out, facts.len()) };
    })
}
extern "efiapi" fn file_time() -> i64 {
    on_mac(|| info::system_time(std::time::SystemTime::now()) as i64)
}
extern "efiapi" fn wait_ms(ms: u32) {
    on_mac(|| std::thread::sleep(std::time::Duration::from_millis(ms.into())))
}

/// 有这个环境变量，说明父进程在考「单题」，子进程也要走真的入口。
const REAL: &str = "KEAINIE_QUESTIONS_REAL";

// 题目从 Windows 那一侧叫回来时，先换回 Mac 这一侧
#[cfg(target_arch = "x86_64")]
use real::{on_mac, real_child};
#[cfg(not(target_arch = "x86_64"))]
fn on_mac<R>(f: impl FnOnce() -> R) -> R {
    f()
}
#[cfg(not(target_arch = "x86_64"))]
fn real_child() -> Option<&'static str> {
    None
}

/// 「单题」：真的 Windows dll，真的入口。
#[cfg(target_arch = "x86_64")]
mod real {
    use super::{answers, HostTable, CHILD, HOST, WORLD};
    use base_host::{Module, Process, Thread};
    use std::cell::Cell;
    use std::ffi::{c_char, c_int, c_void, CStr};
    use std::path::{Path, PathBuf};
    use std::process::Command;
    use std::ptr::null;
    use std::sync::OnceLock;

    thread_local!(static THREAD: Cell<*const Thread<'static>> = const { Cell::new(null()) });

    pub fn now() -> bool {
        !THREAD.get().is_null()
    }
    pub fn real_child() -> Option<&'static str> {
        now().then_some("1")
    }
    pub fn on_mac<R>(f: impl FnOnce() -> R) -> R {
        // 安全：不是空的时候，in_windows 还没返回，线程还在
        match unsafe { THREAD.get().as_ref() } {
            Some(thread) if thread.in_windows() => thread.mac(f),
            _ => f(),
        }
    }

    struct Dlls {
        ntdll: Module<'static>,
        questions: Module<'static>,
    }
    // 安全：只用来查导出；题目一次只跑一种
    unsafe impl Sync for Dlls {}
    unsafe impl Send for Dlls {}

    fn dlls() -> &'static Dlls {
        static DLLS: OnceLock<Dlls> = OnceLock::new();
        DLLS.get_or_init(|| {
            let load = |path: PathBuf| Module::map(std::fs::read(path).unwrap().leak()).unwrap();
            let single = Path::new(env!("CARGO_TARGET_TMPDIR")).join("single.dll");
            if std::env::var_os(CHILD).is_none() {
                let script = answers::questions_dir().join("answers.sh");
                assert!(Command::new(script).arg("build-single").arg(&single).status().unwrap().success());
            }
            let ntdll = std::env::var_os("KEAINIE_BASE_NTDLL").expect("KEAINIE_BASE_NTDLL");
            Dlls { ntdll: load(ntdll.into()), questions: load(single) }
        })
    }
    pub fn ntdll(name: &str) -> *const c_void {
        dlls().ntdll.export(name).unwrap().unwrap_or_else(|| panic!("ntdll.dll 没有 {name}"))
    }
    fn question(name: &str) -> *const c_void {
        dlls().questions.export(name).unwrap().unwrap()
    }

    fn in_windows<R>(f: impl FnOnce() -> R) -> R {
        let calls = WORLD.lock().unwrap().as_ref().unwrap().calls.clone();
        let on_call = calls.by_number(dlls().ntdll.system_calls().unwrap());
        let process: &'static Process = Box::leak(Box::new(Process::new(on_call).unwrap()));
        let thread = Thread::new(process).unwrap();
        THREAD.set(&raw const thread);
        let result = thread.windows(f);
        THREAD.set(null());
        result
    }
    pub fn run(call: &CStr) -> c_int {
        let run: extern "win64" fn(*const HostTable, *const c_char) -> c_int =
            unsafe { std::mem::transmute(question("run")) };
        in_windows(|| run(&HOST, call.as_ptr()))
    }
    pub fn run_child(what: c_int) -> c_int {
        let run_child: extern "win64" fn(*const HostTable, c_int) -> c_int =
            unsafe { std::mem::transmute(question("run_child")) };
        in_windows(|| run_child(&HOST, what))
    }
}

/// 把题目编成 Mac 的动态库。子进程用父进程编好的那一份。
fn library() -> &'static Path {
    static BUILT: OnceLock<PathBuf> = OnceLock::new();
    BUILT.get_or_init(|| {
        let arch = if cfg!(target_arch = "x86_64") { "x86_64" } else { "arm64" };
        let library = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("questions-{arch}.dylib"));
        if std::env::var_os(CHILD).is_some() {
            return library;
        }
        let fresh = library.with_extension(std::process::id().to_string());
        // 经 Rosetta 跑的测试启动 cc 时，系统也挑 x86_64 的那一份，可 macOS 27 的命令行工具已经不带 x86_64 的库
        // （libxcrun.dylib 只剩 arm64）。用 arch 说先试 arm64，Intel 的 Mac 上没有 arm64 就跳到 x86_64（man arch）
        let built = Command::new("/usr/bin/arch")
            .args(["-arm64", "-x86_64", "cc", "-arch", arch, "-O1", "-Wall", "-Wextra", "-Werror", "-dynamiclib", "-o"])
            .arg(&fresh)
            .arg("-I")
            .arg(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/questions"))
            .arg(answers::questions_dir().join("single.c"))
            .status()
            .unwrap();
        assert!(built.success());
        std::fs::rename(fresh, &library).unwrap();
        library
    })
}

fn find(name: &CStr) -> *mut c_void {
    let path = CString::new(library().to_str().unwrap()).unwrap();
    let found = unsafe { dlsym(dlopen(path.as_ptr(), 2), name.as_ptr()) };
    assert!(!found.is_null(), "{name:?}");
    found
}

fn ask(call: &str) {
    ask_with(call, |call| {
        let run: extern "efiapi" fn(*const HostTable, *const c_char) -> c_int =
            unsafe { std::mem::transmute(find(c"run")) };
        run(&HOST, call.as_ptr())
    });
}

fn ask_with(call: &str, run: impl Fn(&CStr) -> c_int) {
    let _turn = turn();
    *WORLD.lock().unwrap_or_else(|e| e.into_inner()) = Some(World::new());
    // 题目跑在主线程上：它从 exe 的入口开始跑
    let main = Arc::new(WindowsThread::new(EXE_ENTRY));
    let _main = main.enter();
    let groups: &[&str] = match call {
        MEMORY => &[MEMORY, SECTIONS, IMAGES],
        NAMES => &NAMES_CALLS,
        _ => &[call],
    };
    for group in groups {
        assert_eq!(run(&CString::new(*group).unwrap()), 0, "没有 {group} 的题");
    }
    let got = WORLD.lock().unwrap().take().unwrap().answers;
    let _ = std::fs::remove_file(test_file());
    if call == NAMES {
        // 带名字建 section 的几道（NtCreateSection/named_*）也在这组里问；经链接打开目录的在链接那组
        let not_here = |question: &str| {
            question.starts_with(SECTIONS) && !question.starts_with(NAMED_SECTIONS)
                || asked_with_links(question)
                // 自己建的目录（q_dirs.h）：只在整卷问，底座的答案由整卷对照
                || question.starts_with("NtOpenDirectoryObject/made_")
        };
        return answers::check_calls(&[NAMES, "NtOpenSection", SECTIONS], &got, not_here);
    }
    if call == LINKS {
        let not_here = |question: &str| {
            (question.starts_with(NAMES) || question.starts_with("NtCreateEvent")) && !asked_with_links(question)
        };
        return answers::check_calls(&[LINKS, "NtQuerySymbolicLinkObject", NAMES, "NtCreateEvent"], &got, not_here);
    }
    if call != MEMORY {
        let not_here = if cfg!(target_arch = "x86_64") { &[][..] } else { NOT_ON_ARM64 };
        // 看时间的两种一起问（single.c 的 info_time，ADR 0204）
        // 列文件夹那组也问文件的标准信息（q_listdir.h）
        let calls: &[&str] = match call {
            "NtQuerySystemTime" => &[call, "NtQueryPerformanceCounter"],
            // 读进程的内存跟着打开进程问（q_process.h）
            "NtOpenProcess" => &[call, "NtReadVirtualMemory"],
            LISTING => &[call, "NtQueryInformationFile"],
            _ => &[call],
        };
        return answers::check_calls(calls, &got, |question| {
            let elsewhere = if call == LISTING {
                question.starts_with("NtQueryInformationFile/") && !asked_with_listing(question)
            } else {
                asked_with_listing(question)
            };
            not_here.contains(&question)
                // 拿自己的 exe 名字比，这里没有真的 PEB（set_peb 放的是程序拿不到的地址）
                || question == "NtQuerySystemInformation/process_own"
                || asked_with_links(question)
                || elsewhere
                || NOT_YET.contains(&question)
                || SYNC_IN_THE_WHOLE_PROBE.iter().any(|start| question.starts_with(start))
        });
    }
    let more = more_memory_questions();
    let skip = |question: &str| {
        ONLY_IN_THE_WHOLE_PROBE.contains(&question)
            // 内存后来补的两组（q_vmx.h、q_vmx2.h）：要 kernel32、要开线程，只在整卷里问
            || more.contains(&format!("\"{question}\""))
            || MORE_MEMORY_BUILT_NAMES.iter().any(|start| question.starts_with(start))
            // 在名字空间那组里问（q_names.h）
            || question.starts_with(NAMED_SECTIONS)
            // 启动时系统备好的内存，要在主线程上问，只在整卷里有：PEB、TEB、启动参数由 tests/blocks.rs 对照（ADR 0140），栈还没做
            || question.starts_with("NtQueryVirtualMemory/start_")
            // 碰保护页要把异常交给程序，底座还不会（ADR 0141）；只在整卷里有
            || question.starts_with("NtProtectVirtualMemory/guard_touch_")
            // 映射文件共享那组（q_shm.h，Codex T-277，ADR 0244）：要建文件、开子进程，只在整卷里有
            || question.starts_with("NtCreateSection/shm_")
            || question.starts_with("NtMapViewOfSection/shm_")
            || cfg!(not(target_arch = "x86_64")) && NOT_ON_ARM64.contains(&question)
    };
    answers::check_calls(&MEMORY_CALLS, &got, skip);
}

/// 内存后来补的两组题的源文件，题名原样写在里面；拼出来的那几道的开头在 [`MORE_MEMORY_BUILT_NAMES`]
fn more_memory_questions() -> String {
    ["q_vmx.h", "q_vmx2.h"].map(|file| std::fs::read_to_string(answers::questions_dir().join(file)).unwrap()).concat()
}
const MORE_MEMORY_BUILT_NAMES: [&str; 2] = ["NtQueryVirtualMemory/mapped_name", "NtQueryVirtualMemory/region_"];

/// 名字空间的两种调用一起答（q_names.h）：会话的目录（NtOpenDirectoryObject/session）在 NtOpenSection 那组里问
const NAMES: &str = "NtOpenDirectoryObject";
const NAMES_CALLS: [&str; 2] = [NAMES, "NtOpenSection"];
const NAMED_SECTIONS: &str = "NtCreateSection/named_";
/// 符号链接的题（q_link.h，ADR 0185）一组问。其中几道是经链接打开目录、建事件，记在那两种调用的名下，在这组里比
const LINKS: &str = "NtOpenSymbolicLinkObject";
const ASKED_WITH_LINKS: [&str; 4] = [
    "NtOpenDirectoryObject/through_",
    "NtOpenDirectoryObject/sessions",
    "NtCreateEvent/through_",
    "NtCreateEvent/named_like_link",
];
/// 列文件夹（q_listdir.h，第四十一批）；文件的标准信息（第 5 类）也在这组里问
const LISTING: &str = "NtQueryDirectoryFile";
/// 第五十四批起还有查文件的第 20 类（/end_of_file）
const ASKED_WITH_LISTING: [&str; 2] = ["NtQueryInformationFile/standard_", "NtQueryInformationFile/end_of_file"];
fn asked_with_listing(question: &str) -> bool {
    ASKED_WITH_LISTING.iter().any(|start| question.starts_with(start))
}
/// 还没做的
const NOT_YET: &[&str] = &[];
fn asked_with_links(question: &str) -> bool {
    ASKED_WITH_LINKS.iter().any(|start| question.starts_with(start))
}
const INFO_CALLS: [&str; 24] = [
    LISTING, // q_listdir.h 的配额题应能独立建、开管道，先跑它，免得借到后面两组的入口。
    "NtOpenProcess",
    "NtQueryInformationProcess",
    "NtQuerySystemInformation",
    "NtQuerySystemTime",
    "NtQueryInformationThread",
    "NtQueryInformationToken",
    "NtOpenProcessToken",
    "NtQueryVolumeInformationFile",
    "NtQueryAttributesFile",
    "NtOpenFile",
    "NtCreateFile",
    "NtCreateEvent",
    "NtDuplicateObject",
    "NtReadFile",
    "NtCreateNamedPipeFile",
    "NtQueryInformationFile",
    "NtSetInformationFile",
    "NtWaitForSingleObject",
    "NtFsControlFile",
    "NtDelayExecution",
    "NtQueryObject",
    "NtSetInformationObject",
    "NtOpenSymbolicLinkObject",
];
/// 虚拟内存的四种调用一起答（q_memory.h）；section 的四种（q_section.h、q_image.h）也要用到它们，算一组。
const MEMORY: &str = "NtAllocateVirtualMemory";
const SECTIONS: &str = "NtCreateSection";
const IMAGES: &str = "NtMapViewOfSection";
const MEMORY_CALLS: [&str; 8] = [
    MEMORY,
    "NtFreeVirtualMemory",
    "NtProtectVirtualMemory",
    "NtQueryVirtualMemory",
    SECTIONS,
    IMAGES,
    "NtUnmapViewOfSection",
    "NtQuerySection",
];
/// 第四十六批（q_sync.h）里名字算在 NtWaitForSingleObject 下的几道：要开线程、建互斥体信号量，single.c 那个什么都不导入的小 dll 问不了，
/// 只在「整卷」里问（answers.yml 的 later 也跳过这几道），底座的答案由整卷和 tests/semaphores.rs 对照（ADR 0216）
const SYNC_IN_THE_WHOLE_PROBE: &[&str] = &[
    // q_misc4.h：读写计数、按进程号问别的进程的映像，要 kernel32、要开子进程，只在整卷问
    "NtQueryInformationProcess/io_read",
    "NtQueryInformationProcess/io_write",
    "NtQueryInformationProcess/io_pipe",
    "NtQueryInformationProcess/io_socket",
    "NtQuerySystemInformation/image_by_pid_child",
    "NtQuerySystemInformation/image_by_pid_parent",
    "NtQuerySystemInformation/image_by_thread_id",
    "NtReadFile/pipe_later_no_event",
    // q_token2.h：令牌的其余几十类，要 advapi32、要开线程，只在整卷问
    "NtQueryInformationToken/mine_",
    "NtQueryInformationToken/tu_",
    "NtQueryInformationToken/class_",
    "NtQueryInformationToken/groups_shape",
    "NtQueryInformationToken/privileges_shape",
    "NtQueryInformationToken/both_shape",
    "NtQueryInformationToken/statistics_shape",
    "NtQueryInformationToken/integrity_",
    "NtQueryInformationToken/linked_8",
    "NtQueryInformationToken/elevation_4",
    "NtQueryInformationToken/source_needs_right",
    "NtQueryInformationToken/thread_pseudo",
    "NtQueryInformationToken/effective_pseudo",
    "NtQueryInformationToken/process_pseudo",
    "NtQueryInformationToken/dacl_",
    // q_procinfo.h（手册轮次账 v5-3）：看自己进程的状态、开线程，只在整卷里问；底座的答案由整卷对照（answers.yml 的 later 也跳过）
    "NtQueryInformationProcess/times",
    "NtQueryInformationProcess/debug_port",
    "NtQueryInformationProcess/wow64",
    "NtQueryInformationProcess/hard_error_mode",
    "NtQueryInformationProcess/image",
    // q_infoset.h：进程信息的其余几类，只在整卷问
    "NtQueryInformationThread/base_priority",
    "NtQueryInformationThread/base_priority_16",
    "NtQueryInformationThread/base_priority_plus_1",
    "NtQueryInformationThread/boost",
    "NtQueryInformationThread/break_on_termination",
    "NtQueryInformationThread/case_sensitivity",
    "NtQueryInformationThread/counter_profiling",
    "NtQueryInformationThread/cpu_accounting",
    "NtQueryInformationThread/cpu_sets",
    "NtQueryInformationThread/cpu_sets_short",
    "NtQueryInformationThread/cycles",
    "NtQueryInformationThread/dynamic_code",
    "NtQueryInformationThread/heterogeneous",
    "NtQueryInformationThread/hide_before",
    "NtQueryInformationThread/ideal_ex_after_13",
    "NtQueryInformationThread/io_priority",
    "NtQueryInformationThread/is_terminated",
    "NtQueryInformationThread/is_terminated_exited",
    "NtQueryInformationThread/new_thread",
    "NtQueryInformationThread/page_priority",
    "NtQueryInformationThread/performance_count",
    "NtQueryInformationThread/subsystem",
    "NtQueryInformationThread/suspend_count",
    "NtQueryInformationThread/suspend_count_1",
    "NtQueryInformationThread/teb_part",
    "NtQueryInformationThread/throttle",
    "NtQueryInformationThread/with_limited",
    "NtQuerySystemInformation/com_plus",
    "NtQuerySystemInformation/exceptions_length",
    "NtQuerySystemInformation/firmware_unknown",
    "NtQuerySystemInformation/flags",
    "NtQuerySystemInformation/idle_cycles",
    "NtQuerySystemInformation/image_by_pid",
    "NtQuerySystemInformation/image_by_pid_none",
    "NtQuerySystemInformation/image_by_pid_short",
    "NtQuerySystemInformation/image_by_pid_system",
    "NtQuerySystemInformation/kernel_debugger",
    "NtQuerySystemInformation/kernel_debugger_ex",
    "NtQuerySystemInformation/kernel_debugger_flags",
    "NtQuerySystemInformation/leap_second",
    "NtQuerySystemInformation/numa_map",
    "NtQuerySystemInformation/path",
    "NtQuerySystemInformation/processor_times",
    "NtQuerySystemInformation/processor_times_40",
    "NtQuerySystemInformation/processor_times_more",
    "NtQuerySystemInformation/processor_times_one",
    "NtQuerySystemInformation/processors",
    "NtQuerySystemInformation/processors_short",
    "NtQuerySystemInformation/registry_quota",
    "NtQuerySystemInformation/secure_boot_length",
    "NtQuerySystemInformation/shared_data_alignment",
    "NtQuerySystemInformation/smbios_size",
    "NtQuerySystemInformation/unknown_20",
    "NtQuerySystemInformation/unknown_255",
    "NtQuerySystemInformation/win32_processors",
    "NtQuerySystemInformation/win32_times",
    "NtQueryInformationProcess/affinity_mode",
    "NtQueryInformationProcess/allocation_mode",
    "NtQueryInformationProcess/allowed_cpu_sets",
    "NtQueryInformationProcess/break_on_termination",
    "NtQueryInformationProcess/child_process",
    "NtQueryInformationProcess/class_118_bad_handle",
    "NtQueryInformationProcess/command_line",
    "NtQueryInformationProcess/cookie",
    "NtQueryInformationProcess/cycles",
    "NtQueryInformationProcess/debug_flags",
    "NtQueryInformationProcess/debug_object",
    "NtQueryInformationProcess/debug_object_short",
    "NtQueryInformationProcess/default_cpu_sets",
    "NtQueryInformationProcess/execute_flags",
    "NtQueryInformationProcess/group",
    "NtQueryInformationProcess/group_long",
    "NtQueryInformationProcess/group_zero",
    "NtQueryInformationProcess/handle_count",
    "NtQueryInformationProcess/handle_count_8",
    "NtQueryInformationProcess/io_counters",
    "NtQueryInformationProcess/io_priority",
    "NtQueryInformationProcess/leap_second",
    "NtQueryInformationProcess/luid_maps",
    "NtQueryInformationProcess/mitigation_99",
    "NtQueryInformationProcess/mitigation_dep",
    "NtQueryInformationProcess/page_priority",
    "NtQueryInformationProcess/protection",
    "NtQueryInformationProcess/quota",
    "NtQueryInformationProcess/quota_lengths",
    "NtQueryInformationProcess/session",
    "NtQueryInformationProcess/subsystem",
    "NtQueryInformationProcess/throttle_version_0",
    "NtQueryInformationProcess/win32_cycles",
    "NtQueryInformationProcess/with_limited",
    "NtQueryInformationThread/times",
    "NtQueryInformationThread/name",
    "NtWaitForSingleObject/mutant_",
    "NtWaitForSingleObject/kernel32_abandoned",
    "NtWaitForSingleObject/semaphore_",
    // q_fileinfo.h（ADR 0241）：按句柄查基本信息、改名，放在整卷最后问（改名、删掉测试文件），single.c 不问；
    // 底座的答案由整卷对照（answers.yml 的 later 也跳过这几道）
    "NtQueryInformationFile/basic_",
    "NtSetInformationFile/rename",
    // q_eof.h（ADR 0243）：改文件尾、分配大小，放在整卷最后问（建、删 eof.dat）
    "NtSetInformationFile/eof_",
    "NtSetInformationFile/alloc_",
    // q_shm.h、q_xproc.h（ADR 0244）：映射文件共享、别的进程结束以后，要开子进程，放在整卷最后
    "NtSetInformationFile/shm_",
    "NtReadFile/shm_",
    "NtCreateFile/killed_child",
    "NtSetInformationFile/killed_child",
    // q_share.h（ADR 0245）：共享方式，建、删 share.dat，有一道要开子进程，放在整卷最后
    "NtCreateFile/share_",
    "NtCreateFile/other_process_share",
    "NtQueryAttributesFile/while_share",
    "NtSetInformationFile/share_",
    // q_share.h 的第二批（Codex T-282：只要同步权限、目录）、q_capacity.h（T-281：卷的容量）、q_dispose.h（第五十一批：关掉时删除），
    // 都建、删测试用的文件，放在整卷最后（ADR 0248）
    "NtOpenFile/share_",
    "NtQueryVolumeInformationFile/cap",
    "NtSetInformationFile/dispose_",
    // q_basic.h（第五十二批，Codex T-289：设基本信息、建文件时的属性），建、删测试用的文件，放在整卷最后
    "NtSetInformationFile/basic_",
    "NtCreateFile/basic_",
    "NtOpenFile/basic_",
    // 第五十三批（Codex T-291，q_dispose2.h）：删除的边界，只在整卷问
    "NtSetInformationFile/dispose2_",
    // 第五十五批（ADR 0254，q_hardlink.h）：建硬链接（第 11 类），只在整卷问
    "NtSetInformationFile/link_",
    // 第五十六批（ADR 0256）：两个名字各设删除、第 72 类 FileLinkInformationEx、第 9 类的边界（q_hardlink2.h），只在整卷问
    "NtSetInformationFile/link2_",
    "NtQueryInformationFile/name_",
    // q_stat.h（ADR 0294）：按句柄查文件的其余几类、卷的第 1、5 类，建、删 stat*.dat，只在整卷问
    "NtQueryInformationFile/internal_",
    "NtQueryInformationFile/ea_",
    "NtQueryInformationFile/access_",
    "NtQueryInformationFile/mode_",
    "NtQueryInformationFile/alignment_",
    "NtQueryInformationFile/network_",
    "NtQueryInformationFile/tag_",
    "NtQueryInformationFile/id_",
    "NtQueryInformationFile/stat",
    "NtQueryInformationFile/all_",
    "NtQueryInformationFile/case_",
    "NtQueryVolumeInformationFile/volume_",
    "NtQueryVolumeInformationFile/attribute_",
    // fail-fast：int 0x29 和 RaiseFailFastException 的退出码、哪些处理被叫到（q_fastfail.h），只在整卷问
    "fastfail/",
    // 系统时钟的精度（NtQueryTimerResolution、NtSetTimerResolution）（q_timer_resolution.h），只在整卷问
    "TimerResolution/",
    // 有名字的对象：打开、两次建、类型不对、Local 和 Global、跨进程开、等、放、死了放开（ADR 0288）（q_named.h），只在整卷问
    "Named/",
];
/// 拿探针自己这个 exe 当样本的几道，只有「整卷」答得了（.github/workflows/answers.yml 的 later 也是这几道）
const ONLY_IN_THE_WHOLE_PROBE: &[&str] = &[
    "NtCreateSection/image",
    "NtMapViewOfSection/running_image",
    "NtMapViewOfSection/image_first_view",
    "NtMapViewOfSection/image_first_view_header",
    "NtMapViewOfSection/image_first_view_pointer",
    "NtMapViewOfSection/image_second_view",
    "NtMapViewOfSection/image_second_view_header",
    "NtMapViewOfSection/image_second_view_pointer",
    "NtMapViewOfSection/image_tail_after_virtual_size",
];
/// arm64 的 Mac 程序答不了的
const NOT_ON_ARM64: &[&str] = &[
    // 要低地址
    "NtAllocateVirtualMemory/zero_bits_1",
    "NtAllocateVirtualMemory/zero_bits_8",
    "NtAllocateVirtualMemory/zero_bits_mask",
    "NtAllocateVirtualMemory/zero_bits_small_mask",
    "NtMapViewOfSection/zero_bits_mask",
    "NtMapViewOfSection/image_zero_bits",
    // 一个 Mac 页里有 4 个 Windows 页，只复制其中一个办不到。规则本身由 base-nt 里 4 KB 页的测试管
    "NtProtectVirtualMemory/writecopy_and_back_unwritten",
    "NtProtectVirtualMemory/writecopy_and_back_written",
    // 没有 x86 的处理器签名：级别、修订号都是 0，和后面填 0 的 4 个字节分不出在哪。级别、修订号的算法由 base-nt 的测试管
    "NtQuerySystemInformation/cpu_layout",
];

/// 有这个环境变量，说明自己是题目开的子进程，值是要做的事。
const CHILD: &str = "KEAINIE_QUESTIONS_CHILD";

#[test]
#[ignore = "不是测试：题目要的子进程从这里进来"]
fn child_process() {
    let Some(what) = std::env::var(CHILD).ok() else { return };
    *WORLD.lock().unwrap() = Some(World::new());
    #[cfg(target_arch = "x86_64")]
    if std::env::var_os(REAL).is_some() {
        panic!("该结束的没结束，返回了 {}", real::run_child(what.parse().unwrap()));
    }
    let run_child: extern "efiapi" fn(*const HostTable, c_int) -> c_int =
        unsafe { std::mem::transmute(find(c"run_child")) };
    let returned = run_child(&HOST, what.parse().unwrap());
    panic!("该结束的没结束，返回了 {returned}");
}

#[test]
fn terminate_answers_like_real_windows() {
    ask("NtTerminateProcess");
}

/// 和 tools/nt-answers/start.h 的 `struct start_facts` 一样。
#[repr(C)]
struct StartFacts {
    standard: [Handle; 3],
    directory: *const u16,
    image: *const u16,
    command: *const u16,
    environment: *const u16,
    image_base: usize,
    can_read: extern "efiapi" fn(u64, usize) -> c_int,
}

/// 底座造的启动参数，和 start.c 在真 Windows 上看到的一样。给的东西也和那边一样。
#[test]
fn start_data_looks_like_real_windows() {
    extern "efiapi" fn can_read(at: u64, len: usize) -> c_int {
        ProgramMemory::new().can_read(at, len).into()
    }
    let environment = ["b=two", "A=1", r"SystemRoot=C:\Windows"].map(String::from);
    let start = Start {
        image: r"C:\keainie-start\start.exe",
        directory: r"C:\keainie-start\",
        command_line: &command_line("start.exe", &["child".into(), "two words".into()]),
        environment: &environment,
        input: 0x1234,
        output: 0x1238,
        error: 0x123c,
        startup: &base_nt::start::Startup::default(),
    };
    // 8 个字节一格，才会按 8 对齐
    let mut block = vec![0u64; start.lay_out(0).unwrap().len() / 8];
    let bytes = start.lay_out(block.as_ptr() as u64).unwrap();
    for (to, from) in block.iter_mut().zip(bytes.as_chunks::<8>().0) {
        *to = u64::from_le_bytes(*from);
    }
    let mut peb = [0u8; 0x1000];
    fill_peb(&mut peb, 0x1_4000_0000, block.as_ptr() as u64, 8);

    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (directory, image, command) =
        (wide(start.directory), wide(start.image), wide(r#"start.exe child "two words""#));
    let all = wide(&(environment.join("\0") + "\0"));
    let facts = StartFacts {
        standard: [start.input, start.output, start.error],
        directory: directory.as_ptr(),
        image: image.as_ptr(),
        command: command.as_ptr(),
        environment: all.as_ptr(),
        image_base: 0x1_4000_0000,
        can_read,
    };
    let _turn = turn();
    *WORLD.lock().unwrap_or_else(|e| e.into_inner()) = Some(World::new());
    let look: extern "efiapi" fn(*const HostTable, *const u8, *const StartFacts) -> c_int =
        unsafe { std::mem::transmute(find(c"run_start")) };
    assert_eq!(look(&HOST, peb.as_ptr(), &facts), 0);
    let got = WORLD.lock().unwrap().take().unwrap().answers;
    // 这两项在真 Windows 上看到的已经被 ntdll.dll 启动时换过：另外申请了地方，打开了文件夹。底座给的是换之前的
    let changed = ["start/current_directory", "start/current_directory_handle"];
    let ours = changed.map(|q| got.iter().find(|(id, _)| id == q).unwrap().1.as_str());
    assert_eq!(ours, ["at 038 spare=486 zero_after=1 inside=1", "open=0"]);
    answers::check_in("start", "start", &got, &changed);
}

/// 还没写的调用要说「没做」，不能当成功，也不能崩。
#[test]
fn unknown_calls_say_not_implemented() {
    let _turn = turn();
    let calls = Arc::new(Calls::<TestHost, Threads>::new(Threads::default(), pages()));
    let numbers = [(0, "NtClose"), (2, "NtNotWrittenYet")].map(|(n, name)| (n, name.to_string()));
    let answer = calls.by_number(numbers.into());
    let arguments = [0x7fff_fff0u64; 9];
    let ask = |number| Status(answer(number, unsafe { Arguments::new(arguments.as_ptr()) }));
    assert_eq!(ask(0), Status::INVALID_HANDLE);
    for number in [1, 2, 2, 3, 0x1000, u32::MAX] {
        assert_eq!(ask(number), Status::NOT_IMPLEMENTED, "{number:#x}");
    }
}

/// 记分牌的「单题」：这里过了才算分。
#[cfg(target_arch = "x86_64")]
#[test]
#[ignore = "要本机装了钉死的运行时，scripts/check-base.sh 会带上"]
fn single_questions_through_the_real_entry() {
    for call in ["NtClose", "NtWriteFile", "NtTerminateProcess", MEMORY, NAMES].into_iter().chain(INFO_CALLS) {
        ask_with(call, real::run);
        println!("单题 {call}：全对");
    }
}

/// 跑题时的会话目录就是底座摆的那个
#[test]
fn named_objects_is_the_session_directory() {
    assert_eq!(NAMED_OBJECTS.to_str().unwrap(), format!("\\Sessions\\{}\\BaseNamedObjects", base_nt::names::SESSION));
}

#[test]
fn close_answers_like_real_windows() {
    ask("NtClose");
}

#[test]
fn names_answer_like_real_windows() {
    ask(NAMES);
}

/// 查进程、查系统、查时间（q_info.h，ADR 0149），查线程（q_thread.h，ADR 0150）
#[test]
fn queries_answer_like_real_windows() {
    for call in INFO_CALLS {
        ask(call);
    }
}

/// 名字空间的题没直接问到的几种组合（ADR 0147）：重名时给了 OBJ_OPENIF 打开原来的，没给是 C0000035；和别的类型重名是 C0000024；
/// 都关了可以再建；没名字的 OBJECT_ATTRIBUTES；系统放的一直在。
#[test]
fn names_follow_the_documents() {
    let _turn = turn();
    let calls = Calls::<TestHost, Threads>::new(Threads::default(), pages());
    let create = Calls::<TestHost, Threads>::named("NtCreateSection").unwrap();
    let text: Vec<u16> = "\\BaseNamedObjects\\KeainieDocs".encode_utf16().collect();
    let string = UnicodeString::new(&text);
    let section = |flags: u32, size: i64| {
        let attributes = ObjectAttributes::new(0, &string, flags);
        let mut handle: Handle = 0;
        let arguments = [
            &raw mut handle as u64,
            u64::from(SECTION_ALL_ACCESS),
            &raw const attributes as u64,
            &raw const size as u64,
            4,
            0x800_0000,
            0,
        ];
        (create(&calls, &unsafe { Arguments::new(arguments.as_ptr()) }), handle)
    };
    let size_of =
        |handle| base_nt::section::find(&calls.handles, handle, 0).unwrap().basic_information()[0x10..].to_vec();
    let (status, first) = section(0, 0x1000);
    assert_eq!(status, Status::SUCCESS);
    assert_eq!(section(0, 0x1000).0, Status::OBJECT_NAME_COLLISION);
    assert_eq!(section(OBJ_CASE_INSENSITIVE, 0x1000).0, Status::OBJECT_NAME_COLLISION);
    // 文档「CreateFileMapping」：打开的是原来的，大小也照原来的
    let (status, again) = section(OBJ_OPENIF, 0x5000);
    assert_eq!(status, Status::OBJECT_NAME_EXISTS);
    assert_ne!(again, first);
    assert_eq!(size_of(again), size_of(first));
    for handle in [first, again] {
        calls.handles.close(handle);
    }
    // 都关了，名字没了，可以再建
    let (status, alone) = section(0, 0x2000);
    assert_eq!(status, Status::SUCCESS);
    calls.handles.close(alone);
    // 和别的类型重名：给不给 OBJ_OPENIF 都是类型不对（NtCreateSection/named_like_event*）
    let name = Name::absolute("\\BaseNamedObjects\\KeainieDocs", OBJ_CASE_INSENSITIVE);
    let (event, status) =
        calls.names.insert(&calls.handles, &name, Object::Event(Arc::default()), EVENT_ALL_ACCESS).unwrap();
    assert_eq!(status, Status::SUCCESS);
    assert_eq!(section(OBJ_OPENIF, 0x1000).0, Status::OBJECT_TYPE_MISMATCH);
    assert_eq!(section(0, 0x1000).0, Status::OBJECT_TYPE_MISMATCH);
    calls.handles.close(event);
    // 没有名字的 OBJECT_ATTRIBUTES：建一个没名字的（kernelbase 的 CreateFileMapping 没给名字时就这么传）
    let attributes = ObjectAttributes::new(0, std::ptr::null(), 0);
    let (mut handle, size): (Handle, i64) = (0, 0x1000);
    let arguments = [
        &raw mut handle as u64,
        u64::from(SECTION_ALL_ACCESS),
        &raw const attributes as u64,
        &raw const size as u64,
        4,
        0x800_0000,
        0,
    ];
    assert_eq!(create(&calls, &unsafe { Arguments::new(arguments.as_ptr()) }), Status::SUCCESS);
    calls.handles.close(handle);
    // 系统放的，句柄都关了也还在
    known_ntdll(&calls);
    let name = Name::absolute("\\KnownDlls\\NTDLL.dll", OBJ_CASE_INSENSITIVE);
    let opened = calls.names.open(&calls.handles, &name, base_nt::names::Kind::Section, 4).unwrap();
    calls.handles.close(opened);
    assert!(calls.names.open(&calls.handles, &name, base_nt::names::Kind::Section, 4).is_ok());
}

#[test]
fn memory_answers_like_real_windows() {
    ask(MEMORY);
}

#[test]
fn write_answers_like_real_windows() {
    ask("NtWriteFile");
}

/// 系统调用替程序读写保护页（ADR 0141）：保护去掉，程序看不到异常；往里写结果的返回 STATUS_GUARD_PAGE_VIOLATION，
/// 写文件时从里面读的返回 STATUS_INVALID_USER_BUFFER。和真 Windows 的 guard_touch_by_query、guard_touch_by_write_file 比。
#[test]
fn calls_touching_a_guard_page_answer_like_real_windows() {
    use base_nt::space::{MEM_COMMIT, MEM_RESERVE, PAGE_GUARD, PAGE_READWRITE};
    let _turn = turn();
    *WORLD.lock().unwrap_or_else(|e| e.into_inner()) = Some(World::new());
    // 一页单独一块：arm64 上一个 Mac 页（16 KB）里只有它，碰它才会出错
    let guarded = || {
        let both = MEM_RESERVE | MEM_COMMIT;
        with(|w| w.calls.space.allocate(0, 0, 0x1000, both, PAGE_READWRITE | PAGE_GUARD).unwrap().start)
    };
    let now = |at| with(|w| w.calls.space.query(at).unwrap().protect);
    let mut got = Vec::new();

    let g = guarded();
    let s = call("NtQueryVirtualMemory", &[CURRENT_PROCESS as u64, g, 0, g, 0x30, 0]);
    // 系统调用不把异常交给程序，所以 hits 总是 0
    got.push(("NtProtectVirtualMemory/guard_touch_by_query".to_string(), format!("{:08X} hits=0 now={:x}", s, now(g))));
    // 紧接着写到坏地址，还是 C0000005：上一次碰到保护页的记号不留到下一次
    let s = call("NtQueryVirtualMemory", &[CURRENT_PROCESS as u64, g, 0, 0, 0x30, 0]);
    got.push(("NtQueryVirtualMemory/null_buffer".to_string(), format!("{s:08X}")));

    let file = insert(std::fs::File::create(test_file()).unwrap(), true, WRITE);
    let iosb = [0x5555_5555_5555_5555u64; 2];
    let g = guarded();
    let s = call("NtWriteFile", &[file as u64, 0, 0, 0, iosb.as_ptr() as u64, g, 0x10, 0, 0]);
    got.push((
        "NtProtectVirtualMemory/guard_touch_by_write_file".to_string(),
        format!("{:08X} hits=0 now={:x}", s, now(g)),
    ));

    WORLD.lock().unwrap().take();
    let _ = std::fs::remove_file(test_file());
    let asked =
        |q: &str| q.starts_with("NtProtectVirtualMemory/guard_touch_by_") || q == "NtQueryVirtualMemory/null_buffer";
    answers::check_calls(&["NtProtectVirtualMemory", "NtQueryVirtualMemory"], &got, |q| !asked(q));
}

/// 不经过题目，直接叫规则那一层。`offset` 是 None 就不给位置。
fn write(handles: &Handles<Object<TestHost>>, file: Handle, data: &[u8], offset: Option<i64>) -> Result<u32, Status> {
    let iosb = [0u64; 2];
    let call = Write {
        file,
        event: 0,
        io_status_block: iosb.as_ptr() as u64,
        data: data.as_ptr() as u64,
        length: data.len() as u32,
        byte_offset: offset.as_ref().map_or(0, |o| std::ptr::from_ref(o) as u64),
    };
    file::write(handles, &ProgramMemory::new(), call)
}

type Table = Handles<Object<TestHost>>;

fn add(handles: &Table, fd: impl Into<OwnedFd>) -> Handle {
    handles.insert(Object::File(Arc::new(files::wrap(fd.into(), true).unwrap())), file::FILE_WRITE_DATA)
}

fn scratch(name: &str) -> PathBuf {
    Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("{name}-{}", std::process::id()))
}

/// 几条线程一起写，谁也不盖掉谁：用同一个文件、不给位置；或者各开各的、都写在末尾（写日志的程序这样做）。
#[test]
fn writers_do_not_overwrite_each_other() {
    let _turn = turn();
    for (name, offset) in [("shared", None), ("log", Some(-1))] {
        let (path, handles) = (scratch(name), Table::default());
        let open =
            || std::fs::File::options().create(true).append(false).write(true).truncate(false).open(&path).unwrap();
        let shared = add(&handles, open());
        std::thread::scope(|threads| {
            for who in 1..=8u8 {
                let handles = &handles;
                let h = if offset.is_some() { add(handles, open()) } else { shared };
                threads.spawn(move || {
                    for _ in 0..500 {
                        assert_eq!(write(handles, h, &[who; 3], offset), Ok(3));
                    }
                });
            }
        });
        let written = std::fs::read(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        for who in 1..=8 {
            assert_eq!(written.iter().filter(|b| **b == who).count(), 1500, "{name}：线程 {who}");
        }
        assert!(written.as_chunks::<3>().0.iter().all(|c| c[0] == c[1] && c[1] == c[2]), "{name}");
    }
}

/// 写过一次末尾，不影响后面按当前位置写。
#[test]
fn writing_at_the_end_once_changes_nothing_else() {
    let _turn = turn();
    let path = scratch("end-once");
    std::fs::write(&path, "abcdef").unwrap();
    let handles = Table::default();
    let h = add(&handles, std::fs::File::options().write(true).open(&path).unwrap());
    for (data, offset) in [(b"+", Some(-1)), (b"1", Some(0)), (b"2", None)] {
        assert_eq!(write(&handles, h, data, offset), Ok(1));
    }
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "12cdef+");
    std::fs::remove_file(&path).unwrap();
}

/// `(echo 前; 程序; echo 后) > 文件`：接着前面的写，后面的也接得上。
#[test]
fn a_redirected_file_continues_where_the_shell_was() {
    let _turn = turn();
    let path = scratch("redirected");
    let mut shell = std::fs::File::create(&path).unwrap();
    shell.write_all(b"before ").unwrap();
    let handles = Table::default();
    let h = add(&handles, shell.try_clone().unwrap());
    assert_eq!(write(&handles, h, b"program ", None), Ok(8));
    shell.write_all(b"after").unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "before program after");
    std::fs::remove_file(&path).unwrap();
}

/// 比管道装得下的多得多，读的人又慢，管道还被设成「满了不等」：一个字节都不能少。
#[test]
fn a_full_pipe_is_waited_for() {
    let _turn = turn();
    for flags in [0, libc::O_NONBLOCK] {
        let (mut reader, writer) = std::io::pipe().unwrap();
        unsafe { libc::fcntl(writer.as_raw_fd(), libc::F_SETFL, flags) };
        let sent: Vec<u8> = (0..1_000_000u32).map(|i| (i % 251) as u8).collect();
        let handles = Table::default();
        let h = add(&handles, writer);
        let got = std::thread::scope(|threads| {
            let reading = threads.spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(50));
                let mut got = Vec::new();
                reader.read_to_end(&mut got).unwrap();
                got
            });
            let wrote = write(&handles, h, &sent, None);
            assert_eq!(handles.close(h), Status::SUCCESS);
            let got = reading.join().unwrap();
            assert_eq!(wrote, Ok(1_000_000));
            got
        });
        assert!(got == sent, "flags {flags}：收到 {} 个字节", got.len());
    }
}

/// macOS 一次写不了 2 GB 以上，Windows 的长度可以到 4 GB。
#[test]
fn more_than_macos_takes_at_once() {
    let _turn = turn();
    let len = 0x9000_0000usize;
    let flags = libc::MAP_PRIVATE | libc::MAP_ANON | libc::MAP_NORESERVE;
    let start = unsafe { libc::mmap(null_mut(), len, libc::PROT_READ, flags, -1, 0) };
    assert_ne!(start, libc::MAP_FAILED);
    let data = unsafe { std::slice::from_raw_parts(start.cast::<u8>(), len) };
    let handles = Table::default();
    let h = add(&handles, std::fs::File::options().write(true).open("/dev/null").unwrap());
    assert_eq!(write(&handles, h, data, None), Ok(len as u32));
    unsafe { libc::munmap(start, len) };
}

/// 窗口关了：要报错，不能当成写好了，也不能一直等。
#[test]
fn a_closed_terminal_is_an_error() {
    // 题目正在开的子进程会把 `screen` 也带走，等它们做完
    let _turn = turn();
    let (screen, program) = new_terminal();
    let handles = Table::default();
    let fd = program.as_raw_fd();
    let h = add(&handles, program);
    assert_eq!(unsafe { libc::fcntl(fd, libc::F_GETFD) }, libc::FD_CLOEXEC, "子进程会拿到它");
    assert_eq!(write(&handles, h, b"x", None), Ok(1));
    drop(screen);
    assert_eq!(write(&handles, h, b"x", None), Err(Status::IO_DEVICE_ERROR));
}
