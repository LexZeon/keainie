// SPDX-License-Identifier: LGPL-2.1-or-later
//! 停一个环境（ADR 0320 第 4 条）：照真 Windows 结束会话分两步。先请每个有看得见的窗口的程序走（[`Asking::ask`]），问到没有新的、
//! 没问过的；都答应了才让它们一起走（[`Asking::go`]），这以前谁都没走，有一个说不走的、叫停的人放手了，就整个作罢。
//! 它们走了再收没有看得见的窗口的（[`Asking::end`]）。
//! 程序在问用户「存不存」的时候一直等；用户说不走的、不理人的不动手，告诉叫停的人是谁，由他定。

use crate::peer::Running;
use crate::times::Watch;
use base_nt::session::{Leaving, Standing};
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
/// 没有 `until` 时有一个不走就停在那儿；有的是硬停：没响应的、不答应的都不管，到点还在的强行结束。
/// 等着的时候隔一会儿跟 `waiting` 说一声在等谁：没有 `until` 的，用户对着「存不存」的框想多久就等多久
pub(crate) fn stop(
    folder: &Path,
    except: Option<u32>,
    until: Option<Instant>,
    waiting: &dyn Fn(&Running),
) -> Result<Left, usize> {
    loop {
        let mut asking = Asking { waiting, ..Asking::new(folder, except, until) };
        let mut left = asking.ask();
        if left.is_empty() {
            left = asking.go();
        }
        if until.is_none() && !left.is_empty() {
            return Ok(left);
        }
        // 收的时候刚好又开了一个有窗口的：从头再问
        match asking.end() {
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
    /// 在等谁，见 [`stop`]
    waiting: &'a dyn Fn(&Running),
}

impl<'a> Asking<'a> {
    pub fn new(folder: &'a Path, except: Option<u32>, until: Option<Instant>) -> Self {
        Asking { folder, except, until, held: HashMap::new(), quiet_since: HashMap::new(), waiting: &|_| () }
    }

    /// 都问一遍，问的时候新开的也问，直到没有新的、都答完。空的是都答应了：没有 `until` 的谁都还没走，等 [`Asking::go`]；
    /// 有的问完就走了。没有看得见的窗口的不问，还在，见 [`Asking::end`]。
    ///
    /// 没有 `until` 时在问用户的一直等，不设时限；有不走的，等别的都答完再说。有的等到点为止，留着的由 [`Asking::end`] 收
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
                None if !silent.contains(&one.mac) => Leaving::NotAsked,
                // 正在开门的马上就露面。久了还不露面，它也没有要问用户的
                None if one.starting && unanswered(one.mac) => Leaving::NotAsked,
                None if unanswered(one.mac) => Leaving::Silent,
                None => Leaving::Asking,
            };
            let how: HashMap<u32, Leaving> = all.iter().map(|one| (one.mac, state(one))).collect();
            self.quiet_since
                .retain(|mac, _| silent.contains(mac) || matches!(said(mac), Some(None | Some(Leaving::NotAsked))));
            if going {
                let agreed = how.iter().filter(|(_, how)| **how == Leaving::Agreed);
                agreed.filter_map(|(mac, _)| self.held.get(mac)).for_each(Running::go);
            }
            // 停在一个没有窗口可问的孩子上的，要那个先走
            let behind_a_kid = |one: &Running| {
                let standing = states.get(&one.mac).and_then(Option::as_ref);
                standing.is_some_and(|s| s.awaits.iter().any(|kid| how.get(kid) == Some(&Leaving::NotAsked)))
            };
            let waiting = |one: &&Running| match (self.until, how[&one.mac]) {
                (None, how) => how == Leaving::Asking || going && how == Leaving::Agreed,
                // 硬停：问过的等到点；问都问不到的不等，马上去收
                (Some(_), how) => how != Leaving::NotAsked && self.held.contains_key(&one.mac) && !behind_a_kid(one),
            };
            let next = all.iter().find(waiting).filter(|_| self.until.is_none_or(|until| now < until));
            let Some(one) = next else {
                let left = all.into_iter().map(|one| (how[&one.mac], one)).map(|(how, one)| (one, how));
                return left.filter(|(_, how)| !matches!(how, Leaving::NotAsked | Leaving::Agreed)).collect();
            };
            (self.waiting)(one);
            let until = now + glance;
            one.wait(Some(self.until.map_or(until, |over| over.min(until))));
            glance = GLANCE.min(glance * 2);
        }
    }

    /// 剩下的都收掉：没有看得见的窗口的，说一声，它做完就走。问不到的（停住了的）等一小会儿，强行结束；正在开门的露了面再说一声。
    /// 一家子的从上往下说，见 [`Families`]。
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
        let (mut first, mut came) = (None, 0);
        let mut glance = FIRST_GLANCE;
        loop {
            let all = others(self.folder, self.except);
            let first = first.get_or_insert_with(|| all.iter().map(|one| one.mac).collect::<HashSet<u32>>());
            let kind = |mac: u32| told.get(&mac).map(|&(kind, _)| kind);
            let kin = families.kin(&all);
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
            let behind = families.behind(&all, &standings, said, hurry);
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
                families.spare(&mut staying, &all, &behind, now);
                // 等别的都有了着落再说。还没轮到说的跟着留下，不用报
                let settled = |one: &Running| staying.contains_key(&one.mac) || behind.contains(&one.mac);
                if !staying.is_empty() && all.iter().all(settled) {
                    let left = all.into_iter().filter_map(|one| staying.get(&one.mac).map(|&how| (one, how)));
                    return Ending::Left(left.collect());
                }
            }
            // 谁停在还在的哪几个上
            let here = |mac: &u32| all.iter().any(|one| one.mac == *mac);
            let awaits = |mac: u32| standings.get(&mac).is_some_and(|standing| standing.awaits.iter().any(here));
            for (&mac, at) in &mut asked {
                if now >= *at && awaits(mac) && spared.insert(mac) {
                    *at = over.unwrap_or(now) + SILENT_AFTER;
                }
            }
            // 没说过的，和上回还在开门、现在露了面的
            let new: Vec<_> = all
                .iter()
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
            let answers = crate::peer::say_farewell(&new, until.is_some());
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
            // 说过的不在这里强行结束，除非是硬停、到了点。那时候还没轮到说的也收，一样从里到外：先收等着的，就没机会收尾了
            let late: Vec<_> = all
                .iter()
                .filter(|one| match told.get(&one.mac) {
                    Some(&(kind, at)) => now >= at && (until.is_some() || kind != Told::Yes),
                    None => {
                        let late = behind.contains(&one.mac) && over.is_some_and(|over| now >= over);
                        late && families.innermost(one.mac, &all)
                    }
                })
                .collect();
            let stuck = late.iter().filter(|one| matches!(told.get(&one.mac), Some((Told::Killed, _)))).count();
            if stuck > 0 {
                return Ending::Stuck(stuck);
            }
            for one in late {
                if matches!(told.get(&one.mac), Some((Told::Yes, _))) && awaits(one.mac) && spared.insert(one.mac) {
                    told.insert(one.mac, (Told::Yes, now + SILENT_AFTER));
                    continue;
                }
                one.kill();
                told.insert(one.mac, (Told::Killed, now + AT_ONCE));
            }
            if all.is_empty() {
                return Ending::Over;
            }
            let one = all.iter().find(|one| !behind.contains(&one.mac)).unwrap_or(&all[0]);
            (self.waiting)(one);
            one.wait(Some(now + if families.watching() { WATCHING } else { glance }));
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
/// 从它到最里面的帮手都闲着（[`Watch`]），才接着说它这时候开着的那几个：停在它们身上的看满 1 秒，看不出来的 2 秒。以后再开的不说。
///
/// 从来没有过窗口的（帮手）说一声就马上没了，所以从里到外一个个来，每走一个都从头看：中间那层多半只是在等里面的
/// （`cmd /c 工具`），先收它，里面的就成了没人管的。领头的走了也还记着谁是替它做事的。
/// 从一开始就独自跑、没有窗口的命令行程序和它开的不在这里面，照真 Windows 马上收
#[derive(Default)]
struct Families {
    /// 谁开的它。开它的走了也记着
    parents: HashMap<u32, u32>,
    /// 从来没有过窗口的
    helpers: HashSet<u32>,
    /// 领头的说过了，从什么时候起看着这一家子：下面有这几个
    watches: HashMap<u32, (Vec<u32>, Watch)>,
    /// 轮到领头的开的了：说的是哪几个
    batches: HashMap<u32, Vec<u32>>,
    /// 下面的还没走完，领头的等到了什么时候
    waited: HashMap<u32, Instant>,
    /// 领头的走了、下面的还在，从什么时候起
    alone: HashMap<u32, Instant>,
}

