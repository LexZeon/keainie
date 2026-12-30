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
//! 只能放在 2 GB 以下的（32 位的 dll）另有一张表，用到的进程才打开：真 Windows 也是每个进程一样，都在 0x5000_0000 到 0x7800_0000，
//! 从高往低一个挨一个（tools/nt-answers/homes32/homes32.c 的 `dlls_in_room`、`own_order`），下面留出一大片整的给程序。
//!
//! 重启以后表还在，照用。拿着表的进程都锁着它（`man 2 flock`，共享的）；没有别人时，快满了就清空重来。
//! 表或地址段用完了：按映像的散列挑候选。打不开或那一处在某个进程里有人占着，那个进程自己另挑。

use std::io;
use std::ops::Range;
use std::os::fd::AsRawFd;
use std::os::unix::fs::OpenOptionsExt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::OnceLock;

/// 一张表：哪个文件，管哪一段地址
struct Area {
    file: &'static str,
    room: Range<u64>,
    /// 从高往低放
    down: bool,
    /// 用掉这么多字节以后，没有别人在用时清空
    crowded: u64,
    /// 打开它、又没有别人时，顺手收拾共用的映像（[`crate::prepared::tidy`]）
    tidies: bool,
}

const GRANULARITY: u64 = base_nt::space::GRANULARITY;

/// 能挪的 64 位映像放在这一段里，24 GB。真 Windows 上也在 0x7ff0_0000_0000 往上（`IB/high`）；
/// Mac 的主线程的栈、系统库从 0x7ff7_0000_0000 往上，`mmap` 自己挑地方从低处挑。Mac 的 `malloc` 每个进程随机挑一处，
/// 从 0x7f80_0000_0000 到 0x7ff8_0000_0000 都有：大约六百个进程里有一个正好压在 ntdll 上（2026-12-30 量的，3000 个里 5 个），
/// 壳看见了就重开自己一次（main.rs 的 `again`）
const HIGH: Area = Area {
    file: "image-places-2",
    room: 0x7ff0_0000_0000..0x7ff6_0000_0000,
    down: false,
    crowded: 18 << 30,
    tidies: true,
};
/// 只能放在低处的，512 MB。运行时里 32 位的一共 204 MB。用过 256 MB 就算挤了：越往下放，留给程序的那一整片越小，
/// 趁没人用时清空，正用着的又挨着放回最上面。
///
/// 比真 Windows 的顶低 128 MB，是量出来的：同一组 dll 换着地方放，只要有代码在 0x7000_0000 以上，Rosetta 在每个进程里就多占
/// 0.9 MB（2026-12-24 macOS 27.2，十二个 dll 的程序；从 0x7000_0000 往下、从 0x5000_0000 往上都不多。为什么没查证）
const LOW: Area =
    Area { file: "image-places-low-1", room: 0x5000_0000..0x7000_0000, down: true, crowded: 256 << 20, tidies: false };

/// 表里最多几项。运行时有七百来个 dll，换几次版本也够
const ENTRIES: usize = 4096;
/// 这么多项以后，没有别人在用时清空
const CROWDED: u64 = ENTRIES as u64 / 4 * 3;
/// 头两个字：用掉了多少字节（从 [`Area::room`] 的一头起）、有几项；后面一项两个字
const WORDS: usize = 2 + 2 * ENTRIES;

struct Homes {
    words: &'static [AtomicU64],
    /// 锁着表，进程没了 Mac 放开
    _file: std::fs::File,
}

