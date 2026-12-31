// SPDX-License-Identifier: LGPL-2.1-or-later
//! ALPC 端口：一个有名字的监听口，客户连上来，两头互相递信、等答复（NtAlpcCreatePort 这一族）。
//!
//! 微软没有公开文档。结构和常数的名字照 Wine 的 winternl.h（LGPL），行为全照真 Windows 的答案：
//! `tools/nt-answers/twenty/alpc.c`、`alpc2.c`、`alpc3.c`、`alpc4.c`（题目名写在规则旁边）。
//!
//! - 客户写来的都进监听口的信箱，按连接分的通信口只用来写信，收不到东西（`on server port`）；
//! - 一封要答的信有个号码，两头轮流：轮到谁谁才能答、接着说（`client pushes its own`）；
//! - 有 [`QUIET`] 的口每来一封信加一次触发、等到一次用掉一次，和收没收无关（alpc4.c 的 `after reading`），就是一个信号量；
//!   没有的一直算触发着；
//! - 关最后一个句柄才算走（[`Port`] 掉了）。正等着的线程只拿着 [`End`]，不碍着关。
//!
//! 只做了同一个进程里的：别的进程按名字找不到。

use crate::security::Secured;
use crate::{Semaphore, Status};
use std::collections::{BTreeMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

/// 信头多长（PORT_MESSAGE）
pub const HEAD: usize = 40;
/// 没给属性的口，一封信连头最多多长（`longest, client 0`）
pub const USUAL_MOST: usize = 512;
/// 建出来的句柄的权限（`object`）
pub const ALPC_PORT_ALL_ACCESS: u32 = 0x1F_0001;

/// 口的标志：许服务那头扮成自己
pub const LETS_IMPERSONATE: u32 = 0x1_0000;
/// 许对方先开口。监听口总有，通信口没有
pub const TAKES_REQUESTS: u32 = 0x2_0000;
/// 空着时收信马上答 C0000001，有信才算触发
pub const QUIET: u32 = 0x4_0000;
/// 收得了句柄
pub const TAKES_HANDLES: u32 = 0x8_0000;
/// 留得下来的标志，别的丢掉（alpc2.c 的 `listener 00000001` 起）
const KEPT: u32 = 0x3EF_0000;
/// 给了就答 C000000D
const REFUSED_FLAG: u32 = 0x10_0000;

/// 发信的标志：带号码是答复，不带是不用答的
pub const ANSWER: u32 = 0x1_0000;
/// 答复带着它：答成功，什么也没发生（`reply 80000000`）
const NOTHING_HAPPENS: u32 = 0x8000_0000;

/// 信的种类。要答的带 0x2000
const REQUEST: u16 = 0x2001;
const REPLY: u16 = 2;
const DATAGRAM: u16 = 3;
const PORT_CLOSED: u16 = 5;
const CONNECTION_REQUEST: u16 = 0x200A;
const CONNECTION_REPLY: u16 = 0xB;
const CANCELED: u16 = 0xC;

/// 哪一头
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Side {
    Client = 0,
    Server = 1,
}

impl Side {
    fn other(self) -> Side {
        match self {
            Side::Client => Side::Server,
            Side::Server => Side::Client,
        }
    }
}

/// 一个口是干什么的。后两种带着是哪条连接
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Role {
    Listener,
    Client(u32),
    Server(u32),
}

/// 建口、连、接时给的那几样
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shape {
    flags: u32,
    /// 一封信连头最多多长
    most: usize,
    /// 收得了哪几种句柄
    kinds: u32,
    /// 许对方扮到什么程度（SECURITY_IMPERSONATION_LEVEL）
    level: u32,
    /// 令牌连的时候就定下（SECURITY_STATIC_TRACKING）。没定的要看寄信那一刻的，只有坐着等答复的人看得到：
    /// 别的信上不带号码牌，也扮不成（alpc5.c 的 `badge …`、`waiting …`）
    fixed: bool,
}

impl Default for Shape {
    fn default() -> Shape {
        Shape { flags: 0, most: USUAL_MOST, kinds: 0, level: 0, fixed: false }
    }
}

impl Shape {
    /// 没给属性就来连的客户：许扮，可是只扮得到匿名（`waiting 4`）
    pub fn of_silent_client() -> Shape {
        Shape { flags: LETS_IMPERSONATE, ..Shape::default() }
    }

    /// 最大长度要装得下信头、不超过两个字节说得出的（`create max …`）
    pub fn new(flags: u32, most: u64, kinds: u32, level: u32, fixed: bool) -> Result<Shape, Status> {
        if flags & REFUSED_FLAG != 0 || !(HEAD as u64..=0xffff).contains(&most) {
            return Err(Status::INVALID_PARAMETER);
        }
        Ok(Shape { flags: flags & KEPT, most: most as usize, kinds, level, fixed })
    }
}

/// 要寄的一封。`T` 是跟着寄的句柄（在 Mac 那半是对象和权限）
#[derive(Debug)]
pub struct Outgoing<T> {
    /// 接着哪一封说的，0 是新的
    pub id: u32,
    pub data: Vec<u8>,
    /// 进程号、线程号
    pub from: (u32, u32),
    /// 寄信人放的记号，答复来时还给他（`send marked`）
    pub mark: Option<u64>,
    /// 寄信人的令牌：令牌号、登录号、改过几回
    pub token: [u64; 3],
    /// 现在几点（1601 年起的 100 纳秒）：连上、接下时记成口什么时候建的
    pub now: u64,
    /// 句柄，和它是哪一种（对方要收得了这一种）
    pub thing: Option<(T, u32)>,
    pub proof: Option<Proof>,
}

/// 「安全」附件：寄信人把自己此刻的身份附在这封信上，收信的不管从哪个口都扮得上（alpc6.c）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Proof {
    /// 扮到哪一级；没说的照口的
    pub level: Option<u32>,
    /// 收信的要拿到一个号，不然看到的是 -1
    pub named: bool,
}

/// 收到的一封
#[derive(Debug, PartialEq, Eq)]
pub struct Letter<T> {
    pub kind: u16,
    pub id: u32,
    pub call: u32,
    pub from: (u32, u32),
    pub data: Vec<u8>,
    /// 接的时候给的、收信人自己放的记号、这条连接的第几封。连接请求上没有（`connect carries`）
    pub context: Option<(u64, u64, u32)>,
    pub token: Option<[u64; 3]>,
    pub thing: Option<T>,
    /// 「安全」附件里的号
    pub proof: Option<u64>,
    /// 哪条连接，0 是监听口写给自己的
    link: u32,
}

