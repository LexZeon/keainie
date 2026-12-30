// SPDX-License-Identifier: LGPL-2.1-or-later
//! 账里和别的底座进程有关的：它们经哪些名字开着什么、设了哪些删除（几个进程共用的表，[`crate::shared`] 的 opens.rs），
//! 交给它们的、它们交过来的带 FILE_DELETE_ON_CLOSE 的（[`super::super::lent`]）。
//!
//! 设删除、取消、谁最后关谁删，真 Windows 上几个进程和一个进程一样。所以：设了的马上记进共用的表；经一个名字开的都关了时，
//! 先擦掉自己开着的那一项，再看别人设过没有、还开着没有，没有了才归自己删。别人设的、取消的，要用的时候才照着改（[`Table::hear`]）：
//! 平常一个等着删的都没有，只多看一个字。

use super::super::lent::{self, Loan};
use super::*;
use crate::shared::{shared, Going, Shared};

/// 这个进程动过几次名字（没有共用的表时靠它），和现在动到第几层了
static MOVES: AtomicU64 = AtomicU64::new(0);
static DEPTH: Mutex<Vec<Option<crate::shared::Moving<'static>>>> = Mutex::new(Vec::new());

/// [`moving`]
#[must_use]
pub(in super::super) struct Moving(());

impl Drop for Moving {
    fn drop(&mut self) {
        let mut depth = DEPTH.lock().unwrap_or_else(PoisonError::into_inner);
        if depth.len() == 1 {
            MOVES.fetch_add(1, Ordering::SeqCst);
        }
        depth.pop();
    }
}

impl Moving {
    /// 要动的其实是这两个文件：知道了就说，在查谁开着以前。不止一层的说不清
    pub(in super::super) fn on(&self, files: Option<[(u64, u64); 2]>) {
        let depth = DEPTH.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(shared) = shared() {
            shared.now_moving(files.filter(|_| depth.len() == 1));
        }
    }
}

/// 要删、要改 `files`（设备号、inode；说不出来的 None）的名字了：查谁开着以前就说（[`Shared::moving`]）。
/// 一层套一层的，最外面那层动完才算完
pub(in super::super) fn moving(files: Option<[(u64, u64); 2]>) -> Moving {
    let mut depth = DEPTH.lock().unwrap_or_else(PoisonError::into_inner);
    let outermost = depth.is_empty();
    depth.push(shared().filter(|_| outermost).and_then(|shared| shared.moving(files)));
    drop(depth);
    let moving = Moving(());
    if !outermost {
        moving.on(None);
    }
    moving
}

/// 到现在动完过几次名字，哪个进程的都算：打开文件以前问一次
pub(in super::super) fn moves() -> u64 {
    MOVES.load(Ordering::SeqCst).wrapping_add(shared().map_or(0, Shared::moves))
}

/// 打开的都记好了（开着的、共享方式）：问 [`moves`] 答 `before` 以后有没有人动过名字。正在动 `file`（设备号、inode；
/// 说不出来的 None）的等它动完
pub(in super::super) fn moved_since(before: u64, file: Option<(u64, u64)>) -> bool {
    match shared() {
        Some(shared) => shared.moves_over(file),
        // 这个进程动的时候都拿着账的锁
        None => drop(super::open_files()),
    }
    moves() != before
}

/// 一条名字在共用的表里的样子
#[derive(Debug, Default)]
pub(super) struct Told {
    /// 开着的那一项是第几个、写着的凭据
    open: Option<(usize, Proof)>,
    /// 设的删除记上了
    doomed: bool,
    /// 都关了，正在删的归这边收尾：记的是第几个（[`crate::shared::Shared::opens_quit`]）
    claimed: Option<usize>,
}

impl Told {
    /// 别的进程替它换过的凭据
    pub(super) fn moved(&self) -> Option<Proof> {
        self.open.map(|(_, name)| name).filter(|name| matches!(name.mark, Mark::Added(_)))
    }

    /// 写着的不算了，下回 [`Table::mark`] 重新写
    pub(super) fn stale(&mut self) {
        if let Some((_, had)) = &mut self.open {
            *had = Proof::default();
        }
    }
}

