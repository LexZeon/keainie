// SPDX-License-Identifier: LGPL-2.1-or-later
//! 文件的名字（ADR 0157）：`\??\X:\a\b` 拆成盘符和一段一段的名字，不碰 Mac。
//! 规则照 tools/nt-answers/q_attributes.h 的答案（题目名写在规则旁边），没问过的写着「没问过」。
//! 不合法的字符照文档「Naming Files, Paths, and Namespaces」：`< > " / | ? *` 和 1～31。冒号是 NTFS 的流，留给打开文件的一侧区分默认流和还没做的命名流。

use crate::control::whole::Which;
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
    /// `\??\CONIN$`、`\??\CONOUT$`、`\??\CON`：控制台（conopen.c）
    Console(crate::console::Named),
    /// `\Device\Afd`、`\Device\Afd\随便什么`：套接字（Net/afd_open；libuv、wepoll、mio 在后面加自己的名字）
    Socket,
    /// Wine 的 kernelbase 在 CreatePseudoConsole 里开的服务端
    ConsoleServer,
    ConsoleConnection,
    ConsoleBuffer,
    /// `\??\Nsi`：问网卡、地址、路由的设备（[`crate::adapters`]，Adapters/device_open_0）
    Network,
    /// `\??\KeainieParked`：我们自己的 dll 拿它当「能等、能撤」的句柄（host 的 `parked`）。真 Windows 没有这个名字
    Parked,
    /// `\??\pipe\名字`：命名管道（ADR 0173）。名字照程序写的，大小写由管道那边不分
    Pipe(Vec<u16>),
    /// `\??\pipe\` 自己、`\Device\NamedPipe\`：等有空的实例（WaitNamedPipe）在它上面问，也能照它的句柄写管道的名字（[`below_pipes`]）
    PipeRoot,
    /// 同上，后面不带反斜杠：那个设备，不是它里面的根，照它写名字不行（piperoot.c 的 `open_device`、`under_the_device`）
    PipeDevice,
    /// `\??\PhysicalDrive0`、光一个盘符的 `\??\C:`：把盘当设备打开（[`crate::control::whole`]）。光一个盘符的 [`parse`] 答 C000000D，
    /// 打开的那几个调用自己认（[`drive_alone`]）
    Whole(Which),
    /// `\??\MountPointManager`：哪个卷挂在哪个盘符上
    MountPoints,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FilePath {
    /// 大写的盘符
    pub drive: u8,
    pub parts: Vec<Vec<u16>>,
    /// 名字最后带反斜杠：只能是文件夹
    pub must_be_folder: bool,
}

/// 照一个打开着的文件夹写的名字，拆成一段一段的，第二个同 [`FilePath::must_be_folder`]（文档「OBJECT_ATTRIBUTES」的 RootDirectory；
/// 真 Windows Server 2025：relopen.c）。名字是空的说的是它自己，文件也行（`empty`、`on_a_file_empty`）；没有名字不行（`no_name`）；
/// 不能再从根写起（`leading_slash`、`whole_name`）
pub fn split_below(text: Option<&[u16]>) -> Result<(Vec<Vec<u16>>, bool), Status> {
    match text.ok_or(Status::OBJECT_NAME_INVALID)? {
        [] => Ok((Vec::new(), false)),
        [BACKSLASH, ..] => Err(Status::INVALID_PARAMETER),
        text => split(text, Vec::new()),
    }
}

/// [`split_below`]，`root` 不是文件夹，是放名字的目录（`\??`）：换成从根写起的
pub fn below(root: &str, text: Option<&[u16]>) -> Result<Vec<u16>, Status> {
    let text = text.ok_or(Status::OBJECT_NAME_INVALID)?;
    if text.first() == Some(&BACKSLASH) {
        return Err(Status::INVALID_PARAMETER);
    }
    let mut whole: Vec<u16> = root.encode_utf16().collect();
    if !text.is_empty() {
        if whole.last() != Some(&BACKSLASH) {
            whole.push(BACKSLASH);
        }
        whole.extend_from_slice(text);
    }
    Ok(whole)
}

