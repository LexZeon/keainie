// SPDX-License-Identifier: LGPL-2.1-or-later
//! 32 位那一边看到的登记项。
//!
//! 64 位的 Windows 上，32 位程序写 `HKLM\Software\X`，落到的是 `HKLM\Software\Wow6432Node\X`，两种程序各有一份；字体、文件关联这些
//! 两边是同一份（文档「Registry Redirector」「Registry Keys Affected by WOW64」）。哪几把共用，照真 Windows 2025 答的
//! （tools/nt-answers/wowreg.c，64 位、32 位程序各问一遍）：文档的表里写着共用的，`TransactionServer`、`Language Pack`、
//! `Shared Tools\MSInfo` 三把其实各有一份。
//!
//! 看哪一边是开键的那一刻定的：标志 `KEY_WOW64_32KEY`、`KEY_WOW64_64KEY`（文档「Accessing an Alternate Registry View」），
//! 没给的 32 位程序看自己那边，拿着 64 位那边的键往下开的还在那边（from_high_0）。算的都是从根起的整条路径（[`narrow`]）。
//! 两边是同一把的，光看路径分不出是从哪边开的：真 Windows 在打开的那一次上做了记号（wowmark.c 的 tags_*），往下开的跟着
//! （classes_high_none），写进去的字也不改（[`stays_high`]）。

use super::{same_name, BACKSLASH};
use crate::Status;

pub const KEY_WOW64_64KEY: u32 = 0x100;
pub const KEY_WOW64_32KEY: u32 = 0x200;

/// 链接的目标写在这个值里（文档「Registry Value Types」的 REG_LINK）
pub const LINK_VALUE: &str = "SymbolicLinkValue";
const NODE: &str = "Wow6432Node";
/// `Classes` 下面的那把，真 Windows 上全是大写
const CLASSES_NODE: &str = "WOW6432Node";
/// wowreg.c 的 LM 各项。共用的键按相同的前几段放在一起，开键时每组只比一次前缀。
/// 建种子里的链接也用这张表，顺序不变。
const SHARED: &[(&[&str], &[&str])] = &[
    (&[], &[r"Clients", r"Policies", r"RegisteredApplications"]),
    (
        &["Microsoft"],
        &[
            r"COM3",
            r"Cryptography\Calais\Current",
            r"Cryptography\Calais\Readers",
            r"Cryptography\Services",
            r"CTF\SystemShared",
            r"CTF\TIP",
            r"DFS",
            r"Driver Signing",
            r"EnterpriseCertificates",
            r"EventSystem",
            r"MSMQ",
            r"Non-Driver Signing",
            r"Notepad\DefaultFonts",
            r"OLE",
            r"RAS",
            r"RPC",
            r"SystemCertificates",
            r"TermServLicensing",
        ],
    ),
    (
        &["Microsoft", "Windows", "CurrentVersion"],
        &[
            r"App Paths",
            r"Control Panel\Cursors\Schemes",
            r"Explorer\AutoplayHandlers",
            r"Explorer\DriveIcons",
            r"Explorer\KindMap",
            r"Group Policy",
            r"Policies",
            r"PreviewHandlers",
            r"Setup",
            r"Telephony\Locations",
        ],
    ),
    (
        &["Microsoft", "Windows NT", "CurrentVersion"],
        &[
            r"Console",
            r"FontDpi",
            r"FontLink",
            r"FontMapper",
            r"Fonts",
            r"FontSubstitutes",
            r"Gre_Initialize",
            r"Image File Execution Options",
            r"NetworkCards",
            r"Perflib",
            r"Ports",
            r"Print",
            r"ProfileList",
            r"Time Zones",
        ],
    ),
];
/// `Classes` 下面各有一份的，别的都是同一把
const OWN_CLASSES: [&str; 5] = ["CLSID", "DirectShow", "Interface", "Media Type", "MediaFoundation"];

/// 32 位那边共用的那几把是链接，指着 64 位那边同一个位置的；32 位那边的 `Classes` 指着 `Classes\Wow6432Node`（真 Windows 上拿
/// 64 位那边的眼睛看 `Wow6432Node\…\Fonts`，名字答的也是没有 Wow6432Node 的那把）。答链接在哪、指着哪，都从 `\REGISTRY` 写起
pub fn links() -> Vec<(String, String)> {
    let software = r"\REGISTRY\MACHINE\SOFTWARE";
    let shared = SHARED.iter().flat_map(|&(head, names)| {
        let prefix = head.iter().map(|part| format!(r"\{part}")).collect::<String>();
        names
            .iter()
            .map(move |name| (format!(r"{software}\{NODE}{prefix}\{name}"), format!(r"{software}{prefix}\{name}")))
    });
    shared.chain([(format!(r"{software}\{NODE}\Classes"), format!(r"{software}\Classes\{CLASSES_NODE}"))]).collect()
}

/// [`narrow`]，路径一段段的
pub fn narrow_parts(parts: &[String]) -> Option<Vec<String>> {
    let whole: Vec<u16> =
        parts.iter().flat_map(|part| format!(r"\{part}").encode_utf16().collect::<Vec<_>>()).collect();
    let low = String::from_utf16_lossy(&narrow(&whole)?);
    Some(low.split('\\').skip(1).map(str::to_string).collect())
}