impl Table {
    /// 第 `at` 条的凭据，别的进程也认得的
    pub(super) fn proof(&mut self, id: Id, at: usize) -> Option<Proof> {
        self.catch_up(id, at);
        let steady = self.files.get(&id)?.steady;
        self.link_mut(id, at).map(|(_, link)| link.proof(steady))
    }

    /// 别的进程给第 `at` 条搬了家，在共用的表里替它换了凭据（[`Shared::name_follow`]）：这边照着换
    pub(super) fn catch_up(&mut self, id: Id, at: usize) {
        let Some((_, link)) = self.link_mut(id, at) else { return };
        let Some((open, had)) = link.told.open else { return };
        let Some(now) = shared().and_then(|shared| shared.opens_at(open)).filter(|now| *now != had) else { return };
        link.told.open = Some((open, now));
        if let (Kept::Named(name), Mark::Added(added)) = (&mut link.kept, now.mark) {
            name.added = Some(time_of(added));
        }
    }

    /// 第 `at` 条换了凭据，以前在共用的表里是 `old`：记着的都跟着换，不然以后自己擦不掉、别的进程认不出
    pub(super) fn follow(&mut self, id: Id, at: usize, old: &Going) {
        self.mark(id, at);
        let moved = |new: &Going| !new.name.same(&old.name);
        if let Some((shared, new)) = shared().zip(self.going(id, at, None).filter(moved)) {
            shared.name_follow(old, &new);
        }
    }

    /// 共用的表里开着的那一项跟着第 `at` 条走：经它开着、名字还在才有，凭据换了的跟着换
    /// ADR 0398：共享表可用但登记失败时答 false，调用者不能交出新句柄。
    pub(super) fn mark(&mut self, id: Id, at: usize) -> bool {
        let Some(shared) = shared() else { return true };
        let Some(name) = self.proof(id, at) else { return false };
        let Some((_, link)) = self.link_mut(id, at) else { return false };
        let open = link.count != 0 && !link.gone;
        link.told.open = match link.told.open {
            None if open => shared.opens_add(id, name, link.doomed).map(|at| (at, name)),
            Some((at, had)) if open && had != name => {
                shared.opens_name(at, name);
                Some((at, name))
            }
            Some((at, _)) if !open => {
                shared.opens_take(at);
                None
            }
            same => same,
        };
        !open || link.told.open.is_some()
    }

    /// 旧的满表删除题要从「已经开着但没有登记」起步。新版打开时就报错，测试单独撤掉那一项。
    #[cfg(test)]
    pub(in super::super) fn unlist_for_test(&mut self, id: Id, at: usize) {
        let (_, link) = self.link_mut(id, at).unwrap();
        let (open, _) = link.told.open.take().unwrap();
        shared().unwrap().opens_take(open);
    }

    /// 第 `at` 条在共用的表里叫什么；没记名字的 None
    pub(super) fn going(&mut self, id: Id, at: usize, loan: Option<Loan>) -> Option<Going> {
        self.catch_up(id, at);
        let steady = self.files.get(&id)?.steady;
        let Kept::Named(name) = &self.link_mut(id, at)?.1.kept else { return None };
        Some(Going {
            id,
            steady,
            loan,
            kept: false,
            folder: name.folder,
            name: name.proof(steady),
            path: name.path.clone(),
        })
    }

    /// 别的进程经第 `at` 条那个名字开着。名字没了的、认不准的答没有
    pub(super) fn elsewhere(&mut self, id: Id, at: usize) -> bool {
        let there = |name: Option<&Proof>| shared().is_some_and(|shared| shared.opened_elsewhere(id, name));
        let fd = self.files.get(&id).and_then(|opens| opens.fds.first);
        // 文件多了、少了名字，记着的就旧了：先认一遍
        there(None)
            && fd.is_some_and(|fd| self.find_by(id, at, fd).is_some())
            && self.proof(id, at).is_some_and(|name| there(Some(&name)))
    }

    /// 文件 `id` 设了删除的名字里，谁都不再开着、还没人删的，这边收尾（[`crate::shared::Shared::going_claim`]）
    pub(super) fn leftovers(&mut self, id: Id) {
        for going in shared().map(|shared| shared.going_claim(id)).unwrap_or_default() {
            self.remove_left(&going);
            if let Some(shared) = shared() {
                shared.going_drop(&going);
            }
        }
    }

