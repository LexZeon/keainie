// SPDX-License-Identifier: LGPL-2.1-or-later
//! 命名管道的规矩（ADR 0173）：建一个实例行不行、打开另一端行不行、管道的样子和方式怎么答怎么改。不碰 Mac，管道真的怎么连在 host 那边。
//! 依据：文档「NtCreateNamedPipeFile function」（14 个参数）、[MS-FSCC]「FilePipeInformation」「FilePipeLocalInformation」，
//! 和真 Windows 的答案（tools/nt-answers/q_pipe.h、pipes.c（写成 Pipes/题），题号写在规则旁边）。

use crate::file::{self, File, FileInformation, Open, FILE_OPENED, FILE_READ_DATA, FILE_WRITE_DATA};
use crate::handles::Handles;
use crate::{Host, Memory, Object, Status};
use std::sync::Arc;

/// 文档「NtCreateFile」的 CreateDisposition：管道只认这三种
const FILE_OPEN: u32 = 1;
const FILE_CREATE: u32 = 2;
const FILE_OPEN_IF: u32 = 3;
/// 文档「NtCreateFile」的共享方式
const FILE_SHARE_READ: u32 = 1;
const FILE_SHARE_WRITE: u32 = 2;
const FILE_DIRECTORY_FILE: u32 = 1;
/// 文档「NtCreateFile」：FILE_CREATED 2
pub const FILE_CREATED: u64 = 2;

/// 一个管道定下来就不变的：哪个方向许另一端用（共享方式）、最多几个实例、是不是一条一条的消息；两个配额是每个实例自己的。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shape {
    pub share: u32,
    pub most: u32,
    pub message: bool,
    pub inbound: u32,
    pub outbound: u32,
}

/// 建管道时没说默认等多久（给 0）的，WaitNamedPipe 等多久：文档「CreateNamedPipeW」的 nDefaultTimeOut，50 毫秒（Wait/default_0）
pub const DEFAULT_WAIT: std::time::Duration = std::time::Duration::from_millis(50);

/// CreatePipe 建的那种（chromium/pipeinfo.c 的 PI/anonymous_read：字节流、两个方向、一个实例、两个配额都是 4096）
pub const ANONYMOUS: Shape =
    Shape { share: FILE_SHARE_READ | FILE_SHARE_WRITE, most: 1, message: false, inbound: 0x1000, outbound: 0x1000 };

/// 管道现在怎样（[MS-FSCC]「FilePipeLocalInformation」的 NamedPipeState）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Disconnected = 1,
    Listening = 2,
    Connected = 3,
    /// 对面关了
    Closing = 4,
}

/// 一端的方式（[MS-FSCC]「FilePipeInformation」）：读的时候一条一条地读，还是当字节流；做不了的时候等不等。
/// 每一端自己的：建的那端照建的时候给的，打开的那端一开始是字节流、等（Pipes/msg_server、msg_client）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Mode {
    pub message: bool,
    pub no_wait: bool,
}

/// 第 23 类：方式，两个 ULONG，能查能设
pub const FILE_PIPE_INFORMATION: u32 = 23;
/// 第 24 类：样子，10 个 ULONG，只能查
pub const FILE_PIPE_LOCAL_INFORMATION: u32 = 24;

impl Mode {
    /// 两个数只能是 0、1，字节流的管道不能一条一条地读，都是 C000000D（Pipes/set_23_bad、set_23_bad_wait、anon_set_message）
    pub fn new(message_type: bool, read: u32, completion: u32) -> Result<Mode, Status> {
        if read > 1 || completion > 1 || read == 1 && !message_type {
            return Err(Status::INVALID_PARAMETER);
        }
        Ok(Mode { message: read == 1, no_wait: completion == 1 })
    }
    pub fn bytes(self) -> [u8; 8] {
        let mut out = [0; 8];
        (out[0], out[4]) = (self.message.into(), self.no_wait.into());
        out
    }
    pub fn pack(self) -> u32 {
        u32::from(self.message) | u32::from(self.no_wait) << 1
    }
    pub fn unpack(bits: u32) -> Mode {
        Mode { message: bits & 1 != 0, no_wait: bits & 2 != 0 }
    }
}

