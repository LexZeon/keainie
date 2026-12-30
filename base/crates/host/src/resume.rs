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

/// 异常记录（文档「EXCEPTION_RECORD structure」，64 位的 0x98 字节）
pub type Record = [u8; base_nt::exception::RECORD_SIZE];

thread_local! {
    static RAISED: Cell<Option<Box<Record>>> = const { Cell::new(None) };
}

/// 这次系统调用回去时，不回到调用的地方，照 `context` 的寄存器把 `record` 这个异常交给程序（`NtRaiseException` 的第一次机会）
pub fn raise(context: Box<Context>, record: Box<Record>) {
    RAISED.set(Some(record));
    WANTED.set(Some(context));
}

thread_local! {
    /// [`RAISED`] 是第二次机会：程序自己没处理，只给调试器看
    static LAST: Cell<bool> = const { Cell::new(false) };
}

/// 同 [`raise`]，不再交给程序：给调试器看第二回（`NtRaiseException` 的第二次机会），它也不管就结束进程
pub fn raise_last(context: Box<Context>, record: Box<Record>) {
    LAST.set(true);
    raise(context, record);
}

/// 刚拿走的异常是不是第二次机会
#[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
pub(crate) fn take_last() -> bool {
    LAST.take()
}

/// 拿走要交的异常；没有就是 None。[`take`] 答了有才用问
#[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
pub(crate) fn take_raised() -> Option<Box<Record>> {
    RAISED.take()
}

/// 拿走要接着执行的那一份；没有就是 None。在 Mac 那一侧用。
pub fn take() -> Option<Box<Context>> {
    WANTED.take()
}