    /// 第 `at` 条设的删除记进共用的表；记不上的 false
    pub(super) fn tell(&mut self, id: Id, at: usize) -> bool {
        let going = self.going(id, at, None);
        let told = shared().zip(going).is_some_and(|(shared, going)| shared.going_put(&going));
        if let Some((_, link)) = self.link_mut(id, at) {
            link.told.doomed = told;
        }
        told
    }

    /// 记过的擦掉：取消了，或者删掉了
    pub(super) fn untell(&mut self, id: Id, at: usize) {
        let Some((_, link)) = self.link_mut(id, at) else { return };
        let (told, claimed) = (std::mem::take(&mut link.told.doomed), link.told.claimed.take());
        let Some(shared) = shared() else { return };
        if let Some(going) = self.going(id, at, None).filter(|_| told) {
            shared.going_drop(&going);
        }
        // 归自己收尾的记得是第几个，凭据怎么变都擦得掉
        if let Some(claimed) = claimed {
            shared.going_done(claimed, id);
        }
    }

    /// 别的进程给账上的 `id` 设了、取消了哪几个名字的删除，照着改。这边没记名字的（没要 DELETE 权限）给别人设了，
    /// 从此要记：可能轮到这边删
    pub(super) fn hear(&mut self, id: Id) {
        let Some(shared) = shared() else { return };
        let Some(opens) = self.files.get(&id) else { return };
        if !opens.links.iter().any(|link| link.told.doomed) && !shared.going_near(id) {
            return;
        }
        let links = opens.links.len();
        let all = shared.going_of(id);
        for at in 0..links {
            let Some(link) = self.files.get(&id).and_then(|opens| opens.links.get(at)) else { return };
            if link.gone || link.into.is_some() {
                continue;
            }
            // 早就知道在删的，凭据换过也还是那一笔
            let told = link.told.doomed;
            if matches!(link.kept, Kept::Unnamed(_)) {
                let mine = self.proof(id, at).unwrap_or_default();
                if let Some(going) = all.iter().find(|going| mine.same(&going.name)) {
                    self.adopt(id, at, going);
                }
            } else if !all.is_empty() {
                // 刚给别人改了名的，记着的就旧了：先认一遍
                let _ = self.find(id, at);
            }
            let is = |mine: &Going, going: &Going| if told { mine.is_note_of(going) } else { mine.is(going) };
            let there = self.going(id, at, None).is_some_and(|mine| all.iter().any(|going| is(&mine, going)));
            let Some((_, link)) = self.link_mut(id, at) else { return };
            match (there, link.told.doomed) {
                (true, _) => {
                    set_doomed(link, true);
                    link.told.doomed = true;
                }
                (false, true) => {
                    set_doomed(link, false);
                    link.told.doomed = false;
                }
                // 这边设的、共用的表记不上的
                (false, false) => {}
            }
        }
    }

    /// 第 `at` 条没记名字，就是别的进程设了删除的 `going`：记下来，从此盯着
    fn adopt(&mut self, id: Id, at: usize, going: &Going) {
        let Some(fd) = self.files.get(&id).and_then(|opens| opens.fds.first) else { return };
        if !self.watched.contains_key(&fd) && self.ears.watch(fd) {
            self.watched.insert(fd, id);
            if let Some(opens) = self.files.get_mut(&id) {
                opens.watching += 1;
            }
        }
        let told = self.watched.contains_key(&fd);
        let kept = self.live(id, fd).and_then(|live| named(live, &Through::real(going.path.clone()), told));
        let is = |kept: &Kept| matches!(kept, Kept::Named(name) if name.proof(going.steady).same(&going.name));
        if let Some((kept, (_, link))) = kept.filter(is).zip(self.link_mut(id, at)) {
            link.kept = kept;
        }
        self.mark(id, at);
    }

