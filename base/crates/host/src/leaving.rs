// SPDX-License-Identifier: LGPL-2.1-or-later
//! 结束一个环境里的程序，只有这一套（ADR 0320 第 4 条、0321 第 5 条）：停环境、卸载（`keainie-base --stop`），程序叫 `ExitWindowsEx`
//! 注销、关机、重启（[`crate::reboot::end_session`]）。照真 Windows 结束会话分两步，先问、都答应了再一起走（[`stop`]）：
//! 1. 先请每个有看得见的窗口的程序走（[`Asking::ask`]），问到没有新的、没问过的；
//! 2. 不再让谁进来（[`Gate::begin_ending`]），再看一遍（[`Asking::ask_again`]）：最后那一下进来的也要问；答应以后用户又在里面按过键、点过，
//!    或者又开了窗口的，重新问。没动过的不问第二遍，用户点过「不存」的框不再弹；
//! 3. 都答应了才让它们一起走（[`Asking::go`]），这以前谁都没走，有一个说不走的、叫停的人放手了，就整个作罢；
//! 4. 它们走了再收没有看得见的窗口的（[`Asking::end`]）。
//!
//! 程序在问用户「存不存」的时候一直等；用户说不走的、不理人的不动手，由叫停的那一个定（[`Asking::when_stuck`]）。

use crate::gate::Gate;
use crate::peer::{Asks, Running};
use crate::times::Watch;
use base_nt::session::{Leaving, Reason, Standing};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::Path;
use std::time::{Duration, Instant};

/// 多久不答算不理人，和窗口没响应同一个数
const SILENT_AFTER: Duration = Duration::from_nanos(base_nt::session::HUNG_AFTER * 100);
/// 隔多久看一眼：程序多半几毫秒就答了，头几回看得勤，越等越稀
const FIRST_GLANCE: Duration = Duration::from_millis(5);
const GLANCE: Duration = Duration::from_millis(250);
/// 请过的走掉了这么多个、还有新的来：是走一个再开一个的（看门狗），不跟着它没完没了
const REPLACED: usize = 8;

/// 还留着的程序，和为什么：[`Leaving::Refused`]、[`Leaving::Silent`]，硬停的还可能是 [`Leaving::Asking`]（到点了还没答完）
pub(crate) type Left = Vec<(Running, Leaving)>;

/// 家在 `folder` 的程序，除了 `except`（自己也在里面、叫停的那个）
fn others(folder: &Path, except: Option<u32>) -> Vec<Running> {
    let mut all = crate::peer::running(folder);
    all.retain(|one| Some(one.mac) != except);
    all
}

/// 停一个环境，从头做到尾。答留着的（空的是都停了）；`Err` 是说了结束还结束不掉的有几个，0 是收框时用户说取消。
/// 没有 `until` 时有一个不走就停在那儿；有的是硬停：没响应的、不答应的都不管，到点还在的强行结束。
/// `gate` 是这个环境的门，没有的（还没有人用过）拦不住新来的
pub(crate) fn stop(mut asking: Asking, gate: Option<&Gate>) -> Result<Left, usize> {
    let hard = asking.until.is_some();
    loop {
        let mut left = asking.ask()?;
        if hard || left.is_empty() {
            // 先立记号再看：进来的先露面再看记号（[`crate::reboot::may_stay`]），不是看到它，就是它看到记号
            // leave-states 的 endfeed 在 WM_ENDSESSION 里才开存盘的帮手。平常 --stop 仍放它进来，
            // 只在程序要结束会话、或确实碰上走一个开一个时提前关门。
            if asking.ending || asking.gone >= REPLACED {
                gate.map(Gate::begin_ending);
            }
            // 硬停的不管答不答应，问完自己就走，不多问这一遍：停住了的问一遍要等两秒
            if !hard {
                left = asking.ask_again()?;
            }
        }
        if left.is_empty() {
            left = asking.go()?;
        }
        if !hard && !left.is_empty() {
            gate.inspect(|gate| gate.done_ending());
            return Ok(left);
        }
        // 收的时候刚好又开了一个有窗口的：从头再问
        match asking.end() {
            Ending::Over => return Ok(Vec::new()),
            Ending::Left(left) => return Ok(left),
            Ending::AskAgain => asking.held.clear(),
            Ending::Stuck(left) => return Err(left),
        }
    }
}

/// 剩下的都不理人时怎么办：给它哪几个、把谁除外（问用户的框也是环境里的程序，不能请它走）。答 true 是接着看，它可能已经替用户
/// 结束了哪个；false 是算了。还有人在答话、等着的时候也叫，给它空的：刚才不理人的又理人了，框该收起来
type WhenStuck<'a> = Box<dyn FnMut(&Left, &mut Option<u32>) -> bool + 'a>;

/// 走到哪一步了
#[derive(Clone, Copy, PartialEq, Eq)]
enum Step {
    Ask,
    AskAgain,
    Go,
}

/// 正在请一个环境的程序走。放手（drop）就是作罢：答应了的收到 WM_ENDSESSION(FALSE)，接着用
pub(crate) struct Asking<'a> {
    folder: &'a Path,
    except: Option<u32>,
    until: Option<Instant>,
    reason: Reason,
    ending: bool,
    waiting: &'a dyn Fn(&Running),
    when_stuck: WhenStuck<'a>,
    /// 请过的，请它的那条连接留着：断了它就知道作罢了
    held: HashMap<u32, Running>,
    /// 请过以后自己走掉了几个
    gone: usize,
    /// 问它答不上来的，从什么时候起
    quiet_since: HashMap<u32, Instant>,
}

impl<'a> Asking<'a> {
    pub fn new(folder: &'a Path, except: Option<u32>, until: Option<Instant>) -> Self {
        let (reason, when_stuck): (_, WhenStuck) = (Reason::LogOut, Box::new(|left, _| left.is_empty()));
        Asking {
            folder,
            except,
            until,
            reason,
            ending: false,
            waiting: &|_| (),
            when_stuck,
            held: HashMap::new(),
            gone: 0,
            quiet_since: HashMap::new(),
        }
    }

