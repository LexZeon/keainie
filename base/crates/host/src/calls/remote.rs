// SPDX-License-Identifier: LGPL-2.1-or-later
//! 对别的进程的内存做事：交到那边去跑，再把答案写回来（[`base_nt::remote`]，真 Windows 的答案 tools/nt-answers/firefox/xmem.c、xpart.c）。
//!
//! 平常的处理函数只管这个进程自己的，句柄指着别的进程就答 [`Status::NOT_IMPLEMENTED`]；分派的地方（[`Calls::by_number`]）看到它，
//! 再来问 [`Calls::run_on_another`]。所以新加的处理函数不用管别的进程，只要参数表在 [`base_nt::remote::shape`] 里就行。
//! 权限、参数对不对处理函数先看过了，走到这里的都是可以做的。
//!
//! 读、写内存的一次搬一块（[`COPY_AT_ONCE`]），自己的、别的进程的走同一段。

use super::*;
use base_nt::remote::{Argument, Kind, Outcome, Parcel, COPY_AT_ONCE, READ_SHAPE, WRITE_SHAPE};
use std::sync::PoisonError;

/// 替别的进程跑一个调用时给它的内容备的几块。`user` 还有别人拿着（[`base_nt::letter::Letter::lend`]），就是窗口过程还没返回
pub(super) struct Lent {
    user: Arc<()>,
    _rooms: Vec<Vec<u64>>,
    /// 32 位的窗口过程够得着的地方，要还给 [`Calls::space`]
    low: Vec<u64>,
}

const READ: &str = "NtReadVirtualMemory";
const WRITE: &str = "NtWriteVirtualMemory";
/// 参数是什么见 [`Calls::create_thread`]。交过去的句柄、对象属性、属性表是空的，答案由这边写（[`Calls::create_thread_on`]）
const CREATE_THREAD: &str = "NtCreateThreadEx";
const CREATE_THREAD_SHAPE: &[Kind] = {
    use Kind::*;
    &[Both(8), Value, Value, Process, Value, Value, Value, Value, Value, Value, Value]
};
/// 交过来的这个调用，参数该是什么样。没有这样交的答 None
fn arrives(name: &str, a: &Arguments) -> Option<Vec<Kind>> {
    match name {
        READ => Some(READ_SHAPE.to_vec()),
        WRITE => Some(WRITE_SHAPE.to_vec()),
        CREATE_THREAD => Some(CREATE_THREAD_SHAPE.to_vec()),
        _ => base_nt::remote::shape(name).map(<[Kind]>::to_vec).or_else(|| abroad::arrives(name, a)),
    }
}