    /// 真 Windows dispose2_cancel、xgone/unmarked_there：设了删除，另一边就得看得见、取消得了。
    /// 打开名可用预留的格子（Shared::opens_add）。连它也满了、或待删表记不进的，不能只在这边
    /// 等着删，否则另一边以为取消了，写进去的东西还会丢。底座资源不足照微软 NTSTATUS Values 答。
    fn tell_early(&mut self, id: Id, at: usize) -> Result<(), Status> {
        let (_, link) = self.link_mut(id, at).ok_or(Status::FILE_DELETED)?;
        set_doomed(link, true);
        if shared().is_none() || link.told.doomed {
            return Ok(());
        }
        if link.told.open.is_none() {
            self.mark(id, at);
        }
        if self.link_mut(id, at).is_some_and(|(_, link)| link.told.open.is_some()) {
            if self.tell(id, at) {
                return Ok(());
            }
            // names.rs 规矩 2、Apple kqueue(2)：有多个名字的符号链接可能只能靠本地的
            // 监看认出。没有能写进表的凭据，和表满无关，照旧只在本地按原名收尾。
            if self.proof(id, at) == Some(Proof::default()) {
                return Ok(());
            }
        }
        if let Some((_, link)) = self.link_mut(id, at) {
            set_doomed(link, false);
        }
        Err(Status::INSUFFICIENT_RESOURCES)
    }

    /// 设第 `at` 条关掉时删除、或者取消，别的进程马上看得到
    pub(in super::super) fn doom(&mut self, id: Id, at: usize, doomed: bool) -> Result<(), Status> {
        self.hear(id);
        if doomed {
            return self.tell_early(id, at);
        }
        self.untell(id, at);
        if let Some((_, link)) = self.link_mut(id, at) {
            set_doomed(link, false);
        }
        Ok(())
    }

    /// 第 `at` 条设了删除没有；设了删除、名字还在的有几个：查标准信息时链接数要减掉（/dispose2_doc_set_a 的 18:0:1、/dispose2_link_a 的 18:1）
    pub(in super::super) fn dooms(&mut self, id: Id, at: usize) -> (bool, u32) {
        self.hear(id);
        let doomed = self.link_mut(id, at).is_some_and(|(_, link)| link.doomed);
        // 共用的表里有的都在那儿数：有的名字只有别的进程开着。早就没了的、刚删掉还没擦的不算
        let links = self.files.get(&id).map_or(0, |opens| opens.links.len());
        let here = |link: &Link| link.doomed && !link.gone && link.into.is_none() && !link.told.doomed;
        let alone: Vec<usize> = (0..links)
            .filter(|at| self.files.get(&id).and_then(|opens| opens.links.get(*at)).is_some_and(here))
            .collect();
        let here = alone.into_iter().filter(|at| self.find(id, *at).is_some()).count();
        let there = shared().filter(|shared| shared.going_near(id)).map(|shared| shared.going_of(id));
        let still = |going: &&Going| glance(&going.path).is_some_and(|seen| is_there(going, &going.path, &seen));
        (doomed, (here + there.unwrap_or_default().iter().filter(still).count()) as u32)
    }

