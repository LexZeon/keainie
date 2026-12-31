// SPDX-License-Identifier: LGPL-2.1-or-later
//! 令牌：这个进程的令牌，查它（`NtQueryInformationToken`，ADR 0154），打开它（`NtOpenProcessToken`，ADR 0195），
//! 复制、收窄、改它，线程穿着别的令牌做事（冒充）。
//!
//! 后来补的这些依据文档「TOKEN_INFORMATION_CLASS」「DuplicateTokenEx」「CreateRestrictedToken」「SetTokenInformation」
//! 「AdjustTokenGroups」「PrivilegeCheck」「Impersonation Levels」和真 Windows 的回答（题目名写在旁边：`TK/…` 在 tools/nt-answers/chromium/toks.c，别的在 q_token.h、q_token2.h）。
//!
//! 令牌只是记着、答得对：收窄了的、完整性低的程序，底座不替它拦文件、登记项、别的进程（做主的是 Mac 的用户权限）。
//! 开这样的子进程时会说一声（宿主的 `create_user_process`）。

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use crate::handles::{Handle, Handles, Opened, CURRENT_PROCESS, CURRENT_THREAD};
use crate::info::Answer;
use crate::security::{Acl, Secured};
use crate::{Host, Object, Status};

/// 文档「Access Rights for Access-Token Objects」。
pub const TOKEN_QUERY: u32 = 0x8;
pub const TOKEN_QUERY_SOURCE: u32 = 0x10;
pub const TOKEN_DUPLICATE: u32 = 0x2;
pub const TOKEN_IMPERSONATE: u32 = 0x4;
pub const TOKEN_ADJUST_GROUPS: u32 = 0x40;
pub const TOKEN_ADJUST_DEFAULT: u32 = 0x80;
pub const TOKEN_ALL_ACCESS: u32 = 0xF_01FF;
/// GENERIC_READ、WRITE、EXECUTE、ALL 对到的（SM/token_80000000 这些）：读比文档「Access Rights for Access-Token Objects」的
/// TOKEN_READ 多复制和查来源，写多调会话，执行多冒充和当主令牌
pub(crate) const GENERIC: [u32; 4] = [0x2_001A, 0x2_01E0, 0x2_0005, TOKEN_ALL_ACCESS];
const MAXIMUM_ALLOWED: u32 = 0x0200_0000;
/// 改令牌的几样：特权、组、默认的、会话（同一篇文档的 TOKEN_ADJUST_*）
const CHANGE: u32 = 0x1E0;
/// 拿它当进程的令牌（同一篇文档；「CreateProcessAsUserW」要它）
pub const TOKEN_ASSIGN_PRIMARY: u32 = 0x1;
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
    /// 从程序的内存里读：读不了 C0000005，不对 C0000078
    pub fn read(memory: &impl crate::Memory, at: u64) -> Result<Sid, Status> {
        let read = |len: usize| {
            let mut bytes = vec![0; len];
            memory.read(at, &mut bytes).then_some(bytes).ok_or(Status::ACCESS_VIOLATION)
        };
        let count = usize::from(read(2)?[1]);
        Sid::parse(&read(8 + 4 * count)?).ok_or(Status::INVALID_SID)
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
    /// 是应用容器的：S-1-15-2-…（文档「Well-known SIDs」的 SECURITY_APP_PACKAGE_AUTHORITY、SECURITY_APP_PACKAGE_BASE_RID）
    fn is_package(&self) -> bool {
        self.authority == 15 && self.parts.first() == Some(&2)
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

/// 这个进程提了权没有（[`Token::become_full`]）：管理员那两组准的时候也算数
static FULL: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

impl Identity {
    /// 用户自己，或者在的组；`deny` 是问「不准」的那种，没提权时管理员那两组只管拒绝（文档「SID Attributes in an Access Token」）
    pub fn is(&self, sid: &Sid, deny: bool) -> bool {
        *sid == self.user
            || self.groups.contains(sid)
            || is_powerful(sid) && (deny || FULL.load(std::sync::atomic::Ordering::Relaxed))
    }
}

/// 底座的用户（[`Token::this_process`] 刚开始的样子）。收窄了的进程查对象的描述符时也照它：限制没有真的拦（文件头）
pub fn identity() -> &'static Identity {
    static WHO: std::sync::OnceLock<Identity> = std::sync::OnceLock::new();
    WHO.get_or_init(|| {
        let token = Token::this_process();
        let (_, group) = token.owner_and_group();
        let state = token.state().clone();
        let groups = state.groups.into_iter().filter(|(_, s)| s & (INTEGRITY | DENY_ONLY) == 0).map(|(sid, _)| sid);
        let groups = groups.collect();
        let logon = token.logon().unwrap_or_else(|| token.user.clone());
        Identity { user: token.user, group, logon, groups }
    })
}

/// 完整性等级（文档「Well-known SIDs」的 Mandatory Label）：低、中、高
pub const LOW: u32 = 0x1000;
pub const MEDIUM: u32 = 0x2000;
const HIGH: u32 = 0x3000;

/// SeImpersonatePrivilege 的号（文档「Privilege Constants」的 SE_IMPERSONATE_NAME；号是真 Windows 的 LookupPrivilegeValueW 答的）
const SE_IMPERSONATE: u64 = 29;

/// 提了权的那个、没提权的那个（文档「TOKEN_ELEVATION_TYPE」的 TokenElevationTypeFull、TokenElevationTypeLimited）。
/// 没有两个之分的账号是 1（TokenElevationTypeDefault）
const FULL_ONE: u8 = 2;
const LIMITED_ONE: u8 = 3;

/// 冒充到什么程度（文档「SECURITY_IMPERSONATION_LEVEL」）
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Anonymous,
    Identification,
    Impersonation,
    Delegation,
}

impl Level {
    /// 不认的答 C00000A5（`NtDuplicateToken/impersonation_4`）
    pub fn new(level: u32) -> Result<Level, Status> {
        [Level::Anonymous, Level::Identification, Level::Impersonation, Level::Delegation]
            .get(level as usize)
            .copied()
            .ok_or(Status::BAD_IMPERSONATION_LEVEL)
    }
}

/// 应用容器（文档「AppContainer Isolation」「SECURITY_CAPABILITIES」）：哪一个、准它做的几样、号
#[derive(Debug, Clone, PartialEq, Eq)]
struct Package {
    sid: Sid,
    capabilities: Vec<(Sid, u32)>,
    number: u32,
}

/// 一个令牌。
#[derive(Debug)]
pub struct Token {
    /// 这个令牌自己的号，每个都不一样；同一次登录的号（文档「TOKEN_STATISTICS」的 TokenId、AuthenticationId）
    id: u64,
    /// 从哪个收窄出来的（那个的 `id`），没收窄过的是 0；抄的、交给子进程的照抄（[`Token::can_start_with`]）
    narrowed_from: u64,
    session: u64,
    user: Sid,
    /// 用户自己也只拿来拒绝（收窄时把用户的 SID 也写进去了，文档「CreateRestrictedToken」的 SidsToDisable）
    user_denied: bool,
    /// 只能穿在线程上的（冒充用的）是 true。主令牌也记着等级（从冒充的复制来的，`/impersonation_to_primary` 的 level=2）
    impersonation: bool,
    level: Level,
    /// 收窄时另加的一份名单，判断时两份都要准（文档「CreateRestrictedToken」）；`only_write` 是只管写。
    /// `limited` 是有没有这份名单：只给了 WRITE_RESTRICTED、名单空着的也算有（`TK/filter_flag_8`）
    restricted: Vec<Sid>,
    limited: bool,
    only_write: bool,
    /// 收窄过没有（TokenHasRestrictions）
    narrowed: bool,
    /// 应用容器里的（[`Token::boxed`]），不是的 None
    package: Option<Package>,
    /// 有的特权和它们的状态（特权号、SE_PRIVILEGE_* 的位）
    privileges: Mutex<Vec<(u64, u32)>>,
    state: Mutex<State>,
    /// 令牌这个对象自己的描述符：谁能对它要哪些权限
    pub(crate) security: Secured,
}

/// 能改的几样（`NtSetInformationToken`、`NtAdjustGroupsToken`）
#[derive(Debug, Clone, PartialEq, Eq)]
struct State {
    /// 组和它的状态（SE_GROUP_* 的位）
    groups: Vec<(Sid, u32)>,
    owner: Sid,
    primary_group: Sid,
    /// 建对象没给安全描述时用的 DACL
    dacl: Option<Acl>,
    integrity: u32,
    ui_access: bool,
    /// 提了权的还是没提权的（[`FULL_ONE`]、[`LIMITED_ONE`]），或者不分（1）
    elevation: u8,
    /// 改一次换一个（TOKEN_STATISTICS 的 ModifiedId）
    modified: u64,
}

/// 组的状态（文档「TOKEN_GROUPS」）：不许关、默认开着、开着、能当所有者、只拿来拒绝、完整性标签、登录号
const MANDATORY: u32 = 0x1;
const GROUP_ENABLED_BY_DEFAULT: u32 = 0x2;
const GROUP_ENABLED: u32 = 0x4;
const GROUP_OWNER: u32 = 0x8;
const DENY_ONLY: u32 = 0x10;
const INTEGRITY: u32 = 0x60;
const LOGON: u32 = 0xC000_0000;
const NORMAL: u32 = MANDATORY | GROUP_ENABLED_BY_DEFAULT | GROUP_ENABLED;

/// 收窄成普通用户时（LUA_TOKEN）只拿来拒绝的组：管理员这一类（真 Windows 的 `tu_2`：S-1-5-32-544、S-1-5-114 变成 0x10）
fn is_powerful(sid: &Sid) -> bool {
    *sid == Sid::new(5, &[32, 544]) || *sid == Sid::new(5, &[114])
}
/// 收窄成普通用户时留下的特权（`tu_3`），正好也是普通用户本来有的
const LUA_PRIVILEGES: [u64; 5] = [19, 23, 25, 33, 34];

/// 放进应用容器以后留下的特权：跳过遍历检查、加大工作集（`AC/box_privileges`）
const BOXED_PRIVILEGES: [u64; 2] = [23, 33];

