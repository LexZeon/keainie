// SPDX-License-Identifier: LGPL-2.1-or-later
//! 按模块分账（ADR 0299，第一性 3）：每帧的指令花在谁身上。只在 `--features count` 编进去。
//!
//! 设了 `KEAINIE_BASE_PROFILE=<文件>` 才开：一条线程每毫秒取一次这个进程里**正在跑**的线程（`thread_info` 的
//! THREAD_BASIC_INFO 说 TH_STATE_RUNNING 的）的指令地址（`thread_get_state`，Rosetta 下取的是 x86 的 rip），
//! 记到它落在的模块上：Windows 的映像按底座映射的视图对（[`base_nt::space::Space::image_views`]，名字是文件名），
//! 别的用 `dladdr` 问是哪个 Mac 的库（底座自己、系统库、Metal……），都对不上的记成「别处」（Windows 代码申请来、
//! 自己写进去的那种）。都是公开的 Mach、dyld 接口。
//!
//! 每秒往文件追加一块累计表：块头 `@ <开始以后多少纳秒>\t<取了几轮>`，每行 `<win 或 mac> <名字>\t<函数>\t<线程>\t<经由>\t<几次>`
//! （ADR 0300：Mac 的库里按 `dladdr` 给的最近的符号分，Windows 的映像、别处函数写 `-`；线程是它的名字。
//! ADR 0301：经由是顺着帧指针往上的库，从里往外最多 6 个，见 [`chain`]；读栈时不停住那条线程）。
//! 量一段时间：两头的块相减（`tools/base-perf/module-share.py`）。取样本身也花 CPU（每轮把每条线程问一遍），
//! 所以量分数的底座不带它，只在找谁最贵时开。

use std::collections::HashMap;
use std::io::Write;
use std::ops::Range;
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// 映射着的 Windows 映像：放在哪、从哪个文件来的
pub type Views = Vec<(Range<u64>, Option<PathBuf>)>;

unsafe extern "C" {
    fn thread_get_state(
        thread: libc::mach_port_t,
        flavor: libc::c_int,
        state: *mut u32,
        count: *mut libc::mach_msg_type_number_t,
    ) -> libc::kern_return_t;
    fn mach_port_deallocate(task: libc::mach_port_t, name: libc::mach_port_t) -> libc::kern_return_t;
    /// `<mach/vm_map.h>`：读本进程的内存，读不到（没映射）就答错，不会像直接解引用那样崩
    fn vm_read_overwrite(
        task: libc::mach_port_t,
        address: libc::vm_address_t,
        size: libc::vm_size_t,
        data: libc::vm_address_t,
        out_size: *mut libc::vm_size_t,
    ) -> libc::kern_return_t;
    /// `<mach/mach_init.h>` 的 `mach_task_self()` 就是读它
    static mach_task_self_: libc::mach_port_t;
}

/// `<mach/i386/thread_status.h>`：x86_THREAD_STATE64，21 个 64 位寄存器，rip 是第 17 个，rbp 第 7 个；没有放返回地址的寄存器
#[cfg(target_arch = "x86_64")]
const STATE: (libc::c_int, usize, usize, usize, Option<usize>) = (4, 21, 16, 6, None);
/// `<mach/arm/thread_status.h>`：ARM_THREAD_STATE64，x0～x28、fp、lr、sp、pc、cpsr 和 flags，pc 是第 33 个，fp 第 30 个，lr 第 31 个
#[cfg(target_arch = "aarch64")]
const STATE: (libc::c_int, usize, usize, usize, Option<usize>) = (6, 34, 32, 29, Some(30));
/// 往上最多找几层
const DEPTH: usize = 32;

/// 取到的一次：指令地址，哪条线程（线程的名字，底座的 Windows 线程叫 `windows-main`、`windows-<号>`，没名字的是「(无名)」）
pub struct Sample {
    pub at: u64,
    pub thread: String,
    /// 顺着帧指针往上找到的返回地址，从里往外（ADR 0301）。没有帧指针的那一层（叶子函数、系统调用的桩）会跳过
    pub callers: Vec<u64>,
}