/// 收信的结果
#[derive(Debug, PartialEq, Eq)]
pub enum Received<T> {
    Nothing,
    Letter(Letter<T>),
    /// 地方不够，信还在；连头要这么多
    NeedsRoom(usize),
}

/// 同步寄信、同步连的人坐在这里等答复
#[derive(Debug)]
pub struct Seat<T>(Mutex<Option<Result<Letter<T>, Status>>>);

impl<T> Default for Seat<T> {
    fn default() -> Seat<T> {
        Seat(Mutex::new(None))
    }
}

impl<T> Seat<T> {
    /// 等到了没有。答复只给一回
    pub fn take(&self) -> Option<Result<Letter<T>, Status>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).take()
    }
    fn give(&self, answer: Result<Letter<T>, Status>) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = Some(answer);
    }
}

/// 一封要答的信现在怎样
struct Open<T> {
    link: u32,
    /// 最近一封的叫号、寄信人：答复、答应抄这个叫号，退回去的两样都抄（alpc.c 的 `answered`、`receive after`）
    call: u32,
    from: (u32, u32),
    /// 轮到谁说
    turn: Side,
    /// 另一头坐着等的
    seat: Option<Arc<Seat<T>>>,
    /// 两头各自放的记号
    marks: [u64; 2],
    sequence: u32,
    /// 看得到寄信人的令牌（[`Shape::fixed`]）
    badge: bool,
    /// 附着身份的，扮到哪一级
    proof: Option<u32>,
    /// 连接请求
    connects: bool,
    /// 还在信箱里，没人收走
    queued: bool,
    /// 收走以后，等答复的人不等了、走了：再答是 C0000703（`reply anyway`）
    gone: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    Asked,
    Refused,
    Joined,
}

struct Link<T> {
    stage: Stage,
    client: Weak<End<T>>,
    /// 客户的信箱
    mail: VecDeque<Letter<T>>,
    /// 客户那个口、服务那头通信口的样子
    shapes: [Shape; 2],
    /// 两头的口上记着的：客户是自己的句柄，服务是接的时候给的
    contexts: [u64; 2],
    /// 下一封是第几封，从 1 起
    sequence: u32,
    /// 连的时候客户的令牌，两头的口什么时候建的：走了的那封信里要（`goodbye carries`）
    token: Option<[u64; 3]>,
    born: [u64; 2],
    /// 断开了、关了
    left: [bool; 2],
    closed: [bool; 2],
}

struct State<T> {
    listening: bool,
    listener: Weak<End<T>>,
    mail: VecDeque<Letter<T>>,
    links: BTreeMap<u32, Link<T>>,
    open: BTreeMap<u32, Open<T>>,
    next: u32,
}

/// 一个监听口和连着它的
struct Exchange<T> {
    state: Mutex<State<T>>,
}

/// 口的一头。等着收信的拿着它
pub struct End<T> {
    exchange: Arc<Exchange<T>>,
    role: Role,
    shape: Shape,
    /// 有 [`QUIET`] 的：每来一封信放一个
    bell: Option<Arc<Semaphore>>,
    closed: AtomicBool,
    /// 客户的句柄（`client context is its handle`）
    handle: AtomicU64,
}

/// 句柄指着的口。最后一个句柄关了它就掉，这一头就算走了
pub struct Port<T> {
    end: Arc<End<T>>,
    pub(crate) security: Secured,
}

impl<T> Drop for Port<T> {
    fn drop(&mut self) {
        self.end.close();
    }
}

impl<T> Port<T> {
    pub fn new(end: Arc<End<T>>) -> Port<T> {
        Port { end, security: Secured::default() }
    }
    pub fn end(&self) -> &Arc<End<T>> {
        &self.end
    }
}

/// 放开锁以后要叫醒的
enum Wake<T> {
    End(Arc<End<T>>),
    Seat(Arc<Seat<T>>),
}

fn ring<T>(wakes: Vec<Wake<T>>) {
    for wake in wakes {
        match wake {
            Wake::End(end) => {
                if let Some(bell) = &end.bell {
                    // 二十亿封没人等的信才会放不下
                    let _ = bell.release(1);
                }
                crate::wait::changed_at(crate::wait::key_of(&*end));
            }
            Wake::Seat(seat) => crate::wait::changed_at(crate::wait::key_of(&*seat)),
        }
    }
}

/// 信、连接的号码：整个进程里不重
fn number() -> u32 {
    static NEXT: AtomicU32 = AtomicU32::new(1);
    loop {
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        if n != 0 {
            return n;
        }
    }
}

impl Proof {
    /// 收信的看到的号
    fn shown(self, link: u32) -> u64 {
        if self.named {
            u64::from(link)
        } else {
            u64::MAX
        }
    }
}

impl<T> Letter<T> {
    /// 寄信人不要了：里头的东西没了，在信箱里的次序不变
    fn cancel(&mut self) {
        self.kind = CANCELED;
        self.data = Vec::new();
        self.token = None;
        self.thing = None;
        self.proof = None;
    }
}

impl<T> Open<T> {
    /// 等着答复的 `side` 等不来了，退给他的那封
    fn back(&self, id: u32, side: Side) -> Letter<T> {
        Letter {
            kind: CANCELED,
            id,
            call: self.call,
            from: self.from,
            data: Vec::new(),
            context: Some((0, self.marks[side as usize], self.sequence)),
            token: None,
            thing: None,
            proof: None,
            link: self.link,
        }
    }
}

impl<T> State<T> {
    /// 给 `side` 那头寄一封
    fn deliver(&mut self, side: Side, letter: Letter<T>, wakes: &mut Vec<Wake<T>>) {
        let to = match (side, self.links.get_mut(&letter.link)) {
            (Side::Client, Some(link)) => {
                link.mail.push_back(letter);
                link.client.upgrade()
            }
            (Side::Client, None) if letter.link != 0 => None,
            _ => {
                self.mail.push_back(letter);
                self.listener.upgrade()
            }
        };
        wakes.extend(to.map(Wake::End));
    }

    /// 等答复的坐着就交到手里，不然进信箱
    fn hand(&mut self, seat: Option<Arc<Seat<T>>>, side: Side, letter: Letter<T>, wakes: &mut Vec<Wake<T>>) {
        match seat {
            Some(seat) => {
                seat.give(Ok(letter));
                wakes.push(Wake::Seat(seat));
            }
            None => self.deliver(side, letter, wakes),
        }
    }

