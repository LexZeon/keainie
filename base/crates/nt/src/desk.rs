// SPDX-License-Identifier: MIT
//! 几个进程合用的桌面。真 Windows 上整个桌面一个前台窗口、一份 Z 序，一个进程问得到另一个进程的窗口（文档「Foreground and
//! Background Windows」「Window Features」「GetForegroundWindow」；tools/nt-answers/two/fore.c：前台在两个进程之间换，和同一个进程的
//! 两条线程之间换收到的消息一样）。底座每个进程自己一张窗口表，合用的放在这一串共用的字里：
//!
//! - 前台窗口，前台那条线程此刻的活动窗口；
//! - 谁许把前台拿走（[`Desk::may_take`]）；
//! - 顶层窗口的 Z 值从哪发：几个进程发的能比大小；
//! - 每扇窗口一张牌（[`Card`]）：别的进程常问的那几样。只有窗口的主人写，谁都能读，不用去问主人。牌放两份轮着写，写的人停在哪一步
//!   都有一份整的：主人写到一半被换下去、被停住、被杀，读的人不等它，也不会把活着的窗口说成没有。
//!
//! 只放数，放在哪由宿主给（[`Desk::over`]）；没有别的进程的用自己的一份（[`Desk::default`]），没有牌。

use crate::metrics::Rect;
use crate::window::{block_of, index_of, Left, BLOCK, BLOCKS};
use crate::winstation::INPUT_DESKTOP;
use std::sync::atomic::{fence, AtomicU64, Ordering};

mod held;
pub(crate) use held::again_since;

const FRONT: usize = 0;
const ACTIVE: usize = 1;
/// 前台什么时候换到现在这个窗口的（毫秒）
const FRONT_SINCE: usize = 2;
/// 最后一次有输入、有人调 AllowSetForegroundWindow 或 LockSetForegroundWindow 是什么时候（毫秒加一，0 是没有过）
const BUSY_SINCE: usize = 3;
/// LockSetForegroundWindow 锁上的进程，0 是没锁
const LOCKED: usize = 4;
/// AllowSetForegroundWindow 许了的进程，0 是没有
const ALLOWED: usize = 5;
/// Z 值往上、往下发了几个
const RISEN: usize = 6;
const SUNK: usize = 7;
/// 用户按过几回键、鼠标键（SendInput 发的也算，抬起来的不算）；最后一回给了哪个进程、哪个进程发的；接连给同一个进程的这一串以前按过几回
const PRESSES: usize = 8;
const PRESSED_TO: usize = 9;
const PRESSED_BY: usize = 10;
const PRESSES_BEFORE: usize = 11;
/// 前台窗口的进程没了、它的牌收掉了（[`Desk::bury`]）：哪个窗口、它的主人；在哪个桌面；Z 值，最高位是在置顶的一层
const GONE: usize = 12;
const GONE_DESKTOP: usize = 13;
const GONE_PLACE: usize = 14;
/// 前台锁的时间改成了多少毫秒，加一；0 是没改过（[`Desk::lock_timeout`]）
const LOCK_TIME: usize = 15;
/// 锁着前台的进程自己销毁了的前台窗口：它再开窗口以前，前台还算在那个进程那里（[`Desk::keep_front`]）；谁也不给的加上 [`FOR_NOBODY`]
const KEPT: usize = 16;
const FOR_NOBODY: u64 = 1 << 32;
// 17 到 31 是按着哪些键（[`held`]）
const HEAD: usize = 32;
/// 每一段的牌写过几回，一段一个字（[`Desk::times`]）
const TIMES: usize = HEAD;
const CARDS: usize = TIMES + BLOCKS.next_multiple_of(CARD);

/// 一扇窗口的牌占几个字：第 0 个是写到第几步，后面两份一样的，一份 [`FACE`] 个
const CARD: usize = 32;
const FACE: usize = 15;
/// 第二份从哪起：和第一份不在同一条缓存行上
const SECOND: usize = 16;
/// 最后一个字：这一格的窗口句柄高 16 位用到几了（[`Desk::used`]）
const USED: usize = SECOND + FACE;
// ADR 0352：代数只有低 16 位。高位记挂进来的外进程孩子有几个。
// 只作提示，进程没来得及减回去的换代才清，没走跨进程那条路的父窗口不查别的进程是否活着。
const GUEST: u64 = 1 << 16;
/// 一份里程序自己放的一格（GWLP_USERDATA）是第几个字（[`Card::to_words`]）
const USER_DATA: usize = 10;
const _: () = assert!(USED < CARD && FACE < SECOND);
/// 一共几个字
pub const WORDS: usize = CARDS + BLOCKS * BLOCK * CARD;

/// 文档「AllowSetForegroundWindow」的 ASFW_ANY：谁都许
pub const ASFW_ANY: u32 = u32::MAX;
/// 文档「SystemParametersInfoW」的 SPI_GETFOREGROUNDLOCKTIMEOUT：最后一次输入以后这么久，别的程序就许到前台来。没改过的是 200 秒
pub const LOCK_TIMEOUT: u64 = 200_000;

/// Z 值从这里往两头发，隔一格是为了中间还能插（[`crate::window::Windows::put`]）。子窗口的 Z 值在一半以上，不比
const SEA_LEVEL: u64 = 1 << 60;
pub(crate) const Z_STEP: u64 = 1 << 28;

/// 读的当口主人又写了一步的再读一遍；这么多遍还碰上，让出处理器再来
const TRIES: usize = 256;

