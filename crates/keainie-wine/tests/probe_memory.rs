//! 在独立测试进程中，仅计量 features::probe 期间的单笔堆分配。
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};

struct TrackingAllocator;

static ENABLED: AtomicBool = AtomicBool::new(false);
static LARGEST: AtomicUsize = AtomicUsize::new(0);

fn record(size: usize) {
    if ENABLED.load(Relaxed) {
        LARGEST.fetch_max(size, Relaxed);
    }
}

// SAFETY: 所有分配及释放都原样委托系统分配器；计数只用原子操作。
unsafe impl GlobalAlloc for TrackingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        record(layout.size());
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        record(size);
        unsafe { System.realloc(ptr, layout, size) }
    }
}

#[global_allocator]
static ALLOCATOR: TrackingAllocator = TrackingAllocator;

#[test]
fn fixed_markers_use_less_heap_than_a_single_fixture_file() {
    let root = std::env::temp_dir().join(format!("keainie-feature-memory-{}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    let unix = root.join("lib/wine/x86_64-unix");
    std::fs::create_dir_all(&unix).unwrap();
    let mut file = vec![b'.'; 32 * 1024];
    let mark = b"WINEMSYNC\0";
    let end = file.len();
    file[end - mark.len()..].copy_from_slice(mark);
    std::fs::write(unix.join("ntdll.so"), &file).unwrap();
    let entry = root.join("bin/wine");

    ENABLED.store(true, Relaxed);
    let flags = keainie_wine::features::probe(&entry);
    ENABLED.store(false, Relaxed);
    let largest = LARGEST.load(Relaxed);
    std::fs::remove_dir_all(root).unwrap();

    assert!(flags.msync && !flags.dllpath_prepend);
    eprintln!("fixture {} bytes, largest heap allocation {} bytes", file.len(), largest);
    assert!(largest < file.len(), "probe allocated the entire {}-byte fixture", file.len());
}
