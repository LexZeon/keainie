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
//! 而且两端仍是原稿才重试。旧进度没有记两端的状态，只能按源件身份接手。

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
            Some((name, replace)) => To::Name { name: name.to_vec(), replace },
            None => return (all, true),
        };
        all.push(Move { from: from.to_vec(), to });
        at += 2;
    }
    let more = texts[at.min(texts.len())..].iter().any(|text| !text.is_empty());
    (all, unfinished || more)
}

/// ADR 0370、0376：旧表只认 \??\X:。即使有同一盘符的记录，也不能拿来认别名。
#[derive(Default)]
pub struct Roots {
    /// A 是第 0 位。
    pub letters: u32,
    pub aliases: bool,
}

/// Server 2025 reboot.c 的两种记号和感叹号由 name_in 去掉。firefox/devpath 的
/// dosdevices、global、volume、systemroot、globalroot 和 globalroot_dos 都能指向同一文件。
/// 登记和接手用同一个解析器。普通盘符沿用旧表的范围，连只有盘符的也先记下来。
pub fn roots(list: &[u8]) -> Roots {
    const QUESTION: u16 = b'?' as u16;
    const COLON: u16 = b':' as u16;
    let units: Vec<u16> = list.as_chunks::<2>().0.iter().map(|unit| u16::from_le_bytes(*unit)).collect();
    let mut roots = Roots::default();
    for (name, _) in units.split(|&unit| unit == 0).filter_map(name_in) {
        let drive = match name {
            [BACKSLASH, QUESTION, QUESTION, BACKSLASH, letter, COLON, ..]
                if u8::try_from(*letter).is_ok_and(|c| c.is_ascii_alphabetic()) =>
            {
                (*letter as u8).to_ascii_uppercase()
            }
            _ => {
                let Ok(path) = parse(name) else { continue };
                roots.aliases = true;
                path.drive
            }
        };
        roots.letters |= 1 << (drive - b'A');
    }
    roots
}

/// 单子上的名字在哪些盘：A 是第 0 位。
pub fn letters(list: &[u8]) -> u32 {
    roots(list).letters
}

/// ADR 0321 第 4 条：只接盘上的路径，管道和其他设备不能登记成盘根。
pub fn parse(text: &[u16]) -> Result<crate::dos::FilePath, crate::Status> {
    let name = crate::names::Name { root: 0, text: Some(text.to_vec()), flags: crate::names::OBJ_CASE_INSENSITIVE };
    match crate::dos::parse(&name)? {
        crate::dos::Target::File(path) => Ok(path),
        _ => Err(crate::Status::ACCESS_DENIED),
    }
}

/// 名字，和前面有没有感叹号。Server 2025 在最前头多写两个字：`*1`（找得到、照盘上的写法改正过的名字）或 `*2`（照程序写的），
/// 以前的没有，两种都认
fn name_in(text: &[u16]) -> Option<(&[u16], bool)> {
    const STAR: u16 = b'*' as u16;
    let text = match text {
        [STAR, digit, rest @ ..] if (0x30..0x3a).contains(digit) => rest,
        text => text,
    };
    let (text, replace) = match text {
        [MARK, rest @ ..] => (rest, true),
        text => (text, false),
    };
    (text.first() == Some(&BACKSLASH)).then_some((text, replace))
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
    /// ADR 0321 第 3 条：记进度时两端的状态。旧进度和没有源文件的这一项为空。
    pub revision: Option<Revision>,
}

/// 原来第二个字只用 0 和 1。最高位为 1 时，低 63 位是两端状态的校验。
/// 仍是一条 40 字节，半条的判法不变。旧版读到非零仍认原来的 inode 和建立时间。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Revision(u64);

impl Revision {
    const MARK: u64 = 1 << 63;

    pub fn of(bytes: &[u8]) -> Self {
        Self(Self::MARK | sum(bytes))
    }
}