    /// ADR 0320：给 App 报还在等谁
    pub fn waiting(self, waiting: &'a dyn Fn(&Running)) -> Self {
        Asking { waiting, ..self }
    }

    /// 告诉程序是关机、重启，还是注销（文档「WM_QUERYENDSESSION」的 lParam）；没说的是注销
    pub fn because(self, reason: Reason) -> Self {
        Asking { reason, ending: true, ..self }
    }

    /// 不理人的怎么办；没说的有不理人的就算了
    pub fn when_stuck(self, when_stuck: impl FnMut(&Left, &mut Option<u32>) -> bool + 'a) -> Self {
        Asking { when_stuck: Box::new(when_stuck), ..self }
    }

    /// 都问一遍，问的时候新开的也问，直到没有新的、都答完。空的是都答应了：没有 `until` 的谁都还没走，等 [`Asking::go`]；
    /// 有的问完就走了。没有看得见的窗口的不问，还在，见 [`Asking::end`]。
    ///
    /// 没有 `until` 时在问用户的一直等，不设时限；有不走的，等别的都答完再说。有的等到点为止，留着的由 [`Asking::end`] 收
    pub fn ask(&mut self) -> Result<Left, usize> {
        self.settle(Step::Ask)
    }

    /// 都答应了（或者总有新的来，先立了记号让它们开不出来），谁都还没走：答应以后又动过的再问一遍，直到都没动过。留着的同 [`Asking::ask`]
    pub fn ask_again(&mut self) -> Result<Left, usize> {
        self.settle(Step::AskAgain)
    }

    /// 都答应了，走吧。等到都走了；这时候新开的照样先问。留着的除了不答应的，还有收尾时不理人的：它接着收，收完自己走
    pub fn go(&mut self) -> Result<Left, usize> {
        self.settle(Step::Go)
    }