impl Shape {
    /// 第 24 类（[MS-FSCC]「FilePipeLocalInformation」）。方向按建的那端说：只许对面写是进来 0，只许对面读是出去 1，
    /// 都许是 2；两个配额两端答得一样，能写多少是这一端往外写的那个（Pipes/msg_server、msg_client、listening）。
    /// Pipes/anon_write_3、full_shape：扣掉对面未读的字节，超过配额答 0。
    pub fn local(&self, server: bool, instances: u32, readable: u32, unread: u32, state: State) -> [u8; 40] {
        let way = match self.share & (FILE_SHARE_READ | FILE_SHARE_WRITE) {
            FILE_SHARE_WRITE => 0,
            FILE_SHARE_READ => 1,
            _ => 2,
        };
        let room = if server { self.outbound } else { self.inbound };
        let numbers = [
            self.message.into(),
            way,
            self.most,
            instances,
            self.inbound,
            readable,
            self.outbound,
            room.saturating_sub(unread),
            state as u32,
            server.into(),
        ];
        let mut out = [0; 40];
        for (place, number) in out.as_chunks_mut::<4>().0.iter_mut().zip(numbers) {
            place.copy_from_slice(&number.to_le_bytes());
        }
        out
    }
    /// 两个配额之和：管道两头的第 5 类都拿它当分配量（[`standard`]）
    pub fn quota(&self) -> u64 {
        u64::from(self.inbound) + u64::from(self.outbound)
    }
}

/// 句柄指着的那个文件
type PipeFile<H> = Arc<File<<H as Host>::File>>;

/// 查第 23、24 类的参数：长度不够 C0000004（Pipes/get_23_short、get_24_short），先后同 `NtQueryInformationFile` 别的类；
/// 要读属性的权限（文档「GetNamedPipeHandleState」）。答是哪个文件
pub fn query_target<H: Host>(
    handles: &Handles<Object<H>>,
    memory: &impl Memory,
    call: FileInformation,
) -> Result<PipeFile<H>, Status> {
    let size = |class| match class {
        FILE_PIPE_INFORMATION => Some(8),
        FILE_PIPE_LOCAL_INFORMATION => Some(40),
        _ => None,
    };
    let (file, access) =
        file::information_file(handles, memory, call, size, |at, len| memory.can_write(at, len as usize))?;
    match access & file::FILE_READ_ATTRIBUTES {
        0 => Err(Status::ACCESS_DENIED),
        _ => Ok(file),
    }
}

/// 设第 23 类的参数：长度不够 C0000004（Pipes/set_23_short），要写属性的权限（文档「SetNamedPipeHandleState」）。
/// 答是哪个文件、给的两个数
pub fn set_target<H: Host>(
    handles: &Handles<Object<H>>,
    memory: &impl Memory,
    call: FileInformation,
) -> Result<(PipeFile<H>, [u32; 2]), Status> {
    let size = |class| (class == FILE_PIPE_INFORMATION).then_some(8);
    let (file, access) =
        file::information_file(handles, memory, call, size, |at, len| memory.can_read(at, len as usize))?;
    if access & file::FILE_WRITE_ATTRIBUTES == 0 {
        return Err(Status::ACCESS_DENIED);
    }
    let given = memory.read_i64(call.buffer).ok_or(Status::ACCESS_VIOLATION)? as u64;
    Ok((file, [given as u32, (given >> 32) as u32]))
}

