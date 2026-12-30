// SPDX-License-Identifier: LGPL-2.1-or-later
//! 等待完成包（NtCreateWaitCompletionPacket、NtAssociateWaitCompletionPacket、NtCancelWaitCompletionPacket）：
//! 不占线程地等一样东西，触发时往完成端口放一个包，一次关联只放一回。
//!
//! 依据：微软公开文档（Win32 devnotes 的这三页），和真 Windows 的答案（`tools/nt-answers/twenty/waitpacket.c`、`waitpacket2.c`，
//! 题目名写在规则旁边）。
//!
//! - 和线程排在同一队里（[`super::sleep`]，ADR 0400），触发的那一刻归它；放包由触发的那条线程顺手做，不另开线程；
//! - 计时器没人叫，要有人看钟：来端口上等的、来问的替它看（[`crate::completion::Port::tick`]），到点的那一刻先归排着的；
//! - 归了它的，取走以前一直算占着；取走、撤掉、端口没了就空出来。最后一个句柄关了就撤掉（`closed`、`queued packet closed`）。

use super::sleep::LIST;
use super::{key_of, object_key, ready, set_elsewhere, waitable, Got};
use crate::completion::{Packet, Port};
use crate::handles::{Handle, Handles, CURRENT_PROCESS, CURRENT_THREAD};
use crate::security::Secured;
use crate::thread::Thread;
use crate::timer::Timer;
use crate::{Host, Object, Status};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::Instant;

/// 关联、取消要的权限（`access 00000001` 行、`access 00000002` 不行）
pub const WAIT_PACKET_USE: u32 = 1;

/// 空着
const IDLE: u8 = 0;
/// 排着，或者刚归了它、还在放进端口的那条线程手里
const WAITING: u8 = 1;
/// 在端口里，还没取走
const QUEUED: u8 = 2;

/// 一个包现在怎样。排着的不能再关联，所以它在谁手里都还是这一回的
#[derive(Debug, Default)]
pub struct Core(AtomicU8);

impl Core {
    fn is(&self) -> u8 {
        self.0.load(Ordering::Acquire)
    }
    fn becomes(&self, now: u8) {
        self.0.store(now, Ordering::Release);
    }
}

/// 等的东西。名单（[`super::sleep`]）不分宿主，只问这几样
pub(super) trait Target: Send + Sync {
    /// 触发着就拿走一份
    fn take(&self) -> bool;
    /// 别的进程触发得了：说不出是哪一样变了，要多看几回
    fn is_outside(&self) -> bool;
}

struct Thing<H: Host>(Object<H>);

impl<H: Host> Target for Thing<H> {
    fn take(&self) -> bool {
        matches!(ready(&self.0, true), Ok(Got::Yes))
    }
    fn is_outside(&self) -> bool {
        set_elsewhere(&self.0)
    }
}

/// 自己这个进程：等不到（`pseudo-process`）
struct Never;

impl Target for Never {
    fn take(&self) -> bool {
        false
    }
    fn is_outside(&self) -> bool {
        false
    }
}

/// 排着的一个包：等什么，触发了往哪放什么
pub(crate) struct Parked {
    core: Arc<Core>,
    key: usize,
    since: u64,
    target: Arc<dyn Target>,
    timer: Option<Arc<Timer>>,
    /// 不替它拿着：句柄都关了端口就没了，里头的包都放开（`queued port gone`、`held by a waiter`）
    port: Weak<Port>,
    packet: Packet,
}

impl Parked {
    /// 排在哪：键，第几个来的
    pub(super) fn place(&self) -> (usize, u64) {
        (self.key, self.since)
    }
    pub(super) fn take(&self) -> bool {
        self.target.take()
    }
    pub(super) fn target(&self) -> Arc<dyn Target> {
        Arc::clone(&self.target)
    }
    /// 要排队了。等计时器的答要做的事，排好以后做（[`Clocked::start`]）
    pub(super) fn before_parking(&self) -> Option<Clocked> {
        self.timer.as_ref()?.has_packets();
        self.clocked()
    }
    fn clocked(&self) -> Option<Clocked> {
        Some(Clocked { timer: Arc::clone(self.timer.as_ref()?), port: self.port.upgrade()? })
    }
    /// 归它了：放进端口。端口没了也照样归它，没处放，占着到撤掉（`port gone again`）
    pub(super) fn fire(self) {
        match self.port.upgrade() {
            Some(port) => {
                port.post_waited(self.packet, || Ride::new(self.core));
                if let Some(timer) = &self.timer {
                    port.leave_timer(timer);
                }
            }
            None => self.core.becomes(QUEUED),
        }
    }
}

