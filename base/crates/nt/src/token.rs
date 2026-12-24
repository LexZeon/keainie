// SPDX-License-Identifier: LGPL-2.1-or-later
//! 令牌：这个进程的令牌，查它（`NtQueryInformationToken`，ADR 0154），打开它（`NtOpenProcessToken`，ADR 0195）。

use std::sync::Arc;

use crate::handles::{Handle, Handles, Opened, CURRENT_PROCESS, CURRENT_THREAD};
use crate::info::Answer;
use crate::{Host, Object, Status};

/// 文档「Access Rights for Access-Token Objects」。
pub const TOKEN_QUERY: u32 = 0x8;
pub const TOKEN_QUERY_SOURCE: u32 = 0x10;
pub const TOKEN_ALL_ACCESS: u32 = 0xF_01FF;
/// GENERIC_READ、WRITE、EXECUTE、ALL 对到的（SM/token_80000000 这些）：读比文档「Access Rights for Access-Token Objects」的
/// TOKEN_READ 多复制和查来源，写多调会话，执行多冒充和当主令牌
pub(crate) const GENERIC: [u32; 4] = [0x2_001A, 0x2_01E0, 0x2_0005, TOKEN_ALL_ACCESS];
const MAXIMUM_ALLOWED: u32 = 0x0200_0000;
/// 查什么：文档「TOKEN_INFORMATION_CLASS」，1 是 TokenUser。
pub const TOKEN_USER: u32 = 1;
/// 文档「GetCurrentProcessToken」「GetCurrentThreadToken」「GetCurrentThreadEffectiveToken」给的伪句柄。
pub const CURRENT_PROCESS_TOKEN: Handle = -4;
pub const CURRENT_THREAD_TOKEN: Handle = -5;
pub const CURRENT_THREAD_EFFECTIVE_TOKEN: Handle = -6;

/// 文档「SID」：版本 1、几段、6 字节的颁发机构（高位在前）、各段 4 字节。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sid {
    pub authority: u64,
    pub parts: Vec<u32>,
}

impl Sid {
    pub fn new(authority: u64, parts: &[u32]) -> Sid {
        Sid { authority, parts: parts.to_vec() }
    }
    /// 从 `bytes` 开头读：版本不是 1、多于 15 段（文档「SID」的 SID_MAX_SUB_AUTHORITIES）、装不下的是 None
    pub fn parse(bytes: &[u8]) -> Option<Sid> {
        let (&[revision, count, authority @ ..], rest) = bytes.split_first_chunk::<8>()?;
        if revision != 1 || count > 15 {
            return None;
        }
        let parts = rest.get(..4 * usize::from(count))?.as_chunks::<4>().0.iter().map(|&p| u32::from_le_bytes(p));
        let authority = authority.iter().fold(0, |all, &b| all << 8 | u64::from(b));
        Some(Sid { authority, parts: parts.collect() })
    }
    pub fn bytes(&self) -> Vec<u8> {
        let mut out = self.head().to_le_bytes().to_vec();
        out.extend(self.parts.iter().flat_map(|part| part.to_le_bytes()));
        out
    }
    /// 前 8 个字节：版本、几段、颁发机构
    fn head(&self) -> u64 {
        let mut head = [0u8; 8];
        head[0] = 1;
        head[1] = self.parts.len() as u8;
        head[2..].copy_from_slice(&self.authority.to_be_bytes()[2..]);
        u64::from_le_bytes(head)
    }
    /// 一共几个字节
    fn size(&self) -> usize {
        8 + 4 * self.parts.len()
    }
}

/// 文档「SID Components」的写法：`S-1-颁发机构-各段`，都是十进制（颁发机构不到 2 的 32 次方时）。
impl std::fmt::Display for Sid {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "S-1-{}", self.authority)?;
        self.parts.iter().try_for_each(|part| write!(f, "-{part}"))
    }
}

/// 这个进程是谁：查对象的描述符时拿它比（[`crate::security`]）
pub struct Identity {
    pub user: Sid,
    /// 主要组
    pub group: Sid,
    /// 这次登录的
    pub logon: Sid,
    groups: Vec<Sid>,
}

impl Identity {
    /// 用户自己，或者在的组
    pub fn is(&self, sid: &Sid) -> bool {
        *sid == self.user || self.groups.contains(sid)
    }
}

