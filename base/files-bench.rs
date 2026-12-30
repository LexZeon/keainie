// SPDX-License-Identifier: LGPL-2.1-or-later
//! ADR 0130 的直接考法，供 tools/base-bench/files-mac.c 用。没有经过 PE 入口。
#[allow(dead_code)]
#[path = "crates/host/src/profile.rs"]
mod profile;
#[path = "crates/host/tests/waits/mod.rs"]
mod waits;

use base_host::calls::{Arguments, Calls};
use base_host::pages::MacPages;
use std::ffi::{c_char, CString};
use std::sync::{Arc, OnceLock};

type Answer = dyn Fn(u32, Arguments) -> u32 + Send + Sync;
static ANSWER: OnceLock<Box<Answer>> = OnceLock::new();

#[no_mangle]
extern "C" fn dispatch(number: u32, args: *const u64) -> u32 {
    let Some(answer) = ANSWER.get() else { return base_nt::Status::NOT_IMPLEMENTED.0 };
    // 安全：files-nt.h 的 NT 宏传来完整的参数数组，缓冲区都在本次调用内有效。
    answer(number, unsafe { Arguments::new(args) })
}

extern "C" {
    fn files_main(argc: i32, argv: *const *const c_char) -> i32;
    fn files_name(n: u32) -> *const c_char;
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let cwd = std::env::current_dir()?;
    let home = std::path::PathBuf::from(std::env::var("KEAINIE_HOME")?);
    let links = home.join("links");
    std::fs::create_dir_all(&links)?;
    let calls: Arc<waits::TestCalls> = Arc::new(Calls::new(waits::Alone, MacPages::without_low()));
    calls.drives.give(cwd, links);
    calls.watch_faults();
    let mut names = std::collections::BTreeMap::new();
    for i in 0..16 {
        // 安全：files_name 给的是静态、以 0 结尾的名字，空指针表示到头了。
        let name = unsafe { files_name(i) };
        if name.is_null() {
            break;
        }
        names.insert(i, unsafe { std::ffi::CStr::from_ptr(name) }.to_str()?.to_owned());
    }
    let _ = ANSWER.set(Box::new(calls.by_number(names)));
    let args = std::env::args().map(CString::new).collect::<Result<Vec<_>, _>>()?;
    let argv = args.iter().map(|s| s.as_ptr()).collect::<Vec<_>>();
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let sampler = if std::env::var_os("FILES_SAMPLE").is_some() {
        let end = stop.clone();
        Some(std::thread::Builder::new().spawn(move || sample(end))?)
    } else {
        None
    };
    // 安全：所有线程退出以后 files_main 才返回。
    let status = unsafe { files_main(argv.len() as i32, argv.as_ptr()) };
    if let Some(sampler) = sampler {
        stop.store(true, std::sync::atomic::Ordering::Release);
        sampler.join().map_err(|_| "取样失败")?;
    }
    if status != 0 {
        return Err("文件基准没有跑完".into());
    }
    Ok(())
}

// ADR 0299、0300。采样单独跑，取运行中线程的当前符号，按操作名分组。
// 只认基准的工作线程，主线程在等，准备目录的时间也不算。
fn sample(stop: Arc<std::sync::atomic::AtomicBool>) {
    use std::sync::atomic::Ordering;
    let mut counts = std::collections::BTreeMap::new();
    // 安全：只拿本线程的 Mach 端口，不加引用。
    let me = unsafe { libc::pthread_mach_thread_np(libc::pthread_self()) };
    while !stop.load(Ordering::Acquire) {
        for s in profile::running_addresses(me) {
            if !s.thread.starts_with("files-") {
                continue;
            }
            let symbol =
                profile::mac_place(s.at).map(|(module, name)| name.unwrap_or(module)).unwrap_or_else(|| "?".to_owned());
            *counts.entry((s.thread, symbol)).or_insert(0u64) += 1;
        }
        std::thread::sleep(std::time::Duration::from_micros(500));
    }
    for ((name, symbol), n) in counts {
        eprintln!("{name}\t{n}\t{symbol}");
    }
}
