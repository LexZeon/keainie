// SPDX-License-Identifier: LGPL-2.1-or-later
//! 一次可能要等的读写（异步请求）怎么收尾：写 IO_STATUS_BLOCK、触发事件、排完成例程、往完成端口放包，几样一起。
//!
//! 依据：公开文档「NtReadFile」「NtDeviceIoControlFile」的参数说明、「Synchronous and Asynchronous I/O」「I/O Completion Ports」：
//! - 当场答了错误的，什么都不碰（不写 IO_STATUS_BLOCK、不触发事件、不来包）；
//! - 当场成了的，和后来才成的一样收尾，只是文件设了「成功了不要包」时不来包；
//! - 没给事件的，等文件自己的句柄（文件对象在有请求挂着时不算触发，做完了算触发）；给了事件的只碰事件；
//! - 完成例程排给提出请求的那条线程，它能被叫醒地等着时才跑，参数是程序给的值、IO_STATUS_BLOCK、0。
//!
//! 挂着的请求只拿着完成端口的关联，不拿着文件：最后一个句柄关了，文件照样关，挂着的都撤掉（[`crate::net`]、[`crate::pipes`]）。

use crate::memory::ProgramMemory;
use base_nt::apc::Apc;
use base_nt::completion::Completion;
use base_nt::thread::Thread;
use base_nt::traffic::{Way, TRAFFIC};
use base_nt::Memory as _;
use base_nt::{Event, Status};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

/// 挂着几个。只剩一条线程、又要一直等时，有它们在就不算「没人能触发」
static WAITING: AtomicUsize = AtomicUsize::new(0);

pub fn any_waiting() -> bool {
    WAITING.load(Ordering::Acquire) > 0
}

/// 挂着的一个，不走 [`Request`] 的也这样算（[`crate::watch`]）：建的时候加，丢掉就减
#[derive(Debug)]
pub struct Waiting(());

impl Waiting {
    #[allow(clippy::new_without_default)]
    pub fn new() -> Waiting {
        WAITING.fetch_add(1, Ordering::AcqRel);
        Waiting(())
    }
}

impl Drop for Waiting {
    fn drop(&mut self) {
        one_less();
    }
}

/// 挂着的少了一个。一个都没有了，只剩一条线程在等的要重新判断还有没有人能触发；还有别的挂着时答案不变，不叫醒谁。
/// 以前每做完一个都把所有睡着的叫起来：VS Code 的主进程开门那二十秒里白叫了七万七千次，占大半个核
fn one_less() {
    if was_last(&WAITING) {
        base_nt::wait::changed();
    }
}

/// 减一个，减的是不是最后一个
fn was_last(waiting: &AtomicUsize) -> bool {
    waiting.fetch_sub(1, Ordering::AcqRel) == 1
}

/// 程序自己的那个 IO_STATUS_BLOCK 在哪。32 位程序的系统调用经 wow64.dll 来，`iosb` 是它在自己栈上临时摆的一个 64 位的，
/// 一回去就没了，里面先写着程序那一个的地址（照 Wine 的 wow64.dll 的 `iosb_32to64`，LGPL，只看了接口；
/// 做完时它见里面还是这个地址，就知道底座已经直接写过了）
pub fn program_block(iosb: u64) -> u64 {
    if !base_nt::wow::is_on() {
        return iosb;
    }
    let mut at = [0; 8];
    if ProgramMemory::new().read(iosb, &mut at) {
        u64::from_ne_bytes(at)
    } else {
        0
    }
}

/// 往 [`program_block`] 写结果：64 位的两个 8 字节，32 位的两个 4 字节。
/// 状态最后写：别的线程只看它就知道做完了没有（文档「HasOverlappedIoCompleted」）
pub fn put_block(at: u64, status: Status, information: u64) {
    let memory = ProgramMemory::new();
    for (field, value, size) in block_writes(base_nt::wow::is_on(), status, information) {
        memory.write(at + field, &value.to_ne_bytes()[..size]);
    }
}

/// [`put_block`] 依次写哪几格：离开头多远、写什么、几个字节
fn block_writes(narrow: bool, status: Status, information: u64) -> [(u64, u64, usize); 2] {
    let size = if narrow { 4 } else { 8 };
    [(size as u64, information, size), (0, status.0.into(), 4)]
}

