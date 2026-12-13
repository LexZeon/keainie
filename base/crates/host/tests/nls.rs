// SPDX-License-Identifier: LGPL-2.1-or-later
//! NLS 表的两个调用（ADR 0166）：Wine 的 ntdll.dll、kernelbase.dll 靠它们拿语言、代码页、排序、规范化的表。
//! 这两个调用没有公开文档，是 Wine 的 ntdll.dll 和它的 unix 侧之间的接口，照 Wine 的 `dlls/ntdll/unix/env.c` 做
//! （LGPL，只为接口）：按种类和编号找到 `share/wine/nls` 里的文件，整个只读地映射进来。不执行，arm64 上也能测。
#![cfg(target_os = "macos")]

use base_host::calls::{Arguments, Calls};
use base_host::files::MacFile;
use base_host::pages::MacPages;
use base_nt::process::{self, ThisProcess};
use base_nt::space::{Kind, MEM_COMMIT, PAGE, PAGE_READONLY};
use base_nt::{Host, Status};
use std::path::Path;
use std::sync::Arc;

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

const GET_SECTION: u32 = 0;
const INITIALIZE: u32 = 1;
/// Wine 的 include/winnls.h 里 NtGetNlsSectionPtr 的种类
const SORT_KEYS: u64 = 9;
const CASE_MAP: u64 = 10;
const CODE_PAGE: u64 = 11;
const NORMALIZE: u64 = 12;
/// 文档「NORM_FORM enumeration」
const NORMALIZATION_C: u64 = 1;
const STATUS_INVALID_PARAMETER_1: Status = Status(0xC000_00EF);

/// 每个文件写满自己的名字，读回来就知道映射的是哪个；比一页长，不是页的整数倍
fn folder() -> tempfile_dir::Dir {
    let dir = tempfile_dir::Dir::new();
    for name in
        ["locale.nls", "sortdefault.nls", "l_intl.nls", "c_1252.nls", "c_437.nls", "normnfc.nls", "normidna.nls"]
    {
        let body: Vec<u8> = name.bytes().cycle().take(PAGE as usize + 100).collect();
        std::fs::write(dir.path().join(name), body).unwrap();
    }
    dir
}

/// 这里只要一个临时文件夹，不为它加依赖
mod tempfile_dir {
    use std::path::{Path, PathBuf};
    pub struct Dir(PathBuf);
    impl Dir {
        pub fn new() -> Dir {
            use std::sync::atomic::{AtomicU32, Ordering};
            static NEXT: AtomicU32 = AtomicU32::new(0);
            let n = NEXT.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!("keainie-nls-{}-{n}", std::process::id()));
            std::fs::create_dir_all(&path).unwrap();
            Dir(path)
        }
        pub fn path(&self) -> &Path {
            &self.0
        }
    }
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}

struct Ask {
    calls: Arc<Calls<TestHost, Alone>>,
    answer: Box<dyn Fn(u32, Arguments) -> u32>,
}

impl Ask {
    fn new(nls: Option<&Path>) -> Ask {
        let calls = Arc::new(Calls::<TestHost, Alone>::new(Alone, pages()));
        if let Some(nls) = nls {
            calls.set_nls_folder(nls.to_path_buf());
        }
        let numbers = [(GET_SECTION, "NtGetNlsSectionPtr"), (INITIALIZE, "NtInitializeNlsFiles")];
        let answer = Box::new(Arc::clone(&calls).by_number(numbers.map(|(n, name)| (n, name.to_string())).into()));
        Ask { calls, answer }
    }

    fn call(&self, number: u32, arguments: &[u64]) -> Status {
        // 安全：参数在这次调用里一直在
        Status((self.answer)(number, unsafe { Arguments::new(arguments.as_ptr()) }))
    }

    /// NtGetNlsSectionPtr(种类, 编号, 不用的, &地址, &大小)
    fn section(&self, kind: u64, id: u64) -> Result<(u64, u64), Status> {
        let (mut at, mut size) = (0u64, 0u64);
        let status = self.call(GET_SECTION, &[kind, id, 0, &raw mut at as u64, &raw mut size as u64]);
        if status != Status::SUCCESS {
            assert_eq!((at, size), (0, 0), "不成的时候不写");
            return Err(status);
        }
        Ok((at, size))
    }

    /// 映射进来的和文件一模一样，大小是视图的大小（取到页）；映射的、只读的
    fn check(&self, (at, size): (u64, u64), file: &Path) {
        let want = std::fs::read(file).unwrap();
        assert_eq!(size, (want.len() as u64).div_ceil(PAGE) * PAGE, "{}", file.display());
        // 安全：刚映射的，下面先查了表
        let info = self.calls.space.query(at).unwrap();
        assert_eq!((info.state, info.protect, info.kind), (MEM_COMMIT, PAGE_READONLY, Kind::Mapped as u32));
        assert_eq!(info.allocation_base, at);
        let got = unsafe { std::slice::from_raw_parts(at as *const u8, want.len()) };
        assert!(got == want.as_slice(), "{}", file.display());
    }
}

