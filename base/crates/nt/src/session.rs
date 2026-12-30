//! 结束会话（ADR 0279）：Mac 上点「退出」（Cmd-Q、Dock）先试关窗口（ADR 0324）。要结束会话、注销、重启、关机时，照 Windows 结束会话的规矩先问程序。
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
/// 说了结束以后（WM_ENDSESSION），一直不取消息的程序等多久（100 纳秒为单位）：它多半在存盘，文档叫程序把费时的收尾放在这里做。
/// 文档「Application Shutdown Changes in Windows Vista」表 2：有看得见的窗口的 30 秒，没有的 5 秒
pub const SAVING_WITHIN: u64 = 30 * 10_000_000;

/// 为什么要结束（Mac 的退出请求带的原因，`AERegistry.h` 的 `kAEQuitReason`）
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    /// 只退出这个程序（Cmd-Q、Dock 的「退出」）：先关窗口，退到重启管理器那条路时用 ENDSESSION_CLOSEAPP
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

    /// 几个进程之间传的一个字节（`as u8`）认回来
    pub fn from_byte(byte: u8) -> Option<Reason> {
        [Reason::Quit, Reason::LogOut, Reason::ShutDown].into_iter().find(|&reason| reason as u8 == byte)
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

/// 环境要停、请一个程序走（底座的 leaving.rs），它现在怎么样
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Leaving {
    /// 没请过，或者没有窗口、没有什么可问的
    NotAsked,
    /// 正在问：程序还没答，可能正弹着「存不存」等用户。或者已经说了走，它在收尾
    Asking,
    /// 都答应了，等别的程序也答完（[`crate::session`] 的头一段：都答应了才结束）
    Agreed,
    /// 说了不走（用户点了「取消」）
    Refused,
    /// 不理人：窗口的线程一直不取消息，或者整个进程停住了
    Silent,
    /// 答应以后，用户又在这里按过键、点过，或者它又开了窗口：可能又有没存的，走以前要再问一遍
    Moved,
}

impl Leaving {
    pub fn from_byte(byte: u8) -> Option<Leaving> {
        use Leaving::{Agreed, Asking, Moved, NotAsked, Refused, Silent};
        [NotAsked, Asking, Agreed, Refused, Silent, Moved].into_iter().find(|&l| l as u8 == byte)
    }
}

/// 停环境时一个程序现在怎么样（ADR 0320），它自己说的
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Standing {
    pub how: Leaving,
    /// 有没做完的事，从外面看不出它忙：近 1 秒往文件里写过，在 WM_ENDSESSION 里，弹着框在问用户，或还在替程序送数据
    pub works: bool,
    /// Net/exit_sending_*：独自跑的命令行也要给已关的发送端留时间
    pub draining: bool,
    /// 有过窗口的线程停在这几个进程上，等它们结束（Mac 的进程号）
    pub awaits: std::collections::BTreeSet<u32>,
}

impl Standing {
    pub fn encode(&self) -> Vec<u8> {
        // ADR 0320：沿用原来表示忙的字节，旧版看非零，新版还能分出发送收尾。
        let head = [self.how as u8, u8::from(self.works) | (u8::from(self.draining) << 1)];
        head.into_iter().chain(self.awaits.iter().flat_map(|mac| mac.to_le_bytes())).collect()
    }

    pub fn decode(bytes: &[u8]) -> Option<Standing> {
        let (&[how, works], awaits) = bytes.split_first_chunk()?;
        let (awaits, rest) = awaits.as_chunks();
        let awaits = awaits.iter().map(|mac| u32::from_le_bytes(*mac)).collect();
        let standing = Standing { how: Leaving::from_byte(how)?, works: works != 0, draining: works & 2 != 0, awaits };
        rest.is_empty().then_some(standing)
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

    /// 定了没有：都答了，或者没答的都没响应（`quiet_for` 是那条线程多久没取消息了，`patience` 是多久算没响应，100 纳秒）。
    /// 还要等答 None。有一个不答应就是不答应（不答应的线程等它答完：它在取消息，不会一直等）
    pub fn outcome(&self, quiet_for: impl Fn(u64) -> u64, patience: u64) -> Option<Outcome> {
        let hung: Vec<u64> = self.waiting.iter().copied().filter(|&t| quiet_for(t) >= patience).collect();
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
    fn a_standing_survives_the_way() {
        for (how, awaits) in [(Leaving::Asking, vec![]), (Leaving::Silent, vec![7, 0x1234_5678])] {
            for (works, draining) in [(false, false), (true, false), (true, true)] {
                let standing = Standing { how, works, draining, awaits: awaits.iter().copied().collect() };
                let bytes = standing.encode();
                assert_eq!(bytes[1] != 0, works);
                assert_eq!(bytes.len(), 2 + 4 * awaits.len());
                assert_eq!(Standing::decode(&bytes), Some(standing));
                assert_eq!(Standing::decode(&bytes[..bytes.len() - 1]), None);
            }
        }
        assert_eq!(Standing::decode(&[9, 0]), None);
    }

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
        assert_eq!(round.outcome(busy, HUNG_AFTER), None);
        round.answer(7, true);
        assert_eq!(round.outcome(busy, HUNG_AFTER), None);
        assert_eq!(round.waiting().collect::<Vec<_>>(), [9]);
        assert!(round.waits_for(9) && !round.waits_for(7));
        // 9 一直在取消息（比如对话框在等用户）：一直等
        assert_eq!(round.outcome(|_| HUNG_AFTER - 1, HUNG_AFTER), None);
        // 9 五秒没取消息：没响应，当它答应
        assert_eq!(
            round.outcome(|t| if t == 9 { HUNG_AFTER } else { 0 }, HUNG_AFTER),
            Some(Outcome::Agreed { hung: vec![9] })
        );
        // 说好了等得更久的（在存盘）接着等
        assert_eq!(round.outcome(|_| HUNG_AFTER, SAVING_WITHIN), None);
        round.answer(9, true);
        assert_eq!(round.outcome(busy, HUNG_AFTER), Some(Outcome::Agreed { hung: vec![] }));
        // 不在这一轮的线程答了不算
        round.answer(11, false);
        assert_eq!(round.outcome(busy, HUNG_AFTER), Some(Outcome::Agreed { hung: vec![] }));
    }

    #[test]
    fn one_refusal_is_enough() {
        let mut round = Round::new([7, 9]);
        round.answer(9, false);
        assert_eq!(round.outcome(|_| 0, HUNG_AFTER), None, "7 还在答");
        assert_eq!(round.outcome(|_| HUNG_AFTER, HUNG_AFTER), Some(Outcome::Refused));
        round.answer(7, true);
        assert_eq!(round.outcome(|_| 0, HUNG_AFTER), Some(Outcome::Refused));
        // 没有线程要问：直接答应
        assert_eq!(Round::new([]).outcome(|_| 0, HUNG_AFTER), Some(Outcome::Agreed { hung: vec![] }));
    }
}