enum Words {
    Own(Box<[AtomicU64]>),
    Shared(&'static [AtomicU64]),
}

/// 从 `since` 到 `now` 过了多久（毫秒）。几个进程一起记，`now` 早一点点的算 0；早很多的，`since` 是上一次开机时记下的（这些字在盘上，
/// 毫秒从开机数起）：早就过了
fn passed(since: u64, now: u64) -> u64 {
    const SKEW: u64 = 60_000;
    now.checked_sub(since).unwrap_or_else(|| if since - now > SKEW { u64::MAX } else { 0 })
}

/// 合用的桌面（见模块说明）
pub struct Desk {
    words: Words,
}

impl Default for Desk {
    fn default() -> Desk {
        Desk { words: Words::Own((0..HEAD).map(|_| AtomicU64::new(0)).collect()) }
    }
}

/// 一扇窗口别的进程常问的那几样
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Card {
    /// ADR 0331：创建者给的上下文。用原来留空的一格，不改共享表的宽度。
    pub dpi_context: u32,
    /// ADR 0331：写牌的进程一个点画几个像素。旧牌留零。
    pub scale: i32,
    pub hwnd: u32,
    pub thread: u32,
    pub style: u32,
    pub ex_style: u32,
    pub window: Rect,
    pub client: Rect,
    pub parent: u32,
    pub owner: u32,
    pub z: u64,
    pub desktop: u64,
    pub menu: u64,
    pub user_data: u64,
    pub instance: u64,
    pub last_popup: u32,
    pub message: bool,
    pub ansi: bool,
    pub mixed_host: bool,
    /// 程序藏起来的、说了边框别让系统画的（[`crate::frame::Frame`]）
    pub cloaked: bool,
    pub unframed: bool,
}

const MESSAGE: u32 = 1;
const ANSI: u32 = 2;
const MIXED_HOST: u32 = 4;
const CLOAKED: u32 = 8;
const UNFRAMED: u32 = 16;

fn pair(low: u32, high: u32) -> u64 {
    u64::from(high) << 32 | u64::from(low)
}
fn apart(word: u64) -> (u32, u32) {
    (word as u32, (word >> 32) as u32)
}

impl Card {
    /// 文档「DPI virtualization」：只换读出的副本，原牌仍能给另一种倍数的进程看。
    pub fn viewed(mut self, scale: i32) -> Self {
        let from = if self.scale == 2 { 2 } else { 1 };
        if from != scale {
            self.window = self.window.in_scale(from, scale);
            self.client = self.client.in_scale(from, scale);
            self.scale = scale;
        }
        self
    }

    /// 排 Z 序用，同窗口表里的（置顶的顶层窗口一层，在不置顶的上面）
    pub fn rank(&self) -> crate::window::Rank {
        (self.parent == 0 && self.ex_style & crate::window::WS_EX_TOPMOST != 0, self.z)
    }

    fn to_words(self) -> [u64; FACE] {
        let corner = |x: i32, y: i32| pair(x as u32, y as u32);
        let flags = if self.message { MESSAGE } else { 0 }
            | if self.ansi { ANSI } else { 0 }
            | if self.mixed_host { MIXED_HOST } else { 0 }
            | if self.cloaked { CLOAKED } else { 0 }
            | if self.unframed { UNFRAMED } else { 0 };
        [
            pair(self.hwnd, self.thread),
            pair(self.style, self.ex_style),
            corner(self.window.left, self.window.top),
            corner(self.window.right, self.window.bottom),
            corner(self.client.left, self.client.top),
            corner(self.client.right, self.client.bottom),
            pair(self.parent, self.owner),
            self.z,
            self.desktop,
            self.menu,
            self.user_data,
            self.instance,
            pair(self.last_popup, flags),
            pair(self.dpi_context, self.scale as u32),
            0,
        ]
    }

    fn from_words(w: &[u64; FACE]) -> Card {
        let rect = |from: u64, to: u64| {
            let ((left, top), (right, bottom)) = (apart(from), apart(to));
            Rect { left: left as i32, top: top as i32, right: right as i32, bottom: bottom as i32 }
        };
        let ((hwnd, thread), (style, ex_style), (parent, owner)) = (apart(w[0]), apart(w[1]), apart(w[6]));
        let (last_popup, flags) = apart(w[12]);
        Card {
            hwnd,
            dpi_context: w[13] as u32,
            scale: (w[13] >> 32) as i32,
            thread,
            style,
            ex_style,
            window: rect(w[2], w[3]),
            client: rect(w[4], w[5]),
            parent,
            owner,
            z: w[7],
            desktop: w[8],
            menu: w[9],
            user_data: w[10],
            instance: w[11],
            last_popup,
            message: flags & MESSAGE != 0,
            ansi: flags & ANSI != 0,
            mixed_host: flags & MIXED_HOST != 0,
            cloaked: flags & CLOAKED != 0,
            unframed: flags & UNFRAMED != 0,
        }
    }
}

impl Desk {
    /// 放在 `words` 里，几个进程映着同一块。不够 [`WORDS`] 个的答 None
    pub fn over(words: &'static [AtomicU64]) -> Option<Desk> {
        (words.len() >= WORDS).then_some(Desk { words: Words::Shared(words) })
    }

    fn words(&self) -> &[AtomicU64] {
        match &self.words {
            Words::Own(own) => own,
            Words::Shared(shared) => shared,
        }
    }
    fn head(&self, at: usize) -> &AtomicU64 {
        &self.words()[at]
    }
    /// 有没有牌（别的进程看得见）
    pub fn has_cards(&self) -> bool {
        self.words().len() >= WORDS
    }