/// 这次登录的号：登录号的 SID、令牌的 AuthenticationId 都从它来。真 Windows 每登录一次换一个，同一次登录里每个进程都一样，
/// 程序拿它给「这次登录里只有一份」的东西起名字；底座的进程之间没有商量的地方，就固定一个
const LOGON_SESSION: u64 = 0x2_6b3a;

fn next_id() -> u64 {
    crate::uuids::next_luid(crate::info::system_time(std::time::SystemTime::now()))
}

/// 文档「TOKEN_PRIVILEGES」「LUID_AND_ATTRIBUTES」的状态位
pub const SE_PRIVILEGE_ENABLED_BY_DEFAULT: u32 = 0x1;
pub const SE_PRIVILEGE_ENABLED: u32 = 0x2;
pub const SE_PRIVILEGE_REMOVED: u32 = 0x4;
/// 文档「Privilege Constants」里的特权号从 2（SeCreateTokenPrivilege）到 36（SeDelegateSessionUserImpersonatePrivilege）
const KNOWN_PRIVILEGES: std::ops::RangeInclusive<u64> = 2..=36;

/// 没提权的（底座的令牌一开始是没提权的，ADR 0195）有的特权：文档「User Rights Assignment」里工作站上默认给 Users 的
/// 关机（19）、跳过遍历检查（23）、从扩展坞取下（25）、加大工作集（33）、改时区（34）。只有跳过遍历检查默认开着
/// （真 Windows 的 NtAdjustPrivilegesToken/disable_change_notify 答旧状态 3）
fn standard_user_privileges() -> Vec<(u64, u32)> {
    let on = SE_PRIVILEGE_ENABLED | SE_PRIVILEGE_ENABLED_BY_DEFAULT;
    vec![(19, 0), (23, on), (25, 0), (33, 0), (34, 0)]
}