/// 一次请求做完以后要告诉谁
#[derive(Debug)]
pub struct Request {
    /// 程序的 IO_STATUS_BLOCK 在哪（[`program_block`]）
    pub iosb: u64,
    pub event: Option<Arc<Event>>,
    /// 完成例程，和要跑它的线程
    pub apc: Option<(Arc<Thread>, u64)>,
    /// 程序给的值（kernel32 给的是 OVERLAPPED 的地址）
    pub value: u64,
    pub completion: Arc<Completion>,
    /// 文件对象自己触发了没有。当场答完的控制码不碰它（Net/handle：建好的套接字等不到），是空的
    pub signal: Option<Arc<Event>>,
    /// 提出它的线程（CancelIo 只撤自己的）
    pub thread: u64,
    /// NtReadFile、NtWriteFile 提的：做完了把字节算进 [`base_nt::traffic`]；别的（控制码）不算
    pub counts: Option<Way>,
    /// 已经答过 PENDING 了
    waiting: bool,
}

impl Request {
    pub fn new(iosb: u64, value: u64, completion: Arc<Completion>, signal: Arc<Event>) -> Request {
        let (event, apc, signal, iosb) = (None, None, Some(signal), program_block(iosb));
        Request { iosb, event, apc, value, completion, signal, thread: 0, counts: None, waiting: false }
    }

    /// 要等：文件的句柄从现在起不算触发，答 PENDING
    pub fn wait(&mut self) -> Status {
        if !self.waiting {
            self.waiting = true;
            WAITING.fetch_add(1, Ordering::AcqRel);
            if let (None, Some(signal)) = (&self.event, &self.signal) {
                signal.reset();
            }
        }
        Status::PENDING
    }

    /// 答过 PENDING 没有
    pub fn is_waiting(&self) -> bool {
        self.waiting
    }

    /// 做完了。答的就是这次系统调用该答的（还没答过 PENDING 的话）。当场答警告（80000005，消息没读完）而文件关联了完成端口的，
    /// 真 Windows 当成后来才做完的：答 PENDING，包总来，设了「成功了不要包」也来（Pipes/port_more、port_skip_more、both_more）
    pub fn finish(mut self, status: Status, information: u64) -> Status {
        if !self.waiting && status.0 >> 30 == 2 && self.apc.is_none() && self.completion.has_port() {
            let pending = self.wait();
            self.finish(status, information);
            return pending;
        }
        // 当场答错误（最高两位是 11）：什么都不碰
        if !self.waiting && status.0 >> 30 == 3 {
            return status;
        }
        if let Some(way) = self.counts {
            TRAFFIC.moved(way, information);
        }
        put_block(self.iosb, status, information);
        if let Some(event) = self.event.as_ref().or(self.signal.as_ref()) {
            event.set();
        }
        match &self.apc {
            Some((thread, function)) => {
                thread.apcs().push(Apc { function: *function, arguments: [self.value, self.iosb, 0] });
            }
            None => self.completion.done(self.value, status, information, !self.waiting),
        }
        status
    }
}