    /// `path` 上的名字是不是正在删，哪个进程设的都算。文件还有别的名字正在删的不算（/dispose2_link_a 的 held 只有 x）
    pub(in super::super) fn doomed_at<'a>(&mut self, path: impl Into<Spot<'a>>) -> bool {
        let target = path.into();
        let far = shared().filter(|shared| shared.going_any());
        if DOOMED.load(Ordering::Acquire) == 0 && far.is_none() {
            return false;
        }
        if let Some(id) = self.known_at(target) {
            self.hear(id);
            let pending = |opens: &Opens| opens.links.iter().any(|link| link.doomed && !link.gone);
            if self.files.get(&id).is_some_and(pending) {
                let at = self.at(id, target);
                if at.and_then(|at| self.link_mut(id, at)).is_some_and(|(_, link)| link.doomed) {
                    return true;
                }
            }
        }
        // 这边没开着的
        let Some((shared, seen)) = far.zip(glance(target)).filter(|(shared, seen)| shared.going_near(seen.file)) else {
            return false;
        };
        shared.going_here(seen.file).iter().any(|going| is_there(going, target.path, &seen))
    }

    /// `path` 上的那个名字（`seen`）给同一个文件的另一个名字换掉了：别的进程给它设的删除不算了，和 [`Table::merge`] 一样
    pub(in super::super) fn replaced(&mut self, id: Id, path: &Path, seen: &Seen) {
        let Some(shared) = shared().filter(|shared| shared.going_near(id)) else { return };
        for going in shared.going_of(id).iter().filter(|going| is_there(going, path, seen)) {
            shared.going_drop(going);
        }
    }

    /// `path` 上的名字有没有人开着，这个进程、别的进程都算；经文件的别的名字开的、说不准经哪个的不算（真 Windows Server 2025：
    /// 文件的另一个硬链接名开着，MoveFileEx 照样盖掉这个名字）。`steady` 是盘有没有固定的文件号，`there` 是刚在上面看到的
    /// （设备号、inode）：文件没人开着的不用再看是哪个名字
    pub(in super::super) fn open_at<'a>(&mut self, path: impl Into<Spot<'a>>, steady: bool, there: (u64, u64)) -> bool {
        let target = path.into();
        let far = |id, name| shared().is_some_and(|shared| shared.opened_elsewhere(id, name));
        if steady && !self.files.contains_key(&there) && !far(there, None) {
            return false;
        }
        let Some(seen) = glance(target) else { return false };
        let name = seen.proof(target.path, steady);
        if let Some(id) = self.known(target, seen.file) {
            let open = |link: &Link| link.count != 0 && !link.gone;
            for at in 0..self.files.get(&id).map_or(0, |opens| opens.links.len()) {
                let link = self.files.get(&id).and_then(|opens| opens.links.get(at)).filter(|link| open(link));
                let unnamed = link.is_some_and(|link| matches!(link.kept, Kept::Unnamed(_)));
                if unnamed && self.proof(id, at).is_some_and(|mine| mine.same(&name)) {
                    return true;
                }
            }
            let at = self.at(id, target);
            if at.and_then(|at| self.link_mut(id, at)).is_some_and(|(_, link)| open(link)) {
                return true;
            }
        }
        let id = if steady { Some(seen.file) } else { self.id_at(target, steady) };
        id.is_some_and(|id| far(id, Some(&name)))
    }

    /// 经第 `at` 条开的都关了：设了删除、别的进程还开着的先记上，再擦掉自己开着的那一项
    pub(super) fn quit(&mut self, id: Id, at: usize) {
        let told = |table: &mut Table| table.link_mut(id, at).is_some_and(|(_, link)| link.told.doomed);
        // 别的进程设的：擦掉以前先知道
        if !told(self) {
            self.hear(id);
        }
        let untold = self.link_mut(id, at).is_some_and(|(_, link)| link.doomed && !link.told.doomed);
        if untold && self.elsewhere(id, at) {
            self.tell(id, at);
        }
        if let Some((shared, going)) = shared().filter(|_| told(self)).zip(self.going(id, at, None)) {
            if let Some((_, link)) = self.link_mut(id, at) {
                link.told.claimed = shared.opens_quit(link.told.open.take().map(|(open, _)| open), &going);
                if link.told.claimed.is_none() {
                    set_doomed(link, false);
                    link.told.doomed = false;
                }
            }
        }
        self.mark(id, at);
    }

    /// 归这边收尾的（[`Table::quit`]）又不归了：别的进程取消了，或者也关了、比这边晚
    fn is_taken_back(&mut self, id: Id, at: usize) -> bool {
        let Some((_, link)) = self.link_mut(id, at) else { return true };
        let taken = shared().zip(link.told.claimed).is_some_and(|(shared, claimed)| !shared.going_mine(claimed, id));
        if taken {
            set_doomed(link, false);
            link.told = Told::default();
        }
        taken
    }

    /// 经第 `at` 条开的都关了（[`Table::quit`] 过了），名字设了删除：别的进程还经它开着的，留给最后关的那个删，这边不管了
    pub(super) fn left_to_others(&mut self, id: Id, at: usize) -> bool {
        while self.elsewhere(id, at) {
            let told = self.link_mut(id, at).is_some_and(|(_, link)| link.told.doomed);
            // 刚记上的再看一眼：那边可能在这以前就关了，没看到。记不上的谁都不删，文件留着
            if !told && self.tell(id, at) {
                continue;
            }
            if let Some((_, link)) = self.link_mut(id, at) {
                set_doomed(link, false);
                link.told.doomed = false;
                if let Some((shared, claimed)) = shared().zip(link.told.claimed.take()) {
                    shared.going_leave(claimed, id);
                }
            }
            return true;
        }
        false
    }
}

