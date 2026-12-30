// SPDX-License-Identifier: LGPL-2.1-or-later
//! 附加流的名字和列法（ADR 0402）。微软公开文档「File Streams」、[MS-FSCC] 2.4.44 FileStreamInformation；
//! 真 Windows 的答案在 tools/nt-answers/ads.c（下面写成 Ads/…）
use crate::listing::upper;
use crate::Status;

const COLON: u16 = b':' as u16;
/// 数据流的类型
const DATA: &str = "$DATA";
/// 文件夹里那张表的类型：`dd::$INDEX_ALLOCATION` 就是文件夹自己（Ads/folder_index）
const INDEX: &str = "$INDEX_ALLOCATION";
/// 流名最多几个字（Ads/name_255、name_256）
const MOST: usize = 255;

/// 路径最后一段说的是哪条流
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Which {
    /// `f`：没说流
    Main,
    /// `f::$DATA`：文件本身的内容，文件夹没有
    Data,
    /// `dd::$INDEX_ALLOCATION`：文件夹本身
    Folder,
    /// `f:notes`、`f:notes:$DATA`
    Named(Vec<u16>),
}

/// 列出来的一条
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listed {
    /// 没有冒号、没有类型；文件本身的那条是空的
    pub name: Vec<u16>,
    pub size: u64,
    pub allocation: u64,
}

/// 把路径最后一段拆成文件名和流。照文件的句柄写的（`:notes`）文件名是空的，行不行由叫的人看
pub fn split(last: &[u16]) -> Result<(&[u16], Which), Status> {
    let Some(at) = last.iter().position(|&unit| unit == COLON) else { return Ok((last, Which::Main)) };
    let (file, rest) = (&last[..at], &last[at + 1..]);
    let mut parts = rest.split(|&unit| unit == COLON);
    let (name, kind, more) = (parts.next().unwrap_or_default(), parts.next(), parts.next());
    let is = |of: &str| kind.is_some_and(|kind| upper(kind).into_iter().eq(of.encode_utf16()));
    let odd = |unit: &u16| matches!(*unit, 0 | 0x2F | 0x5C);
    let known = kind.is_none() || is(DATA) || is(INDEX);
    if more.is_some() || !known || name.len() > MOST || name.iter().any(odd) {
        return Err(Status::OBJECT_NAME_INVALID);
    }
    match (name, kind) {
        ([], _) if is(INDEX) => Ok((file, Which::Folder)),
        // Ads/other_type
        _ if is(INDEX) => Err(Status::INVALID_PARAMETER),
        ([], None) => Err(Status::OBJECT_NAME_INVALID),
        ([], Some(_)) => Ok((file, Which::Data)),
        _ => Ok((file, Which::Named(name.to_vec()))),
    }
}

/// 两个流名是不是同一条：不分大小写（Ads/overwritten）
pub fn same(a: &[u16], b: &[u16]) -> bool {
    a.len() == b.len() && upper(a) == upper(b)
}

/// 列的时候按这个排：不分大小写（Ads/many）
pub fn sorted_as(name: &[u16]) -> Vec<u16> {
    upper(name)
}

/// 流名换成一个定长的号，不分大小写。FNV-1a 的 128 位那种
pub fn number(name: &[u16]) -> u128 {
    upper(name)
        .iter()
        .flat_map(|unit| unit.to_le_bytes())
        .fold(0x6c62_272e_07bb_0142_62b8_2175_6295_c58d, |sum, byte| {
            (sum ^ u128::from(byte)).wrapping_mul(0x0000_0000_0100_0000_0000_0000_0000_013b)
        })
}

/// 第 22 类：一条接一条，每条从 8 的倍数开始。只给放得下的整条，全放下了没有
pub fn list(streams: &[Listed], room: usize) -> (Vec<u8>, bool) {
    let mut out: Vec<u8> = Vec::new();
    let mut last = 0;
    for one in streams {
        let name: Vec<u16> = [COLON].iter().chain(&one.name).copied().chain(":$DATA".encode_utf16()).collect();
        let start = out.len().next_multiple_of(8);
        if start + 24 + name.len() * 2 > room {
            return (out, false);
        }
        if start != 0 {
            out.resize(start, 0);
            out[last..last + 4].copy_from_slice(&((start - last) as u32).to_le_bytes());
        }
        last = start;
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&(name.len() as u32 * 2).to_le_bytes());
        out.extend_from_slice(&one.size.to_le_bytes());
        out.extend_from_slice(&one.allocation.to_le_bytes());
        out.extend(name.iter().flat_map(|unit| unit.to_le_bytes()));
    }
    (out, true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().collect()
    }

    #[test]
    fn names_split_as_windows_does() {
        let named = |name: &str| Ok(Which::Named(wide(name)));
        let invalid = Err(Status::OBJECT_NAME_INVALID);
        for (text, want) in [
            ("ff", Ok(Which::Main)),
            ("ff::$DATA", Ok(Which::Data)),
            ("ff::$data", Ok(Which::Data)),
            ("ff:notes", named("notes")),
            ("ff:notes:$DATA", named("notes")),
            ("ff:中文", named("中文")),
            ("ff:a*?\"<>|b", named("a*?\"<>|b")),
            ("dd::$INDEX_ALLOCATION", Ok(Which::Folder)),
            ("ff:b:$INDEX_ALLOCATION", Err(Status::INVALID_PARAMETER)),
            ("ff:", invalid.clone()),
            ("ff::", invalid.clone()),
            (":notes", named("notes")),
            ("ff:b:", invalid.clone()),
            ("ff:b:odd", invalid.clone()),
            ("ff:b:$DATA:x", invalid.clone()),
            ("ff:a/b", invalid),
        ] {
            assert_eq!(split(&wide(text)).map(|(_, which)| which), want, "{text}");
        }
        assert_eq!(split(&wide("ff:notes")).unwrap().0, wide("ff"));
        assert!(split(&[wide("ff:"), vec![b'n'.into(); 255]].concat()).is_ok());
        assert!(split(&[wide("ff:"), vec![b'n'.into(); 256]].concat()).is_err());
        assert!(same(&wide("Zone.Identifier"), &wide("zone.identifier")) && !same(&wide("a"), &wide("b")));
        assert_eq!(number(&wide("NOTES")), number(&wide("notes")));
        assert_ne!(number(&wide("notes")), number(&wide("note")));
    }

    #[test]
    fn only_whole_entries_are_listed() {
        let one = |name: &str, size| Listed { name: wide(name), size, allocation: 8 };
        let all = [one("", 4), one("notes", 6)];
        let (bytes, whole) = list(&all, 1024);
        // 24 + 14 = 38，下一条从 40 开始，24 + 24 = 48
        assert_eq!((bytes.len(), whole, bytes[0]), (88, true, 40));
        assert_eq!(&bytes[40..48], &[0, 0, 0, 0, 24, 0, 0, 0]);
        assert_eq!(list(&all, 87).0.len(), 38);
        assert_eq!(list(&all, 37), (vec![], false));
        assert_eq!(list(&[], 24), (vec![], true));
    }
}