/// 第一版的进度一条接一条往后写：少了末尾几条看不出来，会从更早的一件重做
const OLD: [u8; 8] = *b"KNBOOT\0\x01";
/// 这一版按件数先留好格子，第几件就写在第几格，本子多长从开头就定了：截短多少都认得出，盘满了也不用再要地方
const MAGIC: [u8; 8] = *b"KNBOOT\0\x02";
/// 开头：记号、单子多长、单子的校验
const HEAD: usize = 24;
/// 一条：第几件、有没有文件、inode、建的时刻、校验，各 8 个字节
const NOTE: usize = 40;
/// 一格：从 64 的倍数起，不会跨着两块盘写成半条。写在 [`NOTE`] 后面的都是 0
const SLOT: usize = 64;

/// 坏了的、只写了一半的认得出来就行，不防人（和注册表的账本一个办法）
fn sum(bytes: &[u8]) -> u64 {
    const TIMES: u64 = 0x9e37_79b9_7f4a_7c15;
    let mix = |sum: u64, byte: &u8| (sum ^ u64::from(*byte)).wrapping_mul(TIMES).rotate_left(29);
    let sum = bytes.iter().fold(bytes.len() as u64, mix);
    sum ^ sum >> 32
}

/// 旁边那一本：整张单子抄在里面，以后只照它做，不再看注册表；后面是每件一格的进度，都还空着
pub fn begin(list: &[u8]) -> Vec<u8> {
    let mut out = MAGIC.to_vec();
    out.extend_from_slice(&(list.len() as u64).to_le_bytes());
    out.extend_from_slice(&sum(list).to_le_bytes());
    out.extend_from_slice(list);
    let slots = moves(list).0.len();
    out.resize(out.len().next_multiple_of(SLOT) + slots * SLOT, 0);
    out
}

/// 写进度的一条
pub fn note(note: Note) -> [u8; NOTE] {
    let who = note.who.unwrap_or(Who { inode: 0, born: 0 });
    let mark = if note.who.is_some() { note.revision.map_or(1, |revision| revision.0) } else { 0 };
    let words = [note.at, mark, who.inode, who.born as u64];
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
    /// 下一条写在第几个字节：第一版写了一半的那条盖掉
    pub end: usize,
    /// 再下一条往后多少字节
    pub step: usize,
}

fn word(bytes: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_le_bytes(bytes.get(at..at + 8)?.try_into().ok()?))
}

fn noted(one: &[u8]) -> Option<Note> {
    if word(one, NOTE - 8)? != sum(one.get(..NOTE - 8)?) {
        return None;
    }
    let mark = word(one, 8)?;
    let revision = match mark {
        0 | 1 => None,
        Revision::MARK.. => Some(Revision(mark)),
        _ => return None,
    };
    let who = Who { inode: word(one, 16)?, born: word(one, 24)? as i64 };
    Some(Note { at: word(one, 0)?, who: (mark != 0).then_some(who), revision })
}

/// ADR 0321 第三条：认不出做到哪就答空，不能从更早的地方重做，删掉后来才换到同一个名字上的文件。
/// 第一版只忽略末尾没写足一条的零头，整条整条少了的看不出来。
pub fn read(book: &[u8]) -> Option<Book<'_>> {
    let magic = book.get(..8)?;
    let size = usize::try_from(word(book, 8)?).ok()?;
    let (list, rest) = book.get(HEAD..)?.split_at_checked(size)?;
    if sum(list) != word(book, 16)? {
        return None;
    }
    let mut last: Option<Note> = None;
    let mut end = HEAD + size;
    if magic == OLD {
        for one in rest.as_chunks::<NOTE>().0 {
            // 一条比一条往后，倒退或重复也认不出做到哪了。
            let note = noted(one).filter(|note| last.is_none_or(|last| last.at < note.at))?;
            last = Some(note);
            end += NOTE;
        }
        return Some(Book { list, last, end, step: NOTE });
    }
    if magic != MAGIC {
        return None;
    }
    end = end.next_multiple_of(SLOT);
    let (slots, more) = book.get(end..)?.as_chunks::<SLOT>();
    if slots.len() != moves(list).0.len() || !more.is_empty() || !is_blank(&book[HEAD + size..end]) {
        return None;
    }
    let written = slots.iter().take_while(|slot| !is_blank(&slot[..])).count();
    if !slots[written..].iter().all(|slot| is_blank(&slot[..])) {
        return None;
    }
    for (at, slot) in slots[..written].iter().enumerate() {
        last = Some(noted(slot).filter(|note| note.at == at as u64 && is_blank(&slot[NOTE..]))?);
    }
    Some(Book { list, last, end: end + written * SLOT, step: SLOT })
}

