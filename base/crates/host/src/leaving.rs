// SPDX-License-Identifier: LGPL-2.1-or-later
//! 停一个环境（ADR 0320 第 4 条）：照真 Windows 结束会话分两步。先请每个有看得见的窗口的程序走（[`Asking::ask`]），问到没有新的、
//! 没问过的；都答应了才让它们一起走（[`Asking::go`]），这以前谁都没走，有一个说不走的、叫停的人放手了，就整个作罢。
//! 它们走了再收没有看得见的窗口的（[`end`]）。
//! 程序在问用户「存不存」的时候一直等；用户说不走的、不理人的不动手，告诉叫停的人是谁，由他定。

use crate::peer::Running;
use base_nt::session::Leaving;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::{Duration, Instant};

/// 多久不答算不理人，和窗口没响应同一个数
const SILENT_AFTER: Duration = Duration::from_nanos(base_nt::session::HUNG_AFTER * 100);
/// 隔多久看一眼：程序多半几毫秒就答了，头几回看得勤，越等越稀
const FIRST_GLANCE: Duration = Duration::from_millis(5);
const GLANCE: Duration = Duration::from_millis(250);

/// 还留着的程序，和为什么：[`Leaving::Refused`]、[`Leaving::Silent`]，硬停的还可能是 [`Leaving::Asking`]（到点了还没答完）
pub(crate) type Left = Vec<(Running, Leaving)>;

/// 家在 `folder` 的程序，除了 `except`（自己也在里面、叫停的那个）
fn others(folder: &Path, except: Option<u32>) -> Vec<Running> {
    let mut all = crate::peer::running(folder);
    all.retain(|one| Some(one.mac) != except);
    all
}

/// 停一个环境，从头做到尾。答留着的（空的是都停了）；`Err` 是说了结束还结束不掉的有几个。
/// 没有 `until` 时有一个不走就停在那儿；有的是硬停：没响应的、不答应的都不管，到点还在的强行结束
pub(crate) fn stop(folder: &Path, except: Option<u32>, until: Option<Instant>) -> Result<Left, usize> {
    loop {
        let mut asking = Asking::new(folder, except, until);
        let mut left = asking.ask();
        if left.is_empty() {
            left = asking.go();
        }
        if until.is_none() && !left.is_empty() {
            return Ok(left);
        }
        // 收的时候刚好又开了一个有窗口的：从头再问
        match end(folder, except, until) {
            Ending::Over => return Ok(Vec::new()),
            Ending::Left(left) => return Ok(left),
            Ending::AskAgain => {}
            Ending::Stuck(left) => return Err(left),
        }
    }
}

/// 正在请一个环境的程序走。放手（drop）就是作罢：答应了的收到 WM_ENDSESSION(FALSE)，接着用
pub(crate) struct Asking<'a> {
    folder: &'a Path,
    except: Option<u32>,
    until: Option<Instant>,
    /// 请过的，请它的那条连接留着：断了它就知道作罢了
    held: HashMap<u32, Running>,
    /// 问它答不上来的，从什么时候起
    quiet_since: HashMap<u32, Instant>,
}

impl<'a> Asking<'a> {
    pub fn new(folder: &'a Path, except: Option<u32>, until: Option<Instant>) -> Self {
        Asking { folder, except, until, held: HashMap::new(), quiet_since: HashMap::new() }
    }

    /// 都问一遍，问的时候新开的也问，直到没有新的、都答完。空的是都答应了：没有 `until` 的谁都还没走，等 [`Asking::go`]；
    /// 有的问完就走了。没有看得见的窗口的不问，还在，见 [`end`]。
    ///
    /// 没有 `until` 时在问用户的一直等，不设时限；有不走的，等别的都答完再说。有的等到点为止，留着的由 [`end`] 收
    pub fn ask(&mut self) -> Left {
        self.settle(false)
    }

    /// 都答应了，走吧。等到都走了；这时候新开的照样先问。留着的除了不答应的，还有收尾时不理人的
    pub fn go(&mut self) -> Left {
        self.settle(true)
    }