    /// 前台窗口，没有是 0
    pub fn front(&self) -> u32 {
        self.head(FRONT).load(Ordering::Acquire) as u32
    }
    /// 换前台窗口，答原来的
    pub fn set_front(&self, hwnd: u32) -> u32 {
        self.head(FRONT).swap(hwnd.into(), Ordering::AcqRel) as u32
    }
    /// 前台是 `from` 的换成 `to`；已经不是了的不动，答 false
    pub fn change_front(&self, from: u32, to: u32) -> bool {
        self.head(FRONT).compare_exchange(from.into(), to.into(), Ordering::AcqRel, Ordering::Acquire).is_ok()
    }

    /// 前台窗口 `front` 那条线程此刻的活动窗口是 `active`（那条线程的进程说的）
    pub fn tell_active(&self, front: u32, active: u32) {
        self.head(ACTIVE).store(pair(front, active), Ordering::Release);
    }
    /// 前台那条线程的活动窗口；前台换过去了、那边还没说的是 0
    pub fn active(&self, front: u32) -> u32 {
        let (of, active) = apart(self.head(ACTIVE).load(Ordering::Acquire));
        if of == front && front != 0 {
            active
        } else {
            0
        }
    }

    /// 前台刚换了，现在是 `now`（毫秒）
    pub fn front_changed(&self, now: u64) {
        self.head(FRONT_SINCE).store(now, Ordering::Relaxed);
    }
    /// 前台换到现在这个窗口多久了（毫秒）
    pub fn front_for(&self, now: u64) -> u64 {
        passed(self.head(FRONT_SINCE).load(Ordering::Relaxed), now)
    }

    /// 有输入、有人调 AllowSetForegroundWindow、LockSetForegroundWindow：别的程序从现在起又要等 [`LOCK_TIMEOUT`]
    pub fn busy(&self, now: u64) {
        self.head(BUSY_SINCE).store(now + 1, Ordering::Relaxed);
    }

    /// 按了一下键、鼠标键，给了进程 `to`（0 是不知道），是进程 `by` 发的。许过别的进程的不算了（文档「AllowSetForegroundWindow」；
    /// two/fore.c 的 `key3`）。抬起来、鼠标挪一下不叫它（`key5`、`key8`、`key9`）
    pub fn pressed(&self, to: u32, by: u32, now: u64) {
        let before = self.head(PRESSES).fetch_add(1, Ordering::Relaxed);
        if self.head(PRESSED_TO).swap(to.into(), Ordering::Relaxed) != u64::from(to) {
            self.head(PRESSES_BEFORE).store(before, Ordering::Relaxed);
        }
        self.head(PRESSED_BY).store(by.into(), Ordering::Relaxed);
        if self.head(ALLOWED).load(Ordering::Relaxed) != u64::from(to) {
            self.head(ALLOWED).store(0, Ordering::Release);
        }
        self.busy(now);
    }
    /// 不是给进程 `process` 的最后一回是第几回：它变大了，就是又有给别人的输入（[`crate::attach`]）
    pub fn pressed_elsewhere(&self, process: u32) -> u64 {
        let which =
            if self.head(PRESSED_TO).load(Ordering::Relaxed) == u64::from(process) { PRESSES_BEFORE } else { PRESSES };
        self.head(which).load(Ordering::Relaxed)
    }
    fn pressed_last(&self, process: u32) -> bool {
        self.head(PRESSES).load(Ordering::Relaxed) != 0
            && [PRESSED_TO, PRESSED_BY].iter().any(|&who| self.head(who).load(Ordering::Relaxed) == u64::from(process))
    }

    /// 前台不在进程 `process` 这里，SetForegroundWindow 许不许它拿过去（文档「SetForegroundWindow」的 Remarks；真 Windows 2025 的
    /// two/fore.c）。没锁着（[`Desk::locked`]），而且是下面一样：最后一次输入以后过了 [`LOCK_TIMEOUT`]（`right1`、`back1` 到 `back8`：
    /// 从来没有输入的机器上谁都换得回来，有人调过一回 AllowSetForegroundWindow、按过一下键就不行了）；别人许过它（`allow`），
    /// 用几回都行（`use1`）；最后一次输入是给它的、它发的（`key1`、`key2`、`key6`）。新进程、新线程的头一回另外算（[`crate::attach`]）
    pub fn may_take(&self, process: u32, now: u64) -> bool {
        !self.locked() && (self.is_allowed(process) || self.pressed_last(process) || self.is_idle(now))
    }
    /// LockSetForegroundWindow 锁着：谁也不许（`allow` 的 locked；`use4`：许过的、头一回的也不行）
    pub fn locked(&self) -> bool {
        self.locked_by() != 0
    }
    /// 是哪个进程锁的，0 是没锁。它可能已经没了，还没人放开
    pub fn locked_by(&self) -> u32 {
        self.head(LOCKED).load(Ordering::Acquire) as u32
    }
    fn is_idle(&self, now: u64) -> bool {
        match self.head(BUSY_SINCE).load(Ordering::Relaxed) {
            0 => true,
            since => passed(since - 1, now) >= self.lock_timeout().into(),
        }
    }
    /// 前台锁的时间（SPI_GETFOREGROUNDLOCKTIMEOUT），毫秒
    pub fn lock_timeout(&self) -> u32 {
        match self.head(LOCK_TIME).load(Ordering::Relaxed) {
            0 => LOCK_TIMEOUT as u32,
            changed => (changed - 1) as u32,
        }
    }
    /// 改它（SPI_SETFOREGROUNDLOCKTIMEOUT），整个桌面一份。0 是谁都许（two/fore.c 的 `time1`：刚按过键，后台的也换得过来；锁着的还是不行）
    pub fn set_lock_timeout(&self, time: u32) {
        self.head(LOCK_TIME).store(u64::from(time) + 1, Ordering::Relaxed);
    }
    fn is_allowed(&self, process: u32) -> bool {
        let allowed = self.head(ALLOWED).load(Ordering::Acquire) as u32;
        allowed != 0 && (allowed == process || allowed == ASFW_ANY)
    }
    /// 许 `process`（[`ASFW_ANY`] 是谁都行）到前台来，上一个许的不算了
    pub fn allow(&self, process: u32, now: u64) {
        self.head(ALLOWED).store(process.into(), Ordering::Release);
        self.busy(now);
    }
    /// LockSetForegroundWindow：锁上、放开
    pub fn lock(&self, process: Option<u32>, now: u64) {
        self.head(LOCKED).store(process.unwrap_or(0).into(), Ordering::Release);
        self.busy(now);
    }
    /// 用户按了 Alt、点了后台的窗口：锁着的放开（文档「LockSetForegroundWindow」的 Remarks）
    pub fn unlock(&self) {
        self.head(LOCKED).store(0, Ordering::Release);
    }
    /// 进程没了：它锁着的放开
    pub fn unlock_for(&self, process: u32) {
        let _ = self.head(LOCKED).compare_exchange(process.into(), 0, Ordering::AcqRel, Ordering::Relaxed);
    }

