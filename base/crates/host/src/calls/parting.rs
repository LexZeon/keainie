// SPDX-License-Identifier: LGPL-2.1-or-later
//! 环境要停时，程序这一边记着的（ADR 0320 第 4 条）。全系在叫停的那几条连接上：最后一个走了，拿到答复走的、自己没了的都一样，
//! 就当没停过，以后再停从头问。在办的线程拿着自己是第几回，看到换了就收手（[`super::Calls::part`]）。

use base_nt::session::Leaving;
use std::collections::BTreeMap;

/// 一个叫停的，在它的连接断开以前
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Caller {
    /// 带着秒数：没响应的、不答应的都照样往下走，不等别的程序
    hard: bool,
    /// 说了都答应了、走吧；最后收没有窗口的，一来就是说了
    go: bool,
}

#[derive(Debug)]
pub(super) struct Parting {
    /// 现在是第几回
    round: u64,
    /// 有一条线程在问、在等、在收尾：再有人来就跟着等，不让用户答两回
    busy: bool,
    callers: BTreeMap<u64, Caller>,
    /// 下一条连接是几号
    next: u64,
    /// 问得怎么样了
    how: Leaving,
    /// 用户自己点了「退出」：答应了就走，不等别的程序，叫停的走了也接着办
    quit: bool,
    /// 用户自己点的「退出」、Mac 的注销，还没完的有几趟。停环境的线程等它办完。
    pub quitting: usize,
    /// 其中有 Cmd-Q、程序坞的「退出」，从投关闭命令到等程序自己退（ADR 0324）
    closing: bool,
    /// ADR 0321：答应那一刻和那时看得见的窗口。作罢时跟这一回一起清。
    pub agreed: Option<(u64, Vec<u32>)>,
}

impl Default for Parting {
    fn default() -> Self {
        let callers = BTreeMap::new();
        Parting {
            round: 0,
            busy: false,
            callers,
            next: 0,
            how: Leaving::NotAsked,
            quit: false,
            quitting: 0,
            closing: false,
            agreed: None,
        }
    }
}

impl Parting {
    /// 来了一个叫停的。答它是几号；没有人在问的，再答要开始的是第几回
    pub fn join(&mut self, hard: bool, go: bool) -> (u64, Option<u64>) {
        self.next += 1;
        self.callers.insert(self.next, Caller { hard, go });
        if self.busy {
            return (self.next, None);
        }
        (self.round, self.busy, self.quit, self.how) = (self.round + 1, true, false, Leaving::Asking);
        (self.next, Some(self.round))
    }

    /// ADR 0321：叫停的要再问，不是准它走。先改答复，别让另一条连接看见上回的答应。
    pub fn ask_again(&mut self) {
        if self.agreed.take().is_some() {
            self.how = Leaving::Asking;
        }
    }

    /// 几号说都答应了，走吧
    pub fn go(&mut self, caller: u64) {
        if let Some(caller) = self.callers.get_mut(&caller) {
            caller.go = true;
        }
    }

    /// 几号走了
    pub fn leave(&mut self, caller: u64) {
        self.callers.remove(&caller);
        if self.callers.is_empty() && !self.quit {
            self.agreed = None;
            self.round += 1;
            (self.busy, self.how) = (false, Leaving::NotAsked);
        }
    }

    /// ADR 0324：两个 Mac 请求不能各关一遍。停环境已经在办的，退出跟它一起走，不另投 SC_CLOSE。
    pub fn begin_mac(&mut self, quit: bool) -> bool {
        if self.closing || quit && self.quitting > 0 {
            return false;
        }
        if quit && self.busy {
            self.quits();
            return false;
        }
        self.closing = quit;
        self.quitting += 1;
        true
    }

    pub fn mac_done(&mut self, quit: bool) {
        if quit {
            self.closing = false;
        }
        self.quitting -= 1;
    }

    /// 正问着的时候，用户自己点了「退出」
    pub fn quits(&mut self) {
        self.quit = self.busy;
    }

    /// 还是第 `round` 回
    pub fn is(&self, round: u64) -> bool {
        self.busy && self.round == round
    }

    pub fn busy(&self) -> bool {
        self.busy
    }

    /// 第 `round` 回问得怎么样了
    pub fn say(&mut self, round: u64, how: Leaving) {
        if self.is(round) {
            self.how = how;
        }
    }

    /// 第 `round` 回到此为止，程序不走
    pub fn over(&mut self, round: u64, how: Leaving) {
        if self.is(round) {
            let how = if self.callers.is_empty() { Leaving::NotAsked } else { how };
            self.agreed = None;
            (self.busy, self.quit, self.how) = (false, false, how);
            // 说过的「走吧」是这一回的
            self.callers.values_mut().for_each(|caller| caller.go = false);
        }
    }

    pub fn how(&self) -> Leaving {
        self.how
    }