impl Drop for Request {
    fn drop(&mut self) {
        if self.waiting {
            one_less();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use base_nt::completion::{Packet, Port, FILE_SKIP_COMPLETION_PORT_ON_SUCCESS};

    /// 还有别的挂着时，做完一个不去叫醒谁
    #[test]
    fn only_the_last_one_wakes_everyone() {
        let waiting = AtomicUsize::new(3);
        assert_eq!([(); 3].map(|()| was_last(&waiting)), [false, false, true]);
    }

    /// 状态最后写：别的线程看着它，见到做完了就去读长度。32 位的两格各 4 个字节，不碰后面的
    #[test]
    fn the_status_is_written_last() {
        let written = |narrow| {
            let mut block = [0xcc; 16];
            for (field, value, size) in block_writes(narrow, Status::BUFFER_OVERFLOW, 0x1_0000_0002) {
                block[field as usize..][..size].copy_from_slice(&value.to_ne_bytes()[..size]);
            }
            block
        };
        let status = Status::BUFFER_OVERFLOW.0.to_ne_bytes();
        let mut wide = [0xcc; 16];
        wide[..4].copy_from_slice(&status);
        wide[8..].copy_from_slice(&0x1_0000_0002u64.to_ne_bytes());
        let mut narrow = [0xcc; 16];
        narrow[..4].copy_from_slice(&status);
        narrow[4..8].copy_from_slice(&2u32.to_ne_bytes());
        assert_eq!((written(false), written(true)), (wide, narrow));
        assert_eq!([false, true].map(|narrow| block_writes(narrow, Status(0), 0)[1].0), [0, 0]);
    }

    struct Setup {
        iosb: Box<[u64; 2]>,
        port: Arc<Port>,
        completion: Arc<Completion>,
        signal: Arc<Event>,
        event: Arc<Event>,
    }

    fn setup() -> Setup {
        let (port, completion) = (Arc::new(Port::default()), Arc::new(Completion::default()));
        completion.associate(port.clone(), 7).unwrap();
        Setup {
            iosb: Box::new([0x55; 2]),
            port,
            completion,
            signal: Arc::new(Event::new(false, true)),
            event: Arc::new(Event::default()),
        }
    }

    impl Setup {
        fn request(&self) -> Request {
            let at = self.iosb.as_ptr() as u64;
            let mut request = Request::new(at, 0x99, self.completion.clone(), self.signal.clone());
            request.event = Some(self.event.clone());
            request
        }
    }

    #[test]
    fn an_immediate_error_touches_nothing() {
        let s = setup();
        assert_eq!(s.request().finish(Status::ACCESS_DENIED, 3), Status::ACCESS_DENIED);
        assert_eq!((*s.iosb, s.event.is_set(), s.port.is_empty()), ([0x55; 2], false, true));
    }

    #[test]
    fn success_tells_everyone_and_can_skip_the_packet() {
        let s = setup();
        assert_eq!(s.request().finish(Status::SUCCESS, 3), Status::SUCCESS);
        assert_eq!((s.iosb[0] as u32, s.iosb[1], s.event.is_set()), (0, 3, true));
        assert_eq!(s.port.take(9), [Packet { key: 7, value: 0x99, status: Status::SUCCESS, information: 3 }]);
        s.completion.set_flags(FILE_SKIP_COMPLETION_PORT_ON_SUCCESS);
        s.request().finish(Status::SUCCESS, 3);
        assert!(s.port.is_empty());
    }

    /// Pipes/port_more、port_skip_more、no_port_more
    #[test]
    fn a_warning_with_a_port_answers_pending() {
        let s = setup();
        s.completion.set_flags(FILE_SKIP_COMPLETION_PORT_ON_SUCCESS);
        assert_eq!(s.request().finish(Status::BUFFER_OVERFLOW, 3), Status::PENDING);
        assert_eq!((s.iosb[0] as u32, s.iosb[1], s.port.take(9).len()), (Status::BUFFER_OVERFLOW.0, 3, 1));
        let alone = Request::new(s.iosb.as_ptr() as u64, 9, Arc::new(Completion::default()), s.signal.clone());
        assert_eq!(alone.finish(Status::BUFFER_OVERFLOW, 4), Status::BUFFER_OVERFLOW);
        assert_eq!(s.iosb[1], 4);
    }

    /// NtReadFile、NtWriteFile 提的做完了才算字节（NtQueryInformationProcess/io_pipe_read_done）；控制码的、当场就错的不算
    #[test]
    fn bytes_count_when_the_request_is_done() {
        let s = setup();
        // 别的测试也可能在写，只看多了多少里头有没有这一笔：这么大的只有这里有
        const MANY: u64 = 1 << 40;
        let written = || TRAFFIC.counters()[4] / MANY;
        let before = written();
        s.request().finish(Status::SUCCESS, MANY);
        let ask = || {
            let mut request = s.request();
            request.counts = Some(Way::Write);
            request
        };
        ask().finish(Status::ACCESS_DENIED, MANY);
        let mut request = ask();
        request.wait();
        assert_eq!(written(), before);
        request.finish(Status::SUCCESS, MANY);
        assert_eq!(written(), before + 1);
    }

    /// 等过的：文件自己不算触发了，做完才算；错误也写、也来包，不管「成功了不要包」
    #[test]
    fn a_waiting_request_tells_even_its_errors() {
        let s = setup();
        s.completion.set_flags(FILE_SKIP_COMPLETION_PORT_ON_SUCCESS);
        let mut request = s.request();
        assert_eq!(request.wait(), Status::PENDING);
        assert!(s.signal.is_set() && any_waiting(), "给了事件的不碰文件自己");
        request.finish(Status::PIPE_BROKEN, 0);
        assert_eq!((s.iosb[0] as u32, s.iosb[1]), (Status::PIPE_BROKEN.0, 0));
        assert!(s.event.is_set());
        assert_eq!(s.port.take(9).len(), 1);
        let mut request = s.request();
        request.event = None;
        request.wait();
        assert!(!s.signal.is_set(), "没给事件的等文件自己");
        request.finish(Status::SUCCESS, 0);
        assert!(s.signal.is_set());
    }
}
