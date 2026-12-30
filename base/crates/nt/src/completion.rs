// SPDX-License-Identifier: LGPL-2.1-or-later
//! IO 完成端口（v5-22，里程碑 M6：.NET 8 的线程池开头就建一个，建不了程序就退出）。
//!
//! 依据：文档「I/O Completion Ports」「CreateIoCompletionPort」「PostQueuedCompletionStatus」「GetQueuedCompletionStatus(Ex)」
//! 「SetFileCompletionNotificationModes」，和真 Windows 的答案（`tools/nt-answers/q_iocp.h`，两台、32 位 64 位一样）。
//! Nt 那一层（NtCreateIoCompletion、NtSetIoCompletion、NtRemoveIoCompletion(Ex)、文件的第 30、41 类）没有公开文档，
//! 参数照 Wine 的 winternl.h 当线索。
//!
//! - 包先进先出（`take_first`、`take_second`、`take_null_ov`）；
//! - 端口里有包时等它算触发，等一下不拿走包（`wait_on_port_full`）；
//! - 一个文件只能关联一次，再关联答参数错（`associate_twice` 87）；
//! - 关联了的文件读写做完就来一个包，同步做完的也来（`file_write_packet`）；设了「成功了不要包」的，同步成功的不来
//!   （`skip_write_packet`）；没给 APC 参数（kernel32 的 OVERLAPPED）的不来（文档「GetQueuedCompletionStatus」：事件句柄最低位置 1 的不进端口，
//!   kernel32 那时不给 APC 参数）。

use crate::reserve::InUse;
use crate::security::Secured;
use crate::timer::Timer;
use crate::wait::{Core, Ride};
use crate::Status;
use std::collections::{BTreeMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant, SystemTime};

/// 文档「Synchronization Object Security and Access Rights」那一套之外，Wine 的 winternl.h：IO_COMPLETION_ALL_ACCESS
pub const IO_COMPLETION_ALL_ACCESS: u32 = 0x1F_0003;
/// 问里头有几个包要的权限（NtQueryIoCompletion/no_right）
pub const IO_COMPLETION_QUERY_STATE: u32 = 0x1;
/// 放包要的权限（IO_COMPLETION_MODIFY_STATE）
pub const IO_COMPLETION_MODIFY_STATE: u32 = 0x2;
/// 文档「SetFileCompletionNotificationModes」
pub const FILE_SKIP_COMPLETION_PORT_ON_SUCCESS: u32 = 0x1;
/// 文件的第 30 类（FileCompletionInformation）、第 41 类（FileIoCompletionNotificationInformation），类号照 Wine 的 winternl.h
pub const FILE_COMPLETION_INFORMATION: u32 = 30;
pub const FILE_IO_COMPLETION_NOTIFICATION_INFORMATION: u32 = 41;
/// FILE_IO_COMPLETION_INFORMATION（64 位）：键、值、IO_STATUS_BLOCK（状态 8 字节、Information 8 字节）
pub const ENTRY_SIZE: usize = 32;

/// 一个包。kernel32 里：键是关联时给的（或者 PostQueuedCompletionStatus 给的），值是 OVERLAPPED 的地址，
/// Information 是传了多少字节
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Packet {
    pub key: u64,
    pub value: u64,
    pub status: Status,
    pub information: u64,
}

impl Packet {
    /// FILE_IO_COMPLETION_INFORMATION 的样子（NtRemoveIoCompletionEx 一次给几个）
    pub fn entry(&self) -> [u8; ENTRY_SIZE] {
        let mut out = [0; ENTRY_SIZE];
        out[0..8].copy_from_slice(&self.key.to_le_bytes());
        out[8..16].copy_from_slice(&self.value.to_le_bytes());
        out[16..20].copy_from_slice(&self.status.0.to_le_bytes());
        out[24..32].copy_from_slice(&self.information.to_le_bytes());
        out
    }
    /// IO_STATUS_BLOCK 的 16 字节
    pub fn io_status(&self) -> [u8; 16] {
        let mut out = [0; 16];
        out[0..4].copy_from_slice(&self.status.0.to_le_bytes());
        out[8..16].copy_from_slice(&self.information.to_le_bytes());
        out
    }
}