/// [`reword`]，路径一段段的；不用换的原样还
pub fn reword_text(parts: &[String], text: &str) -> String {
    let path: Vec<u16> = parts.join(r"\").encode_utf16().collect();
    let text: Vec<u16> = text.encode_utf16().collect();
    String::from_utf16_lossy(&reword(&path, &text).unwrap_or(text))
}

fn is(part: &[u16], name: &str) -> bool {
    part.len() == name.len()
        && part.iter().zip(name.bytes()).all(|(&a, b)| u8::try_from(a).is_ok_and(|a| a.eq_ignore_ascii_case(&b)))
}

/// `path` 在 `head` 里面或者就是它
fn under(path: &[&[u16]], head: &str) -> bool {
    let mut parts = path.iter();
    head.split('\\').all(|name| parts.next().is_some_and(|part| is(part, name)))
}

fn shared(path: &[&[u16]]) -> bool {
    SHARED.iter().any(|&(head, names)| {
        let Some((prefix, rest)) = path.split_at_checked(head.len()) else { return false };
        !rest.is_empty()
            && prefix.iter().zip(head).all(|(part, name)| is(part, name))
            && names.iter().any(|name| under(rest, name))
    })
}

/// 从根起的整条路径（`\REGISTRY\MACHINE\…`）在 32 位那一边是哪一把。两边一样的是 None
pub fn narrow(path: &[u16]) -> Option<Vec<u16>> {
    // wowmark.c 的 native_twice_root、native_end_twice_whole：跳过空段。常见路径只在栈上借用各段。
    let mut parts = path.split(|&unit| unit == BACKSLASH).filter(|part| !part.is_empty());
    let mut short = [&[][..]; 12];
    for (i, slot) in short.iter_mut().enumerate() {
        let Some(part) = parts.next() else { return redirect(path, &short[..i]) };
        *slot = part;
    }
    let Some(next) = parts.next() else { return redirect(path, &short) };
    let long: Vec<_> = short.into_iter().chain([next]).chain(parts).collect();
    redirect(path, &long)
}

fn redirect(path: &[u16], parts: &[&[u16]]) -> Option<Vec<u16>> {
    let [root, hive, first, tail @ ..] = parts else { return None };
    let strip = |rest: &[&[u16]]| usize::from(rest.first().is_some_and(|part| is(part, NODE)));
    let classes;
    let (keep, rest) = if is(hive, "MACHINE") && is(first, "SOFTWARE") {
        let rest = &tail[strip(tail)..];
        let Some((class, inner)) = rest.split_first().filter(|(part, _)| is(part, "Classes")) else {
            return join(path, &parts[..3], (!shared(rest)).then_some(NODE), rest);
        };
        classes = [*root, *hive, *first, *class];
        (&classes[..], inner)
    } else if is(hive, "USER") && matches!(tail, [soft, class, ..] if is(soft, "Software") && is(class, "Classes")) {
        parts.split_at(5)
    } else if is(hive, "USER") && of_classes(first) {
        parts.split_at(3)
    } else {
        return None;
    };
    // `Classes\Wow6432Node` 自己照原样
    let inner = &rest[if rest.len() > 1 { strip(rest) } else { 0 }..];
    let own = inner.first().is_some_and(|part| OWN_CLASSES.iter().any(|name| is(part, name)));
    join(path, keep, own.then_some(CLASSES_NODE), inner)
}

fn join(old: &[u16], keep: &[&[u16]], node: Option<&str>, rest: &[&[u16]]) -> Option<Vec<u16>> {
    let mut new = Vec::with_capacity(old.len() + NODE.len() + 1);
    let append = |out: &mut Vec<u16>, parts: &[&[u16]]| {
        for part in parts {
            out.push(BACKSLASH);
            out.extend_from_slice(part);
        }
    };
    append(&mut new, keep);
    if let Some(node) = node {
        new.push(BACKSLASH);
        new.extend(node.encode_utf16());
    }
    append(&mut new, rest);
    (!same_name(&new, old)).then_some(new)
}

/// 开键、建键时给的标志说看哪一边。`from` 是从哪把键往下开（没有的是空的，`name` 就是整条路径）。
/// `low` 是 32 位程序，或父键选了 32 位视图且这次没给标志（wowmark.c 的 root_low_none）。
/// `high` 是 `from` 那一次是看着 64 位那边开的。要看 32 位那边、又不是同一把的，答该开的整条路径；照原样开的是 None
pub fn look(from: &[u16], name: &[u16], access: u32, low: bool, high: bool) -> Result<Option<Vec<u16>>, Status> {
    match (access & KEY_WOW64_32KEY != 0, access & KEY_WOW64_64KEY != 0) {
        // 两种都要：32 位的系统调用不答应（native_3）；64 位的不看这两位，kernelbase 自己先说
        (true, true) if low => return Err(Status::INVALID_PARAMETER),
        (true, true) | (false, true) => return Ok(None),
        (true, false) => {}
        // 没说的：父键选过视图的沿用那边，否则看程序自己的那边。
        (false, false) if !low || high || (!from.is_empty() && narrow(from).is_some()) => return Ok(None),
        (false, false) => {}
    }
    // 从一把键往下开的，开头不能有「\」：交给找键的去拒绝（slash_lead_*）
    if !from.is_empty() && name.first() == Some(&BACKSLASH) {
        return Ok(None);
    }
    if from.is_empty() {
        return Ok(narrow(name));
    }
    if name.is_empty() {
        return Ok(narrow(from));
    }
    Ok(narrow(&[from, &[BACKSLASH], name].concat()))
}

/// regshare.c 的 gone_create、back、rename：句柄跟着原键，不能按旧名重新找父键。
/// wowmark.c 的 classes_none_low 转完还在原键下面，microsoft_none_low 却换了分支。
/// 按 NtOpenKey/other_case 忽略大小写，必须正好隔着一条反斜线。没给根句柄时仍用全名。
pub fn relative<'a>(from: &[u16], whole: &'a [u16]) -> Option<&'a [u16]> {
    let (prefix, rest) = whole.split_at_checked(from.len())?;
    let child = rest.strip_prefix(&[BACKSLASH])?;
    (!from.is_empty() && same_name(prefix, from)).then_some(child)
}

/// wowmark.c 两卷的 tags_*。只给第 7 类用，绝不能拿这些位作权限或选下一把键的视图。
/// 记号跟着那一次打开，不能等查的时候再看键名（可能已改名）或查的人是哪种位数。
#[derive(Clone, Copy, Default)]
pub struct Origin {
    parent: u32,
    in_node: bool,
}

