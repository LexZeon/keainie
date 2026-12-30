// SPDX-License-Identifier: LGPL-2.1-or-later
//! ADR 0352。苹果 IOSurfaceCreateMachPort、IOSurfaceLookupFromMachPort。
//! 一条交换链一条连接，只有双方知道收件端口的随机名字。关交换链或进程退出，
//! 连接断开，收件线程放掉视图。没有跨进程画面时不建端口、不开线程。
use super::*;
use std::os::unix::net::UnixStream;

extern "C" {
    fn keainie_frame_port(name: *const c_char, listen: bool) -> Id;
    fn keainie_frame_close(port: Id);
    #[cfg(target_arch = "x86_64")]
    fn keainie_frame_receive(port: Id, frame: *mut u32) -> i32;
    fn keainie_frame_send(port: Id, frame: u32) -> bool;
}

pub(crate) struct Port(usize);
impl Drop for Port {
    fn drop(&mut self) {
        // 安全：open 留下的一份引用。
        unsafe { keainie_frame_close(self.0 as Id) }
    }
}

impl Port {
    fn open(token: &[u8; 16], listen: bool) -> Option<Self> {
        runtime()?;
        let key = std::ffi::CString::new(format!("org.keainie.frame.{:032x}", u128::from_le_bytes(*token))).ok()?;
        // 安全：字符串活到调用结束。接头失败时不回退到全局可见的 IOSurface。
        let port = unsafe { keainie_frame_port(key.as_ptr(), listen) };
        (!port.is_null()).then_some(Self(port as usize))
    }

    #[cfg(target_arch = "x86_64")]
    pub(crate) fn listen() -> Option<(Self, [u8; 16])> {
        let mut key = [0; 16];
        // 安全：arc4random_buf 写满这 16 个字节。
        unsafe { libc::arc4random_buf(key.as_mut_ptr().cast(), key.len()) };
        Some((Self::open(&key, true)?, key))
    }

    #[cfg(target_arch = "x86_64")]
    pub(crate) fn receive(&self) -> Result<Option<surfaces::Surface>, ()> {
        let mut right = 0;
        // 安全：本连接只在这条线程收，交过来的发送权由 import 归还。
        match unsafe { keainie_frame_receive(self.0 as Id, &mut right) } {
            0 => Ok(None),
            1 => surfaces::Surface::import(right).map(Some).ok_or(()),
            _ => Err(()),
        }
    }
}

pub struct Sender {
    port: Port,
    _line: UnixStream,
}

impl Sender {
    pub(crate) fn open(pid: u32, hwnd: u32) -> Option<Self> {
        let (line, key) = crate::peer::frame_line(pid, hwnd)?;
        Some(Self { port: Port::open(&key, false)?, _line: line })
    }

    pub(crate) fn submit(&self, frame: &surfaces::Surface) {
        if let Some(right) = frame.export() {
            // 安全：即使队列满了，发送权也由 relay.m 归还。
            unsafe { keainie_frame_send(self.port.0 as Id, right) };
        }
    }
}
