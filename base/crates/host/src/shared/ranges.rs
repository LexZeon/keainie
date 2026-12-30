// SPDX-License-Identifier: LGPL-2.1-or-later
//! 窗口句柄的段（[`base_nt::window::Claim`]）和线程号归谁，放在共用的表（[`super::Shared`]）里，三页加 64 页：有名字的对象后面、开着的文件前面。
//!
//! 真 Windows 上窗口句柄整个桌面一份，一个进程拿着另一个进程的窗口句柄照样能问（文档「IsWindow」「GetWindowThreadProcessId」，
//! tools/nt-answers/firefox/xwin.c）。底座每个进程自己一张窗口表，所以句柄的低 16 位分成段，谁占了哪段记在这里：
//! 拿到一个句柄就知道该去问哪个进程（[`crate::peer`]）。
//!
//! - 前面 [`BLOCKS`] 个字，一段一个：占着它的槽加一（0 是没人占）；
//! - 后面一个槽一个字：那个槽的 Mac 进程号；
//! - 再一个字：线程号发到第几批了（[`base_nt::thread::ids_from`]，整个系统不重）；
//! - 再一个字：段换过几回人，没变的不用再把 [`BLOCKS`] 个字看一遍；
//! - 再从整页起，一批线程号半个字（4 个字节）：领了它的 Mac 进程号（0 是没人领过）。拿着一个线程号就知道该问哪个进程，
//!   没发过的、自己进程里已经没了的马上答得出（文档「OpenThread」；一个个进程去问，十二个进程时要 175 微秒）。
//!
//! 占段拿表锁，看是谁的不拿。占着的人没了（槽的锁没了），段就能给别人；句柄的高 16 位接着他用过的数
//! （[`base_nt::desk::Desk::used`]），旧句柄不会指着新窗口。

use super::{Shared, SLOTS};
use base_nt::window::{BLOCK, BLOCKS};
use std::sync::atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering};

/// 前面几样占三页，后面是线程号归谁
pub(super) const ROOM: usize = 3 * 4096 + THREAD_BATCHES as usize * 4;
const PROCESSES_AT: usize = super::RANGES_AT + BLOCKS.next_multiple_of(8) * 8;
const THREADS_AT: usize = PROCESSES_AT + SLOTS * 8;
/// 段换过几回人（[`Shared::range_changes`]）。自己一行：常看，发线程号的那一格别来挤
const CHANGES_AT: usize = (THREADS_AT + 8).next_multiple_of(128);
/// 第几批线程号是谁领的。没碰过的页不占地方
const TAKERS_AT: usize = super::RANGES_AT + 3 * 4096;
const _: () = assert!(CHANGES_AT + 128 <= TAKERS_AT && SLOTS < OWNER as usize);
const _: () = assert!(TAKERS_AT + THREAD_BATCHES as usize * 4 == super::OPENS_AT);

/// 一段的字里占着它的槽加一。上面的位以前的版本用过，不看
const OWNER: u64 = 0xffff;

/// 线程号从这里起：进程号是 Mac 的进程号（不到十万）乘 4，都在它下面，不会重
const FIRST_THREAD: u64 = 0x8_0000;
/// 发多少批以后从头来：转了一圈还活着的线程才可能重
pub(super) const THREAD_BATCHES: u64 = 1 << 16;

/// 这个进程再占一段，答第几段。共用的表打不开的照没有别的进程那样从头一段接一段：窗口照样开得出来，只是别的进程问不到。
/// 槽满了的答 None，窗口开不成：从头数会和别的进程的句柄撞上，问自己的窗口问到别人那里去
#[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
pub(crate) fn claim() -> Option<usize> {
    claim_in(super::shared())
}
#[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
pub(super) fn claim_in(shared: Option<&Shared>) -> Option<usize> {
    static ALONE: AtomicUsize = AtomicUsize::new(0);
    match shared {
        Some(shared) => shared.claim_range(),
        None => Some(ALONE.fetch_add(1, Ordering::Relaxed)).filter(|&block| block < BLOCKS),
    }
}

/// 一批线程号从哪开始；共用的表打不开的答 None
#[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
pub(crate) fn thread_ids() -> Option<u64> {
    Some(super::shared()?.take_threads(std::process::id()))
}
/// 一批占多少个号
const BATCH: u64 = 4 * base_nt::thread::IDS_AT_ONCE;

impl Shared {
    /// Mac 进程 `mac` 领一批线程号，答从哪开始
    pub(super) fn take_threads(&self, mac: u32) -> u64 {
        let batch = self.word(THREADS_AT).fetch_add(1, Ordering::Relaxed) % THREAD_BATCHES;
        // 号交出去以前先写上是谁的
        self.taker(batch).store(mac, Ordering::Release);
        FIRST_THREAD + batch * BATCH
    }

    /// 线程号 `id` 是哪个进程（Mac 的进程号）领的；没发过的答 None。领的人可能已经没了，线程也可能已经结束，去问它就知道
    #[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
    pub(crate) fn thread_taker(&self, id: u64) -> Option<u32> {
        let batch = id.checked_sub(FIRST_THREAD)? / BATCH;
        (batch < THREAD_BATCHES).then(|| self.taker(batch).load(Ordering::Acquire)).filter(|&mac| mac != 0)
    }

    fn taker(&self, batch: u64) -> &AtomicU32 {
        // 安全：batch 小于 THREAD_BATCHES，在映射的 SIZE 个字节里、4 字节对齐（上面的 const 查过），映射一直在
        unsafe { &*self.base.add(TAKERS_AT + batch as usize * 4).cast::<AtomicU32>() }
    }