const CLASSES: u32 = 1;
const SHARED_KEY: u32 = 0x400;
const BELOW_NODE: u32 = 0x800;

/// wowmark.c 第 7 类出现过的位。跨进程只传这几位，和权限分开。
pub const HANDLE_TAGS: u32 = super::KEY_WOW64_VIEWS | CLASSES | SHARED_KEY | BELOW_NODE;

impl Origin {
    /// wowmark.c 的 microsoft_low_none、made_classes_none_next：从已经分开的那一支往下。
    /// 只认视图所在的层次，中间正好有个同名的普通键不算。
    pub fn new(parent: u32, from: &[u16]) -> Self {
        let mut parts = from.split(|&unit| unit == BACKSLASH).filter(|part| !part.is_empty()).skip(1);
        let in_node = match (parts.next(), parts.next()) {
            (Some(root), Some(first)) if is(root, "MACHINE") && is(first, "SOFTWARE") => {
                let next = parts.next().unwrap_or_default();
                is(next, NODE) || (is(next, "Classes") && parts.next().is_some_and(|p| is(p, NODE)))
            }
            (Some(root), Some(first)) if is(root, "USER") && of_classes(first) => {
                parts.next().is_some_and(|p| is(p, NODE))
            }
            _ => false,
        };
        Self { parent, in_node }
    }

    pub(super) fn has_low_parent(self) -> bool {
        self.parent & KEY_WOW64_32KEY != 0
    }

    /// askpack/views.c 的 View/10、11：拿选了 32 位视图的 `HKLM` 往下开到两边共用的 `Classes`，不带标志也还选着 32 位的，
    /// 再往下照样是那边。那以前的几级没有这个记号
    pub(super) fn goes_low(self, path: &[u16]) -> bool {
        let parts = || path.split(|&unit| unit == BACKSLASH).filter(|part| !part.is_empty()).collect::<Vec<_>>();
        self.parent == KEY_WOW64_32KEY && !self.in_node && under(&parts(), r"REGISTRY\MACHINE\SOFTWARE\Classes")
    }

    pub(super) fn tags(self, path: &[u16], view: u32, wow: bool, create: bool) -> u32 {
        // 最深只看 REGISTRY\MACHINE\SOFTWARE\Wow6432Node\Microsoft\Windows NT。
        let mut head = [&[][..]; 6];
        let mut count = 0;
        for (slot, part) in head.iter_mut().zip(path.split(|&unit| unit == BACKSLASH).filter(|part| !part.is_empty())) {
            *slot = part;
            count += 1;
        }
        let parts = &head[..count];
        let machine = under(parts, r"REGISTRY\MACHINE");
        let classes = under(parts, r"REGISTRY\MACHINE\SOFTWARE\Classes")
            || matches!(parts, [_, root, first, ..] if is(root, "USER") && of_classes(first));
        let system = under(parts, r"REGISTRY\MACHINE\SYSTEM");
        // tags_classes_low_high、system_low_high：换回宽视图时还带着原来那一位。
        // system_high_high 不在重定向区，第二次打开没有记号。
        if view == KEY_WOW64_64KEY {
            if system && self.parent == KEY_WOW64_64KEY {
                return 0;
            }
            return view | (self.parent & (CLASSES | SHARED_KEY));
        }
        let low = view & KEY_WOW64_32KEY;
        let class = if classes { CLASSES } else { 0 };
        // tags_microsoft_low_none、tags_made_microsoft_low_next。64 位程序在共用的根或
        // Classes 下省掉标志，再建子键时没有这些位（made_root_low_next、made_classes_low_next）。
        if self.parent & BELOW_NODE != 0 || (self.in_node && (wow || self.has_low_parent())) {
            if create {
                return BELOW_NODE | KEY_WOW64_32KEY | SHARED_KEY | class;
            }
            if !classes && under(parts, r"REGISTRY\MACHINE\SOFTWARE\Wow6432Node") {
                return BELOW_NODE | KEY_WOW64_32KEY;
            }
        }
        // made_system、made_user_mid_classes、made_own_classes_prog、made_machine_mid_classes。
        if create && wow && parts.len() > 2 && !(parts.len() == 3 && under(parts, r"REGISTRY\USER") && !classes) {
            return SHARED_KEY | class | low;
        }
        let goes_low = !create && self.goes_low(path);
        if (low == 0 && !wow) || (self.parent != 0 && (low == 0 || self.parent & low != 0) && !goes_low) {
            return 0;
        }
        // classes_none_low、system_none_low、fonts_none_low、slash_end_system_low。
        // Windows NT 这一级和它下面的 Fonts 同样带 0x400，Microsoft 自己没有。
        let software = machine && parts.get(2).is_some_and(|p| is(p, "SOFTWARE"));
        let shared = system
            || (software
                && (under(&parts[3..], r"Wow6432Node\Microsoft\Windows NT")
                    || under(&parts[3..], r"Microsoft\Windows NT")));
        low | class | if shared { SHARED_KEY } else { 0 }
    }
}

/// 从看着 64 位那边开的键往下，不带标志开的 `path` 还算不算那边的：`Software`、用户的 `Classes` 里面的才算（wowmark.c 的
/// microsoft_high_next、fonts_high_next 算，system_high_next 不算）
pub fn stays_high(path: &[u16]) -> bool {
    let mut parts = path.split(|&unit| unit == BACKSLASH).filter(|part| !part.is_empty()).skip(1);
    let (Some(root), Some(first)) = (parts.next(), parts.next()) else { return false };
    is(root, "MACHINE") && is(first, "SOFTWARE") || is(root, "USER") && of_classes(first)
}

/// `<用户>_Classes`
fn of_classes(part: &[u16]) -> bool {
    part.len() > 8 && is(&part[part.len() - 8..], "_Classes")
}

