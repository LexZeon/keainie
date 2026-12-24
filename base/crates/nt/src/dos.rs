// SPDX-License-Identifier: LGPL-2.1-or-later
//! 文件的名字（ADR 0157）：`\??\X:\a\b` 拆成盘符和一段一段的名字，不碰 Mac。
//! 规则照 tools/nt-answers/q_attributes.h 的答案（题目名写在规则旁边），没问过的写着「没问过」。
//! 不合法的字符照文档「Naming Files, Paths, and Namespaces」：`< > " / | ? *` 和 1～31。冒号是 NTFS 的流，底座还没有，留给找的时候报找不到。

use crate::names::Name;
use crate::Status;

const BACKSLASH: u16 = b'\\' as u16;

/// 名字指的是什么。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    /// 某个盘上的文件或文件夹。`parts` 空着是盘的根
    File(FilePath),
    /// `\??\NUL`：NUL 设备
    Nul,
    /// `\Device\Afd`、`\Device\Afd\随便什么`：套接字（Net/afd_open；libuv、wepoll、mio 在后面加自己的名字）
    Socket,
    /// `\??\pipe\名字`：命名管道（ADR 0173）。名字照程序写的，大小写由管道那边不分
    Pipe(Vec<u16>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FilePath {
    /// 大写的盘符
    pub drive: u8,
    pub parts: Vec<Vec<u16>>,
    /// 名字最后带反斜杠：只能是文件夹
    pub must_be_folder: bool,
}

/// 拆开程序给的名字。先查整个名字的写法，再去找（写法不对和找不到一起来时，报写法不对：没问过）。
pub fn parse(name: &Name) -> Result<Target, Status> {
    // 相对于一个打开的文件夹：还没做
    if name.root != 0 {
        return Err(Status::NOT_IMPLEMENTED);
    }
    // 名字是空的、没有名字、不从根写起：C000003B（/empty_name、/null_name、/relative_without_root）
    let text = name.text.as_deref().unwrap_or_default();
    if text.first() != Some(&BACKSLASH) {
        return Err(Status::OBJECT_PATH_SYNTAX_BAD);
    }
    if let Some(rest) = strip(text, r"\Device\Afd") {
        if rest.is_empty() || rest[0] == BACKSLASH {
            return Ok(Target::Socket);
        }
    }
    // 别的根（`\Device\…` 这些）：没问过，找不到
    let Some(rest) = strip(text, r"\??\") else { return Err(Status::OBJECT_PATH_NOT_FOUND) };
    if same_letters(rest, "NUL") {
        return Ok(Target::Nul);
    }
    let (device, below) = match rest.iter().position(|c| *c == BACKSLASH) {
        Some(at) => (&rest[..at], Some(&rest[at + 1..])),
        None => (rest, None),
    };
    if let (true, Some(name)) = (same_letters(device, "pipe"), below) {
        // `\??\pipe\` 后面没有名字：C0000033（NtCreateNamedPipeFile/pipe_folder_itself）
        return if name.is_empty() { Err(Status::OBJECT_NAME_INVALID) } else { Ok(Target::Pipe(name.to_vec())) };
    }
    let drive = match rest {
        [letter, colon, ..] if *colon == u16::from(b':') && is_letter(*letter) => (*letter as u8).to_ascii_uppercase(),
        // `\??\` 下面没有的东西，后面还有一段：C000003A（NtCreateNamedPipeFile/missing_device）
        _ if below.is_some() => return Err(Status::OBJECT_PATH_NOT_FOUND),
        // 后面没有了：没问过，找不到
        _ => return Err(Status::OBJECT_NAME_NOT_FOUND),
    };
    let mut tail = match &rest[2..] {
        // 只有盘符：C000000D（/drive_only）
        [] => return Err(Status::INVALID_PARAMETER),
        [first, tail @ ..] if *first == BACKSLASH => tail,
        // `\??\C:a`：没问过，找不到
        _ => return Err(Status::OBJECT_NAME_NOT_FOUND),
    };
    // 结尾的反斜杠：文件夹可以（/folder_trailing_backslash），文件不行（/file_trailing_backslash，找的时候报）
    let must_be_folder = tail.last() == Some(&BACKSLASH) || tail.is_empty();
    if let [rest @ .., last] = tail {
        if *last == BACKSLASH {
            tail = rest;
        }
    }
    let parts: Vec<Vec<u16>> =
        if tail.is_empty() { Vec::new() } else { tail.split(|c| *c == BACKSLASH).map(<[u16]>::to_vec).collect() };
    if parts.iter().any(|part| !legal(part)) {
        return Err(Status::OBJECT_NAME_INVALID);
    }
    Ok(Target::File(FilePath { drive, parts, must_be_folder }))
}

/// 一段名字合不合法：空的（多一个反斜杠，/double_backslash）、`.`、`..`（/dot、/dot_dot）、带不合法的字符（/forward_slash、/star）都不行。
/// 结尾的点不去掉，照原样找（/trailing_dot）。
fn legal(part: &[u16]) -> bool {
    let dots = |n: usize| part.len() == n && part.iter().all(|c| *c == u16::from(b'.'));
    !part.is_empty()
        && !dots(1)
        && !dots(2)
        && part.iter().all(|&c| c >= 0x20 && !b"<>\"/|?*".iter().any(|&b| u16::from(b) == c))
}

fn is_letter(c: u16) -> bool {
    u8::try_from(c).is_ok_and(|c| c.is_ascii_alphabetic())
}

fn same_letters(text: &[u16], ascii: &str) -> bool {
    text.len() == ascii.len()
        && text.iter().zip(ascii.bytes()).all(|(&c, b)| u8::try_from(c).is_ok_and(|c| c.eq_ignore_ascii_case(&b)))
}

fn strip<'a>(text: &'a [u16], prefix: &str) -> Option<&'a [u16]> {
    let n = prefix.len();
    (text.len() >= n && same_letters(&text[..n], prefix)).then(|| &text[n..])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_str(text: &str) -> Result<Target, Status> {
        parse(&Name::absolute(text, 0x40))
    }
    fn file(drive: u8, parts: &[&str], must_be_folder: bool) -> Result<Target, Status> {
        let parts = parts.iter().map(|p| p.encode_utf16().collect()).collect();
        Ok(Target::File(FilePath { drive, parts, must_be_folder }))
    }

    #[test]
    fn names_are_split_like_windows() {
        assert_eq!(parse_str(r"\??\C:\a\b.txt"), file(b'C', &["a", "b.txt"], false));
        assert_eq!(parse_str(r"\??\c:\a\"), file(b'C', &["a"], true));
        assert_eq!(parse_str(r"\??\C:\"), file(b'C', &[], true));
        assert_eq!(parse_str(r"\??\C:\a\b.txt."), file(b'C', &["a", "b.txt."], false));
        assert_eq!(parse_str(r"\??\nul"), Ok(Target::Nul));
        assert_eq!(parse_str(r"\??\PIPE\a\b"), Ok(Target::Pipe("a\\b".encode_utf16().collect())));
        assert_eq!(parse_str(r"\??\pipe\"), Err(Status::OBJECT_NAME_INVALID));
        assert_eq!(parse_str(r"\??\missing\pipe"), Err(Status::OBJECT_PATH_NOT_FOUND));
        assert_eq!(parse_str(r"\??\missing"), Err(Status::OBJECT_NAME_NOT_FOUND));
        assert_eq!(parse_str(r"\??\C:"), Err(Status::INVALID_PARAMETER));
        for bad in [r"\??\C:\a\\b", r"\??\C:\a/b", r"\??\C:\.\b", r"\??\C:\a\..", r"\??\C:\a*", r"\??\C:\a\\"] {
            assert_eq!(parse_str(bad), Err(Status::OBJECT_NAME_INVALID), "{bad}");
        }
        assert_eq!(parse_str("a.txt"), Err(Status::OBJECT_PATH_SYNTAX_BAD));
        assert_eq!(parse_str(""), Err(Status::OBJECT_PATH_SYNTAX_BAD));
        assert_eq!(parse(&Name { root: 0, text: None, flags: 0 }), Err(Status::OBJECT_PATH_SYNTAX_BAD));
    }
}
