//! 结束会话（ADR 0279）：Mac 上点「退出」（Cmd-Q、Dock）、注销、重启、关机时，照 Windows 结束会话的规矩先问程序。
//!
//! 文档「WM_QUERYENDSESSION」「WM_ENDSESSION」：先给顶层窗口发 WM_QUERYENDSESSION，都答 TRUE 才结束，接着发 WM_ENDSESSION(TRUE)，
//! 程序处理完以后随时可以被结束；有一个答 FALSE 就不结束，发 WM_ENDSESSION(FALSE)。
//! 文档「IsHungAppWindow」：不在等输入、5 秒内没取过消息的算没响应。没响应的不等它：问的时候当它答应，结束时不等它处理完——
//! 程序卡住了 Mac 那边照样能退出（顾问 2026-12-14）。在对话框里等用户的程序一直在取消息，不算没响应，一直等。
//! 这里只管判定；发消息、等、结束进程在宿主（`calls.rs`）。

use std::collections::{BTreeMap, BTreeSet};

pub const WM_QUERYENDSESSION: u32 = 0x0011;
pub const WM_ENDSESSION: u32 = 0x0016;
/// 文档「WM_QUERYENDSESSION」：程序得关掉（重启管理器用的）
pub const ENDSESSION_CLOSEAPP: u32 = 0x0000_0001;
pub const ENDSESSION_CRITICAL: u32 = 0x4000_0000;
/// 用户在注销
pub const ENDSESSION_LOGOFF: u32 = 0x8000_0000;
/// 文档「IsHungAppWindow」：5 秒没取消息算没响应（100 纳秒为单位）
pub const HUNG_AFTER: u64 = 5 * 10_000_000;

/// 为什么要结束（Mac 的退出请求带的原因，`AERegistry.h` 的 `kAEQuitReason`）
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    /// 只退出这个程序（Cmd-Q、Dock 的「退出」）：像重启管理器关一个程序，ENDSESSION_CLOSEAPP
    Quit,
    /// 注销：ENDSESSION_LOGOFF
    LogOut,
    /// 重启、关机：0
    ShutDown,
}

impl Reason {
    /// WM_QUERYENDSESSION、WM_ENDSESSION 的 lParam
    pub fn flags(self) -> u32 {
        match self {
            Reason::Quit => ENDSESSION_CLOSEAPP,
            Reason::LogOut => ENDSESSION_LOGOFF,
            Reason::ShutDown => 0,
        }
    }

    /// 从退出请求带的原因（四个字符的代码）认：注销 'logo'、'rlgo'，重启关机 'rrst'、'rsdn'、'rest'、'shut'，别的（没有原因）是只退出这个程序
    pub fn from_code(code: u32) -> Reason {
        match &code.to_be_bytes() {
            b"logo" | b"rlgo" => Reason::LogOut,
            b"rrst" | b"rsdn" | b"rest" | b"shut" => Reason::ShutDown,
            _ => Reason::Quit,
        }
    }
}

/// 问的结果
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// 都答应了（`hung` 是没响应、当它答应的线程）
    Agreed { hung: Vec<u64> },
    /// 有不答应的
    Refused,
}

/// 一轮：问了哪些线程，谁答了什么
#[derive(Debug, Default)]
pub struct Round {
    waiting: BTreeSet<u64>,
    answers: BTreeMap<u64, bool>,
}

impl Round {
    pub fn new(threads: impl IntoIterator<Item = u64>) -> Round {
        Round { waiting: threads.into_iter().collect(), answers: BTreeMap::new() }
    }

    /// `thread` 答了（结束那一步答的是「处理完了」）
    pub fn answer(&mut self, thread: u64, agreed: bool) {
        if self.waiting.remove(&thread) {
            self.answers.insert(thread, agreed);
        }
    }

    /// 还没答的线程
    pub fn waiting(&self) -> impl Iterator<Item = u64> + '_ {
        self.waiting.iter().copied()
    }

    /// 还在等 `thread` 答（过时的事不做：这一轮已经过了，或者它没响应、已经不等它了）
    pub fn waits_for(&self, thread: u64) -> bool {
        self.waiting.contains(&thread)
    }

    /// 定了没有：都答了，或者没答的都没响应（`quiet_for` 是那条线程多久没取消息了，100 纳秒）。还要等答 None。
    /// 有一个不答应就是不答应（不答应的线程等它答完：它在取消息，不会一直等）
    pub fn outcome(&self, quiet_for: impl Fn(u64) -> u64) -> Option<Outcome> {
        let hung: Vec<u64> = self.waiting.iter().copied().filter(|&t| quiet_for(t) >= HUNG_AFTER).collect();
        if hung.len() < self.waiting.len() {
            return None;
        }
        if self.answers.values().any(|&agreed| !agreed) {
            return Some(Outcome::Refused);
        }
        Some(Outcome::Agreed { hung })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reasons_turn_into_the_documented_flags() {
        assert_eq!(Reason::from_code(u32::from_be_bytes(*b"logo")), Reason::LogOut);
        assert_eq!(Reason::from_code(u32::from_be_bytes(*b"rlgo")).flags(), ENDSESSION_LOGOFF);
        assert_eq!(Reason::from_code(u32::from_be_bytes(*b"rsdn")).flags(), 0);
        assert_eq!(Reason::from_code(u32::from_be_bytes(*b"shut")), Reason::ShutDown);
        assert_eq!(Reason::from_code(0), Reason::Quit);
        assert_eq!(Reason::Quit.flags(), ENDSESSION_CLOSEAPP);
    }

    #[test]
    fn everyone_has_to_answer_unless_they_hang() {
        let mut round = Round::new([7, 9]);
        let busy = |_| 0;
        assert_eq!(round.outcome(busy), None);
        round.answer(7, true);
        assert_eq!(round.outcome(busy), None);
        assert_eq!(round.waiting().collect::<Vec<_>>(), [9]);
        assert!(round.waits_for(9) && !round.waits_for(7));
        // 9 一直在取消息（比如对话框在等用户）：一直等
        assert_eq!(round.outcome(|_| HUNG_AFTER - 1), None);
        // 9 五秒没取消息：没响应，当它答应
        assert_eq!(round.outcome(|t| if t == 9 { HUNG_AFTER } else { 0 }), Some(Outcome::Agreed { hung: vec![9] }));
        round.answer(9, true);
        assert_eq!(round.outcome(busy), Some(Outcome::Agreed { hung: vec![] }));
        // 不在这一轮的线程答了不算
        round.answer(11, false);
        assert_eq!(round.outcome(busy), Some(Outcome::Agreed { hung: vec![] }));
    }

    #[test]
    fn one_refusal_is_enough() {
        let mut round = Round::new([7, 9]);
        round.answer(9, false);
        assert_eq!(round.outcome(|_| 0), None, "7 还在答");
        assert_eq!(round.outcome(|_| HUNG_AFTER), Some(Outcome::Refused));
        round.answer(7, true);
        assert_eq!(round.outcome(|_| 0), Some(Outcome::Refused));
        // 没有线程要问：直接答应
        assert_eq!(Round::new([]).outcome(|_| 0), Some(Outcome::Agreed { hung: vec![] }));
    }
}
