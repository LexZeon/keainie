// SPDX-License-Identifier: LGPL-2.1-or-later
//! 带 FILE_DELETE_ON_CLOSE 打开的文件，句柄交给了别的进程以后由谁删。
//!
//! Windows 上两个进程的句柄指着同一个文件对象（文档「DuplicateHandle」），所有的都关了才删（文档「CreateFileW」的
//! FILE_FLAG_DELETE_ON_CLOSE）。底座交过去的是 fd，两边各有一个 [`super::MacFile`]，谁也看不到对方关了没有，所以在几个进程共用的表里
//! 记一笔（[`Kind::Lent`]）：交出去的、接过来的各记自己的；关的时候先擦掉自己的，再看别人还有没有，没有了才归自己删。
//! 两边一起关，都先擦再看，至少有一边看到没人了；两边都看到的，后删的那个按身份核对名字，已经没了就什么都不删。
//! 交到一半不会没人管：交的那边等对面记好了才放手（[`crate::peer`] 的 TAKEN、开子进程时等它说装好了）。
//! 进程没来得及收尾就没了（父进程结束子进程是 SIGKILL，崩了），它记的当作没了（[`crate::shared`]）；它要是最后一个，由先关的那边删：
//! 先关的记下名字（[`leave_behind`]），自己的子进程没了、自己要结束时再看一次（[`look_again`]）。先关的也没了的，文件就留在盘上了。
//!
//! 真 Windows 2025 的答案在 tools/nt-answers/chromium/xgone.c。

use crate::shared::Kind;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, PoisonError};

/// 这个进程里交出去过的、接过来的各文件有几个
static LENT: Mutex<BTreeMap<(u64, u64), usize>> = Mutex::new(BTreeMap::new());

fn lent() -> MutexGuard<'static, BTreeMap<(u64, u64), usize>> {
    LENT.lock().unwrap_or_else(PoisonError::into_inner)
}

/// 多了一个：头一回交出去，或者接过来
pub(super) fn begin(id: (u64, u64)) {
    let mut all = lent();
    let count = all.entry(id).or_insert(0);
    *count += 1;
    if *count == 1 {
        if let Some(shared) = crate::shared::shared() {
            shared.record_add(id, Kind::Lent);
        }
    }
}

/// 关了一个：答是不是最后一个，是的话归它删
pub(super) fn end(id: (u64, u64)) -> bool {
    let mut all = lent();
    match all.get_mut(&id) {
        Some(count) if *count > 1 => {
            *count -= 1;
            false
        }
        _ => gone(&mut all, id),
    }
}

/// 这边关了、别的进程还拿着的：哪个文件，关的时候叫什么
static LEFT: Mutex<Vec<((u64, u64), PathBuf)>> = Mutex::new(Vec::new());

/// 这边关了，留给还拿着的那边删。那边关的时候删掉了的，隔一阵清一次
pub(super) fn leave_behind(id: (u64, u64), path: PathBuf) {
    let mut left = LEFT.lock().unwrap_or_else(PoisonError::into_inner);
    if left.len() >= 16 && left.len().is_power_of_two() {
        left.retain(|(id, path)| super::identity_at(path) == Some(*id));
    }
    left.push((id, path));
}

/// 有进程没了：留给别人删、现在没人拿着了的，这边删。名字上已经不是它的（那边删过了）什么都不动
pub(super) fn look_again() {
    let mut left = LEFT.lock().unwrap_or_else(PoisonError::into_inner);
    let Some(shared) = crate::shared::shared().filter(|_| !left.is_empty()) else { return };
    left.retain(|(id, path)| {
        if super::identity_at(path) != Some(*id) {
            return false;
        }
        if lent().contains_key(id) || shared.others_have(*id, Kind::Lent) {
            return true;
        }
        let _ = std::fs::remove_file(path).or_else(|_| std::fs::remove_dir(path));
        false
    });
}

/// 进程要结束了，有几个都算关了：答的同 [`end`]
pub(super) fn end_all(id: (u64, u64)) -> bool {
    gone(&mut lent(), id)
}