/// 照管道的根（[`Target::PipeRoot`]）写的名字说的是哪个管道，空的是根自己：前面多一个反斜杠的，开的时候不算（`open_root_leading`），
/// 建的时候不行（`under_root_slash`）。建的时候名字是空的另有意思：没有名字的管道，叫的人先挑出去
pub fn below_pipes(text: Option<&[u16]>, making: bool) -> Result<Target, Status> {
    match text.ok_or(Status::OBJECT_NAME_INVALID)? {
        [] => Ok(Target::PipeRoot),
        [BACKSLASH, ..] if making => Err(Status::OBJECT_NAME_INVALID),
        [BACKSLASH, name @ ..] | name => Ok(Target::Pipe(name.to_vec())),
    }
}

/// 管道那个设备后面的：什么都没有是设备，只有反斜杠是根，再后面是管道的名字
fn pipes_after(rest: Option<&[u16]>) -> Target {
    match rest {
        None => Target::PipeDevice,
        Some([]) => Target::PipeRoot,
        Some(name) => Target::Pipe(name.to_vec()),
    }
}

/// 拆开程序给的名字。先查整个名字的写法，再去找（写法不对和找不到一起来时，报写法不对：没问过）。
pub fn parse(name: &Name) -> Result<Target, Status> {
    // 相对于一个打开的文件夹的，先换成从根写起的（[`below`]）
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
    let (drive, below, after) = match on_a_drive(text, 0)? {
        Root::Other(target) => return Ok(target),
        Root::Drive { drive, below, after } => (drive, below, after),
    };
    let tail = match after {
        // 只有盘符：C000000D（/drive_only）
        [] if below.is_none() => return Err(Status::INVALID_PARAMETER),
        [] => after,
        [first, tail @ ..] if *first == BACKSLASH => tail,
        // `\??\C:a`：没问过，找不到
        _ => return Err(Status::OBJECT_NAME_NOT_FOUND),
    };
    let above = below.map(|folder| folder.encode_utf16().collect()).into_iter().collect();
    let (parts, must_be_folder) = split(tail, above)?;
    Ok(Target::File(FilePath { drive, parts, must_be_folder }))
}

/// 盘或者文件夹下面的名字拆成一段一段，接在 `parts` 后面；第二个是 [`FilePath::must_be_folder`]
fn split(mut tail: &[u16], mut parts: Vec<Vec<u16>>) -> Result<(Vec<Vec<u16>>, bool), Status> {
    // 结尾的反斜杠：文件夹可以（/folder_trailing_backslash），文件不行（/file_trailing_backslash，找的时候报）
    let must_be_folder = tail.last() == Some(&BACKSLASH) || tail.is_empty();
    if let [rest @ .., BACKSLASH] = tail {
        tail = rest;
    }
    if !tail.is_empty() {
        parts.extend(tail.split(|c| *c == BACKSLASH).map(<[u16]>::to_vec));
    }
    // 中间有一段是 `.` 的说前面那段找不到，不说写法不对（relopen.c 的 `dot_inside`、`no_root_dot_inside`）；最后一段是 `.` 的、`..` 照样不对
    let last = parts.len().saturating_sub(1);
    let here = |(i, part): (usize, &Vec<u16>)| i < last && part[..] == [u16::from(b'.')];
    if parts.iter().enumerate().any(|(i, part)| !legal(part) && !here((i, part))) {
        return Err(Status::OBJECT_NAME_INVALID);
    }
    if parts.iter().enumerate().any(here) {
        return Err(Status::OBJECT_PATH_NOT_FOUND);
    }
    Ok((parts, must_be_folder))
}

/// 只写了盘、后面什么都没有的（`\??\C:`、`\Device\HarddiskVolume3`，[`parse`] 答 C000000D）：是哪个盘
pub fn drive_alone(name: &Name) -> Option<u8> {
    let text = name.text.as_deref().filter(|text| text.last() != Some(&BACKSLASH))?;
    let text = text.iter().copied().chain([BACKSLASH]).collect();
    match parse(&Name { root: name.root, text: Some(text), flags: name.flags }) {
        Ok(Target::File(path)) if path.parts.is_empty() => Some(path.drive),
        _ => None,
    }
}

