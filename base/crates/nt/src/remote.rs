// SPDX-License-Identifier: LGPL-2.1-or-later
//! 对别的进程的内存做事（文档「VirtualAllocEx」「WriteProcessMemory」「VirtualQueryEx」「MapViewOfFile3」这些）：
//! 每个底座进程只管得了自己的内存表，所以整个调用交到那边去跑，用的是同一个处理函数。
//!
//! 这里只管「一个调用的哪个参数指着什么」（[`shape`]，照公开文档的参数表），把参数连同指着的内容打成一包（[`Parcel`]），
//! 回来以后写回程序给的地方（[`Parcel::settle`]）。交过去、在那边跑在 `base-host` 的 `calls/remote.rs`。
//! 真 Windows 的答案是 tools/nt-answers/firefox/xmem.c。

use crate::{Memory, Status};

/// 一个参数是什么
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// 就是个数（地址、大小、标志）：照原样交
    Value,
    /// 进程句柄：到了那边就是它自己
    Process,
    /// 共享内存的句柄：对象跟着过去
    Section,
    /// 指着这么多字节，读了再写回（可以是空的）
    Both(u32),
    /// 指着第几个参数说的那么多字节，只读。那个参数是 ULONG：高 32 位是没清掉的旧东西，不看
    In(usize),
    /// 同上，要写回
    Out(usize),
    /// 同上，说多长的是 SIZE_T，64 位都算
    OutWide(usize),
    /// 指着 MEM_EXTENDED_PARAMETER 的数组，第几个参数说有几项
    Extended(usize),
}

/// 哪些调用能交到别的进程去做、参数一个个是什么。读、写内存的不在这里（[`Parcel::copy`]）。
///
/// 参数表照公开文档：「ZwAllocateVirtualMemory」「ZwFreeVirtualMemory」「ZwMapViewOfSection」「ZwUnmapViewOfSection」
/// 「ZwFlushVirtualMemory」「NtQueryInformationProcess」；没有公开的照对应的 Win32 函数（「VirtualProtectEx」「VirtualQueryEx」
/// 「VirtualAlloc2」「MapViewOfFile3」「UnmapViewOfFile2」）和 Wine 的 include/winternl.h（只取次序）
pub fn shape(name: &str) -> Option<&'static [Kind]> {
    use Kind::*;
    Some(match name {
        "NtAllocateVirtualMemory" => &[Process, Both(8), Value, Both(8), Value, Value],
        "NtAllocateVirtualMemoryEx" => &[Process, Both(8), Both(8), Value, Value, Extended(6), Value],
        "NtFreeVirtualMemory" => &[Process, Both(8), Both(8), Value],
        "NtProtectVirtualMemory" => &[Process, Both(8), Both(8), Value, Both(4)],
        "NtQueryVirtualMemory" => &[Process, Value, Value, OutWide(4), Value, Both(8)],
        "NtFlushVirtualMemory" => &[Process, Both(8), Both(8), Both(16)],
        "NtMapViewOfSection" => &[Section, Process, Both(8), Value, Value, Both(8), Both(8), Value, Value, Value],
        "NtMapViewOfSectionEx" => &[Section, Process, Both(8), Both(8), Both(8), Value, Value, Extended(8), Value],
        "NtUnmapViewOfSection" => &[Process, Value],
        "NtUnmapViewOfSectionEx" => &[Process, Value, Value],
        "NtQueryInformationProcess" => &[Process, Value, Out(3), Value, Both(4)],
        "NtSetInformationProcess" => &[Process, Value, In(3), Value],
        _ => return None,
    })
}

/// 参数指着的一块。`points` 是里头哪几个 8 字节又指着别的哪块（扩展参数指着它的要求）
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Piece {
    pub bytes: Vec<u8>,
    pub writes: bool,
    pub points: Vec<(u32, u32)>,
}

/// 要写回的一块：在那边的地址、现在的内容
pub type Answer = (u64, Vec<u8>);

/// 打好包的一个参数
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Argument {
    Value(u64),
    Piece(u32),
    Process,
    Section,
}

/// 一个调用：参数，和它们指着的
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Parcel {
    pub arguments: Vec<Argument>,
    pub pieces: Vec<Piece>,
}

