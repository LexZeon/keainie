// SPDX-License-Identifier: LGPL-2.1-or-later
//! Server 2025 Window/watch_delete_tree、watch_rename、watch_move_tree。程序开始监看后
//! 自己列过子目录、读开或查过属性，另一个程序删改旧文件时，即使原流编号早于起始记号也有原件可核对。
//! Apple fcntl(F_GETPATH)、fstatat(2)、lstat(2)。沿用列目录查到的状态，不另扫子树。
use super::*;
use base_nt::listing::Entry;
use base_nt::notify::MOST_RECHECKED;
use std::ffi::OsStr;
use std::os::fd::RawFd;
use std::os::unix::fs::MetadataExt;

pub(crate) struct Listing {
    path: PathBuf,
    folder: (u64, u64),
    changed: (i64, i64),
    roots: Vec<(Arc<Shared>, PathBuf)>,
    // 借目录项的原名，遇到临时稿要重列时连同这批一起丢掉。
    files: Vec<(usize, Now)>,
}

fn stable(state: &State) -> bool {
    !state.closed
        && !state.gone
        && state.next.is_none()
        && state.before.is_empty()
        && state.started.elapsed() <= FLAGS_LAST
}

fn learning(state: &State) -> bool {
    stable(state) && state.watcher.can_learn_from_listing()
}

impl Listing {
    pub(crate) fn start(fd: RawFd, stat: &libc::stat) -> Option<Self> {
        let folder = (stat.st_dev as u64, stat.st_ino);
        let recent = recent_on(folder.0);
        if recent.is_empty() {
            return None;
        }
        let path = crate::files::fd_path(fd).ok()?;
        let mut roots = Vec::new();
        for shared in recent {
            let state = shared.lock();
            let Ok(rest) = path.strip_prefix(&state.root) else { continue };
            if learning(&state) && rest.to_str().is_some_and(|s| !s.is_empty() && !s.contains('\\')) {
                roots.push((shared.clone(), state.root.clone()));
            }
        }
        let changed = (stat.st_ctime, stat.st_ctime_nsec);
        (!roots.is_empty()).then(|| Self { path, folder, changed, roots, files: Vec::new() })
    }

    pub(crate) fn observe(&mut self, index: usize, name: &OsStr, s: &libc::stat) {
        if self.files.len() >= MOST_RECHECKED
            || s.st_mode & libc::S_IFMT != libc::S_IFREG
            || s.st_dev as u64 != self.folder.0
            || s.st_nlink != 1
            || name.to_str().is_none_or(|n| n.contains('\\'))
            || crate::files::is_aside(name)
        {
            return;
        }
        self.files.push((index, observed(s)));
    }

    pub(crate) fn finish(self, fd: RawFd, entries: &[Entry]) {
        // Swap/list、Window/watch_moved。列的是打开的目录，不能记到后来占用原路径的目录上。
        if self.files.is_empty()
            || crate::files::fd_path(fd).as_ref().ok() != Some(&self.path)
            || !self
                .path
                .symlink_metadata()
                .is_ok_and(|m| (m.dev(), m.ino()) == self.folder && (m.ctime(), m.ctime_nsec()) == self.changed)
        {
            return;
        }
        for (shared, root) in self.roots {
            if !root.symlink_metadata().is_ok_and(|m| (m.dev(), m.ino()) == shared.id) {
                continue;
            }
            let Ok(rest) = self.path.strip_prefix(&root) else { continue };
            let mut name = windows_name(rest);
            name.push(u16::from(b'\\'));
            let prefix = name.len();
            let mut state = shared.lock();
            if state.root != root || !learning(&state) {
                continue;
            }
            for &(at, now) in &self.files {
                let Some(entry) = entries.get(at) else { continue };
                name.truncate(prefix);
                name.extend_from_slice(&entry.name);
                state.watcher.saw_listed_file(&name, now);
            }
        }
    }
}

// 和 file_state 同样按纳秒比。程序看到的 FILETIME 已舍入，还可能是另外设的。
fn time(sec: i64, ns: i64) -> i128 {
    i128::from(sec) * 1_000_000_000 + i128::from(ns)
}

fn observed(s: &libc::stat) -> Now {
    Now {
        id: s.st_ino,
        size: s.st_size as u64,
        links: u64::from(s.st_nlink),
        mode: u32::from(s.st_mode),
        written: time(s.st_mtime, s.st_mtime_nsec),
        accessed: time(s.st_atime, s.st_atime_nsec),
        created: time(s.st_birthtime, s.st_birthtime_nsec).max(0),
        changed: time(s.st_ctime, s.st_ctime_nsec),
    }
}

/// Window/watch_delete_tree、watch_rename、watch_stale。Apple F_GETPATH、getattrlistat(2)
/// 给的是当时的路径，fstatat(2) 再核对沿途没换成链接、仍是那个文件、根也没有换人。
/// 只在有候选监看时求盘上的路径，重叠的监看共用一次结果。求路径和查盘时都不拿监看锁。
pub(crate) fn looked_up(stat: &libc::stat, resolve: impl FnOnce() -> Option<PathBuf>) {
    use crate::files::Metadata;
    let disk = stat.st_dev as u64;
    let mut recent = recent_on(disk);
    if recent.is_empty() {
        return;
    }
    let changed = time(stat.st_ctime, stat.st_ctime_nsec);
    recent.retain(|shared| {
        let state = shared.lock();
        stable(&state) && state.watcher.needs_lookup(stat.st_ino, changed)
    });
    if recent.is_empty() {
        return;
    }
    let Some(path) = resolve() else { return };
    if path.file_name().is_none_or(crate::files::is_aside) {
        return;
    }
    let seen = std::cell::OnceCell::new();
    for shared in recent {
        let (root, name) = {
            let state = shared.lock();
            let Ok(rest) = path.strip_prefix(&state.root) else { continue };
            if rest.parent().is_none_or(|p| p.as_os_str().is_empty()) || rest.to_str().is_none_or(|s| s.contains('\\'))
            {
                continue;
            }
            (state.root.clone(), windows_name(rest))
        };
        let Some(meta) = seen.get_or_init(|| Metadata::direct(&path).ok()) else { return };
        if !meta.is_file() || meta.file() != (disk, stat.st_ino) || meta.nlink() != 1 {
            return;
        }
        if !Metadata::direct(&root).is_ok_and(|m| m.file() == shared.id) {
            continue;
        }
        let mut state = shared.lock();
        if state.root == root && stable(&state) {
            state.watcher.saw_lookup(name, observed(&meta.0));
        }
    }
}
