// SPDX-License-Identifier: LGPL-2.1-or-later
//! ADR 0262。只读两套运行时的登记脚本，核对重建的种子，量 Rust 堆申请的字节峰值。
//! 按 GlobalAlloc 的约定计 Layout，不计分配器的开销、映射的文件或其他库的堆。
use base_host::runtime_registry::{build, Own};
use base_nt::registrar::Tree;
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

struct Meter;
#[global_allocator]
static METER: Meter = Meter;
static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

fn add(bytes: usize) {
    let before = LIVE.fetch_add(bytes, Relaxed);
    PEAK.fetch_max(before.wrapping_add(bytes), Relaxed);
}

// 安全：所有分配和释放都原样交给 System，计数只用原子操作，不分配也不回调。
unsafe impl GlobalAlloc for Meter {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let p = unsafe { System.alloc(layout) };
        if !p.is_null() {
            add(layout.size());
        }
        p
    }

    unsafe fn dealloc(&self, p: *mut u8, layout: Layout) {
        unsafe { System.dealloc(p, layout) };
        LIVE.fetch_sub(layout.size(), Relaxed);
    }

    unsafe fn realloc(&self, p: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        let next = unsafe { System.realloc(p, layout, size) };
        if !next.is_null() {
            LIVE.fetch_sub(layout.size(), Relaxed);
            add(size);
        }
        next
    }
}

fn measure<T>(work: impl FnOnce() -> T) -> (T, usize) {
    let start = LIVE.load(Relaxed);
    PEAK.store(start, Relaxed);
    let result = work();
    (result, PEAK.load(Relaxed).saturating_sub(start))
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let system = std::path::PathBuf::from(std::env::var("KEAINIE_BASE_RT")?).join("lib/wine/x86_64-windows");
    let user = "S-1-5-21-1";
    let own = Own { user, print: String::new(), keys: &Vec::new, shared: String::new(), different: &Vec::new };
    let ((seed, count), build_peak) = measure(|| build(&system, &own, false));
    if count.files == 0 || count.failed != 0 {
        return Err(format!("登记失败：{count:?}").into());
    }
    let (tree, load_peak) = measure(|| Tree::from_seed(user, &seed));
    if tree.ok_or("读种子失败")?.to_bytes() != seed {
        return Err("再次写出的种子不同".into());
    }
    eprintln!("脚本 {}，种子 {} 字节，建树峰值 {build_peak}，读回峰值 {load_peak}", count.scripts, seed.len());
    std::io::Write::write_all(&mut std::io::stdout(), &seed)?;
    Ok(())
}
