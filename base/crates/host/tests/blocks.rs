// SPDX-License-Identifier: LGPL-2.1-or-later
//! 进程数据块（PEB）、线程数据块（TEB）、启动参数从内存表里要（ADR 0140）：程序查得到，查到的和真 Windows 一样。
//! 线程的栈也从内存表里要，照 exe 文件头的大小预留（ADR 0143）。
//! 对照的是真 Windows 的答案（tools/nt-answers 的 `NtQueryVirtualMemory/start_` 各题，只在整卷里问）。不执行，arm64 上也能测。
#![cfg(target_os = "macos")]

use base_host::blocks::{stack_sizes, ProcessBlocks, PEB_SIZE};
use base_host::calls::Calls;
use base_host::files::MacFile;
use base_host::pages::MacPages;
use base_nt::process::{self, ThisProcess};
use base_nt::space::{Fault, Growth, MEM_FREE};
use base_nt::start::Start;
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

/// 64 位程序的答案。2022 和 2025 两个版本要一样，不一样就说明这条规则跟着版本变，要另想办法。
fn answer(id: &str) -> String {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../tools/nt-answers/windows");
    let [a, b] = ["windows-2022.tsv", "windows-2025.tsv"].map(|file| {
        let text = std::fs::read_to_string(dir.join(file)).unwrap();
        let line = text.lines().find(|line| line.split('\t').next() == Some(id));
        line.unwrap_or_else(|| panic!("{file} 里没有 {id}")).split_once('\t').unwrap().1.to_string()
    });
    assert_eq!(a, b, "{id}：两个版本的答案不一样");
    a
}

/// 写成和题目一样的样子
fn looks(calls: &Calls<TestHost, Alone>, at: u64) -> String {
    let i = calls.space.query(at).unwrap();
    format!("aprot={:x} state={:x} prot={:x} type={:x}", i.allocation_protect, i.state, i.protect, i.kind)
}

/// 和执行 Windows 代码时用的一样大：Wine 的 ntdll.dll 要的 0x3800 字节，后面放底座的 `Thread` 地址（thread.rs）
const TEB_SIZE: usize = 0x4000;

#[test]
fn process_and_thread_blocks_are_where_windows_puts_them() {
    let calls = Arc::new(Calls::<TestHost, Alone>::new(Alone, pages()));
    let mut process = ProcessBlocks::new(Arc::clone(&calls) as _, TEB_SIZE).unwrap();
    let peb = process.peb() as u64;

    // 启动参数另一块。真 Windows 的不从页开头放（前面还有别的，偏移每个版本不一样），程序不该依赖；底座从块的开头放
    let image_base = 0x1_4000_0000;
    let start = Start {
        image: "C:\\a.exe",
        directory: "C:\\",
        command_line: "a.exe",
        environment: &[],
        input: 4,
        output: 8,
        error: 12,
        startup: &base_nt::start::Startup::default(),
    };
    // 有线程以前备，和真启动的顺序一样（拿着 TEB 时编译器不让改）
    process.set_start(&start, image_base, (0x10_0000, 0x1000)).unwrap();
    // 安全：PEB 是自己的，没有别人在写；0x10 是映像基址、0x20 是启动参数（文档「PEB structure」，见 base_nt::start）
    let (base, parameters) = unsafe { (*(peb as *const u64).add(2), *(peb as *const u64).add(4)) };
    assert_eq!(base, image_base);
    assert_eq!(looks(&calls, parameters), answer("NtQueryVirtualMemory/start_parameters"));
    let where_ = calls.space.query(parameters).unwrap();
    assert_eq!(answer("NtQueryVirtualMemory/start_parameters_where"), "same_alloc_as_peb=0 page_aligned=0");
    assert_ne!(where_.allocation_base, peb, "和 PEB 不在同一块");
    assert_eq!(where_.allocation_base, parameters, "底座从块的开头放");
    // 里面就是摆好的启动参数
    let laid = start.lay_out(parameters).unwrap();
    // 安全：刚放进去的，一样长
    assert_eq!(unsafe { std::slice::from_raw_parts(parameters as *const u8, laid.len()) }, &laid[..]);

    let main = process.teb().unwrap();
    let teb = main.base() as u64;

    // 都是程序私有的、已提交、能读能写；PEB 和主线程的 TEB 在同一块里。隔多远真 Windows 两次运行都不一样，
    // 底座取见得最多的：TEB 紧接着 PEB
    assert_eq!(looks(&calls, peb), answer("NtQueryVirtualMemory/start_peb"));
    assert_eq!(looks(&calls, teb), answer("NtQueryVirtualMemory/start_teb"));
    let (p, t) = (calls.space.query(peb).unwrap(), calls.space.query(teb).unwrap());
    let together = format!("same_alloc={}", u8::from(p.allocation_base == t.allocation_base));
    assert_eq!(together, answer("NtQueryVirtualMemory/start_peb_and_teb"));
    assert_eq!(p.allocation_base, peb, "PEB 在那一块的开头");
    assert_eq!(teb - peb, PEB_SIZE as u64);
    // TEB 是清零的
    // 安全：刚要来的，能读
    assert!(unsafe { std::slice::from_raw_parts(teb as *const u8, TEB_SIZE) }.iter().all(|&b| b == 0));

    // 别的线程的 TEB 另要一块，线程结束时还回去
    let other = process.teb().unwrap();
    let second = other.base() as u64;
    assert_eq!(looks(&calls, second), answer("NtQueryVirtualMemory/start_teb"));
    assert_eq!(calls.space.query(second).unwrap().allocation_base, second);
    drop(other);
    assert_eq!(calls.space.query(second).unwrap().state, MEM_FREE);

    // 主线程结束，它的 TEB 留在 PEB 那一块里，不还；后来的线程不再用那个位置，另要
    drop(main);
    assert_eq!(looks(&calls, teb), answer("NtQueryVirtualMemory/start_teb"));
    let later = process.teb().unwrap();
    assert_ne!(later.base() as u64, teb);
    drop(later);

    // 进程没了，PEB 那一块和启动参数都还回去
    drop(process);
    for at in [peb, teb, parameters] {
        assert_eq!(calls.space.query(at).unwrap().state, MEM_FREE, "{at:x}");
    }
}