/// 没有固定文件号的盘上，号跟着文件走（[`crate::shared::Shared::place_now`]）
impl Table {
    /// 要动 `fd`（账上的 `id`）了：它现在的路径、建立时间算出来的数。有固定文件号的盘不用，答 None
    pub(in super::super) fn stands(&self, id: Id, fd: RawFd) -> Option<u64> {
        self.files.get(&id).filter(|opens| !opens.steady)?;
        let stat = stat(fd)?;
        Some(number_of(&fd_path(fd).ok()?, (stat.st_birthtime, stat.st_birthtime_nsec)))
    }

    /// 动完了，以前算出来是 `stood`：开着它的还照原来的号，现在算出来的也得是它；原来那条路径上以后来的是别的文件
    pub(in super::super) fn moved_on(&self, id: Id, fd: RawFd, stood: Option<u64>) {
        let Some((shared, stood)) = shared().zip(stood) else { return };
        let Some(now) = self.stands(id, fd).filter(|now| *now != stood) else { return };
        self.vacate(id, Some(stood));
        shared.place_set(id.0, now, id.1);
    }

    /// 算出来是 `stood` 的地方，以后来的是别的文件
    fn vacate(&self, id: Id, stood: Option<u64>) {
        let Some((shared, stood)) = shared().zip(stood) else { return };
        shared.place_set(id.0, stood, lent::fresh_number());
    }
}

/// 带 FILE_DELETE_ON_CLOSE 开的（[`super::super::lent`]）
impl Table {
    /// 刚记上的这个打开带了 FILE_DELETE_ON_CLOSE；从别的进程接过来的，`loan` 是那个文件对象的号。
    /// 号和「关掉时删除」一起记：中间进程要结束了，不会当成自己的删掉（真 Windows Server 2025：那边还开着就不删）。
    /// 号记不上的 false，接不得
    pub(in super::super) fn leaves(&mut self, id: Id, at: usize, fd: RawFd, loan: Option<Loan>) -> bool {
        let Some((_, link)) = self.link_mut(id, at) else { return false };
        if !loan.is_none_or(lent::begin) {
            return false;
        }
        link.leaving.push(Leaving { fd, loan, kept: false });
        true
    }

    fn leaving_mut(&mut self, id: Id, at: usize, fd: RawFd) -> Option<&mut Leaving> {
        self.link_mut(id, at)?.1.leaving.iter_mut().find(|one| one.fd == fd)
    }

    /// 这个打开要交给别的进程了：带了 FILE_DELETE_ON_CLOSE 的，答这个文件对象的号，头一回交出去时起一个；没带的 None。
    /// 号记不上的（没有共用的表、槽满了）答 [`lent::NOBODY`]，那边接不了，这边关的时候照样是最后一个
    pub(in super::super) fn lend(&mut self, id: Id, at: usize, fd: RawFd) -> Option<Loan> {
        let one = self.leaving_mut(id, at, fd)?;
        if let Some(loan) = one.loan {
            return Some(loan);
        }
        let loan = lent::fresh();
        if !lent::begin(loan) {
            return Some(lent::NOBODY);
        }
        one.loan = Some(loan);
        // 先取消、后交接：副本也得知道不删。记不进去就撤回这次交接，原件仍按本地的决定关。
        if one.kept && !self.keep_lent(id, at, loan) {
            lent::end(loan);
            if let Some(one) = self.leaving_mut(id, at, fd) {
                one.loan = None;
            }
            return Some(lent::NOBODY);
        }
        Some(loan)
    }

    /// 微软 DuplicateHandle：副本共用同一个文件对象。交接后以共用表为准，不能让原句柄上旧的决定盖过副本的新决定。
    /// 取消记不进去按 NTSTATUS Values 报资源不够。不能答成功以后在最后一个副本关掉时删文件。
    pub(in super::super) fn keep(&mut self, id: Id, at: usize, fd: RawFd, keep: bool) -> Result<bool, Status> {
        let Some(one) = self.leaving_mut(id, at, fd) else { return Ok(false) };
        if let Some(loan) = one.loan {
            if keep {
                if !self.keep_lent(id, at, loan) {
                    return Err(Status::INSUFFICIENT_RESOURCES);
                }
            } else {
                shared().ok_or(Status::INSUFFICIENT_RESOURCES)?.going_loan_over(loan);
            }
        } else {
            one.kept = keep;
        }
        Ok(true)
    }

