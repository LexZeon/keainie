// SPDX-License-Identifier: LGPL-2.1-or-later
//! 环境的门（ADR 0321）：有人正让这个环境重启、换说好重启再换的文件、跑留到登录时的安装步骤，门就关着，后来开的程序在外面等。
//!
//! 底座文件夹里的 `reboot.gate`，用到了才有，有了就一直留着（删了再建，两个人会各锁各的）。大家都看它上面的几格锁。锁跟着打开的
//! 文件走（`man 2 fcntl` 的 OFD 锁）：换成新的自己（exec）时把 fd 带过去就还拿着，人没了系统替它放，不用猜谁还在。
//!
//! - [`DOOR`]：关着门的那个拿着，从开始问各个程序走不走，一直到留到登录时的步骤都跑完、自己进了环境；
//! - [`ASKING`]：有人正在问（`ExitWindowsEx` 开的 `--end-session`）。程序叫 `ExitWindowsEx` 还没回来就已经锁上了，所以要完重启马上退的
//!   安装步骤，等着它的人也看得见（文档「GetSystemMetrics」的 SM_SHUTTINGDOWN 答的就是它）；
//! - [`WAITING`]：关门的那个正在环境外面等登录时的步骤跑完。这时再有人要重启，不用自己来当头一个：把别的都结束掉、留一句话
//!   （文件头一个字节），等着的那个看到了就从头再来。[`WORD`] 锁着才留话、才看话，留的话不会没人看到；
//! - [`ENDING`]：正在结束大家，谁都不能再进环境。问的那个都问完了才锁，锁上以后再看一遍有没有没问过的，有不肯的它就走了，
//!   锁跟着放开。停环境的（`keainie-base --stop`）只锁这一格，要重启的 [`ASKING`] 也锁着：这时来的，前一种不开了，后一种等。

use crate::shared::{held_elsewhere, ofd};
use std::fs::File;
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, RawFd};
use std::os::unix::fs::{FileExt, OpenOptionsExt};
use std::path::Path;

const FILE: &str = "reboot.gate";
const DOOR: i64 = 0;
const ASKING: i64 = 1;
const WAITING: i64 = 2;
const WORD: i64 = 3;
const ENDING: i64 = 4;

#[derive(Debug)]
pub(crate) struct Gate(File);

impl Gate {
    /// 打开，没有就建
    pub(crate) fn open(folder: &Path) -> io::Result<Gate> {
        let mut options = File::options();
        options.read(true).write(true).create(true).mode(0o600).custom_flags(libc::O_NOFOLLOW);
        options.open(folder.join(FILE)).map(Gate)
    }
    /// 有过才打开
    pub(crate) fn there(folder: &Path) -> Option<Gate> {
        File::options().read(true).write(true).custom_flags(libc::O_NOFOLLOW).open(folder.join(FILE)).ok().map(Gate)
    }

    /// 从以前的自己手里接过来的。号码上不是那个文件的不要
    pub(crate) fn taken_over(fd: RawFd, folder: &Path) -> Option<Gate> {
        use std::os::unix::fs::MetadataExt;
        // 安全：只问这个号码开着没有
        if fd < 3 || unsafe { libc::fcntl(fd, libc::F_GETFD) } == -1 {
            return None;
        }
        // 安全：开着的，exec 以前特地留给自己的（下面核对是不是那个文件）
        let file = std::mem::ManuallyDrop::new(unsafe { File::from_raw_fd(fd) });
        let (mine, there) = (file.metadata().ok()?, std::fs::metadata(folder.join(FILE)).ok()?);
        if (mine.dev(), mine.ino()) != (there.dev(), there.ino()) {
            return None;
        }
        let gate = Gate(std::mem::ManuallyDrop::into_inner(file));
        gate.pass_on(false);
        Some(gate)
    }
    /// 开别的程序时带不带过去。平常不带：带过去了，人没了锁也不放
    pub(crate) fn pass_on(&self, on: bool) {
        // 安全：自己打开的
        unsafe { libc::fcntl(self.0.as_raw_fd(), libc::F_SETFD, if on { 0 } else { libc::FD_CLOEXEC }) };
    }
    pub(crate) fn fd(&self) -> RawFd {
        self.0.as_raw_fd()
    }

    fn lock(&self, what: i64, wait: bool) -> bool {
        ofd(self.fd(), what, libc::F_WRLCK, wait).is_ok()
    }
    fn unlock(&self, what: i64) {
        let _ = ofd(self.fd(), what, libc::F_UNLCK, false);
    }
    fn held(&self, what: i64) -> bool {
        held_elsewhere(self.fd(), what, 1, libc::F_RDLCK).unwrap_or(false)
    }

    /// 关门，不等。早就是自己关着的也答 true；别人关着的 false
    pub(crate) fn close(&self) -> bool {
        self.lock(DOOR, false)
    }
    pub(crate) fn is_closed_by_another(&self) -> bool {
        self.held(DOOR)
    }

    /// 从这时起算正在问各个程序走不走；已经有人在问的答 false
    pub(crate) fn begin_asking(&self) -> bool {
        self.lock(ASKING, false)
    }
    pub(crate) fn done_asking(&self) {
        self.unlock(ASKING);
    }
    pub(crate) fn is_being_asked(&self) -> bool {
        self.held(ASKING)
    }