/// 提了权的管理员有的特权，开着的只有 23、29、30（`TK/privileges`）
fn administrator_privileges() -> Vec<(u64, u32)> {
    const HELD: [u64; 24] =
        [5, 8, 9, 10, 11, 12, 13, 14, 15, 17, 18, 19, 20, 22, 23, 24, 25, 28, 29, 30, 33, 34, 35, 36];
    let on = SE_PRIVILEGE_ENABLED | SE_PRIVILEGE_ENABLED_BY_DEFAULT;
    HELD.map(|luid| (luid, if matches!(luid, 23 | 29 | 30) { on } else { 0 })).to_vec()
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
    /// 组照真 Windows 上一个本机账号自己登录的样子（`mine_2`、`tu_2`）；完整性是中等（文档「Mandatory Integrity Control」：
    /// 普通用户是 medium）。
    ///
    /// 这个用户是管理员，平常拿的是没提权的那个令牌：装 Windows 时建的账号就是这样（文档「How User Account Control works」：
    /// 管理员登录时做两个令牌，程序平常用普通用户的那个，管理员的组、特权都去掉了）。管理员那两组还在，只拿来拒绝（`tu_2`）。
    /// 说自己要管理员的程序（清单里的 requestedExecutionLevel、外壳的 runas）换成另一个，[`Token::linked`]
    pub fn this_process() -> Token {
        let (user, users) = (Sid::new(5, &[21, 0, 0, 0, 1000]), Sid::new(5, &[21, 0, 0, 0, 513]));
        let session = LOGON_SESSION;
        let logon = Sid::new(5, &[5, 0, session as u32]);
        let normal: [(u64, &[u32]); 11] = [
            (1, &[0]),       // 所有人
            (5, &[114]),     // 本机账号，还是管理员
            (5, &[32, 544]), // 管理员
            (5, &[32, 545]), // 用户
            (5, &[4]),       // 坐在电脑前的
            (2, &[1]),       // 控制台登录
            (5, &[11]),      // 验过身份的
            (5, &[15]),      // 这个组织
            (5, &[113]),     // 本机账号
            (2, &[0]),       // 本地
            (5, &[64, 10]),  // NTLM 验的
        ];
        let mut groups = vec![(users.clone(), NORMAL)];
        groups.extend(normal.map(|(authority, parts)| (Sid::new(authority, parts), NORMAL)));
        for (sid, state) in &mut groups {
            if is_powerful(sid) {
                *state = DENY_ONLY;
            }
        }
        groups.insert(9, (logon, LOGON | NORMAL));
        groups.push((Sid::new(16, &[MEDIUM]), INTEGRITY));
        let state = State {
            groups,
            owner: user.clone(),
            primary_group: users,
            dacl: Some(default_dacl(&user)),
            integrity: MEDIUM,
            ui_access: false,
            elevation: LIMITED_ONE,
            modified: next_id(),
        };
        Token::made(user, session, standard_user_privileges(), state)
    }

    /// 同一次登录的另一个（文档「TOKEN_LINKED_TOKEN」）：没提权的答提了权的，提了权的答没提权的，不分两个的没有（C000005F，`/linked_8`）。
    /// 提了权的照真 Windows 上管理员的样子：组 `TK/groups`、特权 `TK/privileges`、完整性是高。
    /// 没有 SeTcbPrivilege 的程序只拿得到识别级的冒充令牌（微软的文档没写，出处是 James Forshaw 讲令牌的公开演讲稿；
    /// 答题的机器关着 UAC，问不到）：查得出是不是管理员组的人（文档「CheckTokenMembership」只收冒充令牌），开不了程序。要开走 [`Token::to_run_as`]
    pub fn linked(&self) -> Result<Token, Status> {
        Ok(Token { impersonation: true, level: Level::Identification, ..self.twin()? })
    }

    /// 照管理员开一个程序用哪个令牌（文档「ShellExecuteExW」的 runas）：平常那个没提权的给提了权的，已经提了权的给自己这个。
    /// 真 Windows 在这里弹窗问用户，底座不问；别人有意关起来的（[`Token::is_plain_user`]）自己放不出来，照用户没答应办
    pub fn to_run_as(&self) -> Result<Token, Status> {
        if self.is_plain_user() {
            return self.twin();
        }
        let state = self.state();
        let open = !self.impersonation && !self.limited && !self.narrowed && self.package.is_none();
        let full = open && state.elevation == FULL_ONE && state.integrity >= HIGH;
        drop(state);
        if full {
            Ok(self.copy())
        } else {
            Err(Status::ACCESS_DENIED)
        }
    }

    fn twin(&self) -> Result<Token, Status> {
        match self.state().elevation {
            LIMITED_ONE => {
                let full = Token::this_process();
                full.raise();
                Ok(full)
            }
            FULL_ONE => Ok(Token::this_process()),
            _ => Err(Status::NO_SUCH_LOGON_SESSION),
        }
    }

    /// 没提权的变成提了权的
    fn raise(&self) {
        *self.privileges() = administrator_privileges();
        let mut state = self.state();
        for (sid, now) in &mut state.groups {
            if is_powerful(sid) {
                *now = if sid.parts.len() == 2 { NORMAL | GROUP_OWNER } else { NORMAL };
            } else if *now & INTEGRITY != 0 {
                *sid = Sid::new(16, &[HIGH]);
            }
        }
        (state.integrity, state.elevation, state.modified) = (HIGH, FULL_ONE, next_id());
    }

    /// 这个进程从没提权的变成提了权的，换了答 true。只在开门的时候、说自己要管理员的程序用（宿主的 `run_in_ntdll`）；
    /// 真 Windows 上这一步是系统的服务替它开的，程序自己换不了
    pub fn become_full(&self) -> bool {
        let can = self.is_plain_user();
        if can {
            self.raise();
            self.is_mine();
        }
        can
    }

    /// 分两个令牌的管理员，平常那个没提权的。收窄过的、应用容器里的、完整性调低了的不是：那是别人有意关起来的
    fn is_plain_user(&self) -> bool {
        let state = self.state();
        let closed = self.impersonation || self.limited || self.narrowed || self.package.is_some();
        !closed && state.integrity >= MEDIUM && state.elevation == LIMITED_ONE
    }

    /// 这个令牌是这个进程的：查对象的描述符时照它（[`Identity::is`]）
    pub fn is_mine(&self) {
        FULL.store(self.state().elevation == FULL_ONE, std::sync::atomic::Ordering::Relaxed);
    }
    fn made(user: Sid, session: u64, privileges: Vec<(u64, u32)>, state: State) -> Token {
        Token {
            id: next_id(),
            narrowed_from: 0,
            session,
            user,
            user_denied: false,
            impersonation: false,
            level: Level::Anonymous,
            restricted: Vec::new(),
            limited: false,
            only_write: false,
            narrowed: false,
            package: None,
            privileges: Mutex::new(privileges),
            state: Mutex::new(state),
            security: Secured::default(),
        }
    }
    /// 匿名的（文档「ImpersonateAnonymousToken」）：S-1-5-7，只在「所有人」里，等级是冒充（`NtImpersonateAnonymousToken/this`）
    pub fn anonymous() -> Token {
        let user = Sid::new(5, &[7]);
        let state = State {
            groups: vec![(Sid::new(1, &[0]), NORMAL), (Sid::new(16, &[0]), INTEGRITY)],
            owner: user.clone(),
            primary_group: user.clone(),
            dacl: Some(default_dacl(&user)),
            integrity: 0,
            ui_access: false,
            elevation: 1,
            modified: next_id(),
        };
        let traverse = vec![(23, SE_PRIVILEGE_ENABLED | SE_PRIVILEGE_ENABLED_BY_DEFAULT)];
        Token { impersonation: true, level: Level::Impersonation, ..Token::made(user, next_id(), traverse, state) }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
    fn privileges(&self) -> MutexGuard<'_, Vec<(u64, u32)>> {
        self.privileges.lock().unwrap_or_else(PoisonError::into_inner)
    }
    /// 现在的样子另做一份：号是新的，别的照抄
    fn copy(&self) -> Token {
        // 一把放了再拿另一把：写在一个结构体里的话两把会一起拿着，和先 `state` 后 `privileges` 的（查、交给子进程）互相等死
        let privileges = self.privileges().clone();
        let state = self.state().clone();
        Token {
            id: next_id(),
            narrowed_from: self.narrowed_from,
            session: self.session,
            user: self.user.clone(),
            user_denied: self.user_denied,
            impersonation: self.impersonation,
            level: self.level,
            restricted: self.restricted.clone(),
            limited: self.limited,
            only_write: self.only_write,
            narrowed: self.narrowed,
            package: self.package.clone(),
            privileges: Mutex::new(privileges),
            state: Mutex::new(state),
            security: Secured::default(),
        }
    }

    /// 比底座自己的用户少了什么没有：收窄过、完整性低于中等（应用容器里的都是低）。底座不替它拦（文件头），开这样的进程时要说一声
    pub fn is_limited(&self) -> bool {
        self.narrowed || self.state().integrity < MEDIUM
    }

    /// 主令牌是这个的进程，准不准拿 `other` 开子进程（文档「CreateProcessAsUserW」：是自己那个收窄出来的就不要 SeAssignPrimaryTokenPrivilege，
    /// 底座的令牌都没有这样特权）。真 Windows 还准同一次登录里和自己从同一个收窄出来的、都没收窄过的；都不能比自己的完整性高，
    /// 收窄两回的、匿名的不准（tools/nt-answers/chromium/lineage.c）。不然关进沙箱的程序拿到父进程的令牌，就开得了没关着的
    pub fn can_start_with(&self, other: &Token) -> bool {
        let sibling = (other.session, other.narrowed_from) == (self.session, self.narrowed_from);
        (sibling || other.narrowed_from == self.id) && other.integrity() <= self.integrity()
    }

    /// 主令牌是这个的进程，准不准用 CreateProcessWithTokenW 拿 `other` 开子进程：替它开的是系统的服务，看它有没有
    /// SeImpersonatePrivilege（文档「CreateProcessWithTokenW」），不看来历，收窄两回的也行。真 Windows 上完整性低于中等的连服务都叫不动（5），
    /// 低于高的不算有这样特权，匿名的 5（tools/nt-answers/chromium/lineage.c 后一半）。比自己完整性高的没问过，不准
    pub fn can_hand_over(&self, other: &Token) -> Result<(), Status> {
        if self.integrity() < MEDIUM {
            return Err(Status::ACCESS_DENIED);
        }
        if self.integrity() < HIGH || !self.enabled(SE_IMPERSONATE) || other.integrity() > self.integrity() {
            return Err(Status::PRIVILEGE_NOT_HELD);
        }
        if other.user == Sid::new(5, &[7]) {
            Err(Status::ACCESS_DENIED)
        } else {
            Ok(())
        }
    }

    /// 交给别的底座进程时的样子（子进程的令牌、它主线程先冒充着的）。那边做出来的是另一个令牌，号是新的
    /// （真 Windows 上子进程的也是照给的另做一个，`TK/child_low_same`）
    pub fn encode(&self) -> Vec<u8> {
        let state = self.state();
        let flags = [self.user_denied, self.impersonation, self.limited, self.only_write, self.narrowed];
        let flags = flags.iter().enumerate().fold(0u8, |all, (i, &on)| all | u8::from(on) << i);
        let mut out = vec![flags, self.level as u8, state.ui_access.into(), state.elevation];
        out.extend(self.session.to_le_bytes());
        out.extend(self.narrowed_from.to_le_bytes());
        out.extend(state.integrity.to_le_bytes());
        let mut piece = |bytes: &[u8]| {
            out.extend((bytes.len() as u32).to_le_bytes());
            out.extend(bytes);
        };
        for sid in [&self.user, &state.owner, &state.primary_group] {
            piece(&sid.bytes());
        }
        piece(&state.dacl.as_ref().map_or_else(Vec::new, Acl::bytes));
        piece(&self.restricted.iter().flat_map(Sid::bytes).collect::<Vec<_>>());
        piece(
            &state.groups.iter().flat_map(|(sid, s)| [&s.to_le_bytes()[..], &sid.bytes()].concat()).collect::<Vec<_>>(),
        );
        let held = self.privileges();
        piece(
            &held.iter().flat_map(|(luid, s)| [&luid.to_le_bytes()[..], &s.to_le_bytes()].concat()).collect::<Vec<_>>(),
        );
        let package = self.package.as_ref().map_or_else(Vec::new, |package| {
            let each = package.capabilities.iter().flat_map(|(sid, s)| [&s.to_le_bytes()[..], &sid.bytes()].concat());
            [&package.number.to_le_bytes()[..], &package.sid.bytes()].concat().into_iter().chain(each).collect()
        });
        piece(&package);
        out
    }

    /// 别的底座进程交过来的；不对的是 None
    pub fn decode(bytes: &[u8]) -> Option<Token> {
        let (&[flags, level, ui, elevation], rest) = bytes.split_first_chunk::<4>()?;
        let (session, rest) = rest.split_first_chunk::<8>()?;
        let (narrowed_from, rest) = rest.split_first_chunk::<8>()?;
        let (integrity, mut rest) = rest.split_first_chunk::<4>()?;
        let mut piece = || {
            let (length, after) = rest.split_first_chunk::<4>()?;
            let (piece, after) = after.split_at_checked(u32::from_le_bytes(*length) as usize)?;
            rest = after;
            Some(piece)
        };
        let (user, owner, primary_group) = (Sid::parse(piece()?)?, Sid::parse(piece()?)?, Sid::parse(piece()?)?);
        let dacl = match piece()? {
            [] => None,
            bytes => Some(Acl::parse(bytes).ok()?),
        };
        let (mut left, mut restricted) = (piece()?, Vec::new());
        while !left.is_empty() {
            let sid = Sid::parse(left)?;
            left = &left[sid.size()..];
            restricted.push(sid);
        }
        // 一项是状态、SID，挨着放
        let list = |mut left: &[u8]| {
            let mut all = Vec::new();
            while !left.is_empty() {
                let (state, after) = left.split_first_chunk::<4>()?;
                let sid = Sid::parse(after)?;
                left = &after[sid.size()..];
                all.push((sid, u32::from_le_bytes(*state)));
            }
            Some(all)
        };
        let groups = list(piece()?)?;
        let (held, over) = piece()?.as_chunks::<12>();
        let privileges = held.iter().map(|entry| {
            let (luid, state) = entry.split_first_chunk::<8>()?;
            Some((u64::from_le_bytes(*luid), u32::from_le_bytes(state.try_into().ok()?)))
        });
        let privileges = privileges.collect::<Option<Vec<_>>>()?;
        let package = match piece()? {
            [] => None,
            bytes => {
                let (number, after) = bytes.split_first_chunk::<4>()?;
                let sid = Sid::parse(after)?;
                let capabilities = list(&after[sid.size()..])?;
                Some(Package { sid, capabilities, number: u32::from_le_bytes(*number) })
            }
        };
        if !rest.is_empty() || !over.is_empty() {
            return None;
        }
        let on = |i: u8| flags & 1 << i != 0;
        let integrity = u32::from_le_bytes(*integrity);
        let modified = next_id();
        let state = State { groups, owner, primary_group, dacl, integrity, ui_access: ui != 0, elevation, modified };
        Some(Token {
            narrowed_from: u64::from_le_bytes(*narrowed_from),
            user_denied: on(0),
            impersonation: on(1),
            level: Level::new(level.into()).ok()?,
            restricted,
            limited: on(2),
            only_write: on(3),
            narrowed: on(4),
            package,
            ..Token::made(user, u64::from_le_bytes(*session), privileges, state)
        })
    }

    /// `NtDuplicateToken`：`level` 是 None 做主令牌，不然做能冒充到这个程度的。冒充的令牌不能越复制越厉害
    /// （`/raise_0_to_1` 这几道 C00000A5）；做主令牌至少要「冒充」这一级（`/identify_to_primary`）。
    /// `effective` 时关着的组、特权不带过去（文档「SECURITY_QUALITY_OF_SERVICE」的 EffectiveOnly）
    pub fn duplicate(&self, level: Option<Level>, effective: bool) -> Result<Token, Status> {
        let allowed = match level {
            _ if !self.impersonation => true,
            None => self.level >= Level::Impersonation,
            Some(level) => level <= self.level,
        };
        if !allowed {
            return Err(Status::BAD_IMPERSONATION_LEVEL);
        }
        let mut new = self.copy();
        new.impersonation = level.is_some();
        new.level = level.unwrap_or(self.level);
        if effective {
            new.privileges().retain(|(_, state)| state & SE_PRIVILEGE_ENABLED != 0);
            new.state().groups.retain(|(_, state)| state & (GROUP_ENABLED | DENY_ONLY | INTEGRITY) != 0);
        }
        Ok(new)
    }

    /// `NtFilterToken`（文档「CreateRestrictedToken」）：`flags` 1 是只留 SeChangeNotifyPrivilege，2 是 SANDBOX_INERT（只有系统账号收窄时才算，别人的不管，`TK/filter_flag_2`），
    /// 4 是收窄成普通用户，8 是另加的名单只管写；不认的位不管（`/bad_flags`）。`remove` 是去掉的特权，`deny` 是改成只拿来拒绝的组，
    /// `restrict` 是另加的名单
    pub fn filter(&self, flags: u32, remove: &[u64], deny: &[Sid], restrict: &[Sid]) -> Result<Token, Status> {
        let mut new = self.copy();
        {
            let mut privileges = new.privileges();
            privileges.retain(|(luid, _)| {
                (flags & 1 == 0 || *luid == 23)
                    && (flags & 4 == 0 || LUA_PRIVILEGES.contains(luid))
                    && !remove.contains(luid)
            });
            for (sid, state) in &mut new.state().groups {
                if deny.contains(sid) || flags & 4 != 0 && is_powerful(sid) {
                    *state = *state & !(NORMAL | GROUP_OWNER) | DENY_ONLY;
                }
            }
        }
        new.narrowed_from = self.id;
        new.user_denied |= deny.contains(&self.user);
        // 原来就有名单的，两份都要在里面
        if !restrict.is_empty() {
            let old = std::mem::take(&mut new.restricted);
            new.restricted = restrict.iter().filter(|sid| !self.limited || old.contains(sid)).cloned().collect();
        }
        new.only_write = if self.limited { self.only_write && flags & 8 != 0 } else { flags & 8 != 0 };
        new.limited |= flags & 8 != 0 || !restrict.is_empty();
        // 收窄出来的 ModifiedId 换新的，照抄出来的不换（`TK/filter_ids`、`TK/dup_ids`）
        new.state().modified = next_id();
        // 提了权的收窄成普通用户，就是没提权的那一个的样子
        if flags & 4 != 0 && new.state().elevation == FULL_ONE {
            new.state().elevation = LIMITED_ONE;
        }
        new.narrowed |= flags & 0xD != 0 || !remove.is_empty() || !deny.is_empty() || !restrict.is_empty();
        Ok(new)
    }

    /// `NtCreateLowBoxToken`（文档「SECURITY_CAPABILITIES」「Launch an AppContainer」）：放进应用容器 `sid` 里的，准它做 `capabilities` 这几样。
    /// 用户、组照旧；特权只留 23、33 两个，完整性是低（`AC/box_*`）。已经在里面的再放一次也行，换成新的那个（`AC/token_twice`）；
    /// 拿冒充用的来造，造出来的也是主令牌（`AC/worn_type`）；`sid` 不是应用容器的（S-1-15-2-…）C000000D（`AC/lowbox_user_sid`）
    pub fn boxed(&self, sid: Sid, capabilities: Vec<(Sid, u32)>) -> Result<Token, Status> {
        static LAST: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(1);
        if !sid.is_package() {
            return Err(Status::INVALID_PARAMETER);
        }
        let mut new = self.copy();
        (new.impersonation, new.level) = (false, Level::Anonymous);
        new.privileges().retain(|(luid, _)| BOXED_PRIVILEGES.contains(luid));
        if new.integrity() > LOW {
            new.set_integrity(LOW)?;
        }
        {
            let mut state = new.state();
            state.modified = next_id();
            // 默认的 DACL 最后多一条：容器全部都行（`AC/box_dacl`）
            if let Some(dacl) = &mut state.dacl {
                dacl.allow(GENERIC_ALL, &sid);
            }
        }
        let number = LAST.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        new.package = Some(Package { sid, capabilities, number });
        Ok(new)
    }

    /// `NtAdjustGroupsToken`（文档「AdjustTokenGroups」）：不许关的关不掉（C000005D，一个都不改，`/mandatory_off`）；
    /// 不在里面的算没做全（`/not_held`）；`reset` 是全都回到默认的样子。答改之前的（只有真变了的）、是不是都做了
    pub fn adjust_groups(&self, reset: bool, change: &[(Sid, u32)]) -> Result<(Vec<(Sid, u32)>, bool), Status> {
        let mut state = self.state();
        let mut after = state.groups.clone();
        let (mut previous, mut all) = (Vec::new(), true);
        for (sid, now) in &mut after {
            let want = match change.iter().find(|(other, _)| other == sid) {
                _ if reset => *now & GROUP_ENABLED_BY_DEFAULT != 0,
                Some((_, want)) => want & GROUP_ENABLED != 0,
                None => continue,
            };
            if want == (*now & GROUP_ENABLED != 0) || *now & (DENY_ONLY | INTEGRITY) != 0 {
                continue;
            }
            if !want && *now & MANDATORY != 0 {
                return Err(Status::CANT_DISABLE_MANDATORY);
            }
            previous.push((sid.clone(), *now));
            *now ^= GROUP_ENABLED;
        }
        for (sid, _) in change.iter().filter(|_| !reset) {
            all &= after.iter().any(|(other, _)| other == sid);
        }
        if !previous.is_empty() {
            state.groups = after;
            state.modified = next_id();
        }
        Ok((previous, all))
    }

    /// `NtCompareTokens`：判断准不准时用到的都一样（文档「CreateRestrictedToken」收窄过的和原来的不一样，`/filtered`；复制的一样，`/duplicate`）
    pub fn same_rights(&self, other: &Token) -> bool {
        let of = |token: &Token| {
            let (groups, integrity) = {
                let state = token.state();
                (state.groups.clone(), state.integrity)
            };
            (
                (token.user.clone(), token.user_denied),
                groups,
                integrity,
                token.restricted.clone(),
                token.only_write,
                token.privileges().clone(),
                token.package.as_ref().map(|package| (package.sid.clone(), package.capabilities.clone())),
            )
        };
        of(self) == of(other)
    }

    /// 说的是不是它：是这个用户、或者开着的组。`deny` 是问「不准」的那种，只拿来拒绝的组也算
    pub fn is(&self, sid: &Sid, deny: bool) -> bool {
        if self.user == *sid {
            return deny || !self.user_denied;
        }
        self.state().groups.iter().any(|(group, state)| {
            group == sid && (state & GROUP_ENABLED != 0 || deny && state & DENY_ONLY != 0) && state & INTEGRITY == 0
        })
    }
    /// 用户自己那一格的状态：平常是 0
    fn user_state(&self) -> u32 {
        if self.user_denied {
            DENY_ONLY
        } else {
            0
        }
    }
    /// 收窄时另加的名单、是不是只管写；没有的 None
    pub fn restricted(&self) -> Option<(&[Sid], bool)> {
        self.limited.then_some((self.restricted.as_slice(), self.only_write))
    }
    pub fn integrity(&self) -> u32 {
        self.state().integrity
    }
    /// 能不能当对象的所有者：自己、标着能当的组（`NtSetInformationToken/owner_me`、`/owner_world`）
    pub fn can_own(&self, sid: &Sid) -> bool {
        self.user == *sid || self.state().groups.iter().any(|(group, state)| group == sid && state & GROUP_OWNER != 0)
    }
    pub fn is_impersonation(&self) -> bool {
        self.impersonation
    }
    pub fn level(&self) -> Level {
        self.level
    }
    /// 令牌号、登录号、改过几回（TOKEN_STATISTICS 里那三样）
    pub fn numbers(&self) -> [u64; 3] {
        [self.id, self.session, self.state().modified]
    }
    pub fn owner_and_group(&self) -> (Sid, Sid) {
        let state = self.state();
        (state.owner.clone(), state.primary_group.clone())
    }
    /// 登录号（组里标着 SE_GROUP_LOGON_ID 的）
    fn logon(&self) -> Option<Sid> {
        self.state().groups.iter().find(|(_, state)| state & LOGON == LOGON).map(|(sid, _)| sid.clone())
    }

    /// `NtSetInformationToken` 的几样。完整性只能往下（`/integrity_back_up` 答 C0000061）
    pub fn set_integrity(&self, level: u32) -> Result<(), Status> {
        let mut state = self.state();
        if level > state.integrity {
            return Err(Status::PRIVILEGE_NOT_HELD);
        }
        state.integrity = level;
        let label = (Sid::new(16, &[level]), INTEGRITY);
        match state.groups.iter_mut().find(|(_, state)| state & INTEGRITY != 0) {
            Some(group) => *group = label,
            None => state.groups.push(label),
        }
        state.modified = next_id();
        Ok(())
    }
    pub fn set_owner(&self, sid: Sid) -> Result<(), Status> {
        if !self.can_own(&sid) {
            return Err(Status::INVALID_OWNER);
        }
        self.state().owner = sid;
        Ok(())
    }
    /// 要是这个用户或者在组里（`/group_world`、`/group_not_held`）
    pub fn set_primary_group(&self, sid: Sid) -> Result<(), Status> {
        let mut state = self.state();
        if self.user != sid && !state.groups.iter().any(|(group, _)| *group == sid) {
            return Err(Status::INVALID_PRIMARY_GROUP);
        }
        state.primary_group = sid;
        Ok(())
    }
    pub fn set_dacl(&self, dacl: Option<Acl>) {
        self.state().dacl = dacl;
    }
    pub fn set_ui_access(&self, on: bool) {
        self.state().ui_access = on;
    }

    /// `NtPrivilegeCheck`（文档「PrivilegeCheck」）：给的几个里有的、开着的记上，`all` 是全都要、不然有一个就行（一个都没给时：
    /// 全都要算有、有一个就行算没有，`/none`、`/none_all`）
    pub fn has(&self, wanted: &[u64], all: bool) -> (Vec<bool>, bool) {
        let held: Vec<bool> = wanted.iter().map(|luid| self.enabled(*luid)).collect();
        let ok = if all { held.iter().all(|h| *h) } else { held.iter().any(|h| *h) };
        (held, ok)
    }
    /// 开、关特权（`NtAdjustPrivilegesToken`，文档「AdjustTokenPrivileges」）。`change` 是 (特权号, 要的状态位)；
    /// `apply` 是 false 时只算不改（放旧状态的地方不够时什么都不改，/old_state_too_small）。
    /// 只看 SE_PRIVILEGE_ENABLED 那一位；状态没变的不记进旧状态（/disable_again）；令牌里没有的、文档里有的特权
    /// 算没给（STATUS_NOT_ALL_ASSIGNED，/not_held），文档里没有的号不管（真 Windows 答成功，/no_such_privilege）。
    /// `disable_all` 关掉开着的全部，不看 `change`
    pub fn adjust(&self, disable_all: bool, change: &[(u64, u32)], apply: bool) -> Adjusted {
        let mut privileges = self.privileges();
        let mut after = privileges.clone();
        let mut previous = Vec::new();
        let mut all_assigned = true;
        let set = |after: &mut Vec<(u64, u32)>, luid: u64, enable: bool, previous: &mut Vec<(u64, u32)>| -> bool {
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
                set(&mut after, luid, false, &mut previous);
            }
        } else {
            // 从令牌里拿掉，再也开不回来（文档「AdjustTokenPrivileges」的 SE_PRIVILEGE_REMOVED，`TK/remove_privilege`）。
            // 拿掉的不记进旧状态（`TS/removed_before`）
            for &(luid, attributes) in change {
                if attributes & SE_PRIVILEGE_REMOVED != 0 {
                    match after.iter().position(|(held, _)| *held == luid) {
                        Some(at) => drop(after.remove(at)),
                        None => all_assigned &= !KNOWN_PRIVILEGES.contains(&luid),
                    }
                    continue;
                }
                if !set(&mut after, luid, attributes & SE_PRIVILEGE_ENABLED != 0, &mut previous)
                    && KNOWN_PRIVILEGES.contains(&luid)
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
        self.privileges().iter().any(|&(l, a)| l == luid && a & SE_PRIVILEGE_ENABLED != 0)
    }
    pub fn user(&self) -> &Sid {
        &self.user
    }
}

const GENERIC_ALL: u32 = 0x1000_0000;

/// 建对象没给安全描述时用的：这个用户、管理员、SYSTEM 全部都行（`mine_6`、`TK/dacl`）
pub(crate) fn default_dacl(user: &Sid) -> Acl {
    let (admins, system) = (Sid::new(5, &[32, 544]), Sid::new(5, &[18]));
    Acl::allowing(&[(GENERIC_ALL, user), (GENERIC_ALL, &admins), (GENERIC_ALL, &system)])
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
/// （/zero_access，和打开链接一样，NtOpenSymbolicLinkObject/zero_access）。
/// 别的进程的：问那边要一份照抄的（[`crate::process::Process::token`]），开出来就收窄了的子进程答得出它的样子
/// （`TK/child_low_from_here`）。要改它的答没做：改了那边看不见。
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
            Opened { object: Object::Process(p), .. } => {
                return match token_access(access) {
                    0 => Err(Status::ACCESS_DENIED),
                    granted if access & MAXIMUM_ALLOWED == 0 && granted & CHANGE != 0 => Err(Status::NOT_IMPLEMENTED),
                    granted => Ok((Object::Token(Arc::new(p.token()?)), granted & !CHANGE)),
                };
            }
            _ => return Err(Status::OBJECT_TYPE_MISMATCH),
        },
    }
    match token_access(access) {
        0 => Err(Status::ACCESS_DENIED),
        granted => Ok((Object::Token(Arc::clone(this)), granted)),
    }
}