#[test]
fn each_kind_of_table_comes_from_its_file() {
    let dir = folder();
    let ask = Ask::new(Some(dir.path()));
    let file = |name: &str| dir.path().join(name);
    ask.check(ask.section(SORT_KEYS, 0).unwrap(), &file("sortdefault.nls"));
    ask.check(ask.section(CASE_MAP, 0).unwrap(), &file("l_intl.nls"));
    ask.check(ask.section(CODE_PAGE, 1252).unwrap(), &file("c_1252.nls"));
    ask.check(ask.section(CODE_PAGE, 437).unwrap(), &file("c_437.nls"));
    ask.check(ask.section(NORMALIZE, NORMALIZATION_C).unwrap(), &file("normnfc.nls"));
    ask.check(ask.section(NORMALIZE, 13).unwrap(), &file("normidna.nls"));
    // 同一张表问两次，各给一个视图（Wine 每次都映射一次）
    let (a, b) = (ask.section(CODE_PAGE, 1252).unwrap(), ask.section(CODE_PAGE, 1252).unwrap());
    assert_ne!(a.0, b.0);
}

#[test]
fn wrong_kinds_and_numbers_say_what_wine_says() {
    let dir = folder();
    let ask = Ask::new(Some(dir.path()));
    // 排序、大小写只有一张，编号不是 0：Wine 答的不一样
    assert_eq!(ask.section(SORT_KEYS, 1), Err(STATUS_INVALID_PARAMETER_1));
    assert_eq!(ask.section(CASE_MAP, 1), Err(Status::UNSUCCESSFUL));
    for kind in [0, 8, 13, 0xffff_ffff] {
        assert_eq!(ask.section(kind, 0), Err(STATUS_INVALID_PARAMETER_1), "{kind}");
    }
    // 没有这一种规范化、没有这个代码页
    assert_eq!(ask.section(NORMALIZE, 3), Err(Status::OBJECT_NAME_NOT_FOUND));
    assert_eq!(ask.section(CODE_PAGE, 936), Err(Status::OBJECT_NAME_NOT_FOUND));
    // 编号只看低 32 位，高位是没清掉的旧东西（见 Arguments）
    ask.check(ask.section(CODE_PAGE, 0xdead_0000_0000_04e4).unwrap(), &dir.path().join("c_1252.nls"));
    // 地址、大小放不了
    let mut size = 0u64;
    assert_eq!(ask.call(GET_SECTION, &[CODE_PAGE, 1252, 0, 0, &raw mut size as u64]), Status::ACCESS_VIOLATION);
    let mut at = 0u64;
    assert_eq!(ask.call(GET_SECTION, &[CODE_PAGE, 1252, 0, &raw mut at as u64, 0]), Status::ACCESS_VIOLATION);
    assert_eq!((at, size), (0, 0));
}

#[test]
fn the_locale_table_and_the_default_locale() {
    let dir = folder();
    let ask = Ask::new(Some(dir.path()));
    let (mut at, mut lcid, mut size) = (0u64, 0u32, 0x1234u64);
    let status = ask.call(INITIALIZE, &[&raw mut at as u64, &raw mut lcid as u64, &raw mut size as u64]);
    assert_eq!(status, Status::SUCCESS);
    ask.check((at, (PAGE + 100).div_ceil(PAGE) * PAGE), &dir.path().join("locale.nls"));
    // 先用 en-US（文档「Language Identifier Constants and Strings」：0x0409）；Wine 不写大小
    assert_eq!((lcid, size), (0x0409, 0x1234));
}

#[test]
fn without_the_folder_nothing_is_found() {
    let ask = Ask::new(None);
    assert_eq!(ask.section(CODE_PAGE, 1252), Err(Status::OBJECT_NAME_NOT_FOUND));
    let (mut at, mut lcid) = (0u64, 0u32);
    let status = ask.call(INITIALIZE, &[&raw mut at as u64, &raw mut lcid as u64, 0]);
    assert_eq!((status, at), (Status::OBJECT_NAME_NOT_FOUND, 0));
}

/// 钉死的运行时里那份真的 NLS 文件夹：在 ntdll.dll 往上三层的 `share/wine/nls`。
#[test]
#[ignore = "要本机装了钉死的运行时，scripts/check-base.sh 会带上"]
fn the_runtimes_own_tables_are_found() {
    let ntdll = std::path::PathBuf::from(std::env::var_os("KEAINIE_BASE_NTDLL").expect("KEAINIE_BASE_NTDLL"));
    let nls = base_host::nls::folder_next_to(&ntdll).unwrap();
    let ask = Ask::new(Some(&nls));
    ask.check(ask.section(CODE_PAGE, 1252).unwrap(), &nls.join("c_1252.nls"));
    ask.check(ask.section(SORT_KEYS, 0).unwrap(), &nls.join("sortdefault.nls"));
    ask.check(ask.section(NORMALIZE, NORMALIZATION_C).unwrap(), &nls.join("normnfc.nls"));
}