/// `NtCreateNamedPipeFile` 除了名字、句柄、IO_STATUS_BLOCK 以外的参数。
#[derive(Debug, Clone, Copy)]
pub struct Create {
    pub access: u32,
    pub share: u32,
    pub disposition: u32,
    pub options: u32,
    pub pipe_type: u32,
    pub read_mode: u32,
    /// 做不了的时候等不等（文档第 10 个参数，FILE_PIPE_COMPLETE_OPERATION）
    pub completion: u32,
    pub most: u32,
    /// 进来、出去的配额（文档第 12、13 个参数）
    pub inbound: u32,
    pub outbound: u32,
    /// 给了默认超时没有：100 纳秒一份，负的是从现在起（文档第 14 个参数 DefaultTimeout）
    pub timeout: Option<i64>,
}

impl Create {
    pub fn shape(&self) -> Shape {
        Shape {
            share: self.share,
            most: self.most,
            message: self.pipe_type & 1 != 0,
            inbound: self.inbound,
            outbound: self.outbound,
        }
    }
    /// 没说等多久的 WaitNamedPipe 等多久。真的 CreateNamedPipeW 把 0 换成 50 毫秒，借来的 kernelbase 原样传下来，在这里换：
    /// 直接用 NtCreateNamedPipeFile 给 0 的分不出来，也当 50 毫秒
    pub fn timeout(&self) -> std::time::Duration {
        let time = self.timeout.unwrap_or(0).unsigned_abs();
        if time == 0 {
            return DEFAULT_WAIT;
        }
        std::time::Duration::new(time / 10_000_000, (time % 10_000_000) as u32 * 100)
    }
    /// 建的这一端的方式。[`check`] 查过了
    pub fn mode(&self) -> Mode {
        Mode { message: self.read_mode & 1 != 0, no_wait: self.completion & 1 != 0 }
    }
}

/// 管道一头的标准信息（第 5 类，第四十二批，四份真 Windows 一样）：分配量是建管道时两个配额之和，两头一样，交换不变
/// （/standard_quota_13、_31、_12）；文件尾是这一头现在能读的字节数（读的一头写了 ab 以后是 2，写的一头一直是 0）；
/// 1 个链接；两头都答待删；不是文件夹。只问过 0x1000 的倍数，配额是 0 或不整的时候怎么答还没问。
pub fn standard(quota: u64, readable: u64) -> file::Standard {
    file::Standard { allocation: quota, end_of_file: readable, links: 1, delete_pending: true, directory: false }
}

/// 参数本身对不对，和有没有这个名字无关。都是 C000000D，除了不要任何权限是 C0000022（/no_access）。
/// 对的话返回这一端怎么开（权限、要不要记位置）。
pub fn check(call: &Create) -> Result<Open, Status> {
    // 怎么建只认打开、新建、有就打开没有就建（/supersede、/overwrite_if、/bad_disposition）
    let disposition_ok = matches!(call.disposition, FILE_OPEN | FILE_CREATE | FILE_OPEN_IF);
    // 共享方式就是另一端能读还是能写，至少一样（/share_none）；只给删除不行（/share_delete）
    let share_ok = call.share & (FILE_SHARE_READ | FILE_SHARE_WRITE) != 0;
    // 字节管道不能按消息读（/byte_type_message_read）；类型 2 照样建得成（/bad_type），只看最低一位
    let mode_ok = !(call.pipe_type & 1 == 0 && call.read_mode & 1 != 0);
    let bad = !disposition_ok
        || !share_ok
        || !mode_ok
        // 实例最多 0 个（/most_zero）、当文件夹建（/folder_option）、不给默认超时（/no_timeout，文档写的「可选」，真 Windows 不认）
        || call.most == 0
        || call.options & FILE_DIRECTORY_FILE != 0
        || call.timeout.is_none();
    if bad {
        return Err(Status::INVALID_PARAMETER);
    }
    // 同步的要带 SYNCHRONIZE（/sync_without_synchronize），和打开文件一样
    let open = file::open_options(call.access, 0, call.options)?;
    if open.access == 0 {
        return Err(Status::ACCESS_DENIED);
    }
    Ok(open)
}

