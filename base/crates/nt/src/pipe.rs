// SPDX-License-Identifier: LGPL-2.1-or-later
//! 命名管道的规矩（ADR 0173）：建一个实例行不行、打开另一端行不行。不碰 Mac，管道真的怎么连在 host 那边。
//! 依据：文档「NtCreateNamedPipeFile function」（14 个参数）和真 Windows 的答案（tools/nt-answers/q_pipe.h，题号写在规则旁边）。

use crate::file::{self, Open, FILE_OPENED, FILE_READ_DATA, FILE_WRITE_DATA};
use crate::Status;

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

/// 一个管道定下来就不变的：哪个方向许另一端用（共享方式）、最多几个实例。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shape {
    pub share: u32,
    pub most: u32,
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
    pub most: u32,
    /// 进来、出去的配额（文档第 12、13 个参数）
    pub inbound: u32,
    pub outbound: u32,
    /// 给了默认超时没有
    pub timeout: bool,
}

impl Create {
    /// 建出来的管道一头的样子。方向、最多几个照名字头一回定下来的（`shape`）
    pub fn facts(&self, shape: Shape, server: bool) -> Facts {
        let Create { pipe_type: kind, read_mode, inbound, outbound, .. } = *self;
        Facts { kind, read_mode, share: shape.share, most: shape.most, inbound, outbound, server }
    }
}

/// 管道的一头带着的、建好以后不变的：查管道信息（第 24 类，[`local`]）、标准信息（[`standard`]）用。交给别的进程时跟着走
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Facts {
    /// 按消息写的（1）还是字节流（0）
    pub kind: u32,
    /// 建它的时候给的读法：按消息读（1）还是按字节（0）。打开的那一端总是从按字节开始（PM/connected）
    pub read_mode: u32,
    /// 哪个方向许另一端用（[`Shape::share`]）
    pub share: u32,
    pub most: u32,
    pub inbound: u32,
    pub outbound: u32,
    /// 建实例的那一端
    pub server: bool,
}

/// 管道一头的读法和等不等（文档「FILE_PIPE_INFORMATION」，第 23 类；SetNamedPipeHandleState 走它）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Mode {
    /// 按消息读
    pub messages: bool,
    /// 空着读马上答 C00000D9，不等（PM/nowait_empty 232）
    pub no_wait: bool,
}

impl Mode {
    pub fn answer(self) -> [u32; 2] {
        [self.messages.into(), self.no_wait.into()]
    }
}

/// 管道的一头现在怎么样
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Now {
    pub instances: u32,
    /// 这一头现在能读几个字节、写了对面还没读的几个
    pub readable: u32,
    pub unread: u32,
    pub state: State,
}

/// 文档「FILE_PIPE_LOCAL_INFORMATION」的 NamedPipeState
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Disconnected = 1,
    Listening = 2,
    Connected = 3,
    Closing = 4,
}