    fn settle(&mut self, step: Step) -> Result<Left, usize> {
        let mut glance = FIRST_GLANCE;
        loop {
            // 停住了的，问它一回要等上两秒：没答的从开始问算起
            let began = Instant::now();
            let mut all = others(self.folder, self.except);
            let before = self.held.len();
            self.held.retain(|mac, _| all.iter().any(|one| one.mac == *mac));
            self.gone += before - self.held.len();
            // 请过的（可能在等用户答「存不存」）不再请；没有窗口的每回都再问一声，它可能刚开了一扇
            let new: Vec<_> = all.iter().filter(|one| !self.held.contains_key(&one.mac)).collect();
            let answers = crate::peer::ask_to_leave(&new, self.until.is_some(), self.reason);
            let of = |wanted: Option<Asks>| -> HashSet<u32> {
                new.iter().zip(&answers).filter(|(_, answer)| **answer == wanted).map(|(one, _)| one.mac).collect()
            };
            let (asked, opening, silent) = (of(Some(Asks::Yes)), of(Some(Asks::NotYet)), of(None));
            if !asked.is_empty() {
                self.held.extend(all.extract_if(.., |one| asked.contains(&one.mac)).map(|one| (one.mac, one)));
                glance = FIRST_GLANCE;
                // 立了记号就没有新的了，开着的 [`Asking::ask_again`] 接着问
                if step == Step::Ask && self.gone >= REPLACED {
                    return Ok(Vec::new());
                }
                continue;
            }
            let asking: Vec<_> = all.iter().filter(|one| self.held.contains_key(&one.mac)).collect();
            let states: HashMap<u32, Option<Standing>> =
                asking.iter().map(|one| one.mac).zip(crate::peer::how_they_leave(&asking)).collect();
            let said = |mac: &u32| states.get(mac).map(|standing| standing.as_ref().map(|standing| standing.how));
            let now = Instant::now();
            let quiet_since = &mut self.quiet_since;
            let mut unanswered =
                |mac: u32| now.duration_since(*quiet_since.entry(mac).or_insert(began)) >= SILENT_AFTER;
            let mut state = |one: &Running| match said(&one.mac) {
                // 刚走了的、停住了的都答不上来：走了的下一圈就没有它，停住了的久了才算。答没问过的，是说好了去问、还没问到
                Some(None | Some(Leaving::NotAsked)) if unanswered(one.mac) => Leaving::Silent,
                Some(None | Some(Leaving::NotAsked)) => Leaving::Asking,
                Some(Some(state)) => state,
                // 刚开的等它摆出窗口来，不然用户刚点开的一句不问就没了。等多久由它自己说（[`Asks::NotYet`]）
                None if opening.contains(&one.mac) => Leaving::Asking,
                None if !silent.contains(&one.mac) => Leaving::NotAsked,
                // 正在开门的马上就露面。久了还不露面，它也没有要问用户的
                None if one.starting && unanswered(one.mac) => Leaving::NotAsked,
                None if unanswered(one.mac) => Leaving::Silent,
                None => Leaving::Asking,
            };
            let how: HashMap<u32, Leaving> = all.iter().map(|one| (one.mac, state(one))).collect();
            self.quiet_since
                .retain(|mac, _| silent.contains(mac) || matches!(said(mac), Some(None | Some(Leaving::NotAsked))));

            for (mac, how) in &how {
                let Some(one) = self.held.get(mac) else { continue };
                match (step, how) {
                    (Step::AskAgain, Leaving::Moved) => one.ask_again(),
                    // 刚好这一下又动过的，它自己先再问一遍
                    (Step::Go, Leaving::Agreed | Leaving::Moved) => one.go(),
                    _ => {}
                }
            }
            // 停在一个没有窗口可问的孩子上的，要那个先走
            let behind_a_kid = |one: &Running| {
                let standing = states.get(&one.mac).and_then(Option::as_ref);
                standing.is_some_and(|s| s.awaits.iter().any(|kid| how.get(kid) == Some(&Leaving::NotAsked)))
            };
            let waiting = |one: &&Running| match (self.until, how[&one.mac]) {
                (None, Leaving::Asking) => true,
                (None, Leaving::Agreed) => step == Step::Go,
                (None, Leaving::Moved) => step != Step::Ask,
                (None, _) => false,
                // 硬停：问过的等到点；问都问不到的不等，马上去收
                (Some(_), how) => how != Leaving::NotAsked && self.held.contains_key(&one.mac) && !behind_a_kid(one),
            };
            let next = all.iter().find(waiting).filter(|_| self.until.is_none_or(|until| now < until));
            let Some(one) = next else {
                let left = all.into_iter().map(|one| (how[&one.mac], one)).map(|(how, one)| (one, how));
                let goes = |how: &Leaving| matches!(how, Leaving::NotAsked | Leaving::Agreed | Leaving::Moved);
                let left: Left = left.filter(|(_, how)| !goes(how)).collect();
                let stuck = !left.is_empty() && left.iter().all(|(_, how)| *how == Leaving::Silent);
                if self.until.is_none() && stuck && (self.when_stuck)(&left, &mut self.except) {
                    continue;
                }
                // ADR 0321：刚好这时存完的，也先听完用户的答复。没有挡着的程序了，取消仍然算数。
                if left.is_empty()
                    && self.ending
                    && self.except.is_some()
                    && !(self.when_stuck)(&left, &mut self.except)
                {
                    return Err(0);
                }
                return Ok(left);
            };
            (self.waiting)(one);
            if !(self.when_stuck)(&Vec::new(), &mut self.except) {
                return Err(0);
            }
            let until = now + glance;
            one.wait(Some(self.until.map_or(until, |over| over.min(until))));
            glance = GLANCE.min(glance * 2);
        }
    }
    /// 剩下的都收掉：没有看得见的窗口的，说一声，它做完就走。问不到的（停住了的）等一小会儿，强行结束；正在开门的露了面再说一声。
    /// 从来没有过窗口的不用说，连着它开的一起停住、一起结束（[`Stopped`]）；替有窗口的程序做事的、还在替程序送收尾的先等一等，见 [`Families`]。
    ///
    /// 没有 `until` 时，说过的不在这里强行结束：弹了框在问用户的一直等，5 秒还没做完的（多半在存盘）、用户点了取消的答出来，由叫停的人定。
    /// 有的是硬停：等到点，至少也给 5 秒；有窗口的不再问（[`Asking::ask`] 问过），到了点马上走。停在孩子上的，孩子没了再给它 5 秒收尾
    pub fn end(&mut self) -> Ending {
        // 问不到的、强行结束了的，再等这么久
        const AT_ONCE: Duration = Duration::from_secs(2);
        // 停的时候又冒出来、又说过这么多个：是互相看着的，走一个开一个，没完
        const RESTLESS: usize = 20;
        /// 说过了没有，等到什么时候
        #[derive(Clone, Copy, PartialEq, Eq)]
        enum Told {
            NotYet,
            Yes,
            Killed,
        }
        let began = Instant::now();
        let until = self.until;
        // ADR 0320 第四条：从收后台程序起共用五秒，后来的连接不续时，硬停不越过原来的点。
        let send_until = until.map_or(began + SILENT_AFTER, |at| at.min(began + SILENT_AFTER));
        let over = until.map(|until| until.max(began + SILENT_AFTER + AT_ONCE));
        // 问过的、还没走的有窗口的，等到什么时候：再说一声它马上就走
        let mut asked: HashMap<u32, Instant> =
            until.map(|until| self.held.keys().map(|&mac| (mac, until)).collect()).unwrap_or_default();
        let mut told: HashMap<u32, (Told, Instant)> = HashMap::new();
        let mut starting: HashSet<u32> = HashSet::new();
        // 停在孩子上、多给过 5 秒的
        let mut spared: HashSet<u32> = HashSet::new();
        // 说过的，连接留到收完：断了它就当没停过
        let mut held = HashMap::new();
        let mut families = Families::default();
        let (except, me) = (self.except, std::process::id());
        let (mut first, mut came) = (None, 0);
        let mut arriving_until = None;
        let mut glance = FIRST_GLANCE;
        loop {
            let all = others(self.folder, self.except);
            let first = first.get_or_insert_with(|| all.iter().map(|one| one.mac).collect::<HashSet<u32>>());
            let kind = |mac: u32| told.get(&mac).map(|&(kind, _)| kind);
            let kin = families.kin(&all, Instant::now() < send_until);
            // 说过的怎么样了；一家子的，谁在等谁
            let doing: Vec<_> = all
                .iter()
                .filter(|one| kind(one.mac) == Some(Told::Yes) || kind(one.mac).is_none() && kin.contains(&one.mac))
                .collect();
            let standings: HashMap<u32, Standing> = (doing.iter().map(|one| one.mac))
                .zip(crate::peer::how_they_leave(&doing))
                .filter_map(|(mac, standing)| Some((mac, standing?)))
                .collect();
            let now = Instant::now();
            // 带秒数的，到点以前总要都说过，也给够 5 秒
            let hurry = over.is_some_and(|over| now + SILENT_AFTER >= over);
            let said = |mac: u32| kind(mac) == Some(Told::Yes) || asked.contains_key(&mac);
            // 停的时候碰都不碰的：有窗口的另外说，叫停的自己
            let present = crate::shared::Present::at(self.folder);
            let apart = |mac: u32| mac == me || Some(mac) == except || present.windowed(mac);
            let behind = families.behind(&all, &standings, said, hurry, &apart);
            let behind: HashSet<u32> =
                behind.into_iter().filter(|mac| kind(*mac).is_none() && !asked.contains_key(mac)).collect();
            if until.is_none() {
                let mut staying = HashMap::new();
                for one in &all {
                    if !matches!(told.get(&one.mac), Some((Told::Yes, _))) {
                        continue;
                    }
                    match standings.get(&one.mac).map(|standing| standing.how) {
                        Some(how @ (Leaving::Refused | Leaving::Silent)) => _ = staying.insert(one.mac, how),
                        Some(Leaving::Asking | Leaving::Agreed | Leaving::Moved) => {
                            told.insert(one.mac, (Told::Yes, now + SILENT_AFTER + AT_ONCE));
                        }
                        // 刚走了的、半路停住了的都答不上来，停住了的久了才算
                        Some(Leaving::NotAsked) | None if now >= told[&one.mac].1 => {
                            staying.insert(one.mac, Leaving::Silent);
                        }
                        Some(Leaving::NotAsked) | None => {}
                    }
                }
                families.spare(&mut staying, &all, &behind, now);
                // 等别的都有了着落再说。还没轮到说的跟着留下，不用报
                let settled = |one: &Running| staying.contains_key(&one.mac) || behind.contains(&one.mac);
                if !staying.is_empty() && all.iter().all(settled) {
                    let left = all.into_iter().filter_map(|one| staying.get(&one.mac).map(|&how| (one, how)));
                    let left: Left = left.collect();
                    // ADR 0321：保留叫停的连接和一家子的状态，框还在时接着看。答了取消的绝不当成不理人。
                    if left.iter().all(|(_, how)| *how == Leaving::Silent) && (self.when_stuck)(&left, &mut self.except)
                    {
                        continue;
                    }
                    return Ending::Left(left);
                }
            }
            if !(self.when_stuck)(&Vec::new(), &mut self.except) {
                return Ending::Stuck(0);
            }
            // 谁停在还在的哪几个上
            let here = |mac: &u32| all.iter().any(|one| one.mac == *mac);
            let awaits = |mac: u32| standings.get(&mac).is_some_and(|standing| standing.awaits.iter().any(here));
            for (&mac, at) in &mut asked {
                if now >= *at && awaits(mac) && spared.insert(mac) {
                    *at = over.unwrap_or(now) + SILENT_AFTER;
                }
            }
            // 在数新来的以前就挑出来：等它送完时不能每圈都把同一个程序算作新来的。
            let sending = families.sending(&standings, now, send_until);
            // 没说过的，和上回还在开门、现在露了面的
            let new: Vec<_> = all
                .iter()
                .filter(|one| !sending.contains(&one.mac))
                .filter(|one| !behind.contains(&one.mac) && asked.get(&one.mac).is_none_or(|&at| now >= at))
                .filter(|one| !told.contains_key(&one.mac) || !one.starting && starting.remove(&one.mac))
                .collect();
            came += new.iter().filter(|one| !first.contains(&one.mac) && !told.contains_key(&one.mac)).count();
            if came > RESTLESS && until.is_none() {
                let new: HashSet<u32> = new.iter().map(|one| one.mac).collect();
                let left = all.into_iter().filter(|one| new.contains(&one.mac)).map(|one| (one, Leaving::Silent));
                return Ending::Left(left.collect());
            }
            if !new.is_empty() {
                glance = FIRST_GLANCE;
            }
            let (new, helpers): (Vec<_>, Vec<_>) = new.into_iter().partition(|one| one.starting || one.windowed());
            if !helpers.is_empty() {
                let stopped = Stopped::new(&helpers, apart);
                // 刚好开出窗口来的，下一圈再说
                if !stopped.all.iter().any(|&mac| apart(mac)) {
                    stopped.kill();
                    told.extend(helpers.iter().map(|one| (one.mac, (Told::Killed, Instant::now() + AT_ONCE))));
                }
            }
            let answers = crate::peer::say_farewell(&new, until.is_some(), self.reason);
            let now = Instant::now();
            for (one, answer) in new.iter().zip(answers) {
                let state = match answer {
                    Some(false) => return Ending::AskAgain,
                    Some(true) => {
                        held.insert(one.mac, one.line());
                        let enough = now + SILENT_AFTER;
                        (Told::Yes, over.map_or(enough + AT_ONCE, |over| over.max(enough)))
                    }
                    None => (Told::NotYet, now + AT_ONCE),
                };
                asked.remove(&one.mac);
                told.insert(one.mac, if came > RESTLESS { (Told::NotYet, now) } else { state });
                if one.starting {
                    starting.insert(one.mac);
                }
            }
            // 说过的不在这里强行结束，除非是硬停、到了点。那时候还没轮到说的也收
            let mut late: Vec<_> = all
                .iter()
                .filter(|one| match told.get(&one.mac) {
                    Some(&(kind, at)) => now >= at && (until.is_some() || kind != Told::Yes),
                    None => behind.contains(&one.mac) && over.is_some_and(|over| now >= over),
                })
                .collect();
            let stuck = late.iter().filter(|one| matches!(told.get(&one.mac), Some((Told::Killed, _)))).count();
            if stuck > 0 {
                return Ending::Stuck(stuck);
            }
            late.retain(|one| {
                let spare =
                    matches!(told.get(&one.mac), Some((Told::Yes, _))) && awaits(one.mac) && spared.insert(one.mac);
                let state = if spare { (Told::Yes, now + SILENT_AFTER) } else { (Told::Killed, now + AT_ONCE) };
                told.insert(one.mac, state);
                !spare
            });
            if !late.is_empty() {
                // 没到点的不碰，刚冒出来的一起收
                let later = |mac: u32| all.iter().any(|one| one.mac == mac) && !late.iter().any(|one| one.mac == mac);
                Stopped::new(&late, |mac| later(mac) || apart(mac)).kill();
            }
            if all.is_empty() {
                // ADR 0399：先开了孩子，自己先走了。名单里没有可问的号，仍可能正在交接。
                // 不对猜来的号动手。和收不到答复一样限时，开不出表、到点还没露面都不能报停完。
                match crate::shared::arrival::busy(self.folder, self.except) {
                    Ok(false) => return Ending::Over,
                    Err(_) => return Ending::Stuck(1),
                    Ok(true) => {}
                }
                let now = Instant::now();
                let end = *arriving_until.get_or_insert_with(|| until.map_or(now + AT_ONCE, |t| t.min(now + AT_ONCE)));
                if now >= end {
                    return Ending::Stuck(1);
                }
                std::thread::sleep(FIRST_GLANCE.min(end - now));
                continue;
            }
            arriving_until = None;
            let one = all.iter().find(|one| !behind.contains(&one.mac)).unwrap_or(&all[0]);
            (self.waiting)(one);
            let next = now + if families.watching() { WATCHING } else { glance };
            one.wait(Some(if sending.is_empty() { next } else { next.min(send_until) }));
            glance = GLANCE.min(glance * 2);
        }
    }
}