    fn settle(&mut self, going: bool) -> Left {
        let mut glance = FIRST_GLANCE;
        loop {
            // 停住了的，问它一回要等上两秒：没答的从开始问算起
            let began = Instant::now();
            let mut all = others(self.folder, self.except);
            self.held.retain(|mac, _| all.iter().any(|one| one.mac == *mac));
            // 请过的（可能在等用户答「存不存」）不再请；没有窗口的每回都再问一声，它可能刚开了一扇
            let new: Vec<_> = all.iter().filter(|one| !self.held.contains_key(&one.mac)).collect();
            let answers = crate::peer::ask_to_leave(&new, self.until.is_some());
            let of = |wanted: Option<bool>| -> HashSet<u32> {
                new.iter().zip(&answers).filter(|(_, answer)| **answer == wanted).map(|(one, _)| one.mac).collect()
            };
            let (asked, silent) = (of(Some(true)), of(None));
            if !asked.is_empty() {
                self.held.extend(all.extract_if(.., |one| asked.contains(&one.mac)).map(|one| (one.mac, one)));
                glance = FIRST_GLANCE;
                continue;
            }
            let asking: Vec<_> = all.iter().filter(|one| self.held.contains_key(&one.mac)).collect();
            let states: HashMap<u32, Option<Leaving>> =
                asking.iter().map(|one| one.mac).zip(crate::peer::how_they_leave(&asking)).collect();
            let now = Instant::now();
            let quiet_since = &mut self.quiet_since;
            let mut unanswered =
                |mac: u32| now.duration_since(*quiet_since.entry(mac).or_insert(began)) >= SILENT_AFTER;
            let mut state = |one: &Running| match states.get(&one.mac) {
                // 刚走了的、停住了的都答不上来：走了的下一圈就没有它，停住了的久了才算。答没问过的，是说好了去问、还没问到
                Some(None | Some(Leaving::NotAsked)) if unanswered(one.mac) => Leaving::Silent,
                Some(None | Some(Leaving::NotAsked)) => Leaving::Asking,
                Some(Some(state)) => *state,
                None if !silent.contains(&one.mac) => Leaving::NotAsked,
                // 正在开门的马上就露面。久了还不露面，它也没有要问用户的
                None if one.starting && unanswered(one.mac) => Leaving::NotAsked,
                None if unanswered(one.mac) => Leaving::Silent,
                None => Leaving::Asking,
            };
            let how: HashMap<u32, Leaving> = all.iter().map(|one| (one.mac, state(one))).collect();
            self.quiet_since.retain(|mac, _| {
                silent.contains(mac) || matches!(states.get(mac), Some(None | Some(Leaving::NotAsked)))
            });
            if going {
                let agreed = how.iter().filter(|(_, how)| **how == Leaving::Agreed);
                agreed.filter_map(|(mac, _)| self.held.get(mac)).for_each(Running::go);
            }
            let waiting = |one: &&Running| match (self.until, how[&one.mac]) {
                (None, how) => how == Leaving::Asking || going && how == Leaving::Agreed,
                // 硬停：问过的等到点；问都问不到的不等，马上去收
                (Some(_), how) => how != Leaving::NotAsked && self.held.contains_key(&one.mac),
            };
            let next = all.iter().find(waiting).filter(|_| self.until.is_none_or(|until| now < until));
            let Some(one) = next else {
                let left = all.into_iter().map(|one| (how[&one.mac], one)).map(|(how, one)| (one, how));
                return left.filter(|(_, how)| !matches!(how, Leaving::NotAsked | Leaving::Agreed)).collect();
            };
            let until = now + glance;
            one.wait(Some(self.until.map_or(until, |over| over.min(until))));
            glance = GLANCE.min(glance * 2);
        }
    }
}

/// [`end`] 收得怎么样
pub(crate) enum Ending {
    /// 一个也不剩
    Over,
    /// 有一个有看得见的窗口，没问过它
    AskAgain,
    /// 剩下的都是不走的，没有动它们
    Left(Left),
    /// 强行结束了还在的有几个
    Stuck(usize),
}

