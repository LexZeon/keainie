// SPDX-License-Identifier: LGPL-2.1-or-later
//! 量底座自己这一层花多少（ADR 0297，第一性 3）：只在 `--features count` 编进去，平常编的底座一条指令都不多。
//!
//! 每种系统调用记进了几次、在底座里花了多少纳秒。时间是「自己的」：调用里面又进了别的系统调用的（回调到 Windows 代码，
//! 那段代码又调系统调用），扣掉里面那次的全部时间；回调里 Windows 代码自己跑的那段扣不掉，算在外面这次上（会把
//! `NtUserDispatchMessage` 这种带回调的算多，看的时候注意）。
//!
//! 设了 `KEAINIE_BASE_COUNT=<文件>` 才记：每秒往文件追加一块累计表，块头是 `@ <开始以后多少纳秒>`，每行
//! `名字<tab>次数<tab>纳秒`（只列进过的）。量一段时间花多少，拿那段两头的块相减（`tools/base-perf/base-share.py`）。

use std::cell::RefCell;
use std::io::Write;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Instant;

// B138。沿用系统调用的嵌套计时：回调再进来的调用算自己的，剩下的才是回调往返。
// 单独编，免得改了 ADR 0297 的口径。用名字的斜线区分这些段和真正的系统调用。
#[cfg(feature = "window-count")]
pub(crate) static CALLBACK: std::sync::LazyLock<Counter> = std::sync::LazyLock::new(|| Counter::new("window/callback"));
#[cfg(feature = "window-count")]
pub(crate) static MAC: std::sync::LazyLock<Counter> = std::sync::LazyLock::new(|| Counter::new("window/mac"));
#[cfg(feature = "window-count")]
pub(crate) struct Scope<'a>(&'a Counter, Instant);

#[cfg(feature = "window-count")]
impl Counter {
    pub(crate) fn scope(&self) -> Scope<'_> {
        Scope(self, enter())
    }
}

#[cfg(feature = "window-count")]
impl Drop for Scope<'_> {
    fn drop(&mut self) {
        leave(self.0, self.1);
    }
}

/// 一种系统调用的账
pub struct Counter {
    name: String,
    calls: AtomicU64,
    nanos: AtomicU64,
}

impl Counter {
    pub fn new(name: &str) -> Counter {
        Counter { name: name.to_string(), calls: AtomicU64::new(0), nanos: AtomicU64::new(0) }
    }
}

thread_local! {
    /// 这条线程上一层层还没出来的调用：每层里面的调用一共花了多少纳秒
    static INNER: RefCell<Vec<u64>> = const { RefCell::new(Vec::new()) };
}

fn origin() -> Instant {
    static START: OnceLock<Instant> = OnceLock::new();
    *START.get_or_init(Instant::now)
}

/// 记一次：进调用以前调 `enter`，出来以后用它答的时刻调 `leave`
pub fn enter() -> Instant {
    INNER.with(|inner| inner.borrow_mut().push(0));
    Instant::now()
}

pub fn leave(counter: &Counter, started: Instant) {
    let total = started.elapsed().as_nanos() as u64;
    let inner = INNER.with(|inner| {
        let mut inner = inner.borrow_mut();
        let mine = inner.pop().unwrap_or(0);
        if let Some(outer) = inner.last_mut() {
            *outer += total;
        }
        mine
    });
    counter.calls.fetch_add(1, Ordering::Relaxed);
    counter.nanos.fetch_add(total.saturating_sub(inner), Ordering::Relaxed);
}

/// 设了 `KEAINIE_BASE_COUNT` 的话开一条线程，每秒往那个文件追加一块累计表
pub fn start(counters: Arc<Vec<Arc<Counter>>>) {
    let Some(path) = std::env::var_os("KEAINIE_BASE_COUNT").filter(|p| !p.is_empty()) else {
        return;
    };
    let start = origin();
    let spawned = std::thread::Builder::new().name("keainie-count".into()).spawn(move || {
        // 开子进程的程序各写各的：文件名里的 %p 换成进程号
        let path = std::path::PathBuf::from(path.to_string_lossy().replace("%p", &std::process::id().to_string()));
        let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(&path) else {
            eprintln!("底座：记账的文件打不开：{}", path.to_string_lossy());
            return;
        };
        loop {
            std::thread::sleep(std::time::Duration::from_secs(1));
            let mut block = format!("@ {}\n", start.elapsed().as_nanos());
            let all = counters.iter().map(Arc::as_ref);
            #[cfg(feature = "window-count")]
            let all = all.chain([&*CALLBACK, &*MAC]);
            for c in all {
                let calls = c.calls.load(Ordering::Relaxed);
                if calls > 0 {
                    block.push_str(&format!("{}\t{}\t{}\n", c.name, calls, c.nanos.load(Ordering::Relaxed)));
                }
            }
            if file.write_all(block.as_bytes()).is_err() {
                return;
            }
        }
    });
    if spawned.is_err() {
        eprintln!("底座：记账的线程开不了");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(feature = "window-count")]
    #[test]
    fn separate_callback_returns_to_the_callers_clock() {
        let outside = Counter::new("outside");
        let start = enter();
        {
            let _part = CALLBACK.scope();
            let inside = enter();
            leave(&Counter::new("inside"), inside);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        leave(&outside, start);
        assert!(CALLBACK.nanos.load(Ordering::Relaxed) >= 10_000_000);
        assert!(outside.nanos.load(Ordering::Relaxed) < 5_000_000);
    }

    #[test]
    fn inner_calls_are_not_counted_twice() {
        let outer = Counter::new("outer");
        let inner = Counter::new("inner");
        let o = enter();
        let i = enter();
        std::thread::sleep(std::time::Duration::from_millis(20));
        leave(&inner, i);
        leave(&outer, o);
        let (outer_ns, inner_ns) = (outer.nanos.load(Ordering::Relaxed), inner.nanos.load(Ordering::Relaxed));
        assert!(inner_ns >= 20_000_000, "{inner_ns}");
        assert!(outer_ns < 5_000_000, "外面那次只算自己的：{outer_ns}");
        assert_eq!((outer.calls.load(Ordering::Relaxed), inner.calls.load(Ordering::Relaxed)), (1, 1));
    }
}
