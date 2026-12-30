// SPDX-License-Identifier: LGPL-2.1-or-later
//! IO 完成端口（v5-22，里程碑 M6：.NET 8 的线程池开头就建一个，建不了程序就退出）。
//!
//! 依据：文档「I/O Completion Ports」「CreateIoCompletionPort」「PostQueuedCompletionStatus」「GetQueuedCompletionStatus(Ex)」
//! 「SetFileCompletionNotificationModes」，和真 Windows 的答案（`tools/nt-answers/q_iocp.h`，两台、32 位 64 位一样）。
//! Nt 那一层（NtCreateIoCompletion、NtSetIoCompletion、NtRemoveIoCompletion(Ex)、文件的第 30、41 类）没有公开文档，
//! 参数照 Wine 的 winternl.h 当线索。
//!
//! - 包先进先出（`take_first`、`take_second`、`take_null_ov`）；
//! - 端口里有包时等它算触发，等一下不拿走包（`wait_on_port_full`）；
//! - 一个文件只能关联一次，再关联答参数错（`associate_twice` 87）；
//! - 关联了的文件读写做完就来一个包，同步做完的也来（`file_write_packet`）；设了「成功了不要包」的，同步成功的不来
//!   （`skip_write_packet`）；没给 APC 参数（kernel32 的 OVERLAPPED）的不来（文档「GetQueuedCompletionStatus」：事件句柄最低位置 1 的不进端口，
//!   kernel32 那时不给 APC 参数）。

use crate::reserve::InUse;
use crate::security::Secured;
use crate::Status;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

/// 文档「Synchronization Object Security and Access Rights」那一套之外，Wine 的 winternl.h：IO_COMPLETION_ALL_ACCESS
pub const IO_COMPLETION_ALL_ACCESS: u32 = 0x1F_0003;
/// 问里头有几个包要的权限（NtQueryIoCompletion/no_right）
pub const IO_COMPLETION_QUERY_STATE: u32 = 0x1;
/// 放包要的权限（IO_COMPLETION_MODIFY_STATE）
pub const IO_COMPLETION_MODIFY_STATE: u32 = 0x2;
/// 文档「SetFileCompletionNotificationModes」
pub const FILE_SKIP_COMPLETION_PORT_ON_SUCCESS: u32 = 0x1;
/// 文件的第 30 类（FileCompletionInformation）、第 41 类（FileIoCompletionNotificationInformation），类号照 Wine 的 winternl.h
pub const FILE_COMPLETION_INFORMATION: u32 = 30;
pub const FILE_IO_COMPLETION_NOTIFICATION_INFORMATION: u32 = 41;
/// FILE_IO_COMPLETION_INFORMATION（64 位）：键、值、IO_STATUS_BLOCK（状态 8 字节、Information 8 字节）
pub const ENTRY_SIZE: usize = 32;

/// 一个包。kernel32 里：键是关联时给的（或者 PostQueuedCompletionStatus 给的），值是 OVERLAPPED 的地址，
/// Information 是传了多少字节
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Packet {
    pub key: u64,
    pub value: u64,
    pub status: Status,
    pub information: u64,
}

impl Packet {
    /// FILE_IO_COMPLETION_INFORMATION 的样子（NtRemoveIoCompletionEx 一次给几个）
    pub fn entry(&self) -> [u8; ENTRY_SIZE] {
        let mut out = [0; ENTRY_SIZE];
        out[0..8].copy_from_slice(&self.key.to_le_bytes());
        out[8..16].copy_from_slice(&self.value.to_le_bytes());
        out[16..20].copy_from_slice(&self.status.0.to_le_bytes());
        out[24..32].copy_from_slice(&self.information.to_le_bytes());
        out
    }
    /// IO_STATUS_BLOCK 的 16 字节
    pub fn io_status(&self) -> [u8; 16] {
        let mut out = [0; 16];
        out[0..4].copy_from_slice(&self.status.0.to_le_bytes());
        out[8..16].copy_from_slice(&self.information.to_le_bytes());
        out
    }
}

/// 端口：一队包。
#[derive(Debug, Default)]
pub struct Port {
    /// 带着的是装它的预留（[`crate::reserve`]），拿走时放开
    packets: Mutex<VecDeque<(Packet, Option<InUse>)>>,
    pub(crate) security: Secured,
}