    /// 还排着的那封原位变成「取消了」：里头的东西没了，次序不变（`after unheard`）
    fn cancel_in_place(&mut self, id: u32, link: u32, side: Side) {
        let mail = match (side, self.links.get_mut(&link)) {
            (Side::Client, Some(link)) => &mut link.mail,
            _ => &mut self.mail,
        };
        if let Some(letter) = mail.iter_mut().find(|letter| letter.id == id) {
            letter.cancel();
        }
    }

    /// 这条连接里 `side` 在等答复的那些：先是还排着没人收的，再是收走了没答的
    fn waited_for(&self, link: u32, side: Side) -> Vec<u32> {
        let one = |queued: bool| {
            let mine = move |o: &Open<T>| o.link == link && o.turn == side.other() && o.queued == queued && !o.gone;
            self.open.iter().filter(move |(_, o)| mine(o)).map(|(&id, _)| id)
        };
        one(true).chain(one(false)).collect()
    }

    /// `side` 在等、对方不会再答了的那些，退回给他：先是还排着没人收的，再是收走了没答的（alpc3.c 的 `back`）。
    /// `taken_out` 是把排着的从对方信箱里拿掉
    fn send_back(&mut self, link: u32, side: Side, wakes: &mut Vec<Wake<T>>) {
        for id in self.waited_for(link, side) {
            self.send_one_back(id, side, wakes);
        }
    }

    /// 坐着等的人答 C0000701，不等的进他的信箱
    fn send_one_back(&mut self, id: u32, side: Side, wakes: &mut Vec<Wake<T>>) {
        let Some(open) = self.open.remove(&id) else { return };
        if open.queued {
            let mail = match (side.other(), self.links.get_mut(&open.link)) {
                (Side::Client, Some(link)) => &mut link.mail,
                _ => &mut self.mail,
            };
            mail.retain(|letter| letter.id != id);
        }
        match &open.seat {
            Some(seat) => {
                seat.give(Err(Status::MESSAGE_LOST));
                wakes.push(Wake::Seat(Arc::clone(seat)));
            }
            None => self.deliver(side, open.back(id, side), wakes),
        }
    }

    /// 两头都关了的连接，什么也不剩
    fn forget_if_over(&mut self, n: u32) {
        if self.links.get(&n).is_some_and(|link| link.closed == [true, true]) {
            self.links.remove(&n);
            self.open.retain(|_, open| open.link != n);
            self.mail.retain(|letter| letter.link != n);
        }
    }
}

impl<T> End<T> {
    fn made(exchange: Arc<Exchange<T>>, role: Role, shape: Shape) -> Arc<End<T>> {
        // 通信口什么时候都算触发着（alpc4.c 的 `server side has none`）
        let quiet = shape.flags & QUIET != 0 && !matches!(role, Role::Server(_));
        Arc::new(End {
            exchange,
            role,
            shape,
            bell: quiet.then(|| Semaphore::new(0, i32::MAX).ok().map(Arc::new)).flatten(),
            closed: AtomicBool::new(false),
            handle: AtomicU64::new(0),
        })
    }

    /// 建监听口
    pub fn listen(shape: Shape) -> Arc<End<T>> {
        let state = State {
            listening: true,
            listener: Weak::new(),
            mail: VecDeque::new(),
            links: BTreeMap::new(),
            open: BTreeMap::new(),
            next: 1,
        };
        let exchange = Arc::new(Exchange { state: Mutex::new(state) });
        let shape = Shape { flags: shape.flags | TAKES_REQUESTS, ..shape };
        let end = End::made(Arc::clone(&exchange), Role::Listener, shape);
        exchange.lock().listener = Arc::downgrade(&end);
        end
    }

    /// 有信才触发的，等的是它；没有的一直算触发着
    pub fn bell(&self) -> Option<&Arc<Semaphore>> {
        self.bell.as_ref()
    }
    /// 空着时收信不等，马上答 C0000001
    pub fn is_quiet(&self) -> bool {
        self.shape.flags & QUIET != 0 && !matches!(self.role, Role::Server(_))
    }
    /// 句柄都关了
    pub fn is_closed(&self) -> bool {
        self.closed.load(Ordering::Acquire)
    }
    pub fn is_listener(&self) -> bool {
        self.role == Role::Listener
    }
    /// 客户的口放进了句柄表
    pub fn now_is(&self, handle: u64) {
        self.handle.store(handle, Ordering::Release);
        if let Role::Client(n) = self.role {
            if let Some(link) = self.exchange.lock().links.get_mut(&n) {
                link.contexts[Side::Client as usize] = handle;
            }
        }
    }

    /// 标志、下一封是第几封（只有客户那头数）、记着的（NtAlpcQueryInformation 第 0 类）
    pub fn basic(&self) -> (u32, u32, u64) {
        let state = self.exchange.lock();
        let (sequence, context) = match self.role {
            Role::Listener => (0, 0),
            Role::Client(n) => {
                (state.links.get(&n).map_or(0, |link| link.sequence), self.handle.load(Ordering::Acquire))
            }
            Role::Server(n) => (0, state.links.get(&n).map_or(0, |link| link.contexts[Side::Server as usize])),
        };
        (self.shape.flags, sequence, context)
    }

    /// 寄一封。`seat` 是坐着等答复的；不等的，答复以后进信箱
    pub fn send(&self, flags: u32, out: Outgoing<T>, seat: Option<&Arc<Seat<T>>>) -> Result<u32, Status> {
        let mut wakes = Vec::new();
        let sent = self.exchange.lock().send(self, flags, out, seat, &mut wakes);
        ring(wakes);
        sent
    }

    /// 收一封，最多装得下 `room` 个字节（连头）
    pub fn receive(&self, room: usize) -> Result<Received<T>, Status> {
        let mut state = self.exchange.lock();
        let State { mail, links, open, .. } = &mut *state;
        let (mail, side) = match self.role {
            Role::Listener => (mail, Side::Server),
            Role::Server(_) => return Ok(Received::Nothing),
            Role::Client(n) => {
                let Some(link) = links.get_mut(&n) else { return Ok(Received::Nothing) };
                if link.stage == Stage::Refused {
                    return Err(Status::PORT_CONNECTION_REFUSED);
                }
                (&mut link.mail, Side::Client)
            }
        };
        let Some(first) = mail.front() else { return Ok(Received::Nothing) };
        let need = HEAD + first.data.len();
        if need > room {
            return Ok(Received::NeedsRoom(need));
        }
        let Some(mut letter) = mail.pop_front() else { return Ok(Received::Nothing) };
        if let Some(open) = open.get_mut(&letter.id) {
            open.queued = false;
        }
        let owner = links.get(&letter.link).map_or(0, |link| link.contexts[side as usize]);
        if let Some(context) = &mut letter.context {
            context.0 = owner;
        }
        Ok(Received::Letter(letter))
    }

