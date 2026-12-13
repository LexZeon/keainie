// SPDX-License-Identifier: LGPL-2.1-or-later
//! `NtContinue`：照一份 CONTEXT 把寄存器换掉，从它的 Rip 接着执行，不回到调用的地方（ADR 0167）。
//!
//! Wine 的 ntdll.dll 用它从 `LdrInitializeThunk` 进程序入口、处理完异常后回去。系统调用的处理在 Mac 那一侧，
//! 那时还不能跳：那一侧的栈和锁都还在。所以处理时只查好、记在这条线程上；回到 Windows 那一侧以后，
//! 线程再换寄存器、跳过去（x86_64 的 `Thread`）。

use base_nt::context::SIZE;
use std::cell::Cell;

/// 一份 CONTEXT，按文档的要求 16 字节对齐（FltSave 换进去时也要）
#[repr(C, align(16))]
#[derive(Clone, Copy)]
pub struct Context(pub [u8; SIZE]);

thread_local! {
    static WANTED: Cell<Option<Box<Context>>> = const { Cell::new(None) };
}

/// 这条线程的这次系统调用回去时，不回到调用的地方，照 `context` 接着执行。
pub fn request(context: Box<Context>) {
    WANTED.set(Some(context));
}

/// 拿走要接着执行的那一份；没有就是 None。在 Mac 那一侧用。
pub fn take() -> Option<Box<Context>> {
    WANTED.take()
}
