//! 系统时钟的精度（NtQueryTimerResolution、NtSetTimerResolution，ADR 0269）。
//!
//! 依据：文档「ExSetTimerResolution function (wdm.h)」（100 纳秒为单位，TRUE 是设、FALSE 是撤，答实际设上的），
//! 和真 Windows 的答案（`tools/nt-answers/q_timer_resolution.h`，Server 2022、2025 和 32 位四份一样）：
//! 1. 查：三个放答案的地方有一个不能写就 C0000005；最粗 15.625 毫秒，最细在 1 毫秒以内，现在的在两者之间；
//! 2. 设：放「现在」的地方不能写就 C0000005，也没设上；要得比最细还细给到最细；设上以后查到的就是设的；
//! 3. 一个进程只算一份，不数次数：设两次、撤一次就没了，再撤答 C0000245（没设过），「现在」照样写；
//! 4. winmm 的 timeBeginPeriod(1) 经过它（之后撤答成功）。
//!
//! 真 Windows 的「现在」是整台机器上所有进程要的里最细的；底座只管这一个进程：没要过就是最粗。

use std::sync::Mutex;

use crate::{Memory, Status};

/// 最粗：15.625 毫秒（真 Windows 答的，和系统时钟一格一样，`info::TICK`）
pub const COARSEST: u32 = 156_250;
/// 最细：0.5 毫秒（真 Windows 答在 1 毫秒以内，具体数见 ADR 0269）
pub const FINEST: u32 = 5_000;

/// 这个进程要的精度
pub struct Resolution {
    requested: Mutex<Option<u32>>,
}

impl Default for Resolution {
    fn default() -> Self {
        Self::new()
    }
}

impl Resolution {
    pub const fn new() -> Self {
        Resolution { requested: Mutex::new(None) }
    }

    /// 现在的精度：要过的照它（夹在最细和最粗之间），没要过是最粗
    pub fn current(&self) -> u32 {
        let requested = *self.requested.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        requested.map_or(COARSEST, |wanted| wanted.clamp(FINEST, COARSEST))
    }

    /// NtQueryTimerResolution 的 3 个参数：放最粗、最细、现在的地方
    pub fn query(&self, memory: &impl Memory, coarsest_at: u64, finest_at: u64, now_at: u64) -> Status {
        let places = [(coarsest_at, COARSEST), (finest_at, FINEST), (now_at, self.current())];
        // 先看三个地方都能写，一个都不能写也一个都不写（query_null_*）
        if places.iter().any(|&(at, _)| !memory.can_write(at, 4)) {
            return Status::ACCESS_VIOLATION;
        }
        if places.iter().all(|&(at, value)| memory.write(at, &value.to_le_bytes())) {
            Status::SUCCESS
        } else {
            Status::ACCESS_VIOLATION
        }
    }