    /// 前台窗口 `hwnd` 这就要销毁了，它的进程锁着前台、自己又没有别的窗口可换（文档「LockSetForegroundWindow」）：前台留在原处，谁也不给，
    /// 那个进程再开窗口还是在前台开的，接着把锁放开了也一样。真 Windows 2025 的 two/fore.c 的 `lock5`、`lock8`、`lock12`：
    /// GetForegroundWindow 照样答没了的那个。0 是不留了
    pub fn keep_front(&self, hwnd: u32) {
        self.head(KEPT).store(hwnd.into(), Ordering::Release);
    }
    /// 前台窗口 `front` 是 [`Desk::keep_front`] 留下的
    pub fn is_kept(&self, front: u32) -> bool {
        front != 0 && self.head(KEPT).load(Ordering::Acquire) as u32 == front
    }
    /// 留下的 `front` 本该轮到的那条线程以前当过前台（[`crate::attach::Input::was_in_front`]）：GetForegroundWindow 答 0，那个进程走了也不给它，
    /// 等谁自己来要（真 Windows 2025 的 two/fore.c 的 `lock9`、`lock10`、`lock14` 到 `lock16`；没当过的见 [`Desk::keep_front`]）
    pub fn keep_for_nobody(&self, front: u32) {
        let front = u64::from(front);
        let _ = self.head(KEPT).compare_exchange(front, front | FOR_NOBODY, Ordering::AcqRel, Ordering::Relaxed);
    }
    pub fn is_for_nobody(&self, front: u32) -> bool {
        front != 0 && self.head(KEPT).load(Ordering::Acquire) == u64::from(front) | FOR_NOBODY
    }

    /// 头一个进来的进程叫，别的一个也不在：上一回剩下的不算数了。前台、锁、许了谁、按着的键都跟着没了的进程走，Z 值
    /// 从头发；最后一次输入是什么时候、按过几回留着
    pub fn start_over(&self) {
        for at in [FRONT, ACTIVE, LOCKED, ALLOWED, PRESSED_TO, PRESSED_BY, GONE, LOCK_TIME, KEPT, RISEN, SUNK] {
            self.head(at).store(0, Ordering::Release);
        }
        self.forget_keys();
    }

    /// 占着第 `block` 段的进程没了，牌都收掉。前台窗口是它的，先记下它生前在哪：谁先看见前台没了，谁照这个交给下一个
    /// （[`Desk::gone`]）。这一段马上又给了别人、那边正开着自己的窗口，也说得出前台那个是真的没了
    pub fn bury(&self, block: usize) {
        let front = self.front();
        // 收过一回了的，牌已经空了：头一回记下的才对
        if block_of(front.into()) == Some(block) && self.gone(front).is_none() {
            let card = index_of(front.into()).and_then(|index| self.look(index)).filter(|card| card.hwnd == front);
            // 正销毁它、还没交出去就没了的，说不出它在哪，照最上面的算
            let (owner, desktop, (topmost, z)) =
                card.map_or((0, INPUT_DESKTOP, (true, u64::MAX)), |card| (card.owner, card.desktop, card.rank()));
            self.head(GONE_DESKTOP).store(desktop, Ordering::Relaxed);
            self.head(GONE_PLACE).store(u64::from(topmost) << 63 | z.min(u64::MAX >> 1), Ordering::Relaxed);
            self.head(GONE).store(pair(front, owner), Ordering::Release);
        }
        self.clear_block(block);
    }
    /// 前台窗口 `front` 的进程没了的，它生前在哪
    pub fn gone(&self, front: u32) -> Option<Left> {
        let (hwnd, owner) = apart(self.head(GONE).load(Ordering::Acquire));
        let place = self.head(GONE_PLACE).load(Ordering::Relaxed);
        let rank = (place >> 63 != 0, place & u64::MAX >> 1);
        let desktop = self.head(GONE_DESKTOP).load(Ordering::Relaxed);
        (hwnd == front && front != 0).then_some(Left { hwnd, owner, desktop, rank })
    }

    /// 最上面的一个 Z 值
    pub fn rise(&self) -> u64 {
        SEA_LEVEL + (self.head(RISEN).fetch_add(1, Ordering::Relaxed) + 1) * Z_STEP
    }
    /// 最下面的一个 Z 值
    pub fn sink(&self) -> u64 {
        SEA_LEVEL.saturating_sub(self.head(SUNK).fetch_add(1, Ordering::Relaxed) * Z_STEP)
    }

    fn card(&self, index: usize) -> Option<&[AtomicU64; CARD]> {
        self.words().get(CARDS + index * CARD..)?.first_chunk()
    }

