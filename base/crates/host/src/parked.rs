// SPDX-License-Identifier: LGPL-2.1-or-later
//! 设备 `\\.\KeainieParked`：一头是程序的请求先挂着，另一头照号把它们做完。
//!
//! 我们自己写的 dll 要给程序一个「能等、能撤、能接完成端口」的句柄时用它（现在是 `base/dlls/httpapi.c` 的请求队列）：
//! 什么时候做完、答什么由 dll 定，事件、完成例程、完成端口、CancelIoEx、关句柄都照 [`crate::request`] 走，dll 不用自己再编一套。
//! 三个控制码，给的东西都是 8 个字节一格：
//! - [`PARK`]：`[号]`，这个请求先挂着，答 PENDING；放回答的地方（输出那两个参数）也记下；
//! - [`FINISH`]：`[号, 状态, 多少字节]` 后面跟着数据：把数据抄到那个请求放回答的地方，做完它。已经撤了的答 C0000225，
//!   什么都没抄，dll 再给下一个；抄和撤在同一把锁里，撤了以后不会再碰程序的内存；
//! - [`ANSWER`]：`[0, 状态, 多少字节]` 后面跟着数据：这个请求自己当场做完。
//!
//! 只在一个进程里头用；号由 dll 起，不重。

use crate::request::Request;
use base_nt::{Memory, Status};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// 文档「Defining I/O Control Codes」：设备 0x12（FILE_DEVICE_NETWORK）、0x800 起是厂家自己的、METHOD_NEITHER、谁都行
const fn code(function: u32) -> u32 {
    0x12 << 16 | function << 2 | 3
}
pub const PARK: u32 = code(0x801);
pub const FINISH: u32 = code(0x802);
pub const ANSWER: u32 = code(0x803);

/// 给的东西里前面几格
pub struct Asked<'a> {
    pub number: u64,
    pub status: Status,
    pub information: u64,
    pub data: &'a [u8],
}

impl Asked<'_> {
    pub fn read(input: &[u8]) -> Result<Asked<'_>, Status> {
        let (cells, _) = input.as_chunks::<8>();
        let cell = |at: usize| cells.get(at).map_or(0, |bytes| u64::from_le_bytes(*bytes));
        if cells.is_empty() {
            return Err(Status::INVALID_PARAMETER);
        }
        let (status, data) = (Status(cell(1) as u32), input.get(24..).unwrap_or(&[]));
        Ok(Asked { number: cell(0), status, information: cell(2), data })
    }
}

#[derive(Debug)]
struct One {
    number: u64,
    request: Request,
    /// 放回答的地方和长度
    at: u64,
    room: usize,
}

/// 打开的一个
#[derive(Debug, Default)]
pub struct Parked {
    all: Mutex<Vec<One>>,
}

impl Parked {
    fn all(&self) -> MutexGuard<'_, Vec<One>> {
        self.all.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn park(self: &Arc<Self>, number: u64, mut request: Request, (at, room): (u64, usize)) -> Status {
        let mut all = self.all();
        let status = request.wait();
        all.push(One { number, request, at, room });
        status
    }

    pub fn finish(&self, memory: &impl Memory, asked: &Asked<'_>) -> Status {
        let mut all = self.all();
        let Some(at) = all.iter().position(|one| one.number == asked.number) else {
            return base_nt::socket::status::NOT_FOUND;
        };
        let one = all.remove(at);
        // 程序在等的时候把那块内存还了的，和真 Windows 一样答 C0000005
        let status = if put(memory, (one.at, one.room), asked.data) { asked.status } else { Status::ACCESS_VIOLATION };
        drop(all);
        one.request.finish(status, asked.information);
        Status::SUCCESS
    }

    /// 还有没有人等着 `number`
    pub fn has(&self, number: u64) -> bool {
        self.all().iter().any(|one| one.number == number)
    }

    /// 撤掉挂着的，答撤了几个
    pub fn cancel(&self, wanted: impl Fn(&Request) -> bool) -> usize {
        let mut all = self.all();
        let (gone, stay): (Vec<One>, _) = std::mem::take(&mut *all).into_iter().partition(|one| wanted(&one.request));
        *all = stay;
        drop(all);
        let count = gone.len();
        for one in gone {
            one.request.finish(base_nt::socket::status::CANCELLED, 0);
        }
        count
    }
}

