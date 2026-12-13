// SPDX-License-Identifier: LGPL-2.1-or-later
//! API 集合表（ADR 0165）：Wine 的 ntdll.dll 靠 PEB 里的 ApiSetMap 把 `api-ms-win-*` 这些名字换成真正的 dll。
//! 这张表在 `apisetschema.dll` 的 `.apiset` 节里，Wine 的 unix 侧把文件只读地映射进来，填进 PEB；底座照着做。
//! 不执行，arm64 上也能测。
//! 系统启动时放进 `\KnownDlls` 的 dll（ADR 0184）也在这里测，借这里编出来的 dll 当它。
#![cfg(target_os = "macos")]

use base_host::api_sets;
use base_host::calls::Calls;
use base_host::files::MacFile;
use base_host::pages::MacPages;
use base_nt::process::{self, ThisProcess};
use base_nt::space::{Fault, Kind, MEM_COMMIT, PAGE_READONLY};
use base_nt::{Host, Status};
use std::path::PathBuf;
use std::process::Command;
use std::sync::OnceLock;

struct TestHost;
impl Host for TestHost {
    type File = MacFile;
    type Process = NoOther;
    type Pages = MacPages;
}
enum NoOther {}
impl process::Process for NoOther {
    fn is_this_process(&self) -> bool {
        match *self {}
    }
    fn end(&self, _: u32) -> Result<(), Status> {
        match *self {}
    }
}
struct Alone;
impl ThisProcess for Alone {
    fn end_other_threads(&self, _: u32) {}
    fn exit(&self, _: u32) -> ! {
        panic!("这里不该结束进程")
    }
}

fn pages() -> MacPages {
    #[cfg(target_arch = "x86_64")]
    return MacPages::new().unwrap();
    #[cfg(not(target_arch = "x86_64"))]
    MacPages::without_low()
}

/// 编出只有一个 `.apiset` 节的 dll（apiset.c）。没装 mingw-w64 时返回 None 并说明；CI 里设了 KEAINIE_BASE_REQUIRE_MINGW，缺了就失败。
/// 一个测试程序只编一次：两个测试同时编进同一个文件，一个还在写、另一个就去读，会撞上（2026-12-13 提交前的检查里碰到过）。
fn fixture() -> Option<(PathBuf, Vec<u8>)> {
    static BUILT: OnceLock<Option<(PathBuf, Vec<u8>)>> = OnceLock::new();
    BUILT.get_or_init(build).clone()
}

fn build() -> Option<(PathBuf, Vec<u8>)> {
    let out = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("host-apiset-{}.dll", std::process::id()));
    let result = Command::new("x86_64-w64-mingw32-gcc")
        .args(["-O2", "-shared", "-nostdlib", "-ffreestanding", "-Wl,-e,entry", "-Wl,--no-insert-timestamp", "-o"])
        .arg(&out)
        .arg(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/apiset.c"))
        .status();
    match result {
        Ok(status) => {
            assert!(status.success(), "编译测试用的 dll 失败");
            let bytes = std::fs::read(&out).unwrap();
            Some((out, bytes))
        }
        Err(e) if std::env::var_os("KEAINIE_BASE_REQUIRE_MINGW").is_none() => {
            eprintln!("跳过：没有 x86_64-w64-mingw32-gcc（brew install mingw-w64）：{e}");
            None
        }
        Err(e) => panic!("没有 x86_64-w64-mingw32-gcc：{e}"),
    }
}

/// `.apiset` 节在文件里的开头和 VirtualSize
fn section(file: &[u8]) -> (usize, usize) {
    let image = base_pe::Image::parse(file).unwrap();
    let section = image.sections.iter().find(|s| &s.name == b".apiset\0").expect("没有 .apiset 节");
    (section.file_offset as usize, section.virtual_size as usize)
}