    /// 坐着等的到时候了：还没人收走的原位变成「取消了」，收走了的记着，那边再答就是 C0000703。
    /// 正好这时来了答复的，答它
    pub fn give_up(&self, id: u32, seat: &Seat<T>) -> Option<Result<Letter<T>, Status>> {
        let mut state = self.exchange.lock();
        if let Some(answer) = seat.take() {
            return Some(answer);
        }
        let open = state.open.get_mut(&id)?;
        open.seat = None;
        let (link, turn, queued, connects) = (open.link, open.turn, open.queued, open.connects);
        open.gone = true;
        if queued {
            state.cancel_in_place(id, link, turn);
        }
        if queued || connects {
            state.open.remove(&id);
        }
        None
    }

    /// 连这个监听口：答客户那一头和请求的号码。同步连的坐在 `seat` 上等
    pub fn connect(
        &self,
        shape: Shape,
        out: Outgoing<T>,
        seat: Option<&Arc<Seat<T>>>,
    ) -> Result<(Arc<End<T>>, u32), Status> {
        let mut wakes = Vec::new();
        let made = {
            let mut state = self.exchange.lock();
            if !state.listening || !self.is_listener() {
                return Err(Status::OBJECT_NAME_NOT_FOUND);
            }
            if HEAD + out.data.len() > shape.most.min(self.shape.most) {
                return Err(Status::PORT_MESSAGE_TOO_LONG);
            }
            let n = state.next;
            state.next += 1;
            let badge = shape.fixed || seat.is_some();
            let end = End::made(Arc::clone(&self.exchange), Role::Client(n), shape);
            state.links.insert(
                n,
                Link {
                    stage: Stage::Asked,
                    client: Arc::downgrade(&end),
                    mail: VecDeque::new(),
                    shapes: [shape, Shape::default()],
                    contexts: [0, 0],
                    sequence: 1,
                    token: shape.fixed.then_some(out.token),
                    born: [out.now, 0],
                    left: [false, false],
                    closed: [false, false],
                },
            );
            let (id, call) = (number(), number());
            let marks = [out.mark.unwrap_or(0), 0];
            let open = Open {
                link: n,
                call,
                from: out.from,
                turn: Side::Server,
                seat: seat.cloned(),
                marks,
                sequence: 1,
                badge,
                proof: out.proof.map(|proof| proof.level.unwrap_or(shape.level)),
                connects: true,
                queued: true,
                gone: false,
            };
            state.open.insert(id, open);
            let letter = Letter {
                kind: CONNECTION_REQUEST,
                id,
                call,
                from: out.from,
                data: out.data,
                context: None,
                token: badge.then_some(out.token),
                thing: None,
                proof: out.proof.map(|proof| proof.shown(n)),
                link: n,
            };
            state.deliver(Side::Server, letter, &mut wakes);
            (end, id)
        };
        ring(wakes);
        Ok(made)
    }

    /// 接、不接一个连接请求（`out.id` 是它的号码）。接了的答服务那头的通信口
    pub fn accept(
        &self,
        yes: bool,
        shape: Shape,
        context: u64,
        out: Outgoing<T>,
    ) -> Result<Option<Arc<End<T>>>, Status> {
        if !self.is_listener() {
            return Err(Status::INVALID_PORT_HANDLE);
        }
        let mut wakes = Vec::new();
        let made = self.exchange.lock().accept(self, yes, shape, context, out, &mut wakes);
        ring(wakes);
        made
    }

    /// 断开（NtAlpcDisconnectPort）：只认 0、1（`disconnect 2`），断过了再断 C0000037（`again`）。对方不会收到什么
    pub fn disconnect(&self, flags: u32) -> Result<(), Status> {
        if flags & !1 != 0 {
            return Err(Status::INVALID_PARAMETER);
        }
        let mut wakes = Vec::new();
        let done = {
            let mut state = self.exchange.lock();
            match self.role {
                // 客户再发 C0000037（`listener hangs up`）
                Role::Listener if !state.listening => Err(Status::PORT_DISCONNECTED),
                Role::Listener => {
                    state.stop_listening(&mut wakes);
                    Ok(())
                }
                Role::Client(n) => state.leave(n, Side::Client, true, &mut wakes),
                Role::Server(n) => state.leave(n, Side::Server, true, &mut wakes),
            }
        };
        ring(wakes);
        done
    }

    /// 最后一个句柄关了
    fn close(&self) {
        self.closed.store(true, Ordering::Release);
        let mut wakes = Vec::new();
        self.exchange.lock().close(self.role, &mut wakes);
        ring(wakes);
        // 还在这个口上等着收信的
        crate::wait::changed_at(crate::wait::key_of(self));
    }

    /// 能不能扮成写这封信的客户、扮到哪一级：要从通信口叫、客户许了（alpc5.c 的 `flag …`）。
    /// 监听口自己带着 [`LETS_IMPERSONATE`] 的，从它叫也答成功，可是什么也没扮上（`open listener …`）。
    /// 信上附着身份的，哪个口、什么标志都行（alpc6.c）
    pub fn may_impersonate(&self, id: u32) -> Result<Option<u32>, Status> {
        let state = self.exchange.lock();
        let open = state.open.get(&id).ok_or(Status::INVALID_MESSAGE)?;
        if let Some(level) = open.proof.filter(|_| matches!(self.role, Role::Listener | Role::Server(_))) {
            return Ok(Some(level));
        }
        if self.is_listener() {
            return if self.shape.flags & LETS_IMPERSONATE != 0 { Ok(None) } else { Err(Status::ACCESS_DENIED) };
        }
        let client = state.links.get(&open.link).map(|link| link.shapes[Side::Client as usize]);
        let allowed = client.filter(|shape| shape.flags & LETS_IMPERSONATE != 0 && open.badge);
        allowed
            .filter(|_| self.role == Role::Server(open.link))
            .map(|shape| Some(shape.level))
            .ok_or(Status::ACCESS_DENIED)
    }
}