    /// 有带着秒数的
    pub fn hard(&self) -> bool {
        self.callers.values().any(|caller| caller.hard)
    }

    /// 一来就说了走吧：最后收没有窗口的那一步。只在刚开始这一回的时候问
    pub fn last(&self) -> bool {
        self.callers.values().any(|caller| caller.go)
    }

    /// 用户自己点了「退出」
    pub fn quit(&self) -> bool {
        self.quit
    }

    /// 答应了的可以走了
    pub fn goes(&self) -> bool {
        self.quit || self.callers.values().any(|caller| caller.go || caller.hard)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asking_again_is_not_permission_to_go() {
        let mut p = Parting::default();
        let (caller, _) = p.join(false, false);
        p.agreed = Some((1, vec![7]));
        p.ask_again();
        assert_eq!(p.how(), Leaving::Asking);
        assert!(!p.goes());
        p.agreed = Some((2, vec![8]));
        p.leave(caller);
        assert_eq!(kept(&p), kept(&Parting::default()));
    }

    /// 除了号，还记着什么
    fn kept(parting: &Parting) -> String {
        format!(
            "{:?}",
            Parting { round: 0, next: 0, callers: parting.callers.clone(), agreed: parting.agreed.clone(), ..*parting }
        )
    }

    /// 叫停的走了，和没停过一个样，不管走到了哪一步；在办的线程看得出不是自己的那一回了，它再说什么都不算
    #[test]
    fn nothing_is_left_when_the_callers_are_gone() {
        let fresh = kept(&Parting::default());
        for (hard, go) in [(false, false), (true, false), (false, true), (true, true)] {
            for how in [Leaving::Asking, Leaving::Agreed, Leaving::Silent, Leaving::Refused] {
                let mut parting = Parting::default();
                let (caller, round) = parting.join(hard, go);
                let round = round.unwrap();
                parting.say(round, how);
                parting.go(caller);
                assert!(parting.is(round) && parting.goes() && parting.how() == how);
                parting.leave(caller);
                assert_eq!(kept(&parting), fresh);
                parting.say(round, Leaving::Silent);
                parting.over(round, Leaving::Refused);
                assert_eq!((kept(&parting), parting.is(round)), (fresh.clone(), false));
                // 再停从头问，上一回的线程还没收完也一样
                let (_, again) = parting.join(false, false);
                assert!(again.is_some_and(|again| again != round && parting.is(again) && !parting.is(round)));
                assert_eq!((parting.how(), parting.goes(), parting.hard()), (Leaving::Asking, false, false));
                // 答完了才走的也一样
                let (caller, _) = parting.join(hard, go);
                parting.over(again.unwrap(), how);
                assert_eq!((parting.busy(), parting.how()), (false, how), "还没走的听得到答的是什么");
                parting.leave(caller - 1);
                parting.leave(caller);
                assert_eq!(kept(&parting), fresh);
            }
        }
    }

    /// 几个叫停的：只问一遍，走了一个别的还在等；带秒数的走了，就又照不带秒数的来
    #[test]
    fn a_round_goes_on_while_someone_is_still_there() {
        let mut parting = Parting::default();
        let (first, round) = parting.join(false, false);
        let round = round.unwrap();
        let (hard, none) = parting.join(true, false);
        assert!(none.is_none() && parting.hard() && parting.goes());
        parting.leave(hard);
        assert!(parting.is(round) && !parting.hard() && !parting.goes());
        let (last, _) = parting.join(false, false);
        parting.go(first);
        assert!(parting.goes());
        parting.leave(first);
        assert!(parting.is(round) && !parting.goes(), "说走的那个没了");
        parting.go(last);
        parting.over(round, Leaving::Refused);
        assert_eq!((parting.how(), parting.goes()), (Leaving::Refused, false), "下一回还没有人说走");
    }

    /// ADR 0324：先来的只办一趟。自己点了两次不替后来叫停的人说走；停环境先来的，答应了就走。
    #[test]
    fn quit_and_stop_share_one_round() {
        let mut p = Parting::default();
        assert!(p.begin_mac(true));
        let (_, round) = p.join(false, false);
        assert!(!p.begin_mac(true) && !p.begin_mac(false));
        assert!(p.quitting == 1 && !p.goes());
        p.mac_done(true);
        assert!(p.is(round.unwrap()));
        assert!(!p.begin_mac(true));
        assert!(p.goes() && p.quitting == 0);
    }

    /// 用户自己点的「退出」不因为叫停的走了就不算；没在问的时候点的不留着
    #[test]
    fn the_users_own_quit_outlives_the_callers() {
        let mut parting = Parting::default();
        parting.quits();
        assert!(!parting.goes());
        let (caller, round) = parting.join(false, false);
        parting.quits();
        parting.leave(caller);
        assert!(parting.is(round.unwrap()) && parting.goes());
        parting.over(round.unwrap(), Leaving::Refused);
        assert_eq!(kept(&parting), kept(&Parting::default()));
    }
}
