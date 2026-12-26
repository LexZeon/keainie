// SPDX-License-Identifier: LGPL-2.1-or-later
//! 这个进程读写了几次、多少字节（文档「GetProcessIoCounters」「IO_COUNTERS structure」，查进程第 2 类）。
//!
//! 照真 Windows 的答案（tools/nt-answers/q_misc4.h 的 `/io_*`）：
//! - 次数在提出来的时候算，读到末尾、管道断了的也算（`/io_read_async_at_end`、`/io_pipe_read_broken`）；句柄、权限、地址、位置不对，
//!   没交到文件那里的不算（`/io_read_bad_handle`、`/io_read_write_only`、`/io_read_null_buffer`、`/io_read_negative`）；
//! - 字节在做完的时候算：异步打开的文件答的是「还没做完」，字节照样算（`/io_read_async`）；
//!   管道、套接字后来才读完的那时才算（`/io_pipe_read_waiting`、`/io_pipe_read_done`、`/io_socket_read_done`）。

use crate::Status;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Way {
    Read,
    Write,
}

/// 一边一格；第三格是别的操作（NtDeviceIoControlFile 这些），还没数
#[derive(Debug)]
pub struct Traffic {
    times: [AtomicU64; 3],
    bytes: [AtomicU64; 3],
}

/// 这个进程的
pub static TRAFFIC: Traffic = Traffic::new();

impl Traffic {
    pub const fn new() -> Traffic {
        Traffic { times: [const { AtomicU64::new(0) }; 3], bytes: [const { AtomicU64::new(0) }; 3] }
    }

    /// 提了一次，当场答的是 `answer`
    pub fn asked(&self, way: Way, answer: Status) {
        let turned_away = matches!(
            answer,
            Status::INVALID_HANDLE
                | Status::OBJECT_TYPE_MISMATCH
                | Status::ACCESS_DENIED
                | Status::ACCESS_VIOLATION
                | Status::INVALID_PARAMETER
                | Status::NOT_IMPLEMENTED
        );
        if !turned_away {
            self.times[way as usize].fetch_add(1, Ordering::Relaxed);
        }
    }

    /// 做完了一次，传了这么多字节
    pub fn moved(&self, way: Way, bytes: u64) {
        self.bytes[way as usize].fetch_add(bytes, Ordering::Relaxed);
    }

    /// IO_COUNTERS 的六个数：读、写、别的的次数，再是读、写、别的的字节数
    pub fn counters(&self) -> [u64; 6] {
        let [a, b, c] = self.times.each_ref().map(|n| n.load(Ordering::Relaxed));
        let [d, e, f] = self.bytes.each_ref().map(|n| n.load(Ordering::Relaxed));
        [a, b, c, d, e, f]
    }
}

impl Default for Traffic {
    fn default() -> Traffic {
        Traffic::new()
    }
}

/// 往盘上的文件写：停环境时看它是不是还在存（ADR 0320）。每写一次记一下时刻，要很久的（一大块、刷到盘上）做着的时候算着
#[derive(Debug, Default)]
pub struct Saving {
    last: AtomicU64,
    going: AtomicU32,
}

/// 这个进程的
pub static SAVING: Saving = Saving { last: AtomicU64::new(0), going: AtomicU32::new(0) };

/// 拿着它就是还没写完
#[derive(Debug)]
pub struct Going<'a>(&'a Saving);

impl Saving {
    pub fn wrote(&self, at: u64) {
        self.last.store(at, Ordering::Relaxed);
    }

    pub fn begin(&self) -> Going<'_> {
        self.going.fetch_add(1, Ordering::Relaxed);
        Going(self)
    }

    /// 到 `now` 为止多久没写了，正写着的是 0
    pub fn quiet(&self, now: u64) -> u64 {
        if self.going.load(Ordering::Relaxed) > 0 {
            return 0;
        }
        now.saturating_sub(self.last.load(Ordering::Relaxed))
    }
}

impl Drop for Going<'_> {
    fn drop(&mut self) {
        self.0.going.fetch_sub(1, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_and_bytes_are_counted_apart() {
        let traffic = Traffic::new();
        // 异步的：提的时候答「还没做完」，字节做完才算
        traffic.asked(Way::Read, Status::PENDING);
        assert_eq!(traffic.counters(), [1, 0, 0, 0, 0, 0]);
        traffic.moved(Way::Read, 10);
        traffic.asked(Way::Write, Status::SUCCESS);
        traffic.moved(Way::Write, 5000);
        assert_eq!(traffic.counters(), [1, 1, 0, 10, 5000, 0]);
    }

    #[test]
    fn a_long_write_is_never_quiet() {
        let saving = Saving::default();
        assert_eq!(saving.quiet(50), 50);
        saving.wrote(40);
        assert_eq!(saving.quiet(50), 10);
        let long = saving.begin();
        assert_eq!(saving.quiet(90), 0);
        drop(long);
        assert_eq!(saving.quiet(90), 50);
    }

    /// 读到末尾、管道断了的算一次；没交到文件那里的不算
    #[test]
    fn only_requests_that_reach_the_file_count() {
        let traffic = Traffic::new();
        for reached in [Status::END_OF_FILE, Status::PIPE_BROKEN] {
            traffic.asked(Way::Read, reached);
        }
        for turned_away in
            [Status::INVALID_HANDLE, Status::ACCESS_DENIED, Status::ACCESS_VIOLATION, Status::INVALID_PARAMETER]
        {
            traffic.asked(Way::Read, turned_away);
        }
        assert_eq!(traffic.counters(), [2, 0, 0, 0, 0, 0]);
    }
}
