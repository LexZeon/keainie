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

/// 一个实例。还没人连上时，另一头在 `other_end` 里等着。
#[derive(Debug)]
pub struct Instance {
    other_end: Mutex<Option<OwnedFd>>,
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
        let instance = Arc::new(Instance { other_end: Mutex::new(Some(other)) });
        let file =
            files::wrap_pipe_end(mine, open.keeps_position, Some(instance.clone())).map_err(|_| Status::NO_MEMORY)?;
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
        let waiting = pipe
            .instances
            .iter()
            .filter_map(Weak::upgrade)
            .find_map(|instance| instance.other_end.lock().unwrap_or_else(PoisonError::into_inner).take());
        // 实例都有人连着了，连过又走了的也算（/open_other_end_again、/open_after_writer_left）
        let fd = waiting.ok_or(Status::PIPE_NOT_AVAILABLE)?;
        files::wrap_pipe_end(fd, open.keeps_position, None).map_err(|_| Status::NO_MEMORY)
    }
}