impl<T> Exchange<T> {
    // 持锁时只挪信、改记录，不叫醒谁
    fn lock(&self) -> MutexGuard<'_, State<T>> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl<T> State<T> {
    fn send(
        &mut self,
        end: &End<T>,
        flags: u32,
        out: Outgoing<T>,
        seat: Option<&Arc<Seat<T>>>,
        wakes: &mut Vec<Wake<T>>,
    ) -> Result<u32, Status> {
        let (side, own) = match end.role {
            Role::Listener => (Side::Server, None),
            Role::Client(n) => (Side::Client, Some(n)),
            Role::Server(n) => (Side::Server, Some(n)),
        };
        let listener = self.listener.upgrade().map_or(end.shape.most, |listener| listener.shape.most);
        if HEAD + out.data.len() > end.shape.most.min(listener) {
            return Err(Status::PORT_MESSAGE_TOO_LONG);
        }
        if let Role::Client(n) = end.role {
            let link = self.links.get(&n).ok_or(Status::PORT_DISCONNECTED)?;
            match link.stage {
                Stage::Refused => return Err(Status::PORT_CONNECTION_REFUSED),
                Stage::Asked => return Err(Status::LPC_REQUESTS_NOT_ALLOWED),
                Stage::Joined => {}
            }
            if link.left != [false, false] || !self.listening {
                return Err(Status::PORT_DISCONNECTED);
            }
        }
        if out.id != 0 {
            return self.go_on(side, own, flags, out, seat, wakes);
        }
        if let Role::Server(n) = end.role {
            let link = self.links.get(&n).ok_or(Status::PORT_DISCONNECTED)?;
            if link.left != [false, false] {
                return Err(Status::PORT_DISCONNECTED);
            }
            // 客户没说收，服务那头不能先开口（alpc2.c 的 `down`）
            if link.shapes[Side::Client as usize].flags & TAKES_REQUESTS == 0 {
                return Err(Status::LPC_REQUESTS_NOT_ALLOWED);
            }
        }
        let (id, call) = (number(), number());
        let n = own.unwrap_or(0);
        let to = if own.is_some() { side.other() } else { Side::Server };
        let sequence = self.links.get_mut(&n).map_or(0, |link| {
            link.sequence += 1;
            link.sequence - 1
        });
        let mut marks = [0, 0];
        marks[side as usize] = out.mark.unwrap_or(0);
        let kind = if flags & ANSWER != 0 { DATAGRAM } else { REQUEST };
        let badge = self.shows_badge(n, side, seat);
        if kind == REQUEST {
            let open = Open {
                link: n,
                call,
                from: out.from,
                turn: to,
                seat: seat.cloned(),
                marks,
                sequence,
                badge,
                proof: out.proof.map(|proof| proof.level.unwrap_or(end.shape.level)),
                connects: false,
                queued: true,
                gone: false,
            };
            self.open.insert(id, open);
        }
        // 写给自己的，记号也是自己的
        let shown = if own.is_some() { marks[to as usize] } else { 0 };
        let letter = self.letter(kind, (id, call), n, to, shown, sequence, badge, out);
        self.deliver(to, letter, wakes);
        Ok(id)
    }

    /// 这封信上看不看得到寄信人的令牌。监听口写给自己的看得到
    fn shows_badge(&self, n: u32, side: Side, seat: Option<&Arc<Seat<T>>>) -> bool {
        side == Side::Server || seat.is_some() || self.links.get(&n).is_some_and(|link| link.shapes[0].fixed)
    }

    /// 装一封。服务那头收的带寄信人的令牌（alpc4.c 的 `token …`），客户收的没有；句柄要收的那个口收得了才带上
    #[allow(clippy::too_many_arguments)]
    fn letter(
        &self,
        kind: u16,
        (id, call): (u32, u32),
        n: u32,
        to: Side,
        mark: u64,
        sequence: u32,
        badge: bool,
        out: Outgoing<T>,
    ) -> Letter<T> {
        let shape = self.links.get(&n).map(|link| link.shapes[to as usize]);
        let takes = |kind: u32| shape.is_some_and(|s| s.flags & TAKES_HANDLES != 0 && s.kinds & kind != 0);
        Letter {
            kind,
            id,
            call,
            from: out.from,
            data: out.data,
            context: Some((0, mark, sequence)),
            token: (to == Side::Server && badge).then_some(out.token),
            thing: out.thing.filter(|&(_, kind)| takes(kind)).map(|(thing, _)| thing),
            // 客户收的没问过
            proof: out.proof.filter(|_| to == Side::Server).map(|proof| proof.shown(n)),
            link: n,
        }
    }

    /// 答一封、或者同一个号码接着说
    fn go_on(
        &mut self,
        side: Side,
        own: Option<u32>,
        flags: u32,
        out: Outgoing<T>,
        seat: Option<&Arc<Seat<T>>>,
        wakes: &mut Vec<Wake<T>>,
    ) -> Result<u32, Status> {
        let id = out.id;
        let badge = self.open.get(&id).is_some_and(|open| self.shows_badge(open.link, side, seat));
        let level = own.and_then(|n| self.links.get(&n)).map_or(0, |link| link.shapes[side as usize].level);
        let open = self.open.get_mut(&id).filter(|open| !open.connects).ok_or(Status::INVALID_MESSAGE)?;
        // 别的连接的、没轮到自己的（`reply on the other one's port`、`answers its own`）
        if own.is_some_and(|n| n != open.link) {
            return Err(Status::ACCESS_DENIED);
        }
        if open.gone {
            self.open.remove(&id);
            return Err(Status::REQUEST_CANCELED);
        }
        if open.turn != side {
            return Err(Status::ACCESS_DENIED);
        }
        let answers = flags & ANSWER != 0;
        if answers && flags & NOTHING_HAPPENS != 0 {
            return Ok(id);
        }
        if let Some(mark) = out.mark {
            open.marks[side as usize] = mark;
        }
        let to = side.other();
        let (n, mark, sequence) = (open.link, open.marks[to as usize], open.sequence);
        let waiting = std::mem::replace(&mut open.seat, seat.cloned());
        open.turn = to;
        open.badge = badge;
        open.proof = out.proof.map(|proof| proof.level.unwrap_or(level));
        open.queued = waiting.is_none();
        // 答复抄他那封的叫号，接着说的是新的（`partial`、`up`）
        let call = if answers { open.call } else { number() };
        (open.call, open.from) = (call, out.from);
        if answers {
            self.open.remove(&id);
        }
        let letter = self.letter(if answers { REPLY } else { REQUEST }, (id, call), n, to, mark, sequence, badge, out);
        self.hand(waiting, to, letter, wakes);
        Ok(id)
    }

