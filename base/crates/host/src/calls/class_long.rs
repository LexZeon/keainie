// SPDX-License-Identifier: LGPL-2.1-or-later
//! 读写窗口类的几格：`NtUserSetClassLong`、`NtUserSetClassLongPtr`、`NtUserSetClassWord`，`NtUserCallHwndParam` 的
//! GetClassLong 一族（文档「GetClassLongPtrW」「SetClassLongPtrW」）。哪一格怎么读写在 [`base_nt::class_long`]，
//! 答什么照真 Windows 的 `Window/mo_class`、`mo_class_extra`；菜单名是借来的 user32 留着的一块（`struct client_menu_name`：
//! A 版、W 版各一个指针，[`crate::wine::CLIENT_MENU_NAME_SIZE`]），换的时候整块对调，旧的它自己放掉。

use super::*;
use base_nt::class_long::*;

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// `NtUserSetClassLongPtr(窗口, 位置, 新值, 是不是 A 版)`
    pub(super) fn set_class_long_ptr(&self, a: &Arguments) -> Status {
        self.change_class_long(a.get(0), a.get(1) as u32 as i32, a.get(2), 8, a.get(3) as u32 != 0)
    }

    /// `NtUserSetClassLong(窗口, 位置, 新值, 是不是 A 版)`：32 位的新值照带符号的放宽（句柄、过程在 64 位上只有低 32 位有意义）
    pub(super) fn set_class_long(&self, a: &Arguments) -> Status {
        let value = a.get(2) as u32 as i32 as i64 as u64;
        self.change_class_long(a.get(0), a.get(1) as u32 as i32, value, 4, a.get(3) as u32 != 0)
    }

    /// `NtUserSetClassWord(窗口, 位置, 新值)`
    pub(super) fn set_class_word(&self, a: &Arguments) -> Status {
        self.change_class_long(a.get(0), a.get(1) as u32 as i32, u64::from(a.get(2) as u16), 2, false)
    }

    fn change_class_long(&self, hwnd: u64, offset: i32, value: u64, size: usize, ansi: bool) -> Status {
        if !self.wine_checked.load(Ordering::Relaxed) {
            return Status::NOT_IMPLEMENTED;
        }
        let Some((atom, instance)) = self.windows.with(hwnd, |w| (w.class, w.instance)) else {
            return self.class_long_failed(1400);
        };
        self.load_builtin_cursors();
        if offset == GCLP_MENUNAME {
            let mut kept = [0u8; crate::wine::CLIENT_MENU_NAME_SIZE];
            if self.memory.read(value, &mut kept) {
                self.classes.with(atom, instance, |c| std::mem::swap(&mut c.kept, &mut kept));
                self.memory.write(value, &kept);
            }
            return Status(0);
        }
        // 窗口过程：给的可能是句柄，答的照问的是哪一版（[`base_nt::winproc`]）
        let procedure = offset == GCLP_WNDPROC;
        let (value, wants) = match procedure {
            true => self.procedures.registered(if size == 4 { u64::from(value as u32) } else { value }, ansi),
            false => (value, ansi),
        };
        let change = |c: &mut base_nt::class::Class<_>| {
            let before = (c.fields.procedure, c.ansi);
            let old = set(c, offset, size, value, wants)?;
            Ok(if procedure { self.procedures.of_class(before, ansi) } else { old })
        };
        match self.classes.with(atom, instance, change) {
            Some(Ok(old)) => {
                if offset == GCLP_HBRBACKGROUND {
                    self.windows.each(|w| {
                        if w.class == atom {
                            w.background = value;
                        }
                    });
                }
                if size == 8 {
                    wide(old)
                } else {
                    Status(old as u32)
                }
            }
            Some(Err(code)) => self.class_long_failed(code),
            None => self.class_long_failed(1400),
        }
    }

    /// `NtUserCallHwndParam` 的 GetClassLongA、W、PtrA、PtrW、GetClassWord：`size` 是读几个字节
    pub(super) fn class_long(&self, hwnd: u64, offset: i32, size: usize, ansi: bool) -> Status {
        let Some((atom, instance)) = self.windows.with(hwnd, |w| (w.class, w.instance)) else {
            return self.class_long_failed(1400);
        };
        self.load_builtin_cursors();
        let answer = self.classes.with(atom, instance, |c| {
            if offset == GCLP_MENUNAME {
                let at = if ansi { 0 } else { 8 };
                return Ok(u64::from_le_bytes(c.kept[at..at + 8].try_into().unwrap_or_default()));
            }
            if offset == GCLP_WNDPROC && size >= 4 {
                return Ok(self.procedures.of_class((c.fields.procedure, c.ansi), ansi));
            }
            get(c, offset, size)
        });
        match answer {
            Some(Ok(value)) if size == 8 => wide(value),
            Some(Ok(value)) => Status(value as u32),
            Some(Err(code)) => self.class_long_failed(code),
            None => self.class_long_failed(1400),
        }
    }

    fn class_long_failed(&self, code: u32) -> Status {
        self.set_last_error(code);
        Status(0)
    }
}