/// 启动参数只能备一次：第二次会把前一份丢在内存表里
#[test]
fn start_is_set_once() {
    let calls = Arc::new(Calls::<TestHost, Alone>::new(Alone, pages()));
    let mut process = ProcessBlocks::new(Arc::clone(&calls) as _, TEB_SIZE).unwrap();
    let start = Start {
        image: "C:\\a.exe",
        directory: "C:\\",
        command_line: "a",
        environment: &[],
        input: 0,
        output: 0,
        error: 0,
        startup: &base_nt::start::Startup::default(),
    };
    process.set_start(&start, 0x1_4000_0000, (0x10_0000, 0x1000)).unwrap();
    assert!(process.set_start(&start, 0x1_4000_0000, (0x10_0000, 0x1000)).is_err());
}

const PAGE: u64 = 0x1000;

/// 主线程的栈：照 exe 文件头预留，最上面提交，下面一页保护页；碰到保护页往下长一页，程序收不到异常。
/// 文件头里的大小是编译器定的（gcc 默认预留 2 MB，MSVC 1 MB，提交都是一页），两种都要照答案摆。
#[test]
fn the_main_stack_is_where_windows_puts_it() {
    for header in [(0x20_0000, 0x1000), (0x10_0000, 0x1000)] {
        main_stack_with(header);
    }
}