/// 这个进程里一个都没有了：擦掉自己的，看别的进程还有没有
fn gone(all: &mut BTreeMap<(u64, u64), usize>, id: (u64, u64)) -> bool {
    if all.remove(&id).is_none() {
        return true;
    }
    crate::shared::shared().is_none_or(|shared| {
        shared.record_remove(id, Kind::Lent);
        !shared.others_have(id, Kind::Lent)
    })
}

#[cfg(test)]
mod tests {
    use super::super::*;
    use std::path::{Path, PathBuf};

    /// 自己的文件夹里一个带 FILE_DELETE_ON_CLOSE 开着的文件
    fn leaving(test: &str) -> (PathBuf, File<MacFile>) {
        let folder = std::env::temp_dir().join(format!("keainie-lent-{}-{test}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.canonicalize().unwrap().join("x.txt");
        std::fs::write(&path, b"abc").unwrap();
        let fd = std::fs::File::open(&path).unwrap().into();
        let file = wrap_removing(fd, true, Some(path.clone()), false, None).unwrap();
        (path, file)
    }
    /// 交给别的进程、那边接好（这里是同一个进程，数的是同一张表）
    fn hand(file: &File<MacFile>, access: u32) -> File<MacFile> {
        let (fd, passed) = to_inherit(file);
        wrap_inherited(fd.try_clone_to_owned().unwrap(), passed, access).unwrap()
    }
    /// 名字在、按名字也开得了（不是正在删）
    fn there(path: &Path) -> bool {
        identity_at(path).is_some_and(|id| !is_doomed_name(id, path, 1))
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

    /// 那边只有读的权限也记得要删的是哪个名字（xgone.c 的 read_only）：把这边记着的先拿走，和真的在另一个进程里一样
    #[test]
    fn a_read_only_handle_still_knows_the_name() {
        let (path, mine) = leaving("read-only");
        let id = mine.storage().id.unwrap();
        let taken = open_files().remove(&id).unwrap();
        let theirs = hand(&mine, base_nt::file::FILE_READ_DATA);
        assert_eq!(theirs.storage().kept().unwrap().0.name, path);
        drop(theirs);
        open_files().insert(id, taken);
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
            let fd: OwnedFd = std::fs::File::open(&path).unwrap().into();
            let known = Known {
                stat: stat_of(&fd).unwrap(),
                sharing: None,
                kept: Some(keep(path.clone(), &stat_of(&fd).unwrap(), true)),
                guarded: false,
                hides_links: false,
                hung: Vec::new(),
            };
            (wrap_removing(fd, true, None, false, Some(known)).unwrap(), path)
        };
        let ((marked, marked_path), (plain, plain_path)) = (open("marked.txt"), open("plain.txt"));
        marked.storage().dispose(Dispose { delete: true, posix: false, ignore_read_only: false }).unwrap();
        let ids = [&mine, &marked, &plain].map(|file| file.storage().id.unwrap());
        finish_those(|id| ids.contains(&id));
        assert_eq!([&now, &marked_path, &plain_path].map(|path| path.exists()), [false, false, true]);
        // 收尾以后才轮到关的，不再按名字删一次
        std::fs::write(&now, b"later").unwrap();
        std::fs::write(&marked_path, b"later").unwrap();
        drop((mine, theirs, marked, plain));
        assert!(now.exists() && marked_path.exists());
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    /// 别的进程（另一张表）拿着的时候，这边关了不删；它没了（没来得及收尾）再看一次就删（xgone.c 的 killed）
    #[test]
    fn what_a_dead_process_held_goes_when_it_is_looked_at_again() {
        let (path, mine) = leaving("dead");
        let id = mine.storage().id.unwrap();
        let Some(shared) = crate::shared::shared() else { return };
        let other = shared.another();
        to_inherit(&mine);
        other.record_add(id, crate::shared::Kind::Lent);
        drop(mine);
        process_gone();
        assert!(there(&path), "别的进程还拿着");
        drop(other);
        // 别的测试线程正好在开子进程的话，那一下它也拿着这张表的锁，等它放
        for _ in 0..200 {
            process_gone();
            if !path.exists() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(!path.exists());
        std::fs::remove_dir(path.parent().unwrap()).unwrap();
    }
}