    /// 第 `block` 段的牌写过几回：没变的，上回看的还算数，不用一张张再看
    pub fn times(&self, block: usize) -> u64 {
        self.words().get(TIMES + block).map_or(0, |times| times.load(Ordering::Acquire))
    }

    /// 窗口表第 `index` 格现在是 `card`（[`Card::default`] 是空的）。只有占着那一段的进程写，写的人自己排好队；
    /// 没变的不写：读的人不用从头再读
    pub fn show(&self, index: usize, card: Card) {
        self.publish(index, card, false);
    }

    /// ADR 0352。占一段时 clear_block 已把前一个进程留下的半张牌修好。
    /// 本进程建窗、拆窗时两份牌一定一致，句柄一定变，不必先读两遍整张牌。
    pub(crate) fn replace_slot(&self, index: usize, card: Card) {
        self.publish(index, card, true);
    }

    fn publish(&self, index: usize, card: Card, replacing: bool) {
        let Some(place) = self.card(index) else { return };
        let new = card.to_words();
        // 先记：写到一半被杀，这个句柄也算用过了
        if card.hwnd != 0 && place[USED].load(Ordering::Relaxed) & 0xffff != u64::from(card.hwnd >> 16) {
            place[USED].store((card.hwnd >> 16).into(), Ordering::Relaxed);
        }
        let (first, second) = (&place[1..=FACE], &place[SECOND..SECOND + FACE]);
        // `first`、`second` 都是 `new`；两份一不一样
        let mut whole = true;
        if !replacing {
            let mut same = true;
            for ((first, second), new) in first.iter().zip(second).zip(new) {
                let (first, second) = (first.load(Ordering::Relaxed), second.load(Ordering::Relaxed));
                same &= first == new && second == new;
                whole &= first == second;
            }
            if same {
                return;
            }
        }
        let mut step = place[0].load(Ordering::Relaxed);
        let write = |to: &[AtomicU64], words: [u64; FACE]| {
            for (old, new) in to.iter().zip(words) {
                if old.load(Ordering::Relaxed) != new {
                    old.store(new, Ordering::Relaxed);
                }
            }
        };
        // 以前的主人写第二份写到一半没了的：先补齐，下一步读的人就要看它了
        if !whole && step & 1 == 0 {
            write(second, std::array::from_fn(|i| first[i].load(Ordering::Relaxed)));
        }
        // 单数的时候看第二份，改第一份；双数的时候看第一份，改第二份（写第一份写到一半没了的，停在单数上，接着写就是）
        if step & 1 == 0 {
            step = step.wrapping_add(1);
            place[0].store(step, Ordering::Release);
            fence(Ordering::Release);
        }
        write(first, new);
        place[0].store(step.wrapping_add(1), Ordering::Release);
        fence(Ordering::Release);
        write(second, new);
        self.wrote(index);
    }

    /// 只换了程序自己放的一格（GWLP_USERDATA）。它自己占一个字，读的人看到的是换以前的或者换以后的，不会是半份，所以两份都直接写，
    /// 不用轮着请人看另一份：SetWindowLongPtr 换它的一回比整张重写的少看三十个字
    pub fn show_user_data(&self, index: usize, value: u64) {
        let Some(place) = self.card(index) else { return };
        place[1 + USER_DATA].store(value, Ordering::Relaxed);
        place[SECOND + USER_DATA].store(value, Ordering::Relaxed);
        self.wrote(index);
    }

    /// 第 `index` 格写完了才记：看的人先看这个数再看牌，数没变的牌一定也没变。一段只有一个人写，不用 fetch_add：
    /// SetWindowLongPtr 每回都到这里
    fn wrote(&self, index: usize) {
        let written = &self.words()[TIMES + index / BLOCK];
        written.store(written.load(Ordering::Relaxed).wrapping_add(1), Ordering::Release);
    }

    /// 窗口表第 `index` 格上的牌；空的答 None。正写着的答上一回写好的。不等写的人：读的当口它走了一步才再读一遍，它停着就读得成
    pub fn look(&self, index: usize) -> Option<Card> {
        let place = self.card(index)?;
        let mut tries = 0;
        loop {
            let step = place[0].load(Ordering::Acquire);
            let from = if step & 1 == 0 { 1 } else { SECOND };
            let words: [u64; FACE] = std::array::from_fn(|i| place[from + i].load(Ordering::Relaxed));
            fence(Ordering::Acquire);
            if place[0].load(Ordering::Relaxed) == step {
                return Some(Card::from_words(&words)).filter(|card| card.hwnd != 0);
            }
            tries += 1;
            if tries % TRIES == 0 {
                std::thread::yield_now();
            } else {
                std::hint::spin_loop();
            }
        }
    }

    /// 窗口表第 `index` 格的句柄高 16 位用到几了，从来没用过的是 0。牌收掉了它还在：占到这一段的下一个进程从这里接着数，
    /// 别的进程手里的旧句柄不会又指着它的新窗口（文档「IsWindow」的 Remarks 说句柄会重用；真 Windows 2025 的 two/order.c 的 `reuse`：
    /// 同一格开关两百回以后进程没了，下一个进程的窗口一个也不和它的重）
    pub fn used(&self, index: usize) -> u16 {
        self.card(index).map_or(0, |place| place[USED].load(Ordering::Relaxed) as u16)
    }

    pub(crate) fn guest(&self, parent: u32, enter: bool) -> Option<()> {
        let word = &self.card(index_of(parent.into())?)?[USED];
        let mut old = word.load(Ordering::Acquire);
        while old & 0xffff == u64::from(parent >> 16) {
            let new = if enter { old.checked_add(GUEST)? } else { old.checked_sub(GUEST)? };
            match word.compare_exchange_weak(old, new, Ordering::AcqRel, Ordering::Acquire) {
                Ok(_) => return Some(()),
                Err(now) => old = now,
            }
        }
        None
    }