/// [`Asking::end`] 收得怎么样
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

/// 一家子的先后。开它的那个还在的先不说：它多半在替那个做事，先没了会耽误人家存盘，有的（Chromium）还会马上再开一个，收不完。
///
/// 可是开它的那个也可能正等着它结束（启动画面关了、等主程序退了再收拾的起动器），两边互相等。所以一家子看着，领头的说过、
/// 从它到最远的帮手都闲着（[`Watch`]），才接着说它这时候开着的那几个：停在它们身上的看满 1 秒，看不出来的 2 秒。以后再开的不说。
///
/// 从来没有过窗口的（帮手）没有自己收尾的，看出来闲着就整串一起停住、再看一眼、一起结束（[`Stopped`]）。领头的走了也还记着谁是替它做事的。
/// 从一开始就独自跑、没有窗口的命令行程序只看底座还在不在替它送收尾（[`Families::sending`]）
#[derive(Default)]
struct Families {
    /// 谁开的它。开它的走了也记着
    parents: HashMap<u32, u32>,
    /// 从来没有过窗口的，走了也记着
    helpers: HashSet<u32>,
    /// ADR 0356：这回叫停之前领头的就走了，也认得出它开窗前后接过活的帮手。
    marked: HashSet<u32>,
    /// 领头的说过了，从什么时候起看着这一家子：有这几个
    watches: HashMap<Head, (Vec<u32>, Watch)>,
    /// 轮到领头的开的了：说的是哪几个
    batches: HashMap<u32, Vec<u32>>,
    /// 下面的还没走完，领头的等到了什么时候
    waited: HashMap<u32, Instant>,
    /// 领头的走了、下面的还在，从什么时候起
    alone: HashMap<Head, Instant>,
}