fn main_stack_with(header: (u64, u64)) {
    let calls = Arc::new(Calls::<TestHost, Alone>::new(Alone, pages()));
    let mut process = ProcessBlocks::new(Arc::clone(&calls) as _, TEB_SIZE).unwrap();
    let start = Start {
        image: "C:\\a.exe",
        directory: "C:\\",
        command_line: "a",
        environment: &[],
        input: 0,
        output: 0,
        error: 0,
        startup: &base_nt::start::Startup::default(),
    };
    process.set_start(&start, 0x1_4000_0000, header).unwrap();
    let stack = process.stack().unwrap();
    let (bottom, top, limit) = (stack.bottom() as u64, stack.top() as u64, stack.limit() as u64);

    // 正在用的一段：从 StackLimit 到 StackBase 连成一整块，能读能写
    let here = calls.space.query(top - 0x100).unwrap();
    let used = calls.space.query(limit).unwrap();
    let got = format!(
        "{} top_is_stack_base={} limit_to_base_one_region={}",
        looks(&calls, top - 0x100),
        u8::from(here.base + here.size == top),
        u8::from(used.base == limit && used.base + used.size == top)
    );
    assert_eq!(got, answer("NtQueryVirtualMemory/start_stack_here"));

    // 下面一页是保护页，和栈是同一块
    let guard = calls.space.query(limit - PAGE).unwrap();
    let got = format!(
        "{} same_alloc={} size={:x}",
        looks(&calls, limit - PAGE),
        u8::from(guard.allocation_base == here.allocation_base),
        guard.size
    );
    assert_eq!(got, answer("NtQueryVirtualMemory/start_stack_guard"));

    // 最下面只是预留；预留的正好是文件头里写的
    let low = calls.space.query(here.allocation_base).unwrap();
    let got = format!(
        "state={:x} prot={:x} type={:x} reserve_is_header={}",
        low.state,
        low.protect,
        low.kind,
        u8::from(top - here.allocation_base == header.0)
    );
    assert_eq!(got, answer("NtQueryVirtualMemory/start_stack_bottom"));
    assert_eq!(here.allocation_base, bottom);

    // 往下长：照题目，从保护页开始一页一页往下写 3 页。碰到保护页时内存表先去掉保护（ADR 0141），再看是不是这条线程的栈
    // 长的时候程序收不到异常（hits=0）：每一页都该长
    let (hits, mut now) = (0, limit);
    for i in 1..=3 {
        let at = limit - i * PAGE;
        match calls.space.fault(at, true) {
            Fault::Guard => match stack.grow(at, 0) {
                Some(Growth::Grew(next)) => now = next,
                other => panic!("{at:x} 该长：{other:?}"),
            },
            other => panic!("{at:x}：{other:?}"),
        }
    }
    let used = calls.space.query(now).unwrap();
    let got = format!(
        "hits={hits} moved={:x} guard_below={:x} one_region={}",
        limit - now,
        calls.space.query(now - PAGE).unwrap().protect,
        u8::from(used.base + used.size == top)
    );
    assert_eq!(got, answer("NtQueryVirtualMemory/start_stack_grow"));

    // 别处的保护页不归栈管：交给程序（还不会，见 ADR 0141）
    let other =
        calls.space.allocate(0, 0, 2 * PAGE, base_nt::space::MEM_RESERVE | base_nt::space::MEM_COMMIT, 0x104).unwrap();
    assert_eq!(calls.space.fault(other.start, false), Fault::Guard);
    assert_eq!(stack.grow(other.start, 0), None);

    // 别的线程的栈另要一块，各长各的：这条线程不替它长
    let second = process.stack().unwrap();
    let theirs = second.limit() as u64 - PAGE;
    assert_ne!(second.bottom(), stack.bottom());
    assert_eq!(calls.space.fault(theirs, true), Fault::Guard);
    assert_eq!(stack.grow(theirs, 0), None);
    assert_eq!(second.grow(theirs, 0), Some(Growth::Grew(theirs)));
    drop(second);

    // 一直往下用到栈用完（答案 stack_overflow，ADR 0146、0247）：底座只跑 64 位，保底按默认的 2 页，碰到离底 3 页的保护页时
    // 答「用完了」，新的栈底离底 1 页（limit_left=1000），要把 STATUS_STACK_OVERFLOW 交给程序。保底那几页已经提交，最底下一页只预留
    let mut at = now - PAGE;
    let used_up = loop {
        assert_eq!(calls.space.fault(at, true), Fault::Guard, "{at:x}");
        match stack.grow(at, 0) {
            Some(Growth::Grew(next)) => at = next - PAGE,
            other => break other,
        }
    };
    assert_eq!(used_up, Some(Growth::Overflow(bottom + PAGE)));
    assert_eq!(at - bottom, 3 * PAGE, "64 位在离底 3 页的地方用完");
    assert_eq!(looks(&calls, bottom + PAGE), looks(&calls, top - 0x100), "保底那几页提交了，和用着的一样");
    assert_eq!(calls.space.query(bottom).unwrap().state, base_nt::space::MEM_RESERVE, "最底下一页只预留");
    assert_eq!(calls.space.fault(bottom, true), Fault::Wrong);

    // 程序设了保底（SetThreadStackGuarantee 0x2345，按页向上取整是 3 页）：离底「1 + 3」页时用完（答案 stack_overflow_guarantee_odd）
    let other = process.stack().unwrap();
    let other_bottom = other.bottom() as u64;
    let mut at = other.limit() as u64 - PAGE;
    let used_up = loop {
        assert_eq!(calls.space.fault(at, true), Fault::Guard, "{at:x}");
        match other.grow(at, 0x2345) {
            Some(Growth::Grew(next)) => at = next - PAGE,
            other => break other,
        }
    };
    assert_eq!(used_up, Some(Growth::Overflow(other_bottom + PAGE)));
    assert_eq!(at - other_bottom, 4 * PAGE, "保底 3 页时在离底 4 页的地方用完");
    drop(other);

    // 线程结束，栈还回去
    drop(stack);
    assert_eq!(calls.space.query(bottom).unwrap().state, MEM_FREE);
}