    fn range(&self, block: usize) -> &AtomicU64 {
        self.word(super::RANGES_AT + block * 8)
    }
    /// ADR 0390：只取候选进程号，调用处另核对打开表主人和槽锁。
    pub(super) fn slot_process(&self, slot: usize) -> Option<u32> {
        u32::try_from(self.process(slot).load(Ordering::Acquire)).ok().filter(|&mac| mac != 0)
    }

    fn process(&self, slot: usize) -> &AtomicU64 {
        self.word(PROCESSES_AT + slot * 8)
    }

    /// 这个进程再占一段，从头一段没人占的开始。都占着的答 None
    pub(crate) fn claim_range(&self) -> Option<usize> {
        let slot = self.slot()?;
        self.locked(|| {
            (0..BLOCKS).find(|&block| {
                let word = self.range(block);
                let now = word.load(Ordering::Acquire);
                if (now & OWNER).checked_sub(1).is_some_and(|owner| self.alive(owner as usize)) {
                    return false;
                }
                // 上一个进程没来得及收的
                self.desk().bury(block);
                word.store(slot as u64 + 1, Ordering::Release);
                self.word(CHANGES_AT).fetch_add(1, Ordering::Release);
                true
            })
        })
    }

    /// 段换过几回人：占下、收回各算一回。占着的进程没了、还没人收的不算
    #[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
    pub(super) fn range_changes(&self) -> u64 {
        self.word(CHANGES_AT).load(Ordering::Acquire)
    }

    /// 第 `block` 段是哪个槽占着；没人占的答 None
    pub(super) fn owner_slot(&self, block: usize) -> Option<usize> {
        (self.range(block).load(Ordering::Acquire) & OWNER).checked_sub(1).map(|slot| slot as usize)
    }

    /// 第 `block` 段是哪个进程占着（Mac 的进程号）。这个进程自己的、没人占的答 None；占着的人刚没了也可能答它，连过去就知道
    #[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
    pub(crate) fn range_owner(&self, block: usize) -> Option<u32> {
        if block >= BLOCKS {
            return None;
        }
        let slot = self.owner_slot(block)?;
        if slot >= SLOTS || self.slot.get().copied().flatten() == Some(slot) {
            return None;
        }
        self.slot_process(slot)
    }

    /// 占着段的别的进程，按段的次序，一个只说一次
    #[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
    pub(crate) fn range_owners(&self) -> Vec<u32> {
        let mut owners = Vec::new();
        for mac in (0..BLOCKS).filter_map(|block| self.range_owner(block)) {
            if !owners.contains(&mac) {
                owners.push(mac);
            }
        }
        owners
    }

    /// 进程 `mac` 开过窗口，现在还在
    #[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
    pub(crate) fn shows_windows(&self, mac: u32) -> bool {
        (0..BLOCKS).any(|block| self.range_owner(block) == Some(mac) && self.live_owner(block).is_some())
    }

    /// 在表锁里：这个进程刚占到槽 `slot`
    pub(super) fn settle(&self, slot: usize) {
        self.process(slot).store(std::process::id().into(), Ordering::Release);
    }

    /// 这个进程以外，进程 `mac` 还在不在（占到过槽的才认得）
    #[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
    pub(crate) fn lives(&self, mac: u32) -> bool {
        (0..SLOTS).any(|slot| self.process(slot).load(Ordering::Acquire) == u64::from(mac) && self.is_here(slot))
    }

    /// 进程 `mac` 没了：它占着的段、它锁着的前台都放开，窗口马上就都不在了，不用等谁来占。已经收好了的（好好走的自己收，
    /// [`crate::front::leave`]）、还没真的走的答 false。它的文件正一个个关着，锁还没放开的等一小会儿
    #[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
    pub(crate) fn bury(&self, mac: u32) -> bool {
        const MOST: u32 = 50;
        let desk = self.desk();
        let locked = desk.locked_by() == base_nt::process::id_from_mac(mac);
        let left = |&slot: &usize| {
            let empty = |index: usize| desk.look(index).is_none();
            let its = |&block: &usize| self.owner_slot(block) == Some(slot);
            let front = base_nt::window::block_of(desk.front().into());
            self.process(slot).load(Ordering::Acquire) == u64::from(mac)
                && (0..BLOCKS)
                    .filter(its)
                    .any(|block| front == Some(block) || !(block * BLOCK..(block + 1) * BLOCK).all(empty))
        };
        let slots: Vec<usize> = (0..SLOTS).filter(left).collect();
        if slots.is_empty() && !locked {
            return false;
        }
        let mut buried = false;
        for _ in 0..MOST {
            buried = self.locked(|| {
                // 表锁里没有人能占槽：看到锁没了，它就是没了
                if slots.iter().any(|&slot| self.alive(slot)) || slots.is_empty() && self.lives(mac) {
                    return false;
                }
                for &slot in &slots {
                    self.forget_ranges(slot);
                    self.process(slot).store(0, Ordering::Release);
                }
                desk.unlock_for(base_nt::process::id_from_mac(mac));
                true
            });
            if buried {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        buried
    }

    /// 在表锁里：槽 `slot` 以前的人占着的段都放开；上面的牌（[`super::desk`]）收掉
    pub(super) fn forget_ranges(&self, slot: usize) {
        let desk = self.desk();
        for block in 0..BLOCKS {
            let word = self.range(block);
            let now = word.load(Ordering::Acquire);
            if now & OWNER == slot as u64 + 1 {
                desk.bury(block);
                word.store(0, Ordering::Release);
                self.word(CHANGES_AT).fetch_add(1, Ordering::Release);
            }
        }
    }
}