/// 坐在电脑前登录的本机普通用户在哪些组里，照文档「Well-known SIDs」：每个人、本机账号、Users、坐在电脑前的（两种）、
/// 验证过的用户、这个组织、本地，再加主要组（没有域的是「无」，513）和这次登录的
pub fn identity() -> &'static Identity {
    static WHO: std::sync::OnceLock<Identity> = std::sync::OnceLock::new();
    WHO.get_or_init(|| {
        let user = Token::this_process().user;
        let mut parts = user.parts.clone();
        *parts.last_mut().expect("用户的 SID 有好几段") = 513;
        let (group, logon) = (Sid::new(5, &parts), Sid::new(5, &[5, 0, 1]));
        let mut groups = vec![group.clone(), logon.clone()];
        for (authority, parts) in
            [(1, &[0][..]), (5, &[113]), (5, &[32, 545]), (5, &[4]), (2, &[1]), (5, &[11]), (5, &[15]), (2, &[0])]
        {
            groups.push(Sid::new(authority, parts));
        }
        Identity { user, group, logon, groups }
    })
}

/// 一个令牌。
#[derive(Debug)]
pub struct Token {
    user: Sid,
    /// 有的特权和它们的状态（特权号、SE_PRIVILEGE_* 的位）
    privileges: std::sync::Mutex<Vec<(u64, u32)>>,
}

/// 文档「TOKEN_PRIVILEGES」「LUID_AND_ATTRIBUTES」的状态位
pub const SE_PRIVILEGE_ENABLED_BY_DEFAULT: u32 = 0x1;
pub const SE_PRIVILEGE_ENABLED: u32 = 0x2;
/// 文档「Privilege Constants」里的特权号从 2（SeCreateTokenPrivilege）到 36（SeDelegateSessionUserImpersonatePrivilege）
const KNOWN_PRIVILEGES: std::ops::RangeInclusive<u64> = 2..=36;

/// 普通用户（底座的令牌是普通用户、没提权，ADR 0195）有的特权：文档「User Rights Assignment」里工作站上默认给 Users 的
/// 关机（19）、跳过遍历检查（23）、从扩展坞取下（25）、加大工作集（33）、改时区（34）。只有跳过遍历检查默认开着
/// （真 Windows 的 NtAdjustPrivilegesToken/disable_change_notify 答旧状态 3）
fn standard_user_privileges() -> Vec<(u64, u32)> {
    let on = SE_PRIVILEGE_ENABLED | SE_PRIVILEGE_ENABLED_BY_DEFAULT;
    vec![(19, 0), (23, on), (25, 0), (33, 0), (34, 0)]
}

/// [`Token::adjust`] 的结果：改之前的（只记真变了的），是不是要的都给了
#[derive(Debug, PartialEq, Eq)]
pub struct Adjusted {
    pub previous: Vec<(u64, u32)>,
    pub all_assigned: bool,
}

impl Token {
    /// 这个进程的令牌。用户照本机账号的样子：颁发机构 5、5 段、第一段 21（/user_layout）。
    /// 后面几段每台机器、每个用户都不一样，题不问，程序也不该依赖；这里取 0、0、0、1000。
    pub fn this_process() -> Token {
        Token {
            user: Sid { authority: 5, parts: vec![21, 0, 0, 0, 1000] },
            privileges: std::sync::Mutex::new(standard_user_privileges()),
        }
    }
    /// 开、关特权（`NtAdjustPrivilegesToken`，文档「AdjustTokenPrivileges」）。`change` 是 (特权号, 要的状态位)；
    /// `apply` 是 false 时只算不改（放旧状态的地方不够时什么都不改，/old_state_too_small）。
    /// 只看 SE_PRIVILEGE_ENABLED 那一位；状态没变的不记进旧状态（/disable_again）；令牌里没有的、文档里有的特权
    /// 算没给（STATUS_NOT_ALL_ASSIGNED，/not_held），文档里没有的号不管（真 Windows 答成功，/no_such_privilege）。
    /// `disable_all` 关掉开着的全部，不看 `change`
    pub fn adjust(&self, disable_all: bool, change: &[(u64, u32)], apply: bool) -> Adjusted {
        let mut privileges = self.privileges.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut after = privileges.clone();
        let mut previous = Vec::new();
        let mut all_assigned = true;
        let mut set = |luid: u64, enable: bool, previous: &mut Vec<(u64, u32)>| -> bool {
            let Some(entry) = after.iter_mut().find(|(l, _)| *l == luid) else { return false };
            let now = entry.1 & SE_PRIVILEGE_ENABLED != 0;
            if now != enable {
                previous.push(*entry);
                entry.1 = if enable { entry.1 | SE_PRIVILEGE_ENABLED } else { entry.1 & !SE_PRIVILEGE_ENABLED };
            }
            true
        };
        if disable_all {
            let enabled: Vec<u64> =
                privileges.iter().filter(|(_, a)| a & SE_PRIVILEGE_ENABLED != 0).map(|(l, _)| *l).collect();
            for luid in enabled {
                set(luid, false, &mut previous);
            }
        } else {
            for &(luid, attributes) in change {
                if !set(luid, attributes & SE_PRIVILEGE_ENABLED != 0, &mut previous) && KNOWN_PRIVILEGES.contains(&luid)
                {
                    all_assigned = false;
                }
            }
        }
        if apply {
            *privileges = after;
        }
        Adjusted { previous, all_assigned }
    }
    /// 有没有这个特权，而且开着
    pub fn enabled(&self, luid: u64) -> bool {
        let privileges = self.privileges.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        privileges.iter().any(|&(l, a)| l == luid && a & SE_PRIVILEGE_ENABLED != 0)
    }
    pub fn user(&self) -> &Sid {
        &self.user
    }
}