    #[inline]
    pub(crate) fn guests(&self, parent: u32) -> bool {
        index_of(parent.into()).and_then(|i| self.card(i)).is_some_and(|place| {
            let used = place[USED].load(Ordering::Acquire);
            used >= GUEST && used & 0xffff == u64::from(parent >> 16)
        })
    }

    /// 第 `block` 段上的牌都收掉
    pub fn clear_block(&self, block: usize) {
        (block * BLOCK..(block + 1) * BLOCK).for_each(|index| self.show(index, Card::default()));
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::sync::Arc;

    /// 窗口表第 `index` 格的牌上写着句柄的那个字
    pub(crate) fn hwnd_of(index: usize) -> usize {
        CARDS + index * CARD + 1
    }

    /// 几张窗口表合用的一块
    pub(crate) fn shared() -> &'static [AtomicU64] {
        Box::leak((0..WORDS).map(|_| AtomicU64::new(0)).collect())
    }

    /// 锁着前台的进程销毁了前台窗口：前台还算它的；轮到的当过前台的，谁也不给。换了一扇以后不算了
    #[test]
    fn a_kept_front_may_be_for_nobody() {
        let desk = Desk::default();
        let says = |front| (desk.is_kept(front), desk.is_for_nobody(front));
        assert_eq!(says(0), (false, false));
        desk.keep_for_nobody(0x10021);
        assert_eq!(says(0x10021), (false, false), "没留下的");
        desk.keep_front(0x10021);
        assert_eq!((says(0x10021), says(0x20021)), ((true, false), (false, false)));
        desk.keep_for_nobody(0x20021);
        assert_eq!(says(0x10021), (true, false));
        desk.keep_for_nobody(0x10021);
        assert_eq!((says(0x10021), says(0x20021)), ((true, true), (false, false)));
        desk.keep_front(0x20021);
        assert_eq!((says(0x10021), says(0x20021)), ((false, false), (true, false)));
    }

    /// 只换程序自己放的一格：两份都换、别的都不动，看的人知道又写过了
    #[test]
    fn user_data_alone_is_shown_on_both_faces() {
        let words = shared();
        let desk = Desk::over(words).unwrap();
        let old = card(0x26, 7);
        desk.show(3, old);
        let times = desk.times(0);
        desk.show_user_data(3, 0x1234_5678_9abc_def0);
        let new = Card { user_data: 0x1234_5678_9abc_def0, ..old };
        assert_ne!(new, old);
        assert_eq!(desk.look(3), Some(new));
        assert_ne!(desk.times(0), times);
        // 单数的时候看的是第二份
        words[CARDS + 3 * CARD].fetch_add(1, Ordering::Relaxed);
        assert_eq!(desk.look(3), Some(new));
    }

    /// 前台锁的时间改得了，两个进程看到同一个数（two/fore.c 的 `time1`）
    #[test]
    fn the_lock_timeout_is_shared() {
        let words = shared();
        let (one, two) = (Desk::over(words).unwrap(), Desk::over(words).unwrap());
        one.busy(1_000);
        assert_eq!((two.lock_timeout(), two.may_take(5, 1_000)), (200_000, false));
        one.set_lock_timeout(0);
        assert_eq!((two.lock_timeout(), two.may_take(5, 1_000)), (0, true));
        one.lock(Some(1), 1_000);
        assert!(!two.may_take(5, 1_000), "锁着的还是不行");
        one.unlock();
        one.set_lock_timeout(u32::MAX);
        assert_eq!((two.lock_timeout(), two.may_take(5, 1_000 + LOCK_TIMEOUT)), (u32::MAX, false));
        one.start_over();
        assert_eq!(two.lock_timeout(), 200_000);
    }

    /// 前台那个进程没了、牌收掉了：说得出它生前在哪；前台换了、那一段又用起来了也不会认错
    #[test]
    fn a_front_window_whose_process_is_gone_is_remembered() {
        use crate::window::{WS_EX_TOPMOST, WS_VISIBLE};
        let desk = Desk::over(shared()).unwrap();
        let front = Card {
            owner: 0x24,
            ex_style: WS_EX_TOPMOST,
            style: WS_VISIBLE,
            z: desk.rise(),
            parent: 0,
            ..card(0x3_00a0, 1)
        };
        let index = index_of(front.hwnd.into()).unwrap();
        assert_eq!(block_of(front.hwnd.into()), Some(1));
        desk.show(index, front);
        desk.show(3, card(0x1_0026, 2));
        desk.bury(1);
        assert_eq!((desk.look(index), desk.gone(front.hwnd)), (None, None), "它不是前台");
        desk.show(index, front);
        desk.set_front(front.hwnd);
        desk.bury(0);
        assert_eq!((desk.gone(front.hwnd), desk.look(index)), (None, Some(front)), "没了的是别的进程");
        desk.bury(1);
        let left = Left { hwnd: front.hwnd, owner: 0x24, desktop: front.desktop, rank: (true, front.z) };
        assert_eq!(desk.gone(front.hwnd), Some(left));
        desk.bury(1);
        assert_eq!(desk.gone(front.hwnd), Some(left), "又收一回");
        desk.show(index, Card { hwnd: 0x4_00a0, ..front });
        assert_eq!((desk.gone(front.hwnd), desk.gone(0x4_00a0), desk.gone(0)), (Some(left), None, None));
        // 正销毁它、还没交出去就没了的：不知道在哪，照最上面的算
        desk.set_front(0x4_00a2);
        desk.bury(1);
        let unknown = desk.gone(0x4_00a2).unwrap();
        assert_eq!((unknown.owner, unknown.desktop, unknown.rank.0), (0, INPUT_DESKTOP, true));
        assert!(unknown.rank.1 > u64::MAX / 4);
    }