    /// NtSetTimerResolution 的 3 个参数：要的精度、设还是撤、放现在的精度的地方
    pub fn set(&self, memory: &impl Memory, wanted: u32, set: bool, now_at: u64) -> Status {
        // 放「现在」的地方不能写：也不设（set_null_now 以后撤答没设过）
        if !memory.can_write(now_at, 4) {
            return Status::ACCESS_VIOLATION;
        }
        let status = {
            let mut requested = self.requested.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            match (set, requested.is_some()) {
                (true, _) => {
                    *requested = Some(wanted);
                    Status::SUCCESS
                }
                (false, true) => {
                    *requested = None;
                    Status::SUCCESS
                }
                // 没设过就撤：「现在」照样写（unset_never_set）
                (false, false) => Status::TIMER_RESOLUTION_NOT_SET,
            }
        };
        if memory.write(now_at, &self.current().to_le_bytes()) {
            status
        } else {
            Status::ACCESS_VIOLATION
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    /// 0x1000 起 0x20 字节能写，别的地方都不能
    struct Page(RefCell<[u8; 0x20]>);
    impl Page {
        fn new() -> Page {
            Page(RefCell::new([0xa5; 0x20]))
        }
        fn at(&self, at: u64) -> u32 {
            let i = (at - 0x1000) as usize;
            u32::from_le_bytes(self.0.borrow()[i..i + 4].try_into().unwrap())
        }
    }
    impl Memory for Page {
        fn read_i64(&self, _: u64) -> Option<i64> {
            None
        }
        fn read(&self, _: u64, _: &mut [u8]) -> bool {
            false
        }
        fn can_read(&self, _: u64, _: usize) -> bool {
            false
        }
        fn can_write(&self, at: u64, len: usize) -> bool {
            at >= 0x1000 && at + len as u64 <= 0x1020
        }
        fn write(&self, at: u64, bytes: &[u8]) -> bool {
            if !self.can_write(at, bytes.len()) {
                return false;
            }
            let i = (at - 0x1000) as usize;
            self.0.borrow_mut()[i..i + bytes.len()].copy_from_slice(bytes);
            true
        }
    }
    const UNTOUCHED: u32 = 0xa5a5_a5a5;

    /// 第一批 TimerResolution/query、query_null_*
    #[test]
    fn query_answers_all_three_or_none() {
        let (me, page) = (Resolution::new(), Page::new());
        assert_eq!(me.query(&page, 0x1000, 0x1004, 0x1008), Status::SUCCESS);
        let (coarsest, finest, now) = (page.at(0x1000), page.at(0x1004), page.at(0x1008));
        assert_eq!(coarsest, 156_250, "coarsest_is_15_625ms");
        assert!(finest > 0 && finest <= 10_000, "finest_within_1ms");
        assert!((finest..=coarsest).contains(&now), "now_in_range");
        for (at, name) in [
            ((0, 0x1004, 0x1008), "null_coarsest"),
            ((0x1000, 0, 0x1008), "null_finest"),
            ((0x1000, 0x1004, 0), "null_now"),
        ] {
            let page = Page::new();
            assert_eq!(me.query(&page, at.0, at.1, at.2), Status::ACCESS_VIOLATION, "{name}");
            assert_eq!(
                (page.at(0x1000), page.at(0x1004), page.at(0x1008)),
                (UNTOUCHED, UNTOUCHED, UNTOUCHED),
                "{name} 写了"
            );
        }
    }

    /// 第一批 TimerResolution/ 设、撤那些：按答案的次序问一遍
    #[test]
    fn one_request_per_process_not_counted() {
        let (me, page) = (Resolution::new(), Page::new());
        // 没设过就撤：C0000245，「现在」照样写
        assert_eq!(me.set(&page, 10_000, false, 0x1000), Status::TIMER_RESOLUTION_NOT_SET, "unset_never_set");
        assert_ne!(page.at(0x1000), UNTOUCHED, "unset_never_set now_written");
        // 设 1 毫秒：答的、查到的都不粗过 1 毫秒
        assert_eq!(me.set(&page, 10_000, true, 0x1000), Status::SUCCESS, "set_1ms");
        assert!(page.at(0x1000) > 0 && page.at(0x1000) <= 10_000, "set_1ms now_within_1ms");
        assert_eq!(me.query(&page, 0x1004, 0x1008, 0x100c), Status::SUCCESS);
        assert!(page.at(0x100c) <= 10_000, "query_after_set_1ms");
        // 比最细还细：给到最细
        assert_eq!(me.set(&page, 1, true, 0x1010), Status::SUCCESS, "set_finer_than_finest");
        assert_eq!(page.at(0x1010), page.at(0x1008), "set_finer_than_finest now_is_finest");
        // 设了两次，撤一次就没了；再撤答没设过
        assert_eq!(me.set(&page, 1, false, 0x1000), Status::SUCCESS, "unset_after_two_sets");
        assert_eq!(page.at(0x1000), COARSEST, "unset_after_two_sets now_in_range");
        assert_eq!(me.set(&page, 1, false, 0x1000), Status::TIMER_RESOLUTION_NOT_SET, "unset_again");
        // 放「现在」的地方是空的：C0000005，也没设上
        assert_eq!(me.set(&page, 10_000, true, 0), Status::ACCESS_VIOLATION, "set_null_now");
        assert_eq!(me.set(&page, 10_000, false, 0x1000), Status::TIMER_RESOLUTION_NOT_SET, "unset_after_set_null_now");
        // 比最粗还粗：照样设上，「现在」在范围里；撤得掉
        assert_eq!(me.set(&page, 10_000_000, true, 0x1000), Status::SUCCESS, "set_coarser_than_coarsest");
        assert!((FINEST..=COARSEST).contains(&page.at(0x1000)), "set_coarser_than_coarsest now_in_range");
        assert_eq!(me.set(&page, 10_000_000, false, 0x1000), Status::SUCCESS, "unset_after_set_coarse");
        assert_eq!(me.current(), COARSEST);
    }
}
