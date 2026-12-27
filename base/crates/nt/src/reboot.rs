// SPDX-License-Identifier: LGPL-2.1-or-later
//! 「重启以后再换」的单子：正用着的文件换不了，安装包就登记成下一次开机再换、再删（文档「MoveFileExW」的
//! MOVEFILE_DELAY_UNTIL_REBOOT）。登记由 kernelbase 做，写在 [`KEY`] 的 [`LIST`] 里；照着做的是这边（ADR 0321）。
//!
//! 文档说的：一对一对的名字，前一个是现在叫什么，后一个是改成什么，空的就是删；照登记的次序做，一件不成接着做下一件；
//! 文件夹空的才删。名字前面的写法（`\??\`、准盖掉已有的带感叹号）照真 Windows Server 2025 写进去的样子
//! （`tools/nt-answers/reboot.c`）。
//!
//! 做到一半断电、被杀，要能从那里接着做，不能重头来：单子里会有「甲改名成乙、丙改名成甲」，重做头一件就把丙盖到乙上了。
//! 所以旁边记一本（[`begin`]、[`note`]）：动手以前先写下做到第几件、要动的是哪个文件。接着做时，那个文件还在原来的名字上，
//! 就是没做成，再做一遍；不在了，就是做成了。

/// 单子在哪把键里（从根起，[`crate::registry`] 的写法）
pub const KEY: &str = r"\Registry\Machine\System\CurrentControlSet\Control\Session Manager";
/// 单子的名字，REG_MULTI_SZ
pub const LIST: &str = "PendingFileRenameOperations";

/// 单子上的一件事。名字是 NT 的写法（`\??\C:\…`）
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Move {
    pub from: Vec<u16>,
    pub to: To,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum To {
    /// 删掉
    Gone,
    /// 改成这个名字；`replace` 是已经有了的准盖掉
    Name { name: Vec<u16>, replace: bool },
}

const BACKSLASH: u16 = b'\\' as u16;
const MARK: u16 = b'!' as u16;

/// 单子的字节拆成一件一件；第二个答的是后面有没有看不懂的。
///
/// 一错位，「改成什么」就会当成「动哪个」，删掉的是刚换好的新文件：所以碰到不像样的（前一个名字不从反斜杠起、只有前一个没有后一个、
/// 没写完）就停在那里，后面的都不做
pub fn moves(list: &[u8]) -> (Vec<Move>, bool) {
    let (units, odd) = list.as_chunks::<2>();
    let units: Vec<u16> = units.iter().map(|unit| u16::from_le_bytes(*unit)).collect();
    // 一段一段的，最后那段没写完（后面没有空字符）的不算数
    let mut texts: Vec<&[u16]> = units.split(|&unit| unit == 0).collect();
    let unfinished = texts.pop().is_some_and(|last| !last.is_empty()) || !odd.is_empty();
    let mut all = Vec::new();
    let mut at = 0;
    while let Some(from) = texts.get(at).filter(|from| !from.is_empty()) {
        let (Some((from, false)), Some(to)) = (name_in(from), texts.get(at + 1)) else { return (all, true) };
        let to = match name_in(to) {
            _ if to.is_empty() => To::Gone,
            Some((name, replace)) => To::Name { name, replace },
            None => return (all, true),
        };
        all.push(Move { from, to });
        at += 2;
    }
    let more = texts[at.min(texts.len())..].iter().any(|text| !text.is_empty());
    (all, unfinished || more)
}

/// 单子上的名字在哪些盘：A 是第 0 位
pub fn letters(list: &[u8]) -> u32 {
    let units: Vec<u16> = list.as_chunks::<2>().0.iter().map(|unit| u16::from_le_bytes(*unit)).collect();
    let letter = |text: &[u16]| {
        let (name, _) = name_in(text)?;
        let name = String::from_utf16_lossy(name.get(..6)?);
        let letter = name.strip_prefix(r"\??\")?.strip_suffix(':')?.to_ascii_uppercase();
        (b'A'..=b'Z').position(|one| letter.as_bytes() == [one])
    };
    units.split(|&unit| unit == 0).filter_map(letter).fold(0, |all, at| all | 1 << at)
}

/// 名字，和前面有没有感叹号。Server 2025 在最前头多写两个字：`*1`（找得到、照盘上的写法改正过的名字）或 `*2`（照程序写的），
/// 以前的没有，两种都认
fn name_in(text: &[u16]) -> Option<(Vec<u16>, bool)> {
    const STAR: u16 = b'*' as u16;
    let text = match text {
        [STAR, digit, rest @ ..] if (0x30..0x3a).contains(digit) => rest,
        text => text,
    };
    let (text, replace) = match text {
        [MARK, rest @ ..] => (rest, true),
        text => (text, false),
    };
    (text.first() == Some(&BACKSLASH)).then(|| (text.to_vec(), replace))
}

/// 认一个文件用的：Mac 上的 inode 和建的时刻（纳秒）。哪个盘的号不算在内：重新开机以后会变
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Who {
    pub inode: u64,
    pub born: i64,
}

/// 做到哪了
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Note {
    /// 正要做第几件（从 0 起）；等于件数是都做完了
    pub at: u64,
    /// 要动的是哪个文件，动手以前看的；没有这个文件的是空的
    pub who: Option<Who>,
}

const MAGIC: [u8; 8] = *b"KNBOOT\0\x01";
/// 开头：记号、单子多长、单子的校验
const HEAD: usize = 24;
/// 一条：第几件、有没有文件、inode、建的时刻、校验，各 8 个字节
const NOTE: usize = 40;

/// 坏了的、只写了一半的认得出来就行，不防人（和注册表的账本一个办法）
fn sum(bytes: &[u8]) -> u64 {
    const TIMES: u64 = 0x9e37_79b9_7f4a_7c15;
    let mix = |sum: u64, byte: &u8| (sum ^ u64::from(*byte)).wrapping_mul(TIMES).rotate_left(29);
    let sum = bytes.iter().fold(bytes.len() as u64, mix);
    sum ^ sum >> 32
}

/// 旁边那一本的开头：整张单子抄在里面，以后只照它做，不再看注册表
pub fn begin(list: &[u8]) -> Vec<u8> {
    let mut out = MAGIC.to_vec();
    out.extend_from_slice(&(list.len() as u64).to_le_bytes());
    out.extend_from_slice(&sum(list).to_le_bytes());
    out.extend_from_slice(list);
    out
}

/// 往后接的一条
pub fn note(note: Note) -> [u8; NOTE] {
    let who = note.who.unwrap_or(Who { inode: 0, born: 0 });
    let words = [note.at, note.who.is_some().into(), who.inode, who.born as u64];
    let mut out = [0; NOTE];
    for (to, word) in out.as_chunks_mut::<8>().0.iter_mut().zip(words) {
        *to = word.to_le_bytes();
    }
    let check = sum(&out[..NOTE - 8]);
    out[NOTE - 8..].copy_from_slice(&check.to_le_bytes());
    out
}

/// 旁边那一本里写着的
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Book<'a> {
    pub list: &'a [u8],
    /// 最后一条写全了的
    pub last: Option<Note>,
    /// 下一条写在第几个字节：写了一半的那条盖掉
    pub end: usize,
}

/// 读旁边那一本。开头不对的答空
pub fn read(book: &[u8]) -> Option<Book<'_>> {
    let word = |bytes: &[u8], at: usize| Some(u64::from_le_bytes(bytes.get(at..at + 8)?.try_into().ok()?));
    if book.get(..8)? != MAGIC {
        return None;
    }
    let size = usize::try_from(word(book, 8)?).ok()?;
    let (list, notes) = book.get(HEAD..)?.split_at_checked(size)?;
    if sum(list) != word(book, 16)? {
        return None;
    }
    let (mut last, mut end) = (None, HEAD + size);
    for one in notes.as_chunks::<NOTE>().0 {
        let at = word(one, 0)?;
        // 一条比一条往后；写了一半的只会是最后一条
        if word(one, NOTE - 8)? != sum(&one[..NOTE - 8]) || last.is_some_and(|last: Note| at <= last.at) {
            break;
        }
        let who = Who { inode: word(one, 16)?, born: word(one, 24)? as i64 };
        last = Some(Note { at, who: (word(one, 8)? != 0).then_some(who) });
        end += NOTE;
    }
    Some(Book { list, last, end })
}