/// 抄回答，放不下的那截不抄
pub fn put(memory: &impl Memory, (at, room): (u64, usize), data: &[u8]) -> bool {
    let data = &data[..data.len().min(room)];
    data.is_empty() || memory.write(at, data)
}

#[cfg(test)]
mod tests {
    use super::*;
    use base_nt::completion::{Completion, Port};
    use base_nt::Event;

    struct Bench {
        port: Arc<Port>,
        completion: Arc<Completion>,
        signal: Arc<Event>,
        block: Box<[u64; 2]>,
        room: Box<[u8; 8]>,
    }

    impl Bench {
        fn new() -> Bench {
            let (port, completion) = (Arc::new(Port::default()), Arc::new(Completion::default()));
            completion.associate(port.clone(), 7).unwrap();
            let signal = Arc::new(Event::new(false, true));
            Bench { port, completion, signal, block: Box::new([0; 2]), room: Box::new([0; 8]) }
        }

        fn request(&self, value: u64) -> Request {
            Request::new(self.block.as_ptr() as u64, value, self.completion.clone(), self.signal.clone())
        }

        fn place(&self) -> (u64, usize) {
            (self.room.as_ptr() as u64, 5)
        }

        /// 来了的包：程序给的值、状态、多少字节
        fn packets(&self) -> Vec<(u64, u32, u64)> {
            self.port.take(9).iter().map(|p| (p.value, p.status.0, p.information)).collect()
        }
    }

    fn asked(number: u64, data: &[u8]) -> Asked<'_> {
        Asked { number, status: Status::SUCCESS, information: 99, data }
    }

    /// 照号做完，不照先后；数据只抄放得下的
    #[test]
    fn requests_finish_by_number() {
        let (bench, parked) = (Bench::new(), Arc::new(Parked::default()));
        for number in 1..=3 {
            assert_eq!(parked.park(number, bench.request(number * 10), bench.place()), Status::PENDING);
        }
        let memory = crate::memory::ProgramMemory::new();
        assert_eq!(parked.finish(&memory, &asked(2, b"abcdefgh")), Status::SUCCESS);
        assert_eq!((&*bench.room, bench.packets()), (b"abcde\0\0\0", vec![(20, 0, 99)]));
        assert_eq!(parked.finish(&memory, &asked(2, b"")), base_nt::socket::status::NOT_FOUND);
        assert_eq!(parked.finish(&memory, &asked(1, b"")), Status::SUCCESS);
        assert_eq!(bench.packets(), vec![(10, 0, 99)]);
    }

    /// 撤了的：来一个 C0000120 的包，以后再按这个号做完什么都不碰
    #[test]
    fn a_cancelled_request_is_never_written_to() {
        let (bench, parked) = (Bench::new(), Arc::new(Parked::default()));
        parked.park(1, bench.request(10), bench.place());
        parked.park(2, bench.request(20), bench.place());
        assert_eq!(parked.cancel(|r| r.value == 10), 1);
        assert_eq!(bench.packets(), vec![(10, 0xC000_0120, 0)]);
        let memory = crate::memory::ProgramMemory::new();
        assert_eq!(parked.finish(&memory, &asked(1, b"abc")), base_nt::socket::status::NOT_FOUND);
        assert_eq!((&*bench.room, parked.cancel(|_| true)), (&[0; 8], 1));
    }

    #[test]
    fn what_was_asked_is_read_in_cells() {
        let input = [&1u64.to_le_bytes()[..], &0x8000_0005u64.to_le_bytes(), &3u64.to_le_bytes(), b"xy"].concat();
        let asked = Asked::read(&input).unwrap();
        assert_eq!((asked.number, asked.status.0, asked.information, asked.data), (1, 0x8000_0005, 3, &b"xy"[..]));
        assert_eq!(Asked::read(&input[..8]).unwrap().data, b"");
        assert!(Asked::read(&input[..7]).is_err());
    }
}