/// 看着一家子闲不闲的时候，隔这么久看一眼
const WATCHING: Duration = Duration::from_millis(50);

impl Families {
    /// 记下谁开的谁，答有孩子的、有人开的
    fn kin(&mut self, all: &[Running]) -> HashSet<u32> {
        let here = |mac: &u32| all.iter().any(|one| one.mac == *mac);
        self.parents.extend(all.iter().filter_map(|one| Some((one.mac, crate::times::parent(one.mac).filter(here)?))));
        self.parents.iter().flat_map(|(&kid, &parent)| [kid, parent]).collect()
    }

    /// 领头的：往上数头一个有过窗口的。一路都没有过窗口的 None，没有可等的
    fn head(&self, mac: u32) -> Option<u32> {
        let above = std::iter::successors(self.parents.get(&mac), |parent| self.parents.get(parent));
        above.take(self.parents.len()).find(|mac| !self.helpers.contains(mac)).copied()
    }

    /// 还不能说的。`told` 答说过没有，`hurry` 是快到点了，要自己收尾的不能再等
    fn behind(
        &mut self,
        all: &[Running],
        standings: &HashMap<u32, Standing>,
        told: impl Fn(u32) -> bool,
        hurry: bool,
    ) -> HashSet<u32> {
        for (&mac, standing) in standings {
            let _ = if standing.helper { self.helpers.insert(mac) } else { self.helpers.remove(&mac) };
        }
        let mut families: HashMap<u32, Vec<u32>> = HashMap::new();
        for one in all {
            if let Some(head) = self.head(one.mac) {
                families.entry(head).or_default().push(one.mac);
            }
        }
        self.watches.retain(|head, _| families.contains_key(head));
        let mut behind = HashSet::new();
        for (head, kids) in families {
            let (here, helper) = (all.iter().any(|one| one.mac == head), |kid: &u32| self.helpers.contains(kid));
            let (told, mut idle) = (told(head), false);
            if told || !here {
                let (was, watch) = self.watches.entry(head).or_insert_with(|| (Vec::new(), Watch::new()));
                let family: Vec<u32> = kids.iter().copied().filter(helper).chain(here.then_some(head)).collect();
                if watch.look(&family) || *was != kids {
                    (*was, *watch) = (kids.clone(), Watch::new());
                }
                let stands = || family.iter().filter_map(|mac| standings.get(mac));
                let stopped = !here || stands().any(|one| kids.iter().any(|kid| one.awaits.contains(kid)));
                idle = watch.proves(if stopped { Watch::LONG } else { Watch::LONG * 2 });
                if idle && stands().any(|standing| standing.works) {
                    (*watch, idle) = (Watch::new(), false);
                }
            }
            if idle {
                self.batches.entry(head).or_insert_with(|| kids.clone());
            }
            let batch = self.batches.get(&head);
            behind.extend(kids.iter().copied().filter(|kid| {
                let turn = idle && (!here || batch.is_some_and(|batch| batch.contains(kid)));
                !if helper(kid) { turn && self.innermost(*kid, all) } else { turn || !here || told && hurry }
            }));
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
        for (&head, (kids, _)) in self.watches.iter().filter(|(head, _)| !here(head)) {
            if now - *self.alone.entry(head).or_insert(now) >= SILENT_AFTER {
                staying.extend(kids.iter().filter(|kid| behind.contains(kid)).map(|&kid| (kid, Leaving::Silent)));
            }
        }
    }

    /// 它开的都走了
    fn innermost(&self, mac: u32, all: &[Running]) -> bool {
        all.iter().all(|one| self.parents.get(&one.mac) != Some(&mac))
    }

    fn watching(&self) -> bool {
        !self.watches.is_empty()
    }
}
