// SPDX-License-Identifier: LGPL-2.1-or-later
//! 全局原子（第四十八批，ADR 0217）：`NtAddAtom`、`NtFindAtom`、`NtDeleteAtom`、`NtQueryInformationAtom` 后面的那张表。
//!
//! 文档「About Atom Tables」：整数原子是 1～0xBFFF（MAKEINTATOM，或者名字写成 "#十进制"），字符串原子是 0xC000～0xFFFF；
//! 找名字不分大小写；加一个已有的名字引用数加 1，删一次减 1，减到 0 才没了；整数原子不计引用、删不掉。
//! 细处照真 Windows 的答案（`tools/nt-answers/q_atom.h`，Server 2022、2025，64 位、32 位）：
//! - 名字 1～255 个字：空的 C0000033，256 个字以上 C000000D；"#0" 和超过 0xBFFF 的 "#…" 是 C000000D；失败都不写原子号。
//! - 找不到 C0000034；删原子 0 是 C0000008，删整数原子答成功。
//! - 查第 0 类（基本信息）：引用数、标志（整数原子 1，字符串原子 0）、名字的字节数各 2 个字节，后面是名字和一个 0；
//!   名字放不全就截短，0 总要留（名字的字节数是截短后的）；放的地方要按 4 个字节对齐。
//!
//! 真 Windows 的全局原子表整个窗口站共用（别的进程加的也找得到）。底座现在一个 Mac 进程里只有一个 Windows 进程，
//! 这张表先放在进程里，子进程看不到父进程加的（和有名字的对象一样，ADR 0217「没做的」）。

use std::sync::{Mutex, MutexGuard, PoisonError};

use crate::names::key;
use crate::Status;

/// 第一个字符串原子
pub const FIRST_STRING: u16 = 0xC000;
/// 名字最多几个字（/chars_255 加得进，/chars_256 不行）
pub const MAX_CHARS: usize = 255;
/// 基本信息的头：引用数、标志、名字的字节数，各 2 个字节
pub const HEADER: usize = 6;
/// 查的时候放的地方要按 4 个字节对齐（/aligned_two 是 80000002，/aligned_four 可以；第一次交卷 32 位的就是栈上没对齐才答 80000002）
pub const ALIGNMENT: u64 = 4;
/// 整数原子查到的标志（/integer：1）
const INTEGER_FLAGS: u16 = 1;

/// 一个进程的全局原子表
#[derive(Default)]
pub struct Atoms {
    /// 第 i 个是原子 0xC000 + i；删到 0 的空出来，下一个新名字先用最小的空位
    table: Mutex<Vec<Option<Entry>>>,
}

struct Entry {
    /// 第一次加的时候的样子（/name_first_case：之后不同大小写再加，名字不变）
    name: Vec<u16>,
    /// 不分大小写比的样子
    key: Vec<u16>,
    refs: u16,
}

/// 一个原子的基本信息
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Basic {
    pub refs: u16,
    pub flags: u16,
    pub name: Vec<u16>,
}

/// 名字是哪一种
enum Named<'a> {
    Integer(u16),
    Text(&'a [u16]),
}

/// 看名字：空的 C0000033；太长 C000000D；"#" 后面全是十进制数字的是整数原子（前面的 0 不算），0 和超过 0xBFFF 的 C000000D。
/// "#" 后面不全是数字的当普通名字（没问过）
fn named(name: &[u16]) -> Result<Named<'_>, Status> {
    if name.is_empty() {
        return Err(Status::OBJECT_NAME_INVALID);
    }
    if name.len() > MAX_CHARS {
        return Err(Status::INVALID_PARAMETER);
    }
    let digits = &name[1..];
    if name[0] == u16::from(b'#') && !digits.is_empty() && digits.iter().all(|&c| (0x30..=0x39).contains(&c)) {
        // 最多 254 位，算到超过 0xBFFF 就停
        let mut value: u32 = 0;
        for &digit in digits {
            value = (value * 10 + u32::from(digit - 0x30)).min(u32::from(FIRST_STRING));
        }
        return match value {
            1..0xC000 => Ok(Named::Integer(value as u16)),
            _ => Err(Status::INVALID_PARAMETER),
        };
    }
    Ok(Named::Text(name))
}