    fn accept(
        &mut self,
        listener: &End<T>,
        yes: bool,
        shape: Shape,
        context: u64,
        out: Outgoing<T>,
        wakes: &mut Vec<Wake<T>>,
    ) -> Result<Option<Arc<End<T>>>, Status> {
        // 没有号码的、不是连接请求的（`accept nobody`、`accept a request`）；认不得的、答过的（`accept twice`）
        if out.id == 0 {
            return Err(Status::REPLY_MESSAGE_MISMATCH);
        }
        match self.open.get(&out.id) {
            None => return Err(Status::INVALID_MESSAGE),
            Some(open) if !open.connects => return Err(Status::REPLY_MESSAGE_MISMATCH),
            Some(_) => {}
        }
        let id = out.id;
        let Some(open) = self.open.remove(&id) else { return Err(Status::INVALID_MESSAGE) };
        let n = open.link;
        let link = self.links.get_mut(&n).ok_or(Status::INVALID_MESSAGE)?;
        if !yes {
            link.stage = Stage::Refused;
            match open.seat {
                Some(seat) => {
                    seat.give(Err(Status::PORT_CONNECTION_REFUSED));
                    wakes.push(Wake::Seat(seat));
                }
                // 没有信，可是也触发一回（alpc4.c 的 `refused: 0 102`）
                None => wakes.extend(link.client.upgrade().map(Wake::End)),
            }
            return Ok(None);
        }
        // 通信口不留「许对方先开口」那一位（alpc2.c 的 `server 00020000`）
        let shape = Shape { flags: shape.flags & !TAKES_REQUESTS, ..shape };
        link.stage = Stage::Joined;
        link.shapes[Side::Server as usize] = shape;
        link.contexts[Side::Server as usize] = context;
        link.born[Side::Server as usize] = out.now;
        let end = End::made(Arc::clone(&listener.exchange), Role::Server(n), shape);
        let letter =
            self.letter(CONNECTION_REPLY, (id, open.call), n, Side::Client, open.marks[0], open.sequence, false, out);
        self.hand(open.seat, Side::Client, letter, wakes);
        Ok(Some(end))
    }

    /// `side` 这一头断开。`by_hand` 是自己叫断开的，不是关句柄
    fn leave(&mut self, n: u32, side: Side, by_hand: bool, wakes: &mut Vec<Wake<T>>) -> Result<(), Status> {
        let link = self.links.get_mut(&n).ok_or(Status::PORT_DISCONNECTED)?;
        if std::mem::replace(&mut link.left[side as usize], true) {
            return Err(Status::PORT_DISCONNECTED);
        }
        // 自己寄出去还没人收的，原位变成「取消了」，不用答的也是；答复照样留着（alpc5.c 的 `server gone`、`client gone`）
        let mail = match side {
            Side::Client => &mut self.mail,
            Side::Server => &mut link.mail,
        };
        for letter in mail.iter_mut().filter(|letter| letter.link == n) {
            if matches!(letter.kind, REQUEST | DATAGRAM | CONNECTION_REQUEST) {
                letter.cancel();
            }
        }
        if !by_hand {
            self.say_goodbye(n, side, wakes);
        }
        // 自己在等的：自己断开的退给自己，关了句柄的没处退；收走了的记着，对方再答是 C0000703
        for id in self.waited_for(n, side) {
            let Some(open) = self.open.get_mut(&id) else { continue };
            let back = open.back(id, side);
            if let Some(seat) = open.seat.take() {
                seat.give(Err(Status::PORT_DISCONNECTED));
                wakes.push(Wake::Seat(seat));
            } else if by_hand {
                self.deliver(side, back, wakes);
            }
            match self.open.get_mut(&id) {
                Some(open) if !open.queued && !open.connects => open.gone = true,
                _ => drop(self.open.remove(&id)),
            }
        }
        // 对方在等的，退给对方
        self.send_back(n, side.other(), wakes);
        if side == Side::Server {
            self.open.retain(|_, open| open.link != n);
        }
        Ok(())
    }

    /// 告诉对方这一头走了：通信口还在的、客户说过收的（`goodbye carries`、`server gone`）
    fn say_goodbye(&mut self, n: u32, side: Side, wakes: &mut Vec<Wake<T>>) {
        let Some(link) = self.links.get(&n) else { return };
        let takes = side == Side::Client || link.shapes[Side::Client as usize].flags & TAKES_REQUESTS != 0;
        if link.stage != Stage::Joined || link.left[side.other() as usize] || !takes {
            return;
        }
        let goodbye = Letter {
            kind: PORT_CLOSED,
            id: number(),
            call: number(),
            from: (0, 0),
            // 里头是走了的那个口什么时候建的，8 个字节
            data: link.born[side as usize].to_le_bytes().to_vec(),
            context: Some((0, 0, link.sequence)),
            token: link.token.filter(|_| side == Side::Client),
            thing: None,
            proof: None,
            link: n,
        };
        self.deliver(side.other(), goodbye, wakes);
    }

    fn close(&mut self, role: Role, wakes: &mut Vec<Wake<T>>) {
        let (n, side) = match role {
            Role::Listener => return self.stop_listening(wakes),
            Role::Client(n) => (n, Side::Client),
            Role::Server(n) => (n, Side::Server),
        };
        if self.leave(n, side, false, wakes).is_err() {
            // 早就自己断开了，告别还没说（alpc2.c 的 `disconnect 0`）
            self.say_goodbye(n, side, wakes);
        }
        let Some(link) = self.links.get_mut(&n) else { return };
        link.closed[side as usize] = true;
        // 连都没连上的，那一头本来就没有。排着的那封「取消了」要留给监听的（`changed their mind`）
        if link.stage != Stage::Joined {
            self.links.remove(&n);
            return;
        }
        if side == Side::Server {
            self.mail.retain(|letter| letter.link != n);
        }
        self.forget_if_over(n);
    }

