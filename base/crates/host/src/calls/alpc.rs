// SPDX-License-Identifier: LGPL-2.1-or-later
//! ALPC 端口的七个系统调用：读信、写信、附件，坐着等。规矩在 [`base_nt::alpc`]，结构照 Wine 的 winternl.h（LGPL），
//! 答什么照真 Windows（`tools/nt-answers/twenty/alpc.c` 到 `alpc4.c`，题目名写在规则旁边）。

use super::*;
use base_nt::alpc::{End, Letter, Outgoing, Proof, Received, Seat, Shape, ALPC_PORT_ALL_ACCESS, ANSWER, HEAD};
use base_nt::handles::Lent;
use base_nt::names::{OBJ_CASE_INSENSITIVE, OBJ_OPENIF};
use base_nt::security::{Class, Given};
use base_nt::token::Level;
use std::time::Instant;

/// 寄了就坐着等答复；连的时候是等到对方答应
const SYNC: u32 = 0x2_0000;
/// 发信的标志里答 C00000F0 的一位（`send 01000000`）
const REFUSED_FLAG: u32 = 0x100_0000;

/// 附件：从高位到低位挨着放在八个字节的头后面，每样多大（`at …`）
const SIZES: [u64; 7] = [24, 32, 32, 24, 24, 8, 8];
const SECURITY: u32 = 1 << 31;
const CONTEXT: u32 = 1 << 29;
const HANDLE: u32 = 1 << 28;
const TOKEN: u32 = 1 << 27;

/// 留的地方里 `which` 在哪；没留的没有
fn attribute_at(allocated: u32, which: u32) -> Option<u64> {
    let before = (0..which.leading_zeros()).filter(|bit| allocated & 0x8000_0000 >> bit != 0);
    (allocated & which != 0).then(|| 8 + before.map(|bit| SIZES[bit as usize]).sum::<u64>())
}

/// 寄得了的句柄各是哪一位；别的不让寄（`timer`、`port`）
fn kind_of<H: Host>(object: &Object<H>) -> Result<u32, Status> {
    Ok(match object {
        Object::File(_) => 1,
        Object::Thread(_) => 4,
        Object::Semaphore(_) => 8,
        Object::Event(_) => 0x10,
        Object::Process(_) => 0x20,
        Object::Mutant(_) => 0x40,
        Object::Section(_) => 0x80,
        Object::Key(_) => 0x100,
        Object::Token(_) => 0x200,
        _ => return Err(Status::ACCESS_DENIED),
    })
}