/// 32 位程序往登记项里写字，开头是这些的换成 32 位那边的（write_*；文档「Registry Redirector」）。要不要换看标志：带着
/// `KEY_WOW64_64KEY` 开的不换。`path` 是那把键的整条路径：
/// 机器的、用户的 `Classes` 里面的，`system32` 也换；别处名字叫 Classes 的不算（words_user_mid_classes）。不用换的是 None
pub fn reword(path: &[u16], text: &[u16]) -> Option<Vec<u16>> {
    // 大小写要一模一样（%CommonProgramFiles%、%programfiles% 不换）
    for (from, to) in [("%ProgramFiles%", "%ProgramFiles(x86)%"), ("%commonprogramfiles%", "%commonprogramfiles(x86)%")]
    {
        let from: Vec<u16> = from.encode_utf16().collect();
        if let Some(rest) = text.strip_prefix(&from[..]) {
            return Some(to.encode_utf16().chain(rest.iter().copied()).collect());
        }
    }
    let parts: Vec<&[u16]> = path.split(|&unit| unit == BACKSLASH).filter(|part| !part.is_empty()).collect();
    let own = || parts.get(1).is_some_and(|p| is(p, "USER")) && parts.get(2).is_some_and(|p| of_classes(p));
    if !under(&parts, r"REGISTRY\MACHINE\SOFTWARE\Classes") && !own() {
        return None;
    }
    ["%SystemRoot%", "%windir%", r"C:\Windows"].into_iter().find_map(|root| {
        let (head, tail) = text.split_at_checked(root.len())?;
        let (system, rest) = tail.split_at_checked(r"\system32".len())?;
        let whole = is(head, root) && is(system, r"\system32") && rest.first().is_none_or(|&unit| unit == BACKSLASH);
        whole.then(|| head.iter().copied().chain(r"\SysWow64".encode_utf16()).chain(rest.iter().copied()).collect())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const ANSWERS: [&str; 2] = [
        include_str!("../../../../../tools/nt-answers/wowreg/windows-2025.tsv"),
        include_str!("../../../../../tools/nt-answers/wowreg32/windows-2025.tsv"),
    ];
    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().collect()
    }
    fn text(units: &[u16]) -> String {
        String::from_utf16_lossy(units).to_lowercase()
    }
    /// 一行 `Wow/<题名>` 的答案
    fn answer(low: bool, name: &str) -> &'static str {
        let line = |line: &&'static str| line.strip_prefix("Wow/")?.strip_prefix(name)?.strip_prefix('\t');
        ANSWERS[usize::from(low)].lines().find_map(|l| line(&l)).unwrap_or_else(|| panic!("没有 {name}"))
    }

    /// NtOpenKey/other_case、wowmark.c 的 classes_none_low、microsoft_none_low。
    /// 父键的拼写可以不同，少一段、多一段或只有一段的开头相同都不能当父键。
    #[test]
    fn only_a_whole_parent_can_be_reused() {
        let child = wide(r"\REGISTRY\MACHINE\SOFTWARE\Classes\WOW6432Node\CLSID");
        let parent = wide(r"\Registry\Machine\Software\classes");
        assert_eq!(relative(&parent, &child), Some(wide(r"WOW6432Node\CLSID").as_slice()));
        assert_eq!(relative(&[], &child), None);
        assert_eq!(relative(&parent, &parent), None);
        assert_eq!(relative(&child, &parent), None);
        assert_eq!(relative(&wide(r"\REGISTRY\MACHINE\SOFTWARE\Class"), &child), None);
        let other = wide(r"\REGISTRY\MACHINE\SOFTWARE\Wow6432Node\Microsoft\Windows\CurrentVersion");
        assert_eq!(relative(&wide(r"\REGISTRY\MACHINE\SOFTWARE\Microsoft"), &other), None);
    }

    /// 哪几把各有一份：照真 Windows 答的一把一把对
    #[test]
    fn the_same_keys_are_apart() {
        let mut seen = 0;
        for line in ANSWERS[0].lines() {
            let Some((name, answer)) = line.split_once('\t') else { continue };
            let (root, name) = if let Some(name) = name.strip_prefix("Wow/LM/") {
                (r"\REGISTRY\MACHINE\", name)
            } else if let Some(name) = name.strip_prefix("Wow/CU/") {
                (r"\REGISTRY\USER\S-1-5-21-1\", name)
            } else {
                continue;
            };
            let path = format!(r"{root}{}\KeainieProbe", name.replace('.', "\\").replace("_", " "))
                .replace("Gre Init", "Gre_Init");
            let ours = narrow(&wide(&path));
            assert_eq!(ours.is_some(), answer.starts_with("apart"), "{path}");
            if let (Some(ours), Some(at)) = (ours, answer.find(r"\REGISTRY\MACHINE")) {
                assert_eq!(text(&ours), answer[at..].to_lowercase());
                assert_eq!(narrow(&ours), None, "已经在那边的不再转");
            }
            seen += 1;
        }
        assert!(seen > 70);
    }

    /// wowreg.c 的 node_fonts、node_classes、node_classes_prog：已有的节点可能要拿掉或换位置。
    /// wowmark.c 的 native_twice_root、native_end_twice_whole 允许中间或结尾多出分隔符。
    #[test]
    fn moving_a_node_keeps_the_tail() {
        let root = r"\REGISTRY\MACHINE\SOFTWARE";
        let node = format!(r"{root}\Wow6432Node");
        for (name, rest) in [
            ("node_fonts", r"Microsoft\Windows NT\CurrentVersion\Fonts"),
            ("node_classes", r"Classes\CLSID"),
            ("node_classes_prog", r"Classes\.txt"),
        ] {
            let path = wide(&format!(r"{node}\{rest}"));
            for low in [false, true] {
                let expected = answer(low, &format!("{name}_1")).strip_prefix("0 ").unwrap();
                let target = wide(expected);
                assert_eq!(look(&[], &path, KEY_WOW64_32KEY, low, false), Ok(Some(target.clone())));
                assert_eq!(narrow(&target), None);
            }
        }
        let tail = r"\子键\a\b\c\d\e\f\g\h\i\j\k\l";
        let double = wide(&format!(r"{node}\\Classes\\CLSID{tail}\\"));
        let expected = wide(&format!(r"{root}\Classes\WOW6432Node\CLSID{tail}"));
        assert_eq!(narrow(&double), Some(expected.clone()));
        assert_eq!(narrow(&expected), None);
    }

    /// wowreg.c 的 LM 各项。种子里的共享链接和开键的判断必须一致，末段只多一个字就不能误认。
    #[test]
    fn shared_links_match_whole_components() {
        let links = links();
        assert_eq!(links.len(), 46);
        for (from, to) in links.iter().take(45) {
            let from = from.to_ascii_lowercase();
            let to = to.to_ascii_lowercase();
            for suffix in ["", r"\KeainieProbe"] {
                let target = wide(&format!("{to}{suffix}"));
                assert_eq!(narrow(&wide(&format!("{from}{suffix}"))), Some(target.clone()), "{from}");
                assert_eq!(narrow(&target), None, "{to}");
            }
            assert!(narrow(&wide(&format!("{to}X"))).is_some(), "{to}");
        }
    }

    /// 从哪把键、带什么标志开，落在哪
    #[test]
    fn flags_choose_the_side() {
        let software = r"\REGISTRY\MACHINE\SOFTWARE";
        let cases: [(&str, &str, &str); 12] = [
            ("software", r"\REGISTRY\MACHINE", r"SOFTWARE\Microsoft"),
            ("node", r"\REGISTRY\MACHINE", r"SOFTWARE\WOW6432Node\Microsoft"),
            ("node_lower", r"\REGISTRY\MACHINE", r"Software\wow6432node"),
            ("classes", r"\REGISTRY\MACHINE", r"SOFTWARE\Classes\CLSID"),
            ("classes_node", r"\REGISTRY\MACHINE", r"SOFTWARE\Classes\WOW6432Node\CLSID"),
            ("native_software", "", software),
            ("native_user", "", r"\Registry\User\.DEFAULT\Software"),
            ("from_high", software, "Microsoft"),
            ("from_low", r"\REGISTRY\MACHINE\SOFTWARE\Wow6432Node", "Microsoft"),
            ("from_high_node", software, r"WOW6432Node\Microsoft"),
            ("from_high_deep", r"\REGISTRY\MACHINE\SOFTWARE\Microsoft", r"Windows\CurrentVersion"),
            ("from_high_self", r"\REGISTRY\MACHINE\SOFTWARE\Microsoft", ""),
        ];
        for (name, from, rest) in cases {
            for low in [false, true] {
                for (i, access) in [0, KEY_WOW64_32KEY, KEY_WOW64_64KEY].into_iter().enumerate() {
                    // 64 位程序直接叫 NtOpenKey 时真 Windows 不看标志（kernelbase 自己转），底座分不出是谁叫的
                    if !low && name.starts_with("native") {
                        continue;
                    }
                    let plain = [from, rest].iter().filter(|p| !p.is_empty()).copied().collect::<Vec<_>>().join("\\");
                    let ours =
                        look(&wide(from), &wide(rest), access, low, false).unwrap().map_or(plain, |path| text(&path));
                    let real = answer(low, &format!("{name}_{i}"));
                    assert_eq!(
                        ours.to_lowercase(),
                        real[real.find('\\').unwrap()..].to_lowercase(),
                        "{name}_{i} {low}"
                    );
                }
                let both = look(&wide(from), &wide(rest), KEY_WOW64_32KEY | KEY_WOW64_64KEY, low, false);
                assert_eq!(both, if low { Err(Status::INVALID_PARAMETER) } else { Ok(None) });
            }
        }
    }

    /// wowmark.c 的 tags_classes_*、tags_system_*、tags_microsoft_low_none。
    /// 同一把键同时留几种打开，查第 7 类时不能互相覆盖，也不能改变视图。
    #[test]
    fn tags_belong_to_the_open() -> Result<(), Status> {
        use crate::registry::{OpenKey, Registry};
        let registry = Registry::new("S-1");
        let machine = registry.open(None, &wide(r"\REGISTRY\MACHINE"), 0)?;
        let make = |above: &_, name: &str| registry.create(Some(above), &wide(name), &[], 0, 0).map(|pair| pair.0);
        let software = make(&machine, "SOFTWARE")?;
        let classes = make(&software, "Classes")?;
        let system = make(&machine, "SYSTEM")?;
        let node = make(&software, "Wow6432Node")?;
        let microsoft = make(&node, "Microsoft")?;
        let child = make(&microsoft, "Windows")?;
        for wow in [false, true] {
            for (key, shared) in [(&classes, 1u32), (&system, 0x400)] {
                let open = |view| OpenKey::new(key.clone(), view).marked(Origin::default(), wow, false);
                let plain = open(0);
                let low = open(KEY_WOW64_32KEY);
                let high = open(KEY_WOW64_64KEY);
                assert_eq!(plain.tags(), if wow { shared } else { 0 });
                assert_eq!(high.tags(), 0x100);
                assert_eq!(low.view_flags(), KEY_WOW64_32KEY);
                let answer = low.query_key_for_buffer(7, 3)?;
                assert_eq!(answer.need, 4);
                assert_eq!(answer.for_buffer(3), (&[][..], Status::BUFFER_TOO_SMALL));
                assert_eq!(low.query_key(7)?.bytes, (0x200 | shared).to_le_bytes());
                assert_eq!(low.query_key(6)?.bytes, [0; 4]);
                let from = Origin::new(low.tags(), &key.path());
                assert_eq!(from.tags(&key.path(), KEY_WOW64_64KEY, wow, false), shared | 0x100);
            }
            let from = Origin::new(KEY_WOW64_32KEY, &microsoft.path());
            let open = OpenKey::new(child.clone(), 0).marked(from, wow, false);
            assert_eq!(open.tags(), 0xa00);
            assert_eq!(open.view_flags(), 0);
            // askpack/views.c 的 View/10：mid=…,201，再往下 c0=0,low,0
            let from = Origin::new(KEY_WOW64_32KEY, &machine.path());
            let middle = OpenKey::new(classes.clone(), 0).marked(from, wow, false);
            assert_eq!((middle.tags(), middle.view_flags()), (0x201, KEY_WOW64_32KEY));
            let below = Origin::new(middle.tags(), &classes.path());
            assert_eq!(OpenKey::new(make(&classes, "CLSID")?, 0).marked(below, wow, false).tags(), 0);
        }
        Ok(())
    }

    /// 两边是同一把的键：带 64 位那边的标志打开以后，往下开、往里写都还是那边的（tools/nt-answers/wowmark.c，32 位程序）；
    /// 换 system32 的只有真的 `Classes` 下面
    #[test]
    fn a_key_opened_for_the_other_side_stays_there() {
        use crate::registry::{OpenKey, Registry};
        let answers = include_str!("../../../../../tools/nt-answers/wowmark32/windows-2025.tsv");
        let real = |name: &str| {
            let line = |line: &&'static str| line.strip_prefix("Mark/")?.strip_prefix(name)?.strip_prefix('\t');
            answers.lines().find_map(|l| line(&l)).unwrap_or_else(|| panic!("没有 {name}"))
        };
        let registry = Registry::new("S-1");
        let place = |path: &str| {
            let mut key = None;
            for part in path.split('\\').skip(2) {
                key = Some(match key {
                    None => registry.open(None, &wide(&format!(r"\REGISTRY\{part}")), 0).unwrap(),
                    Some(above) => registry.create(Some(&above), &wide(part), &[], 0, 0).unwrap().0,
                });
            }
            key.unwrap()
        };
        let texts = [r"%ProgramFiles%\a", r"C:\Windows\System32\a", r"%SystemRoot%\system32\a"];
        let written = |open: &OpenKey| {
            let word = |word: &str| {
                let data: Vec<u8> = word.encode_utf16().flat_map(u16::to_le_bytes).collect();
                let data = open.reworded(crate::registrar::REG_SZ, &data).unwrap_or(data);
                let units: Vec<u16> = data.as_chunks::<2>().0.iter().map(|unit| u16::from_le_bytes(*unit)).collect();
                format!("0:{}", String::from_utf16_lossy(&units))
            };
            texts.map(word).join(" ")
        };
        for (name, path, below) in [
            ("classes", r"\REGISTRY\MACHINE\SOFTWARE\Classes", "CLSID"),
            ("microsoft", r"\REGISTRY\MACHINE\SOFTWARE\Microsoft", r"Windows\CurrentVersion"),
            ("root", r"\REGISTRY\MACHINE", r"SOFTWARE\Microsoft"),
            ("system", r"\REGISTRY\MACHINE\SYSTEM", "ControlSet001"),
            ("fonts", r"\REGISTRY\MACHINE\SOFTWARE\Microsoft\Windows NT", r"CurrentVersion\Fonts"),
        ] {
            // 带着标志开的，再不带标志往下开，再往下建一把
            let from = OpenKey::new(place(path), KEY_WOW64_64KEY);
            assert_eq!(look(&wide(path), &wide(below), 0, true, from.is_high()), Ok(None), "{name}");
            let next = OpenKey::below(place(&format!(r"{path}\{below}")), 0, from.is_high());
            assert_eq!(real(&format!("tags_{name}_high_none")) == "100", next.is_high(), "{name}");
            let made = OpenKey::below(place(&format!(r"{path}\{below}\KeainieProbe")), 0, next.is_high());
            assert_eq!(written(&made), real(&format!("words_{name}_high_next")), "{name}");
            // 明说要 32 位那边的又回去
            assert!(!OpenKey::below(place(path), KEY_WOW64_32KEY, true).is_high());
        }
        // 用户的类也是一样：不带标志的看自己那边，看着 64 位那边开的往下还在那边（没有 CLSID，答 2）
        let own = r"\REGISTRY\USER\S-1_Classes";
        let low = real("own_classes_none_none").replace("0 ", "").replace('*', "S-1");
        assert_eq!(look(&wide(own), &wide("CLSID"), 0, true, false), Ok(Some(wide(&low))));
        assert_eq!(real("own_classes_high_none"), "2");
        assert_eq!(look(&wide(own), &wide("CLSID"), 0, true, true), Ok(None));
        assert!(OpenKey::below(place(&format!(r"{own}\Prog")), 0, true).is_high());
        // `Classes\Wow6432Node` 自己就是它，不是 `Classes`
        assert_eq!(look(&wide(own), &wide("WOW6432Node"), 0, true, false), Ok(None));
        // 开头多一个「\\」的不替它收拾，交给找键的去拒绝
        assert_eq!(real("native_lead_root"), "c000003b -");
        let lead = wide(r"\SOFTWARE\Microsoft");
        assert_eq!(look(&wide(r"\REGISTRY\MACHINE"), &lead, 0, true, false), Ok(None));
        let machine = place(r"\REGISTRY\MACHINE");
        assert_eq!(registry.open(Some(&machine), &lead, 0).unwrap_err(), Status::OBJECT_PATH_SYNTAX_BAD);
        for (name, path) in
            [("twice", r"SOFTWARE\\Microsoft"), ("end", r"SOFTWARE\Microsoft\"), ("end_twice", r"SOFTWARE\Microsoft\\")]
        {
            assert!(real(&format!("native_{name}_root")).starts_with("00000000"));
            registry.open(Some(&machine), &wide(path), 0).unwrap();
            registry.open(None, &wide(&format!(r"\REGISTRY\MACHINE\{path}")), 0).unwrap();
        }
        for (name, path) in [
            ("machine_classes_prog", r"\REGISTRY\MACHINE\SOFTWARE\Classes\KeainieProbe"),
            ("machine_mid_classes", r"\REGISTRY\MACHINE\SOFTWARE\KeainieProbe\Classes\Item"),
            ("own_classes_prog", r"\REGISTRY\USER\S-1_Classes\KeainieProbe"),
            ("user_mid_classes", r"\REGISTRY\USER\S-1\SOFTWARE\KeainieProbe\Classes\Item"),
            ("tail_classes", r"\REGISTRY\USER\S-1\SOFTWARE\KeainieProbe\My_Classes"),
            ("default_classes", r"\REGISTRY\USER\.DEFAULT\Software\Classes\KeainieProbe"),
        ] {
            assert_eq!(written(&OpenKey::new(place(path), 0)), real(&format!("words_{name}")), "{name}");
        }
    }

    /// 登记项里的符号链接（tools/nt-answers/reglink.c）
    #[test]
    fn links_lead_where_they_say() {
        use crate::registrar::REG_LINK;
        use crate::registry::{Key, Registry, OBJ_OPENLINK, REG_OPTION_CREATE_LINK};
        use std::sync::Arc;
        let answers = include_str!("../../../../../tools/nt-answers/reglink/windows-2025.tsv");
        let real = |name: &str| {
            let line = |line: &&'static str| line.strip_prefix("Link/")?.strip_prefix(name)?.strip_prefix('\t');
            answers.lines().find_map(|l| line(&l)).unwrap_or_else(|| panic!("没有 {name}"))
        };
        let registry = Registry::new("S-1");
        let home = r"\REGISTRY\USER\S-1\SOFTWARE\KeainieLink";
        let at = |path: &str| wide(&format!("{home}{}{path}", if path.is_empty() { "" } else { "\\" }));
        let make = |path: &str, options| registry.create(None, &at(path), &[], 0, options);
        let called = |key: &Arc<Key>| String::from_utf16_lossy(&key.path()).replace(home, "");
        let seen = |key: Result<Arc<Key>, Status>| match key {
            Ok(key) => format!("00000000 {}", called(&key)),
            Err(status) => format!("{:08x} -", status.0),
        };
        let open = |path: &str, flags| seen(registry.open(None, &at(path), flags));
        let made = |path: &str, options| match make(path, options) {
            Ok((key, made)) => format!("00000000 {made} {}", called(&key)),
            Err(status) => format!("{:08x} 9 -", status.0),
        };
        let set = |key: &Arc<Key>, name: &str, kind, data: &[u8]| {
            format!("{:08x}", registry.set_value(key, &wide(name), kind, data).err().unwrap_or(Status::SUCCESS).0)
        };
        let point = |link: &str, to: &str, kind, size: usize| {
            let (key, _) = make(link, REG_OPTION_CREATE_LINK).unwrap();
            let to = if to.starts_with('\\') { format!("{home}{to}") } else { to.to_string() };
            let bytes: Vec<u8> = to.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
            set(&key, LINK_VALUE, kind, &bytes[..bytes.len() - 2 + size - 1])
        };
        for path in ["", "real", r"real\in"] {
            make(path, 0).unwrap();
        }
        assert_eq!(point("link", r"\real", REG_LINK, 1), real("point"));
        for (name, path, flags) in [
            ("follow", "link", 0),
            ("itself", "link", OBJ_OPENLINK),
            ("through", r"link\in", 0),
            ("through_open_link", r"link\in", OBJ_OPENLINK),
        ] {
            assert_eq!(open(path, flags), real(name), "{name}");
        }
        assert_eq!(made(r"link\new", 0), real("make_through"));
        assert_eq!(made("link", 0), real("make_again"));
        assert_eq!(made("link", REG_OPTION_CREATE_LINK), real("make_link_again"));
        let link = registry.open(None, &at("link"), OBJ_OPENLINK).unwrap();
        assert_eq!(seen(registry.open(Some(&link), &wide("in"), 0)), real("under_itself"));
        assert_eq!(seen(registry.open(Some(&link), &[], 0)), real("empty_from_itself"));
        // 指着没有的、自己、绕圈的、一长串
        point("missing", r"\nowhere", REG_LINK, 1);
        assert_eq!(open("missing", 0), real("missing"));
        assert_eq!(made("missing", 0), real("make_missing"));
        point("far", r"\no\where", REG_LINK, 1);
        assert_eq!(made("far", 0), real("make_far"));
        for (link, to) in [("self", r"\self"), ("one", r"\two"), ("two", r"\one"), ("chain0", r"\real")] {
            point(link, to, REG_LINK, 1);
        }
        assert_eq!(open("self", 0), real("self"));
        assert_eq!(open("one", 0), real("circle"));
        (1..70).for_each(|i| {
            assert_eq!(point(&format!("chain{i}"), &format!(r"\chain{}", i - 1), REG_LINK, 1), "00000000")
        });
        let far = (0..70).find(|i| registry.open(None, &at(&format!("chain{i}")), 0).is_err()).unwrap();
        assert_eq!(format!("{far} c0000034"), real("chain"));
        // 目标怎么写
        for (name, link, to, kind, size) in [
            ("kind_sz", "sz", r"\real", 1, 1),
            ("with_nul", "nul", r"\real", REG_LINK, 3),
            ("relative", "rel", "real", REG_LINK, 1),
            ("odd", "odd", r"\real", REG_LINK, 0),
        ] {
            assert_eq!(point(link, to, kind, size), real(name), "{name}");
            assert_eq!(open(link, 0), real(&format!("{name}_open")), "{name}");
        }
        point("slash", r"\real\", REG_LINK, 1);
        assert_eq!(open("slash", 0), real("slash_open"));
        assert_eq!(set(&link, "other", 4, &[0; 4]), real("other_value"));
        assert_eq!(set(&link, "other", REG_LINK, &[0; 10]), real("other_link"));
        assert_eq!(set(&link, LINK_VALUE, 4, &[0; 4]), real("wrong_kind_again"));
        let plain = make("plain", 0).unwrap().0;
        assert_eq!(set(&plain, LINK_VALUE, REG_LINK, &[0; 4]), real("on_plain"));
        assert_eq!(open("plain", 0), real("on_plain_open"));
        registry.delete_value(&link, &wide(LINK_VALUE)).unwrap();
        assert_eq!(open("link", 0), real("unset_open"));
        assert_eq!(open("link", OBJ_OPENLINK), real("unset_itself"));
        registry.delete(&link).unwrap();
        assert_eq!(open("real", 0), "00000000 \\real", "删链接不删它指着的");
    }

    /// 32 位那边的键接在种子里：共用的是同一把，不共用的各一份；程序文件夹是 (x86) 的
    #[test]
    fn the_seed_has_both_sides() {
        use crate::registry::Registry;
        let mut tree = crate::registrar::Tree::new("S-1");
        let machine = crate::info::Machine { processors: 1, physical_pages: 1, signature: 0 };
        let facts = crate::system_keys::Facts {
            machine: &machine,
            vendor: "",
            processor: "",
            mhz: 0,
            computer: "C",
            guid: "",
            mono: false,
            gecko: None,
            powershell: false,
        };
        tree.register(&crate::system_keys::steps(&facts));
        let registry = Registry::new("S-1");
        assert!(registry.attach_seed(std::sync::Arc::new(tree.to_bytes()), 7));
        let software = r"\REGISTRY\MACHINE\SOFTWARE";
        let make = |path: &str| registry.create(None, &wide(&format!(r"{software}\{path}")), &[], 0, 0).unwrap().0;
        let name = |path: &str| text(&make(path).path()).replace(&software.to_lowercase(), "");
        let fonts = r"Microsoft\Windows NT\CurrentVersion\Fonts";
        assert_eq!(name(&format!(r"Wow6432Node\{fonts}")), format!(r"\{}", fonts.to_lowercase()));
        assert_eq!(name(r"Wow6432Node\Classes\CLSID"), r"\classes\wow6432node\clsid");
        assert_eq!(name(r"Wow6432Node\Vendor"), r"\wow6432node\vendor");
        for (link, target) in links() {
            let key = registry.create(None, &wide(&link), &[], 0, 0).map(|(key, _)| text(&key.path()));
            assert_eq!(key.as_deref(), Ok(&*target.to_lowercase()), "{link}");
        }
        for (side, folder) in [("", r"C:\Program Files"), (r"Wow6432Node\", r"C:\Program Files (x86)")] {
            let key = make(&format!(r"{side}Microsoft\Windows\CurrentVersion"));
            assert_eq!(key.text(&wide("ProgramFilesDir")).as_deref(), Some(folder));
            assert_eq!(key.text(&wide("CommonFilesDir")), Some(format!(r"{folder}\Common Files")));
        }
        let version = make(r"Wow6432Node\Microsoft\Windows NT\CurrentVersion");
        assert!(version.text(&wide("CurrentBuild")).is_some());
    }

    /// 32 位程序写的字：换了的才打一行
    #[test]
    fn some_words_are_reworded() {
        let words = [
            r"%ProgramFiles%\a",
            r"%CommonProgramFiles%\a",
            r"%commonprogramfiles%\a",
            r"%programfiles%\a",
            r" %ProgramFiles%\a",
            r"C:\Program Files\a",
            r"%SystemRoot%\system32\a",
            r"C:\Windows\System32\a",
            r"%windir%\system32\a",
            "%ProgramFiles%",
        ];
        // 键上的那一层只换两种字（文档「Registry Redirector」：REG_SZ、REG_EXPAND_SZ），REG_BINARY、REG_MULTI_SZ 照原样
        use crate::registrar::{REG_EXPAND_SZ, REG_SZ};
        let registry = crate::registry::Registry::new("S-1");
        let key = registry.open(None, &wide(r"\REGISTRY\MACHINE\SOFTWARE"), 0).unwrap();
        let open = crate::registry::OpenKey::new(key, 0);
        let bytes = |text: &str| text.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<u8>>();
        for kind in [REG_SZ, REG_EXPAND_SZ] {
            let real = ANSWERS[1].lines().find_map(|l| l.strip_prefix(&format!("Wow/write_machine_0_0_{kind}\t0 ")));
            assert_eq!(open.reworded(kind, &bytes(words[0])), real.map(bytes), "{kind}");
        }
        assert_eq!([3, 7].map(|kind| open.reworded(kind, &bytes(words[0]))), [None, None]);
        for (place, path) in [
            ("machine", r"\REGISTRY\MACHINE\SOFTWARE\Wow6432Node\KeainieProbe"),
            ("user", r"\REGISTRY\USER\S-1\SOFTWARE\KeainieProbe"),
            ("clsid", r"\REGISTRY\MACHINE\SOFTWARE\Classes\WOW6432Node\CLSID\KeainieProbe"),
            ("prog", r"\REGISTRY\MACHINE\SOFTWARE\Classes\KeainieProbe"),
        ] {
            for (i, word) in words.iter().enumerate() {
                let line = format!("Wow/write_{place}_0_{i}_1\t0 ");
                let real = ANSWERS[1].lines().find_map(|l| l.strip_prefix(&line[..]));
                let ours = reword(&wide(path), &wide(word)).map(|word| String::from_utf16_lossy(&word));
                assert_eq!(ours.as_deref(), real, "{place} {word}");
            }
        }
        assert_eq!(reword(&wide(r"\REGISTRY\MACHINE\SOFTWARE\Classes\x"), &wide(r"C:\Windows\system32x")), None);
    }
}