    /// 监听口关了：没答的连接请求，坐着等的 C0000701，不等的退一封（alpc3.c 的 `listener closed on me`、`and later`）；
    /// 已经连上的还能从通信口答
    fn stop_listening(&mut self, wakes: &mut Vec<Wake<T>>) {
        self.listening = false;
        let mut links: Vec<u32> = self.links.keys().copied().collect();
        links.sort_unstable();
        for n in links {
            for id in self.waited_for(n, Side::Client) {
                if self.open.get(&id).is_some_and(|open| open.queued || open.connects) {
                    self.send_one_back(id, Side::Client, wakes);
                }
            }
        }
        self.mail.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shape(flags: u32) -> Shape {
        Shape::new(flags, 0x400, 0, 2, true).unwrap()
    }
    fn out(id: u32, text: &str) -> Outgoing<u32> {
        Outgoing { id, data: text.into(), from: (1, 2), mark: None, token: [7, 8, 9], now: 5, thing: None, proof: None }
    }
    fn got(end: &End<u32>) -> Option<Letter<u32>> {
        match end.receive(0xffff).unwrap() {
            Received::Letter(letter) => Some(letter),
            _ => None,
        }
    }
    fn kinds(end: &End<u32>) -> Vec<u16> {
        std::iter::from_fn(|| got(end)).map(|letter| letter.kind).collect()
    }
    /// 监听口、客户、通信口，都已经连上，信箱是空的
    fn pair(client: u32, server: u32) -> (Port<u32>, Port<u32>, Port<u32>) {
        let listener = Port::new(End::listen(shape(0)));
        let (end, _) = listener.end().connect(shape(client), out(0, "hi"), None).unwrap();
        let client = Port::new(end);
        let asked = got(listener.end()).unwrap();
        let end = listener.end().accept(true, shape(server), 0x1234, out(asked.id, "in")).unwrap().unwrap();
        assert_eq!(kinds(client.end()), [CONNECTION_REPLY]);
        (listener, client, Port::new(end))
    }

    #[test]
    fn a_question_and_its_answer() {
        let (listener, client, server) = pair(0, 0);
        client.end().send(0, Outgoing { mark: Some(99), ..out(0, "question") }, None).unwrap();
        assert_eq!(server.end().receive(600), Ok(Received::Nothing));
        assert_eq!(listener.end().receive(47), Ok(Received::NeedsRoom(48)));
        let asked = got(listener.end()).unwrap();
        assert_eq!((asked.kind, &asked.data[..]), (REQUEST, &b"question"[..]));
        assert_eq!((asked.context, asked.token), (Some((0x1234, 0, 1)), Some([7, 8, 9])));
        // 没轮到的一头不能答
        assert_eq!(client.end().send(ANSWER, out(asked.id, "me"), None), Err(Status::ACCESS_DENIED));
        assert_eq!(server.end().send(ANSWER | NOTHING_HAPPENS, out(asked.id, "x"), None), Ok(asked.id));
        server.end().send(ANSWER, out(asked.id, "answer"), None).unwrap();
        let answer = got(client.end()).unwrap();
        assert_eq!((answer.kind, answer.id, answer.context, answer.token), (REPLY, asked.id, Some((0, 99, 1)), None));
        assert_eq!(server.end().send(ANSWER, out(asked.id, "again"), None), Err(Status::INVALID_MESSAGE));
    }

    #[test]
    fn the_waiting_one_gets_it_in_hand() {
        let (listener, client, _server) = pair(0, 0);
        let seat = Arc::new(Seat::default());
        let id = client.end().send(0, out(0, "wait"), Some(&seat)).unwrap();
        assert!(seat.take().is_none());
        listener.end().send(0, out(got(listener.end()).unwrap().id, "part"), None).unwrap();
        assert_eq!(seat.take().unwrap().unwrap().kind, REQUEST);
        // 轮到客户接着说，这回不坐着等
        client.end().send(0, out(id, "more"), None).unwrap();
        listener.end().send(ANSWER, out(got(listener.end()).unwrap().id, "end"), None).unwrap();
        assert_eq!(kinds(client.end()), [REPLY]);
    }

    #[test]
    fn giving_up() {
        let (listener, client, _server) = pair(0, 0);
        let seat = Arc::new(Seat::default());
        let id = client.end().send(0, out(0, "a"), Some(&seat)).unwrap();
        assert!(client.end().give_up(id, &seat).is_none());
        let late = got(listener.end()).unwrap();
        assert_eq!((late.kind, late.data.len(), late.token), (CANCELED, 0, None));
        assert_eq!(listener.end().send(ANSWER, out(id, "x"), None), Err(Status::INVALID_MESSAGE));
        // 收走以后才不等的
        let id = client.end().send(0, out(0, "b"), Some(&seat)).unwrap();
        assert_eq!(kinds(listener.end()), [REQUEST]);
        assert!(client.end().give_up(id, &seat).is_none());
        assert_eq!(kinds(listener.end()), []);
        assert_eq!(listener.end().send(ANSWER, out(id, "x"), None), Err(Status::REQUEST_CANCELED));
        assert_eq!(kinds(client.end()), []);
    }

    #[test]
    fn leaving() {
        // 客户走了：排着的原位取消，再来一封「走了」
        let (listener, client, server) = pair(0, 0);
        let taken = client.end().send(0, out(0, "a"), None).unwrap();
        assert_eq!(kinds(listener.end()), [REQUEST]);
        client.end().send(0, out(0, "b"), None).unwrap();
        drop(client);
        let first = got(listener.end()).unwrap();
        assert_eq!(first.kind, CANCELED);
        let bye = got(listener.end()).unwrap();
        assert_eq!((bye.kind, bye.data.len(), bye.from), (PORT_CLOSED, 8, (0, 0)));
        assert_eq!(server.end().send(ANSWER, out(taken, "x"), None), Err(Status::REQUEST_CANCELED));
        assert_eq!(server.end().send(0, out(0, "x"), None), Err(Status::PORT_DISCONNECTED));
        // 通信口走了：先告别，再退还排着的，再退收走了的；坐着等的 C0000701
        for told in [0, TAKES_REQUESTS] {
            let (listener, client, server) = pair(told, 0);
            let one = client.end().send(0, out(0, "1"), None).unwrap();
            let two = client.end().send(0, out(0, "2"), None).unwrap();
            assert_eq!(got(listener.end()).unwrap().id, one);
            let seat = Arc::new(Seat::default());
            client.end().send(0, out(0, "3"), Some(&seat)).unwrap();
            drop(server);
            assert_eq!(seat.take(), Some(Err(Status::MESSAGE_LOST)));
            if told != 0 {
                assert_eq!(got(client.end()).unwrap().kind, PORT_CLOSED);
            }
            assert_eq!([got(client.end()).unwrap().id, got(client.end()).unwrap().id], [two, one]);
            assert_eq!(kinds(client.end()), []);
            assert_eq!(kinds(listener.end()), []);
            assert_eq!(client.end().send(0, out(0, "x"), None), Err(Status::PORT_DISCONNECTED));
        }
    }

    #[test]
    fn hanging_up() {
        let (listener, client, server) = pair(TAKES_REQUESTS, 0);
        assert_eq!(client.end().disconnect(2), Err(Status::INVALID_PARAMETER));
        client.end().send(0, out(0, "a"), None).unwrap();
        assert_eq!(kinds(listener.end()), [REQUEST]);
        client.end().disconnect(0).unwrap();
        assert_eq!(client.end().disconnect(0), Err(Status::PORT_DISCONNECTED));
        assert_eq!(kinds(client.end()), [CANCELED]);
        assert_eq!(kinds(listener.end()), []);
        assert_eq!(server.end().send(0, out(0, "x"), None), Err(Status::PORT_DISCONNECTED));
        server.end().disconnect(1).unwrap();
        drop((client, server));
        assert_eq!(kinds(listener.end()), []);
        assert!(listener.end().exchange.lock().links.is_empty());
    }

    #[test]
    fn joining() {
        let listener = Port::new(End::listen(shape(0)));
        let refused = listener.end().accept(true, shape(0), 0, out(0, ""));
        assert_eq!(refused.err(), Some(Status::REPLY_MESSAGE_MISMATCH));
        // 同步连，没人答；再连，不接
        let seat = Arc::new(Seat::default());
        let (end, id) = listener.end().connect(shape(0), out(0, "hi"), Some(&seat)).unwrap();
        assert!(end.give_up(id, &seat).is_none());
        drop(Port::new(end));
        assert_eq!(kinds(listener.end()), [CANCELED]);
        let (end, _) = listener.end().connect(shape(0), out(0, "hi"), Some(&seat)).unwrap();
        let id = got(listener.end()).unwrap().id;
        assert!(listener.end().accept(false, shape(0), 0, out(id, "")).unwrap().is_none());
        assert_eq!(seat.take(), Some(Err(Status::PORT_CONNECTION_REFUSED)));
        assert_eq!(end.receive(600), Err(Status::PORT_CONNECTION_REFUSED));
        // 不等的：答应以前不能写，监听口没了退一封
        let (end, _) = listener.end().connect(shape(0), out(0, "hi"), None).unwrap();
        let client = Port::new(end);
        assert_eq!(client.end().send(0, out(0, "x"), None), Err(Status::LPC_REQUESTS_NOT_ALLOWED));
        drop(listener);
        assert_eq!(kinds(client.end()), [CANCELED]);
        assert_eq!(client.end().send(0, out(0, "x"), None), Err(Status::LPC_REQUESTS_NOT_ALLOWED));
    }

    #[test]
    fn the_server_speaks_first() {
        let (_listener, _client, server) = pair(0, 0);
        assert_eq!(server.end().send(0, out(0, "you?"), None), Err(Status::LPC_REQUESTS_NOT_ALLOWED));
        let (listener, client, server) = pair(TAKES_REQUESTS, 0);
        server.end().send(0, out(0, "you?"), None).unwrap();
        let asked = got(client.end()).unwrap();
        client.end().send(ANSWER, out(asked.id, "me"), None).unwrap();
        // 答复进监听口
        assert_eq!(kinds(server.end()), []);
        assert_eq!(kinds(listener.end()), [REPLY]);
    }

    #[test]
    fn sizes_and_flags() {
        for (most, fine) in [(0, false), (1, false), (0x28, true), (0xffff, true), (0x10000, false), (u64::MAX, false)]
        {
            assert_eq!(Shape::new(0, most, 0, 0, true).is_ok(), fine, "{most:x}");
        }
        assert!(Shape::new(0x10_0000, 0x400, 0, 0, true).is_err());
        let listener: Arc<End<u32>> = End::listen(shape(0xFFEF_FFFF));
        assert_eq!(listener.basic(), (0x3EF_0000, 0, 0));
        let (_l, client, server) = pair(0, 0x7_0000);
        assert_eq!(server.end().basic(), (0x5_0000, 0, 0x1234));
        client.end().now_is(0x44);
        assert_eq!(client.end().basic(), (0, 1, 0x44));
        let long = "x".repeat(0x400 - HEAD);
        assert!(client.end().send(ANSWER, out(0, &long), None).is_ok());
        assert_eq!(client.end().send(ANSWER, out(0, &(long + "x")), None), Err(Status::PORT_MESSAGE_TOO_LONG));
    }

    #[test]
    fn a_bell_for_each_letter() {
        let listener: Arc<End<u32>> = End::listen(shape(QUIET));
        for text in ["a", "b"] {
            listener.send(ANSWER, out(0, text), None).unwrap();
        }
        // 收走了，触发还在：两样各算各的
        assert_eq!(kinds(&listener), [DATAGRAM, DATAGRAM]);
        let bell = listener.bell().unwrap();
        assert_eq!([bell.take(), bell.take(), bell.take()], [true, true, false]);
        let (_l, _c, server) = pair(0, QUIET);
        assert!(server.end().bell().is_none());
    }

    #[test]
    fn things_go_to_those_who_take_them() {
        for (flags, kinds, arrives) in [(0, !0, false), (TAKES_HANDLES, 0x10, true), (TAKES_HANDLES, 8, false)] {
            let listener = Port::new(End::listen(shape(0)));
            let (end, id) = listener.end().connect(shape(0), out(0, "hi"), None).unwrap();
            let client = Port::new(end);
            assert_eq!(super::tests::kinds(listener.end()), [CONNECTION_REQUEST]);
            let to = Shape::new(flags, 0x400, kinds, 0, true).unwrap();
            let _server = Port::new(listener.end().accept(true, to, 0, out(id, "")).unwrap().unwrap());
            client.end().send(0, Outgoing { thing: Some((5, 0x10)), ..out(0, "take") }, None).unwrap();
            assert_eq!(got(listener.end()).unwrap().thing, arrives.then_some(5));
        }
    }
}