    /// 不删只认文件对象的号。沿用账上的名字，不用再去盘上找。
    fn keep_lent(&mut self, id: Id, at: usize, loan: Loan) -> bool {
        shared()
            .zip(self.going(id, at, Some(loan)))
            .is_some_and(|(shared, going)| shared.going_put(&Going { kept: true, ..going }))
    }

    /// 要关的这个打开该不该设成删除：带了 FILE_DELETE_ON_CLOSE，别的进程又没拿着的。还拿着的归那边
    pub(super) fn goes(&mut self, id: Id, at: usize, fd: RawFd) -> bool {
        let Some((_, link)) = self.link_mut(id, at) else { return false };
        let Some(found) = link.leaving.iter().position(|one| one.fd == fd) else { return false };
        let one = link.leaving.swap_remove(found);
        self.gives_up(id, at, one) && file_or_empty_folder(fd)
    }

    /// 带 FILE_DELETE_ON_CLOSE 开的 `one` 关了：答是不是归这边删
    fn gives_up(&mut self, id: Id, at: usize, one: Leaving) -> bool {
        let Leaving { fd, loan: Some(loan), .. } = one else { return !one.kept };
        // 先留名，给没来得及关就退出的另一端收尾。共用表里已经取消的不能改回要删。
        if lent::elsewhere(loan) && self.find_by(id, at, fd).is_some() {
            if let Some((shared, going)) = shared().zip(self.going(id, at, Some(loan))) {
                shared.going_put(&going);
            }
        }
        lent::end(loan)
    }

    /// 拿着 `going` 的进程没来得及关就没了，归这边删：照名字再开一次、当它是那个带 FILE_DELETE_ON_CLOSE 的，马上关掉，
    /// 该怎么删还怎么删（还有别的打开经过这个名字的，等它们关）。名字没了的、认不准的什么都不动。
    /// 没有固定文件号的盘上没有 fd 就认不出来，不删
    pub(in super::super) fn remove_left(&mut self, going: &Going) {
        if !going.steady {
            return;
        }
        let find = |live: Live| find_left(going, &live);
        // 正好在改名的，从头认
        for _ in 0..16 {
            let Some(file) = open_again(going.id, &going.path) else { return };
            let fd = file.as_raw_fd();
            let Some(stat) = stat(fd) else { return };
            let Some(path) = find(Live::from(fd, &stat, true)) else { return };
            let through = Through::real(path);
            let noted = note(self.ears, fd, (&stat, now()), true, &through, true);
            let Some(noted) = noted else { continue };
            let (id, at) = match self.enter(noted, &through) {
                Ok(Some(open)) => open,
                Ok(None) => continue,
                Err(_) => return,
            };
            // 进了账、盯上了再认一遍：找到以后、盯上以前又变了的不算
            let there = Live::of(fd, true).and_then(find);
            if there.is_some_and(|there| self.at(id, &there) == Some(at)) {
                self.leaves(id, at, fd, None);
            }
            self.close(id, at, fd, false, None);
            return;
        }
    }

    /// 进程要结束了，`mine` 认的还开着的都算关了：设了删除的、带 FILE_DELETE_ON_CLOSE 开的在这里删，别的进程还开着的留给它们
    pub(in super::super) fn finish(&mut self, mine: &dyn Fn(Id) -> bool) {
        let mut all = Vec::new();
        for (&id, opens) in self.files.iter().filter(|(id, _)| mine(**id)) {
            let Some(fd) = opens.fds.first else { continue };
            let links = opens.links.iter().enumerate();
            let open = links.filter(|(_, link)| link.count != 0 && !link.gone && link.into.is_none());
            all.extend(open.map(|(at, _)| (id, at, fd)));
        }
        // 都先算关了再一个个看：别的进程这时也在关的，至少有一边看到没人了
        for &(id, at, fd) in &all {
            let leaving = self.link_mut(id, at).map(|(_, link)| std::mem::take(&mut link.leaving)).unwrap_or_default();
            let mut goes = false;
            for one in leaving {
                goes |= self.gives_up(id, at, one) && file_or_empty_folder(fd);
            }
            if let Some((_, link)) = self.link_mut(id, at) {
                link.count = 0;
                if goes {
                    set_doomed(link, true);
                }
            }
            self.quit(id, at);
        }
        for &(id, at, fd) in &all {
            self.go(id, at, fd, false, None);
        }
        all.into_iter().for_each(|(id, ..)| self.leftovers(id));
    }