fn is_blank(bytes: &[u8]) -> bool {
    bytes.iter().all(|&byte| byte == 0)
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

    /// 第一版的开头：没有格子
    fn old(list: &[u8]) -> Vec<u8> {
        let mut book = begin(list);
        book.truncate(HEAD + list.len());
        book[..8].copy_from_slice(&OLD);
        book
    }

    /// 每件一格，少一个字节、坏一个字节、空着中间、写错格子的都不认
    #[test]
    fn a_book_with_room_for_every_step_notices_what_is_missing() {
        let list = bytes(r"\??\C:\a||\??\C:\b||\??\C:\c|||");
        let mut book = begin(&list);
        let start = (HEAD + list.len()).next_multiple_of(SLOT);
        assert_eq!(book.len(), start + 3 * SLOT);
        let entry = |at| Note { at, who: Some(A), revision: Some(Revision::of(b"new")) };
        for at in 0..=3usize {
            let last = at.checked_sub(1).map(|at| entry(at as u64));
            assert_eq!(read(&book), Some(Book { list: &list, last, end: start + at * SLOT, step: SLOT }));
            for cut in 0..book.len() {
                assert_eq!(read(&book[..cut]), None, "{at} {cut}");
            }
            assert_eq!(read(&[&book[..], &[0]].concat()), None);
            assert_eq!(read(&[&book[..], &[0; SLOT]].concat()), None);
            for hurt in 0..book.len() {
                let mut bad = book.clone();
                bad[hurt] ^= 1;
                assert_eq!(read(&bad), None, "{at} {hurt}");
            }
            if at < 3 {
                let slot = start + at * SLOT;
                let mut wrong = book.clone();
                wrong[slot..slot + NOTE].copy_from_slice(&note(entry(at as u64 + 1)));
                assert_eq!(read(&wrong), None);
                book[slot..slot + NOTE].copy_from_slice(&note(entry(at as u64)));
            }
        }
        // 当中一格没写上的
        book[start + SLOT..start + 2 * SLOT].fill(0);
        assert_eq!(read(&book), None);
        // 一件也没有的单子
        let empty = begin(&[]);
        assert_eq!(read(&empty).map(|book| (book.last, book.end)), Some((None, SLOT)));
    }

    #[test]
    fn the_book_keeps_the_list_and_the_last_whole_note() {
        let list = bytes(r"\??\C:\a|||");
        let mut book = old(&list);
        let mut told = Book { list: &list, last: None, end: book.len(), step: NOTE };
        assert_eq!(read(&book), Some(told));
        let notes = [
            Note { at: 0, who: Some(A), revision: None },
            Note { at: 1, who: None, revision: None },
            Note { at: 4, who: Some(B), revision: Some(Revision::of(b"new")) },
        ];
        for one in notes {
            let whole = [&book[..], &note(one)].concat();
            // 写了一半没了：还是前一条，下一条盖在这半条上
            for cut in book.len()..whole.len() {
                assert_eq!(read(&whole[..cut]), Some(told), "{cut}");
            }
            book = whole;
            told = Book { list: &list, last: Some(one), end: book.len(), step: NOTE };
            assert_eq!(read(&book), Some(told));
        }
        // 从头到末条，哪怕只有一个字节坏了，也不能拿前一条当作进度。
        for hurt in 0..book.len() {
            let mut bad = book.clone();
            bad[hurt] ^= 1;
            assert_eq!(read(&bad), None, "{hurt}");
        }
        for cut in 0..HEAD + list.len() {
            assert_eq!(read(&book[..cut]), None, "{cut}");
        }
        // 记录本身完整，次序不对也不能接着做。
        for repeated in notes {
            assert_eq!(read(&[&book[..], &note(repeated)].concat()), None);
        }
    }

    /// ADR 0321：新旧两种记录可以相接。旧版认的源件位置和整条校验不能变。
    #[test]
    fn revisions_keep_the_old_record_boundaries() {
        let mut data = old(&[]);
        for (n, revision) in [Some(Revision::of(b"a")), None, Some(Revision::of(b"b"))].into_iter().enumerate() {
            let entry = Note { at: n as u64, who: Some(B), revision };
            let bytes = note(entry);
            assert_eq!(bytes.len(), 40);
            assert_ne!(bytes[8..16], [0; 8]);
            assert_eq!(bytes[16..24], B.inode.to_le_bytes());
            assert_eq!(bytes[24..32], B.born.to_le_bytes());
            assert_eq!(bytes[32..], sum(&bytes[..32]).to_le_bytes());
            data.extend(bytes);
            assert_eq!(read(&data).and_then(|book| book.last), Some(entry));
        }
        let last = data.len() - NOTE;
        data[last + 8..last + 16].copy_from_slice(&2_u64.to_le_bytes());
        let check = sum(&data[last..last + 32]);
        data[last + 32..].copy_from_slice(&check.to_le_bytes());
        assert!(read(&data).is_none());
    }

    #[test]
    fn a_step_cut_short_is_done_again_only_while_the_file_is_still_there() {
        let last = Some(Note { at: 2, who: Some(A), revision: None });
        assert_eq!(resume(None, 0, Some(A)), Step::New);
        assert_eq!(resume(last, 1, Some(A)), Step::Done);
        assert_eq!(resume(last, 2, Some(A)), Step::Again);
        // 那个名字上已经是别的文件了、什么都没有了：做成了
        assert_eq!(resume(last, 2, Some(B)), Step::Done);
        assert_eq!(resume(last, 2, None), Step::Done);
        assert_eq!(resume(last, 3, Some(A)), Step::New);
        // 上回看的时候就没有：不管现在有什么
        assert_eq!(resume(Some(Note { at: 2, who: None, revision: None }), 2, Some(B)), Step::Done);
        assert_eq!(resume(Some(Note { at: 2, who: None, revision: None }), 2, None), Step::Done);
    }

    /// firefox/devpath：同一个文件的几种根。每个盘分别放在源和准盖掉的目标，
    /// 连大小写混写、两种记号和多位卷号一起核对。卷号和盘符按底座的 QueryDosDevice 配对。
    #[test]
    fn alternate_names_record_both_ends() {
        for drive in b'A'..=b'Z' {
            let letter = char::from(drive.to_ascii_lowercase());
            let number = crate::names::DEVICE_NUMBER_OF_A + u32::from(drive - b'A');
            let mut paths = vec![
                format!(r"\DosDevices\{letter}:\a"),
                format!(r"\global??\{letter}:\a"),
                format!(r"\Device\HarddiskVolume{number}\a"),
                format!(r"\??\GLOBALROOT\device\harddiskvolume{number}\a"),
                format!(r"\??\GLOBALROOT\??\{letter}:\a"),
            ];
            if drive == b'C' {
                paths.push(r"\SystemRoot\a".to_owned());
            }
            for path in paths {
                let one = roots(&bytes(&format!(r"*1{path}|||")));
                assert_eq!(one.letters, 1 << (drive - b'A'), "{path}");
                assert!(one.aliases);
                let list = bytes(&format!(r"\??\B:\temp|*2!{path}||"));
                let two = roots(&list);
                assert_eq!(two.letters, one.letters | 2);
                assert!(two.aliases);
                assert_eq!(parse(&wide(&path)).map(|p| p.drive), Ok(drive));
            }
        }
    }

    /// devpath 的 volume_zero_first、volume_number_x 和 no_device；管道、空设备
    /// 也不指向盘。一个普通名与一个别名指向同盘，仍须知道这张单用过别名。
    #[test]
    fn aliases_are_not_inferred_from_the_drive_mask() {
        for other in [
            r"\Device\HarddiskVolume03\x",
            r"\Device\HarddiskVolume3x\x",
            r"\Device\NoSuchDevice\x",
            r"\??\pipe\C:\x",
            r"\Device\Null",
            r"\??\GLOBALROOT\Device\NamedPipe\C:\x",
        ] {
            let got = roots(&bytes(&format!(r"\??\C:\x||{other}|||")));
            assert_eq!((got.letters, got.aliases), (4, false), "{other}");
        }
        let got = roots(&bytes(r"\??\C:\a|!\SystemRoot\b||"));
        assert_eq!((got.letters, got.aliases), (4, true));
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