/// `NtQueryInformationToken` 查到的（tools/nt-answers/q_token.h、q_token2.h）。`this` 是这个进程的令牌，`buffer` 是答案放在哪
/// （答案里有指向它里面的指针）。先看查什么，再看句柄和权限，长度最后由放答案的人看：
/// 句柄关了又给了不认识的类别是 C0000003（/closed_bad_class），句柄关了长度又太短是 C0000008（/closed_short）。
pub fn query<H: Host>(
    handles: &Handles<Object<H>>,
    this: &Arc<Token>,
    token: Handle,
    class: u32,
    buffer: u64,
) -> Result<Answer, Status> {
    let needs = match class {
        // 令牌从哪来要另一种权限（/source_needs_right）
        7 => TOKEN_QUERY_SOURCE,
        // 0、改得了查不了的（会话引用、信任等级……，/mine_14、/mine_35 这些），和根本没有的
        0 | 14 | 35 | 36 | 38 | 45 | 46 | 49.. => return Err(Status::INVALID_INFO_CLASS),
        // TokenAccessInformation（带 SID 的散列表，给 AuthzAccessCheck 用）、TokenSecurityAttributes：没公开写里头怎么摆
        22 | 39 => return Err(Status::NOT_IMPLEMENTED),
        _ => TOKEN_QUERY,
    };
    let token = find(handles, this, token, needs)?;
    if class == TOKEN_USER {
        return Ok(token_user(token.user(), token.user_state(), buffer));
    }
    // chromium/toksec.c 的 bytes_30_8：没有应用容器时 TokenCapabilities 要八字节，
    // 只写 TOKEN_GROUPS 的 GroupCount，第二个 ULONG 是对齐空隙，保留原值。
    if class == 30 && token.package.is_none() {
        return Ok(Answer { size: 8, fields: vec![(0, 0, 4)], need_when_wrong: true });
    }
    // TOKEN_BNO_ISOLATION_INFORMATION：一个指针、一个字节，后面空着的不写（/mine_44）
    if class == 44 {
        return Ok(Answer { size: 0x10, fields: vec![(0, 0, 8), (8, 0, 1)], need_when_wrong: true });
    }
    token.information(class, buffer).map(|bytes| Answer::bytes(&bytes))
}