/// 找不到原来领头的，用还在的最上层帮手分组。它自己也要算在帮手里，不能当成有窗口的。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Head {
    Window(u32),
    Helper(u32),
}

impl Head {
    fn here(self, all: &[Running]) -> Option<u32> {
        match self {
            Self::Window(mac) if all.iter().any(|one| one.mac == mac) => Some(mac),
            _ => None,
        }
    }
}

/// 看着一家子闲不闲的时候，隔这么久看一眼
const WATCHING: Duration = Duration::from_millis(50);

impl Families {
    /// 记下谁开的谁，答有孩子的、有人开的和替开过窗口的程序接过活的。还来得及等发送收尾时，独自跑的也问。
    fn kin(&mut self, all: &[Running], check_sends: bool) -> HashSet<u32> {
        let here = |mac: &u32| all.iter().any(|one| one.mac == *mac);
        self.parents.extend(all.iter().filter_map(|one| Some((one.mac, crate::times::parent(one.mac).filter(here)?))));
        self.marked = all.iter().filter(|one| one.helps_window()).map(|one| one.mac).collect();
        let alone = all.iter().filter(|one| check_sends && !one.starting && !one.windowed());
        self.parents
            .iter()
            .flat_map(|(&kid, &parent)| [kid, parent])
            .chain(self.marked.iter().copied())
            .chain(alone.map(|one| one.mac))
            .collect()
    }

    /// Net/exit_sending_*：独自跑的只等已关的发送端。照 ADR 0320 整串一起收，单留下面的会被上面的一起带走，
    /// 单留上面的又会让批处理接着走。窗口的帮手已由 behind 按 works 看，仍走原来的存盘规矩。
    fn sending(&self, standings: &HashMap<u32, Standing>, now: Instant, until: Instant) -> HashSet<u32> {
        if now >= until {
            return HashSet::new();
        }
        let root = |mac: u32| {
            std::iter::successors(self.parents.get(&mac), |parent| self.parents.get(parent))
                .take(self.parents.len())
                .last()
                .copied()
                .unwrap_or(mac)
        };
        let busy: HashSet<_> = standings
            .iter()
            .filter(|(mac, state)| state.draining && self.helpers.contains(mac) && self.head(**mac).is_none())
            .map(|(&mac, _)| root(mac))
            .collect();
        if busy.is_empty() {
            return busy;
        }
        self.helpers.iter().filter(|mac| busy.contains(&root(**mac))).copied().collect()
    }

    /// 先照这回看见过的亲子关系找。往上找不到开过窗口的，才靠帮手自己的记号。
    fn head(&self, mac: u32) -> Option<Head> {
        let above = std::iter::successors(self.parents.get(&mac), |parent| self.parents.get(parent));
        let mut marked = self.marked.get(&mac);
        for parent in above.take(self.parents.len()) {
            if !self.helpers.contains(parent) {
                return Some(Head::Window(*parent));
            }
            marked = self.marked.get(parent).or(marked);
        }
        marked.filter(|_| self.helpers.contains(&mac)).copied().map(Head::Helper)
    }

    /// 一家子：`head`（还在的话）和下面没有过窗口的。问系统谁开了谁，正在开门、还没露面的也在里面
    fn family(&self, head: Option<u32>, kids: &[u32], apart: &impl Fn(u32) -> bool) -> Vec<u32> {
        let helpers = kids.iter().copied().filter(|kid| self.helpers.contains(kid));
        let mut family: Vec<u32> = head.into_iter().chain(helpers).collect();
        let below: Vec<u32> = family.iter().flat_map(|&mac| crate::times::below(mac, apart)).collect();
        family.extend(below);
        family.sort_unstable();
        family.dedup();
        family
    }