impl Port {
    /// 放一个包，叫醒等着的
    pub fn post(&self, packet: Packet) {
        self.post_with(packet, None);
    }
    /// 同上，装在一个预留里
    pub fn post_with(&self, packet: Packet, reserve: Option<InUse>) {
        self.packets.lock().unwrap_or_else(PoisonError::into_inner).push_back((packet, reserve));
        // 文档「I/O Completion Ports」：包从头拿，取包的人从最后来的叫起。
        crate::wait::packet(crate::wait::key_of(self));
    }
    /// 从头拿最多 `most` 个
    pub fn take(&self, most: usize) -> Vec<Packet> {
        let mut packets = self.packets.lock().unwrap_or_else(PoisonError::into_inner);
        let n = most.min(packets.len());
        packets.drain(..n).map(|(packet, _)| packet).collect()
    }
    /// 里头有几个包（NtQueryIoCompletion/two）
    pub fn len(&self) -> usize {
        self.packets.lock().unwrap_or_else(PoisonError::into_inner).len()
    }
    pub fn is_empty(&self) -> bool {
        self.packets.lock().unwrap_or_else(PoisonError::into_inner).is_empty()
    }
}

/// 文件和端口的关联、通知方式。每个文件对象一份（复制的句柄共用）。
#[derive(Debug, Default)]
pub struct Completion {
    port: Mutex<Option<(Arc<Port>, u64)>>,
    flags: AtomicU32,
}

impl Completion {
    /// 关联到 `port`，键是 `key`。已经关联过的答参数错（`associate_twice`）
    pub fn associate(&self, port: Arc<Port>, key: u64) -> Result<(), Status> {
        let mut now = self.port.lock().unwrap_or_else(PoisonError::into_inner);
        if now.is_some() {
            return Err(Status::INVALID_PARAMETER);
        }
        *now = Some((port, key));
        Ok(())
    }
    /// 第 41 类：只加不减（文档「SetFileCompletionNotificationModes」：设了就不能取消）
    pub fn set_flags(&self, flags: u32) {
        self.flags.fetch_or(flags, Ordering::Relaxed);
    }
    pub fn flags(&self) -> u32 {
        self.flags.load(Ordering::Relaxed)
    }
    /// 关联了端口没有
    pub fn has_port(&self) -> bool {
        self.port.lock().unwrap_or_else(PoisonError::into_inner).is_some()
    }
    /// 一次读写做完了：`value` 是程序给的 APC 参数（kernel32 的 OVERLAPPED），`synchronous` 是当场答了成功（不是 PENDING）
    pub fn done(&self, value: u64, status: Status, information: u64, synchronous: bool) {
        if value == 0 || synchronous && self.flags() & FILE_SKIP_COMPLETION_PORT_ON_SUCCESS != 0 {
            return;
        }
        let port = self.port.lock().unwrap_or_else(PoisonError::into_inner).clone();
        if let Some((port, key)) = port {
            port.post(Packet { key, value, status, information });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn packet(key: u64) -> Packet {
        Packet { key, value: key * 0x10, status: Status::SUCCESS, information: key }
    }

    // 真 Windows 的 IoCompletion/take_*、ex_two、ex_one_of_two
    #[test]
    fn packets_come_out_in_order() {
        let port = Port::default();
        assert!(port.is_empty());
        for key in 1..=3 {
            port.post(packet(key));
        }
        assert!(!port.is_empty());
        assert_eq!(port.take(1), [packet(1)]);
        assert_eq!(port.take(4), [packet(2), packet(3)]);
        assert_eq!(port.take(4), []);
    }

    // associate_twice、file_write_packet、skip_write_packet
    #[test]
    fn associated_files_post_unless_skipped() {
        let port = Arc::new(Port::default());
        let file = Completion::default();
        file.done(0x100, Status::SUCCESS, 7, true);
        assert!(port.is_empty(), "没关联的不来包");
        file.associate(port.clone(), 0x77).unwrap();
        assert_eq!(file.associate(port.clone(), 0x78), Err(Status::INVALID_PARAMETER));
        file.done(0x100, Status::SUCCESS, 7, true);
        file.done(0, Status::SUCCESS, 1, true);
        file.done(0x200, Status::END_OF_FILE, 0, false);
        file.set_flags(FILE_SKIP_COMPLETION_PORT_ON_SUCCESS);
        file.done(0x300, Status::SUCCESS, 1, true);
        file.done(0x400, Status::SUCCESS, 3, false);
        let got = port.take(10);
        assert_eq!(
            got,
            [
                Packet { key: 0x77, value: 0x100, status: Status::SUCCESS, information: 7 },
                Packet { key: 0x77, value: 0x200, status: Status::END_OF_FILE, information: 0 },
                Packet { key: 0x77, value: 0x400, status: Status::SUCCESS, information: 3 },
            ]
        );
    }

    #[test]
    fn entries_are_laid_out_like_file_io_completion_information() {
        let p = Packet { key: 1, value: 2, status: Status(0xC000_0011), information: 3 };
        let e = p.entry();
        assert_eq!((e[0], e[8], &e[16..20], e[24]), (1, 2, &[0x11, 0, 0, 0xC0][..], 3));
        assert_eq!(&p.io_status()[..], &e[16..]);
    }
}
