// SPDX-License-Identifier: LGPL-2.1-or-later
//! 微软 Edit Controls、EM_GETSEL、EM_SETSEL、EM_REPLACESEL、WM_GETTEXT、GetCaretPos。
//! 自绘窗口只取位置。听写要按范围改正文时，只读自己的 Unicode 编辑框，交回前核对全文。
use super::*;
use crate::cocoa::edit::{update, Focus};
use base_nt::queue::Replacement;
use std::cell::Cell;
thread_local! {
    static DIRTY:Cell<bool>=const{Cell::new(false)};
    static STANDARD:Cell<bool>=const{Cell::new(false)};
    static EDIT:Cell<u32>=const{Cell::new(0)};
}

// 自绘窗口不读正文，只有位置、焦点或输入上下文变化才需刷新。
pub(super) fn text_changed() {
    if STANDARD.get() {
        changed();
    }
}

pub(super) fn changed() {
    if EDIT.get() != 0 {
        DIRTY.set(true)
    }
}

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    pub(super) fn standard(&self, hwnd: u32) -> bool {
        self.class_name_of(hwnd.into()).is_some_and(|n| {
            let name = String::from_utf16_lossy(&n);
            name.eq_ignore_ascii_case("Edit")
                || matches!(
                    name.to_ascii_lowercase().as_str(),
                    "richedit" | "richedit20w" | "richedit20a" | "richedit50w"
                )
        })
    }

    fn editable(&self, hwnd: u32) -> bool {
        const DENY: u32 = 0x20 | 0x800 | base_nt::window::WS_DISABLED;
        self.owns(hwnd)
            && self.input.of(Self::thread_id()).focus == hwnd
            && self.windows.with(hwnd.into(), |w| !w.takes_ansi && w.style & DENY == 0) == Some(true)
            && self.standard(hwnd)
    }

    pub(super) fn edit_focus(&self, hwnd: u32) {
        if crate::cocoa::headless() {
            return;
        }
        STANDARD.set(hwnd != 0 && self.standard(hwnd));
        if EDIT.replace(hwnd) != 0 && hwnd == 0 {
            update(None)
        }
        changed();
    }

    pub(super) fn temporary<T>(&self, size: u64, f: impl FnOnce(u64) -> Option<T>) -> Option<T> {
        let mem =
            self.space.allocate(0, base_nt::wow::zero_bits(), size, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE).ok()?;
        let result = f(mem.start);
        let _ = self.space.free(mem.start, 0, base_nt::space::MEM_RELEASE);
        result
    }

    fn read_edit(&self, hwnd: u32) -> Option<Focus> {
        let himc = self.ime_context(hwnd)?;
        if !self.owns(hwnd) || self.key_home() != (hwnd, None) {
            return None;
        }
        let root = self.windows.root(hwnd.into())?;
        let window = self.cocoa.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(&root)?.clone();
        let scale = crate::display::input_scale();
        // GetTextExt 和插入符都给矩形。竖排保留宽度，不压成一点宽的竖线。
        let r = self.ime_rect(hwnd.into(), scale)?;
        let caret = (r.left, r.bottom);
        let width = r.right.saturating_sub(r.left).max(1);
        let height = r.bottom.saturating_sub(r.top).max(1);
        let standard = self.standard(hwnd);
        if !standard || self.windows.with(hwnd.into(), |w| w.takes_ansi) == Some(true) {
            if standard && self.windows.with(hwnd.into(), |w| w.style & (0x20 | 0x800) != 0) == Some(true) {
                return None;
            }
            return Some(Focus {
                window,
                hwnd,
                himc,
                standard: false,
                caret,
                width,
                height,
                text: vec![],
                start: 0,
                end: 0,
            });
        }
        if !self.editable(hwnd) {
            return None;
        }
        // EM_GETPASSWORDCHAR 也查一次。只读焦点框，不读整个窗口树。
        if self.send(hwnd, 0xd2, 0, 0)? != 0 {
            return None;
        }
        let count = usize::try_from(self.send(hwnd, 0xe, 0, 0)?).ok()?;
        if count > 1_048_576 {
            return None;
        }
        self.temporary((count as u64 + 1) * 2 + 8, |at| {
            self.send(hwnd, 0xb0, at, at + 4)?;
            let pair = self.memory.read_i64(at)? as u64;
            let (start, end) = (pair as u32 as usize, (pair >> 32) as usize);
            if start > end || end > count || !self.editable(hwnd) {
                return None;
            }
            let got = self.send(hwnd, 0xd, count as u64 + 1, at + 8)?;
            if got != count as i64 || !self.editable(hwnd) {
                return None;
            }
            let mut raw = vec![0; count * 2];
            if !raw.is_empty() && !self.memory.read(at + 8, &mut raw) {
                return None;
            }
            let text: Vec<u16> = raw.as_chunks::<2>().0.iter().copied().map(u16::from_le_bytes).collect();
            String::from_utf16(&text).ok()?;
            Some(Focus { window, hwnd, himc, standard, width, height, text, start, end, caret })
        })
    }

    pub(super) fn refresh_edit(&self) {
        if !DIRTY.replace(false) {
            return;
        }
        let hwnd = EDIT.get();
        if hwnd != 0 {
            let view = self.read_edit(hwnd);
            if EDIT.get() == hwnd {
                update(view)
            }
        }
    }

    pub(super) fn replace_edit(&self, edit: Replacement) {
        let hwnd = edit.hwnd;
        changed();
        let Some(view) = self.read_edit(hwnd) else { return };
        if !view.standard || view.text != edit.before || edit.start > edit.end || edit.end > view.text.len() {
            return;
        }
        let bytes = edit.text.into_iter().chain([0]).flat_map(u16::to_le_bytes).collect::<Vec<_>>();
        self.temporary(bytes.len() as u64, |at| {
            if !self.memory.write(at, &bytes) {
                return None;
            }
            self.send(hwnd, 0xb1, edit.start as u64, edit.end as u64)?;
            if self.editable(hwnd) && self.key_home() == (hwnd, None) {
                self.send(hwnd, 0xc2, 1, at)?;
            }
            Some(())
        });
    }
}