/// 读、写别人的内存一次搬多少。真 Windows（tools/nt-answers/firefox/xpart.c，自己的、别的进程的都一样）从头起每 14 页一块：
/// 来源要整块都能读，有一点不能读这块就一个字节也不给（`10000_of_18000` 给了 e000，`1000_of_2000` 是 0）
pub const COPY_AT_ONCE: u64 = 0xE000;
/// 指着的一块最多多大：查进程、问内存的都用不到这么大
const LARGEST: u64 = 0x4_0000;
/// 扩展参数最多几项。文档列出来的种类一共不到十种，每种最多给一次
const MOST_EXTENDED: u64 = 16;

impl Parcel {
    /// 照 `kinds` 把 `arguments` 打包。指着的地方读不了、要写回的写不了答 C0000005（真 Windows 的 `alloc_null`）；
    /// 太大的答 [`Status::NOT_IMPLEMENTED`]
    pub fn pack(kinds: &[Kind], arguments: &[u64], memory: &impl Memory) -> Result<Parcel, Status> {
        let mut parcel = Parcel::default();
        for (kind, &value) in kinds.iter().zip(arguments) {
            let wide = |which: usize| arguments.get(which).copied().unwrap_or(0);
            let short = |which: usize| wide(which) & 0xffff_ffff;
            let argument = match *kind {
                Kind::Process => Argument::Process,
                Kind::Section => Argument::Section,
                Kind::Both(size) => parcel.piece(value, size.into(), true, memory)?,
                Kind::In(which) => parcel.piece(value, short(which), false, memory)?,
                Kind::Out(which) => parcel.piece(value, short(which), true, memory)?,
                Kind::OutWide(which) => parcel.piece(value, wide(which), true, memory)?,
                Kind::Extended(which) => parcel.extended(value, short(which), memory)?,
                Kind::Value => Argument::Value(value),
            };
            parcel.arguments.push(argument);
        }
        Ok(parcel)
    }

    /// 读（`source` 是 None）、写别人的内存的一块：从 `at` 起 `size` 个字节。头一块是内容，后一块是做了多少
    pub fn copy(at: u64, size: u64, source: Option<Vec<u8>>) -> Parcel {
        let reads = source.is_none();
        let content = Piece { bytes: source.unwrap_or_else(|| vec![0; size as usize]), writes: reads, points: vec![] };
        let done = Piece { bytes: vec![0; 8], writes: true, points: vec![] };
        let arguments =
            vec![Argument::Process, Argument::Value(at), Argument::Piece(0), Argument::Value(size), Argument::Piece(1)];
        Parcel { arguments, pieces: vec![content, done] }
    }

    /// `at` 起的 `length` 个字节单独放一块。空指针、长度是 0 的照原样交过去，那边的处理函数去说
    fn piece(&mut self, at: u64, length: u64, writes: bool, memory: &impl Memory) -> Result<Argument, Status> {
        if at == 0 || length == 0 {
            return Ok(Argument::Value(at));
        }
        if length > LARGEST {
            return Err(Status::NOT_IMPLEMENTED);
        }
        // 要写回的也先读过来：那边没写到的，写回时还是原来的
        let mut bytes = vec![0; length as usize];
        if !memory.read(at, &mut bytes) || writes && !memory.can_write(at, bytes.len()) {
            return Err(Status::ACCESS_VIOLATION);
        }
        self.pieces.push(Piece { bytes, writes, points: Vec::new() });
        Ok(Argument::Piece(self.pieces.len() as u32 - 1))
    }

    /// 文档「MEM_EXTENDED_PARAMETER」：每项 16 字节，前 8 字节的低 8 位是种类，后 8 字节是值；
    /// 种类 1（MemExtendedParameterAddressRequirements）的值指着 24 字节的 MEM_ADDRESS_REQUIREMENTS
    fn extended(&mut self, at: u64, count: u64, memory: &impl Memory) -> Result<Argument, Status> {
        const EACH: usize = 16;
        const REQUIREMENTS: (u8, u64) = (1, 24);
        if count > MOST_EXTENDED {
            return Err(Status::INVALID_PARAMETER);
        }
        let list = self.piece(at, count * EACH as u64, false, memory)?;
        let Argument::Piece(index) = list else { return Ok(list) };
        let bytes = self.pieces[index as usize].bytes.clone();
        for (which, item) in bytes.as_chunks::<EACH>().0.iter().enumerate() {
            let value = item.last_chunk::<8>().map_or(0, |value| u64::from_le_bytes(*value));
            if item[0] == REQUIREMENTS.0 {
                if let Argument::Piece(to) = self.piece(value, REQUIREMENTS.1, false, memory)? {
                    self.pieces[index as usize].points.push(((which * EACH + 8) as u32, to));
                }
            }
        }
        Ok(list)
    }