/// 大小照文档「Thread Stack Size」取整：预留的取到分配粒度（64 KB）的整数倍，提交的取到页；
/// 提交的不比预留的小，预留的就是提交的取到 1 MB 的整数倍。最下面一页留作保护页（文档：栈最多长到预留的减一页），
/// 所以提交的最多是预留的减一页：两个一样大时真 Windows 怎么摆，文档没说，还没问（ADR 0143）
#[test]
fn stack_sizes_are_rounded_like_the_documentation_says() {
    assert_eq!(stack_sizes(0x20_0000, 0x1000).unwrap(), (0x20_0000, 0x1000));
    assert_eq!(stack_sizes(0x10_0001, 0x1001).unwrap(), (0x11_0000, 0x2000));
    assert_eq!(stack_sizes(0x10_0000, 0x10_0000).unwrap(), (0x10_0000, 0xf_f000));
    assert_eq!(stack_sizes(0x10_0000, 0x18_0000).unwrap(), (0x20_0000, 0x18_0000));
    assert_eq!(stack_sizes(0x11_0000, 0x11_0000).unwrap(), (0x20_0000, 0x11_0000));
    // 预留的比提交的一页还小（一样大也算）：1 MB；刚够 64 KB 的就是 64 KB（线程题 reserve_4k、reserve_64k）
    assert_eq!(stack_sizes(0x1000, 0x1000).unwrap(), (0x10_0000, 0x1000));
    assert_eq!(stack_sizes(0x1_0000, 0x1000).unwrap(), (0x1_0000, 0x1000));
    // 文件头写 0 的：至少提交一页，预留 1 MB
    assert_eq!(stack_sizes(0, 0).unwrap(), (0x10_0000, 0x1000));
    // 大到放不下的不回绕
    assert!(stack_sizes(u64::MAX, 0x1000).is_err());
    assert!(stack_sizes(0x10_0000, u64::MAX).is_err());
}

/// 预留 64 KB 的栈：整块提交，再摆回去。摆回去以后和一开始一样长（提交的、保护页、只预留的），往下长到底照样算用完
#[test]
fn a_small_stack_opens_whole_and_settles_back() {
    let calls = Arc::new(Calls::<TestHost, Alone>::new(Alone, pages()));
    let process = ProcessBlocks::new(Arc::clone(&calls) as _, TEB_SIZE).unwrap();
    let stack = process.stack_sized(0x1_0000, 0x1000).unwrap();
    let (bottom, top, limit) = (stack.bottom() as u64, stack.top() as u64, stack.limit() as u64);
    assert_eq!(top - bottom, 0x1_0000);
    let committed = |at: u64| {
        let i = calls.space.query(at).unwrap();
        (i.state == base_nt::space::MEM_COMMIT, i.protect)
    };
    assert!(stack.open());
    for page in 0..16 {
        assert_eq!(committed(bottom + page * 0x1000), (true, 4), "第 {page} 页");
    }
    // 起始那几层用着上面三页：从那里往下摆
    let limit = limit - 0x2000;
    assert!(stack.settle(limit));
    assert_eq!(committed(limit), (true, 4));
    assert_eq!(committed(limit - 0x1000), (true, 0x104), "保护页");
    assert!(!committed(limit - 0x2000).0);
    assert!(!committed(bottom).0);
    // 一页一页长，碰到离底 3 页的地方算用完
    let mut at = limit - 0x1000;
    loop {
        assert_eq!(calls.space.fault(at, true), Fault::Guard, "{:x}", at - bottom);
        match stack.grow(at, 0).unwrap() {
            Growth::Grew(new) => assert_eq!(new, at),
            Growth::Overflow(new) => {
                assert_eq!((at - bottom, new - bottom), (0x3000, 0x1000));
                break;
            }
        }
        at -= 0x1000;
    }
    // 提交得多、离底近的，保护页最低放在离底两页（真 Windows 的 small_stack_d000 也收得到栈用完）；再低的没有保护页，底下只预留
    for (at, guard) in [(0x4000, Some(0x3000)), (0x3000, Some(0x2000)), (0x2000, None), (0x1000, None)] {
        assert!(stack.open() && stack.settle(bottom + at), "{at:#x}");
        assert_eq!(committed(bottom + at), (true, 4), "{at:#x}");
        if let Some(guard) = guard {
            assert_eq!(committed(bottom + guard), (true, 0x104), "{at:#x}");
        }
        assert!(!committed(bottom + guard.unwrap_or(at) - 0x1000).0, "{at:#x}");
        assert!(!committed(bottom).0, "{at:#x}");
    }
    // 连最底下一页都用着的不摆，什么也不动
    assert!(stack.open());
    assert!(!stack.settle(bottom));
    assert_eq!(committed(bottom), (true, 4));
}