    /// 还不能说的。帮手都在里面：闲着的在这里就收了。`told` 答说过没有，`hurry` 是快到点了，要自己收尾的不能再等，`apart` 见 [`Stopped::new`]
    fn behind(
        &mut self,
        all: &[Running],
        standings: &HashMap<u32, Standing>,
        told: impl Fn(u32) -> bool,
        hurry: bool,
        apart: &impl Fn(u32) -> bool,
    ) -> HashSet<u32> {
        for one in all {
            let _ = if one.windowed() { self.helpers.remove(&one.mac) } else { self.helpers.insert(one.mac) };
        }
        let mut families: HashMap<Head, Vec<u32>> = HashMap::new();
        for one in all {
            if let Some(head) = self.head(one.mac) {
                families.entry(head).or_default().push(one.mac);
            }
        }
        self.watches.retain(|head, _| families.contains_key(head));
        let mut behind = HashSet::new();
        for (head, kids) in families {
            let here = head.here(all);
            let (told, mut turn) = (here.is_some_and(&told), false);
            // 领头的还在的只收一回，以后再开的不收
            if here.is_none_or(|mac| told && !self.batches.contains_key(&mac)) {
                let family = self.family(here, &kids, apart);
                let (was, watch) = self.watches.entry(head).or_insert_with(|| (Vec::new(), Watch::new()));
                if watch.look(&family) || *was != family {
                    (*was, *watch) = (family.clone(), Watch::new());
                }
                let awaited = |one: &Standing| kids.iter().any(|kid| one.awaits.contains(kid));
                let stopped = here.is_none() || family.iter().filter_map(|mac| standings.get(mac)).any(awaited);
                if watch.proves(if stopped { Watch::LONG } else { Watch::LONG * 2 }) {
                    // 答不上来的（正在开门）、手上有事的，不算闲着
                    let idle = |mac: &u32| standings.get(mac).is_some_and(|standing| !standing.works);
                    let helpers: Vec<_> =
                        all.iter().filter(|one| Some(one.mac) != here && family.contains(&one.mac)).collect();
                    turn = family.iter().all(idle) && Stopped::idle(&helpers, &family, watch, apart);
                    *watch = Watch::new();
                }
            }
            if turn {
                self.watches.remove(&head);
                self.alone.remove(&head);
                if let Some(mac) = here {
                    self.waited.insert(mac, Instant::now());
                    self.batches.insert(mac, kids.clone());
                }
            }
            let goes = |kid: &u32| !self.helpers.contains(kid) && (turn || here.is_none() || told && hurry);
            behind.extend(kids.iter().copied().filter(|kid| !goes(kid)));
        }
        behind
    }

    /// 刚说了它下面的、下面的刚走的，从走完起再给领头的 5 秒，这时候不算不理人。领头的走了、下面的过了 5 秒还没闲下来的，不理人的是它们
    fn spare(&mut self, staying: &mut HashMap<u32, Leaving>, all: &[Running], behind: &HashSet<u32>, now: Instant) {
        let here = |mac: &u32| all.iter().any(|one| one.mac == *mac);
        let going = |kid: &u32| here(kid) && !behind.contains(kid) && !staying.contains_key(kid);
        for (&head, batch) in &self.batches {
            if batch.iter().any(going) {
                self.waited.insert(head, now);
            }
        }
        let spared = |mac: &u32| self.waited.get(mac).is_some_and(|&at| now - at < SILENT_AFTER);
        staying.retain(|mac, how| *how == Leaving::Refused || !spared(mac));
        for (&head, (kids, _)) in self.watches.iter().filter(|(head, _)| head.here(all).is_none()) {
            if now - *self.alone.entry(head).or_insert(now) >= SILENT_AFTER {
                staying.extend(kids.iter().filter(|kid| behind.contains(kid)).map(|&kid| (kid, Leaving::Silent)));
            }
        }
    }

    fn watching(&self) -> bool {
        !self.watches.is_empty()
    }
}

/// 停住了的一串。放手（drop）就都放开，接着跑，像没停过
///
/// 要收的一起停住（SIGSTOP）、一起结束，谁也不比它开的活得久：一个个收，里面的一没，`cmd` 就当那一步做完了，接着跑批处理的下一行
/// （把原件删了、把半截的盖过去），互相看着的又开一个新的。停住了的看不到里面的没了，也开不出新的来
struct Stopped {
    all: Vec<u32>,
    /// 都真停住了
    still: bool,
    /// 停住以前的信号：停到一半给 Ctrl-C 打断的话，它们就一直停在那儿了
    mask: libc::sigset_t,
}

impl Stopped {
    /// 停住 `these` 和它们开的，一层层往里：停住了一个再问系统它开着谁，刚冒出来、还没露面的也在里面。`apart` 认得的不碰
    fn new(these: &[&Running], apart: impl Fn(u32) -> bool) -> Stopped {
        /// 平常几十微秒，正写着一大块的几毫秒
        const WITHIN: Duration = Duration::from_secs(1);
        // 安全：两个信号集都是自己的内存，全是整数
        let mask = unsafe {
            let (mut most, mut was) = (std::mem::zeroed(), std::mem::zeroed());
            libc::sigfillset(&mut most);
            libc::pthread_sigmask(libc::SIG_BLOCK, &most, &mut was);
            was
        };
        let mut stopped = Stopped { all: Vec::new(), still: true, mask };
        let mut next: VecDeque<u32> = these.iter().filter(|one| one.is_there()).map(|one| one.mac).collect();
        let since = Instant::now();
        while let Some(mac) = next.pop_front() {
            if stopped.all.contains(&mac) {
                continue;
            }
            stopped.all.push(mac);
            loop {
                // 叫一回不一定听得到：Rosetta 的进程刚开起来的那一下会丢掉它（几百到几千回里一回），再叫就停。
                // 安全：只是发信号；刚看过，进程号还是它。它开的进程号也不会给了别人：开它的停住了，没人替它收尾
                unsafe { libc::kill(mac as libc::pid_t, libc::SIGSTOP) };
                if crate::times::stopped(mac) {
                    break;
                }
                if since.elapsed() >= WITHIN {
                    stopped.still = false;
                    break;
                }
                std::thread::sleep(Duration::from_micros(50));
            }
            next.extend(crate::times::children(mac).into_iter().filter(|&kid| !apart(kid)));
        }
        stopped
    }