/// `identity` 这个文件的映像放在哪，要 `size` 字节的地方；`low` 的在 2 GB 以下。
/// 只管哪个地址，占不占得到是程序内存的事（[`base_nt::space`]）
pub(crate) fn place(identity: &[i64], size: u64, low: bool) -> Option<u64> {
    static HOMES: [OnceLock<Option<Homes>>; 2] = [const { OnceLock::new() }; 2];
    let area = if low { &LOW } else { &HIGH };
    let homes = HOMES[usize::from(low)].get_or_init(|| {
        let folder = crate::base_folder_from(|name| std::env::var_os(name))?;
        let opened = std::fs::create_dir_all(&folder).and_then(|()| open(&folder.join(area.file), area));
        let told = |error: &io::Error| {
            if crate::verbose() {
                eprintln!("映像放在哪的表打不开（{error}），这个进程自己挑");
            }
        };
        opened.inspect_err(told).ok()
    });
    choice(homes.as_ref()?.words, key_of(identity), size, area)
}

fn open(path: &std::path::Path, area: &Area) -> io::Result<Homes> {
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
        if words[0].load(Ordering::Relaxed) >= area.crowded || words[1].load(Ordering::Relaxed) >= CROWDED {
            words.iter().for_each(|word| word.store(0, Ordering::Relaxed));
        }
        if let Some(folder) = path.parent().filter(|_| area.tidies) {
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

/// imgbase.c、homes32.c：各进程先试同一处。表或地方用完又不能清时，
/// 从原来那段里挑一个装得下的候选，不动已有的项。和表里的地址一样，只是建议，
/// 真占用还得过 Space 的检查，压着本进程别的映像时照旧另挑。
fn choice(words: &[AtomicU64], key: u64, size: u64, area: &Area) -> Option<u64> {
    place_in(words, key, size, area).or_else(|| {
        let room = area.room.end - area.room.start;
        let left = room.checked_sub(size.max(1))?;
        let used = words[0].load(Ordering::Relaxed);
        let count = words[1].load(Ordering::Relaxed);
        if used > room || count > ENTRIES as u64 || (used <= left && count < ENTRIES as u64) {
            return None;
        }
        Some(area.room.start + key % (left / GRANULARITY + 1) * GRANULARITY)
    })
}

fn place_in(words: &[AtomicU64], key: u64, size: u64, area: &Area) -> Option<u64> {
    let room = &area.room;
    let (head, entries) = words.split_at(2);
    let first = (key >> 32) as usize % ENTRIES;
    // 常见的是第一格就有，直接读。和下面一样先核对文件里的地址。
    let head_at = first * 2;
    if entries[head_at].load(Ordering::Relaxed) == key {
        let at = entries[head_at + 1].load(Ordering::Relaxed);
        if at != 0 {
            return valid(at, size, room);
        }
    }
    // 只要还有位置就继续找。已经有主的格子只读，免得多个进程每次都争写同一页。
    let entry = (0..ENTRIES).map(|i| (first + i) % ENTRIES * 2).find(|&at| {
        let found = entries[at].load(Ordering::Relaxed);
        if found != 0 {
            return found == key;
        }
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
            let size = size.checked_next_multiple_of(GRANULARITY)?;
            let mut used = head[0].load(Ordering::Relaxed);
            loop {
                // 放不下的不动它：后面小的还放得下
                let more = used.checked_add(size).filter(|more| *more <= room.end - room.start)?;
                match head[0].compare_exchange(used, more, Ordering::Relaxed, Ordering::Relaxed) {
                    Ok(_) => break,
                    Err(now) => used = now,
                }
            }
            let at = if area.down { room.end - used - size } else { room.start + used };
            place.compare_exchange(0, at, Ordering::Relaxed, Ordering::Relaxed).err().unwrap_or(at)
        }
        at => at,
    };
    valid(at, size, room)
}

fn valid(at: u64, size: u64, room: &Range<u64>) -> Option<u64> {
    // 表是盘上的文件，里面的数不能信
    let fits = at.is_multiple_of(GRANULARITY) && room.contains(&at) && size <= room.end - at;
    fits.then_some(at)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table() -> Vec<AtomicU64> {
        std::iter::repeat_with(AtomicU64::default).take(WORDS).collect()
    }

    // imgbase.c、homes32.c：同一个映像换一个进程还是同一个地方。故意让前 64 项撞在一起。
    #[test]
    fn b144_collisions_do_not_split_processes() {
        let words = table();
        for key in 1..=100 {
            let wanted = Some(HIGH.room.start + (key - 1) * GRANULARITY);
            assert_eq!(place_in(&words, key, GRANULARITY, &HIGH), wanted);
            assert_eq!(place_in(&words, key, GRANULARITY, &HIGH), wanted);
        }
    }

    #[test]
    #[ignore = "只量时间"]
    fn b144_image_cost() {
        let words = table();
        for key in 0..1000 {
            place_in(&words, key_of(&[key]), GRANULARITY, &HIGH);
        }
        for _ in 0..7 {
            let start = std::time::Instant::now();
            for key in (0..1000).cycle().take(100000) {
                std::hint::black_box(choice(&words, key_of(&[key]), GRANULARITY, &HIGH));
            }
            eprintln!("查十万次 {:?}", start.elapsed());
        }
    }

    // 还有别的进程拿着表，不能清。最后一格和整段地址都用过了也有一致的候选。
    #[test]
    fn b144_full_table_still_has_a_shared_choice() {
        for area in [&HIGH, &LOW] {
            let words = table();
            let key = key_of(&[3, 4]);
            let size = 2 * GRANULARITY + 1;
            for full in [true, false] {
                words[0].store(if full { 0 } else { area.room.end - area.room.start }, Ordering::Relaxed);
                words[1].store(if full { ENTRIES as u64 } else { 0 }, Ordering::Relaxed);
                for entry in words[2..].as_chunks::<2>().0 {
                    entry[0].store(if full { 7 } else { 0 }, Ordering::Relaxed);
                }
                let first = choice(&words, key, size, area);
                assert!(first
                    .is_some_and(|at| area.room.contains(&at) && at % GRANULARITY == 0 && at + size <= area.room.end));
                assert_eq!(choice(&words, key, size, area), first);
                assert_eq!(choice(&words, key, u64::MAX, area), None);
                assert_eq!(choice(&words, key, area.room.end - area.room.start + 1, area), None);
            }
        }
    }

    #[test]
    fn every_process_gets_the_same_place_one_after_another() {
        let (a, b, c) = (key_of(&[1, 2]), key_of(&[1, 3]), key_of(&[2, 1]));
        assert!(a != b && b != c && a != c);
        let (high, low) = (HIGH.room.start, LOW.room.end);
        for (area, at) in [
            (&HIGH, [high, high + 0x13_0000, high + 0x14_0000]),
            // 从高往低（homes32.c 的 `own_order`）
            (&LOW, [low - 0x13_0000, low - 0x14_0000, low - 0x15_0000]),
        ] {
            let words = table();
            assert_eq!(place_in(&words, a, 0x12_3456, area), Some(at[0]));
            assert_eq!(place_in(&words, b, 0x1000, area), Some(at[1]), "挨着上一个，64 KB 对齐");
            assert_eq!(place_in(&words, c, 0x1000, area), Some(at[2]));
            assert_eq!(place_in(&words, a, 0x12_3456, area), Some(at[0]), "再问还是它");
            assert_eq!(words[1].load(Ordering::Relaxed), 3);
        }
    }

    /// 低处的那一段：不压着 0x40_0000、0x1000_0000 这些写在文件里的老地址，也不到 0x7000_0000（[`LOW`]）、共享数据页（0x7ffe_0000）
    #[test]
    fn low_places_stay_clear_of_fixed_addresses() {
        let words = table();
        let (mut lowest, mut highest) = (u64::MAX, 0);
        for n in 0..1500 {
            if let Some(at) = place_in(&words, key_of(&[n]), 0x6_1000, &LOW) {
                (lowest, highest) = (lowest.min(at), highest.max(at + 0x7_0000));
            }
        }
        assert!(lowest >= 0x5000_0000 && highest == 0x7000_0000, "{lowest:#x} {highest:#x}");
        assert!(lowest < 0x5000_0000 + 0x7_0000, "整段都用上：{lowest:#x}");
    }

    /// 占了名字还没写放在哪就没了的，下一个来问的补上
    #[test]
    fn a_half_written_entry_is_finished_by_the_next() {
        for (area, at) in [(&HIGH, HIGH.room.start), (&LOW, LOW.room.end - 0x1_0000)] {
            let words = table();
            let key = key_of(&[7]);
            words[2 + 2 * ((key >> 32) as usize % ENTRIES)].store(key, Ordering::Relaxed);
            assert_eq!(place_in(&words, key, 0x1000, area), Some(at));
            assert_eq!(place_in(&words, key, 0x1000, area), Some(at));
        }
    }

    /// 表里的数乱了、地方用完了、项满了，都答没有，不给坏地址
    #[test]
    fn bad_tables_give_no_place() {
        let key = key_of(&[7]);
        for area in [&HIGH, &LOW] {
            let room = &area.room;
            for bad in [1, room.start + 1, room.start - GRANULARITY, room.end, room.end - GRANULARITY, u64::MAX] {
                let words = table();
                assert!(place_in(&words, key, 0x1000, area).is_some());
                words[3 + 2 * ((key >> 32) as usize % ENTRIES)].store(bad, Ordering::Relaxed);
                assert_eq!(place_in(&words, key, 0x2_0000, area), None, "{bad:#x}");
            }
            for used in [room.end - room.start, u64::MAX - 0xffff] {
                let words = table();
                words[0].store(used, Ordering::Relaxed);
                assert_eq!(place_in(&words, key, 0x1000, area), None, "{used:#x}");
            }
            let words = table();
            words[2..].iter().for_each(|word| word.store(5, Ordering::Relaxed));
            assert_eq!(place_in(&words, key, 0x1000, area), None);
        }
    }

    /// 剩下的地方放不下一个大的，不耽误后来的小的
    #[test]
    fn one_that_does_not_fit_leaves_the_rest_for_others() {
        let words = table();
        let whole = LOW.room.end - LOW.room.start;
        assert_eq!(place_in(&words, key_of(&[1]), whole - 0x2_0000, &LOW), Some(LOW.room.start + 0x2_0000));
        assert_eq!(place_in(&words, key_of(&[2]), 0x3_0000, &LOW), None);
        assert_eq!(place_in(&words, key_of(&[3]), 0x2_0000, &LOW), Some(LOW.room.start));
    }

    /// 挤了的表（项多了，或者地方用多了）：还有别人用着不清，没有别人了才清空
    #[test]
    fn a_crowded_table_starts_over_when_nobody_uses_it() {
        let path = std::env::temp_dir().join(format!("keainie-homes-{}", std::process::id()));
        for (area, word, much) in [(&HIGH, 1, CROWDED), (&LOW, 1, CROWDED), (&LOW, 0, LOW.crowded)] {
            let _ = std::fs::remove_file(&path);
            let first = open(&path, area).unwrap();
            let one = place_in(first.words, key_of(&[1]), 0x1_0000, area).unwrap();
            let two = place_in(first.words, key_of(&[2]), 0x1_0000, area).unwrap();
            assert_ne!(one, two);
            first.words[word].store(much, Ordering::Relaxed);
            let second = open(&path, area).unwrap();
            assert_eq!(place_in(second.words, key_of(&[2]), 0x1_0000, area), Some(two), "还有人用着");
            drop((first, second));
            let third = open(&path, area).unwrap();
            assert_eq!(third.words[1].load(Ordering::Relaxed), 0);
            assert_eq!(place_in(third.words, key_of(&[2]), 0x1_0000, area), Some(one), "从头来过");
        }
        std::fs::remove_file(&path).unwrap();
    }
}