/// 长度要一个字节不差的两类：连着的令牌、是不是提了权（`/mine_19`、`/mine_20` 长了也答 C0000004）
pub fn is_exact(class: u32) -> bool {
    matches!(class, 19 | 20)
}

/// 指着一串 SID 的表：头 `head` 之后一项 16 个字节（指针、状态），再后面 SID 挨着放。`at` 是这张表开头的地址
fn sid_table(sids: &[(Sid, u32)], at: u64) -> Vec<u8> {
    let mut place = at + 16 * sids.len() as u64;
    let (mut table, mut bodies) = (Vec::new(), Vec::new());
    for (sid, state) in sids {
        table.extend_from_slice(&place.to_le_bytes());
        table.extend_from_slice(&u64::from(*state).to_le_bytes());
        place += sid.size() as u64;
        bodies.extend_from_slice(&sid.bytes());
    }
    table.extend_from_slice(&bodies);
    table
}

/// TOKEN_GROUPS（文档「TOKEN_GROUPS」）放在 `at` 时的样子；一条都没有时只有开头的 8 个字节（`NtAdjustGroupsToken/keep_on`）
pub fn group_list(groups: &[(Sid, u32)], at: u64) -> Vec<u8> {
    let mut out = (groups.len() as u64).to_le_bytes().to_vec();
    out.extend(sid_table(groups, at.wrapping_add(8)));
    out
}

impl Token {
    /// 各类信息怎么摆（文档「TOKEN_INFORMATION_CLASS」和各个 TOKEN_* 结构，64 位；多大是真 Windows 的 `mine_*`、`tu_*`）
    fn information(&self, class: u32, buffer: u64) -> Result<Vec<u8>, Status> {
        let word = |v: u32| Ok(v.to_le_bytes().to_vec());
        // 开头是条数（占 8 个字节），后面是表
        let groups = |sids: &[(Sid, u32)]| {
            let mut out = (sids.len() as u64).to_le_bytes().to_vec();
            out.extend(sid_table(sids, buffer.wrapping_add(8)));
            Ok(out)
        };
        // 开头是指针，后面紧跟着指的东西；没有的是空指针
        let pointed = |bytes: Option<&[u8]>| {
            let mut out = bytes.map_or(0, |_| buffer.wrapping_add(8)).to_le_bytes().to_vec();
            out.extend_from_slice(bytes.unwrap_or_default());
            Ok(out)
        };
        let privileges = || {
            let held = self.privileges();
            let each = |(luid, state): &(u64, u32)| [&luid.to_le_bytes()[..], &state.to_le_bytes()[..]].concat();
            (held.len() as u32, held.iter().flat_map(each).collect::<Vec<u8>>())
        };
        let state = self.state();
        let limited: Vec<_> = self.restricted.iter().map(|sid| (sid.clone(), NORMAL)).collect();
        match class {
            2 => groups(&state.groups),
            3 => {
                let (count, entries) = privileges();
                Ok([&count.to_le_bytes()[..], &entries].concat())
            }
            4 => pointed(Some(&state.owner.bytes())),
            5 => pointed(Some(&state.primary_group.bytes())),
            6 => pointed(state.dacl.as_ref().map(Acl::bytes).as_deref()),
            // TOKEN_SOURCE：8 个字的名字、号。登录服务给的是 User32（`mine_7`）
            7 => Ok([&b"User32 \0"[..], &self.session.to_le_bytes()].concat()),
            8 => word(1 + u32::from(self.impersonation)),
            // 主令牌没有这一类（`mine_9`）
            9 if !self.impersonation => Err(Status::INVALID_INFO_CLASS),
            9 => word(self.level as u32),
            10 => {
                let mut out = Vec::with_capacity(0x38);
                for value in [self.id, self.session, i64::MAX as u64] {
                    out.extend_from_slice(&value.to_le_bytes());
                }
                // 占了多少、还剩多少没有意义，照真的写
                let kind = 1 + u32::from(self.impersonation);
                let counts = [state.groups.len() as u32, privileges().0];
                for value in [kind, self.level as u32, 0x1000, 0xf8c, counts[0], counts[1]] {
                    out.extend_from_slice(&value.to_le_bytes());
                }
                out.extend_from_slice(&state.modified.to_le_bytes());
                Ok(out)
            }
            11 => groups(&limited),
            12 => word(crate::names::SESSION),
            // TOKEN_GROUPS_AND_PRIVILEGES：三段都是「几个、多长、在哪」，头一段的头一个是用户
            13 => {
                const HEAD: u64 = 0x38;
                let mut all = vec![(self.user.clone(), self.user_state())];
                all.extend(state.groups.iter().cloned());
                let sids = sid_table(&all, buffer.wrapping_add(HEAD));
                let at = buffer.wrapping_add(HEAD + sids.len() as u64);
                let more = if limited.is_empty() { Vec::new() } else { sid_table(&limited, at) };
                let (count, held) = privileges();
                let mut out = Vec::new();
                let mut part = |count: u32, length: usize, at: u64| {
                    out.extend_from_slice(&count.to_le_bytes());
                    out.extend_from_slice(&(length as u32).to_le_bytes());
                    out.extend_from_slice(&at.to_le_bytes());
                };
                part(all.len() as u32, sids.len(), buffer.wrapping_add(HEAD));
                part(limited.len() as u32, more.len(), if more.is_empty() { 0 } else { at });
                part(count, held.len(), at + more.len() as u64);
                out.extend_from_slice(&self.session.to_le_bytes());
                Ok([out, sids, more, held].concat())
            }
            15 => word(0),
            // 审计策略要 SeSecurityPrivilege（`mine_16`）
            16 => Err(Status::PRIVILEGE_NOT_HELD),
            // 这次登录是 SYSTEM 替办的（`mine_17`：0x3e7）
            17 => Ok(0x3e7u64.to_le_bytes().to_vec()),
            18 => word(state.elevation.into()),
            // 有没有另一个；有的话宿主放进句柄表，写句柄（[`Token::linked`]）
            19 if state.elevation == 1 => Err(Status::NO_SUCH_LOGON_SESSION),
            19 => Ok(vec![0; 8]),
            20 => word((state.elevation == FULL_ONE).into()),
            21 => Ok(vec![self.narrowed.into()]),
            // 文件、登记项的虚拟化没准许（23），设了也还是关着（24，`TK/set_virtualization_on`）
            23 | 24 | 29 | 32 | 40 | 42 | 47 | 48 => word(match class {
                // 在不在应用容器里，里面的号不是 0（`AC/box_29`、`AC/box_32`）
                29 => self.package.is_some().into(),
                32 => self.package.as_ref().map_or(0, |package| package.number),
                40 => self.limited.into(),
                // 没公开写是什么；冒充用的答 1（`TK/impersonation_47`）
                47 => self.impersonation.into(),
                _ => 0,
            }),
            25 => {
                let label = (Sid::new(16, &[state.integrity]), INTEGRITY);
                Ok(sid_table(&[label], buffer))
            }
            26 => word(state.ui_access.into()),
            // 不准写比自己高的、新进程照两个里低的（`mine_27`）
            27 => word(3),
            28 => groups(&state.groups.iter().filter(|(_, s)| s & LOGON == LOGON).cloned().collect::<Vec<_>>()),
            // 应用容器准它做的几样、容器的 SID（文档「TOKEN_APPCONTAINER_INFORMATION」）：不在里面的都没有
            30 => groups(self.package.as_ref().map_or(&[], |package| &package.capabilities)),
            31 => pointed(self.package.as_ref().map(|package| package.sid.bytes()).as_deref()),
            // 信任等级：没有
            41 => Ok(vec![0; 8]),
            // 声明：版本 1、0 条
            33 | 34 | 43 => Ok([&1u64.to_le_bytes()[..], &[0; 8]].concat()),
            37 => Ok(vec![0; 0x18]),
            _ => Err(Status::INVALID_INFO_CLASS),
        }
    }
}

