// SPDX-License-Identifier: LGPL-2.1-or-later
//! 照程序给的一份描述符判断一个令牌准不准（`NtAccessCheck`，文档「AccessCheck」「How AccessCheck Works」「Mandatory Integrity Control」，
//! 和真 Windows 的回答：tools/nt-answers/q_token2.h 的 `NtAccessCheck/…`，题目名写在旁边）。
//!
//! 和 [`super::Descriptor::check`] 不是一回事：那边是底座自己开对象，问的总是这个用户；这边令牌、描述符、通用权限怎么对都是程序给的，
//! 收窄过的令牌、完整性低的、只拿来拒绝的组都要算。

use super::*;
use crate::token::Token;

/// 标签不准比它低的做什么（文档「SYSTEM_MANDATORY_LABEL_ACE」）：1 是写，2 读，4 执行
const NO_WRITE_UP: u32 = 1;
const NO_READ_UP: u32 = 2;
const NO_EXECUTE_UP: u32 = 4;
/// 文档「ACE_HEADER」：带 GUID 的准、不准
const ALLOWED_OBJECT: u8 = 5;
const DENIED_OBJECT: u8 = 6;
/// 特权号（文档「Privilege Constants」）：SeSecurityPrivilege
const SE_SECURITY: u64 = 8;

/// 通用权限对到这种对象的哪些（文档「GENERIC_MAPPING」）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Mapping {
    pub read: u32,
    pub write: u32,
    pub execute: u32,
    pub all: u32,
}

impl Mapping {
    fn map(&self, mask: u32) -> u32 {
        Class { name: "", generic: [self.read, self.write, self.execute, self.all], never_more: false }.map(mask)
    }
}

/// 一条里准还是不准、哪些、说的是谁；别的种类（带条件的、审计的、标签）不管。带 GUID 的照标志跳过去
/// （文档「ACCESS_ALLOWED_OBJECT_ACE」：一个、两个、没有 GUID 的后面才是 SID）
fn rule(ace: &Ace) -> Option<(bool, u32, Sid)> {
    let (mask, rest) = ace.body.split_first_chunk::<4>()?;
    let sid = match ace.kind {
        ALLOWED | DENIED => rest,
        ALLOWED_OBJECT | DENIED_OBJECT => rest.get(4 + 16 * (rest.first()? & 3).count_ones() as usize..)?,
        _ => return None,
    };
    Some((matches!(ace.kind, ALLOWED | ALLOWED_OBJECT), u32::from_le_bytes(*mask), Sid::parse(sid)?))
}

impl Given {
    /// 有所有者、有组（没有的 `NtAccessCheck` 答 C0000079）
    pub fn is_whole(&self) -> bool {
        self.owner.is_some() && self.group.is_some()
    }

    /// 完整性标签：等级、不准比它低的做哪几样。没写的算中等、不准写
    fn label(&self) -> (u32, u32) {
        let aces = self.sacl.iter().flatten().flat_map(|acl| &acl.aces);
        let own = aces.filter(|ace| ace.kind == MANDATORY_LABEL).find_map(Ace::rule);
        own.map_or((crate::token::MEDIUM, NO_WRITE_UP), |(mask, sid)| (sid.parts.last().copied().unwrap_or(0), mask))
    }

    /// 这份 DACL 准 `is`（说的是不是他：第二个是问「不准」的那种）做哪些。每一位照头一条提到它的
    /// （文档「How AccessCheck Works」：不准的写在前面才算数，`/deny_first`、`/allow_first`）。没有 DACL、是空指针的什么都准
    fn allowed(&self, mapping: &Mapping, is: impl Fn(&Sid, bool) -> bool) -> u32 {
        let Some(Some(dacl)) = &self.dacl else { return mapping.all };
        let rules = || dacl.aces.iter().filter(|ace| ace.flags & INHERIT_ONLY == 0).filter_map(rule);
        let owner_rights = Sid::new(3, &[4]);
        let owner = self.owner.as_ref().is_some_and(|owner| is(owner, false));
        let (mut yes, mut no) = (0u32, 0u32);
        // 所有者总能读、能改 DACL，除非有一条专门说「所有者」的（S-1-3-4，文档「Well-known SIDs」的 OWNER RIGHTS）
        if owner && !rules().any(|(_, _, sid)| sid == owner_rights) {
            yes |= READ_CONTROL | WRITE_DAC;
        }
        for (allows, mask, sid) in rules() {
            if !(owner && sid == owner_rights || is(&sid, !allows)) {
                continue;
            }
            match allows {
                true => yes |= mapping.map(mask) & !no,
                false => no |= mapping.map(mask) & !yes,
            }
        }
        yes
    }