/// 这个进程里正在跑的线程（除了 `skip`）此刻的指令地址
pub fn running_addresses(skip: libc::mach_port_t) -> Vec<Sample> {
    let mut found = Vec::new();
    let mut list: libc::thread_act_array_t = std::ptr::null_mut();
    let mut count: libc::mach_msg_type_number_t = 0;
    // 安全：系统把线程表写进它分配的内存，下面用完还回去
    let task = unsafe { mach_task_self_ };
    if unsafe { libc::task_threads(task, &mut list, &mut count) } != 0 {
        return found;
    }
    // 安全：上面成功了，表里有 count 个端口
    let threads = unsafe { std::slice::from_raw_parts(list, count as usize) };
    for &thread in threads {
        if thread != skip {
            if let Some(sample) = address_if_running(thread) {
                found.push(sample);
            }
        }
        // 安全：task_threads 给每个端口加了一次引用
        unsafe { mach_port_deallocate(task, thread) };
    }
    // 安全：还回 task_threads 分配的表
    unsafe {
        libc::vm_deallocate(
            task,
            list as libc::vm_address_t,
            count as usize * std::mem::size_of::<libc::thread_act_t>(),
        )
    };
    found
}

fn address_if_running(thread: libc::mach_port_t) -> Option<Sample> {
    // THREAD_EXTENDED_INFO 一次给运行状态和名字（`<mach/thread_info.h>`）
    // 安全：往栈上的结构里写，大小照 THREAD_EXTENDED_INFO_COUNT
    let mut info: libc::thread_extended_info = unsafe { std::mem::zeroed() };
    let mut size = libc::THREAD_EXTENDED_INFO_COUNT;
    let asked =
        unsafe { libc::thread_info(thread, libc::THREAD_EXTENDED_INFO as u32, (&raw mut info).cast(), &mut size) };
    if asked != 0 || info.pth_run_state != libc::TH_STATE_RUNNING {
        return None;
    }
    // 不先停住它：停住再放开会打乱它的节奏（试过：乙的主线程在 sdl2.dll 里等时间的多了近两倍、画的帧少了一半，ADR 0301）。
    // 它一边跑一边读，读到的链偶尔是撕开的，只是那一次不准；读不到的地方 vm_read_overwrite 答错，不会崩
    let (flavor, words, pc, fp, lr) = STATE;
    let mut state = [0u64; 34];
    let mut size = (words * 2) as libc::mach_msg_type_number_t;
    // 安全：往栈上的数组里写，最多 `size` 个 32 位字
    let got = unsafe { thread_get_state(thread, flavor, state.as_mut_ptr().cast(), &mut size) };
    let mut callers = [0u64; DEPTH];
    let mut n = 0;
    if got == 0 {
        if let Some(lr) = lr {
            callers[0] = state[lr];
            n = 1;
        }
        // 帧指针指着 [上一层的帧指针, 返回地址]；往上要越来越大，不然就是乱的
        let mut frame = state[fp];
        while n < DEPTH && frame != 0 && frame % 8 == 0 {
            let mut pair = [0u64; 2];
            let mut read: libc::vm_size_t = 0;
            // 安全：读到栈上的数组里，读不到答错
            let ok = unsafe { vm_read_overwrite(mach_task_self_, frame as _, 16, pair.as_mut_ptr() as _, &mut read) };
            if ok != 0 || read != 16 || pair[1] == 0 {
                break;
            }
            callers[n] = pair[1];
            n += 1;
            if pair[0] <= frame {
                break;
            }
            frame = pair[0];
        }
    }
    if got != 0 {
        return None;
    }
    // 安全：名字是以 0 结尾的（不够长的补 0）
    let name = unsafe { std::ffi::CStr::from_ptr(info.pth_name.as_ptr()) }.to_string_lossy();
    let thread = if name.is_empty() { "(无名)".to_string() } else { name.into_owned() };
    Some(Sample { at: state[pc], thread, callers: callers[..n].to_vec() })
}