/// 要的权限换成令牌的权限：通用的照文档换；MAXIMUM_ALLOWED 给全部：自己进程的令牌，默认的安全描述给这个用户全部权限
/// （普通用户、没提权也一样，ADR 0195）。
pub fn token_access(access: u32) -> u32 {
    let mut rights = access & !(0xF000_0000 | MAXIMUM_ALLOWED);
    for (i, token) in GENERIC.into_iter().enumerate() {
        if access & (0x8000_0000 >> i) != 0 {
            rights |= token;
        }
    }
    if access & MAXIMUM_ALLOWED != 0 {
        rights |= TOKEN_ALL_ACCESS;
    }
    rights
}

/// `NtOpenProcessToken`：打开 `process` 的令牌，返回令牌和给的权限（文档「ZwOpenProcessTokenEx」「OpenProcessToken」）。
/// 进程句柄要能查：PROCESS_QUERY_LIMITED_INFORMATION，有 PROCESS_QUERY_INFORMATION 也行（文档「Process Security and Access
/// Rights」：有它就自动有前一种），只能读内存的是 C0000022（NtOpenProcessToken/no_query_process）。线程的伪句柄是 C0000024
/// （/current_thread），令牌的伪句柄当进程是 C0000008（/token_pseudo）。进程看过了再看权限：什么权限都不要是 C0000022
/// （/zero_access，和打开链接一样，NtOpenSymbolicLinkObject/zero_access）。只有这个进程自己；别的进程的令牌还没有。
pub fn open<H: Host>(
    handles: &Handles<Object<H>>,
    this: &Arc<Token>,
    process: Handle,
    access: u32,
) -> Result<(Object<H>, u32), Status> {
    use crate::process::{Process, PROCESS_QUERY_INFORMATION, PROCESS_QUERY_LIMITED_INFORMATION};
    match process {
        CURRENT_PROCESS => {}
        CURRENT_THREAD => return Err(Status::OBJECT_TYPE_MISMATCH),
        CURRENT_PROCESS_TOKEN | CURRENT_THREAD_TOKEN | CURRENT_THREAD_EFFECTIVE_TOKEN => {
            return Err(Status::INVALID_HANDLE)
        }
        handle => match handles.get(handle)? {
            Opened { object: Object::Process(_), access }
                if access & (PROCESS_QUERY_INFORMATION | PROCESS_QUERY_LIMITED_INFORMATION) == 0 =>
            {
                return Err(Status::ACCESS_DENIED)
            }
            Opened { object: Object::Process(p), .. } if p.is_this_process() => {}
            Opened { object: Object::Process(_), .. } => return Err(Status::NOT_IMPLEMENTED),
            _ => return Err(Status::OBJECT_TYPE_MISMATCH),
        },
    }
    match token_access(access) {
        0 => Err(Status::ACCESS_DENIED),
        granted => Ok((Object::Token(Arc::clone(this)), granted)),
    }
}

/// `NtQueryInformationToken` 查到的（tools/nt-answers/q_token.h）。`this` 是这个进程的令牌，`buffer` 是答案放在哪
/// （答案里有一个指向它里面的指针）。先看查什么，再看句柄和权限，长度最后由放答案的人看：
/// 句柄关了又给了不认识的类别是 C0000003（/closed_bad_class），句柄关了长度又太短是 C0000008（/closed_short）。
pub fn query<H: Host>(
    handles: &Handles<Object<H>>,
    this: &Arc<Token>,
    token: Handle,
    class: u32,
    buffer: u64,
) -> Result<Answer, Status> {
    if class != TOKEN_USER {
        return Err(Status::INVALID_INFO_CLASS);
    }
    let token = find(handles, this, token, TOKEN_QUERY)?;
    Ok(token_user(token.user(), buffer))
}

