// SPDX-License-Identifier: LGPL-2.1-or-later
//! 按模块分账（ADR 0299，第一性 3）：每帧的指令花在谁身上。只在 `--features count` 编进去。
//!
//! 设了 `KEAINIE_BASE_PROFILE=<文件>` 才开：一条线程每毫秒取一次这个进程里**正在跑**的线程（`thread_info` 的
//! THREAD_BASIC_INFO 说 TH_STATE_RUNNING 的）的指令地址（`thread_get_state`，Rosetta 下取的是 x86 的 rip），
//! 记到它落在的模块上：Windows 的映像按底座映射的视图对（[`base_nt::space::Space::image_views`]，名字是文件名），
//! 别的用 `dladdr` 问是哪个 Mac 的库（底座自己、系统库、Metal……），都对不上的记成「别处」（Windows 代码申请来、
//! 自己写进去的那种）。都是公开的 Mach、dyld 接口。
//!
//! 每秒往文件追加一块累计表：块头 `@ <开始以后多少纳秒>\t<取了几轮>`，每行 `<win 或 mac> <名字>\t<几次>`。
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
    /// `<mach/mach_init.h>` 的 `mach_task_self()` 就是读它
    static mach_task_self_: libc::mach_port_t;
}

/// `<mach/i386/thread_status.h>`：x86_THREAD_STATE64，21 个 64 位寄存器，rip 是第 17 个
#[cfg(target_arch = "x86_64")]
const STATE: (libc::c_int, usize, usize) = (4, 21, 16);
/// `<mach/arm/thread_status.h>`：ARM_THREAD_STATE64，x0～x28、fp、lr、sp、pc、cpsr 和 flags，pc 是第 33 个
#[cfg(target_arch = "aarch64")]
const STATE: (libc::c_int, usize, usize) = (6, 34, 32);

/// 这个进程里正在跑的线程（除了 `skip`）此刻的指令地址
pub fn running_addresses(skip: libc::mach_port_t) -> Vec<u64> {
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
            if let Some(at) = address_if_running(thread) {
                found.push(at);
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

fn address_if_running(thread: libc::mach_port_t) -> Option<u64> {
    // 安全：往栈上的结构里写，大小照 THREAD_BASIC_INFO_COUNT
    let mut info: libc::thread_basic_info = unsafe { std::mem::zeroed() };
    let mut size = libc::THREAD_BASIC_INFO_COUNT;
    let asked = unsafe { libc::thread_info(thread, libc::THREAD_BASIC_INFO as u32, (&raw mut info).cast(), &mut size) };
    if asked != 0 || info.run_state != libc::TH_STATE_RUNNING {
        return None;
    }
    let (flavor, words, pc) = STATE;
    let mut state = [0u64; 34];
    let mut size = (words * 2) as libc::mach_msg_type_number_t;
    // 安全：往栈上的数组里写，最多 `size` 个 32 位字
    let got = unsafe { thread_get_state(thread, flavor, state.as_mut_ptr().cast(), &mut size) };
    (got == 0).then_some(state[pc])
}

/// Mac 这边的哪个库（`dladdr`）：文件名
pub fn mac_library(at: u64) -> Option<String> {
    // 安全：dladdr 只往 info 里写
    let mut info: libc::Dl_info = unsafe { std::mem::zeroed() };
    if unsafe { libc::dladdr(at as *const libc::c_void, &mut info) } == 0 || info.dli_fname.is_null() {
        return None;
    }
    // 安全：dladdr 给的是以 0 结尾的路径
    let path = unsafe { std::ffi::CStr::from_ptr(info.dli_fname) }.to_string_lossy();
    Some(path.rsplit('/').next().unwrap_or(&path).to_string())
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
        let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(&path) else {
            eprintln!("底座：分账的文件打不开：{}", path.to_string_lossy());
            return;
        };
        // 安全：自己这条线程的端口（不加引用，不用还）
        let me = unsafe { libc::pthread_mach_thread_np(libc::pthread_self()) };
        let start = Instant::now();
        let (mut counts, mut rounds) = (HashMap::<String, u64>::new(), 0u64);
        // 同一页里的地址多半是同一个库，问过的记住（Windows 的映像每秒换一次表，一起清）
        let mut mac_pages = HashMap::<u64, Option<String>>::new();
        let mut table = views();
        let mut written = Instant::now();
        loop {
            std::thread::sleep(Duration::from_millis(1));
            rounds += 1;
            for at in running_addresses(me) {
                let name =
                    module_of(at, &table, |at| mac_pages.entry(at >> 12).or_insert_with(|| mac_library(at)).clone());
                *counts.entry(name).or_default() += 1;
            }
            if written.elapsed() >= Duration::from_secs(1) {
                written = Instant::now();
                table = views();
                mac_pages.clear();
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
            std::thread::spawn(move || spin(&stop, &sink))
        };
        std::thread::sleep(Duration::from_millis(20));
        let me = unsafe { libc::pthread_mach_thread_np(libc::pthread_self()) };
        let program = std::env::current_exe().unwrap().file_name().unwrap().to_string_lossy().into_owned();
        let mut here = 0;
        for _ in 0..50 {
            let found = running_addresses(me);
            if found.iter().any(|&at| mac_library(at).as_deref() == Some(&program)) {
                here += 1;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        stop.store(true, Ordering::Relaxed);
        busy.join().unwrap();
        assert!(here >= 40, "50 轮里只有 {here} 轮取到它在 {program} 里");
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
