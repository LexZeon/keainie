// SPDX-License-Identifier: LGPL-2.1-or-later
//! 把系统调用里比 8 个字节短的参数的高位弄脏：只在 `--features dirty` 编进去，平常编的底座一条指令都不多。
//!
//! 文档「x64 calling convention」的 Parameter passing：没用到的高位没定，被调的不能看。程序里那几位多半碰巧是 0，
//! 看了也不出事；放在栈上的（第 5 个往后）是旧东西的时候才错，时有时无。编了这个特性，每次系统调用都换成垃圾
//! （没有声明的第几个往后也是垃圾），看了的一跑就露馅。`tools/base-round/dirty.py` 拿它和清干净的比。
//!
//! 哪个参数几个字节在 `widths.tsv`（`tools/base-round/widths.py` 从 Wine 的头文件生成）。
//! `KEAINIE_BASE_DIRTY=<16 进制>` 换别的垃圾，0 是都清干净：同一份程序，照规矩两样跑出来答案要一样。

use crate::calls::Arguments;
use std::sync::OnceLock;

/// 最多的（NtUserCreateWindowEx）17 个，留点余地：处理函数多看了几个也看到垃圾
const MOST: usize = 24;

static WIDTHS: &str = include_str!("widths.tsv");

/// 一个系统调用的每个参数留哪几位
pub struct Kept(Vec<u64>);

impl Kept {
    /// 表里没有的答 None，不碰它的参数
    pub fn of(name: &str) -> Option<Kept> {
        let widths = WIDTHS.lines().find_map(|line| line.strip_prefix(name)?.strip_prefix('\t'))?;
        Some(Kept(widths.bytes().map(|width| u64::MAX >> (64 - 8 * u32::from(width - b'0'))).collect()))
    }

    /// 参数抄一份，没用到的高位都换成 `rubbish`。抄的不动程序的栈（测试给的参数在只读的地方）
    pub fn dirtied(&self, arguments: &Arguments, rubbish: u64) -> [u64; MOST] {
        let mut all = [rubbish; MOST];
        for (at, (one, &kept)) in all.iter_mut().zip(&self.0).enumerate() {
            *one = arguments.get(at) & kept | rubbish & !kept;
        }
        all
    }
}

/// 拿什么当垃圾
pub fn rubbish() -> u64 {
    static RUBBISH: OnceLock<u64> = OnceLock::new();
    *RUBBISH.get_or_init(|| {
        let asked = std::env::var("KEAINIE_BASE_DIRTY").ok().and_then(|given| u64::from_str_radix(&given, 16).ok());
        asked.unwrap_or(0xDEAD_BEEF_DEAD_BEEF)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_unused_high_part_changes() {
        // NtUserBuildHwndList：桌面、窗口、BOOL、BOOL、线程号、几格、两个指针
        let kept = Kept::of("NtUserBuildHwndList").unwrap();
        let given = [0x1234_5678_9ABC_DEF0u64; 8];
        // 安全：八个都在
        let all = kept.dirtied(&unsafe { Arguments::new(given.as_ptr()) }, 0xDEAD_BEEF_DEAD_BEEF);
        assert_eq!(all[..2], given[..2]);
        assert!(all[2..6].iter().all(|&one| one == 0xDEAD_BEEF_9ABC_DEF0));
        assert_eq!(all[6..8], given[6..]);
        assert!(all[8..].iter().all(|&one| one == 0xDEAD_BEEF_DEAD_BEEF));
        // NtDelayExecution 的头一个是 BOOLEAN；清干净的
        let kept = Kept::of("NtDelayExecution").unwrap();
        let all = kept.dirtied(&unsafe { Arguments::new(given.as_ptr()) }, 0);
        assert_eq!(all[..3], [0xF0, given[1], 0]);
        assert!(Kept::of("NtDelay").is_none());
    }

    /// 每行一个调用、一串宽窄，参数放得下（底座认得的调用是不是都在表里，`dirty.py` 扫代码时看）
    #[test]
    fn the_table_is_well_formed() {
        for line in WIDTHS.lines().filter(|line| !line.starts_with('#')) {
            let (name, widths) = line.split_once('\t').unwrap();
            assert!(!name.is_empty() && widths.len() <= MOST, "{line}");
            assert!(widths.bytes().all(|width| b"1248".contains(&width)), "{line}");
        }
    }
}
