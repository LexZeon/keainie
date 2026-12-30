// SPDX-License-Identifier: LGPL-2.1-or-later
//! 哪个进程有哪个名字的管道：几个底座进程共用的一小张表。
//!
//! 真 Windows 上管道的名字整个系统一份（文档「Named Pipes」「Pipe Names」）：一个进程建，别的进程按名字连。底座每个 Windows 进程是一个
//! Mac 进程，各有各的实例；这张表只记「名字的散列、进程号」，是不是真有、连不连得上去问那个进程（[`crate::peer`]），
//! 所以散列碰上了、进程没了还没清，都只是多问一次。
//!
//! 一项 8 个字节，低 20 位是 Mac 的进程号（最大 99998），高 44 位是散列，0 是空的。从散列说的地方起往后找 [`PROBE`] 项里的空位，
//! 找也只找这么多：建一个管道、开一个没有的名字，都只看几百个字节。放不下的别的进程就看不到，出一声。
//! 不用锁：放一项、去掉一项都是一次原子的比较交换。

use std::sync::atomic::{AtomicU64, Ordering};

const SLOTS: usize = 4096;
const PROBE: usize = 64;
const PROCESS_BITS: u32 = 20;

pub(super) struct Table {
    slots: &'static [AtomicU64],
}

/// 这个进程占着的一项，放手就去掉
#[derive(Debug)]
pub(super) struct Claim {
    slot: &'static AtomicU64,
    value: u64,
}

impl Drop for Claim {
    fn drop(&mut self) {
        let _ = self.slot.compare_exchange(self.value, 0, Ordering::AcqRel, Ordering::Relaxed);
    }
}

/// 名字的散列（FNV-1a，64 位）。`name` 已经换成大写
fn hash(name: &[u16]) -> u64 {
    name.iter()
        .flat_map(|unit| unit.to_le_bytes())
        .fold(0xcbf2_9ce4_8422_2325u64, |hash, byte| (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3))
}

impl Table {
    /// 真的那张：在底座文件夹里，每个进程映射同一个文件。打不开就没有，只看得到自己的。单元测试不碰用户的文件夹
    pub(super) fn shared() -> Option<&'static Table> {
        #[cfg(any(test, not(target_arch = "x86_64")))]
        return None;
        #[cfg(all(not(test), target_arch = "x86_64"))]
        {
            static TABLE: std::sync::OnceLock<Option<Table>> = std::sync::OnceLock::new();
            TABLE
                .get_or_init(|| {
                    let folder = crate::base_folder_from(|name| std::env::var_os(name))?;
                    let _ = std::fs::create_dir_all(&folder);
                    Table::open(&folder.join("pipe-names-1"))
                        .inspect_err(|error| {
                            if crate::verbose() {
                                eprintln!("底座：管道的名字表打不开（{error}），别的进程看不到这边的管道");
                            }
                        })
                        .ok()
                })
                .as_ref()
        }
    }

    #[cfg(any(test, target_arch = "x86_64"))]
    #[cfg_attr(test, allow(dead_code))]
    fn open(path: &std::path::Path) -> std::io::Result<Table> {
        use std::os::fd::AsRawFd;
        use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
        let size = SLOTS * size_of::<AtomicU64>();
        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(path)?;
        // man 2 fstat：只初始化自己的空表，不改链接过来或长度不对的文件。
        let m = file.metadata()?;
        if !m.is_file()
            || m.uid() != unsafe { libc::geteuid() }
            || m.nlink() != 1
            || (m.len() != 0 && m.len() != size as u64)
        {
            return Err(std::io::ErrorKind::InvalidData.into());
        }
        if m.len() == 0 {
            file.set_len(size as u64)?;
        }
        let (rights, how) = (libc::PROT_READ | libc::PROT_WRITE, libc::MAP_SHARED);
        // 安全：映射整个文件，一直不放；fd 可以关，映射还在
        let base = unsafe { libc::mmap(std::ptr::null_mut(), size, rights, how, file.as_raw_fd(), 0) };
        if base == libc::MAP_FAILED {
            return Err(std::io::Error::last_os_error());
        }
        // 安全：刚映射的，按页对齐，长度正好，以后只用原子操作碰
        let slots = unsafe { std::slice::from_raw_parts(base.cast(), SLOTS) };
        Ok(Table { slots })
    }

    /// 把已经不在的进程占着的格子都还回来。环境里头一个程序开门时做一回，别的进程不做。
    #[cfg(any(test, target_arch = "x86_64"))]
    pub(super) fn sweep_all(&self) {
        self.slots.iter().for_each(sweep);
    }

    fn near(&self, hash: u64) -> impl Iterator<Item = &'static AtomicU64> {
        let slots = self.slots;
        (0..PROBE).map(move |i| &slots[(hash as usize).wrapping_add(i) % SLOTS])
    }

    /// 说这个进程有这个名字
    pub(super) fn claim(&self, name: &[u16], process: u32) -> Option<Claim> {
        let hash = hash(name);
        let value = hash << PROCESS_BITS | u64::from(process);
        let free = |slot: &&'static AtomicU64| {
            slot.load(Ordering::Relaxed) == 0
                && slot.compare_exchange(0, value, Ordering::AcqRel, Ordering::Relaxed).is_ok()
        };
        let slot = self.near(hash).find(free).or_else(|| {
            // 都占着：被强行结束的进程来不及去掉的，清一遍再找
            self.near(hash).for_each(sweep);
            self.near(hash).find(free)
        });
        if slot.is_none() && crate::verbose() {
            eprintln!("底座：管道的名字表这一段满了，别的进程看不到这个名字");
        }
        slot.map(|slot| Claim { slot, value })
    }

    /// 别的哪些进程（说自己）有这个名字
    pub(super) fn owners(&self, name: &[u16], me: u32) -> Vec<u32> {
        let hash = hash(name);
        let mut found = Vec::new();
        for slot in self.near(hash) {
            let value = slot.load(Ordering::Acquire);
            if value == 0 || value >> PROCESS_BITS != hash << PROCESS_BITS >> PROCESS_BITS {
                continue;
            }
            let process = value as u32 & ((1 << PROCESS_BITS) - 1);
            if process != me && !found.contains(&process) {
                found.push(process);
            }
        }
        found
    }
}