    /// 关着门的：去环境外面等了，要重启的不用自己来当头一个
    pub(crate) fn begin_waiting(&self) {
        self.leave_word(false);
        self.lock(WAITING, true);
    }
    /// 等完了。答等的时候有没有人要重启：有的已经把别的都结束掉、或者正在结束
    pub(crate) fn done_waiting(&self) -> bool {
        self.lock(WORD, true);
        let mut word = [0];
        let left = self.0.read_exact_at(&mut word, 0).is_ok() && word == [1];
        self.unlock(WAITING);
        self.unlock(WORD);
        left
    }
    pub(crate) fn somebody_waits(&self) -> bool {
        self.held(WAITING)
    }
    fn leave_word(&self, on: bool) {
        let _ = self.0.write_all_at(&[u8::from(on)], 0);
    }
    /// 要重启的：有人关着门在外面等的话，留话叫它来当头一个。没有人在等的答 false
    pub(crate) fn leave_it_to_the_waiting(&self) -> bool {
        self.lock(WORD, true);
        let there = self.somebody_waits();
        if there {
            self.leave_word(true);
        }
        self.unlock(WORD);
        there
    }

    /// 从这时起谁都不能再进环境，到重来的那个回来了、或者这个进程没了为止。别人正在结束大家的答 false
    pub(crate) fn begin_ending(&self) -> bool {
        self.lock(ENDING, false)
    }
    pub(crate) fn done_ending(&self) {
        self.unlock(ENDING);
    }
    /// 别人正在结束大家
    pub(crate) fn is_ending(&self) -> bool {
        self.held(ENDING)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Folder(std::path::PathBuf);
    impl Folder {
        fn new(name: &str) -> Folder {
            let folder = std::env::temp_dir().join(format!("keainie-gate-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&folder);
            std::fs::create_dir_all(&folder).unwrap();
            Folder(folder)
        }
    }
    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// 关了门的一直关着，到它没了为止；没用过的环境里没有这扇门
    #[test]
    fn the_door_stays_closed_until_the_one_who_closed_it_is_gone() {
        let folder = Folder::new("door");
        assert!(Gate::there(&folder.0).is_none());
        let first = Gate::open(&folder.0).unwrap();
        let second = Gate::there(&folder.0).unwrap();
        assert!(!second.is_closed_by_another());
        assert!(first.close() && first.close());
        assert!(!first.is_closed_by_another());
        assert!(second.is_closed_by_another() && !second.close());
        drop(first);
        assert!(!second.is_closed_by_another() && second.close());
    }

    /// 等着的人在，要重启的留话给它，它等完看得到；等完了才来的，没有人看，要自己来
    #[test]
    fn a_restart_is_left_to_the_one_waiting_outside() {
        let folder = Folder::new("word");
        let (waiting, other) = (Gate::open(&folder.0).unwrap(), Gate::open(&folder.0).unwrap());
        assert!(waiting.close());
        assert!(!other.leave_it_to_the_waiting());
        waiting.begin_waiting();
        assert!(other.somebody_waits());
        assert!(!waiting.done_waiting());
        waiting.begin_waiting();
        assert!(other.leave_it_to_the_waiting());
        assert!(waiting.done_waiting());
        assert!(!other.leave_it_to_the_waiting());
        // 上一回留的话不算到这一回
        waiting.begin_waiting();
        assert!(!waiting.done_waiting());
    }

    /// 正在结束大家的没了（有程序不肯走，它就走了；或者被杀了），别的又进得来
    #[test]
    fn nobody_comes_in_until_the_one_who_ends_them_is_gone() {
        let folder = Folder::new("ending");
        let (one, other) = (Gate::open(&folder.0).unwrap(), Gate::open(&folder.0).unwrap());
        assert!(!other.is_ending());
        one.begin_ending();
        assert!(other.is_ending() && !one.is_ending());
        one.done_ending();
        assert!(!other.is_ending());
        one.begin_ending();
        drop(one);
        assert!(!other.is_ending());
    }

    /// 同一时间只有一个人在问；自己在问的不算别人
    #[test]
    fn only_one_asks_at_a_time() {
        let folder = Folder::new("asking");
        let (one, other) = (Gate::open(&folder.0).unwrap(), Gate::open(&folder.0).unwrap());
        assert!(one.begin_asking() && !other.begin_asking());
        assert!(other.is_being_asked() && !one.is_being_asked());
        one.done_asking();
        assert!(!other.is_being_asked() && other.begin_asking());
    }

    /// 接过来的 fd 得是那个文件：环境变量里写着别的号码的不要，也不把那个号码关掉
    #[test]
    fn only_the_gate_itself_is_taken_over() {
        let folder = Folder::new("over");
        let gate = Gate::open(&folder.0).unwrap();
        assert!(gate.close());
        let copy = |fd: RawFd| unsafe { libc::fcntl(fd, libc::F_DUPFD_CLOEXEC, 10) };
        let mine = copy(gate.fd());
        drop(gate);
        // 锁还在：跟着打开的文件走
        assert!(Gate::there(&folder.0).unwrap().is_closed_by_another());
        let taken = Gate::taken_over(mine, &folder.0).unwrap();
        assert!(taken.close());
        let other = File::create(folder.0.join("other")).unwrap();
        // 真接过来了的话不能再关一次：那个号码是 other 的
        let wrong = std::mem::ManuallyDrop::new(Gate::taken_over(other.as_raw_fd(), &folder.0));
        assert!(wrong.is_none() && other.metadata().is_ok());
        assert!(Gate::taken_over(1, &folder.0).is_none() && Gate::taken_over(4000, &folder.0).is_none());
    }
}
