// SPDX-License-Identifier: LGPL-2.1-or-later
//! 命名管道在 Mac 上怎么连（ADR 0173）：一个实例是一对连着的套接字（[`files::socket_pair`]）。
//! 建实例的拿一头；另一头在这里等着，第一个打开另一端的拿走。规矩（行不行、答什么）在 `base_nt::pipe`。
//!
//! 实例跟着建它的那一端走：那一端的句柄都关了，等着的另一头也跟着关，名字表里只留一个指不到东西的弱引用，下次用到时扫掉。

use crate::files::{self, MacFile};
use base_nt::file::{File, Open};
use base_nt::pipe::{self, Shape};
use base_nt::Status;
use std::collections::HashMap;
use std::os::fd::OwnedFd;
use std::sync::{Arc, Mutex, PoisonError, Weak};

/// 一个实例。还没人连上时，另一头在 `other_end` 里等着。`quota` 是建它时两个配额之和，两头的第 5 类都答它。
#[derive(Debug)]
pub struct Instance {
    other_end: Mutex<Option<OwnedFd>>,
    quota: u64,
}

impl Instance {
    /// 还没人连上（读、写答 C00000B3，NtCreateNamedPipeFile/read_listening、write_listening）
    pub fn listening(&self) -> bool {
        self.other_end.lock().unwrap_or_else(PoisonError::into_inner).is_some()
    }
}

struct Pipe {
    shape: Shape,
    instances: Vec<Weak<Instance>>,
}

impl Pipe {
    /// 扫掉建它的那一端已经关了的实例，返回还在的几个
    fn alive(&mut self) -> u32 {
        self.instances.retain(|instance| instance.strong_count() > 0);
        self.instances.len() as u32
    }
}

/// 这个进程的命名管道，按名字（不分大小写）找。
#[derive(Default)]
pub struct Pipes(Mutex<HashMap<Vec<u16>, Pipe>>);

/// 名字不分大小写（NtCreateNamedPipeFile/unlimited_upper_case、open_inbound_upper_case）。只问过英文字母，别的照原样
fn key(name: &[u16]) -> Vec<u16> {
    name.iter().map(|&c| if (u16::from(b'a')..=u16::from(b'z')).contains(&c) { c - 32 } else { c }).collect()
}

impl Pipes {
    /// `NtCreateNamedPipeFile`：建一个实例，返回这一端和 IO_STATUS_BLOCK 的 Information。
    pub fn create(&self, name: &[u16], call: &pipe::Create, open: Open) -> Result<(File<MacFile>, u64), Status> {
        let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let key = key(name);
        let existing = match all.get_mut(&key) {
            Some(found) => match found.alive() {
                0 => None,
                alive => Some((found.shape, alive)),
            },
            None => None,
        };
        let information = pipe::decide(existing, call)?;
        let (mine, other) = files::socket_pair().map_err(|_| Status::NO_MEMORY)?;
        let instance = Arc::new(Instance { other_end: Mutex::new(Some(other)), quota: call.quota() });
        let file = files::wrap_pipe_end(mine, open.keeps_position, call.quota(), Some(instance.clone()))
            .map_err(|_| Status::NO_MEMORY)?;
        let pipe = all
            .entry(key)
            .or_insert_with(|| Pipe { shape: Shape { share: call.share, most: call.most }, instances: Vec::new() });
        if existing.is_none() {
            // 原来的实例都没了：这个名字照新的这个定下来
            pipe.shape = Shape { share: call.share, most: call.most };
        }
        pipe.instances.push(Arc::downgrade(&instance));
        Ok((file, information))
    }

    /// 打开另一端（`NtOpenFile`、`NtCreateFile` 用管道的名字）：拿走一个还没人连的实例等着的那一头。
    pub fn open(&self, name: &[u16], open: Open) -> Result<File<MacFile>, Status> {
        let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        // 没有这个名字、实例都关了：C0000034（/open_missing、/open_after_close）
        let pipe = match all.get_mut(&key(name)) {
            Some(pipe) => pipe,
            None => return Err(Status::OBJECT_NAME_NOT_FOUND),
        };
        if pipe.alive() == 0 {
            return Err(Status::OBJECT_NAME_NOT_FOUND);
        }
        pipe::other_end_allowed(pipe.shape, open.access)?;
        let waiting = pipe.instances.iter().filter_map(Weak::upgrade).find_map(|instance| {
            let fd = instance.other_end.lock().unwrap_or_else(PoisonError::into_inner).take();
            fd.map(|fd| (fd, instance.quota))
        });
        // 实例都有人连着了，连过又走了的也算（/open_other_end_again、/open_after_writer_left）
        let (fd, quota) = waiting.ok_or(Status::PIPE_NOT_AVAILABLE)?;
        // 另一端不拿着实例：实例只跟着建它的那一端走
        files::wrap_pipe_end(fd, open.keeps_position, quota, None).map_err(|_| Status::NO_MEMORY)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use base_nt::file::{Standard, Storage};

    /// 第四十二批 standard_quota_13：建的一头、打开的一头都答分配量 0x4000、待删；打开的一头写了 ab，
    /// 建的一头文件尾是 2，写的一头还是 0
    #[test]
    fn both_ends_of_a_named_pipe_answer_standard_information() {
        let call = pipe::Create {
            access: 0x8000_0000 | 0x100 | 0x10_0000,
            share: 2,
            disposition: 3,
            options: 0x20,
            pipe_type: 0,
            read_mode: 0,
            most: 1,
            inbound: 0x1000,
            outbound: 0x3000,
            timeout: true,
        };
        let how = pipe::check(&call).unwrap();
        let pipes = Pipes::default();
        let name: Vec<u16> = "keainie-standard".encode_utf16().collect();
        let (server, _) = pipes.create(&name, &call, how).unwrap();
        let open = Open {
            access: 0x4000_0000 | 0x100 | 0x10_0000,
            keeps_position: true,
            want: base_nt::file::Want::File,
            share: 7,
            mode: 0x20,
        };
        let client = pipes.open(&name, open).unwrap();
        let at = |end_of_file| Standard {
            allocation: 0x4000,
            end_of_file,
            links: 1,
            delete_pending: true,
            directory: false,
        };
        assert_eq!(server.storage().standard(), Ok(at(0)));
        assert_eq!(client.storage().standard(), Ok(at(0)));
        let data = b"ab";
        client.storage().write_here(data.as_ptr() as u64, 2).unwrap();
        assert_eq!(server.storage().standard(), Ok(at(2)));
        assert_eq!(client.storage().standard(), Ok(at(0)));
    }
}
