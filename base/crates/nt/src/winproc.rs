// SPDX-License-Identifier: MIT
//! 窗口过程的 A 版、W 版：收 ANSI 消息的和收 UTF-16 消息的（文档「Conventions for Function Prototypes」「CallWindowProcW」）。
//!
//! 文档「CallWindowProcW」「GetWindowLongPtrW」「WNDCLASSEXW」：问过程时答的可能是地址，也可能是只有 CallWindowProc 认的句柄，
//! 拿到的只许交给 CallWindowProc。哪种时候答哪样照真 Windows 2025 的 tools/nt-answers/ansiproc.c（64 位、32 位）：
//! - 窗口、类各记着过程的地址和它要哪一版的消息。用同一版的函数问，答地址；用另一版问，答句柄，CallWindowProc 照句柄里记的那一版换消息；
//! - 系统自带的类两版各有一个过程，问哪一版答哪一版的地址。编辑框例外：类照这样答，窗口答句柄；
//! - 用 A 版的 SetWindowLongPtr 换过的窗口从此算 A 版的（IsWindowUnicode 答 0），W 版的反过来；给的是句柄的照句柄里记的；
//! - 照自带的类建窗口，算哪一版看用哪一版的 CreateWindowEx；滚动条总是 W 版的。程序注册的类看用哪一版注册的，
//!   给的是句柄也只拿它的地址（`Super/*`，照文档句柄本来只该交给 CallWindowProc）。
//!
//! 以前两版答同一个（W 版的），老的 A 版程序拿 GetClassInfoA 答的过程再登记一个类时，A 版的字当成 W 版的收，会读写到界外。

use std::sync::{Mutex, OnceLock, PoisonError};

use crate::class::BUILTINS;

/// 过程的地址、要不要 A 版的消息
pub type Procedure = (u64, bool);

/// 自带的一个类的两个过程
#[derive(Clone, Copy)]
struct Pair {
    ansi: u64,
    wide: u64,
    /// 编辑框：窗口的过程用另一版问时答句柄
    edit: bool,
    /// 滚动条：窗口总是 W 版的
    always_wide: bool,
}

/// 一个进程的窗口过程
#[derive(Default)]
pub struct Procedures {
    pairs: OnceLock<Vec<Pair>>,
    /// 给过的句柄，第几个就是句柄的低 16 位。一样的只给一个，不收回（真 Windows 也不收）
    handles: Mutex<Vec<Procedure>>,
}

/// 句柄的高 16 位（真 Windows 的 `Class/*`、`Own/*`）：程序的地址到不了这里
const HANDLE: u64 = 0xffff;

/// 是句柄的答第几个。32 位程序的 SetWindowLong 给的是 32 位数，带符号放宽过的也认
fn index(value: u64) -> Option<usize> {
    let (high, low) = (value >> 32, value & 0xffff_ffff);
    (low >> 16 == HANDLE && (high == 0 || high == 0xffff_ffff)).then_some((low & 0xffff) as usize)
}

impl Procedures {
    /// 自带的类的过程：A 版、W 版两张表（[`crate::class::Builtin::procedure`] 是第几格）。一个进程只记一次
    pub fn set_builtin(&self, ansi: &[u64], wide: &[u64]) {
        let pair = |builtin: &crate::class::Builtin| {
            let (ansi, wide) = (*ansi.get(builtin.procedure)?, *wide.get(builtin.procedure)?);
            let (edit, always_wide) = (builtin.name == "Edit", builtin.name == "ScrollBar");
            (ansi != 0 && wide != 0 && ansi != wide).then_some(Pair { ansi, wide, edit, always_wide })
        };
        let _ = self.pairs.set(BUILTINS.iter().filter_map(pair).collect());
    }

    fn pair(&self, (address, ansi): Procedure) -> Option<Pair> {
        self.pairs.get()?.iter().find(|p| address == if ansi { p.ansi } else { p.wide }).copied()
    }

    /// 程序给的过程，用 A 版还是 W 版的函数给的：句柄换回它记的，别的照给的
    pub fn given(&self, value: u64, ansi: bool) -> Procedure {
        let known = |i: usize| self.handles.lock().unwrap_or_else(PoisonError::into_inner).get(i).copied();
        index(value).and_then(known).unwrap_or((value, ansi))
    }

    /// 登记类、换类的过程时给的：句柄只拿地址，要哪一版的消息看用的是哪一版的函数（`Super/OwnA_WW_A`、`Super/OwnW_AA_A`、`ClassSet/*`）
    pub fn registered(&self, value: u64, ansi: bool) -> Procedure {
        (self.given(value, ansi).0, ansi)
    }

    /// 用 A 版还是 W 版的函数问一个类的过程，答什么
    pub fn of_class(&self, procedure: Procedure, ansi: bool) -> u64 {
        match self.pair(procedure) {
            Some(pair) if ansi => pair.ansi,
            Some(pair) => pair.wide,
            None => self.shown(procedure, ansi),
        }
    }