/// 返回地址换成「经由哪些库」：每个换成模块名（`name`，去掉前面的 win、mac），连着一样的并成一个，最多 6 个，从里往外用 ` < ` 连
pub fn chain(callers: &[u64], name: impl Fn(u64) -> String) -> String {
    let mut libs: Vec<String> = Vec::new();
    for &at in callers {
        let full = name(at);
        let short = full.split_once(' ').map_or(full.as_str(), |(_, rest)| rest).to_string();
        if libs.last() != Some(&short) {
            libs.push(short);
            if libs.len() == 6 {
                break;
            }
        }
    }
    if libs.is_empty() {
        "-".to_string()
    } else {
        libs.join(" < ")
    }
}

/// Mac 这边的哪个库、库里离它最近的符号（`dladdr`）：库的文件名，符号名（没有的是 None）
pub fn mac_place(at: u64) -> Option<(String, Option<String>)> {
    // 安全：dladdr 只往 info 里写
    let mut info: libc::Dl_info = unsafe { std::mem::zeroed() };
    if unsafe { libc::dladdr(at as *const libc::c_void, &mut info) } == 0 || info.dli_fname.is_null() {
        return None;
    }
    // 安全：dladdr 给的是以 0 结尾的路径、符号名
    let path = unsafe { std::ffi::CStr::from_ptr(info.dli_fname) }.to_string_lossy();
    let symbol = (!info.dli_sname.is_null())
        .then(|| unsafe { std::ffi::CStr::from_ptr(info.dli_sname) }.to_string_lossy().into_owned());
    Some((path.rsplit('/').next().unwrap_or(&path).to_string(), symbol))
}

/// 指令地址记到哪一栏：Windows 的映像、Mac 的库、别处
pub fn module_of(at: u64, views: &Views, mac: impl FnOnce(u64) -> Option<String>) -> String {
    let i = views.partition_point(|(range, _)| range.start <= at);
    if let Some((range, from)) = i.checked_sub(1).map(|i| &views[i]) {
        if range.contains(&at) {
            let name = from.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().to_lowercase());
            return format!("win {}", name.unwrap_or_else(|| "?".into()));
        }
    }
    mac(at).map_or_else(|| "别处".to_string(), |name| format!("mac {name}"))
}