    /// 那边跑以前：每块放好以后在哪（`at`），互相指着的改成那边的地址，答每个参数是多少。
    /// `process`、`section` 是那边的句柄
    pub fn unfold(&mut self, at: &[u64], process: u64, section: u64) -> Option<Vec<u64>> {
        for piece in &mut self.pieces {
            for &(offset, to) in &piece.points {
                let place = piece.bytes.get_mut(offset as usize..)?.first_chunk_mut::<8>()?;
                *place = at.get(to as usize)?.to_le_bytes();
            }
        }
        let value = |argument: &Argument| {
            Some(match *argument {
                Argument::Value(value) => value,
                Argument::Piece(which) => *at.get(which as usize)?,
                Argument::Process => process,
                Argument::Section => section,
            })
        };
        self.arguments.iter().map(value).collect()
    }

    /// 那边跑完了：`answers` 是要写回的每一块现在的内容（按 `pieces` 的次序，不写回的不在里头），`there` 是那块在那边的哪里。
    /// 写到程序给的地方。名字这类答案开头是一个 UNICODE_STRING，它的 Buffer 指着这一块里面（`mapped_name`、`image_name`
    /// 的 inside）：在那边是那边的地址，换成这边的
    pub fn settle(&self, arguments: &[u64], answers: Vec<Answer>, memory: &impl Memory) -> Result<(), Status> {
        let mut answers = answers.into_iter();
        for (argument, &at) in self.arguments.iter().zip(arguments) {
            let Argument::Piece(which) = argument else { continue };
            if !self.pieces.get(*which as usize).is_some_and(|piece| piece.writes) {
                continue;
            }
            let Some((there, mut bytes)) = answers.next() else { return Err(Status::UNSUCCESSFUL) };
            if let Some(buffer) = bytes.get_mut(8..).and_then(|rest| rest.first_chunk_mut::<8>()) {
                let offset = u64::from_le_bytes(*buffer).wrapping_sub(there);
                if (16..self.pieces[*which as usize].bytes.len() as u64).contains(&offset) {
                    *buffer = (at + offset).to_le_bytes();
                }
            }
            if !memory.write(at, &bytes) {
                return Err(Status::ACCESS_VIOLATION);
            }
        }
        Ok(())
    }

    /// 交过去时的样子：小端，一个个数
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        let number = |out: &mut Vec<u8>, value: usize| out.extend_from_slice(&(value as u32).to_le_bytes());
        number(&mut out, self.arguments.len());
        for argument in &self.arguments {
            let (kind, value) = match *argument {
                Argument::Value(value) => (0, value),
                Argument::Piece(which) => (1, which.into()),
                Argument::Process => (2, 0),
                Argument::Section => (3, 0),
            };
            out.push(kind);
            out.extend_from_slice(&u64::to_le_bytes(value));
        }
        number(&mut out, self.pieces.len());
        for piece in &self.pieces {
            out.push(piece.writes.into());
            number(&mut out, piece.points.len());
            for &(offset, to) in &piece.points {
                number(&mut out, offset as usize);
                number(&mut out, to as usize);
            }
            number(&mut out, piece.bytes.len());
            out.extend_from_slice(&piece.bytes);
        }
        out
    }

    /// [`Parcel::encode`] 反过来。不是那个样子的是 None
    pub fn decode(mut from: &[u8]) -> Option<Parcel> {
        fn take<const N: usize>(from: &mut &[u8]) -> Option<[u8; N]> {
            let (head, rest) = from.split_first_chunk::<N>()?;
            *from = rest;
            Some(*head)
        }
        fn number(from: &mut &[u8]) -> Option<u32> {
            take(from).map(u32::from_le_bytes)
        }
        let from = &mut from;
        let mut parcel = Parcel::default();
        for _ in 0..number(from)? {
            let ([kind], value) = (take::<1>(from)?, u64::from_le_bytes(take(from)?));
            parcel.arguments.push(match kind {
                0 => Argument::Value(value),
                1 => Argument::Piece(value.try_into().ok()?),
                2 => Argument::Process,
                3 => Argument::Section,
                _ => return None,
            });
        }
        for _ in 0..number(from)? {
            let writes = take::<1>(from)? != [0];
            let points = (0..number(from)?).map(|_| Some((number(from)?, number(from)?))).collect::<Option<_>>()?;
            let length = number(from)? as usize;
            let bytes = from.get(..length)?.to_vec();
            *from = &from[length..];
            parcel.pieces.push(Piece { bytes, writes, points });
        }
        from.is_empty().then_some(parcel)
    }
}