impl Facts {
    /// 刚建好、刚打开时的读法：打开的那一端按字节，都等
    pub fn first_mode(&self) -> Mode {
        Mode { messages: self.server && self.read_mode & 1 != 0, no_wait: false }
    }
    /// 设成 `asked`（读法、等不等）行不行：不认识的值、字节流的管道按消息读都是 C000000D（PM/bad、message_on_bytes）
    pub fn mode(&self, asked: [u32; 2]) -> Result<Mode, Status> {
        match asked {
            [1, _] if self.kind & 1 == 0 => Err(Status::INVALID_PARAMETER),
            [messages @ 0..=1, no_wait @ 0..=1] => Ok(Mode { messages: messages != 0, no_wait: no_wait != 0 }),
            _ => Err(Status::INVALID_PARAMETER),
        }
    }
    /// 两个配额之和：管道两头的第 5 类都拿它当分配量（[`standard`]）
    pub fn quota(&self) -> u64 {
        u64::from(self.inbound) + u64::from(self.outbound)
    }
    /// 第 24 类（文档「FILE_PIPE_LOCAL_INFORMATION」，tools/nt-answers/pipes.c 的 anon_*、msg_*、listening、full_shape）：
    /// 种类、方向（0 进、1 出、2 都行）、最多和现在几个实例、进来的配额、能读几个、出去的配额、还能写几个、状态、是哪一端。
    /// 配额两头答的一样；还能写几个是这一头写出去的那个方向的配额减掉对面还没读的，对面关了就是整个配额
    pub fn local(&self, now: Now) -> [u32; 10] {
        let way = match self.share & (FILE_SHARE_READ | FILE_SHARE_WRITE) {
            FILE_SHARE_WRITE => 0,
            FILE_SHARE_READ => 1,
            _ => 2,
        };
        let mine = if self.server { self.outbound } else { self.inbound };
        let unread = if now.state == State::Connected { now.unread } else { 0 };
        [
            self.kind & 1,
            way,
            self.most,
            now.instances,
            self.inbound,
            now.readable,
            self.outbound,
            mine.saturating_sub(unread),
            now.state as u32,
            self.server.into(),
        ]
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
        || !call.timeout;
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

    /// tools/nt-answers/pipes.c 的 msg_server、msg_client、anon_write_3、anon_read_closed、listening、full_shape
    #[test]
    fn local_information_tells_the_two_ends_apart() {
        let server = Facts { kind: 1, read_mode: 1, share: 3, most: 4, inbound: 1024, outbound: 512, server: true };
        let now = Now { instances: 1, readable: 0, unread: 0, state: State::Connected };
        assert_eq!(server.local(now), [1, 2, 4, 1, 1024, 0, 512, 512, 3, 1]);
        let client = Facts { server: false, ..server };
        assert_eq!(client.local(now), [1, 2, 4, 1, 1024, 0, 512, 1024, 3, 0]);
        assert_eq!(client.local(Now { unread: 3, ..now })[7], 1021);
        assert_eq!(client.local(Now { unread: 9999, ..now })[7], 0);
        let closing = Now { readable: 100, unread: 3, state: State::Closing, ..now };
        assert_eq!(server.local(closing)[5..], [100, 512, 512, 4, 1]);
        let inbound = Facts { share: FILE_SHARE_WRITE, most: u32::MAX, inbound: 0, outbound: 0, ..server };
        assert_eq!(inbound.local(Now { state: State::Listening, ..now }), [1, 0, u32::MAX, 1, 0, 0, 0, 0, 2, 1]);
        assert_eq!(Facts { share: FILE_SHARE_READ, ..server }.local(now)[1], 1);
    }

    /// tools/nt-answers/chromium/pipemode.c 的 connected、message_on_bytes、bad
    #[test]
    fn only_a_message_pipe_can_be_read_by_message() {
        let messages = Facts { kind: 1, read_mode: 1, share: 3, most: 4, inbound: 0, outbound: 0, server: true };
        assert_eq!(messages.first_mode().answer(), [1, 0]);
        assert_eq!(Facts { server: false, ..messages }.first_mode().answer(), [0, 0]);
        assert_eq!(messages.mode([1, 1]).map(Mode::answer), Ok([1, 1]));
        let bytes = Facts { kind: 0, read_mode: 0, ..messages };
        assert_eq!(bytes.first_mode().answer(), [0, 0]);
        assert_eq!(bytes.mode([0, 1]).map(Mode::answer), Ok([0, 1]));
        for bad in [[1, 0], [2, 0], [0, 2]] {
            assert_eq!(bytes.mode(bad), Err(Status::INVALID_PARAMETER), "{bad:?}");
        }
        assert_eq!(messages.mode([2, 0]), Err(Status::INVALID_PARAMETER));
    }

    const READ_END: u32 = 0x8000_0000 | 0x100 | 0x10_0000;
    fn like_create_pipe() -> Create {
        Create {
            access: READ_END,
            share: FILE_SHARE_WRITE,
            disposition: FILE_OPEN_IF,
            options: 0x20,
            pipe_type: 0,
            read_mode: 0,
            most: 1,
            inbound: 0x1000,
            outbound: 0x1000,
            timeout: true,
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
        let quota = |call: Create| call.facts(Shape { share: 3, most: 1 }, true).quota();
        assert_eq!(standard(quota(call), 0), at(0));
        assert_eq!(standard(quota(call), 2), at(2));
        assert_eq!(quota(Create { inbound: 0x3000, outbound: 0x1000, ..call }), 0x4000);
        assert_eq!(quota(Create { inbound: 0x1000, outbound: 0x2000, ..call }), 0x3000);
        // CreatePipe 大小给 0（standard_pipe）：借来的 kernelbase 两个配额都给 4096，答 0x2000
        assert_eq!(quota(like_create_pipe()), 0x2000);
        // 配额是 ULONG，两个加起来不会溢出
        assert_eq!(quota(Create { inbound: u32::MAX, outbound: u32::MAX, ..call }), 2 * u64::from(u32::MAX));
    }

    #[test]
    fn instances_follow_the_first_one() {
        let call = like_create_pipe();
        assert!(check(&call).is_ok());
        assert_eq!(decide(None, &call), Ok(FILE_CREATED));
        let shape = Shape { share: FILE_SHARE_WRITE, most: 1 };
        assert_eq!(decide(Some((shape, 1)), &call), Err(Status::INSTANCE_NOT_AVAILABLE));
        let unlimited = Shape { most: u32::MAX, ..shape };
        assert_eq!(decide(Some((unlimited, 1)), &call), Ok(FILE_OPENED));
        assert_eq!(
            decide(Some((unlimited, 1)), &Create { share: FILE_SHARE_READ, ..call }),
            Err(Status::ACCESS_DENIED)
        );
        assert_eq!(decide(None, &Create { disposition: FILE_OPEN, ..call }), Err(Status::OBJECT_NAME_NOT_FOUND));
        assert_eq!(check(&Create { access: 0, options: 0, ..call }), Err(Status::ACCESS_DENIED));
        assert_eq!(check(&Create { timeout: false, ..call }), Err(Status::INVALID_PARAMETER));
        assert_eq!(other_end_allowed(shape, FILE_READ_DATA), Err(Status::ACCESS_DENIED));
        assert_eq!(other_end_allowed(shape, FILE_WRITE_DATA), Ok(()));
    }
}