    /// `NtAccessCheck`：答准不准、准哪些。`want` 里没有通用权限（叫的人先看，`/generic_wanted`）。
    /// 要里有「能给的都给」时，另外点名要的还是都得有（`/everyone_read_max_and_write`）
    pub fn check(&self, token: &Token, want: u32, mapping: &Mapping) -> (Status, u32) {
        let mut have = 0;
        if want & ACCESS_SYSTEM_SECURITY != 0 {
            // 看审计要特权，DACL 说了不算（`/security_access`）
            if !token.enabled(SE_SECURITY) {
                return (Status::PRIVILEGE_NOT_HELD, 0);
            }
            have |= ACCESS_SYSTEM_SECURITY;
        }
        // 有 SeTakeOwnershipPrivilege 的总能改所有者；底座的令牌都是普通用户，没有它，不用看（`/take_owner`）
        let mut allowed = self.allowed(mapping, |sid, deny| token.is(sid, deny));
        // 收窄过的令牌要两遍都准；只限制写的，读和执行照头一遍（文档「CreateRestrictedToken」的 WRITE_RESTRICTED）
        if let Some((sids, only_write)) = token.restricted() {
            let second = self.allowed(mapping, |sid, _| sids.contains(sid));
            let other = if only_write { !(mapping.write & !(mapping.read | mapping.execute)) } else { 0 };
            allowed &= second | other;
        }
        // 完整性比对象低：最多只剩读和执行，删、改 DACL 也不行（`/low_max`、`/low_delete`、`/low_write_dac`），标签没写「不准写」
        // 也一样（`/low_no_read_up`）。标着不准读的再去掉读的，「等它」（SYNCHRONIZE）留着；不准执行的去掉只有执行才有的
        let (label, policy) = self.label();
        if token.integrity() < label {
            allowed &= mapping.read | mapping.execute;
            if policy & NO_READ_UP != 0 {
                allowed &= !mapping.read | SYNCHRONIZE;
            }
            if policy & NO_EXECUTE_UP != 0 {
                allowed &= !mapping.execute | mapping.read;
            }
        }
        have |= allowed;
        let named = want & !MAXIMUM_ALLOWED;
        let granted = if want & MAXIMUM_ALLOWED != 0 { have } else { named };
        if want == 0 || named & !have != 0 || granted == 0 {
            return (Status::ACCESS_DENIED, 0);
        }
        (Status::SUCCESS, granted)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::token::Level;

    const FILE: Mapping = Mapping { read: 0x12_0089, write: 0x12_0116, execute: 0x12_00a0, all: 0x1f_01ff };
    fn world() -> Sid {
        Sid::new(1, &[0])
    }
    fn system() -> Sid {
        Sid::new(5, &[18])
    }
    fn acl(aces: &[(u8, u8, u32, &Sid)]) -> Acl {
        Acl::new(aces.iter().map(|&(kind, flags, mask, sid)| Ace { flags, ..Ace::new(kind, mask, sid) }).collect())
    }
    fn with(aces: &[(u8, u8, u32, &Sid)]) -> Given {
        Given { owner: Some(system()), group: Some(system()), dacl: Some(Some(acl(aces))), ..Given::default() }
    }

    /// 真 Windows 的 NtAccessCheck/*（q_token2.h），同名的一条条对
    #[test]
    fn access_checks_answer_like_real_windows() {
        let token = Token::this_process();
        let (w, s) = (&world(), &system());
        let ask = |d: &Given, want| d.check(&token, want, &FILE);
        let (yes, no) = (|granted| (Status::SUCCESS, granted), (Status::ACCESS_DENIED, 0));
        assert_eq!(ask(&with(&[(0, 0, FILE.all, w)]), 1), yes(1), "everyone_all");
        let read = with(&[(0, 0, 0x8000_0000, w)]);
        assert_eq!(ask(&read, 2), no, "everyone_read_want_write");
        assert_eq!(ask(&read, 0x200_0000), yes(0x12_0089), "everyone_read_max");
        assert_eq!(ask(&read, 0x200_0002), no, "everyone_read_max_and_write");
        let deny_first = with(&[(1, 0, 2, w), (0, 0, FILE.all, w)]);
        assert_eq!((ask(&deny_first, 3), ask(&deny_first, 0x200_0000)), (no, yes(0x1f_01fd)));
        assert_eq!(ask(&with(&[(0, 0, FILE.all, w), (1, 0, 2, w)]), 3), yes(3), "allow_first");
        assert_eq!(ask(&with(&[]), 1), no, "empty_dacl");
        for null in [Given { dacl: Some(None), ..with(&[]) }, Given { dacl: None, ..with(&[]) }] {
            assert_eq!((ask(&null, 1), ask(&null, 0x200_0000)), (yes(1), yes(FILE.all)));
            assert_eq!(ask(&null, 0), no, "want_none");
            assert_eq!(ask(&null, ACCESS_SYSTEM_SECURITY), (Status::PRIVILEGE_NOT_HELD, 0));
        }
        assert_eq!(ask(&with(&[(0, 8, FILE.all, w)]), 1), no, "inherit_only");
        assert_eq!(ask(&with(&[(0, 0, FILE.all, s)]), 1), no, "system_only");
        assert_eq!(ask(&with(&[(0, 0, 1, w), (0, 0, 2, w)]), 3), yes(3), "two_halves");
        assert_eq!(ask(&with(&[]), WRITE_OWNER), no, "take_owner");
        // 所有者总能读、能改 DACL；专门说了所有者的照说的
        let mine = Given { owner: Some(token.user().clone()), ..with(&[]) };
        assert_eq!((ask(&mine, READ_CONTROL), ask(&mine, WRITE_DAC)), (yes(READ_CONTROL), yes(WRITE_DAC)));
        assert_eq!((ask(&mine, 0x200_0000), ask(&mine, 0x1_0000)), (yes(0x6_0000), no));
        let rights = Sid::new(3, &[4]);
        let limited = Given { dacl: with(&[(0, 0, 1, &rights)]).dacl, ..mine.clone() };
        assert_eq!((ask(&limited, 0x200_0000), ask(&limited, READ_CONTROL)), (yes(1), no));
    }

    #[test]
    fn narrowed_and_low_tokens_get_less() {
        let token = Token::this_process();
        let users = Sid::new(5, &[32, 545]);
        let (w, u) = (&world(), &users);
        let limited = token.filter(0, &[], &[], std::slice::from_ref(&users)).unwrap();
        let ask = |token: &Token, d: &Given, want| d.check(token, want, &FILE);
        assert_eq!(ask(&limited, &with(&[(0, 0, FILE.all, w)]), 1).0, Status::ACCESS_DENIED);
        let both = with(&[(0, 0, FILE.all, w), (0, 0, 1, u)]);
        assert_eq!(
            (ask(&limited, &both, 1), ask(&limited, &both, 0x200_0000)),
            ((Status::SUCCESS, 1), (Status::SUCCESS, 1))
        );
        // 只限制写：读照常
        let writes = token.filter(8, &[], &[], std::slice::from_ref(&users)).unwrap();
        assert_eq!(ask(&writes, &with(&[(0, 0, FILE.all, w)]), 1).0, Status::SUCCESS);
        assert_eq!(ask(&writes, &with(&[(0, 0, FILE.all, w)]), 2).0, Status::ACCESS_DENIED);
        // 只拿来拒绝的组：准的不算、不准的算
        let denied = token.filter(0, &[], std::slice::from_ref(w), &[]).unwrap();
        assert_eq!(ask(&denied, &with(&[(0, 0, FILE.all, w)]), 1).0, Status::ACCESS_DENIED);
        assert_eq!(ask(&denied, &with(&[(1, 0, 1, w), (0, 0, FILE.all, u)]), 1).0, Status::ACCESS_DENIED);
        // 低完整性：没标签的算中等，只能读和执行
        let low = token.duplicate(Some(Level::Impersonation), false).unwrap();
        low.set_integrity(crate::token::LOW).unwrap();
        let open = with(&[(0, 0, FILE.all, w)]);
        assert_eq!((ask(&low, &open, 1).0, ask(&low, &open, 2).0), (Status::SUCCESS, Status::ACCESS_DENIED));
        assert_eq!(ask(&low, &open, 0x200_0000), (Status::SUCCESS, 0x12_00a9), "low_max");
        for want in [0x1_0000, WRITE_DAC] {
            assert_eq!(ask(&low, &open, want).0, Status::ACCESS_DENIED, "{want:x}");
        }
        let marked = |level, policy| Given {
            sacl: Some(Some(acl(&[(MANDATORY_LABEL, 0, policy, &Sid::new(16, &[level]))]))),
            ..open.clone()
        };
        for (policy, left) in [(2, 0x10_0020), (4, 0x12_0089)] {
            let marked = marked(crate::token::MEDIUM, policy);
            assert_eq!(ask(&low, &marked, 0x200_0000), (Status::SUCCESS, left), "标签 {policy}");
        }
        assert_eq!(ask(&low, &marked(crate::token::LOW, 1), 2), (Status::SUCCESS, 2));
    }

    /// 带 GUID 的（文档「ACCESS_ALLOWED_OBJECT_ACE」）：SID 在一个、两个、没有 GUID 的后面
    #[test]
    fn object_aces_skip_their_guids() {
        for (flags, guids) in [(0u32, 0), (1, 1), (2, 1), (3, 2)] {
            let body = [&7u32.to_le_bytes()[..], &flags.to_le_bytes(), &vec![0xEE; 16 * guids], &world().bytes()];
            let ace = Ace { kind: ALLOWED_OBJECT, flags: 0, body: body.concat() };
            assert_eq!(rule(&ace), Some((true, 7, world())), "标志 {flags}");
            // 尾巴短了的不越界
            let short = Ace { body: body.concat()[..9].to_vec(), ..ace };
            assert_eq!(rule(&short), None);
        }
    }
}