/// 等着计时器的包，往哪个端口放
pub(crate) struct Clocked {
    timer: Arc<Timer>,
    port: Arc<Port>,
}

impl Clocked {
    /// 请端口看着钟。排队这一会儿已经到点的，当场归它
    pub(super) fn start(&self) {
        self.watch();
        self.timer.deliver(Instant::now());
    }
    pub(crate) fn watch(&self) {
        self.port.watch_timer(&self.timer);
    }
}

/// 包坐在端口里。拿走、撤掉、端口没了都会丢掉它，包就空出来
#[derive(Debug)]
pub(crate) struct Ride(Arc<Core>);

impl Ride {
    fn new(core: Arc<Core>) -> Ride {
        core.becomes(QUEUED);
        Ride(core)
    }
    pub(crate) fn is(&self, core: &Arc<Core>) -> bool {
        Arc::ptr_eq(&self.0, core)
    }
}

impl Drop for Ride {
    fn drop(&mut self) {
        self.0.becomes(IDLE);
    }
}

/// 最近一次关联
struct Tie {
    port: Weak<Port>,
    key: usize,
    since: u64,
    timer: Option<Arc<Timer>>,
}

/// 等待完成包。句柄都关了它就没了
#[derive(Default)]
pub struct WaitPacket {
    core: Arc<Core>,
    /// 关联、取消一个一个来
    tie: Mutex<Option<Tie>>,
    pub(crate) security: Secured,
}

impl Drop for WaitPacket {
    fn drop(&mut self) {
        self.cancel(true);
    }
}

impl WaitPacket {
    /// 文档「NtAssociateWaitCompletionPacket」：`target` 触发时往 `port` 放 `packet`。答关联时是不是已经触发着。
    /// 句柄不对 C0000008；没有 SYNCHRONIZE、不能等的 C0000022；互斥体、完成端口、等待完成包不行，C00000F1
    /// （`kind mutex-free`、`kind port`、`kind packet`）；最后才看这个包占着没有，C00000EF（`busy bad-target`、`busy low-target`）
    pub fn associate<H: Host>(
        &self,
        handles: &Handles<Object<H>>,
        port: &Arc<Port>,
        target: Handle,
        packet: Packet,
    ) -> Result<bool, Status> {
        let (target, key, timer): (Arc<dyn Target>, _, _) = match target {
            CURRENT_PROCESS => (Arc::new(Never), key_of(&*self.core), None),
            target => {
                let object = match target {
                    CURRENT_THREAD => Object::Thread(Thread::current().ok_or(Status::INVALID_HANDLE)?),
                    target => waitable(handles, target)?,
                };
                if matches!(object, Object::Mutant(_) | Object::Completion(_) | Object::WaitPacket(_)) {
                    return Err(Status::INVALID_PARAMETER_3);
                }
                ready(&object, false)?;
                let key = object_key(&object).unwrap_or_else(|| key_of(&*self.core));
                let timer = if let Object::Timer(timer) = &object { Some(Arc::clone(timer)) } else { None };
                (Arc::new(Thing(object)), key, timer)
            }
        };
        self.wait_for(target, key, timer, port, packet)
    }

    fn wait_for(
        &self,
        target: Arc<dyn Target>,
        key: usize,
        timer: Option<Arc<Timer>>,
        port: &Arc<Port>,
        packet: Packet,
    ) -> Result<bool, Status> {
        let mut tie = self.tie.lock().unwrap_or_else(PoisonError::into_inner);
        if self.core.is() != IDLE {
            return Err(Status::INVALID_PARAMETER_1);
        }
        let since = LIST.arrive();
        self.core.becomes(WAITING);
        *tie = Some(Tie { port: Arc::downgrade(port), key, since, timer: timer.clone() });
        let (core, port) = (Arc::clone(&self.core), Arc::downgrade(port));
        Ok(LIST.settle(Parked { core, key, since, target, timer, port, packet }))
    }

    /// 文档「NtCancelWaitCompletionPacket」：没关联着、已经取走了 C0000120；还等着的撤掉；在端口里的，`remove` 就拿出来，
    /// 不然答 PENDING（`cancel-queued-keep`）
    pub fn cancel(&self, remove: bool) -> Status {
        let tie = self.tie.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(Tie { port, key, since, timer }) = &*tie else { return Status::CANCELLED };
        if let Some(timer) = timer {
            // 早就到点了、还没人看过钟的，包已经在端口里（`nobody taking timer`）
            timer.deliver(Instant::now());
        }
        loop {
            if let Some(parked) = LIST.unpark(*key, *since) {
                self.core.becomes(IDLE);
                if let Some(clocked) = parked.clocked() {
                    clocked.port.leave_timer(&clocked.timer);
                }
                return Status::SUCCESS;
            }
            match self.core.is() {
                IDLE => return Status::CANCELLED,
                QUEUED if !remove => return Status::PENDING,
                QUEUED => {
                    // 放进端口以后端口才没的，丢掉端口时已经空出来了
                    let there = port.upgrade().map_or(self.core.is() == QUEUED, |port| port.withdraw(&self.core));
                    self.core.becomes(IDLE);
                    return if there { Status::SUCCESS } else { Status::CANCELLED };
                }
                // 正在触发它的那条线程手里：马上就放进端口，或者排回去
                _ => std::thread::yield_now(),
            }
        }
    }
}