/// 句柄指着的令牌，要有 `needs` 的权限（查要 TOKEN_QUERY，/no_query_access；改特权要 TOKEN_ADJUST_PRIVILEGES，
/// NtAdjustPrivilegesToken/no_adjust_access）。伪句柄：这个进程的令牌、这条线程实际用的（没冒充别人时就是进程的）
/// （/current_process_token、/current_effective_token）；这条线程自己的没冒充别人时没有（/current_thread_token）；
/// 进程的伪句柄当令牌 C0000024（/current_process，NtAdjustPrivilegesToken/process_handle），线程的照同一个道理
pub fn find<H: Host>(
    handles: &Handles<Object<H>>,
    this: &Arc<Token>,
    token: Handle,
    needs: u32,
) -> Result<Arc<Token>, Status> {
    Ok(match token {
        CURRENT_PROCESS_TOKEN | CURRENT_THREAD_EFFECTIVE_TOKEN => Arc::clone(this),
        CURRENT_THREAD_TOKEN => return Err(Status::NO_TOKEN),
        CURRENT_PROCESS | CURRENT_THREAD => return Err(Status::OBJECT_TYPE_MISMATCH),
        handle => match handles.get(handle)? {
            Opened { object: Object::Token(_), access } if access & needs != needs => {
                return Err(Status::ACCESS_DENIED)
            }
            Opened { object: Object::Token(token), .. } => token,
            _ => return Err(Status::OBJECT_TYPE_MISMATCH),
        },
    })
}

/// TokenUser 的摆法（/user_layout，64 位）：开头是 TOKEN_USER，指向 SID 的指针、属性 0；SID 跟在 0x10，正好装下。
/// 0xC～0x10 写不写没量过，不动。
fn token_user(sid: &Sid, buffer: u64) -> Answer {
    const SID_AT: usize = 0x10;
    let mut fields = vec![(0, buffer.wrapping_add(SID_AT as u64), 8), (8, 0, 4), (SID_AT, sid.head(), 8)];
    fields.extend(sid.parts.iter().enumerate().map(|(i, &part)| (SID_AT + 8 + 4 * i, part as u64, 4)));
    Answer { size: SID_AT + sid.size(), fields, need_when_wrong: true }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 真 Windows 的 NtAdjustPrivilegesToken/*：关跳过遍历检查，旧状态是 3；再关一次旧状态空；开回来旧状态是 1；
    /// 令牌里没有的、文档里有的特权算没给；文档里没有的号不管；只算不改时状态不动
    #[test]
    fn privileges_change_like_real_windows() {
        let token = Token::this_process();
        let off = token.adjust(false, &[(23, 0)], true);
        assert_eq!(off, Adjusted { previous: vec![(23, 3)], all_assigned: true });
        assert_eq!(token.adjust(false, &[(23, 0)], true).previous, vec![]);
        assert_eq!(token.adjust(false, &[(23, SE_PRIVILEGE_ENABLED)], true).previous, vec![(23, 1)]);
        assert!(!token.adjust(false, &[(2, SE_PRIVILEGE_ENABLED)], true).all_assigned);
        assert!(token.adjust(false, &[(0x9999, SE_PRIVILEGE_ENABLED)], true).all_assigned);
        assert_eq!(token.adjust(false, &[(23, 0)], false).previous, vec![(23, 3)], "只算");
        assert_eq!(token.adjust(false, &[(23, 0)], false).previous, vec![(23, 3)], "上一次没改");
        let all = token.adjust(true, &[], true);
        assert_eq!(all.previous, vec![(23, 3)], "关全部只关开着的");
    }

    #[test]
    fn generic_rights_become_token_rights() {
        assert_eq!(token_access(TOKEN_QUERY), TOKEN_QUERY);
        assert_eq!(token_access(0x8000_0000), 0x2_001A);
        assert_eq!(token_access(0x8000_0000) & TOKEN_QUERY, TOKEN_QUERY, "GENERIC_READ 能查");
        assert_eq!(token_access(MAXIMUM_ALLOWED), TOKEN_ALL_ACCESS);
        assert_eq!(token_access(0x1000_0000 | TOKEN_QUERY_SOURCE), TOKEN_ALL_ACCESS);
        assert_eq!(token_access(0), 0);
    }

    #[test]
    fn token_user_is_laid_out_like_windows() {
        let token = Token::this_process();
        let answer = token_user(token.user(), 0x1000);
        // 64 位 0x2c（/user_layout 的 need）
        assert_eq!(answer.size, 0x2c);
        let mut got = vec![0xa5; answer.size];
        answer.lay_out(&mut got);
        assert_eq!(&got[..8], &0x1010u64.to_le_bytes(), "指针指向缓冲区里的 0x10");
        assert_eq!(&got[8..12], &[0; 4], "属性 0");
        assert_eq!(&got[12..16], &[0xa5; 4], "没量过的不动");
        // S-1-5-21-…：版本 1、5 段、颁发机构 5（6 个字节、高位在前）、第一段 21
        assert_eq!(&got[16..24], &[1, 5, 0, 0, 0, 0, 0, 5]);
        assert_eq!(&got[24..28], &21u32.to_le_bytes());
    }
}