/// 句柄指着的令牌，要有 `needs` 的权限（查要 TOKEN_QUERY，/no_query_access；改特权要 TOKEN_ADJUST_PRIVILEGES，
/// NtAdjustPrivilegesToken/no_adjust_access）。伪句柄：这个进程的令牌、这条线程实际用的（没冒充别人时就是进程的）
/// （/current_process_token、/current_effective_token）；这条线程自己的没冒充别人时没有（/current_thread_token）；
/// 进程的伪句柄当令牌 C0000024（/current_process，NtAdjustPrivilegesToken/process_handle），线程的照同一个道理。
/// 冒充着的时候，后两个伪句柄都是冒充的那个（`/thread_pseudo`、`/effective_pseudo`）
pub fn find<H: Host>(
    handles: &Handles<Object<H>>,
    this: &Arc<Token>,
    token: Handle,
    needs: u32,
) -> Result<Arc<Token>, Status> {
    Ok(match token {
        CURRENT_PROCESS_TOKEN => Arc::clone(this),
        CURRENT_THREAD_EFFECTIVE_TOKEN => worn().unwrap_or_else(|| Arc::clone(this)),
        CURRENT_THREAD_TOKEN => worn().ok_or(Status::NO_TOKEN)?,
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

/// 这条线程现在冒充的
fn worn() -> Option<Arc<Token>> {
    crate::thread::Thread::current().and_then(|thread| thread.impersonating())
}

/// 句柄指着的令牌和句柄的权限，伪句柄不行（`NtDuplicateToken/pseudo` 答 C0000008）；别的同 [`find`]
pub fn find_real<H: Host>(
    handles: &Handles<Object<H>>,
    this: &Arc<Token>,
    token: Handle,
    needs: u32,
) -> Result<(Arc<Token>, u32), Status> {
    if (CURRENT_THREAD_EFFECTIVE_TOKEN..=CURRENT_PROCESS_TOKEN).contains(&token) {
        return Err(Status::INVALID_HANDLE);
    }
    let found = find(handles, this, token, needs)?;
    Ok((found, handles.get(token)?.access))
}

/// 线程冒充 `token`（设线程第 5 类）：只能是冒充用的令牌（C00000A8，`NtSetInformationThread/impersonate_primary`）
pub fn check_wearable(token: &Token) -> Result<(), Status> {
    if token.impersonation {
        Ok(())
    } else {
        Err(Status::BAD_TOKEN_TYPE)
    }
}

/// `NtOpenThreadToken`：线程没冒充谁答 C000007C，哪怕什么权限都没要（`/none_no_access`）；冒充的是「匿名」这一级打不开
/// （C00000A6，`NtSetInformationThread/impersonate_0`）；不是以进程自己的身份打开（`as_self` 是 false）、而打开的线程只冒充到
/// 「只识别」：C00000A5（`/impersonate_1`）；什么权限都不要 C0000022（`/zero_access`）
pub fn open_worn(thread: &crate::thread::Thread, access: u32, as_self: bool) -> Result<(Arc<Token>, u32), Status> {
    let token = thread.impersonating().ok_or(Status::NO_TOKEN)?;
    if token.level == Level::Anonymous {
        return Err(Status::CANT_OPEN_ANONYMOUS);
    }
    if !as_self && worn().is_some_and(|mine| mine.level < Level::Impersonation) {
        return Err(Status::BAD_IMPERSONATION_LEVEL);
    }
    match token_access(access) {
        0 => Err(Status::ACCESS_DENIED),
        granted => Ok((token, granted)),
    }
}

/// TokenUser 的摆法（/user_layout，64 位）：开头是 TOKEN_USER，指向 SID 的指针、属性 0；SID 跟在 0x10，正好装下。
/// 0xC～0x10 写不写没量过，不动。
fn token_user(sid: &Sid, state: u32, buffer: u64) -> Answer {
    const SID_AT: usize = 0x10;
    let mut fields = vec![(0, buffer.wrapping_add(SID_AT as u64), 8), (8, state.into(), 4), (SID_AT, sid.head(), 8)];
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

    /// 复制令牌时不拿着特权的锁去等状态的锁：[`Token::encode`]、[`Token::information`] 是拿着状态再要特权，次序反过来，
    /// 两条线程（一条开子进程、一条复制或者冒充）会一直等下去
    #[test]
    fn copying_never_waits_for_one_lock_while_holding_the_other() {
        let token = Token::this_process();
        let (started, starts) = std::sync::mpsc::channel();
        std::thread::scope(|scope| {
            // 当成那条正在编码的线程：拿着状态
            let state = token.state();
            let copying = scope.spawn(|| {
                started.send(()).unwrap();
                token.copy()
            });
            starts.recv().unwrap();
            // 复制的那条要停在等状态的地方。抄特权的那一下它是拿着的，抄完就放；拿着去等的，等多久都要不到
            let soon = std::time::Duration::from_millis(100);
            std::thread::sleep(soon);
            let until = std::time::Instant::now() + soon * 20;
            let mut free = false;
            while !free && std::time::Instant::now() < until {
                free = token.privileges.try_lock().is_ok();
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            drop(state);
            assert!(copying.join().unwrap().same_rights(&token));
            assert!(free, "复制时拿着特权在等状态");
        });
    }

    /// 平常是没提权的那个，管理员的组只管拒绝；连着的是提了权的，组、特权、完整性照真 Windows 上管理员的（`TK/groups`、
    /// `TK/privileges`）；连着的再连回来就是没提权的；交给子进程还是那样
    #[test]
    fn an_administrator_has_two_tokens() {
        let limited = Token::this_process();
        let admins = Sid::new(5, &[32, 544]);
        let kinds = |token: &Token| [18, 20].map(|class| token.information(class, 0).unwrap()[0]);
        assert_eq!((limited.is(&admins, false), limited.is(&admins, true), kinds(&limited)), (false, true, [3, 0]));
        let full = Token::decode(&limited.linked().unwrap().encode()).unwrap();
        assert_eq!((full.is(&admins, false), full.can_own(&admins), kinds(&full)), (true, true, [2, 1]));
        let names: Vec<String> = full.state().groups.iter().map(|(sid, state)| format!("{sid}:{state:x}")).collect();
        for one in ["S-1-5-32-544:f", "S-1-5-114:7", "S-1-16-12288:60"] {
            assert!(names.iter().any(|name| name == one), "{one} 不在 {names:?}");
        }
        assert_eq!((names.len(), full.integrity(), full.privileges().len()), (14, HIGH, 24));
        assert!(full.linked().unwrap().same_rights(&limited), "再连回来");
        assert_eq!(Token::anonymous().linked().err(), Some(Status::NO_SUCH_LOGON_SESSION));
        // 连着的只能拿来认人：种类是冒充（2）、级别是识别（1），做不成主令牌
        for linked in [&limited, &full].map(|token| token.linked().unwrap()) {
            assert_eq!([8, 9].map(|class| linked.information(class, 0).unwrap()[0]), [2, 1]);
            assert_eq!(linked.duplicate(None, false).err(), Some(Status::BAD_IMPERSONATION_LEVEL));
        }
        // 收窄成普通用户就是没提权的样子（文档「CreateRestrictedToken」的 LUA_TOKEN）
        assert_eq!(kinds(&full.filter(4, &[], &[], &[]).unwrap()), [3, 0]);
    }

    /// 没提权的那个换得成提了权的；自己已经是了的不用换。别人关起来的（收窄过、应用容器、完整性低）换不成，一样都不多
    #[test]
    fn only_the_plain_token_becomes_elevated() {
        let mine = Token::this_process();
        let low = Token::this_process();
        low.set_integrity(LOW).unwrap();
        let package = Sid::new(15, &[2, 1, 2, 3, 4, 5, 6, 7]);
        let closed = [
            low,
            mine.filter(1, &[], &[], &[]).unwrap(),
            mine.filter(0, &[23], &[], &[]).unwrap(),
            mine.filter(8, &[], &[], &[]).unwrap(),
            mine.filter(4, &[], &[], &[]).unwrap(),
            mine.boxed(package, Vec::new()).unwrap(),
            mine.duplicate(Some(Level::Impersonation), false).unwrap(),
        ];
        for token in &closed {
            let before = token.encode();
            assert!(!token.become_full(), "{token:?}");
            assert_eq!(token.to_run_as().err(), Some(Status::ACCESS_DENIED), "runas 也放不出来：{token:?}");
            assert_eq!(token.encode(), before);
        }
        let run_as = mine.to_run_as().unwrap();
        assert!(!run_as.impersonation && run_as.state().elevation == FULL_ONE);
        assert!(mine.become_full());
        assert!(mine.to_run_as().unwrap().same_rights(&mine) && mine.same_rights(&run_as));
        let closed = mine.filter(1, &[], &[], &[]).unwrap();
        assert_eq!(closed.to_run_as().err(), Some(Status::ACCESS_DENIED), "提了权再收窄的");
        assert!(mine.same_rights(&mine.linked().unwrap().linked().unwrap()) && !mine.become_full());
        let who = identity();
        let admins = Sid::new(5, &[32, 544]);
        assert!(who.is(&admins, false) && who.is(&who.user, false), "给管理员的对象也开得了");
        Token::this_process().is_mine();
        assert_eq!((who.is(&admins, false), who.is(&admins, true)), (false, true));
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
        let answer = token_user(token.user(), token.user_state(), 0x1000);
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

    /// `TK/filter_*`、`TK/set_*`、`TK/remove_*`：我们的用户不是管理员，比的是改了哪些
    #[test]
    fn narrowing_reports_what_windows_reports() {
        let token = Token::this_process();
        let world = Sid::new(1, &[0]);
        let word = |token: &Token, class| token.information(class, 0).map(|bytes| bytes[0]);
        // 收窄过没有、有没有名单、名单几条
        let brief = |token: &Token| [21, 40, 11].map(|class| word(token, class).unwrap());
        let me = token.user().clone();
        for (flags, restrict, want) in [
            (0, &[][..], [0, 0, 0]),
            (1, &[], [1, 0, 0]),
            (2, &[], [0, 0, 0]),
            (4, &[], [1, 0, 0]),
            (8, &[], [1, 1, 0]),
            (16, &[], [0, 0, 0]),
            (0, &[world.clone(), me.clone()], [1, 1, 2]),
            (8, std::slice::from_ref(&world), [1, 1, 1]),
        ] {
            assert_eq!(brief(&token.filter(flags, &[], &[], restrict).unwrap()), want, "{flags}");
        }
        let twice = token.filter(0, &[], &[], &[world.clone(), me.clone()]).unwrap();
        let twice = twice.filter(0, &[], &[], &[world.clone(), Sid::new(5, &[12])]).unwrap();
        assert_eq!(twice.restricted, [world], "两份名单都有的才留");
        // 只管写的又加一份什么都管的：什么都管
        let write = token.filter(8, &[], &[], std::slice::from_ref(&me)).unwrap();
        assert!(!write.filter(0, &[], &[], std::slice::from_ref(&me)).unwrap().only_write);
        // 反过来，本来什么都管的变不成只管写的
        let all = token.filter(0, &[], &[], std::slice::from_ref(&me)).unwrap();
        assert!(!all.filter(8, &[], &[], std::slice::from_ref(&me)).unwrap().only_write);
        assert!(all.is_limited() && write.is_limited());
        let modified = |token: &Token| token.state().modified;
        assert_ne!(modified(&token.filter(0, &[], &[], &[]).unwrap()), modified(&token));
        assert_eq!(modified(&token.duplicate(None, false).unwrap()), modified(&token));

        let copy = token.duplicate(None, false).unwrap();
        assert!(!copy.is_limited());
        let removed = copy.adjust(false, &[(23, SE_PRIVILEGE_REMOVED)], true);
        assert_eq!(removed, Adjusted { previous: vec![], all_assigned: true });
        assert!(!copy.enabled(23) && token.enabled(23));
        assert!(!copy.adjust(false, &[(23, SE_PRIVILEGE_REMOVED)], true).all_assigned);
        assert_eq!(copy.set_integrity(LOW), Ok(()));
        assert!(copy.is_limited());
        assert_eq!(copy.set_integrity(MEDIUM), Err(Status::PRIVILEGE_NOT_HELD));
    }

    /// 交过去再做出来，除了自己的号都一样
    /// 真 Windows 2025 的 `AC/plain_*`、`AC/box_*`、`AC/token_*`（tools/nt-answers/chromium/appc.c）
    #[test]
    fn a_token_in_a_container_says_so() {
        let word =
            |token: &Token, class| u32::from_le_bytes(token.information(class, 0).unwrap()[..4].try_into().unwrap());
        let plain = Token::this_process();
        assert_eq!((word(&plain, 29), word(&plain, 32)), (0, 0));
        assert_eq!(plain.information(31, 0x1000).unwrap(), [0; 8], "没有容器：指针是 0");
        let (sid, able) = (Sid::new(15, &[2, 1, 2, 3, 4, 5, 6, 7]), (Sid::new(15, &[3, 1]), GROUP_ENABLED));
        let boxed = plain.boxed(sid.clone(), vec![able.clone()]).unwrap();
        assert_eq!((word(&boxed, 29), word(&boxed, 40)), (1, 0));
        assert_ne!(word(&boxed, 32), 0);
        assert_eq!(boxed.information(31, 0x1000).unwrap()[8..], sid.bytes());
        assert_eq!(word(&boxed, 30), 1, "能力有一样");
        assert_eq!(boxed.integrity(), LOW);
        let held: Vec<u64> = boxed.privileges().iter().map(|(luid, _)| *luid).collect();
        assert_eq!(held, BOXED_PRIVILEGES);
        assert_eq!(boxed.information(2, 0x1000).unwrap().len(), plain.information(2, 0x1000).unwrap().len(), "组照旧");
        // 默认的 DACL 最后多一条给容器的
        let mut want = default_dacl(&plain.user);
        want.allow(GENERIC_ALL, &sid);
        assert_eq!(boxed.information(6, 0).unwrap()[8..], want.bytes());
        assert_eq!(plain.information(6, 0).unwrap()[8..], default_dacl(&plain.user).bytes());
        // 拿冒充用的造，造出来的还是主令牌；不是容器的 SID 不收
        let from_worn =
            plain.duplicate(Some(Level::Impersonation), false).unwrap().boxed(sid.clone(), Vec::new()).unwrap();
        assert_eq!((word(&from_worn, 8), from_worn.information(9, 0).is_err()), (1, true), "worn_8、worn_9");
        for other in [plain.user.clone(), able.0.clone(), Sid::new(5, &[2]), Sid::new(15, &[])] {
            assert_eq!(plain.boxed(other, Vec::new()).err(), Some(Status::INVALID_PARAMETER));
        }
        // 再放一次行，换成新的；原来的不动
        let other = Sid::new(15, &[2, 9]);
        let twice = boxed.boxed(other.clone(), Vec::new()).unwrap();
        assert_eq!((word(&twice, 30), &twice.information(31, 0).unwrap()[8..]), (0, &other.bytes()[..]));
        assert_ne!(word(&twice, 32), word(&boxed, 32));
        assert!(!twice.same_rights(&boxed) && !boxed.same_rights(&plain));
    }

    #[test]
    fn a_token_survives_the_trip_to_another_process() {
        let world = Sid::new(1, &[0]);
        let token = Token::this_process();
        let narrow = token.filter(9, &[], std::slice::from_ref(&world), &[world.clone(), token.user.clone()]).unwrap();
        narrow.set_integrity(LOW).unwrap();
        narrow.set_ui_access(true);
        let worn = narrow.duplicate(Some(Level::Impersonation), false).unwrap();
        let no_dacl = token.duplicate(None, false).unwrap();
        no_dacl.set_dacl(None);
        no_dacl.privileges().clear();
        let able = |n| (Sid::new(15, &[3, n]), GROUP_ENABLED);
        let boxed = token.boxed(Sid::new(15, &[2, 1, 2, 3, 4, 5, 6, 7]), vec![able(1), able(9)]).unwrap();
        let bare = narrow.boxed(Sid::new(15, &[2, 9]), Vec::new()).unwrap();
        for token in [token, narrow, worn, no_dacl, boxed, bare, Token::anonymous()] {
            let bytes = token.encode();
            let there = Token::decode(&bytes).unwrap();
            assert_eq!(there.encode(), bytes);
            assert!(there.same_rights(&token) && there.id != token.id);
            for class in [2, 3, 6, 8, 9, 11, 13, 15, 21, 25, 26, 29, 30, 31, 32, 40] {
                assert_eq!(there.information(class, 0x1000), token.information(class, 0x1000), "第 {class} 类");
            }
            for cut in 0..bytes.len() {
                assert!(Token::decode(&bytes[..cut]).is_none(), "少了几个字节的 {cut}");
            }
            assert!(Token::decode(&[&bytes[..], &[0]].concat()).is_none());
        }
    }

    /// 各个进程的令牌说的是同一次登录
    #[test]
    fn every_process_is_in_the_same_logon() {
        let (one, two) = (Token::this_process(), Token::this_process());
        assert!(one.session == two.session && one.logon() == two.logon() && one.logon().is_some());
        assert_ne!(one.id, two.id);
    }

    /// 真 Windows 的回答在 tools/nt-answers/chromium/lineage.windows-2025.txt
    #[test]
    fn only_related_tokens_start_a_child() {
        // 交给子进程的那一个：号是新的，来历照旧
        let child = |token: &Token| Token::decode(&token.encode()).unwrap();
        let lowered = |token: &Token| {
            let copy = token.duplicate(None, false).unwrap();
            copy.set_integrity(LOW).unwrap();
            copy
        };
        let mine = Token::this_process();
        let narrow = |token: &Token| token.filter(1, &[], &[], &[]).unwrap();
        let (narrowed, again) = (narrow(&mine), narrow(&mine));
        // 自己的：这个、抄的、调低的、收窄的都行，收窄两回的、匿名的不行
        assert!(mine.can_start_with(&mine) && mine.can_start_with(&lowered(&mine)));
        assert!(mine.can_start_with(&narrowed) && mine.can_start_with(&child(&narrowed)));
        assert!(!mine.can_start_with(&narrow(&narrowed)) && !mine.can_start_with(&Token::anonymous()));
        // 调低了的子进程拿不了没调低的，拿得了一样低的
        let low = child(&lowered(&mine));
        assert!(!low.can_start_with(&child(&mine)) && !low.can_start_with(&mine.duplicate(None, false).unwrap()));
        assert!(low.can_start_with(&child(&lowered(&mine))) && low.can_start_with(&narrow(&low)));
        // 收窄了的子进程：同一个收窄出来的行，没收窄的不行；没收窄的子进程也拿不了别人收窄的
        let closed = child(&narrowed);
        assert!(closed.can_start_with(&child(&again)) && closed.can_start_with(&narrow(&closed)));
        assert!(closed.can_start_with(&closed.duplicate(None, false).unwrap()));
        assert!(!closed.can_start_with(&child(&mine)) && !child(&mine).can_start_with(&closed));
        // CreateProcessWithTokenW 看特权不看来历：提了权的连收窄两回的都行，没提权的、关了特权的、调成中等的都不行；调低的、匿名的是 5
        let raised = mine.to_run_as().unwrap();
        let twice = narrow(&raised.duplicate(None, false).unwrap());
        assert!(!raised.can_start_with(&twice));
        for given in [&raised, &twice, &narrow(&twice), &lowered(&twice), &mine] {
            assert_eq!(raised.can_hand_over(given), Ok(()));
            assert_eq!(mine.can_hand_over(given), Err(Status::PRIVILEGE_NOT_HELD));
            assert_eq!(low.can_hand_over(given), Err(Status::ACCESS_DENIED));
        }
        assert_eq!(raised.can_hand_over(&Token::anonymous()), Err(Status::ACCESS_DENIED));
        assert_eq!(mine.can_hand_over(&Token::anonymous()), Err(Status::PRIVILEGE_NOT_HELD));
        let system = raised.duplicate(None, false).unwrap();
        system.state().integrity = 0x4000;
        assert_eq!(raised.can_hand_over(&system), Err(Status::PRIVILEGE_NOT_HELD));
        let (off, medium) = (raised.duplicate(None, false).unwrap(), raised.duplicate(None, false).unwrap());
        off.adjust(false, &[(SE_IMPERSONATE, 0)], true);
        medium.set_integrity(MEDIUM).unwrap();
        assert_eq!(off.can_hand_over(&off), Err(Status::PRIVILEGE_NOT_HELD));
        assert_eq!(medium.can_hand_over(&medium), Err(Status::PRIVILEGE_NOT_HELD));
        assert_eq!(narrow(&raised).can_hand_over(&raised), Err(Status::PRIVILEGE_NOT_HELD));
        // 自己调低以后，先抄好的也拿不了了
        let early = low.duplicate(None, false).unwrap();
        low.set_integrity(0).unwrap();
        assert!(!low.can_start_with(&early));
    }

    #[test]
    fn duplicates_never_gain_a_level() {
        use Level::*;
        let token = Token::this_process();
        for from in [Anonymous, Identification, Impersonation, Delegation] {
            let worn = token.duplicate(Some(from), false).unwrap();
            for to in [Anonymous, Identification, Impersonation, Delegation] {
                let ok = worn.duplicate(Some(to), false).map(|t| t.level);
                assert_eq!(
                    ok,
                    if to <= from { Ok(to) } else { Err(Status::BAD_IMPERSONATION_LEVEL) },
                    "{from:?} {to:?}"
                );
            }
            // 做主令牌至少要「冒充」；等级还记着
            let primary = worn.duplicate(None, false).map(|t| (t.impersonation, t.level));
            let want = if from >= Impersonation { Ok((false, from)) } else { Err(Status::BAD_IMPERSONATION_LEVEL) };
            assert_eq!(primary, want);
        }
        assert_eq!(Level::new(4), Err(Status::BAD_IMPERSONATION_LEVEL));
        // 只带开着的
        let effective = token.duplicate(Some(Impersonation), true).unwrap();
        assert_eq!(*effective.privileges(), vec![(23, 3)]);
        assert!(token.id != effective.id && token.session == effective.session);
    }

    /// 真 Windows 的 NtFilterToken/*、NtCompareTokens/*、NtAdjustGroupsToken/*、NtPrivilegeCheck/*
    #[test]
    fn narrowing_and_comparing() {
        let token = Token::this_process();
        let world = Sid::new(1, &[0]);
        let same = token.filter(0x100, &[], &[], &[]).unwrap();
        assert!(!same.narrowed && token.same_rights(&same));
        let few = token.filter(1, &[], &[], &[]).unwrap();
        let left = few.privileges().clone();
        assert_eq!((few.narrowed, left, token.same_rights(&few)), (true, vec![(23, 3)], false));
        assert!(!token.filter(0, &[23], &[], &[]).unwrap().enabled(23));
        let denied = token.filter(0, &[], std::slice::from_ref(&world), &[]).unwrap();
        assert_eq!((denied.is(&world, false), denied.is(&world, true)), (false, true));
        assert_eq!(denied.adjust_groups(false, &[(world.clone(), 4)]).unwrap().0, vec![], "只拿来拒绝的开不回来");
        // 连用户自己也只拿来拒绝
        let nobody = token.filter(0, &[], &[token.user().clone()], &[]).unwrap();
        assert_eq!((nobody.is(token.user(), false), nobody.is(token.user(), true)), (false, true));
        assert!(nobody.user_state() == 0x10 && !token.same_rights(&nobody));
        let limited = token.filter(8, &[], &[], std::slice::from_ref(&world)).unwrap();
        assert_eq!(limited.restricted(), Some((&[world.clone()][..], true)));
        // 组：不许关的关不掉；没有的算没做全
        assert_eq!(token.adjust_groups(false, &[(world.clone(), 0)]), Err(Status::CANT_DISABLE_MANDATORY));
        assert_eq!(token.adjust_groups(false, &[(world.clone(), 4)]), Ok((vec![], true)));
        assert_eq!(token.adjust_groups(false, &[(Sid::new(5, &[99]), 4)]), Ok((vec![], false)));
        assert_eq!(token.has(&[19, 23], false), (vec![false, true], true));
        assert_eq!(token.has(&[19, 23], true), (vec![false, true], false));
        assert_eq!((token.has(&[], false).1, token.has(&[], true).1), (false, true));
    }

    #[test]
    fn information_has_the_sizes_windows_uses() {
        let token = Token::this_process();
        let size = |class| token.information(class, 0x1000).map(|b| b.len());
        for (class, want) in [
            (4, 0x24),
            (5, 0x24),
            (6, 0x60),
            (7, 0x10),
            (8, 4),
            (10, 0x38),
            (11, 8),
            (12, 4),
            (15, 4),
            (17, 8),
            (18, 4),
            (20, 4),
            (21, 1),
            (23, 4),
            (24, 4),
            (25, 0x1c),
            (26, 4),
            (27, 4),
            (28, 0x2c),
            (29, 4),
            (30, 8),
            (31, 8),
            (32, 4),
            (33, 0x10),
            (34, 0x10),
            (37, 0x18),
            (40, 4),
            (41, 8),
            (42, 4),
            (43, 0x10),
            (47, 4),
            (48, 4),
        ] {
            assert_eq!(size(class), Ok(want), "第 {class} 类");
        }
        assert_eq!((size(9), size(16)), (Err(Status::INVALID_INFO_CLASS), Err(Status::PRIVILEGE_NOT_HELD)));
        assert_eq!((size(19), Token::anonymous().information(19, 0)), (Ok(8), Err(Status::NO_SUCH_LOGON_SESSION)));
        // 组：指针指着表后面挨着放的 SID，头一个紧跟在表后面
        let groups = token.information(2, 0x1000).unwrap();
        let word = |at: usize| u64::from_le_bytes(groups[at..at + 8].try_into().unwrap());
        let count = word(0) as usize;
        let mut place = 8 + 16 * count;
        for i in 0..count {
            assert_eq!(word(8 + 16 * i), 0x1000 + place as u64, "第 {i} 组");
            place += Sid::parse(&groups[place..]).unwrap().size();
        }
        assert_eq!(place, groups.len());
        // 管理员那一组只拿来拒绝
        let admins = Sid::new(5, &[32, 544]);
        assert!(token.is(&admins, true) && !token.is(&admins, false) && token.is(&Sid::new(5, &[32, 545]), false));
    }

    /// 一条线程收窄进程的令牌，另一条正在查它：查的拿着 `state` 等 `privileges`，复制的要是拿着 `privileges` 等 `state` 就都醒不来。
    /// 占住 `state`，等复制的停在它上面，这时 `privileges` 要是空着的
    #[test]
    fn a_copy_waits_for_one_lock_without_holding_the_other() {
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::time::Duration;
        let (token, started) = (Token::this_process(), AtomicBool::new(false));
        let state = token.state();
        std::thread::scope(|scope| {
            let copying = scope.spawn(|| {
                started.store(true, Ordering::Release);
                token.copy()
            });
            while !started.load(Ordering::Acquire) {
                std::thread::yield_now();
            }
            std::thread::sleep(Duration::from_millis(100));
            let free = token.privileges.try_lock().is_ok();
            // 先放手再说对错：不然错的时候那条线程也醒不来
            drop(state);
            assert_eq!(copying.join().unwrap().privileges().len(), token.privileges().len());
            assert!(free, "复制的拿着 privileges 等 state");
        });
    }

    #[test]
    fn defaults_only_go_where_windows_lets_them() {
        let token = Token::this_process().duplicate(Some(Level::Impersonation), false).unwrap();
        let world = Sid::new(1, &[0]);
        assert_eq!((token.set_integrity(LOW), token.integrity()), (Ok(()), LOW));
        assert_eq!(token.set_integrity(MEDIUM), Err(Status::PRIVILEGE_NOT_HELD));
        assert!(token.state().groups.contains(&(Sid::new(16, &[LOW]), INTEGRITY)));
        assert_eq!(token.set_owner(token.user().clone()), Ok(()));
        assert_eq!(token.set_owner(world.clone()), Err(Status::INVALID_OWNER));
        assert_eq!(token.set_primary_group(world), Ok(()));
        assert_eq!(token.set_primary_group(Sid::new(5, &[99])), Err(Status::INVALID_PRIMARY_GROUP));
    }
}