type Thing<H> = Lent<Object<H>>;
type Mail<H> = Letter<Thing<H>>;

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// 句柄指着的那一头。只拿这一头：拿着口本身，别的线程就关不掉它了
    fn port_end(&self, handle: Handle) -> Result<Arc<End<Thing<H>>>, Status> {
        match self.handles.get(handle)?.object {
            Object::Port(port) => Ok(Arc::clone(port.end())),
            _ => Err(Status::OBJECT_TYPE_MISMATCH),
        }
    }

    fn word_at(&self, at: u64) -> Result<u32, Status> {
        let mut word = [0; 4];
        self.memory.read(at, &mut word).then(|| u32::from_le_bytes(word)).ok_or(Status::ACCESS_VIOLATION)
    }

    fn limit_at(&self, at: u64) -> Result<Option<i64>, Status> {
        (at != 0).then(|| self.memory.read_i64(at).ok_or(Status::ACCESS_VIOLATION)).transpose()
    }

    /// 放信的地方多大；没说的当够
    fn room_at(&self, at: u64) -> Result<usize, Status> {
        Ok(match at {
            0 => usize::MAX,
            at => self.memory.read_i64(at).ok_or(Status::ACCESS_VIOLATION)? as usize,
        })
    }

    /// ALPC_PORT_ATTRIBUTES：标志、安全级别（长度、级别）、最大长度、收得了哪几种句柄
    fn shape_at(&self, at: u64) -> Result<Shape, Status> {
        if at == 0 {
            return Ok(Shape::default());
        }
        let mut given = [0; 72];
        if !self.memory.read(at, &mut given) {
            return Err(Status::ACCESS_VIOLATION);
        }
        let word = |at: usize| u32::from_le_bytes([given[at], given[at + 1], given[at + 2], given[at + 3]]);
        // SECURITY_QUALITY_OF_SERVICE：多长（要正好，`badge 5`）、级别、令牌换了跟不跟着换
        let fixed = word(4) == 12 && given[12] == 0;
        Shape::new(word(0), u64::from(word(16)) | u64::from(word(20)) << 32, word(64), word(8), fixed)
    }

    /// 读要寄的一封。`exact`：头里的总长要正好（`data over`、`short total`）
    fn outgoing(&self, at: u64, attributes: u64, exact: bool) -> Result<Outgoing<Thing<H>>, Status> {
        let mut head = [0; HEAD];
        if at != 0 && !self.memory.read(at, &mut head) {
            return Err(Status::ACCESS_VIOLATION);
        }
        let half = |at: usize| usize::from(u16::from_le_bytes([head[at], head[at + 1]]));
        if at != 0 && exact && half(2) != HEAD + half(0) {
            return Err(Status::INVALID_PARAMETER);
        }
        let mut data = vec![0; half(0)];
        if at != 0 && !self.memory.read(at + HEAD as u64, &mut data) {
            return Err(Status::ACCESS_VIOLATION);
        }
        let me = base_nt::thread::Thread::current();
        let worn = me.as_ref().and_then(|me| me.impersonating());
        let mut out = Outgoing {
            id: u32::from_le_bytes([head[24], head[25], head[26], head[27]]),
            data,
            from: (process::this_id(), me.map_or(0, |me| me.id() as u32)),
            mark: None,
            token: worn.as_ref().unwrap_or(&self.token).numbers(),
            now: now(),
            thing: None,
            proof: None,
        };
        if attributes != 0 {
            let (allocated, valid) = (self.word_at(attributes)?, self.word_at(attributes + 4)?);
            let place = |which| attribute_at(allocated & valid, which).and(attribute_at(allocated, which));
            if let Some(at) = place(SECURITY) {
                out.proof = Some(self.proof_at(attributes + at)?);
            }
            if let Some(at) = place(CONTEXT) {
                out.mark = Some(self.u64_at(attributes + at + 8)?);
            }
            if let Some(at) = place(HANDLE) {
                out.thing = Some(self.thing_at(attributes + at)?);
            }
        }
        Ok(out)
    }

    /// 「安全」附件：标志、级别（指针，可以没有）、句柄。句柄只收 -2，「我此刻的身份」；别的都是另外建出来的，没有那几个调用
    fn proof_at(&self, at: u64) -> Result<Proof, Status> {
        // 另外建的那种、要给收信的一个号
        const MADE: u32 = 0x1_0000;
        const NAMED: u32 = 0x2_0000;
        const MINE_NOW: u64 = -2i64 as u64;
        let flags = self.word_at(at)?;
        if flags & !(MADE | NAMED) != 0 {
            return Err(Status::INVALID_PARAMETER);
        }
        if flags & MADE != 0 || self.u64_at(at + 16)? != MINE_NOW {
            return Err(Status::INVALID_HANDLE);
        }
        let level = match self.u64_at(at + 8)? {
            0 => None,
            quality => Some(self.word_at(quality + 4)?),
        };
        Ok(Proof { level, named: flags & NAMED != 0 })
    }

    /// 跟着寄的句柄：标志、句柄、种类（不看，`handle type`）、要哪些权限
    fn thing_at(&self, at: u64) -> Result<(Thing<H>, u32), Status> {
        const SAME_ACCESS: u32 = 0x1_0000;
        // 另两位认，做什么的看不出来（`handle flag …`）
        const KNOWN: u32 = SAME_ACCESS | 0x2_0000 | 0x8_0000;
        let flags = self.word_at(at)?;
        if flags & !KNOWN != 0 {
            return Err(Status::INVALID_PARAMETER);
        }
        let mut thing = self.handles.lend(self.u64_at(at + 8)? as Handle)?;
        let kind = kind_of(&thing.opened.object)?;
        if flags & SAME_ACCESS == 0 {
            thing.opened.access = Class::of(&thing.opened.object).specific(self.word_at(at + 20)?);
        }
        thing.flags = HandleFlags::default();
        Ok((thing, kind))
    }

    /// 一封信写给程序：信头、内容、他留了地方的附件。没留地方的句柄就丢掉（`not asked for`）
    fn put_letter(&self, letter: Mail<H>, at: u64, attributes: u64) -> Result<(), Status> {
        let mut bytes = Vec::with_capacity(HEAD + letter.data.len());
        let length = letter.data.len() as u16;
        for half in [length, length + HEAD as u16, letter.kind, 0] {
            bytes.extend_from_slice(&half.to_le_bytes());
        }
        for word in [letter.from.0, letter.from.1, letter.id, letter.call].map(u64::from) {
            bytes.extend_from_slice(&word.to_le_bytes());
        }
        bytes.extend_from_slice(&letter.data);
        if !self.memory.write(at, &bytes) {
            return Err(Status::ACCESS_VIOLATION);
        }
        if attributes == 0 {
            return Ok(());
        }
        let allocated = self.word_at(attributes)?;
        let mut valid = 0;
        let mut put = |which, bytes: &[u8]| {
            let Some(at) = attribute_at(allocated, which) else { return false };
            valid |= which;
            self.memory.write(attributes + at, bytes)
        };
        if let Some(number) = letter.proof {
            put(SECURITY, &[0, 0, number].map(u64::to_le_bytes).concat());
        }
        if let Some((port, mark, sequence)) = letter.context {
            let mut bytes = [port.to_le_bytes(), mark.to_le_bytes()].concat();
            for word in [sequence, letter.id, letter.call] {
                bytes.extend_from_slice(&word.to_le_bytes());
            }
            put(CONTEXT, &bytes);
        }
        if let Some(token) = letter.token {
            put(TOKEN, &token.map(u64::to_le_bytes).concat());
        }
        if let Some(thing) = letter.thing.filter(|_| allocated & HANDLE != 0) {
            let kind = kind_of(&thing.opened.object).unwrap_or(0);
            let access = thing.opened.access;
            let handle = self.handles.insert_with(thing.opened.object, access, thing.flags, thing.name);
            let mut bytes = [0u64.to_le_bytes(), (handle as u64).to_le_bytes()].concat();
            bytes.extend_from_slice(&kind.to_le_bytes());
            bytes.extend_from_slice(&access.to_le_bytes());
            put(HANDLE, &bytes);
        }
        if self.memory.write(attributes + 4, &valid.to_le_bytes()) {
            Ok(())
        } else {
            Err(Status::ACCESS_VIOLATION)
        }
    }

    /// 坐着等到的答复：地方不够 C0000023，写要多大；够的写实在多长（异步收的不写，alpc.c 的 `size 600`）
    fn put_answer(
        &self,
        end: &End<Thing<H>>,
        answer: Option<Result<Mail<H>, Status>>,
        at: u64,
        size_at: u64,
        attributes: u64,
    ) -> Result<Status, Status> {
        let mut letter = answer.unwrap_or(Err(Status::TIMEOUT))?;
        let need = HEAD + letter.data.len();
        let room = self.room_at(size_at)?;
        if size_at != 0 && !self.memory.write(size_at, &(need as u64).to_le_bytes()) {
            return Err(Status::ACCESS_VIOLATION);
        }
        if need > room {
            return Err(Status::BUFFER_TOO_SMALL);
        }
        if let Some(context) = &mut letter.context {
            context.0 = end.basic().2;
        }
        if at != 0 {
            self.put_letter(letter, at, attributes)?;
        }
        Ok(Status::SUCCESS)
    }

    /// 睡到 `look` 有了；到时候还没有的答 `None`
    fn sit<R>(&self, key: usize, limit: Option<i64>, mut look: impl FnMut() -> Option<R>) -> Option<R> {
        let until = || limit.map(|value| wait::left(value, now).map(|left| Instant::now() + left));
        let first = until();
        loop {
            let seen = wait::generation();
            if let Some(got) = look() {
                return Some(got);
            }
            // 到哪个时刻为止的，钟可能拨过，每回重算
            let end = if limit.is_some_and(|limit| limit > 0) { until() } else { first };
            if end.is_some_and(|end| end.is_none_or(|at| Instant::now() >= at)) {
                return None;
            }
            let _idle = limit.is_some_and(|limit| limit < 0).then(crate::clock::idle);
            wait::wait_for_change_on(seen, end.flatten(), &[key]);
        }
    }

    /// 句柄放在哪、OBJECT_ATTRIBUTES、ALPC_PORT_ATTRIBUTES
    pub(super) fn alpc_create(&self, a: &Arguments) -> Status {
        let create = || {
            let shape = self.shape_at(a.get(2))?;
            // `create openif`
            if a.get(1) != 0 && Name::read(&self.memory, a.get(1))?.flags & OBJ_OPENIF != 0 {
                return Err(Status::INVALID_PARAMETER);
            }
            let port = Object::Port(Arc::new(base_nt::alpc::Port::new(End::listen(shape))));
            self.put_new(a.get(0), ALPC_PORT_ALL_ACCESS, a.get(1), port)
        };
        create().unwrap_or_else(|status| status)
    }

    /// 句柄放在哪、监听口的名字、OBJECT_ATTRIBUTES、ALPC_PORT_ATTRIBUTES、标志、要对方是谁（SID）、信、信多大、寄的附件、
    /// 收的附件、时限
    pub(super) fn alpc_connect(&self, a: &Arguments) -> Status {
        let connect = || {
            let flags = a.get(4) as u32;
            // `connect 00010000`
            if flags & 0x1_0000 != 0 {
                return Err(Status::INVALID_PARAMETER);
            }
            if !self.memory.can_write(a.get(0), 8) {
                return Err(Status::ACCESS_VIOLATION);
            }
            let shape = if a.get(3) == 0 { Shape::of_silent_client() } else { self.shape_at(a.get(3))? };
            let limit = self.limit_at(a.get(10))?;
            let given = Given::of_attributes(&self.memory, a.get(2))?;
            let kept = if a.get(2) == 0 { 0 } else { Name::read(&self.memory, a.get(2))?.flags };
            let listener = self.listener(a.get(1))?;
            let out = self.outgoing(a.get(6), a.get(8), true)?;
            let seat = (flags & SYNC != 0).then(|| Arc::new(Seat::default()));
            let (end, id) = listener.connect(shape, out, seat.as_ref())?;
            drop(listener);
            // 没连成的在这里掉，就算走了
            let port = base_nt::alpc::Port::new(Arc::clone(&end));
            let answer = match &seat {
                None => None,
                Some(seat) => {
                    let got = self.sit(wait::key_of(&**seat), limit, || seat.take());
                    Some(got.or_else(|| end.give_up(id, seat)).unwrap_or(Err(Status::TIMEOUT))?)
                }
            };
            let object = Object::Port(Arc::new(port)).secure(given);
            let flags = HandleFlags::from_attributes(kept);
            let handle = self.handles.insert_with(object, ALPC_PORT_ALL_ACCESS, flags, None);
            end.now_is(handle as u64);
            self.memory.write(a.get(0), &handle.to_ne_bytes());
            match answer {
                None => Ok(Status::SUCCESS),
                Some(letter) => self.put_answer(&end, Some(Ok(letter)), a.get(6), a.get(7), a.get(9)),
            }
        };
        connect().unwrap_or_else(|status| status)
    }

    /// 按名字找监听口。不留它的句柄：连的人等着的时候，监听的那边关得掉
    fn listener(&self, name_at: u64) -> Result<Arc<End<Thing<H>>>, Status> {
        let text = base_nt::link::target_given(&self.memory, name_at)?;
        let name = Name { root: 0, text: Some(text), flags: OBJ_CASE_INSENSITIVE };
        let opened = self.names.open(&self.handles, &name, Kind::Port, ALPC_PORT_ALL_ACCESS);
        if opened == Err(Status::OBJECT_NAME_NOT_FOUND) {
            let text = String::from_utf16_lossy(name.text.as_deref().unwrap_or_default());
            self.not_done("NtAlpcConnectPort", 0, Some(&format!("{text}：这个进程里没有，别的进程的还连不了")));
        }
        let handle = opened?;
        let end = self.port_end(handle);
        self.handles.close(handle);
        end
    }

    /// 句柄放在哪、监听口、标志、OBJECT_ATTRIBUTES、ALPC_PORT_ATTRIBUTES、记着的、信、附件、接不接
    pub(super) fn alpc_accept(&self, a: &Arguments) -> Status {
        let accept = || {
            let (yes, end) = (a.boolean(8), self.port_end(a.handle(1))?);
            if a.get(6) == 0 || yes && !self.memory.can_write(a.get(0), 8) {
                return Err(Status::ACCESS_VIOLATION);
            }
            let shape = self.shape_at(a.get(4))?;
            let given = Given::of_attributes(&self.memory, a.get(3))?;
            let out = self.outgoing(a.get(6), a.get(7), false)?;
            if let Some(end) = end.accept(yes, shape, a.get(5), out)? {
                let object = Object::Port(Arc::new(base_nt::alpc::Port::new(end))).secure(given);
                let handle = self.handles.insert_with(object, ALPC_PORT_ALL_ACCESS, HandleFlags::default(), None);
                self.memory.write(a.get(0), &handle.to_ne_bytes());
            }
            Ok(Status::SUCCESS)
        };
        accept().unwrap_or_else(|status| status)
    }

    /// 口、标志、寄的信、寄的附件、收信放哪、放得下多少、收的附件、时限。先寄后收，两样都可以没有（`nothing at all`）
    pub(super) fn alpc_send_receive(&self, a: &Arguments) -> Status {
        let run = || {
            let end = self.port_end(a.handle(0))?;
            let (flags, send, receive) = (a.get(1) as u32, a.get(2), a.get(4));
            let limit = self.limit_at(a.get(7))?;
            if receive != 0 && !self.memory.can_write(receive, HEAD) {
                return Err(Status::ACCESS_VIOLATION);
            }
            if send != 0 {
                // 等答复的要有地方收；答复不能再等答复（`reply 00020000`）
                let waits = flags & SYNC != 0;
                if flags & REFUSED_FLAG != 0 || waits && (receive == 0 || flags & ANSWER != 0) {
                    return Err(Status::INVALID_PARAMETER_2);
                }
                let out = self.outgoing(send, a.get(3), true)?;
                if waits {
                    let seat = Arc::new(Seat::default());
                    let id = end.send(flags, out, Some(&seat))?;
                    let got = self.sit(wait::key_of(&*seat), limit, || seat.take());
                    let answer = got.or_else(|| end.give_up(id, &seat));
                    return self.put_answer(&end, answer, receive, a.get(5), a.get(6));
                }
                end.send(flags, out, None)?;
            }
            if receive == 0 {
                return Ok(Status::SUCCESS);
            }
            let room = self.room_at(a.get(5))?;
            let quiet = end.is_quiet();
            let look = || match end.receive(room) {
                // 口关了，等不来了（alpc5.c 的 `own handle closed`）
                Ok(Received::Nothing) if end.is_closed() => Some(Err(Status::PORT_CLOSED)),
                Ok(Received::Nothing) if quiet => Some(Err(Status::UNSUCCESSFUL)),
                Ok(Received::Nothing) => None,
                got => Some(got),
            };
            match self.sit(wait::key_of(&*end), limit, look).unwrap_or(Err(Status::TIMEOUT))? {
                Received::Letter(letter) => self.put_letter(letter, receive, a.get(6)).map(|()| Status::SUCCESS),
                Received::NeedsRoom(need) => {
                    self.memory.write(a.get(5), &(need as u64).to_le_bytes());
                    Err(Status::BUFFER_TOO_SMALL)
                }
                Received::Nothing => Err(Status::TIMEOUT),
            }
        };
        run().unwrap_or_else(|status| status)
    }

    /// 口、标志
    pub(super) fn alpc_disconnect(&self, a: &Arguments) -> Status {
        let done = self.port_end(a.handle(0)).and_then(|end| end.disconnect(a.get(1) as u32));
        done.err().unwrap_or(Status::SUCCESS)
    }

    /// 口、哪一封信、标志（不看）：这条线程扮成写信的客户。同一个进程里的，就是这个进程的令牌
    pub(super) fn alpc_impersonate(&self, a: &Arguments) -> Status {
        let wear = || {
            let end = self.port_end(a.handle(0))?;
            let id = self.word_at(a.get(1) + 24)?;
            if id == 0 {
                return Err(Status::INVALID_PARAMETER);
            }
            let level = match end.may_impersonate(id)? {
                None => return Ok(()),
                Some(0) => Level::Anonymous,
                Some(1) => Level::Identification,
                Some(2) => Level::Impersonation,
                Some(_) => Level::Delegation,
            };
            let token = Arc::new(self.token.duplicate(Some(level), false)?);
            base_nt::thread::Thread::current().ok_or(Status::NOT_IMPLEMENTED)?.impersonate(Some(token))
        };
        wear().err().unwrap_or(Status::SUCCESS)
    }

    /// 口、哪一类、放哪、多大、实在要多大。第 0 类是标志、下一封的序号、记着的（`query …`）
    pub(super) fn alpc_query(&self, a: &Arguments) -> Status {
        let query = || {
            let end = self.port_end(a.handle(0))?;
            let answer = match a.get(1) as u32 {
                0 => {
                    let (flags, sequence, context) = end.basic();
                    (u128::from(flags) | u128::from(sequence) << 32 | u128::from(context) << 64).to_le_bytes().to_vec()
                }
                // 那头在哪个会话、哪个进程（`query 12 …`）。只有同一个进程里的
                12 => [base_nt::names::SESSION, process::this_id()].map(u32::to_le_bytes).concat(),
                3 => return Err(Status(0xC000_0078)),
                _ => return Err(Status::INVALID_PARAMETER),
            };
            if a.get(4) != 0 && !self.memory.write(a.get(4), &(answer.len() as u32).to_le_bytes()) {
                return Err(Status::ACCESS_VIOLATION);
            }
            if (a.get(3) as usize) < answer.len() {
                return Err(Status::INFO_LENGTH_MISMATCH);
            }
            if self.memory.write(a.get(2), &answer) {
                Ok(())
            } else {
                Err(Status::ACCESS_VIOLATION)
            }
        };
        query().err().unwrap_or(Status::SUCCESS)
    }
}

#[cfg(test)]
mod tests {
    use super::attribute_at;

    /// alpc.c 的 `at 152 144 120 96 64 32 8`
    #[test]
    fn attributes_lie_from_the_high_bit_down() {
        let all = 0xfe00_0000;
        let at: Vec<_> = (25..32).map(|bit| attribute_at(all, 1 << bit).unwrap()).collect();
        assert_eq!(at, [152, 144, 120, 96, 64, 32, 8]);
        assert_eq!(attribute_at(1 << 27, 1 << 27), Some(8));
        assert_eq!(attribute_at(1 << 27, 1 << 29), None);
    }
}