    /// 用 A 版还是 W 版的函数问一扇窗口的过程，答什么
    pub fn of_window(&self, procedure: Procedure, ansi: bool) -> u64 {
        match self.pair(procedure) {
            Some(pair) if !pair.edit => self.of_class(procedure, ansi),
            _ => self.shown(procedure, ansi),
        }
    }

    fn shown(&self, procedure: Procedure, ansi: bool) -> u64 {
        if procedure.1 == ansi || procedure.0 == 0 {
            return procedure.0;
        }
        let mut handles = self.handles.lock().unwrap_or_else(PoisonError::into_inner);
        let at = handles.iter().position(|&known| known == procedure).unwrap_or_else(|| {
            handles.push(procedure);
            handles.len() - 1
        });
        if at > 0xffff {
            // 65536 个都给完了：照原样答地址，和以前一样
            handles.truncate(0x1_0000);
            return procedure.0;
        }
        HANDLE << 16 | at as u64
    }

    /// 照自带的类建的窗口用哪个过程，`ansi`：用 A 版的 CreateWindowEx 建的
    pub fn for_new_window(&self, class: Procedure, ansi: bool) -> Procedure {
        match self.pair(class) {
            Some(pair) if ansi && !pair.always_wide => (pair.ansi, true),
            Some(pair) => (pair.wide, false),
            None => class,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 自带的类两版各一个：A 表是 0x100 起，W 表是 0x200 起
    fn procedures() -> Procedures {
        let made = Procedures::default();
        let table = |from: u64| (0..17).map(|i| from + i).collect::<Vec<u64>>();
        made.set_builtin(&table(0x100), &table(0x200));
        made
    }
    const BUTTON: u64 = 7;
    const EDIT: u64 = 11;

    /// `Class/Button*`、`Class/Edit*`、`ClassLong/*`：类两版各答各的地址；窗口的，编辑框用另一版问答句柄，别的答地址
    #[test]
    fn builtin_classes_have_two_procedures() {
        let p = procedures();
        for class in [BUTTON, EDIT] {
            assert_eq!(p.of_class((0x200 + class, false), true), 0x100 + class);
            assert_eq!(p.of_class((0x200 + class, false), false), 0x200 + class);
        }
        assert_eq!(p.for_new_window((0x200 + EDIT, false), true), (0x100 + EDIT, true));
        assert_eq!(p.for_new_window((0x200 + EDIT, false), false), (0x200 + EDIT, false));
        // 滚动条总是 W 版的（`Class/ScrollBar_made_A`）
        assert_eq!(p.for_new_window((0x200, false), true), (0x200, false));
        assert_eq!(p.of_window((0x100 + BUTTON, true), false), 0x200 + BUTTON);
        assert_eq!(p.of_window((0x100 + BUTTON, true), true), 0x100 + BUTTON);
        assert_eq!(p.of_window((0x100 + EDIT, true), true), 0x100 + EDIT);
        let handle = p.of_window((0x100 + EDIT, true), false);
        assert_eq!(handle >> 16, 0xffff);
        assert_eq!(p.given(handle, false), (0x100 + EDIT, true));
    }

    /// `Own/*`、`Sub/OwnW_AA-`：程序自己的过程用另一版问答句柄，换回来还是原来的；一样的只给一个
    #[test]
    fn other_procedures_are_handles_for_the_other_version() {
        let p = procedures();
        let handle = p.of_window((0x7ff0_1234, false), true);
        assert_eq!(p.of_class((0x7ff0_1234, false), true), handle);
        assert_ne!(p.of_window((0x7ff0_1234, true), false), handle);
        assert_eq!(p.given(handle, true), (0x7ff0_1234, false));
        // 32 位程序的 SetWindowLong 带符号放宽过
        assert_eq!(p.given(0xffff_ffff_0000_0000 | handle, true), (0x7ff0_1234, false));
        assert_eq!(p.of_window((0x7ff0_1234, true), true), 0x7ff0_1234);
        assert_eq!(p.given(0x7ff0_1234, true), (0x7ff0_1234, true));
        assert_eq!(p.registered(handle, true), (0x7ff0_1234, true));
        assert_eq!(p.for_new_window((0x7ff0_1234, false), true), (0x7ff0_1234, false));
        // 没给过的句柄、没有过程的，照原样
        assert_eq!(p.given(0xffff_7777, true), (0xffff_7777, true));
        assert_eq!(p.of_window((0, false), true), 0);
    }

    /// 句柄给完了答地址，给过的还认得
    #[test]
    fn handles_run_out() {
        let p = procedures();
        for i in 1..=0x1_0000 {
            p.handles.lock().unwrap().push((i << 8, false));
        }
        assert_eq!(p.of_window((0x5555, false), true), 0x5555);
        assert_eq!(p.of_window((0x1_0000 << 8, false), true), 0xffff_ffff);
        assert_eq!(p.given(0xffff_ffff, true), (0x1_0000 << 8, false));
    }
}