    /// 上一次开机记下的时刻比现在大很多：早就过了，不是「还没到」；只差一点点的是几个进程一起记，算刚刚
    #[test]
    fn moments_from_before_a_restart_are_long_past() {
        let desk = Desk::default();
        desk.busy(900_000_000);
        desk.front_changed(900_000_000);
        assert!(desk.may_take(5, 1_000));
        assert!(desk.front_for(1_000) > LOCK_TIMEOUT);
        assert!(!desk.may_take(5, 899_999_990) && !desk.may_take(5, 900_000_000 + LOCK_TIMEOUT - 1));
        assert_eq!((desk.front_for(899_999_990), desk.front_for(900_000_007)), (0, 7));
        assert!(desk.may_take(5, 900_000_000 + LOCK_TIMEOUT));
    }

    /// 写到哪一步停下（被换下去、被停住、被杀），读的人看到的都是整张的：第一份没写完的是旧的，写完了的是新的。接着写的（主人自己，
    /// 占到那一段的下一个进程）写完以后两份都是新的，中间哪一步停下也一样
    #[test]
    fn wherever_the_writer_stops_a_whole_card_is_read() {
        let (old, new, later) = (card(0x26, 1), card(0x1_0026, 2), card(0x2_0026, 3));
        let garbage = |words: &[AtomicU64], from: usize| {
            words[from..from + 5].iter().for_each(|word| word.store(0xbad, Ordering::Relaxed));
        };
        let first = hwnd_of(3);
        let second = first - 1 + SECOND;
        for stopped in ["第一份", "第二份"] {
            let words = shared();
            let desk = Desk::over(words).unwrap();
            desk.show(3, old);
            let seen = if stopped == "第一份" {
                words[first - 1].fetch_add(1, Ordering::Relaxed);
                garbage(words, first);
                old
            } else {
                desk.show(3, new);
                garbage(words, second);
                new
            };
            assert_eq!(desk.look(3), Some(seen), "{stopped}写到一半");
            let before = desk.times(0);
            // 写的正好一样也要写完
            desk.show(3, seen);
            assert_eq!((desk.look(3), desk.times(0)), (Some(seen), before + 1), "{stopped}");
            desk.show(3, later);
            words[first - 1].fetch_add(1, Ordering::Relaxed);
            assert_eq!(desk.look(3), Some(later), "第二份也是整的");
        }
    }

    /// 补第二份的时候读的人还看着第一份：先补齐、再请他们看第二份，不然补到一半他们就转过来了
    #[test]
    fn a_torn_second_face_is_mended_before_anyone_looks_at_it() {
        let words = shared();
        let desk = Desk::over(words).unwrap();
        for round in 0..200u32 {
            desk.show(5, card(0x2a, round as i32));
            words[hwnd_of(5) - 1 + SECOND].store(0xbad, Ordering::Relaxed);
            let reader = std::thread::spawn(move || {
                let desk = Desk::over(words).unwrap();
                (0..200).map(|_| desk.look(5)).collect::<Vec<_>>()
            });
            desk.show(5, card(0x2a, round as i32 + 1));
            for seen in reader.join().unwrap() {
                let side = seen.map(|card| card.window.right);
                assert_eq!(seen, side.map(|side| card(0x2a, side)));
                assert!(side.is_some_and(|side| (0..2).contains(&(side - round as i32))), "{seen:?}");
            }
        }
    }

    /// 前台在两个进程之间换：换的只有一个人赢；活动窗口要那边说了才有（two/fore.c 的 `deaf`：答 0）
    #[test]
    fn two_processes_share_one_front_window() {
        let words = shared();
        let (one, two) = (Desk::over(words).unwrap(), Desk::over(words).unwrap());
        assert!(one.has_cards() && !Desk::default().has_cards());
        assert_eq!((one.front(), one.set_front(0x20), two.front()), (0, 0, 0x20));
        one.tell_active(0x20, 0x24);
        assert_eq!((two.active(0x20), two.active(0xa0), two.active(0)), (0x24, 0, 0));
        assert!(two.change_front(0x20, 0xa0) && !one.change_front(0x20, 0x26));
        assert_eq!((one.front(), one.active(one.front())), (0xa0, 0));
        one.front_changed(1000);
        assert_eq!((two.front_for(1500), two.front_for(900)), (500, 0));
    }

    /// 谁许把前台拿走：从来没有输入的谁都许（`right1`）；有人许过以后只有许了的那个、一回（`allow`、`right5`）；锁着的谁都不许；
    /// 锁着它的进程没了就放开
    #[test]
    fn the_front_can_be_taken_only_when_allowed() {
        let desk = Desk::default();
        assert!(desk.may_take(8, 0) && desk.may_take(8, 5));
        desk.allow(8, 100);
        assert!(desk.may_take(8, 100) && !desk.may_take(12, 100));
        desk.allow(16, 100);
        assert!(!desk.may_take(8, 100) && !desk.may_take(8, 100 + LOCK_TIMEOUT - 1));
        assert!(desk.may_take(8, 100 + LOCK_TIMEOUT));
        desk.allow(ASFW_ANY, 100);
        assert!(desk.may_take(12, 100));
        desk.lock(Some(8), 100);
        assert!(!desk.may_take(12, 100) && !desk.may_take(12, 100 + LOCK_TIMEOUT));
        desk.unlock_for(12);
        assert!(!desk.may_take(12, 100));
        desk.unlock_for(8);
        assert!(desk.may_take(12, 100));
        desk.lock(None, 100);
        assert!(desk.may_take(12, 100));
    }