/// 等 `key` 的包都算等到了（到点的手动计时器）
pub(crate) fn fire_all(key: usize) {
    LIST.unpark_all(key).into_iter().for_each(Parked::fire);
}

/// 还有没有等 `key`、要往 `port` 放的包
pub(crate) fn waits_for(port: &Port, key: usize) -> bool {
    let mut any = false;
    LIST.for_each_packet(key, |parked| any |= std::ptr::eq(parked.port.as_ptr(), port));
    any
}

/// 等计时器 `key` 的包，各要哪个端口看钟
pub(crate) fn clocks_of(key: usize) -> Vec<Clocked> {
    let mut clocks = Vec::new();
    LIST.for_each_packet(key, |parked| clocks.extend(parked.clocked()));
    clocks
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Event, Semaphore};
    use std::sync::atomic::{AtomicBool, AtomicUsize};
    use std::time::Duration;

    impl Target for Semaphore {
        fn take(&self) -> bool {
            Semaphore::take(self)
        }
        fn is_outside(&self) -> bool {
            false
        }
    }
    impl Target for Event {
        fn take(&self) -> bool {
            Event::take(self)
        }
        fn is_outside(&self) -> bool {
            false
        }
    }
    impl Target for Timer {
        fn take(&self) -> bool {
            Timer::take(self, Instant::now())
        }
        fn is_outside(&self) -> bool {
            false
        }
    }

    fn numbered(key: u64) -> Packet {
        Packet { key, value: 0, status: Status::SUCCESS, information: 0 }
    }
    fn tie<T: Target + 'static>(p: &WaitPacket, to: &Arc<T>, port: &Arc<Port>, n: u64) -> Result<bool, Status> {
        p.wait_for(to.clone(), key_of(&**to), None, port, numbered(n))
    }
    fn tie_timer(p: &WaitPacket, to: &Arc<Timer>, port: &Arc<Port>, n: u64) -> Result<bool, Status> {
        p.wait_for(to.clone(), key_of(&**to), Some(to.clone()), port, numbered(n))
    }
    fn keys(port: &Port) -> Vec<u64> {
        port.take(100).iter().map(|packet| packet.key).collect()
    }

    // waitpacket2.c 的 `semaphore two`、`semaphore full`、`over`：先来先得，归了包的不记在计数上
    #[test]
    fn shares_go_to_the_packets_in_order() {
        let (sem, port) = (Arc::new(Semaphore::new(0, 3).unwrap()), Arc::new(Port::default()));
        let packets = [(); 4].map(|()| WaitPacket::default());
        for (n, packet) in packets.iter().enumerate() {
            assert_eq!(tie(packet, &sem, &port, n as u64), Ok(false));
        }
        assert_eq!(packets[1].cancel(false), Status::SUCCESS);
        assert_eq!(sem.release(2), Ok(0));
        assert_eq!(
            (sem.count(), packets[0].cancel(false), packets[3].cancel(true)),
            (0, Status::PENDING, Status::SUCCESS)
        );
        assert_eq!(tie(&packets[0], &sem, &port, 9), Err(Status::INVALID_PARAMETER_1));
        assert_eq!(keys(&port), [0, 2]);
        assert_eq!(packets[0].cancel(true), Status::CANCELLED);
        assert_eq!(sem.release(1), Ok(0));
        assert_eq!((tie(&packets[0], &sem, &port, 9), sem.count()), (Ok(true), 0));
        assert_eq!((packets[0].cancel(true), port.len()), (Status::SUCCESS, 0));
    }

    // 触发、关联、取消、取包一起来：放了几份，取到的加剩下的就是几份，没有一个包永远占着
    #[test]
    fn racing_associations_lose_and_invent_nothing() {
        let (sem, port) = (Arc::new(Semaphore::new(0, i32::MAX).unwrap()), Arc::new(Port::default()));
        let packets = [(); 8].map(|()| WaitPacket::default());
        let (over, taken) = (AtomicBool::new(false), AtomicUsize::new(0));
        let (sem, port, packets, over, taken) = (&sem, &port, &packets, &over, &taken);
        std::thread::scope(|s| {
            let busy = [
                s.spawn(move || (0..20_000).for_each(|_| assert!(sem.release(1).is_ok()))),
                s.spawn(move || (0..10_000).for_each(|_| assert!(sem.release(2).is_ok()))),
            ];
            for half in packets.chunks(4) {
                s.spawn(move || {
                    while !over.load(Ordering::Relaxed) {
                        for packet in half {
                            let _ = tie(packet, sem, port, 1);
                            // 在端口里的留给取的人
                            packet.cancel(false);
                        }
                    }
                });
                s.spawn(move || {
                    while !over.load(Ordering::Relaxed) {
                        for packet in half {
                            let _ = tie(packet, sem, port, 2);
                        }
                        taken.fetch_add(port.take(3).len(), Ordering::Relaxed);
                    }
                });
            }
            busy.into_iter().for_each(|one| one.join().unwrap());
            over.store(true, Ordering::Relaxed);
        });
        for packet in packets {
            packet.cancel(false);
        }
        assert_eq!(taken.load(Ordering::Relaxed) + port.take(100).len() + sem.count() as usize, 40_000);
        assert!(packets.iter().all(|packet| packet.core.is() == IDLE));
    }

    // `queued port gone`、`port gone again`：端口没了，在里头的空出来；等着的接着等，等到了占着到撤掉
    #[test]
    fn a_port_that_goes_away() {
        let (event, port) = (Arc::new(Event::new(true, true)), Arc::new(Port::default()));
        let [queued, waiting] = [(); 2].map(|()| WaitPacket::default());
        assert_eq!((tie(&queued, &event, &port, 1), tie(&waiting, &event, &port, 2)), (Ok(true), Ok(false)));
        drop(port);
        assert_eq!(queued.cancel(true), Status::CANCELLED);
        event.set();
        assert_eq!((event.is_set(), waiting.cancel(false)), (false, Status::PENDING));
        assert_eq!((waiting.cancel(true), waiting.cancel(true)), (Status::SUCCESS, Status::CANCELLED));
    }

    // `timer …`：没有线程看钟，到了点来端口看一眼就有；周期的一次关联只拿一下，下一下留在计时器上；提前、取消都算数
    #[test]
    fn the_port_watches_the_clock_for_its_packets() {
        let (timer, port, packet) = (Arc::new(Timer::new(true)), Arc::new(Port::default()), WaitPacket::default());
        let now = Instant::now();
        let (hour, ms) = (Duration::from_secs(3600), Duration::from_millis(1));
        assert_eq!(tie_timer(&packet, &timer, &port, 1), Ok(false));
        assert_eq!(port.next_timer(), None);
        timer.set(now + hour, None, now);
        assert_eq!((port.next_timer(), port.len()), (Some(now + hour), 0));
        // 看着的只要一条，走了叫下一条
        assert_eq!((port.watch_clock(false), port.watch_clock(false)), (Some(now + hour), None));
        port.leave_clock();
        assert_eq!(port.watch_clock(false), Some(now + hour));
        timer.cancel(now);
        assert_eq!(port.next_timer(), None);
        timer.set(now + ms, Some(hour), now);
        std::thread::sleep(3 * ms);
        assert_eq!((keys(&port), port.next_timer(), timer.is_set(Instant::now())), (vec![1], None, false));
        timer.set(now, None, now);
        assert_eq!((tie_timer(&packet, &timer, &port, 2), keys(&port)), (Ok(true), vec![2]));
        assert!(!timer.is_set(Instant::now()));
        assert_eq!(tie_timer(&packet, &timer, &port, 3), Ok(false));
        timer.set(now + hour, None, now);
        assert_eq!((packet.cancel(true), port.next_timer()), (Status::SUCCESS, None));
    }
    // 到某个时刻的：系统时间没调过，看端口不挨个重算（四千个等着时放、取一个平常的包要 36 毫秒）；调过了重算
    #[test]
    fn wall_clock_timers_are_looked_at_again_only_when_the_time_was_set() {
        let (timer, port, packet) = (Arc::new(Timer::new(true)), Arc::new(Port::default()), WaitPacket::default());
        let (now, hour) = (Instant::now(), Duration::from_secs(3600));
        timer.schedule(now + hour, Some(std::time::SystemTime::now() + hour), None, now);
        assert_eq!(tie_timer(&packet, &timer, &port, 1), Ok(false));
        timer.time_jumps(hour);
        assert_eq!(port.len(), 0);
        port.time_was_set();
        assert_eq!((keys(&port), port.next_timer()), (vec![1], None));
    }
}