/// 名字从哪儿写起
enum Root<'a> {
    /// 盘上的：盘符、从盘里哪个文件夹起、后面还有什么（反斜杠开头）
    Drive {
        drive: u8,
        below: Option<&'static str>,
        after: &'a [u16],
    },
    Other(Target),
}

/// 几种写法指着同一个盘（devpath.c）：`\??\C:`、`\DosDevices\C:`、`\GLOBAL??\C:`；盘的设备 `\Device\HarddiskVolume3`
/// （文档「QueryDosDevice」答的，几号是哪个盘符见 [`crate::names::DEVICE_NUMBER_OF_A`]）；`\SystemRoot`；
/// 前面再加 `\??\GLOBALROOT` 的（`globalroot`、`globalroot_dos`）
fn on_a_drive(text: &[u16], hops: u32) -> Result<Root<'_>, Status> {
    // 上面没有的设备：后面还有一段是 C000003A，没有了是 C0000034（`no_device`、`no_device_alone`、`volume_99_alone`）
    let missing = |more: bool| if more { Status::OBJECT_PATH_NOT_FOUND } else { Status::OBJECT_NAME_NOT_FOUND };
    if let Some(rest) = strip(text, r"\Device\") {
        let end = rest.iter().position(|c| *c == BACKSLASH).unwrap_or(rest.len());
        let (device, after) = rest.split_at(end);
        // 设备自己的名字，`\??\pipe`、`\??\NUL` 是指着它们的链接（piperoot.c 的 `open_device*`、`whole_device`、`null_device*`）
        if same_letters(device, "NamedPipe") {
            return Ok(Root::Other(pipes_after(after.split_first().map(|(_, name)| name))));
        }
        // Wine 的 AllocConsole 先建 Connection，接着才开两端，最后填 PEB。
        if same_letters(device, "ConDrv") {
            for (name, target) in [
                (r"\Input", Target::Console(crate::console::Named::This(crate::console::End::Input))),
                (r"\Output", Target::Console(crate::console::Named::This(crate::console::End::Output))),
                (r"\Connection", Target::ConsoleConnection),
            ] {
                if same_letters(after, name) {
                    return Ok(Root::Other(target));
                }
            }
        }
        if same_letters(device, "ConDrv") && same_letters(after, r"\ScreenBuffer") {
            return Ok(Root::Other(Target::ConsoleBuffer));
        }
        if same_letters(device, "ConDrv") && same_letters(after, r"\Server") {
            return Ok(Root::Other(Target::ConsoleServer));
        }
        if same_letters(device, "Null") && after.len() <= 1 {
            return Ok(Root::Other(Target::Nul));
        }
        if same_letters(device, "MountPointManager") && after.is_empty() {
            return Ok(Root::Other(Target::MountPoints));
        }
        if same_letters(device, "Harddisk0") && same_letters(after, r"\DR0") {
            return Ok(Root::Other(Target::Whole(Which::Disk)));
        }
        let drive = volume(device).ok_or(missing(!after.is_empty()))?;
        return Ok(Root::Drive { drive, below: None, after });
    }
    if let Some(after) = strip(text, r"\SystemRoot") {
        if after.is_empty() || after[0] == BACKSLASH {
            return Ok(Root::Drive { drive: b'C', below: Some("windows"), after });
        }
    }
    let rest = [r"\??\", r"\DosDevices\", r"\GLOBAL??\"].iter().find_map(|root| strip(text, root));
    // 别的根：没问过，找不到
    let Some(rest) = rest else { return Err(Status::OBJECT_PATH_NOT_FOUND) };
    if same_letters(rest, "NUL") {
        return Ok(Root::Other(Target::Nul));
    }
    if let Some(console) = crate::console::Named::of(rest) {
        return Ok(Root::Other(Target::Console(console)));
    }
    if same_letters(rest, "Nsi") {
        return Ok(Root::Other(Target::Network));
    }
    if same_letters(rest, "KeainieParked") {
        return Ok(Root::Other(Target::Parked));
    }
    if same_letters(rest, "MountPointManager") {
        return Ok(Root::Other(Target::MountPoints));
    }
    let (device, below) = match rest.iter().position(|c| *c == BACKSLASH) {
        Some(at) => (&rest[..at], Some(&rest[at + 1..])),
        None => (rest, None),
    };
    if same_letters(device, "pipe") {
        return Ok(Root::Other(pipes_after(below)));
    }
    // 整块盘（diskdev.c 的 opens）：后面有反斜杠的答 C0000001；只有 0 号
    if same_letters(device, "PhysicalDrive0") || same_letters(device, "Harddisk0Partition0") {
        return match below {
            None => Ok(Root::Other(Target::Whole(Which::Disk))),
            Some(_) => Err(Status::UNSUCCESSFUL),
        };
    }
    // 卷的另外几个名字：`HarddiskVolume3`、`Harddisk0Partition3`（号一样）、`Volume{…}`
    let partition = strip(device, "Harddisk0Partition").and_then(numbered);
    if let Some(drive) = volume(device).or(partition).or_else(|| crate::control::whole::volume_named(device)) {
        return Ok(Root::Drive { drive, below: None, after: &rest[device.len()..] });
    }
    match rest {
        [letter, colon, after @ ..] if *colon == u16::from(b':') && is_letter(*letter) => {
            Ok(Root::Drive { drive: (*letter as u8).to_ascii_uppercase(), below: None, after })
        }
        // 指回最上面，从头再看一遍。一遍遍写它的：没问过，八遍算找不到
        _ if below.is_some() && same_letters(device, "GLOBALROOT") && hops < 8 => {
            on_a_drive(&rest[device.len()..], hops + 1)
        }
        // `\??\` 下面没有的东西，后面还有一段：C000003A（NtCreateNamedPipeFile/missing_device）；后面没有了：没问过，找不到
        _ => Err(missing(below.is_some())),
    }
}