    /// 按了一下：收到的、发的换得成，别的不行；许过的是收到的那个才留着；锁着的谁也不行，按 Alt 放开（two/fore.c 的 `key*`）
    #[test]
    fn a_press_decides_who_may_take_the_front() {
        let desk = Desk::default();
        desk.pressed(8, 12, 5);
        assert_eq!([8, 12, 16].map(|process| desk.may_take(process, 6)), [true, true, false]);
        desk.allow(16, 6);
        desk.pressed(16, 16, 7);
        assert!(desk.may_take(16, 8) && !desk.may_take(8, 8));
        desk.pressed(8, 8, 9);
        assert!(!desk.may_take(16, 9));
        desk.allow(ASFW_ANY, 9);
        desk.pressed(8, 8, 10);
        assert!(!desk.may_take(16, 10));
        desk.lock(Some(8), 10);
        assert!(desk.locked() && !desk.may_take(8, 10));
        desk.unlock();
        assert!(!desk.locked() && desk.may_take(8, 10));
    }

    /// 给自己的一串不算「给别人的又有了」，夹着一回给别人的就算
    #[test]
    fn presses_for_others_are_told_from_ones_own() {
        let desk = Desk::default();
        assert_eq!(desk.pressed_elsewhere(8), 0);
        desk.pressed(8, 8, 1);
        desk.pressed(8, 8, 2);
        assert_eq!([8, 12].map(|process| desk.pressed_elsewhere(process)), [0, 2]);
        desk.pressed(12, 8, 3);
        assert_eq!([8, 12].map(|process| desk.pressed_elsewhere(process)), [3, 2]);
        desk.pressed(8, 8, 4);
        assert_eq!([8, 12].map(|process| desk.pressed_elsewhere(process)), [3, 4]);
    }

    /// 往上发的总在以前发的上面，往下发的总在下面，中间留着空
    #[test]
    fn later_risen_windows_are_higher_everywhere() {
        let words = shared();
        let (one, two) = (Desk::over(words).unwrap(), Desk::over(words).unwrap());
        let (a, b, c) = (one.rise(), two.rise(), one.sink());
        let d = two.sink();
        assert!(d < c && c < a && a + 1 < b);
    }

    fn card(hwnd: u32, side: i32) -> Card {
        let rect = |by: i32| Rect { left: -side, top: by, right: side, bottom: side + by };
        Card {
            hwnd,
            dpi_context: 0x22,
            scale: 2,
            thread: 0x8_0004,
            style: 0x94c0_0000,
            ex_style: 8,
            window: rect(1),
            client: rect(-2),
            parent: 0x22,
            owner: 0x24,
            z: 1 << 41,
            desktop: u64::MAX - 3,
            menu: 5,
            user_data: u64::MAX,
            instance: 0x1_4000_0000,
            last_popup: 0x26,
            message: true,
            ansi: false,
            mixed_host: true,
            cloaked: true,
            unframed: true,
        }
    }

    /// 写的什么读出来就是什么；收掉、越界的没有；上一个主人写到一半没了的，收掉以后照样能用
    #[test]
    fn a_card_reads_back_as_written() {
        let words = shared();
        let (one, two) = (Desk::over(words).unwrap(), Desk::over(words).unwrap());
        let last = BLOCKS * BLOCK - 1;
        for index in [0, BLOCK, last] {
            assert_eq!(two.look(index), None);
            one.show(index, card(0x20, 7));
            assert_eq!(two.look(index), Some(card(0x20, 7)));
        }
        let other = Card { message: false, ansi: true, ..card(0x9_0022, 1) };
        one.show(last, other);
        assert_eq!(two.look(last), Some(other));
        one.show(last + 1, other);
        assert_eq!(two.look(last + 1), None);
        words[CARDS + BLOCK * CARD].fetch_or(1, Ordering::Relaxed);
        two.clear_block(1);
        assert_eq!(two.look(BLOCK), None);
        two.show(BLOCK, other);
        assert_eq!((one.look(BLOCK), one.look(0)), (Some(other), Some(card(0x20, 7))));
        // 没有牌的（别的进程看不见的）什么也不记
        let alone = Desk::default();
        alone.show(0, other);
        assert_eq!(alone.look(0), None);
    }

    /// 一边写一边读，读到的总是整张的，一回也不说没有（真 Windows 2025 的 two/order.c 的 `busy`：0 回）
    #[test]
    fn a_card_is_never_half_of_two() {
        let words = shared();
        let stop = Arc::new(AtomicU64::new(0));
        let ends = stop.clone();
        let writer = std::thread::spawn(move || {
            let desk = Desk::over(words).unwrap();
            let mut side = 0;
            while ends.load(Ordering::Relaxed) != 1 {
                side = (side + 1) % 1000;
                desk.show(3, card(0x26 + side as u32, side));
                ends.store(2, Ordering::Relaxed);
            }
        });
        let desk = Desk::over(words).unwrap();
        while stop.load(Ordering::Relaxed) == 0 {
            std::thread::yield_now();
        }
        let missed = (0..1_000_000).filter(|_| match desk.look(3) {
            Some(found) => {
                assert_eq!(found, card(found.hwnd, found.window.right));
                false
            }
            None => true,
        });
        let missed = missed.count();
        while stop.swap(1, Ordering::Relaxed) != 1 || !writer.is_finished() {
            std::thread::yield_now();
        }
        writer.join().unwrap();
        assert_eq!(missed, 0);
    }
}
