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
/// 通用权限对到的（同一篇文档）：TOKEN_READ 是 STANDARD_RIGHTS_READ 加 TOKEN_QUERY；TOKEN_WRITE 是 STANDARD_RIGHTS_WRITE 加
/// 改特权、改组、改默认的三样；TOKEN_EXECUTE 是 STANDARD_RIGHTS_EXECUTE
const TOKEN_READ: u32 = 0x2_0008;
const TOKEN_WRITE: u32 = 0x2_00E0;
const TOKEN_EXECUTE: u32 = 0x2_0000;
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

/// 一个令牌。
#[derive(Debug)]
pub struct Token {
    user: Sid,
}

impl Token {
    /// 这个进程的令牌。用户照本机账号的样子：颁发机构 5、5 段、第一段 21（/user_layout）。
    /// 后面几段每台机器、每个用户都不一样，题不问，程序也不该依赖；这里取 0、0、0、1000。
    pub fn this_process() -> Token {
        Token { user: Sid { authority: 5, parts: vec![21, 0, 0, 0, 1000] } }
    }
    pub fn user(&self) -> &Sid {
        &self.user
    }
}

/// 要的权限换成令牌的权限：通用的照文档换；MAXIMUM_ALLOWED 给全部：自己进程的令牌，默认的安全描述给这个用户全部权限
/// （普通用户、没提权也一样，ADR 0195）。
pub fn token_access(access: u32) -> u32 {
    let mut rights = access & !(0xF000_0000 | MAXIMUM_ALLOWED);
    for (generic, token) in [
        (0x8000_0000, TOKEN_READ),
        (0x4000_0000, TOKEN_WRITE),
        (0x2000_0000, TOKEN_EXECUTE),
        (0x1000_0000, TOKEN_ALL_ACCESS),
    ] {
        if access & generic != 0 {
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
    let token = match token {
        // 这个进程的令牌、这条线程实际用的（没冒充别人时就是进程的）（/current_process_token、/current_effective_token）
        CURRENT_PROCESS_TOKEN | CURRENT_THREAD_EFFECTIVE_TOKEN => Arc::clone(this),
        // 这条线程自己的：没冒充别人时没有（/current_thread_token）
        CURRENT_THREAD_TOKEN => return Err(Status::NO_TOKEN),
        // 进程的伪句柄当令牌：C0000024（/current_process）；线程的没问过，照同一个道理
        CURRENT_PROCESS | CURRENT_THREAD => return Err(Status::OBJECT_TYPE_MISMATCH),
        handle => match handles.get(handle)? {
            // 要 TOKEN_QUERY（/no_query_access）
            Opened { object: Object::Token(_), access } if access & TOKEN_QUERY == 0 => {
                return Err(Status::ACCESS_DENIED)
            }
            Opened { object: Object::Token(token), .. } => token,
            _ => return Err(Status::OBJECT_TYPE_MISMATCH),
        },
    };
    Ok(token_user(token.user(), buffer))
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

    #[test]
    fn generic_rights_become_token_rights() {
        assert_eq!(token_access(TOKEN_QUERY), TOKEN_QUERY);
        assert_eq!(token_access(0x8000_0000), TOKEN_READ);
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
