// SPDX-License-Identifier: LGPL-2.1-or-later
//! 带 FILE_DELETE_ON_CLOSE 打开的文件，句柄交给了别的进程以后由谁删。
//!
//! Windows 上两个进程的句柄指着同一个文件对象（文档「DuplicateHandle」），所有的都关了才删（文档「CreateFileW」的
//! FILE_FLAG_DELETE_ON_CLOSE）。底座交过去的是 fd，两边各有一个 [`super::MacFile`]、各记各的账（[`super::names`]），谁也看不到
//! 对方关了没有。所以头一回交出去时给这个文件对象起一个号（[`Loan`]），交到哪都带着，拿着它的进程在几个进程共用的表里记一笔
//! （[`Kind::Lent`]）；最后一份关掉时一并核对别人还拿没拿着、有没有取消。两个进程一起关，也只让一边删。
//! 号是这一次打开的，不是文件的：同一个文件经两个名字各开一次、都交了出去，各删各的名字；没有固定文件号的盘上几个进程的账对不上
//! （[`super::names`] 的规矩 7），也不碍事。
//!
//! 交到一半不会没人管：交的那边等对面记好了才放手（[`crate::peer`] 的 TAKEN、开子进程时等它说装好了）。
//! 进程没来得及收尾就没了（父进程结束子进程是 SIGKILL，崩了），它记的当作没了（[`crate::shared`]）；它要是最后一个，由等它结束的
//! 那个进程马上替它删：先关的把名字留在共用的表里（[`crate::shared::Going`]），收子进程的时候看（[`look_again`]），赶在叫醒等它的
//! 人以前，凭留下的号和时间认名字，认不准就不动。没人等它结束的，文件留在盘上，以后谁也不再删：晚了的话，名字上可能已经是别人
//! 写的新内容，inode 还是那一个（真 Windows Server 2025 上拿着的进程一没文件就没了，后来写的是新文件，一直在）。
//!
//! 「归谁删」都在 [`super::names`] 的账的锁里算。真 Windows 2025 的答案在 tools/nt-answers/chromium/xgone.c。

use super::names::Table;
use crate::shared::{shared, Kind};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};

/// 交给过别的进程的文件对象的号：哪个进程起的（进程号，连着它什么时候起头的）、第几个
pub type Loan = (u64, u64);

/// 号记不进共用的表（表打不开、槽满了）：别的进程不知道这边还开着，接过去就会先删掉，不让接
pub(super) const NOBODY: Loan = (0, 0);

/// 起一个没用过的
pub(super) fn fresh() -> Loan {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    // 进程号会重新用：加上是什么时候起头的（秒）
    static SINCE: OnceLock<u64> = OnceLock::new();
    let now = || std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |time| time.as_secs());
    let since = *SINCE.get_or_init(now) & 0xFFFF_FFFF;
    (u64::from(std::process::id()) << 32 | since, NEXT.fetch_add(1, Ordering::Relaxed))
}

/// 起一个没用过的，压成一个数：没有固定文件号的盘上当文件的号（[`super::names`] 的规矩 7），两个进程起的也不能一样，
/// 一样的话那边删它的文件，这边的跟着没了。进程号、起头的时候、第几个要一层层打散，直接异或不行：同一秒起头、
/// 进程号挨着的两个进程（一个开另一个就是这样），这边第几个和那边第几个几乎个个都撞
pub(super) fn fresh_number() -> u64 {
    number_for(fresh())
}

fn number_for((process, nth): Loan) -> u64 {
    // splitmix64（公开的算法）：一对一，同一个进程起的一定不同
    let spread = |x: u64| {
        let x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let x = (x ^ x >> 30).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        let x = (x ^ x >> 27).wrapping_mul(0x94D0_49BB_1331_11EB);
        x ^ x >> 31
    };
    spread(spread(process) ^ nth)
}

/// 这个进程拿着的，各有几个打开
static LENT: Mutex<BTreeMap<Loan, usize>> = Mutex::new(BTreeMap::new());

fn lent() -> MutexGuard<'static, BTreeMap<Loan, usize>> {
    LENT.lock().unwrap_or_else(PoisonError::into_inner)
}

/// 多了一个：头一回交出去，或者接过来。共用的表里记不上的 false，不能算
pub(super) fn begin(loan: Loan) -> bool {
    let mut all = lent();
    if let Some(count) = all.get_mut(&loan) {
        *count += 1;
        return true;
    }
    let told = loan != NOBODY && shared().is_some_and(|shared| shared.record_add(loan, Kind::Lent));
    if told {
        all.insert(loan, 1);
    }
    told
}

