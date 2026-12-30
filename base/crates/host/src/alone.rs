// SPDX-License-Identifier: LGPL-2.1-or-later
//! 不跑 Windows 程序的架构上的 [`crate::peer`]：没有别的底座进程，问什么都是没有。只为了别处的代码照样编、照样测。

use crate::pipes::{Handed, Home, Vacancy};
use base_nt::pipe::Shape;
use base_nt::Status;
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::time::Duration;

pub(crate) fn everyone() -> Vec<u32> {
    vec![std::process::id()]
}
pub(crate) fn standing(_: u32) -> Option<base_nt::session::Standing> {
    None
}
pub(crate) fn pipe_look(_: u32, _: &[u16]) -> Option<(Shape, u32)> {
    None
}
pub(crate) fn pipe_open(_: u32, _: &[u16], _: u32) -> Result<(Handed, OwnedFd), Status> {
    Err(Status::OBJECT_NAME_NOT_FOUND)
}
pub(crate) fn pipe_wait(_: u32, _: &[u16], _: Option<Duration>) -> Option<Vacancy> {
    None
}
pub(crate) fn pipe_listen(_: Home, _: &[u16], _: bool) -> Option<((Status, u32), UnixStream)> {
    None
}
pub(crate) fn pipe_cut(_: Home, _: &[u16]) {}
pub(crate) fn pipe_client(_: Home, _: &[u16]) -> u32 {
    0
}
pub(crate) mod threads {
    use base_nt::thread::Thread;
    use std::sync::Arc;

    pub(crate) fn held(_: u64) -> Option<Arc<Thread>> {
        None
    }
    pub(crate) fn progman() -> Option<Arc<Thread>> {
        None
    }
    pub(crate) fn open(_: u32, _: u64) -> Option<Arc<Thread>> {
        None
    }
}

pub(crate) fn frame_line(_: u32, _: u32) -> Option<(UnixStream, [u8; 16])> {
    None
}