    /// 一家子（`family`）看出来都闲着：把帮手（`helpers`）一起停住，再看一眼。多了谁、开出窗口来了、又写了文件的，放开它们，当没看出来。
    /// 答收了没有
    fn idle(helpers: &[&Running], family: &[u32], watch: &mut Watch, apart: &impl Fn(u32) -> bool) -> bool {
        let new = std::cell::Cell::new(false);
        let known = |mac: u32| family.contains(&mac);
        let stopped = Stopped::new(helpers, |mac| {
            let apart = apart(mac);
            new.set(new.get() || !apart && !known(mac));
            apart
        });
        let same = stopped.all.len() == helpers.len() && !new.get() && !stopped.all.iter().any(|&mac| apart(mac));
        let idle = stopped.still && same && !watch.look(family);
        if idle {
            stopped.kill();
        }
        idle
    }

    fn kill(mut self) {
        for mac in self.all.drain(..) {
            // 安全：只是发信号；停住了的，进程号还是它
            unsafe { libc::kill(mac as libc::pid_t, libc::SIGKILL) };
        }
    }
}

impl Drop for Stopped {
    fn drop(&mut self) {
        // 安全：只是发信号；停住了的，进程号还是它。信号集是停住以前的那个
        unsafe {
            self.all.iter().for_each(|&mac| _ = libc::kill(mac as libc::pid_t, libc::SIGCONT));
            libc::pthread_sigmask(libc::SIG_SETMASK, &self.mask, std::ptr::null_mut());
        }
    }
}

/// 文档「ExitWindowsEx」的 EWX_FORCE 不问程序。和硬停到点一样，整家一起收，免得帮手只写了半份就接着跑下一步。
pub(crate) fn force(folder: &Path) -> Result<Left, usize> {
    let all = others(folder, None);
    end_only(&all.iter().collect::<Vec<_>>());
    let until = Instant::now() + Duration::from_secs(2);
    for one in all {
        one.wait(Some(until));
    }
    match others(folder, None).len() {
        0 if matches!(crate::shared::arrival::busy(folder, None), Ok(false)) => Ok(Vec::new()),
        n => Err(n.max(1)),
    }
}

/// ADR 0321：只收认过的进程。跟着 Mac 这边的亲子关系找下去，会把在环境外问大家的自己也停住。
pub(crate) fn end_only(these: &[&Running]) {
    Stopped::new(these, |_| true).kill();
}