/// 哪个调用的参数也没有这么多：处理函数多看几个也读得到 0
#[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
const MOST_ARGUMENTS: usize = 16;

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// `name` 这个调用的句柄指着别的进程、又交得过去的，在那边跑完，答状态；不是这样的答 None
    pub(super) fn run_on_another(&self, name: &str, a: &Arguments) -> Option<Status> {
        let kinds = base_nt::remote::shape(name)?;
        let values: Vec<u64> = (0..kinds.len()).map(|which| a.get(which)).collect();
        let given = |kind| kinds.iter().position(|&k| k == kind).map(|which| values[which] as Handle);
        if let Some(handle) = given(Kind::Thread) {
            return self.run_on_another_thread(name, kinds, values, handle);
        }
        // 权限处理函数看过了，这里有哪一样都行
        let process = process::which(&self.handles, given(Kind::Process)?, u32::MAX).ok()??;
        let elsewhere = self.elsewhere.get()?;
        let run = || {
            let section = given(Kind::Section).map(|handle| self.handles.get(handle)).transpose()?;
            if section.as_ref().is_some_and(|opened| !matches!(opened.object, Object::Section(_))) {
                return Err(Status::OBJECT_TYPE_MISMATCH);
            }
            let parcel = Parcel::pack(kinds, &values, &self.memory)?;
            let outcome = elsewhere.run(&process, name, &parcel, section.as_ref())?;
            parcel.settle(outcome.answers, &self.memory)?;
            Ok(outcome.status)
        };
        Some(run().unwrap_or_else(|status| status))
    }

    /// 同上，句柄（头一个参数）指着别的进程里的线程：带着它的线程号交过去
    fn run_on_another_thread(
        &self,
        name: &str,
        kinds: &[Kind],
        mut values: Vec<u64>,
        handle: Handle,
    ) -> Option<Status> {
        let thread =
            base_nt::thread::target(&self.handles, handle, u32::MAX).ok().filter(|thread| thread.is_abroad())?;
        let elsewhere = self.elsewhere.get()?;
        values[0] = thread.id();
        let run = || {
            let parcel = Parcel::pack(kinds, &values, &self.memory)?;
            let there = base_nt::process::mac_from_id(thread.process());
            let outcome = elsewhere.run_in(there, name, &parcel, base_nt::duplicate::ReplyWait::Quick)?;
            parcel.settle(outcome.answers, &self.memory)?;
            Ok(outcome.status)
        };
        Some(run().unwrap_or_else(|status| status))
    }

    /// 在别的进程里建一条线程（文档「CreateRemoteThread」，twenty/rthread.c、rthread2.c）：那边挂起着建好，句柄搬到这边来，
    /// 再照程序要的放它跑。先搬再放：它一跑可能就把那个进程结束了（`ExitProcess`），那时就搬不过来了
    pub(super) fn create_thread_on(
        &self,
        process: &H::Process,
        a: &Arguments,
        given: (u32, base_nt::handles::HandleFlags),
    ) -> Status {
        let create = || {
            let elsewhere = self.elsewhere.get().ok_or(Status::NOT_IMPLEMENTED)?;
            let mut values: [u64; 11] = std::array::from_fn(|which| a.get(which));
            let flags = values[6];
            (values[1], values[2], values[6], values[10]) =
                (base_nt::thread::THREAD_ALL_ACCESS.into(), 0, flags | u64::from(CREATE_SUSPENDED), 0);
            let parcel = Parcel::pack(CREATE_THREAD_SHAPE, &values, &self.memory)?;
            let Outcome { status, answers, .. } = elsewhere.run(process, CREATE_THREAD, &parcel, None)?;
            if status != Status::SUCCESS {
                return Err(status);
            }
            let there = answers.first().and_then(|(_, bytes)| bytes.first_chunk()).ok_or(Status::UNSUCCESSFUL)?;
            let lent = elsewhere.take(process, u64::from_le_bytes(*there) as Handle, true)?;
            let Object::Thread(thread) = lent.opened.object else { return Err(Status::UNSUCCESSFUL) };
            self.give_thread(a, &thread, given);
            if flags as u32 & CREATE_SUSPENDED == 0 {
                let resume =
                    Parcel { arguments: vec![Argument::Value(thread.id()), Argument::Value(0)], ..Parcel::default() };
                // 那边这一刻没了的：线程建成了，句柄也有，只是已经结束
                let _ = elsewhere.run(process, "NtResumeThread", &resume, None);
            }
            Ok(Status::SUCCESS)
        };
        create().unwrap_or_else(|status| status)
    }

    /// 别的进程要在这里跑的一个调用（[`crate::peer`]）：用平常的处理函数，进程句柄是 -1。跟着来的共享内存、说的那条线程临时放进句柄表，
    /// 跑完就关。
    /// 这条线程不是 Windows 的线程，没有 TEB：处理函数设的错误码另外收着（[`Calls::set_last_error`]），和答案一起交回去
    #[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
    pub(crate) fn run_for_another(
        &self,
        name: &str,
        mut parcel: Parcel,
        section: Option<base_nt::handles::Opened<Object<H>>>,
    ) -> Outcome {
        let known = base_nt::remote::shape(name).is_some()
            || matches!(name, READ | WRITE | CREATE_THREAD)
            || abroad::known(name);
        let Some(handler) = Self::named(name).filter(|_| known) else { return Status::NOT_IMPLEMENTED.into() };
        // 8 个字节对齐：处理函数照真 Windows 的规矩，没对齐的不收
        let mut rooms: Vec<Vec<u64>> =
            parcel.pieces.iter().map(|piece| vec![0; piece.size().div_ceil(8).max(1)]).collect();
        let mut places: Vec<u64> = rooms.iter_mut().map(|room| room.as_mut_ptr() as u64).collect();
        let Some(low) = self.lower(name, &parcel, &mut places) else { return Status::NO_MEMORY.into() };
        let lent = Arc::new(());
        let handle = section.map(|opened| self.handles.insert(opened.object, opened.access));
        let mut answers = Vec::new();
        let mut thread = None;
        take_after_call();
        let values = parcel.unfold(&places, base_nt::handles::CURRENT_PROCESS as u64, handle.unwrap_or(0) as u64);
        let run = |mut values: Vec<u64>| {
            let given = values.len();
            values.resize(given.max(MOST_ARGUMENTS), 0);
            // 安全：参数都在 `values` 里，活到调用结束
            let arguments = |values: &Vec<u64>| unsafe { Arguments::new(values.as_ptr()) };
            let kinds = arrives(name, &arguments(&values));
            // 参数说的长度和带来的几块对不上的不跑：处理函数会写到那一块外面去
            let Some(kinds) = kinds.filter(|kinds| parcel.fits(kinds, &values[..given], &places)) else {
                return Status::INVALID_PARAMETER;
            };
            if kinds.first() == Some(&Kind::Thread) {
                let Some(found) = base_nt::thread::Thread::by_id_even_ended(values[0]) else {
                    return Status::THREAD_IS_TERMINATING;
                };
                let handle = self.handles.insert(Object::Thread(found), base_nt::thread::THREAD_ALL_ACCESS);
                thread = Some(handle);
                values[0] = handle as u64;
            }
            for (piece, &place) in parcel.pieces.iter().zip(&places) {
                // 安全：每块自己有地方，至少这么长，`rooms` 活到这个函数结束
                unsafe { (place as *mut u8).copy_from_nonoverlapping(piece.bytes.as_ptr(), piece.bytes.len()) };
            }
            let status = handler(self, &arguments(&values));
            let result = (u64::from(AFTER_CALL.get().high) << 32 | u64::from(status.0)) as i64;
            // SendMessageTimeout 的那一块：标志、多久，后 8 个字节是成没成（[`abroad`] 的 `send_shape`）
            let failed = |place: usize| {
                name == abroad::MESSAGE_CALL
                    && kinds[4] == Kind::Both(16)
                    && places.get(place).is_some_and(|&place| place != values[4])
                    && self.memory.read_i64(values[4] + 8) == Some(0)
            };
            for which in (0..parcel.pieces.len()).filter(|&which| parcel.pieces[which].writes) {
                // 安全：同上；处理函数已经写完了
                let now =
                    unsafe { std::slice::from_raw_parts(places[which] as *const u8, parcel.pieces[which].size()) };
                let result = (!failed(which)).then_some(result);
                answers.push((places[which], parcel.answered(&kinds, which, result, now)));
            }
            status
        };
        let (status, error) = abroad::for_another(parcel.asker, || {
            abroad::lending(&lent, || values.map_or(Status::INVALID_PARAMETER, run))
        });
        // 窗口过程可能还没返回：那几块先留着，它返回了再还（[`Calls::handle`]）。一块也没带来的不记：
        // 忙着的窗口会攒下成千条（文档「SendNotifyMessage」），每做完一条都要看一遍
        if !rooms.is_empty() {
            self.lent.lock().unwrap_or_else(PoisonError::into_inner).push(Lent { user: lent, _rooms: rooms, low });
            self.take_back_lent();
        }
        for handle in handle.into_iter().chain(thread) {
            self.close_handle(handle);
        }
        Outcome { status, high: take_after_call().high, error, answers }
    }

    /// 没人用了的（[`Lent`]）还掉
    pub(super) fn take_back_lent(&self) {
        let mut all = self.lent.lock().unwrap_or_else(PoisonError::into_inner);
        let over: Vec<Lent> = all.extract_if(.., |lent| Arc::strong_count(&lent.user) == 1).collect();
        drop(all);
        for start in over.into_iter().flat_map(|lent| lent.low) {
            let _ = self.space.free(start, 0, base_nt::space::MEM_RELEASE);
        }
    }

    /// 别的进程发来的消息，指着的东西 32 位的窗口过程要够得着：放到低处，`places` 换成那里，答要还的。两边摆法不一样的结构自己留在高处，
    /// 交给窗口过程以前换（[`narrow`]）；它再指着的（WM_COPYDATA 的数据）也放低处。不是 32 位程序、不是消息的什么也不做；
    /// 低处没地方了答 None
    fn lower(&self, name: &str, parcel: &Parcel, places: &mut [u64]) -> Option<Vec<u64>> {
        use base_nt::space::{MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_READWRITE};
        if !base_nt::wow::is_on() || name != abroad::MESSAGE_CALL {
            return Some(Vec::new());
        }
        let value = |which: usize| match parcel.arguments.get(which) {
            Some(Argument::Value(value)) => *value,
            // 指着东西的：不是 0
            _ => 1,
        };
        let converted = match parcel.arguments.get(3) {
            Some(Argument::Piece(which)) if narrow::is_known(value(1) as u32, value(2)) => Some(*which as usize),
            _ => None,
        };
        let mut low = Vec::new();
        for (which, piece) in parcel.pieces.iter().enumerate().filter(|(which, _)| converted != Some(*which)) {
            let size = piece.size().max(1) as u64;
            let (bits, kind) = (base_nt::wow::zero_bits(), MEM_RESERVE | MEM_COMMIT);
            let Ok(place) = self.space.allocate(0, bits, size, kind, PAGE_READWRITE) else {
                low.into_iter().for_each(|start| drop(self.space.free(start, 0, MEM_RELEASE)));
                return None;
            };
            low.push(place.start);
            places[which] = place.start;
        }
        Some(low)
    }

    /// 在 `process` 里读、写一块：答状态、做了多少、读到的
    fn copy_on(
        &self,
        process: &H::Process,
        at: u64,
        size: u64,
        source: Option<Vec<u8>>,
    ) -> Result<(Status, u64, Vec<u8>), Status> {
        let name = if source.is_some() { WRITE } else { READ };
        let parcel = Parcel::copy(at, size, source);
        debug_assert_eq!(parcel.arguments[0], Argument::Process);
        let elsewhere = self.elsewhere.get().ok_or(Status::NOT_IMPLEMENTED)?;
        let Outcome { status, mut answers, .. } =
            elsewhere.run(process, name, &parcel, None).map_err(|status| match status {
                // 已经结束的（`gone_read`、`gone_write`）
                Status::PROCESS_IS_TERMINATING => Status::PARTIAL_COPY,
                status => status,
            })?;
        let done = answers.pop().and_then(|(_, bytes)| Some(u64::from_le_bytes(*bytes.first_chunk()?)));
        let content = answers.pop().map(|(_, bytes)| bytes).unwrap_or_default();
        Ok((status, done.ok_or(Status::UNSUCCESSFUL)?.min(size), content))
    }

    /// 从 `at` 读一块：有一点不能读就一个字节也没有
    fn read_piece(&self, other: Option<&H::Process>, at: u64, size: u64) -> Result<Vec<u8>, Status> {
        if let Some(process) = other {
            let (status, _, content) = self.copy_on(process, at, size, None)?;
            return if status == Status::SUCCESS { Ok(content) } else { Err(status) };
        }
        let mut piece = vec![0; size as usize];
        if self.space.windows_readable(at, size) && self.memory.read(at, &mut piece) {
            Ok(piece)
        } else {
            Err(Status::PARTIAL_COPY)
        }
    }

    /// 往 `at` 写一块，一页一页写到头一个不能写的为止。答写了多少，写全了没有
    fn write_piece(&self, other: Option<&H::Process>, at: u64, piece: Vec<u8>) -> (u64, Result<(), Status>) {
        let size = piece.len() as u64;
        if let Some(process) = other {
            return match self.copy_on(process, at, size, Some(piece)) {
                Ok((Status::SUCCESS, done, _)) => (done, Ok(())),
                Ok((status, done, _)) => (done, Err(status)),
                Err(status) => (0, Err(status)),
            };
        }
        let mut done = 0;
        while done < size {
            let to = at.wrapping_add(done);
            let step = (PAGE - to % PAGE).min(size - done);
            let part = &piece[done as usize..(done + step) as usize];
            if !self.space.windows_writable(to) || !self.memory.write(to, part) {
                return (done, Err(Status::PARTIAL_COPY));
            }
            #[cfg(target_arch = "x86_64")]
            if crate::debug::is_on() {
                crate::debug::wrote(to, part);
            }
            done += step;
        }
        (done, Ok(()))
    }

    /// 别的进程跑的是给哪种处理器的程序：看它那边主映像的文件头（PEB 的 ImageBaseAddress 在第 0x10 字节）。问不到的当 64 位的。
    /// 不挑处理器的 .NET 程序头上写的是 32 位的，进程是 64 位的：32 位的进程还多一份 32 位的 PEB，里头写着同一个映像
    pub(super) fn machine_of(&self, other: &H::Process) -> u16 {
        let read = |at: u64, size: u64| {
            let piece = self.read_piece(Some(other), at, size).ok()?;
            let mut bytes = [0u8; 8];
            bytes.get_mut(..piece.len())?.copy_from_slice(&piece);
            (piece.len() as u64 == size).then(|| u64::from_le_bytes(bytes))
        };
        let machine = || {
            use base_nt::process::Process as _;
            let image = read(other.peb().checked_add(0x10).filter(|at| *at != 0x10)?, 8)?;
            let header = read(image.checked_add(0x3c)?, 4)?;
            let machine = read(image.checked_add(header + 4)?, 2)?;
            let narrow = || read(other.peb() + base_nt::wow::PEB_AFTER + 8, 4) == Some(image);
            let wide = machine == u64::from(base_pe::MACHINE_I386) && !narrow();
            Some(if wide { base_pe::MACHINE_AMD64.into() } else { machine })
        };
        machine().map_or(base_pe::MACHINE_AMD64, |machine| machine as u16)
    }

    /// 从一个进程的 `source` 搬 `size` 个字节到另一个进程的 `to`（None 是这个进程）：答搬了多少、搬全了没有。
    /// 碰到不能读的那块、不能写的那页就停，前面的算数（xpart.c 的 `10000_of_18000`、`half_buffer`、`hole`）
    pub(super) fn copy_between(
        &self,
        (from, source): (Option<&H::Process>, u64),
        (into, to): (Option<&H::Process>, u64),
        size: u64,
    ) -> (u64, Result<(), Status>) {
        let mut done = 0;
        while done < size {
            let step = COPY_AT_ONCE.min(size - done);
            let piece = match self.read_piece(from, source.wrapping_add(done), step) {
                Ok(piece) => piece,
                Err(status) => return (done, Err(status)),
            };
            let (wrote, result) = self.write_piece(into, to.wrapping_add(done), piece);
            done += wrote;
            if result.is_err() {
                return (done, result);
            }
        }
        (done, Ok(()))
    }
}