/// 同名管道已经有了（`existing` 是它的样子和还在的实例数）或者还没有，这次建实例行不行；行的话返回 IO_STATUS_BLOCK 的 Information。
pub fn decide(existing: Option<(Shape, u32)>, call: &Create) -> Result<u64, Status> {
    let Some((shape, instances)) = existing else {
        // 没有就只有「打开」不行（/open_new、/create_new）
        return if call.disposition == FILE_OPEN { Err(Status::OBJECT_NAME_NOT_FOUND) } else { Ok(FILE_CREATED) };
    };
    // 实例满了先报，「只新建」也是这个（/second_instance_max_one、/create_existing）
    if instances >= shape.most {
        return Err(Status::INSTANCE_NOT_AVAILABLE);
    }
    // 「只新建」、共享方式不一样都是 C0000022（/unlimited_create、/unlimited_other_share）；
    // 最多几个、类型不一样都照样建，照原来的（/unlimited_other_most、/unlimited_other_type）
    if call.disposition == FILE_CREATE || call.share != shape.share {
        return Err(Status::ACCESS_DENIED);
    }
    Ok(FILE_OPENED)
}

/// 另一端要的权限管道许不许：要读，管道得许另一端读；要写，得许另一端写（/open_inbound_for_reading、/open_both_ways_read_only）。
pub fn other_end_allowed(shape: Shape, access: u32) -> Result<(), Status> {
    let reads = access & FILE_READ_DATA != 0 && shape.share & FILE_SHARE_READ == 0;
    let writes = access & FILE_WRITE_DATA != 0 && shape.share & FILE_SHARE_WRITE == 0;
    if reads || writes {
        return Err(Status::ACCESS_DENIED);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const READ_END: u32 = 0x8000_0000 | 0x100 | 0x10_0000;
    fn like_create_pipe() -> Create {
        Create {
            access: READ_END,
            share: FILE_SHARE_WRITE,
            disposition: FILE_OPEN_IF,
            options: 0x20,
            pipe_type: 0,
            read_mode: 0,
            completion: 0,
            most: 1,
            inbound: 0x1000,
            outbound: 0x1000,
            timeout: Some(-500_000),
        }
    }

    /// 第四十二批 NtQueryInformationFile/standard_quota_13、_31、_12（四份真 Windows 一样）：两头的分配量都是两个配额之和，
    /// 交换不变、改总量跟着变；文件尾是这一头现在能读的字节数；1 个链接；两头都答待删；不是文件夹
    #[test]
    fn both_ends_answer_the_sum_of_the_quotas_and_delete_pending() {
        let call = Create { inbound: 0x1000, outbound: 0x3000, ..like_create_pipe() };
        let at = |readable| file::Standard {
            allocation: 0x4000,
            end_of_file: readable,
            links: 1,
            delete_pending: true,
            directory: false,
        };
        assert_eq!(standard(call.shape().quota(), 0), at(0));
        assert_eq!(standard(call.shape().quota(), 2), at(2));
        assert_eq!(Create { inbound: 0x3000, outbound: 0x1000, ..call }.shape().quota(), 0x4000);
        assert_eq!(Create { inbound: 0x1000, outbound: 0x2000, ..call }.shape().quota(), 0x3000);
        // CreatePipe 大小给 0（standard_pipe）：借来的 kernelbase 两个配额都给 4096，答 0x2000
        assert_eq!(like_create_pipe().shape().quota(), 0x2000);
        // 配额是 ULONG，两个加起来不会溢出
        assert_eq!(Create { inbound: u32::MAX, outbound: u32::MAX, ..call }.shape().quota(), 2 * u64::from(u32::MAX));
    }

    fn shape(share: u32, most: u32) -> Shape {
        Shape { share, most, ..like_create_pipe().shape() }
    }

    /// Wait/default_0、default_1、default_250
    #[test]
    fn no_default_timeout_is_fifty_milliseconds() {
        let after = |timeout| Create { timeout: Some(timeout), ..like_create_pipe() }.timeout().as_micros();
        assert_eq!((after(0), after(-10_000), after(-2_500_000), after(-1)), (50_000, 1_000, 250_000, 0));
    }

    /// Pipes/anon_set_message、set_23_bad、set_23_bad_wait
    #[test]
    fn a_byte_pipe_cannot_read_messages() {
        assert_eq!(Mode::new(false, 1, 0), Err(Status::INVALID_PARAMETER));
        assert_eq!(Mode::new(true, 2, 0), Err(Status::INVALID_PARAMETER));
        assert_eq!(Mode::new(true, 0, 2), Err(Status::INVALID_PARAMETER));
        for (read, completion) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            let mode = Mode::new(true, read, completion).unwrap();
            assert_eq!(mode.bytes(), [read as u8, 0, 0, 0, completion as u8, 0, 0, 0]);
            assert_eq!(Mode::unpack(mode.pack()), mode);
        }
    }

    /// Pipes/msg_server、msg_client、listening、anon_write_closed
    #[test]
    fn both_ends_describe_the_same_pipe() {
        let numbers =
            |bytes: [u8; 40]| -> Vec<u32> { bytes.as_chunks::<4>().0.iter().map(|b| u32::from_le_bytes(*b)).collect() };
        let duplex = Shape { share: 3, most: 4, message: true, inbound: 1024, outbound: 512 };
        assert_eq!(numbers(duplex.local(true, 1, 0, 0, State::Connected)), [1, 2, 4, 1, 1024, 0, 512, 512, 3, 1]);
        assert_eq!(numbers(duplex.local(false, 1, 0, 0, State::Connected)), [1, 2, 4, 1, 1024, 0, 512, 1024, 3, 0]);
        // Pipes/anon_write_3、full_shape：扣的是写方向的配额，超出也不会绕回大数。
        let bytes = Shape { message: false, ..duplex };
        assert_eq!(numbers(bytes.local(true, 1, 3, 513, State::Connected))[7], 0);
        assert_eq!(numbers(bytes.local(false, 1, 513, 3, State::Connected))[7], 1021);
        let inbound = Shape { share: 2, most: u32::MAX, message: true, inbound: 0, outbound: 0 };
        assert_eq!(numbers(inbound.local(true, 1, 0, 0, State::Listening)), [1, 0, u32::MAX, 1, 0, 0, 0, 0, 2, 1]);
        let outbound = Shape { share: 1, message: false, ..inbound };
        assert_eq!(numbers(outbound.local(false, 0, 7, 0, State::Closing))[..6], [0, 1, u32::MAX, 0, 0, 7]);
    }

    #[test]
    fn instances_follow_the_first_one() {
        let call = like_create_pipe();
        assert!(check(&call).is_ok());
        assert_eq!(decide(None, &call), Ok(FILE_CREATED));
        let shape = shape(FILE_SHARE_WRITE, 1);
        assert_eq!(decide(Some((shape, 1)), &call), Err(Status::INSTANCE_NOT_AVAILABLE));
        let unlimited = Shape { most: u32::MAX, ..shape };
        assert_eq!(decide(Some((unlimited, 1)), &call), Ok(FILE_OPENED));
        assert_eq!(
            decide(Some((unlimited, 1)), &Create { share: FILE_SHARE_READ, ..call }),
            Err(Status::ACCESS_DENIED)
        );
        assert_eq!(decide(None, &Create { disposition: FILE_OPEN, ..call }), Err(Status::OBJECT_NAME_NOT_FOUND));
        assert_eq!(check(&Create { access: 0, options: 0, ..call }), Err(Status::ACCESS_DENIED));
        assert_eq!(check(&Create { timeout: None, ..call }), Err(Status::INVALID_PARAMETER));
        assert_eq!(other_end_allowed(shape, FILE_READ_DATA), Err(Status::ACCESS_DENIED));
        assert_eq!(other_end_allowed(shape, FILE_WRITE_DATA), Ok(()));
    }
}