/// 强行结束这几个和它们开的
#[cfg(test)]
pub(crate) fn end_together(these: &[&Running]) {
    Stopped::new(these, |_| false).kill();
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::{Child, Command};

    /// Net/exit_sending_big_closed 和 ADR 0320：独立命令行也要问，发送收尾以外的忙照旧不等。
    #[test]
    fn stop_checks_a_lone_sender() -> std::io::Result<()> {
        use crate::shared::{table_in, Shared};
        let me = std::process::id();
        let folder = std::env::temp_dir().join(format!("keainie-stop-send-{me}"));
        std::fs::create_dir_all(&folder)?;
        let shared = Shared::open(&table_in(&folder))?;
        shared.here_as(me);
        let all = [Running::from_table(&folder, me)];
        let mut families = Families::default();
        assert!(families.kin(&all, true).contains(&me));
        let now = Instant::now();
        let until = now + SILENT_AFTER;
        let busy = Standing { how: Leaving::NotAsked, works: true, draining: true, awaits: Default::default() };
        let mut standings = HashMap::from([(me, busy)]);
        assert!(families.behind(&all, &standings, |_| false, false, &|_| false).is_empty());
        assert_eq!(families.sending(&standings, now, until), HashSet::from([me]));
        standings.entry(me).and_modify(|s| s.draining = false);
        assert!(families.sending(&standings, now, until).is_empty());
        assert!(!families.kin(&all, false).contains(&me));
        std::fs::remove_dir_all(folder)
    }

    /// ADR 0320：孙进程在送，父子和旁边的兄弟一起等到点。另一个命令行和窗口的帮手不归这里管。
    #[test]
    fn stop_limits_the_wait_for_a_sender_and_its_family() {
        let families = Families {
            parents: HashMap::from([(20, 10), (30, 20), (40, 10), (60, 50)]),
            helpers: HashSet::from([10, 20, 30, 40, 60, 70, 80]),
            marked: HashSet::from([80]),
            ..Default::default()
        };
        let busy = Standing { how: Leaving::NotAsked, works: true, draining: true, awaits: Default::default() };
        let standings = HashMap::from([(30, busy.clone()), (60, busy.clone()), (80, busy)]);
        let now = Instant::now();
        let family = HashSet::from([10, 20, 30, 40]);
        for until in [now + Duration::from_secs(5), now + Duration::from_secs(1)] {
            assert_eq!(families.sending(&standings, until - Duration::from_millis(1), until), family);
            assert!(families.sending(&standings, until, until).is_empty());
        }
        assert!(families.sending(&standings, now, now).is_empty());
    }

    /// ADR 0320 第四条：开过窗口的已经走了，帮手还在写。叫停的人换了也要等，满五秒只报不理人。
    #[test]
    fn stopping_again_waits_for_a_busy_helper() -> std::io::Result<()> {
        busy_helper(false)?;
        busy_helper(true)
    }

    fn busy_helper(late: bool) -> std::io::Result<()> {
        use crate::shared::{table_in, Shared};
        let me = std::process::id();
        let folder = std::env::temp_dir().join(format!("keainie-stop-again-{me}-{late}"));
        std::fs::create_dir_all(&folder)?;
        let path = table_in(&folder);
        let parent = Shared::open(&path)?;
        let child = Shared::open(&path)?;
        parent.here_as(10);
        if !late {
            parent.windowed_as(10);
        }
        parent.before_child(10);
        child.inherit_work(me, 10);
        child.here_as(me);
        if late {
            parent.windowed_as(10);
        }
        drop(parent);
        let busy = Standing { how: Leaving::NotAsked, works: true, draining: false, awaits: Default::default() };
        let standings = HashMap::from([(me, busy)]);
        for _ in 0..2 {
            let all = [Running::from_table(&folder, me)];
            let mut families = Families::default();
            assert!(families.kin(&all, false).contains(&me), "要问它还在不在写");
            let behind = families.behind(&all, &standings, |_| false, false, &|_| false);
            assert_eq!(behind, HashSet::from([me]));
            let (mut left, now) = (HashMap::new(), Instant::now());
            families.spare(&mut left, &all, &behind, now);
            assert!(left.is_empty());
            families.spare(&mut left, &all, &behind, now + SILENT_AFTER);
            assert_eq!(left.get(&me), Some(&Leaving::Silent));
        }
        // 这时自己也开过窗口了，不能再当作没有窗口的帮手。
        child.windowed_as(me);
        let all = [Running::from_table(&folder, me)];
        let mut families = Families::default();
        families.kin(&all, false);
        assert!(families.behind(&all, &standings, |_| false, false, &|_| false).is_empty());
        std::fs::remove_dir_all(folder)
    }

    /// ADR 0320 第四条：一串帮手要一起看，能认出原来的窗口就仍跟着它。旁边独自跑的命令行不算。
    #[test]
    fn helpers_stay_together_after_losing_the_window() {
        let mut families = Families {
            parents: HashMap::from([(30, 20), (40, 30), (60, 50)]),
            helpers: HashSet::from([20, 30, 40, 50, 60, 70]),
            marked: HashSet::from([20, 30, 40, 70]),
            ..Default::default()
        };
        for mac in [20, 30, 40] {
            assert_eq!(families.head(mac), Some(Head::Helper(20)));
        }
        assert_eq!(families.head(70), Some(Head::Helper(70)));
        assert_eq!(families.head(50), None);
        assert_eq!(families.head(60), None);
        families.parents.insert(20, 10);
        assert_eq!(families.head(40), Some(Head::Window(10)));
        families.helpers.remove(&30);
        assert_eq!(families.head(40), Some(Head::Window(30)));
        assert_eq!(families.head(30), Some(Head::Window(10)));
    }

    /// 跑 `script`，当它是家在自己的文件夹里、没有过窗口的底座进程。`$OUT` 是写东西的文件
    fn run(name: &str, script: &str) -> (std::path::PathBuf, Child, crate::shared::Shared) {
        let folder = std::env::temp_dir().join(format!("keainie-stopped-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let child = Command::new("/bin/sh").args(["-c", script]).env("OUT", folder.join("out")).spawn().unwrap();
        let table = crate::shared::Shared::open(&crate::shared::table_in(&folder)).unwrap();
        table.here_as(child.id());
        (folder, child, table)
    }
    #[track_caller]
    fn soon(done: impl Fn() -> bool) {
        let until = Instant::now() + Duration::from_secs(20);
        while !done() {
            assert!(Instant::now() < until, "等了 20 秒");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// 里面的和外面的一起没：外面的不会看到里面的没了、接着做下一步。单收里面的，下一步就做了
    #[test]
    fn the_next_step_is_not_taken() {
        for together in [true, false] {
            let (folder, mut child, _table) = run("next", "/bin/sleep 60; echo second > $OUT");
            soon(|| !crate::times::children(child.id()).is_empty());
            if together {
                let all = crate::peer::running(&folder);
                let stopped = Stopped::new(&all.iter().collect::<Vec<_>>(), |_| false);
                assert!(stopped.still && stopped.all.len() == 2 && stopped.all[0] == child.id());
                stopped.kill();
            } else {
                // 安全：只是发信号，是刚开的那个
                unsafe { libc::kill(crate::times::children(child.id())[0] as i32, libc::SIGKILL) };
            }
            child.wait().unwrap();
            assert_eq!(folder.join("out").exists(), !together);
            std::fs::remove_dir_all(&folder).unwrap();
        }
    }

    /// 放开的接着跑，像没停过
    #[test]
    fn who_is_let_go_goes_on() {
        let (folder, mut child, _table) = run("go", "while :; do echo x >> $OUT; /bin/sleep 0.01; done");
        let written = || std::fs::metadata(folder.join("out")).map_or(0, |data| data.len());
        soon(|| written() > 0);
        let all = crate::peer::running(&folder);
        let stopped = Stopped::new(&all.iter().collect::<Vec<_>>(), |_| false);
        let was = written();
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(written(), was, "停住了");
        drop(stopped);
        soon(|| written() > was);
        child.kill().unwrap();
        child.wait().unwrap();
        std::fs::remove_dir_all(&folder).unwrap();
    }

    /// 停住以后看到多了谁、开出窗口来了、又写了文件的，放开，当没看出来；都对的才收
    #[test]
    fn only_the_idle_are_ended() {
        let (folder, mut child, table) = run("idle", "/bin/sleep 60; echo second > $OUT");
        soon(|| !crate::times::children(child.id()).is_empty());
        let (all, me) = (crate::peer::running(&folder), child.id());
        let (one, both) = (vec![me], vec![me, crate::times::children(me)[0]]);
        let ends = |family: &[u32], windowed: u32| {
            Stopped::idle(&[&all[0]], family, &mut Watch::new(), &|mac| mac == windowed)
        };
        assert!(!ends(&one, 0), "它开着一个，没人认得");
        assert!(!ends(&both, 0), "它开着的不在要收的里面");
        assert!(!ends(&one, me), "它开出窗口来了");
        assert!(child.try_wait().unwrap().is_none() && !all[0].windowed());
        table.windowed_as(me);
        assert!(all[0].windowed());
        // 它开的是有窗口的，不碰
        assert!(ends(&one, both[1]));
        assert!(!child.wait().unwrap().success());
        // 安全：只是发信号，是它开的那个
        unsafe { libc::kill(both[1] as i32, libc::SIGKILL) };
        assert!(!folder.join("out").exists());
        drop(table);
        std::fs::remove_dir_all(&folder).unwrap();
        let (folder, mut child, _table) = run("idle", "x=$(printf '%40000s'); while :; do echo \"$x\" >> $OUT; done");
        soon(|| folder.join("out").exists());
        let all = crate::peer::running(&folder);
        let mut watch = Watch::new();
        watch.look(&[child.id()]);
        std::thread::sleep(Duration::from_millis(50));
        assert!(!Stopped::idle(&[&all[0]], &[child.id()], &mut watch, &|_| false), "又写了文件");
        child.kill().unwrap();
        child.wait().unwrap();
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
