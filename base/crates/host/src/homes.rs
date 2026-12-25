// SPDX-License-Identifier: LGPL-2.1-or-later
//! 映像（exe、dll）放在哪，几个底座进程用同一张小表。
//!
//! 真 Windows 上映像放哪是映像自己的事：头一次用到时定下来，那以后每个进程都一样，开进程以前先占了多少内存都不管
//! （tools/nt-answers/firefox/imgbase.c）。程序靠这个：拿自己的 ntdll 函数地址去读、去改刚开的子进程，在别的进程里从 LoadLibraryW
//! 起一条线程。以前底座每个进程各挑各的，看 Mac 那一刻哪儿空，父子两个的 ntdll 有时差 64 KB。
//!
//! 表在底座文件夹里，每个进程映射同一个文件（和 [`crate::shared`] 一样），一项两个字：哪个文件（散列）、放在哪。
//! 头一个用到的进程从 [`ROOM`] 里接着上一个往后拿一段。一个挨一个放是量出来的：照散列散开放，跨 dll 的短调用
//! 多花 0 到 15% 的指令，看散列的运气（猜是 Rosetta 找跳转目标的表撞了，没查证）；挨着放的没量出多花。
//!
//! 重启以后表还在，照用。拿着表的进程都锁着它（`man 2 flock`，共享的）；没有别人时，快满了就清空重来。
//! 打不开、满了：答没有，照以前那样各挑各的。

use std::io;
use std::ops::Range;
use std::os::fd::AsRawFd;
use std::os::unix::fs::OpenOptionsExt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::OnceLock;

/// 能挪的 64 位映像放在这一段里，24 GB。真 Windows 上也在 0x7ff0_0000_0000 往上（`IB/high`）；
/// Mac 的主线程的栈、系统库从 0x7ff7_0000_0000 往上，`mmap` 自己挑地方从低处挑。Mac 的 `malloc` 每个进程随机挑一处，
/// 从 0x7f80_0000_0000 到 0x7ff8_0000_0000 都有：大约一千个进程里有一个正好压在 ntdll 上（2026-12-24 量的，5400 个里 6 个），
/// 那个进程的只好放到别处（BACKLOG B136）
const ROOM: Range<u64> = 0x7ff0_0000_0000..0x7ff6_0000_0000;
const GRANULARITY: u64 = base_nt::space::GRANULARITY;

/// 表里最多几项。运行时有七百来个 dll，换几次版本也够
const ENTRIES: usize = 4096;
/// 这么多项以后，没有别人在用时清空
const CROWDED: u64 = ENTRIES as u64 / 4 * 3;
/// 从散列到的那一项往后最多看几项
const PROBES: usize = 64;
/// 头两个字：拿到哪了（离 [`ROOM`] 开头多远）、有几项；后面一项两个字
const WORDS: usize = 2 + 2 * ENTRIES;

struct Homes {
    words: &'static [AtomicU64],
    /// 锁着表，进程没了 Mac 放开
    _file: std::fs::File,
}

/// `identity` 这个文件的映像放在哪，要 `size` 字节的地方。只管哪个地址，占不占得到是程序内存的事（[`base_nt::space`]）
pub(crate) fn place(identity: &[i64], size: u64) -> Option<u64> {
    static HOMES: OnceLock<Option<Homes>> = OnceLock::new();
    let homes = HOMES.get_or_init(|| {
        let folder = crate::base_folder_from(|name| std::env::var_os(name))?;
        let opened = std::fs::create_dir_all(&folder).and_then(|()| open(&folder.join("image-places-2")));
        let told = |error: &io::Error| {
            if crate::verbose() {
                eprintln!("映像放在哪的表打不开（{error}），这个进程自己挑");
            }
        };
        opened.inspect_err(told).ok()
    });
    place_in(homes.as_ref()?.words, key_of(identity), size)
}

fn open(path: &std::path::Path) -> io::Result<Homes> {
    let mut options = std::fs::OpenOptions::new();
    let file = options.read(true).write(true).create(true).mode(0o600).custom_flags(libc::O_NOFOLLOW).open(path)?;
    let lock = |how| {
        // 安全：只锁自己打开的文件
        if unsafe { libc::flock(file.as_raw_fd(), how) } == 0 {
            Ok(())
        } else {
            Err(io::Error::last_os_error())
        }
    };
    let alone = lock(libc::LOCK_EX | libc::LOCK_NB).is_ok();
    file.set_len((WORDS * 8) as u64)?;
    // 安全：映射刚定好大小的文件，不挑地方；一直留到进程结束
    let at = unsafe {
        let both = libc::PROT_READ | libc::PROT_WRITE;
        libc::mmap(std::ptr::null_mut(), WORDS * 8, both, libc::MAP_SHARED, file.as_raw_fd(), 0)
    };
    if at == libc::MAP_FAILED {
        return Err(io::Error::last_os_error());
    }
    // 安全：上面映射的 WORDS 个字，按页对齐，几个进程都只用原子操作碰
    let words = unsafe { std::slice::from_raw_parts(at.cast::<AtomicU64>(), WORDS) };
    if alone {
        if words[1].load(Ordering::Relaxed) >= CROWDED {
            words.iter().for_each(|word| word.store(0, Ordering::Relaxed));
        }
        if let Some(folder) = path.parent() {
            crate::prepared::tidy(folder);
        }
    }
    // 从独占换成共享；别人正独占着清表的等它清完
    lock(libc::LOCK_SH)?;
    Ok(Homes { words, _file: file })
}