/// 关了一个：只有最后关的、没取消的才删。退出时也逐个算，同一个文件对象只收一次尾。
pub(super) fn end(loan: Loan) -> bool {
    let mut all = lent();
    let Some(count) = all.get_mut(&loan) else { return false };
    if *count > 1 {
        *count -= 1;
        return false;
    }
    all.remove(&loan);
    shared().is_some_and(|shared| shared.end_loan(loan))
}

/// 别的进程还拿着
pub(super) fn elsewhere(loan: Loan) -> bool {
    shared().is_some_and(|shared| shared.others_have(loan, Kind::Lent))
}

/// Mac 进程 `pid`（`started` 那时起的）刚没了，等它结束的人还没叫醒：它最后一个拿着的、关掉时要删的，这边替它删（[`Table::remove_left`]）
pub(super) fn look_again(table: &mut Table, pid: u32, started: u64) {
    for going in shared().map(|shared| shared.orphans_of(pid, started)).unwrap_or_default() {
        table.remove_left(&going);
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::opened_to_go;
    use super::super::*;
    use std::path::{Path, PathBuf};

    /// 同一秒起头、进程号挨着的几个进程，各起几千个号，没有一个一样的
    #[test]
    fn processes_never_make_the_same_number() {
        let mut all = std::collections::BTreeSet::new();
        for process in [28104, 28105, 28106, 28112, 28360, 90001] {
            for since in [1_798_256_000, 1_798_256_001] {
                assert!((1..4000).all(|nth| all.insert(super::number_for((process << 32 | since, nth)))), "{process}");
            }
        }
        assert_ne!(super::fresh_number(), super::fresh_number());
    }

    /// 自己的文件夹里一个带 FILE_DELETE_ON_CLOSE 开着的文件
    fn leaving(test: &str) -> (PathBuf, File<MacFile>) {
        let folder = std::env::temp_dir().join(format!("keainie-lent-{}-{test}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.canonicalize().unwrap().join("x.txt");
        std::fs::write(&path, b"abc").unwrap();
        (path.clone(), open(&path))
    }
    fn open(path: &Path) -> File<MacFile> {
        opened_to_go(std::fs::File::open(path).unwrap().into(), path)
    }
    /// 交给别的进程、那边接好（这里是同一个进程，数的是同一张表）
    fn hand(file: &File<MacFile>, access: u32) -> File<MacFile> {
        let (fd, passed) = to_inherit(file);
        wrap_inherited(fd.try_clone_to_owned().unwrap(), passed, access).unwrap()
    }
    /// 装作这个进程没了，等它结束的来看
    fn i_am_gone() {
        process_gone(std::process::id(), crate::times::process_started());
    }
    /// 名字在、按名字也开得了（不是正在删）
    fn there(path: &Path) -> bool {
        path.exists() && !open_files().doomed_at(path)
    }

    /// xgone.c 的 mine_first、theirs_first、read_only、two_there、back：谁先关都不删，都关了才删
    #[test]
    fn the_last_one_to_close_deletes_it() {
        let (path, mine) = leaving("last");
        let theirs = hand(&mine, base_nt::file::FILE_READ_DATA);
        let again = hand(&mine, 0);
        drop(mine);
        assert!(there(&path), "交过去的还开着");
        let back = hand(&theirs, DELETE);
        drop(theirs);
        drop(again);
        assert!(there(&path), "又拿回来的还开着");
        drop(back);
        assert!(!path.exists(), "都关了");
        // 没交出去过的，关了就删
        let (path, only) = leaving("last");
        drop(only);
        assert!(!path.exists());
        std::fs::remove_dir(path.parent().unwrap()).unwrap();
    }

    /// 微软 DuplicateHandle：副本指向同一文件对象。第 64 类取消关时删成功的，最后关的是副本也得留下原件。
    #[test]
    fn a_full_table_cannot_lose_a_cancellation() {
        let (path, mine) = leaving("full-cancel");
        let copy = hand(&mine, DELETE);
        crate::shared::GOINGS_FULL.set(true);
        let result = mine.storage().delete_on_close(false);
        crate::shared::GOINGS_FULL.set(false);
        assert_eq!(result, Err(Status::INSUFFICIENT_RESOURCES));
        mine.storage().delete_on_close(false).unwrap();
        crate::shared::GOINGS_FULL.set(true);
        let repeated = copy.storage().delete_on_close(false);
        crate::shared::GOINGS_FULL.set(false);
        assert_eq!(repeated, Ok(()), "已经记着的不用再占一条");
        drop(mine);
        drop(copy);
        assert!(path.exists(), "重试取消后，副本关掉时原件没了");
        assert_eq!(std::fs::read(&path).unwrap(), b"abc");
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    /// 先取消，后交出去。表写不进去时沿用交接失败的办法（NOBODY），原句柄的取消仍算数。
    #[test]
    fn a_full_table_cannot_pass_on_a_cancelled_delete_as_active() {
        let (path, mine) = leaving("full-pass");
        mine.storage().delete_on_close(false).unwrap();
        crate::shared::GOINGS_FULL.set(true);
        let (fd, passed) = to_inherit(&mine);
        crate::shared::GOINGS_FULL.set(false);
        let copy = wrap_inherited(fd.try_clone_to_owned().unwrap(), passed, DELETE);
        assert_eq!(copy.err().and_then(|err| err.raw_os_error()), Some(libc::ENOMEM));
        let retry = hand(&mine, DELETE);
        drop(mine);
        drop(retry);
        assert!(path.exists(), "重试交接后，已取消删除的原件没了");
        assert_eq!(std::fs::read(&path).unwrap(), b"abc");
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    /// DuplicateHandle 共用一次打开。副本重设关时删除后，原件再交出去不能把旧决定写回去。
    /// 一起退出时和逐个关时一样，取消的原件和内容都留下。
    #[test]
    fn a_returned_copy_uses_the_last_decision_even_at_exit() {
        for exit in [false, true] {
            for restore in [false, true] {
                let (path, mine) = leaving("return");
                mine.storage().delete_on_close(false).unwrap();
                let copy = hand(&mine, DELETE);
                if restore {
                    copy.storage().delete_on_close(true).unwrap();
                }
                let back = hand(&mine, DELETE);
                let id = mine.storage().id.unwrap();
                if exit {
                    finish_now(|file| file == id);
                }
                drop((copy, back, mine));
                assert_eq!(path.exists(), !restore, "退出 {exit}，恢复删除 {restore}");
                if !restore {
                    assert_eq!(std::fs::read(&path).unwrap(), b"abc");
                }
                std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
            }
        }
    }

    /// 那边只有读的权限也记得要删的是哪个名字（xgone.c 的 read_only）：把这边记着的先拿走，和真的在另一个进程里一样
    #[test]
    fn a_read_only_handle_still_knows_the_name() {
        let (path, mine) = leaving("read-only");
        let id = mine.storage().id.unwrap();
        let (fd, passed) = to_inherit(&mine);
        let taken = open_files().take(id).unwrap();
        let fd = fd.try_clone_to_owned().unwrap();
        let theirs = wrap_inherited(fd, passed, base_nt::file::FILE_READ_DATA).unwrap();
        assert_eq!(theirs.storage().own_name().unwrap(), path);
        drop(theirs);
        open_files().put(id, taken);
        drop(mine);
        assert!(!path.exists());
        std::fs::remove_dir(path.parent().unwrap()).unwrap();
    }

    /// 中间改了名：删的是现在的名字，原来的名字上后来的文件不动（xgone.c 的 renamed）
    #[test]
    fn a_renamed_one_is_deleted_where_it_is_now() {
        let (path, mine) = leaving("renamed");
        let theirs = hand(&mine, 0);
        let now = path.with_file_name("y.txt");
        std::fs::rename(&path, &now).unwrap();
        std::fs::write(&path, b"other").unwrap();
        drop(mine);
        assert!(now.exists());
        drop(theirs);
        assert!(!now.exists() && path.exists());
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    /// 进程结束时做的。别的测试占着账的，等到轮上为止
    fn finish_now(mine: impl Fn(Id) -> bool) {
        while finish_those(&mine).is_none() {}
    }

    /// 进程没关句柄就结束（xgone.c 的 quit、killed）：带 FILE_DELETE_ON_CLOSE 的、设成了关掉时删除的都删，别的留着
    #[test]
    fn an_exit_deletes_what_closing_would_have() {
        let (path, mine) = leaving("exit");
        let theirs = hand(&mine, 0);
        let now = path.with_file_name("y.txt");
        std::fs::rename(&path, &now).unwrap();
        let open = |name: &str| {
            let path = path.with_file_name(name);
            std::fs::write(&path, b"x").unwrap();
            (wrap(std::fs::File::open(&path).unwrap().into(), true).unwrap(), path)
        };
        let ((marked, marked_path), (plain, plain_path)) = (open("marked.txt"), open("plain.txt"));
        marked.storage().dispose(Dispose { delete: true, posix: false, ignore_read_only: false }).unwrap();
        let ids = [&mine, &marked, &plain].map(|file| file.storage().id.unwrap());
        finish_now(|id| ids.contains(&id));
        assert_eq!([&now, &marked_path, &plain_path].map(|path| path.exists()), [false, false, true]);
        // 收尾以后才轮到关的，不再按名字删一次
        std::fs::write(&now, b"later").unwrap();
        std::fs::write(&marked_path, b"later").unwrap();
        drop((mine, theirs, marked, plain));
        assert!(now.exists() && marked_path.exists());
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    /// 进程没关句柄就结束，别的进程还拿着的留着，归那边删（xgone.c 的 quit）
    #[test]
    fn an_exit_leaves_what_another_process_still_holds() {
        let (path, mine) = leaving("exit-held");
        let Some(shared) = crate::shared::shared() else { return };
        let other = shared.another();
        other.record_add(to_inherit(&mine).1.leaves.unwrap(), crate::shared::Kind::Lent);
        let id = mine.storage().id.unwrap();
        finish_now(|one| one == id);
        assert!(there(&path), "别的进程还拿着");
        drop((mine, other));
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    /// 别的进程（另一张表）拿着的时候，这边关了不删；它没了（没来得及收尾）再看一次就删（xgone.c 的 killed）
    #[test]
    fn what_a_dead_process_held_goes_when_it_is_looked_at_again() {
        let (path, mine) = leaving("dead");
        let Some(shared) = crate::shared::shared() else { return };
        let other = shared.another();
        let loan = to_inherit(&mine).1.leaves.unwrap();
        other.record_add(loan, crate::shared::Kind::Lent);
        drop(mine);
        i_am_gone();
        assert!(there(&path), "别的进程还拿着");
        drop(other);
        gone_soon(&path);
        std::fs::remove_dir(path.parent().unwrap()).unwrap();
    }

    /// 同一个文件经两个名字各开一次、都交了出去：各删各的名字，互相不等
    #[test]
    fn two_names_of_one_file_go_one_by_one() {
        let (x, first) = leaving("two-names");
        let y = x.with_file_name("y.txt");
        std::fs::hard_link(&x, &y).unwrap();
        let second = open(&y);
        let (one, two) = (hand(&first, 0), hand(&second, 0));
        assert_ne!(to_inherit(&first).1.leaves, to_inherit(&second).1.leaves);
        drop((first, one));
        assert!(!x.exists() && there(&y), "经 y 开的还开着");
        drop(second);
        assert!(there(&y), "经 y 交过去的还开着");
        drop(two);
        assert!(!y.exists());
        std::fs::remove_dir(x.parent().unwrap()).unwrap();
    }

    /// 别的进程拿着、没收尾就没了的：这边只剩记下的凭据，删的只能是那个名字。改过名的找得到；名字上换了新文件的、
    /// 只剩另一个硬链接名的，什么都不删
    #[test]
    fn what_was_left_is_deleted_only_when_it_is_still_that_name() {
        let Some(shared) = crate::shared::shared() else { return };
        let left = |test: &str, change: &dyn Fn(&Path)| {
            let (path, mine) = leaving(test);
            let other = shared.another();
            other.record_add(to_inherit(&mine).1.leaves.unwrap(), crate::shared::Kind::Lent);
            drop(mine);
            change(&path);
            drop(other);
            path
        };
        let y = |path: &Path| path.with_file_name("y.txt");
        let renamed = left("left-renamed", &|path| std::fs::rename(path, y(path)).unwrap());
        let replaced = left("left-replaced", &|path| {
            std::fs::write(y(path), b"new").unwrap();
            std::fs::rename(y(path), path).unwrap();
        });
        let linked = left("left-linked", &|path| {
            std::fs::hard_link(path, y(path)).unwrap();
            std::fs::remove_file(path).unwrap();
        });
        gone_soon(&y(&renamed));
        for _ in 0..3 {
            i_am_gone();
        }
        assert_eq!(std::fs::read(&replaced).unwrap(), b"new", "名字上换了新文件");
        assert_eq!(std::fs::read(y(&linked)).unwrap(), b"abc", "剩下的是另一个名字");
        for path in [&renamed, &replaced, &linked] {
            std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
        }
    }

    /// 别的测试线程正好在开子进程的话，那一下它也拿着这张表的锁，等它放
    fn gone_soon(path: &Path) {
        for _ in 0..200 {
            i_am_gone();
            if !path.exists() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("{} 还在", path.display());
    }
}
