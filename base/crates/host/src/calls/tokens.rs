// SPDX-License-Identifier: LGPL-2.1-or-later
//! 令牌的调用：线程的令牌、复制、收窄、改它、冒充、准不准（令牌是什么样在 [`base_nt::token`]）。
//! 参数顺序照公开的头文件（ntifs.h 的 Zw*）、文档里对应的 Win32 函数，和 Wine 的 include/winternl.h。

use super::*;
use base_nt::security::{Acl, Given, Mapping};
use base_nt::token::{self, Level, Sid, Token};

/// 文档「Thread Security and Access Rights」
const THREAD_QUERY: u32 = 0x40 | 0x800;
const THREAD_SET_THREAD_TOKEN: u32 = 0x80;
const THREAD_IMPERSONATE: u32 = 0x100;
/// 一串组、特权最多收几条，再多当乱的
const MOST: u32 = 4096;

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    fn bytes_at<const N: usize>(&self, at: u64) -> Result<[u8; N], Status> {
        let mut bytes = [0; N];
        self.memory.read(at, &mut bytes).then_some(bytes).ok_or(Status::ACCESS_VIOLATION)
    }
    pub(super) fn u64_at(&self, at: u64) -> Result<u64, Status> {
        self.bytes_at(at).map(u64::from_le_bytes)
    }
    fn u32_at(&self, at: u64) -> Result<u32, Status> {
        self.bytes_at(at).map(u32::from_le_bytes)
    }
    fn put(&self, at: u64, bytes: &[u8]) -> Result<(), Status> {
        self.memory.write(at, bytes).then_some(()).ok_or(Status::ACCESS_VIOLATION)
    }

    /// `NtAccessCheck`（文档「AccessCheck」）的 8 个参数：描述、令牌、要什么、通用权限怎么对、用上的特权放在哪、多大放在哪、
    /// 准了哪些放在哪、准不准放在哪。令牌要是冒充用的（C000005C，`/primary`）、不能是「匿名」（C00000A5）、要 TOKEN_QUERY；
    /// 要的里面还有通用权限 C00000E6；描述缺所有者、缺组 C0000079；放特权的地方不到 0x14 个字节 C0000023、写要多大。
    /// 答案写在后两个地方，调用本身成功
    pub(super) fn access_check(&self, a: &Arguments) -> Status {
        const SET: u32 = 0x14;
        let check = || {
            let [descriptor_at, _, want, mapping_at, set_at, length_at, granted_at, status_at] =
                std::array::from_fn(|i| a.get(i));
            let want = want as u32;
            if !self.memory.can_write(granted_at, 4) || !self.memory.can_write(status_at, 4) {
                return Err(Status::ACCESS_VIOLATION);
            }
            let mapping = self.bytes_at::<16>(mapping_at)?;
            let [read, write, execute, all] =
                [0, 4, 8, 12].map(|i| u32::from_le_bytes(mapping[i..i + 4].try_into().unwrap()));
            if self.u32_at(length_at)? < SET {
                self.put(length_at, &SET.to_le_bytes())?;
                return Err(Status::BUFFER_TOO_SMALL);
            }
            // 没用上特权的：0 个。后面不成的也先写上（`/generic_wanted`、`/bad_token` 的 privs=0）
            self.put(set_at, &[0; 8])?;
            if want & 0xF000_0000 != 0 {
                return Err(Status::GENERIC_NOT_MAPPED);
            }
            let token = token::find(&self.handles, &self.token, a.handle(1), token::TOKEN_QUERY)?;
            if !token.is_impersonation() {
                return Err(Status::NO_IMPERSONATION_TOKEN);
            }
            if token.level() < Level::Identification {
                return Err(Status::BAD_IMPERSONATION_LEVEL);
            }
            if descriptor_at == 0 {
                return Err(Status::INVALID_SECURITY_DESCR);
            }
            let descriptor = Given::read(&self.memory, descriptor_at)?;
            if !descriptor.is_whole() {
                return Err(Status::INVALID_SECURITY_DESCR);
            }
            let (status, granted) = descriptor.check(&token, want, &Mapping { read, write, execute, all });
            self.put(granted_at, &granted.to_le_bytes())?;
            self.put(status_at, &status.0.to_le_bytes())
        };
        check().err().unwrap_or(Status::SUCCESS)
    }

    /// `NtPrivilegeCheck`（文档「PrivilegeCheck」）的 3 个参数：令牌、PRIVILEGE_SET（几个、是不是全都要、各 12 个字节）、答在哪。
    /// 有而且开着的那几个标上「用过」（`/enabled`、`/any_of_two`）
    pub(super) fn privilege_check(&self, a: &Arguments) -> Status {
        const USED_FOR_ACCESS: u32 = 0x8000_0000;
        let check = || {
            let (set_at, answer_at) = (a.get(1), a.get(2));
            let (count, control) = (self.u32_at(set_at)?, self.u32_at(set_at + 4)?);
            if !self.memory.can_write(answer_at, 1) {
                return Err(Status::ACCESS_VIOLATION);
            }
            let token = token::find(&self.handles, &self.token, a.handle(0), token::TOKEN_QUERY)?;
            if token.is_impersonation() && token.level() < Level::Identification {
                return Err(Status::BAD_IMPERSONATION_LEVEL);
            }
            if count > MOST {
                return Err(Status::INVALID_PARAMETER);
            }
            let entry = |i: usize| set_at + 8 + 12 * i as u64;
            let wanted = (0..count as usize).map(|i| self.u64_at(entry(i))).collect::<Result<Vec<_>, _>>()?;
            let (held, ok) = token.has(&wanted, control & 1 != 0);
            for i in (0..held.len()).filter(|i| held[*i]) {
                let state = self.u32_at(entry(i) + 8)? | USED_FOR_ACCESS;
                self.put(entry(i) + 8, &state.to_le_bytes())?;
            }
            self.put(answer_at, &[ok.into()])
        };
        check().err().unwrap_or(Status::SUCCESS)
    }

    fn give_token(&self, at: u64, token: Arc<Token>, access: u32, inherit: bool) -> Result<(), Status> {
        let flags = HandleFlags { inherit, protect: false };
        let handle = self.handles.insert_with(Object::Token(token), access, flags, None);
        self.put(at, &(handle as u64).to_le_bytes())
    }

    /// `NtOpenThreadToken`（ntifs.h 的 ZwOpenThreadTokenEx 少一个属性）：线程、权限、是不是以进程的身份打开、句柄放在哪
    pub(super) fn open_thread_token(&self, a: &Arguments) -> Status {
        self.open_worn(a, 0, a.get(3))
    }
    pub(super) fn open_thread_token_ex(&self, a: &Arguments) -> Status {
        self.open_worn(a, a.get(3) as u32, a.get(4))
    }
    fn open_worn(&self, a: &Arguments, attributes: u32, handle_at: u64) -> Status {
        let open = || {
            if !self.memory.can_write(handle_at, 8) {
                return Err(Status::ACCESS_VIOLATION);
            }
            let thread = base_nt::thread::target(&self.handles, a.handle(0), THREAD_QUERY)?;
            let (token, granted) = token::open_worn(&thread, a.get(1) as u32, a.get(2) as u8 != 0)?;
            self.give_token(handle_at, token, granted, attributes & 2 != 0)
        };
        open().err().unwrap_or(Status::SUCCESS)
    }

    /// `NtDuplicateToken`（文档「DuplicateTokenEx」、ntifs.h 的 ZwDuplicateToken）的 6 个参数：令牌（要 TOKEN_DUPLICATE）、权限（0 是照原来的句柄，
    /// `/primary_same_access`）、OBJECT_ATTRIBUTES、只要开着的、种类（1 主令牌、2 冒充用的）、句柄放在哪。
    /// 冒充到什么程度在 OBJECT_ATTRIBUTES 的 SecurityQualityOfService 里，没给是「匿名」（`/impersonation_no_qos`）
    pub(super) fn duplicate_token(&self, a: &Arguments) -> Status {
        const QUALITY: u32 = 12;
        let duplicate = || {
            let (attributes, handle_at) = (a.get(2), a.get(5));
            if !self.memory.can_write(handle_at, 8) {
                return Err(Status::ACCESS_VIOLATION);
            }
            let (mut inherit, mut quality) = (false, 0);
            if attributes != 0 {
                // attrs.c 的 NtDuplicateToken_short、_zero
                if self.u32_at(attributes)? != 0x30 {
                    return Err(Status::INVALID_PARAMETER);
                }
                inherit = self.u32_at(attributes + 0x18)? & 2 != 0;
                quality = self.u64_at(attributes + 0x28)?;
            }
            let mut level = Level::Anonymous;
            if quality != 0 {
                if self.u32_at(quality)? != QUALITY {
                    return Err(Status::INVALID_PARAMETER);
                }
                level = Level::new(self.u32_at(quality + 4)?)?;
            }
            let level = match a.get(4) as u32 {
                1 => None,
                2 => Some(level),
                _ => return Err(Status::INVALID_PARAMETER),
            };
            let (token, given) = token::find_real(&self.handles, &self.token, a.handle(0), token::TOKEN_DUPLICATE)?;
            let new = token.duplicate(level, a.get(3) as u8 != 0)?;
            let access = match token::token_access(a.get(1) as u32) {
                0 => given,
                access => access,
            };
            self.give_token(handle_at, Arc::new(new), access, inherit)
        };
        duplicate().err().unwrap_or(Status::SUCCESS)
    }

    /// 一串 SID：开头是几个，8 字节以后一项 16 个字节（指针、状态）；没给是空的
    fn sids_at(&self, at: u64) -> Result<Vec<(Sid, u32)>, Status> {
        if at == 0 {
            return Ok(Vec::new());
        }
        self.sid_table_at(at + 8, self.u32_at(at)?)
    }
    /// 文档「SID_AND_ATTRIBUTES」一项挨一项
    fn sid_table_at(&self, at: u64, count: u32) -> Result<Vec<(Sid, u32)>, Status> {
        if count > MOST {
            return Err(Status::INVALID_PARAMETER);
        }
        let each = |i| {
            let entry = at + 16 * u64::from(i);
            Ok((Sid::read(&self.memory, self.u64_at(entry)?)?, self.u32_at(entry + 8)?))
        };
        (0..count).map(each).collect()
    }

    /// `NtFilterToken`（文档「CreateRestrictedToken」、ntifs.h 的 ZwFilterToken）的 6 个参数：令牌（要 TOKEN_DUPLICATE）、标志、
    /// 改成只拿来拒绝的组、去掉的特权、另加的名单（状态要是 0，`/restrict_with_attributes`）、句柄放在哪
    pub(super) fn filter_token(&self, a: &Arguments) -> Status {
        let filter = || {
            if !self.memory.can_write(a.get(5), 8) {
                return Err(Status::ACCESS_VIOLATION);
            }
            let (token, access) = token::find_real(&self.handles, &self.token, a.handle(0), token::TOKEN_DUPLICATE)?;
            let deny: Vec<Sid> = self.sids_at(a.get(2))?.into_iter().map(|(sid, _)| sid).collect();
            let mut remove = Vec::new();
            if a.get(3) != 0 {
                let count = self.u32_at(a.get(3))?;
                if count > MOST {
                    return Err(Status::INVALID_PARAMETER);
                }
                for i in 0..u64::from(count) {
                    remove.push(self.u64_at(a.get(3) + 4 + 12 * i)?);
                }
            }
            let limits = self.sids_at(a.get(4))?;
            if limits.iter().any(|(_, state)| *state != 0) {
                return Err(Status::INVALID_PARAMETER);
            }
            let limits: Vec<Sid> = limits.into_iter().map(|(sid, _)| sid).collect();
            let new = token.filter(a.get(1) as u32, &remove, &deny, &limits)?;
            self.give_token(a.get(5), Arc::new(new), access, false)
        };
        filter().err().unwrap_or(Status::SUCCESS)
    }

    /// `NtCreateLowBoxToken`（放进应用容器，文档「SECURITY_CAPABILITIES」；接口照 Chromium 公开的源码
    /// `sandbox/win/src/nt_internals.h`）的 9 个参数：句柄放在哪、令牌（要 TOKEN_DUPLICATE）、权限、OBJECT_ATTRIBUTES、容器的 SID、
    /// 几样能力、能力的表、几个句柄、句柄的表（容器自己的命名对象文件夹这些，要它们一直开着：底座没有单独的文件夹，不用留）
    pub(super) fn box_token(&self, a: &Arguments) -> Status {
        let make = || {
            let (handle_at, attributes, count) = (a.get(0), a.get(3), a.get(5) as u32);
            if !self.memory.can_write(handle_at, 8) {
                return Err(Status::ACCESS_VIOLATION);
            }
            let (token, given) = token::find_real(&self.handles, &self.token, a.handle(1), token::TOKEN_DUPLICATE)?;
            let inherit = attributes != 0 && self.u32_at(attributes + 0x18)? & 2 != 0;
            // 没给是哪个容器 C000000D（`AC/lowbox_null_sid`）
            let sid = match a.get(4) {
                0 => return Err(Status::INVALID_PARAMETER),
                at => Sid::read(&self.memory, at)?,
            };
            let new = token.boxed(sid, self.sid_table_at(a.get(6), count)?)?;
            let access = match token::token_access(a.get(2) as u32) {
                0 => given,
                access => access,
            };
            self.give_token(handle_at, Arc::new(new), access, inherit)
        };
        make().err().unwrap_or(Status::SUCCESS)
    }

    /// `NtCompareTokens`：两个令牌、答在哪（一个字节）。先写 0，句柄不对时就停在 0（`/bad_first`）
    pub(super) fn compare_tokens(&self, a: &Arguments) -> Status {
        let compare = || {
            self.put(a.get(2), &[0])?;
            let find = |which| token::find(&self.handles, &self.token, a.handle(which), token::TOKEN_QUERY);
            let (first, second) = (find(0)?, find(1)?);
            let same = Arc::ptr_eq(&first, &second) || first.same_rights(&second);
            self.put(a.get(2), &[same.into()])
        };
        compare().err().unwrap_or(Status::SUCCESS)
    }

    /// `NtAdjustGroupsToken`（文档「AdjustTokenGroups」）的 6 个参数：令牌、回到默认、改哪些、放旧状态的地方多大、放旧状态的地方、
    /// 实际要多大放在哪。没说回到默认又没给改哪些 C000000D（`/null_new`）；没要旧状态的不写多大（`/reset`）
    pub(super) fn adjust_groups(&self, a: &Arguments) -> Status {
        const NOT_ALL_ASSIGNED: Status = Status(0x106);
        let adjust = || {
            let (reset, change_at, room) = (a.get(1) as u8 != 0, a.get(2), a.get(3) & 0xffff_ffff);
            let (old_at, need_at) = (a.get(4), a.get(5));
            if !reset && change_at == 0 {
                return Err(Status::INVALID_PARAMETER);
            }
            let token = token::find(&self.handles, &self.token, a.handle(0), token::TOKEN_ADJUST_GROUPS)?;
            let change = if reset { Vec::new() } else { self.sids_at(change_at)? };
            // 写不了旧状态的就先别改
            if old_at != 0 {
                self.put(need_at, &0u32.to_le_bytes())?;
                if room < 8 || !self.memory.can_write(old_at, room as usize) {
                    return Err(if room < 8 { Status::BUFFER_TOO_SMALL } else { Status::ACCESS_VIOLATION });
                }
            }
            let (previous, all) = token.adjust_groups(reset, &change)?;
            if old_at != 0 {
                let bytes = token::group_list(&previous, old_at);
                self.put(need_at, &(bytes.len() as u32).to_le_bytes())?;
                if bytes.len() as u64 > room {
                    // 改回去：放不下时一个都不改
                    token.adjust_groups(false, &previous)?;
                    return Err(Status::BUFFER_TOO_SMALL);
                }
                self.put(old_at, &bytes)?;
            }
            Ok(if all { Status::SUCCESS } else { NOT_ALL_ASSIGNED })
        };
        adjust().unwrap_or_else(|status| status)
    }

    /// `NtSetInformationToken`（文档「SetTokenInformation」）的 4 个参数：令牌、改什么、从哪读、多大。先看有没有这一类、能不能改，
    /// 再看句柄；默认的那几样要 TOKEN_ADJUST_DEFAULT（`/needs_adjust_default`）
    pub(super) fn set_token(&self, a: &Arguments) -> Status {
        let set = || {
            let (class, at, length) = (a.get(1) as u32, a.get(2), a.get(3) & 0xffff_ffff);
            let need = match class {
                4..=6 => 8,
                24 | 26 => 4,
                25 => 16,
                // 要 SYSTEM 才有的特权（`/session`、`/virtualization_allowed`、`/mandatory_policy`、`/origin`、`/linked`）。
                // 有几类长度先不对（`TK/set_class_14`、`_17`、`_19`、`_39`、`_42`）
                14 | 17 | 19 | 39 | 42 if length == 0 => return Err(Status::INFO_LENGTH_MISMATCH),
                12 | 16 | 17 | 19 | 23 | 27 => return Err(Status::PRIVILEGE_NOT_HELD),
                14 | 39 | 42 => return Err(Status::NOT_IMPLEMENTED),
                _ => return Err(Status::INVALID_INFO_CLASS),
            };
            let token = token::find(&self.handles, &self.token, a.handle(0), token::TOKEN_ADJUST_DEFAULT)?;
            if length < need {
                return Err(Status::INFO_LENGTH_MISMATCH);
            }
            let sid = || Sid::read(&self.memory, self.u64_at(at)?);
            match class {
                4 => token.set_owner(sid()?),
                5 => token.set_primary_group(sid()?),
                6 => {
                    let dacl = match self.u64_at(at)? {
                        0 => None,
                        at => Some(Acl::read(&self.memory, at)?),
                    };
                    token.set_dacl(dacl);
                    Ok(())
                }
                // 没准许虚拟化的：答成功，还是关着（`TK/set_virtualization_on`）
                24 => self.u32_at(at).map(|_| ()),
                25 => {
                    let label = sid()?;
                    // 要是完整性的 SID（文档「Well-known SIDs」：S-1-16-…，`TK/set_integrity_5`）
                    match (label.authority, label.parts.as_slice()) {
                        (16, [level]) => token.set_integrity(*level),
                        _ => Err(Status::INVALID_LABEL),
                    }
                }
                _ => {
                    token.set_ui_access(self.u32_at(at)? != 0);
                    Ok(())
                }
            }
        };
        set().err().unwrap_or(Status::SUCCESS)
    }

    /// 线程冒充谁（设线程第 5 类，文档「SetThreadToken」）：8 个字节的令牌句柄，0 是不冒充了；令牌要 TOKEN_IMPERSONATE，
    /// 线程要 THREAD_SET_THREAD_TOKEN；已经结束的线程也成功（`/impersonate_exited`）
    pub(super) fn set_thread_impersonation(&self, a: &Arguments) -> Status {
        let set = || {
            if a.get(3) & 0xffff_ffff != 8 {
                return Err(Status::INFO_LENGTH_MISMATCH);
            }
            let handle = self.u64_at(a.get(2))? as Handle;
            let thread = base_nt::thread::target(&self.handles, a.handle(0), THREAD_SET_THREAD_TOKEN)?;
            if handle == 0 {
                return thread.impersonate(None);
            }
            let (token, _) = token::find_real(&self.handles, &self.token, handle, token::TOKEN_IMPERSONATE)?;
            token::check_wearable(&token)?;
            thread.impersonate(Some(token))
        };
        set().err().unwrap_or(Status::SUCCESS)
    }

    /// `NtImpersonateAnonymousToken`（文档「ImpersonateAnonymousToken」）：线程要 THREAD_IMPERSONATE
    pub(super) fn impersonate_anonymous(&self, a: &Arguments) -> Status {
        base_nt::thread::target(&self.handles, a.handle(0), THREAD_IMPERSONATE)
            .and_then(|thread| thread.impersonate(Some(Arc::new(Token::anonymous()))))
            .err()
            .unwrap_or(Status::SUCCESS)
    }

    /// 子进程的令牌：属性表里给了的照给的，没给的照这个进程现在的。句柄要 TOKEN_ASSIGN_PRIMARY、TOKEN_QUERY，不要
    /// TOKEN_DUPLICATE（文档「CreateProcessAsUserW」说要，真 Windows 不要：`CreateProcess/as_user_no_assign`、`/as_user_no_query`、
    /// `/as_user_no_duplicate`）；给冒充用的也行（`/as_user_impersonation`），子进程拿到的是主令牌。来历不对的 1314（[`Token::can_start_with`]）；
    /// `with_token` 是 CreateProcessWithTokenW 来的，换一样看（[`Token::can_hand_over`]）
    pub(super) fn token_for_child(&self, given: Option<Handle>, with_token: bool) -> Result<Arc<Token>, Status> {
        const NEEDS: u32 = token::TOKEN_QUERY | token::TOKEN_ASSIGN_PRIMARY;
        let Some(handle) = given else { return Ok(Arc::clone(&self.token)) };
        let (token, _) = token::find_real(&self.handles, &self.token, handle, NEEDS)?;
        let token = if token.is_impersonation() { token.duplicate(None, false).map(Arc::new)? } else { token };
        if with_token {
            self.token.can_hand_over(&token)?;
        } else if !self.token.can_start_with(&token) {
            return Err(Status::PRIVILEGE_NOT_HELD);
        }
        Ok(token)
    }
}