    /// 经第 `at` 条开的都关了（[`Table::quit`] 过了），或者照 POSIX 删的那个关了：设了删除的删掉名字，轮不到这边的留给别的进程
    pub(super) fn go(&mut self, id: Id, at: usize, fd: RawFd, posix: bool, untold: Option<&Untold>) {
        // 归这边收尾的，看过别的进程还开不开着再问有没有人取消
        if self.link_mut(id, at).is_none_or(|(_, link)| link.told.claimed.is_none()) {
            self.hear(id);
        }
        if !self.link_mut(id, at).is_some_and(|(_, link)| link.doomed && !link.gone) {
            self.untell(id, at);
            return;
        }
        let steady = self.files.get(&id).is_some_and(|opens| opens.steady);
        let _moving = moving(steady.then_some([id, id]));
        if !posix && self.left_to_others(id, at) || self.is_taken_back(id, at) {
            return;
        }
        // 名字早就有别的打开经过了的，那个可能问过
        let shared = self.link_mut(id, at).is_none_or(|(_, link)| link.shared);
        // 别人还开着的才要换号
        let others = self.files.get(&id).is_some_and(|opens| opens.fds.len() > 1);
        let stood = self.stands(id, fd).filter(|_| others || self.elsewhere(id, at));
        super::super::moves::remove(self, (id, at, fd), untold.filter(|_| !shared));
        self.vacate(id, stood);
        GONE.fetch_add(1, Ordering::AcqRel);
        self.untell(id, at);
        // 以后才轮到关的，不再按名字删一次
        if let Some((_, link)) = self.link_mut(id, at) {
            link.gone = true;
        }
        self.mark(id, at);
    }
}

/// 等着删的 `going` 就是 `path` 上的这一项（刚看到的 `seen`）
fn is_there(going: &Going, path: &Path, seen: &Seen) -> bool {
    match going.steady {
        true => seen.file == going.id && seen.proof(path, true).same(&going.name),
        false => place_of(&going.path) == place_of(path),
    }
}

/// 真 Windows Server 2025，corners.c 的 on_close_full_held：带 FILE_DELETE_ON_CLOSE 的关时目录不空，
/// 以后空了也留着。看不清的不设删除（names 规矩 2）。
fn file_or_empty_folder(fd: RawFd) -> bool {
    stat(fd).is_some_and(|stat| stat.st_mode & libc::S_IFMT != libc::S_IFDIR || nolinks::empty(fd).unwrap_or(false))
}

/// 没来得及删的 `going` 那个名字还在盘上。不在了的、认不准的，[`Table::remove_left`] 也什么都不做
pub(crate) fn to_be_deleted(going: &Going) -> bool {
    let find = |file: std::fs::File| find_left(going, &Live::of(file.as_raw_fd(), true)?);
    going.steady && open_again(going.id, &going.path).and_then(find).is_some()
}

/// `going` 说的那个名字现在在哪，`live` 是它的文件
fn find_left(going: &Going, live: &Live) -> Option<PathBuf> {
    let added = match going.name.mark {
        Mark::Added(added) => Some(time_of(added)),
        _ => None,
    };
    let name = Name {
        path: going.path.clone(),
        folder: going.folder,
        own: going.name.own,
        added,
        single: matches!(going.name.mark, Mark::Only(_)),
        spelled: false,
        since: None,
    };
    // HFS+ 上只有一个名字的没有号、时间不算：刚没了的那一刻，还在原来的路径上、还是只有一个名字的就是它
    let there = || live.look(&name.path).is_some_and(|seen| seen.proof(&name.path, true).same(&going.name));
    name.find(live).map(|(path, _)| path).or_else(|| there().then(|| name.path.clone()))
}

/// 打开 `file` 这个文件（经它的哪个名字都行，只拿来认）；没有了的 None
fn open_again(file: (u64, u64), name: &Path) -> Option<std::fs::File> {
    let open = |path: &Path| {
        let there = nolinks::open_itself(path).ok()?;
        Live::of(there.as_raw_fd(), true).is_some_and(|live| live.file == file).then_some(there)
    };
    let moved = || {
        let folder = nolinks::open_itself(name.parent()?).ok()?;
        open(&path_by_id(folder.as_raw_fd(), file.1).ok()?)
    };
    open(name).or_else(moved)
}