#[test]
fn the_table_is_found_where_wines_ntdll_looks() {
    let Some((_, file)) = fixture() else { return };
    let (at, size) = section(&file);
    assert!(size >= 64, "{size}");
    assert_eq!(api_sets::find(&file).ok(), Some(at));

    let changed = |at: usize, bytes: &[u8]| {
        let mut file = file.clone();
        file[at..at + bytes.len()].copy_from_slice(bytes);
        api_sets::find(&file).ok()
    };
    // 版本不是 6 的，Wine 的 ntdll.dll 不认
    assert_eq!(changed(at, &5u32.to_le_bytes()), None);
    // 表说自己比节还大
    assert_eq!(changed(at + 4, &(size as u32 + 1).to_le_bytes()), None);
    assert_eq!(changed(at + 4, &(size as u32).to_le_bytes()), Some(at));
    // 没有叫 .apiset 的节
    let name = file.windows(8).position(|w| w == b".apiset\0").unwrap();
    assert_eq!(changed(name, b".apisex\0"), None);
    // 文件在节的中间断了
    assert!(api_sets::find(&file[..at + size - 1]).is_err());
}

#[test]
fn the_table_is_mapped_read_only_where_the_program_can_see_it() {
    let Some((path, file)) = fixture() else { return };
    let (at, _) = section(&file);
    let calls = Calls::<TestHost, Alone>::new(Alone, pages());
    let table = api_sets::place(&calls, &path).unwrap();

    // 和程序自己 NtCreateSection(SEC_COMMIT)、NtMapViewOfSection 映射的文件一样：映射的、只读的，从文件开头映射
    let info = calls.space.query(table).unwrap();
    assert_eq!((info.state, info.protect, info.kind), (MEM_COMMIT, PAGE_READONLY, Kind::Mapped as u32));
    assert_eq!(table - info.allocation_base, at as u64);
    // 安全：刚映射的，表里说这一页能读
    let version = unsafe { std::ptr::read_unaligned(table as *const u32) };
    assert_eq!(version, 6);
    assert_eq!(calls.space.fault(table, true), Fault::Wrong, "表不能写");

    // 没有这个文件：说清是哪个
    let missing = path.with_file_name("no-such-apisetschema.dll");
    let error = api_sets::place(&calls, &missing).unwrap_err().to_string();
    assert!(error.contains("no-such-apisetschema.dll"), "{error}");
}

/// 系统启动时放进 `\KnownDlls` 的 dll（ADR 0184）：是映像 section，放的句柄关了也一直在；按名字不分大小写打得开，
/// 能要查询和三种映射，要全部权限不行（NtOpenSection/known_dll、/known_dll_other_case、/known_dll_query、/known_dll_all）。
#[test]
fn a_kept_dll_opens_from_known_dlls() {
    use base_nt::names::{Kind as NameKind, Name, OBJ_CASE_INSENSITIVE};
    use base_nt::section::{self, SECTION_ALL_ACCESS, SECTION_MAP_EXECUTE, SECTION_MAP_READ, SECTION_QUERY};
    let Some((path, _)) = fixture() else { return };
    let calls = Calls::<TestHost, Alone>::new(Alone, pages());
    calls.keep_known_image("apiset.dll", std::fs::File::open(&path).unwrap()).unwrap();
    let name = Name::absolute("\\KnownDlls\\APISET.DLL", OBJ_CASE_INSENSITIVE);
    let open = |access| calls.names.open(&calls.handles, &name, NameKind::Section, access);
    let handle = open(SECTION_MAP_READ | SECTION_MAP_EXECUTE).unwrap();
    let kept = section::find(&calls.handles, handle, SECTION_MAP_READ).unwrap();
    assert!(kept.image().is_some(), "要是映像 section");
    assert_eq!(calls.handles.close(handle), Status::SUCCESS);
    assert!(open(SECTION_QUERY).is_ok());
    assert_eq!(open(SECTION_ALL_ACCESS).unwrap_err(), Status::ACCESS_DENIED);
}

/// 钉死的运行时里那份真的 `apisetschema.dll`：和 ntdll.dll 在同一个文件夹。
#[test]
#[ignore = "要本机装了钉死的运行时，scripts/check-base.sh 会带上"]
fn the_runtimes_own_table_is_found() {
    let ntdll = PathBuf::from(std::env::var_os("KEAINIE_BASE_NTDLL").expect("KEAINIE_BASE_NTDLL"));
    let file = std::fs::read(ntdll.with_file_name("apisetschema.dll")).unwrap();
    let at = api_sets::find(&file).unwrap();
    // 开头是 Version、Size、Flags、Count（Wine 的 include/apiset.h）。Wine 11 列了几百个名字
    let count = u32::from_le_bytes(file[at + 12..at + 16].try_into().unwrap());
    assert!(count > 100, "{count}");
}
