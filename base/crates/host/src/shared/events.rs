// SPDX-License-Identifier: LGPL-2.1-or-later
//! 文档「SetWinEventHook」要求 OUTOFCONTEXT 排队保序。ADR 0328：整个桌面一本流水，
//! 在表锁里取号、写完才公布，收的人各记读到哪里。进程死了 OFD 读锁自动掉，下一次报事清掉提示。
use super::*;
use base_nt::win_event::*;

const COUNT: usize = 32768;
const MASK_AT: usize = super::EVENTS_AT;
const END: usize = MASK_AT + 8;
const FIRST: usize = MASK_AT + 4096;
pub(super) const ROOM: usize = 4096 + COUNT * 32;
// 离热键和已有的各段锁都远。每种事件一个字节，听它的进程共用读锁。
const BYTE: i64 = 1 << 43;
const KINDS: [u32; 11] = [
    EVENT_SYSTEM_FOREGROUND,
    EVENT_SYSTEM_MOVESIZESTART,
    EVENT_SYSTEM_MOVESIZEEND,
    EVENT_SYSTEM_MINIMIZESTART,
    EVENT_SYSTEM_MINIMIZEEND,
    EVENT_OBJECT_CREATE,
    EVENT_OBJECT_DESTROY,
    EVENT_OBJECT_SHOW,
    EVENT_OBJECT_HIDE,
    EVENT_OBJECT_LOCATIONCHANGE,
    EVENT_OBJECT_NAMECHANGE,
];

pub(crate) fn interest(hooks: &Hooks) -> u64 {
    KINDS.iter().enumerate().filter(|(_, e)| hooks.hears_abroad(**e)).fold(0, |m, (i, _)| m | 1 << i)
}

impl Shared {
    #[cfg(target_arch = "x86_64")]
    pub(crate) fn event_mask(&self) -> &AtomicU64 {
        self.word(MASK_AT)
    }

    pub(crate) fn listen(&self, old: u64, new: u64) -> u64 {
        self.locked(|| {
            let mut mask = self.word(MASK_AT).load(Ordering::Relaxed);
            for i in 0..KINDS.len() {
                let bit = 1 << i;
                if (old ^ new) & bit == 0 {
                    continue;
                }
                let byte = BYTE + i as i64;
                if new & bit != 0 {
                    if ofd(self.raw(), byte, libc::F_RDLCK, false).is_ok() {
                        mask |= bit;
                    }
                } else {
                    let _ = ofd(self.raw(), byte, libc::F_UNLCK, false);
                    if !held_elsewhere(self.raw(), byte, 1, libc::F_WRLCK).unwrap_or(true) {
                        mask &= !bit;
                    }
                }
            }
            self.word(MASK_AT).store(mask, Ordering::Release);
            self.end().load(Ordering::Acquire)
        })
    }

    fn end(&self) -> &AtomicU64 {
        self.word(END)
    }

    #[cfg(target_arch = "x86_64")]
    pub(crate) fn wait_event(&self, seen: u64) {
        named::sleep_on(self.end(), seen, None);
    }

    // 顺手把比自己这件早的取回。本进程的已经在原路投过，来源和事件所属的进程
    // 分开记（Events/abroad：可以替别的窗口报）。锁里不碰进程的消息队列。
    pub(crate) fn exchange(&self, from: u64, own: u64, send: Option<&Happened>) -> (u64, Vec<(u64, Happened)>) {
        let sender = base_nt::process::this_id();
        let at = |n: u64| FIRST + (n as usize % COUNT) * 32;
        let (end, out, sent) = self.locked(|| {
            let mut end = self.end().load(Ordering::Relaxed);
            let mut out = Vec::new();
            if own != 0 {
                if end.saturating_sub(from) > COUNT as u64 && crate::verbose() {
                    eprintln!("底座：窗口事件积压超过 {COUNT} 条，最早的已经覆盖");
                }
                for n in from.max(end.saturating_sub(COUNT as u64))..end {
                    let get = |offset| self.word(at(n) + offset).load(Ordering::Relaxed);
                    let a = get(0);
                    if a as u32 == sender {
                        continue;
                    }
                    let (b, c, d) = (get(8), get(16), get(24));
                    out.push((
                        n,
                        Happened {
                            event: (a >> 32) as u32,
                            hwnd: b as u32,
                            process: (b >> 32) as u32,
                            thread: c as u32,
                            time: (c >> 32) as u32,
                            object: d as i32,
                            child: (d >> 32) as i32,
                        },
                    ));
                }
            }
            if let Some(e) = send {
                if let Some(i) = KINDS.iter().position(|&k| k == e.event) {
                    if held_elsewhere(self.raw(), BYTE + i as i64, 1, libc::F_WRLCK).unwrap_or(true) {
                        let put = |offset, low: u32, high: u32| {
                            self.word(at(end) + offset).store(u64::from(low) | u64::from(high) << 32, Ordering::Relaxed)
                        };
                        put(0, sender, e.event);
                        put(8, e.hwnd, e.process);
                        put(16, e.thread, e.time);
                        put(24, e.object as u32, e.child as u32);
                        end = end.wrapping_add(1);
                        self.end().store(end, Ordering::Release);
                        return (end, out, true);
                    } else if own & (1 << i) == 0 {
                        self.word(MASK_AT).fetch_and(!(1 << i), Ordering::Release);
                    }
                }
            }
            (end, out, false)
        });
        if sent {
            named::wake_all(self.end());
        }
        (end, out)
    }
}

pub(crate) fn includes(mask: u64, event: u32) -> bool {
    KINDS.iter().position(|&e| e == event).is_some_and(|i| mask & (1 << i) != 0)
}

#[cfg(test)]
mod tests {
    use super::super::tests::{table, ONE_AT_A_TIME};
    use super::*;

    // 文档「SetWinEventHook」和 man fcntl：最后一个收听进程消失，下一次发布清零。
    #[test]
    fn only_live_listeners_count() -> std::io::Result<()> {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
        let (path, a) = table("window-events");
        let b = Shared::open(&path)?;
        let c = Shared::open(&path)?;
        let event =
            Happened { event: EVENT_SYSTEM_FOREGROUND, hwnd: 2, process: 4, thread: 8, time: 1, object: 0, child: 0 };
        let start = b.listen(0, 1);
        c.listen(0, 1);
        b.listen(1, 0);
        assert_eq!(a.exchange(0, 0, Some(&event)).0, start + 1);
        drop(c);
        assert_eq!(a.exchange(0, 0, Some(&event)).0, start + 1);
        assert_eq!(a.word(MASK_AT).load(Ordering::Acquire), 0);
        if let Some(folder) = path.parent() {
            std::fs::remove_dir_all(folder)?;
        }
        Ok(())
    }
}