/// 带着包来的，包拿走时放开
#[derive(Debug)]
enum Load {
    /// 装它的预留（[`crate::reserve`]）
    Reserve(#[allow(dead_code)] InUse),
    /// 等待完成包（[`crate::wait::WaitPacket`]）
    Waited(Ride),
}

/// 端口：一队包。
#[derive(Debug, Default)]
pub struct Port {
    packets: Mutex<VecDeque<(Packet, Option<Load>)>>,
    clock: Clock,
    pub(crate) security: Secured,
}

/// 等着计时器的等待完成包没有线程替它看钟：来端口上等的那条看着，到最早的那个点醒来（ADR 0292 一样没有专门的线程）。
/// 几条一起等时只由一条看
#[derive(Debug, Default)]
struct Clock {
    /// 有没有要看的。没有的端口拿包时只多看这一眼
    ticking: AtomicBool,
    times: Mutex<Times>,
}

#[derive(Debug, Default)]
struct Times {
    /// 到点的先后；后一个数是计时器的键
    due: BTreeMap<(Instant, usize), Arc<Timer>>,
    /// 每个计时器记在哪一刻
    of: BTreeMap<usize, Instant>,
    /// 设的是到某个时刻的
    walls: BTreeMap<usize, Arc<Timer>>,
    /// 上回算 `walls` 时两个钟差多少（[`drift`]）
    drift: i64,
    watched: bool,
}

impl Times {
    fn forget(&mut self, key: usize) {
        if let Some(at) = self.of.remove(&key) {
            self.due.remove(&(at, key));
            self.walls.remove(&key);
        }
    }
    fn first(&self) -> Option<Instant> {
        self.due.first_key_value().map(|((at, _), _)| *at)
    }
}

/// 系统时间比只管往前走的那个钟多走了几纳秒：调过时间、机器睡过一觉就变
fn drift() -> i64 {
    static START: OnceLock<(Instant, SystemTime)> = OnceLock::new();
    let (start, wall) = *START.get_or_init(|| (Instant::now(), SystemTime::now()));
    let nanos = |time: Duration| i64::try_from(time.as_nanos()).unwrap_or(i64::MAX);
    let walked = SystemTime::now().duration_since(wall).map_or_else(|back| -nanos(back.duration()), nanos);
    walked.saturating_sub(nanos(start.elapsed()))
}
/// 差出这么多才重算。校时一秒最多挪半毫秒，早到、晚到不会超过它
const DRIFTED: u64 = 1_000_000;

impl Clock {
    fn times(&self) -> MutexGuard<'_, Times> {
        self.times.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Port {
    fn packets(&self) -> MutexGuard<'_, VecDeque<(Packet, Option<Load>)>> {
        self.packets.lock().unwrap_or_else(PoisonError::into_inner)
    }
    /// 放一个包，叫醒等着的
    pub fn post(&self, packet: Packet) {
        self.post_with(packet, None);
    }
    /// 同上，装在一个预留里
    pub fn post_with(&self, packet: Packet, reserve: Option<InUse>) {
        // 早就到点的计时器的包排在它前面
        self.tick();
        self.packets().push_back((packet, reserve.map(Load::Reserve)));
        self.arrived();
    }
    /// 同上，是等待完成包等到的。`ride` 在锁里叫：说它在端口里的时候，就找得到它
    pub(crate) fn post_waited(&self, packet: Packet, ride: impl FnOnce() -> Ride) {
        {
            let mut packets = self.packets();
            packets.push_back((packet, Some(Load::Waited(ride()))));
        }
        self.arrived();
    }
    fn arrived(&self) {
        // 文档「I/O Completion Ports」：包从头拿，取包的人从最后来的叫起。
        crate::wait::packet(crate::wait::key_of(self));
    }
    /// 把 `core` 放的那个拿出来，答在不在
    pub(crate) fn withdraw(&self, core: &Arc<Core>) -> bool {
        let mut packets = self.packets();
        let at = packets.iter().rposition(|(_, load)| matches!(load, Some(Load::Waited(ride)) if ride.is(core)));
        at.is_some_and(|at| packets.remove(at).is_some())
    }
    /// 从头拿最多 `most` 个
    pub fn take(&self, most: usize) -> Vec<Packet> {
        self.tick();
        let mut packets = self.packets();
        let n = most.min(packets.len());
        packets.drain(..n).map(|(packet, _)| packet).collect()
    }
    /// 里头有几个包（NtQueryIoCompletion/two）
    pub fn len(&self) -> usize {
        self.tick();
        self.packets().len()
    }
    /// 不内联：看钟的代码放进 [`crate::wait`] 的 `ready`，等别的东西也跟着慢
    #[inline(never)]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// 替等着计时器的包看一眼钟：到点的归它们
    #[inline]
    fn tick(&self) {
        if self.clock.ticking.load(Ordering::Acquire) {
            self.look_at_the_clock();
        }
    }
    /// 系统时间调过的，到某个时刻的那几个要重新算。没调过的答空的：几千个等着时，拿一个包不能挨个算一遍
    fn moved_walls(&self) -> Vec<Arc<Timer>> {
        let mut times = self.clock.times();
        if times.walls.is_empty() {
            return Vec::new();
        }
        let drift = drift();
        if times.drift.abs_diff(drift) <= DRIFTED {
            return Vec::new();
        }
        times.drift = drift;
        times.walls.values().cloned().collect()
    }
    /// 当系统时间刚调过一小时
    #[cfg(test)]
    pub(crate) fn time_was_set(&self) {
        self.clock.times().drift -= 3_600_000_000_000;
    }
    #[cold]
    fn look_at_the_clock(&self) {
        for timer in self.moved_walls() {
            timer.deliver(Instant::now());
            timer.tell_ports();
        }
        loop {
            let now = Instant::now();
            let mut times = self.clock.times();
            let Some((_, timer)) = times.due.first_key_value().filter(|((at, _), _)| *at <= now) else { return };
            let timer = Arc::clone(timer);
            times.forget(crate::wait::key_of(&*timer));
            self.clock.ticking.store(!times.due.is_empty(), Ordering::Release);
            drop(times);
            timer.deliver(now);
            // 改到以后了的、有周期又还有包排着的，接着看
            timer.tell_ports();
        }
    }
    /// 有等着 `timer` 的包要往这里放：记下它什么时候到点。锁着才问它：先问好再来记，中间别的线程改了时刻的，
    /// 旧的会把新的盖掉，那个包就再也等不到了（tools/nt-answers/twenty/waitpacket3.c 的 `timers lost`）
    pub(crate) fn watch_timer(&self, timer: &Arc<Timer>) {
        let key = crate::wait::key_of(&**timer);
        let mut times = self.clock.times();
        let before = times.first();
        times.forget(key);
        if let Some(due) = timer.due() {
            times.of.insert(key, due);
            times.due.insert((due, key), Arc::clone(timer));
            if timer.by_wall() {
                if times.walls.is_empty() {
                    times.drift = drift();
                }
                times.walls.insert(key, Arc::clone(timer));
            }
        }
        self.clock.ticking.store(!times.due.is_empty(), Ordering::Release);
        let sooner = times.first().is_some_and(|first| before.is_none_or(|before| first < before));
        let watched = times.watched;
        drop(times);
        // 比睡着的人知道的早：看钟的那条重新算什么时候醒；没人看的叫一条来看
        match sooner {
            true if watched => crate::wait::changed_at(crate::wait::key_of(self)),
            true => self.arrived(),
            false => {}
        }
    }
    /// 等 `timer` 的一个包归了、撤了：这里没有别的在等它，就不看它了，不然提前到点的要留到原来那一刻才放开。
    /// 正好又有来等的，它先排好再叫 [`Port::watch_timer`]，不是这里看见，就是它接着记上
    pub(crate) fn leave_timer(&self, timer: &Timer) {
        let key = crate::wait::key_of(timer);
        let mut times = self.clock.times();
        if times.of.contains_key(&key) && !crate::wait::waits_for(self, key) {
            times.forget(key);
            self.clock.ticking.store(!times.due.is_empty(), Ordering::Release);
        }
    }
    /// 最早什么时候会有计时器的包来
    pub(crate) fn next_timer(&self) -> Option<Instant> {
        self.clock.ticking.load(Ordering::Acquire).then(|| self.clock.times().first()).flatten()
    }
    /// 要在这里睡了：答该什么时候醒来看钟。已经有别人看着的答 None；`mine` 说看着的就是问的人
    pub(crate) fn watch_clock(&self, mine: bool) -> Option<Instant> {
        if !self.clock.ticking.load(Ordering::Acquire) {
            return None;
        }
        let mut times = self.clock.times();
        if times.watched && !mine {
            return None;
        }
        times.watched = times.first().is_some();
        times.first()
    }
    /// 看钟的走了：还有要看的，叫下一条来
    pub(crate) fn leave_clock(&self) {
        let mut times = self.clock.times();
        times.watched = false;
        let more = !times.due.is_empty();
        drop(times);
        if more {
            self.arrived();
        }
    }
}

/// 文件和端口的关联、通知方式。每个文件对象一份（复制的句柄共用）。
#[derive(Debug, Default)]
pub struct Completion {
    port: Mutex<Option<(Arc<Port>, u64)>>,
    flags: AtomicU32,
}

impl Completion {
    /// 关联到 `port`，键是 `key`。已经关联过的答参数错（`associate_twice`）
    pub fn associate(&self, port: Arc<Port>, key: u64) -> Result<(), Status> {
        let mut now = self.port.lock().unwrap_or_else(PoisonError::into_inner);
        if now.is_some() {
            return Err(Status::INVALID_PARAMETER);
        }
        *now = Some((port, key));
        Ok(())
    }
    /// 第 41 类：只加不减（文档「SetFileCompletionNotificationModes」：设了就不能取消）
    pub fn set_flags(&self, flags: u32) {
        self.flags.fetch_or(flags, Ordering::Relaxed);
    }
    pub fn flags(&self) -> u32 {
        self.flags.load(Ordering::Relaxed)
    }
    /// 关联了端口没有
    pub fn has_port(&self) -> bool {
        self.port.lock().unwrap_or_else(PoisonError::into_inner).is_some()
    }
    /// 一次读写做完了：`value` 是程序给的 APC 参数（kernel32 的 OVERLAPPED），`synchronous` 是当场答了成功（不是 PENDING）
    pub fn done(&self, value: u64, status: Status, information: u64, synchronous: bool) {
        if value == 0 || synchronous && self.flags() & FILE_SKIP_COMPLETION_PORT_ON_SUCCESS != 0 {
            return;
        }
        let port = self.port.lock().unwrap_or_else(PoisonError::into_inner).clone();
        if let Some((port, key)) = port {
            port.post(Packet { key, value, status, information });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn packet(key: u64) -> Packet {
        Packet { key, value: key * 0x10, status: Status::SUCCESS, information: key }
    }

    // 真 Windows 的 IoCompletion/take_*、ex_two、ex_one_of_two
    #[test]
    fn packets_come_out_in_order() {
        let port = Port::default();
        assert!(port.is_empty());
        for key in 1..=3 {
            port.post(packet(key));
        }
        assert!(!port.is_empty());
        assert_eq!(port.take(1), [packet(1)]);
        assert_eq!(port.take(4), [packet(2), packet(3)]);
        assert_eq!(port.take(4), []);
    }

    // associate_twice、file_write_packet、skip_write_packet
    #[test]
    fn associated_files_post_unless_skipped() {
        let port = Arc::new(Port::default());
        let file = Completion::default();
        file.done(0x100, Status::SUCCESS, 7, true);
        assert!(port.is_empty(), "没关联的不来包");
        file.associate(port.clone(), 0x77).unwrap();
        assert_eq!(file.associate(port.clone(), 0x78), Err(Status::INVALID_PARAMETER));
        file.done(0x100, Status::SUCCESS, 7, true);
        file.done(0, Status::SUCCESS, 1, true);
        file.done(0x200, Status::END_OF_FILE, 0, false);
        file.set_flags(FILE_SKIP_COMPLETION_PORT_ON_SUCCESS);
        file.done(0x300, Status::SUCCESS, 1, true);
        file.done(0x400, Status::SUCCESS, 3, false);
        let got = port.take(10);
        assert_eq!(
            got,
            [
                Packet { key: 0x77, value: 0x100, status: Status::SUCCESS, information: 7 },
                Packet { key: 0x77, value: 0x200, status: Status::END_OF_FILE, information: 0 },
                Packet { key: 0x77, value: 0x400, status: Status::SUCCESS, information: 3 },
            ]
        );
    }

    #[test]
    fn entries_are_laid_out_like_file_io_completion_information() {
        let p = Packet { key: 1, value: 2, status: Status(0xC000_0011), information: 3 };
        let e = p.entry();
        assert_eq!((e[0], e[8], &e[16..20], e[24]), (1, 2, &[0x11, 0, 0, 0xC0][..], 3));
        assert_eq!(&p.io_status()[..], &e[16..]);
    }
}