/// 从旁边那一本接着做，第 `at` 件现在怎么办。`now` 是那个名字上现在的文件
pub fn resume(last: Option<Note>, at: u64, now: Option<Who>) -> Step {
    match last {
        Some(last) if at < last.at => Step::Done,
        // 上回正做这一件时没了：文件还在原来的名字上才是没做成
        Some(last) if at == last.at && (last.who.is_none() || now != last.who) => Step::Done,
        Some(last) if at == last.at => Step::Again,
        _ => Step::New,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// 做过了
    Done,
    /// 没做成，再做一遍；已经记过了
    Again,
    /// 还没碰过：先记再做
    New,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(text: &str) -> Vec<u8> {
        text.replace('|', "\0").encode_utf16().flat_map(u16::to_le_bytes).collect()
    }
    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().collect()
    }
    fn gone(from: &str) -> Move {
        Move { from: wide(from), to: To::Gone }
    }
    fn to(from: &str, name: &str, replace: bool) -> Move {
        Move { from: wide(from), to: To::Name { name: wide(name), replace } }
    }

    /// 真 Windows 写进去的几种样子（tools/nt-answers/reboot.c）
    #[test]
    fn lists_are_read_the_way_windows_writes_them() {
        let list = r"\??\C:\旧.txt||\??\C:\a|!\??\C:\b|\??\C:\c|\??\C:\d||";
        let all = vec![gone(r"\??\C:\旧.txt"), to(r"\??\C:\a", r"\??\C:\b", true), to(r"\??\C:\c", r"\??\C:\d", false)];
        assert_eq!(moves(&bytes(list)), (all.clone(), false));
        // 少最后那个空字符的照样认得
        assert_eq!(moves(&bytes(&list[..list.len() - 1])), (all.clone(), false));
        // Server 2025 的写法
        let marked = r"*2\??\C:\旧.txt||*1\??\C:\a|*1!\??\C:\b|*1\??\C:\c|*2\??\C:\d||";
        assert_eq!(moves(&bytes(marked)), (all, false));
        assert_eq!(moves(&bytes(r"\??\C:\a|||")), (vec![gone(r"\??\C:\a")], false));
        assert_eq!(moves(&bytes(r"\??\C:\a||")), (vec![gone(r"\??\C:\a")], false));
        for empty in ["", "|", "||"] {
            assert_eq!(moves(&bytes(empty)), (vec![], false), "{empty:?}");
        }
    }

    /// 错了位的，后面一件都不做：不然会删掉刚换好的新文件
    #[test]
    fn a_list_that_is_out_of_step_stops_there() {
        let first = vec![gone(r"\??\C:\a")];
        for bad in [
            // 前一个丢了，剩下「改成什么」在前头
            r"\??\C:\a||!\??\C:\new|\??\C:\x||",
            r"\??\C:\a||*1!\??\C:\new|*1\??\C:\x||",
            r"\??\C:\a||C:\new|\??\C:\x||",
            // 只有前一个
            r"\??\C:\a||\??\C:\x|",
            r"\??\C:\a||\??\C:\x",
            // 改成的名字不像样
            r"\??\C:\a||\??\C:\x|C:\y||",
            r"\??\C:\a||\??\C:\x|!|||",
            // 完了以后还有
            r"\??\C:\a|||\??\C:\x||",
        ] {
            assert_eq!(moves(&bytes(bad)), (first.clone(), true), "{bad}");
        }
        let mut odd = bytes(r"\??\C:\a|||");
        odd.push(1);
        assert_eq!(moves(&odd), (first, true));
    }

    const A: Who = Who { inode: 7, born: -5 };
    const B: Who = Who { inode: 8, born: 9 };

    #[test]
    fn the_book_keeps_the_list_and_the_last_whole_note() {
        let list = bytes(r"\??\C:\a|||");
        let mut book = begin(&list);
        let mut told = Book { list: &list, last: None, end: book.len() };
        assert_eq!(read(&book), Some(told));
        let notes = [Note { at: 0, who: Some(A) }, Note { at: 1, who: None }, Note { at: 4, who: Some(B) }];
        for one in notes {
            let whole = [&book[..], &note(one)].concat();
            // 写了一半没了：还是前一条，下一条盖在这半条上
            for cut in book.len()..whole.len() {
                assert_eq!(read(&whole[..cut]), Some(told), "{cut}");
            }
            // 长度够了、里头坏了一个字节的也是
            for hurt in book.len()..whole.len() {
                let mut bad = whole.clone();
                bad[hurt] ^= 1;
                assert_eq!(read(&bad), Some(told), "{hurt}");
            }
            book = whole;
            told = Book { list: &list, last: Some(one), end: book.len() };
            assert_eq!(read(&book), Some(told));
        }
        for hurt in 0..HEAD + list.len() {
            let mut bad = book.clone();
            bad[hurt] ^= 1;
            assert_eq!(read(&bad), None, "{hurt}");
        }
        for cut in 0..HEAD + list.len() {
            assert_eq!(read(&book[..cut]), None, "{cut}");
        }
    }

    #[test]
    fn a_step_cut_short_is_done_again_only_while_the_file_is_still_there() {
        let last = Some(Note { at: 2, who: Some(A) });
        assert_eq!(resume(None, 0, Some(A)), Step::New);
        assert_eq!(resume(last, 1, Some(A)), Step::Done);
        assert_eq!(resume(last, 2, Some(A)), Step::Again);
        // 那个名字上已经是别的文件了、什么都没有了：做成了
        assert_eq!(resume(last, 2, Some(B)), Step::Done);
        assert_eq!(resume(last, 2, None), Step::Done);
        assert_eq!(resume(last, 3, Some(A)), Step::New);
        // 上回看的时候就没有：不管现在有什么
        assert_eq!(resume(Some(Note { at: 2, who: None }), 2, Some(B)), Step::Done);
        assert_eq!(resume(Some(Note { at: 2, who: None }), 2, None), Step::Done);
    }

    /// 登记一件就看一回的盘符：两种记号、感叹号后面的都认，不是盘符的不算
    #[test]
    fn the_letters_of_a_list() {
        let list = |text: &str| text.replace('|', "\0").encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<_>>();
        let of = |text: &str| {
            let all = letters(&list(text));
            (b'A'..=b'Z').filter(|letter| all >> (letter - b'A') & 1 != 0).map(char::from).collect::<String>()
        };
        assert_eq!(of(r"\??\C:\a||*1\??\z:\b|*2!\??\D:\c|\??\Y:\d|!\??\y:\e||"), "CDYZ");
        // 低 8 位是 C 的汉字不是 C
        assert_eq!(of(&format!(r"\??\UNC\X:\a|\??\X|\??\1:\a|C:\a|a\??\bE:|\??\{}:\a||", '\u{4e43}')), "");
        assert_eq!(of(""), "");
    }
}