/// 文件的散列，每个进程算出来要一样。0 留给空着的项
fn key_of(identity: &[i64]) -> u64 {
    let bytes = identity.iter().flat_map(|n| n.to_le_bytes());
    let hash = bytes.fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3));
    // 低位也搅匀：上面的乘法只往高位传
    (hash ^ hash >> 32).wrapping_mul(0x9e37_79b9_7f4a_7c15).max(1)
}

fn place_in(words: &[AtomicU64], key: u64, size: u64) -> Option<u64> {
    let (head, entries) = words.split_at(2);
    let first = (key >> 32) as usize % ENTRIES;
    let entry = (0..PROBES).map(|i| (first + i) % ENTRIES * 2).find(|&at| {
        match entries[at].compare_exchange(0, key, Ordering::Relaxed, Ordering::Relaxed) {
            Ok(_) => {
                head[1].fetch_add(1, Ordering::Relaxed);
                true
            }
            Err(found) => found == key,
        }
    })?;
    let place = &entries[entry + 1];
    // 还没定的自己定：几个进程一起来的，先写上的算，别的那一段地址就空着。占了名字没来得及写的进程没了也不碍事
    let at = match place.load(Ordering::Relaxed) {
        0 => {
            let offset = head[0].fetch_add(size.checked_next_multiple_of(GRANULARITY)?, Ordering::Relaxed);
            let at = ROOM.start.checked_add(offset).filter(|at| *at < ROOM.end)?;
            place.compare_exchange(0, at, Ordering::Relaxed, Ordering::Relaxed).err().unwrap_or(at)
        }
        at => at,
    };
    // 表是盘上的文件，里面的数不能信
    let fits = at.is_multiple_of(GRANULARITY) && ROOM.contains(&at) && size <= ROOM.end - at;
    fits.then_some(at)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table() -> Vec<AtomicU64> {
        std::iter::repeat_with(AtomicU64::default).take(WORDS).collect()
    }

    #[test]
    fn every_process_gets_the_same_place_one_after_another() {
        let words = table();
        let (a, b, c) = (key_of(&[1, 2]), key_of(&[1, 3]), key_of(&[2, 1]));
        assert!(a != b && b != c && a != c);
        assert_eq!(place_in(&words, a, 0x12_3456), Some(ROOM.start));
        assert_eq!(place_in(&words, b, 0x1000), Some(ROOM.start + 0x13_0000), "挨着上一个，64 KB 对齐");
        assert_eq!(place_in(&words, c, 0x1000), Some(ROOM.start + 0x14_0000));
        assert_eq!(place_in(&words, a, 0x12_3456), Some(ROOM.start), "再问还是它");
        assert_eq!(words[1].load(Ordering::Relaxed), 3);
    }

    /// 占了名字还没写放在哪就没了的，下一个来问的补上
    #[test]
    fn a_half_written_entry_is_finished_by_the_next() {
        let words = table();
        let key = key_of(&[7]);
        words[2 + 2 * ((key >> 32) as usize % ENTRIES)].store(key, Ordering::Relaxed);
        assert_eq!(place_in(&words, key, 0x1000), Some(ROOM.start));
        assert_eq!(place_in(&words, key, 0x1000), Some(ROOM.start));
    }

    /// 表里的数乱了、地方用完了、项满了，都答没有，不给坏地址
    #[test]
    fn bad_tables_give_no_place() {
        let key = key_of(&[7]);
        for bad in [1, ROOM.start + 1, ROOM.start - GRANULARITY, ROOM.end, ROOM.end - GRANULARITY, u64::MAX] {
            let words = table();
            assert_eq!(place_in(&words, key, 0x1000), Some(ROOM.start));
            words[3 + 2 * ((key >> 32) as usize % ENTRIES)].store(bad, Ordering::Relaxed);
            assert_eq!(place_in(&words, key, 0x2_0000), None, "{bad:#x}");
        }
        for used in [ROOM.end - ROOM.start, u64::MAX - 0xffff] {
            let words = table();
            words[0].store(used, Ordering::Relaxed);
            assert_eq!(place_in(&words, key, 0x1000), None, "{used:#x}");
        }
        let words = table();
        words[2..].iter().for_each(|word| word.store(5, Ordering::Relaxed));
        assert_eq!(place_in(&words, key, 0x1000), None);
    }

    /// 挤了的表：还有别人用着不清，没有别人了才清空
    #[test]
    fn a_crowded_table_starts_over_when_nobody_uses_it() {
        let path = std::env::temp_dir().join(format!("keainie-homes-{}", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let first = open(&path).unwrap();
        let at = place_in(first.words, key_of(&[1]), 0x1_0000).unwrap();
        assert_eq!(place_in(first.words, key_of(&[2]), 0x1_0000), Some(at + 0x1_0000));
        first.words[1].store(CROWDED, Ordering::Relaxed);
        let second = open(&path).unwrap();
        assert_eq!(place_in(second.words, key_of(&[2]), 0x1_0000), Some(at + 0x1_0000), "还有人用着");
        drop((first, second));
        let third = open(&path).unwrap();
        assert_eq!(third.words[1].load(Ordering::Relaxed), 0);
        assert_eq!(place_in(third.words, key_of(&[2]), 0x1_0000), Some(at), "从头来过");
        std::fs::remove_file(&path).unwrap();
    }
}