// 持锁时只查表、改表（和 names.rs 一样），上一个持锁的线程崩了，表也是完整的
fn lock(table: &Mutex<Vec<Option<Entry>>>) -> MutexGuard<'_, Vec<Option<Entry>>> {
    table.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Atoms {
    pub fn new() -> Atoms {
        Atoms::default()
    }

    /// `NtAddAtom`：答原子号。已有的（不分大小写）引用数加 1；表满了（0x4000 个）C0000017（没问过）
    pub fn add(&self, name: &[u16]) -> Result<u16, Status> {
        let name = match named(name)? {
            Named::Integer(atom) => return Ok(atom),
            Named::Text(name) => name,
        };
        let key = key(name);
        let mut table = lock(&self.table);
        if let Some((index, entry)) = Self::lookup(&mut table, &key) {
            entry.refs = entry.refs.saturating_add(1);
            return Ok(FIRST_STRING + index as u16);
        }
        let entry = Some(Entry { name: name.to_vec(), key, refs: 1 });
        let index = match table.iter().position(Option::is_none) {
            Some(free) => {
                table[free] = entry;
                free
            }
            None if table.len() < usize::from(u16::MAX - FIRST_STRING) + 1 => {
                table.push(entry);
                table.len() - 1
            }
            None => return Err(Status::NO_MEMORY),
        };
        Ok(FIRST_STRING + index as u16)
    }

    /// `NtFindAtom`：答原子号，不加引用（/after_find 还是 1）；找不到 C0000034
    pub fn find(&self, name: &[u16]) -> Result<u16, Status> {
        let name = match named(name)? {
            Named::Integer(atom) => return Ok(atom),
            Named::Text(name) => name,
        };
        let mut table = lock(&self.table);
        Self::lookup(&mut table, &key(name))
            .map(|(index, _)| FIRST_STRING + index as u16)
            .ok_or(Status::OBJECT_NAME_NOT_FOUND)
    }

    /// `NtDeleteAtom`：引用数减 1，减到 0 就没了。整数原子答成功、什么都不改（/integer）；
    /// 原子 0 是 C0000008（/zero），没有的字符串原子也答它（没问过）
    pub fn delete(&self, atom: u16) -> Result<(), Status> {
        if atom == 0 {
            return Err(Status::INVALID_HANDLE);
        }
        if atom < FIRST_STRING {
            return Ok(());
        }
        let mut table = lock(&self.table);
        let index = usize::from(atom - FIRST_STRING);
        let slot = table.get_mut(index).ok_or(Status::INVALID_HANDLE)?;
        let entry = slot.as_mut().ok_or(Status::INVALID_HANDLE)?;
        entry.refs -= 1;
        if entry.refs == 0 {
            *slot = None;
            while table.last().is_some_and(Option::is_none) {
                table.pop();
            }
        }
        Ok(())
    }

    /// 一个原子的基本信息。整数原子：引用数 1、标志 1、名字 "#十进制"（/integer）；
    /// 原子 0 是 C000000D（/zero），没有的字符串原子也答它（没问过）
    pub fn basic(&self, atom: u16) -> Result<Basic, Status> {
        if atom == 0 {
            return Err(Status::INVALID_PARAMETER);
        }
        if atom < FIRST_STRING {
            let name = format!("#{atom}").encode_utf16().collect();
            return Ok(Basic { refs: 1, flags: INTEGER_FLAGS, name });
        }
        let table = lock(&self.table);
        match table.get(usize::from(atom - FIRST_STRING)) {
            Some(Some(entry)) => Ok(Basic { refs: entry.refs, flags: 0, name: entry.name.clone() }),
            _ => Err(Status::INVALID_PARAMETER),
        }
    }

    fn lookup<'a>(table: &'a mut [Option<Entry>], key: &[u16]) -> Option<(usize, &'a mut Entry)> {
        table.iter_mut().enumerate().find_map(|(index, slot)| match slot {
            Some(entry) if entry.key == key => Some((index, entry)),
            _ => None,
        })
    }
}

impl Basic {
    /// 写进 `length` 个字节的样子：头 6 个字节，名字放得下几个字放几个，后面一个 0。
    /// 连一个 0 都放不下（不到 8 个字节）是 C0000023（/size_six）
    pub fn bytes(&self, length: usize) -> Result<Vec<u8>, Status> {
        if length < HEADER + 2 {
            return Err(Status::BUFFER_TOO_SMALL);
        }
        let chars = self.name.len().min((length - HEADER) / 2 - 1);
        let mut out = Vec::with_capacity(HEADER + chars * 2 + 2);
        for field in [self.refs, self.flags, (chars * 2) as u16] {
            out.extend(field.to_le_bytes());
        }
        out.extend(self.name[..chars].iter().flat_map(|c| c.to_le_bytes()));
        out.extend([0, 0]);
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().collect()
    }

    #[test]
    fn freed_numbers_are_used_again() {
        let atoms = Atoms::new();
        let a = atoms.add(&wide("one")).unwrap();
        let b = atoms.add(&wide("two")).unwrap();
        assert_eq!((a, b), (0xC000, 0xC001));
        atoms.delete(a).unwrap();
        assert_eq!(atoms.add(&wide("three")).unwrap(), 0xC000);
        assert_eq!(atoms.delete(0xC005), Err(Status::INVALID_HANDLE));
    }

    #[test]
    fn hash_names_that_are_not_all_digits_are_text() {
        let atoms = Atoms::new();
        assert!(atoms.add(&wide("#12a")).unwrap() >= FIRST_STRING);
        assert!(atoms.add(&wide("#")).unwrap() >= FIRST_STRING);
        let mut long = wide("#");
        long.resize(254, u16::from(b'9'));
        assert_eq!(atoms.add(&long), Err(Status::INVALID_PARAMETER));
    }

    #[test]
    fn bytes_keep_room_for_the_ending_zero() {
        let basic = Basic { refs: 2, flags: 0, name: wide("abc") };
        assert_eq!(basic.bytes(7), Err(Status::BUFFER_TOO_SMALL));
        assert_eq!(basic.bytes(8).unwrap(), [2, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(basic.bytes(11).unwrap(), [2, 0, 0, 0, 2, 0, b'a', 0, 0, 0]);
        assert_eq!(basic.bytes(100).unwrap().len(), 6 + 6 + 2);
    }
}