/// 剩下的都收掉：没有看得见的窗口的，说一声，它做完就走。问不到的（停住了的）等一小会儿，强行结束；正在开门的露了面再说一声。
/// 开它的那个还在的先不说：它多半在替那个做事，先没了会耽误人家存盘，有的（Chromium）还会马上再开一个，收不完。
///
/// 没有 `until` 时，说过的不在这里强行结束：弹了框在问用户的一直等，5 秒还没做完的（多半在存盘）、用户点了取消的答出来，由叫停的人定。
/// 有的是硬停：等到点，至少也给 5 秒；有窗口的不再问，它们已经等到了点
pub(crate) fn end(folder: &Path, except: Option<u32>, until: Option<Instant>) -> Ending {
    // 问不到的、强行结束了的，再等这么久
    const AT_ONCE: Duration = Duration::from_secs(2);
    /// 说过了没有，等到什么时候
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Told {
        NotYet,
        Yes,
        Killed,
    }
    let mut told: HashMap<u32, (Told, Instant)> = HashMap::new();
    let mut starting: HashSet<u32> = HashSet::new();
    // 说过的，连接留到收完：断了它就当没停过
    let mut held = HashMap::new();
    loop {
        let all = others(folder, except);
        let kind = |one: &Running| told.get(&one.mac).map(|&(kind, _)| kind);
        let behind: HashSet<u32> = all
            .iter()
            .filter(|one| kind(one).is_none())
            .filter(|one| crate::times::parent(one.mac).is_some_and(|by| all.iter().any(|other| other.mac == by)))
            .map(|one| one.mac)
            .collect();
        if until.is_none() {
            // 说过的怎么样了。这一圈才说的下一圈再问：它可能还没开始做，答的是上一回的
            let doing: Vec<_> = all.iter().filter(|one| kind(one) == Some(Told::Yes)).collect();
            let answers = crate::peer::how_they_leave(&doing);
            let now = Instant::now();
            let mut staying = HashMap::new();
            for (one, how) in doing.iter().zip(answers) {
                match how {
                    Some(how @ (Leaving::Refused | Leaving::Silent)) => _ = staying.insert(one.mac, how),
                    Some(Leaving::Asking | Leaving::Agreed) => {
                        told.insert(one.mac, (Told::Yes, now + SILENT_AFTER + AT_ONCE));
                    }
                    // 刚走了的、半路停住了的都答不上来，停住了的久了才算
                    Some(Leaving::NotAsked) | None if now >= told[&one.mac].1 => {
                        staying.insert(one.mac, Leaving::Silent);
                    }
                    Some(Leaving::NotAsked) | None => {}
                }
            }
            // 等别的都有了着落再说。它们开的还没说过，跟着留下，不用报
            if !staying.is_empty() && staying.len() + behind.len() == all.len() {
                let left = all.into_iter().filter_map(|one| staying.get(&one.mac).map(|&how| (one, how)));
                return Ending::Left(left.collect());
            }
        }
        // 没说过的，和上回还在开门、现在露了面的
        let new: Vec<_> = all
            .iter()
            .filter(|one| !behind.contains(&one.mac))
            .filter(|one| !told.contains_key(&one.mac) || !one.starting && starting.remove(&one.mac))
            .collect();
        let answers = crate::peer::say_farewell(&new, until.is_some());
        let now = Instant::now();
        for (one, answer) in new.iter().zip(answers) {
            let state = match answer {
                Some(false) => return Ending::AskAgain,
                Some(true) => {
                    held.insert(one.mac, one.line());
                    let enough = now + SILENT_AFTER + AT_ONCE;
                    (Told::Yes, until.map_or(enough, |until| until.max(enough)))
                }
                None => (Told::NotYet, now + AT_ONCE),
            };
            told.insert(one.mac, state);
            if one.starting {
                starting.insert(one.mac);
            }
        }
        // 说过的不在这里强行结束，除非是硬停、到了点
        let over = |one: &&Running| {
            told.get(&one.mac).is_some_and(|&(kind, at)| now >= at && (until.is_some() || kind != Told::Yes))
        };
        let late: Vec<_> = all.iter().filter(over).collect();
        let stuck = late.iter().filter(|one| told[&one.mac].0 == Told::Killed).count();
        if stuck > 0 {
            return Ending::Stuck(stuck);
        }
        for one in late {
            one.kill();
            told.insert(one.mac, (Told::Killed, now + AT_ONCE));
        }
        if all.is_empty() {
            return Ending::Over;
        }
        let one = all.iter().find(|one| !behind.contains(&one.mac)).unwrap_or(&all[0]);
        one.wait(Some(now + GLANCE));
    }
}