/// `HarddiskVolume3` 是哪个盘符。号前面不能有 0，后面不能有别的字（`volume_zero_first`、`volume_number_x`、`volume_no_number`）
fn volume(device: &[u16]) -> Option<u8> {
    strip(device, "HarddiskVolume").and_then(numbered)
}

/// 几号卷是哪个盘符
fn numbered(digits: &[u16]) -> Option<u8> {
    let digit = |c: &u16| char::from_u32((*c).into()).and_then(|c| c.to_digit(10));
    let number = match digits {
        [one] => digit(one).filter(|&n| n > 0)?,
        [ten, one] => digit(ten).filter(|&n| n > 0)? * 10 + digit(one)?,
        _ => return None,
    };
    let letter = u8::try_from(number.checked_sub(crate::names::DEVICE_NUMBER_OF_A)?).ok()?.checked_add(b'A')?;
    letter.is_ascii_uppercase().then_some(letter)
}

/// 一段名字合不合法：空的（多一个反斜杠，/double_backslash）、`.`、`..`（/dot、/dot_dot）、带不合法的字符（/forward_slash、/star）都不行。
/// 结尾的点不去掉，照原样找（/trailing_dot）。冒号后面是流的名字，什么字符都行（Ads/star、control），由 [`crate::stream::split`] 看。
pub fn legal(part: &[u16]) -> bool {
    let part = match part.iter().position(|&c| c == u16::from(b':')) {
        // 照文件的句柄写的 `:s`（Ads/below_file），前面没有名字
        Some(0) => return true,
        Some(at) => &part[..at],
        None => part,
    };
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
        // conopen.c：`device_conout`、`question_conout` 和 `CONOUT$` 一样，后面还有一段的是 C000003A（`conout_below`）
        let output = crate::console::Named::This(crate::console::End::Output);
        // Wine 的 AllocConsole 和 AttachConsole 打开的三个设备名。
        assert_eq!(parse_str(r"\Device\ConDrv\Server"), Ok(Target::ConsoleServer));
        assert_eq!(parse_str(r"\Device\ConDrv\Connection"), Ok(Target::ConsoleConnection));
        assert_eq!(parse_str(r"\Device\ConDrv\Output"), Ok(Target::Console(output)));
        let input = crate::console::Named::This(crate::console::End::Input);
        assert_eq!(parse_str(r"\Device\ConDrv\Input"), Ok(Target::Console(input)));
        assert_eq!(parse_str(r"\??\conout$"), Ok(Target::Console(output)));
        assert_eq!(parse_str(r"\??\CONOUT$\a"), Err(Status::OBJECT_PATH_NOT_FOUND));
        assert_eq!(parse_str(r"\??\NSI"), Ok(Target::Network));
        assert_eq!(parse_str(r"\??\KeainieParked"), Ok(Target::Parked));
        // 盘和卷（diskdev.c 的 opens）
        for whole in [r"\??\PhysicalDrive0", r"\??\PHYSICALDRIVE0", r"\Device\Harddisk0\DR0"] {
            assert_eq!(parse_str(whole), Ok(Target::Whole(Which::Disk)), "{whole}");
        }
        assert_eq!(parse_str(r"\??\PhysicalDrive0\"), Err(Status::UNSUCCESSFUL));
        assert_eq!(parse_str(r"\??\PhysicalDrive9"), Err(Status::OBJECT_NAME_NOT_FOUND));
        assert_eq!(parse_str(r"\??\MountPointManager"), Ok(Target::MountPoints));
        for root in [r"\??\HarddiskVolume3\", r"\??\Harddisk0Partition3\"] {
            assert_eq!(parse_str(root), file(b'C', &[], true), "{root}");
        }
        assert_eq!(parse_str(r"\??\Nsi2"), Err(Status::OBJECT_NAME_NOT_FOUND));
        assert_eq!(parse_str(r"\??\PIPE\a\b"), Ok(Target::Pipe("a\\b".encode_utf16().collect())));
        assert_eq!(parse_str(r"\??\pipe\"), Ok(Target::PipeRoot));
        // 设备自己的名字（piperoot.c）
        assert_eq!(parse_str(r"\??\pipe"), Ok(Target::PipeDevice));
        assert_eq!(parse_str(r"\device\namedpipe"), Ok(Target::PipeDevice));
        assert_eq!(parse_str(r"\Device\NamedPipe\"), Ok(Target::PipeRoot));
        assert_eq!(parse_str(r"\Device\NamedPipe\a\b"), Ok(Target::Pipe("a\\b".encode_utf16().collect())));
        assert_eq!(parse_str(r"\Device\NamedPipeX"), Err(Status::OBJECT_NAME_NOT_FOUND));
        assert_eq!(parse_str(r"\Device\Null"), Ok(Target::Nul));
        assert_eq!(parse_str(r"\Device\Null\"), Ok(Target::Nul));
        // 照根的句柄写的
        let below = |name: &str, making| below_pipes(Some(&name.encode_utf16().collect::<Vec<_>>()), making);
        let a = || Ok(Target::Pipe("a".encode_utf16().collect()));
        assert_eq!((below("a", true), below("a", false), below(r"\a", false)), (a(), a(), a()));
        assert_eq!(below(r"\a", true), Err(Status::OBJECT_NAME_INVALID));
        assert_eq!(
            (below("", false), below_pipes(None, false)),
            (Ok(Target::PipeRoot), Err(Status::OBJECT_NAME_INVALID))
        );
        assert_eq!(parse_str(r"\??\missing\pipe"), Err(Status::OBJECT_PATH_NOT_FOUND));
        assert_eq!(parse_str(r"\??\missing"), Err(Status::OBJECT_NAME_NOT_FOUND));
        assert_eq!(parse_str(r"\??\C:"), Err(Status::INVALID_PARAMETER));
        for bad in
            [r"\??\C:\a\\b", r"\??\C:\a/b", r"\??\C:\a\.", r"\??\C:\a\..", r"\??\C:\..\b", r"\??\C:\a*", r"\??\C:\a\\"]
        {
            assert_eq!(parse_str(bad), Err(Status::OBJECT_NAME_INVALID), "{bad}");
        }
        let alone = |text: &str| drive_alone(&Name::absolute(text, 0x40));
        assert_eq!((alone(r"\??\q:"), alone(r"\??\GLOBALROOT\Device\HarddiskVolume4")), (Some(b'Q'), Some(b'D')));
        assert_eq!((alone(r"\??\C:\"), alone(r"\??\C:\a"), alone(r"\??\nul"), alone("")), (None, None, None, None));
        assert_eq!(parse_str(r"\??\C:\.\b"), Err(Status::OBJECT_PATH_NOT_FOUND));
        assert_eq!(parse_str(r"\??\C:\.\b*"), Err(Status::OBJECT_NAME_INVALID));
        assert_eq!(parse_str("a.txt"), Err(Status::OBJECT_PATH_SYNTAX_BAD));
        assert_eq!(parse_str(""), Err(Status::OBJECT_PATH_SYNTAX_BAD));
        assert_eq!(parse(&Name { root: 0, text: None, flags: 0 }), Err(Status::OBJECT_PATH_SYNTAX_BAD));
    }

    /// 照开着的文件夹写的（relopen.c）
    #[test]
    fn names_below_an_open_folder() {
        let split = |text: &str| {
            let (parts, folder) = split_below(Some(&text.encode_utf16().collect::<Vec<_>>()))?;
            Ok((parts.iter().map(|part| String::from_utf16(part).unwrap()).collect::<Vec<_>>().join("|"), folder))
        };
        let good = |parts: &str, folder| Ok((parts.to_string(), folder));
        for (text, want) in [
            ("b.txt", good("b.txt", false)),
            (r"b\c", good("b|c", false)),
            (r"b\", good("b", true)),
            ("", good("", false)),
            (r"\b", Err(Status::INVALID_PARAMETER)),
            (r"\", Err(Status::INVALID_PARAMETER)),
            ("..", Err(Status::OBJECT_NAME_INVALID)),
            (r"b\..\c", Err(Status::OBJECT_NAME_INVALID)),
            (r"b\\c", Err(Status::OBJECT_NAME_INVALID)),
            (r".\c", Err(Status::OBJECT_PATH_NOT_FOUND)),
        ] {
            assert_eq!(split(text), want, "{text}");
        }
        assert_eq!(split_below(None), Err(Status::OBJECT_NAME_INVALID));
        let whole = below(r"\??", Some(&r"C:\a".encode_utf16().collect::<Vec<_>>())).unwrap();
        assert_eq!(String::from_utf16(&whole).unwrap(), r"\??\C:\a");
    }

    /// 不从 `\??\` 写起的（真 Windows：devpath.c）
    #[test]
    fn other_roots_lead_to_the_same_drives() {
        let want = file(b'C', &["Windows", "a.dll"], false);
        for same in [
            r"\Device\HarddiskVolume3\Windows\a.dll",
            r"\device\harddiskvolume3\Windows\a.dll",
            r"\DosDevices\C:\Windows\a.dll",
            r"\GLOBAL??\c:\Windows\a.dll",
            r"\??\GLOBALROOT\Device\HarddiskVolume3\Windows\a.dll",
            r"\??\GLOBALROOT\??\C:\Windows\a.dll",
        ] {
            assert_eq!(parse_str(same), want, "{same}");
        }
        assert_eq!(parse_str(r"\Device\HarddiskVolume26\a"), file(b'Z', &["a"], false));
        assert_eq!(parse_str(r"\Device\HarddiskVolume3\"), file(b'C', &[], true));
        assert_eq!(parse_str(r"\Device\HarddiskVolume3"), Err(Status::INVALID_PARAMETER), "盘本身，和 `C:` 一样");
        assert_eq!(parse_str(r"\Device\HarddiskVolume3\a\..\a"), Err(Status::OBJECT_NAME_INVALID));
        assert_eq!(parse_str(r"\SystemRoot\System32\a.dll"), file(b'C', &["windows", "System32", "a.dll"], false));
        assert_eq!(parse_str(r"\SystemRooted\a.dll"), Err(Status::OBJECT_PATH_NOT_FOUND));
        for missing in [
            "HarddiskVolume999",
            "HarddiskVolume27",
            "HarddiskVolume0",
            "HarddiskVolume03",
            "HarddiskVolume3x",
            "HarddiskVolume",
            "NoSuch",
        ] {
            assert_eq!(parse_str(&format!(r"\Device\{missing}\a")), Err(Status::OBJECT_PATH_NOT_FOUND), "{missing}");
            assert_eq!(parse_str(&format!(r"\Device\{missing}")), Err(Status::OBJECT_NAME_NOT_FOUND), "{missing}");
        }
        let around = format!(r"\??{}\C:\a", r"\GLOBALROOT\??".repeat(100));
        assert_eq!(parse_str(&around), Err(Status::OBJECT_PATH_NOT_FOUND));
    }
}