/// 没有这个 Mac 进程了。结束了、还没人收尸的算还在
pub(super) fn is_gone(process: u32) -> bool {
    // 安全：信号 0 只问在不在
    let answer = unsafe { libc::kill(process as libc::pid_t, 0) };
    answer == -1 && std::io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH)
}

/// 进程没了的那一项清掉
fn sweep(slot: &'static AtomicU64) {
    let value = slot.load(Ordering::Acquire);
    if value != 0 && is_gone(value as u32 & ((1 << PROCESS_BITS) - 1)) {
        let _ = slot.compare_exchange(value, 0, Ordering::AcqRel, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // man 2 kill：重开表时已经消失的进程不占位置，不必等到同一段全满。
    #[test]
    fn reopen_sweeps_only_dead_pipe_names() -> std::io::Result<()> {
        let path = std::env::temp_dir().join(format!("pipe-reopen-{}", std::process::id()));
        let one = Table::open(&path)?;
        let me = std::process::id();
        let _alive = one.claim(&wide("A"), me);
        let _gone = one.claim(&wide("A"), 999_999);
        let two = Table::open(&path)?;
        two.sweep_all();
        std::fs::remove_file(path)?;
        assert_eq!(two.owners(&wide("A"), 0), [me]);
        Ok(())
    }

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().collect()
    }

    #[test]
    fn another_process_finds_the_name_until_it_is_let_go() {
        let folder = std::env::temp_dir().join(format!("keainie-names-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("table");
        // 两张映射当两个进程
        let (one, two) = (Table::open(&path).unwrap(), Table::open(&path).unwrap());
        let claim = one.claim(&wide("A"), 11).unwrap();
        let again = two.claim(&wide("A"), 12).unwrap();
        assert_eq!(two.owners(&wide("A"), 12), [11]);
        assert_eq!(one.owners(&wide("A"), 11), [12]);
        assert_eq!(one.owners(&wide("A"), 13), [11, 12]);
        assert!(one.owners(&wide("B"), 13).is_empty());
        drop(claim);
        assert_eq!(two.owners(&wide("A"), 13), [12]);
        drop(again);
        assert!(one.owners(&wide("A"), 13).is_empty());
        // 一段满了：在的不动，没了的进程（进程号大过系统会给的）清掉
        let mine = std::process::id();
        let full: Vec<Claim> = (0..PROBE).map(|_| one.claim(&wide("C"), mine).unwrap()).collect();
        assert!(one.claim(&wide("C"), mine).is_none());
        drop(full);
        let gone: Vec<Claim> = (0..PROBE).map(|_| one.claim(&wide("C"), 999_999).unwrap()).collect();
        assert!(two.claim(&wide("C"), mine).is_some());
        drop(gone);
        std::fs::remove_file(&path).unwrap();
        std::fs::remove_dir(&folder).unwrap();
    }
}