/// 设了 `KEAINIE_BASE_PROFILE` 的话开取样线程。`views` 每秒问一次映射着的 Windows 映像
pub fn start(views: impl Fn() -> Views + Send + 'static) {
    let Some(path) = std::env::var_os("KEAINIE_BASE_PROFILE").filter(|p| !p.is_empty()) else {
        return;
    };
    let spawned = std::thread::Builder::new().name("keainie-profile".into()).spawn(move || {
        // 开子进程的程序各写各的：文件名里的 %p 换成进程号
        let path = std::path::PathBuf::from(path.to_string_lossy().replace("%p", &std::process::id().to_string()));
        let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(&path) else {
            eprintln!("底座：分账的文件打不开：{}", path.to_string_lossy());
            return;
        };
        // 安全：自己这条线程的端口（不加引用，不用还）
        let me = unsafe { libc::pthread_mach_thread_np(libc::pthread_self()) };
        let start = Instant::now();
        let (mut counts, mut rounds) = (HashMap::<String, u64>::new(), 0u64);
        let mut table = views();
        let mut written = Instant::now();
        loop {
            std::thread::sleep(Duration::from_millis(1));
            rounds += 1;
            for Sample { at, thread, callers } in running_addresses(me) {
                // Mac 的库里再分到函数（ADR 0300）；Windows 的映像、别处只到模块
                let mut symbol = None;
                let module = module_of(at, &table, |at| {
                    mac_place(at).map(|(lib, f)| {
                        symbol = f;
                        lib
                    })
                });
                let symbol = symbol.unwrap_or_else(|| "-".into());
                // 经由哪些库（ADR 0301）
                let via = chain(&callers, |at| module_of(at, &table, |at| mac_place(at).map(|(lib, _)| lib)));
                *counts.entry(format!("{module}\t{symbol}\t{thread}\t{via}")).or_default() += 1;
            }
            if written.elapsed() >= Duration::from_secs(1) {
                written = Instant::now();
                table = views();
                let mut block = format!("@ {}\t{rounds}\n", start.elapsed().as_nanos());
                let mut rows: Vec<_> = counts.iter().collect();
                rows.sort();
                for (name, n) in rows {
                    block.push_str(&format!("{name}\t{n}\n"));
                }
                if file.write_all(block.as_bytes()).is_err() {
                    return;
                }
            }
        }
    });
    if spawned.is_err() {
        eprintln!("底座：分账的线程开不了");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::sync::Arc;

    #[inline(never)]
    fn spin(stop: &AtomicBool, sink: &AtomicU64) {
        while !stop.load(Ordering::Relaxed) {
            sink.fetch_add(1, Ordering::Relaxed);
        }
    }

    #[test]
    fn a_busy_thread_is_found_in_this_program() {
        // 一条一直在算的线程：取样取得到它，地址落在这个测试程序自己里（Rosetta 下取的是 x86 的地址，也一样）
        let (stop, sink) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicU64::new(0)));
        let busy = {
            let (stop, sink) = (stop.clone(), sink.clone());
            std::thread::Builder::new().name("busy-test".into()).spawn(move || spin(&stop, &sink)).unwrap()
        };
        std::thread::sleep(Duration::from_millis(20));
        let me = unsafe { libc::pthread_mach_thread_np(libc::pthread_self()) };
        let program = std::env::current_exe().unwrap().file_name().unwrap().to_string_lossy().into_owned();
        let mut here = 0;
        for _ in 0..50 {
            // 按线程、按 Mac 库里的函数分（ADR 0300）：取到的带着线程的名字，dladdr 说得出落在哪个函数里
            let found = running_addresses(me);
            // （debug 编法里原子操作不内联，符号多半是 atomic 的 load、fetch_add，不一定是 spin 自己）
            // 顺着帧指针往上（ADR 0301）：一直找得到线程起点所在的 libsystem_pthread
            let in_spin = |s: &Sample| {
                s.thread == "busy-test"
                    && mac_place(s.at).is_some_and(|(lib, symbol)| lib == program && symbol.is_some())
                    && s.callers
                        .iter()
                        .any(|&at| mac_place(at).is_some_and(|(lib, _)| lib == "libsystem_pthread.dylib"))
            };
            if found.iter().any(in_spin) {
                here += 1;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        stop.store(true, Ordering::Relaxed);
        busy.join().unwrap();
        assert!(here >= 40, "50 轮里只有 {here} 轮取到它在 {program} 里、带着函数名、找得到线程起点");
    }

    #[test]
    fn callers_become_a_chain_of_libraries() {
        // 返回地址换成库名，连着一样的并成一个，最多 6 个，从里往外
        let name = |at: u64| match at >> 8 {
            1 => "mac IOKit".to_string(),
            2 => "mac IOGPU".to_string(),
            3 => "mac Metal".to_string(),
            _ => "win d3d11.dll".to_string(),
        };
        assert_eq!(chain(&[0x100, 0x180, 0x200, 0x300, 0x310, 0x400], name), "IOKit < IOGPU < Metal < d3d11.dll");
        assert_eq!(chain(&[], name), "-");
        let many: Vec<u64> = (0..20).map(|i| (i % 4 + 1) << 8).collect();
        assert_eq!(chain(&many, name).split(" < ").count(), 6);
    }

    #[test]
    fn addresses_go_to_the_image_they_are_in() {
        let views: Views = vec![
            (0x1000..0x3000, Some(PathBuf::from("/x/Game.EXE"))),
            (0x5000..0x6000, Some(PathBuf::from("/runtime/d3d11.dll"))),
            (0x8000..0x9000, None),
        ];
        let none = |_| None;
        assert_eq!(module_of(0x1000, &views, none), "win game.exe");
        assert_eq!(module_of(0x2fff, &views, none), "win game.exe");
        assert_eq!(module_of(0x5800, &views, none), "win d3d11.dll");
        assert_eq!(module_of(0x8000, &views, none), "win ?");
        assert_eq!(module_of(0x3000, &views, none), "别处");
        assert_eq!(module_of(0x4000, &views, |_| Some("Metal".into())), "mac Metal");
        assert_eq!(module_of(0x10, &views, none), "别处");
    }
}
