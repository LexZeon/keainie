// SPDX-License-Identifier: LGPL-2.1-or-later
//! 光标和图标（ADR 0287）：`NtUserCreateCursorIcon`（NtUserCallOneParam 的子号）、`NtUserSetCursorIconData`、
//! `NtUserFindExistingCursorIcon`、`NtUserGetIconSize`、`NtUserGetIconInfo`、`NtUserGetCursorFrameInfo`、`NtUserDestroyCursor`，
//! 换光标、显示计数、关在一块里（`NtUserSetCursor`、`NtUserGetCursor`、`NtUserShowCursor`、`NtUserGetCursorInfo`、
//! `NtUserClipCursor`、`NtUserGetClipCursor`）和 DefWindowProc 的 WM_SETCURSOR。
//! 表和规矩在 [`base_nt::cursor`]；参数、结构的摆法照借来的 user32（Wine 的 `include/ntuser.h`，只当线索）。

use base_nt::cursor::{Data, Destroyed, Frame, Resource};

use super::*;

/// 文档「System Error Codes」
pub(super) const ERROR_INVALID_CURSOR_HANDLE: u32 = 1402;
const ERROR_INVALID_PARAMETER: u32 = 87;
const ERROR_NOACCESS: u32 = 998;
/// 文档「CURSORINFO」：多大、标志
const CURSOR_INFO_SIZE: u32 = 24;
const CURSOR_SHOWING: u32 = 1;
/// 文档「LoadCursorW」的系统光标号
const IDC_ARROW: u32 = 32512;
const IDC_IBEAM: u32 = 32513;
const IDC_WAIT: u32 = 32514;
const IDC_CROSS: u32 = 32515;
const IDC_NO: u32 = 32648;
const IDC_HAND: u32 = 32649;
const IDC_SIZENWSE: u32 = 32642;
const IDC_SIZENESW: u32 = 32643;
const IDC_SIZEWE: u32 = 32644;
const IDC_SIZENS: u32 = 32645;

/// `struct cursoricon_frame`（64 位）：宽、高、彩色、预乘 alpha 的、掩码、热点
const FRAME_SIZE: usize = 40;
/// `struct cursoricon_desc`（64 位）：标志、几步、几帧、停多久、帧、每步的帧号、每步停多久、资源
const DESC_SIZE: usize = 48;
/// ICONINFO（64 位）：fIcon、热点、hbmMask、hbmColor
const ICON_INFO_SIZE: usize = 32;

fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(b[at..at + 4].try_into().unwrap())
}

fn u64_at(b: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(b[at..at + 8].try_into().unwrap())
}

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// 自带的类（按钮、编辑框、对话框这些）的光标：注册时记的是系统光标的号，第一次要类的信息、DefWindowProc 换光标时，
    /// 回调借来的 user32 的 LoadImage(NULL, 号, IMAGE_CURSOR, 0, 0, LR_SHARED | LR_DEFAULTSIZE) 换成句柄：
    /// 和程序 `LoadCursor(NULL, IDC_ARROW)` 拿到的是同一个（真 Windows 的 `Window/builtin_*` 的 cursor=arrow）。
    /// Wine 的 win32u 也是第一次要时才登记自带的类、回调 LoadImage。回调里会再进系统调用，所以不拿着锁；只装一次
    pub(super) fn load_builtin_cursors(&self) {
        if self.builtin_cursors.swap(true, Ordering::Relaxed) {
            return;
        }
        for id in self.classes.system_cursor_ids() {
            let handle = self.load_system_cursor(id);
            self.classes.set_system_cursor(id, handle);
        }
    }

    /// 回调 user32 的 LoadImage 要一个共享的系统光标（`struct load_image_params`：实例、名字、类型、宽、高、标志），装不上答 0
    fn load_system_cursor(&self, id: u32) -> u64 {
        const IMAGE_CURSOR: u32 = 2;
        const LR_DEFAULTSIZE: u32 = 0x40;
        let mut params = [0u8; 32];
        params[8..16].copy_from_slice(&u64::from(id).to_le_bytes());
        params[16..20].copy_from_slice(&IMAGE_CURSOR.to_le_bytes());
        params[28..32].copy_from_slice(&(base_nt::cursor::LR_SHARED | LR_DEFAULTSIZE).to_le_bytes());
        match crate::callback::user_callback(crate::wine::CALLBACK_LOAD_IMAGE, &params) {
            Ok((0, data)) if data.len() >= 8 => u64_at(&data, 0),
            _ => 0,
        }
    }

    /// NtUserCallOneParam 的 CreateCursorIcon：要一个空的光标（参数非 0 是图标）
    pub(super) fn create_cursor_icon(&self, is_icon: bool) -> Status {
        wide(self.icons.create(is_icon).map_or(0, u64::from))
    }

    /// 资源名：UNICODE_STRING 长度是 0 时指针的低 16 位是号（MAKEINTRESOURCE），没给（NULL）是 None
    fn resource_name(&self, at: u64) -> Option<Resource> {
        if at == 0 {
            return Some(Resource::None);
        }
        let mut head = [0u8; 16];
        if !self.memory.read(at, &mut head) {
            return None;
        }
        if u16::from_le_bytes([head[0], head[1]]) == 0 {
            let id = u64_at(&head, 8) as u16;
            return Some(if id == 0 { Resource::None } else { Resource::Id(id) });
        }
        self.unicode_string(at).ok().map(Resource::Name)
    }

    /// `NtUserSetCursorIconData(光标, 模块全名, 资源名, 描述)`：一帧帧的位图交给底座（删光标时一起删）。
    /// 已经交过、光标不对答 0、错误码 ERROR_INVALID_CURSOR_HANDLE
    pub(super) fn set_cursor_icon_data(&self, a: &Arguments) -> Status {
        let module = if a.get(1) == 0 { Vec::new() } else { self.unicode_string(a.get(1)).unwrap_or_default() };
        let Some(resource) = self.resource_name(a.get(2)) else { return Status(0) };
        let mut desc = [0u8; DESC_SIZE];
        if !self.memory.read(a.get(3), &mut desc) {
            return Status(0);
        }
        let (flags, steps, count, delay) = (u32_at(&desc, 0), u32_at(&desc, 4), u32_at(&desc, 8), u32_at(&desc, 12));
        let (frames_at, seq_at, rates_at, rsrc) =
            (u64_at(&desc, 16), u64_at(&desc, 24), u64_at(&desc, 32), u64_at(&desc, 40));
        // ADR 0287：user32 的静图报 0，实交一帧。成功就要接管整批，不能截掉尾部再报成功。
        // 超过底座原有的帧数上限时整批退给 user32 清理。
        if count > 4096 {
            return Status(0);
        }
        let count = count.max(1) as usize;
        let mut raw = vec![0u8; FRAME_SIZE * count];
        if !self.memory.read(frames_at, &mut raw) {
            return Status(0);
        }
        let frames = raw
            .as_chunks::<FRAME_SIZE>()
            .0
            .iter()
            .map(|f| Frame {
                width: u32_at(f, 0),
                height: u32_at(f, 4),
                color: u64_at(f, 8),
                alpha: u64_at(f, 16),
                mask: u64_at(f, 24),
                hotspot: (u32_at(f, 32) as i32, u32_at(f, 36) as i32),
            })
            .collect();
        let read_list = |at: u64| -> Option<Vec<u32>> {
            if at == 0 {
                return None;
            }
            let mut b = vec![0u8; 4 * steps.min(4096) as usize];
            self.memory.read(at, &mut b).then(|| b.as_chunks::<4>().0.iter().map(|c| u32::from_le_bytes(*c)).collect())
        };
        let (seq, rates) = (read_list(seq_at), read_list(rates_at));
        let steps = (0..steps.min(4096) as usize)
            .map(|i| {
                let frame = seq.as_ref().map_or(i as u32, |s| s[i]);
                let delay = rates.as_ref().map_or(delay, |r| r[i]);
                (frame, delay)
            })
            .collect();
        // 借来的 user32 自己的光标资源、LR_SHARED 装的（LoadCursor(NULL, IDC_*) 都走这条）就是系统光标
        let from_user32 = module
            .rsplit(|&c| c == u16::from(b'\\'))
            .next()
            .is_some_and(|name| String::from_utf16_lossy(name).eq_ignore_ascii_case("user32.dll"));
        let system = match &resource {
            // 补丁 0520：显式从模块读的即使号码相同也不是系统光标（Window/cursor_infoex）。
            Resource::Id(id) if from_user32 && rsrc == u64::from(*id) && flags & base_nt::cursor::LR_SHARED != 0 => {
                Some(u32::from(*id))
            }
            _ => None,
        };
        let data = Data { flags, delay, frames, steps, rsrc };
        if let Some(unused) = self.icons.set_data(a.get(0), module, resource, data) {
            for bitmap in unused {
                self.delete_bitmap(bitmap as u32);
            }
            let is_cursor = self.icons.with(a.get(0), |i| !i.is_icon).unwrap_or(false);
            if let Some(id) = system.filter(|&id| is_cursor && self.pointer.system_cursor(id).is_none()) {
                self.pointer.remember_system(id, a.get(0));
            }
            Status(1)
        } else {
            self.set_last_error(ERROR_INVALID_CURSOR_HANDLE);
            Status(0)
        }
    }

    /// `NtUserFindExistingCursorIcon(模块全名, 资源名, 资源)`：LR_SHARED 建过的同一个资源答它，没有答 0
    pub(super) fn find_existing_cursor_icon(&self, a: &Arguments) -> Status {
        let Ok(module) = self.unicode_string(a.get(0)) else { return Status(0) };
        wide(self.icons.find_shared(&module, a.get(2)).map_or(0, u64::from))
    }

    /// `NtUserGetIconSize(光标, 第几步, 宽, 高)`：高答两倍（掩码那么高；借来的 user32 自己除以 2）
    pub(super) fn get_icon_size(&self, a: &Arguments) -> Status {
        let Some(frame) = self.icons.frame(a.get(0), a.get(1) as u32) else {
            self.set_last_error(ERROR_INVALID_CURSOR_HANDLE);
            return Status(0);
        };
        let ok = self.memory.write(a.get(2), &frame.width.to_le_bytes())
            && self.memory.write(a.get(3), &(frame.height * 2).to_le_bytes());
        Status(u32::from(ok))
    }

    /// `NtUserGetIconInfo(光标, ICONINFO, 模块, 资源名, 位数, _)`（文档「GetIconInfo」「GetIconInfoExW」）：给的位图是拷贝。
    /// 模块、资源名照 Wine 的 user32 读法：长度写的是几个字（不是几个字节），号的资源名放在指针里、长度 0
    pub(super) fn get_icon_info(&self, a: &Arguments) -> Status {
        let Some((is_icon, mut module, resource)) =
            self.icons.with(a.get(0), |i| (i.is_icon, i.module.clone(), i.resource.clone()))
        else {
            self.set_last_error(ERROR_INVALID_CURSOR_HANDLE);
            return Status(0);
        };
        // 系统光标的模块真 Windows 答「user32」，不是 user32.dll 的全名（2022、2025 的 `Window/cursor_infoex`；题打的是小写，大小写不知道）
        if self.pointer.system_id(a.get(0)).is_some() {
            module = "user32".encode_utf16().collect();
        }
        let Some(frame) = self.icons.frame(a.get(0), 0) else { return Status(0) };
        let mask = self.copy_bitmap(frame.mask);
        let color = if frame.color != 0 { self.copy_bitmap(frame.color) } else { Some(0) };
        let (Some(mask), Some(color)) = (mask.filter(|&m| m != 0), color) else {
            for h in [mask, color].into_iter().flatten().filter(|&h| h != 0) {
                self.delete_bitmap(h as u32);
            }
            return Status(0);
        };
        let mut info = [0u8; ICON_INFO_SIZE];
        info[0..4].copy_from_slice(&u32::from(is_icon).to_le_bytes());
        info[4..8].copy_from_slice(&(frame.hotspot.0 as u32).to_le_bytes());
        info[8..12].copy_from_slice(&(frame.hotspot.1 as u32).to_le_bytes());
        info[16..24].copy_from_slice(&mask.to_le_bytes());
        info[24..32].copy_from_slice(&color.to_le_bytes());
        if !self.memory.write(a.get(1), &info) {
            self.delete_bitmap(mask as u32);
            if color != 0 {
                self.delete_bitmap(color as u32);
            }
            return Status(0);
        }
        // UNICODE_STRING 的长度、最大长度、指针
        let mut head = [0u8; 16];
        if a.get(2) != 0 && self.memory.read(a.get(2), &mut head) {
            let room = usize::from(u16::from_le_bytes([head[2], head[3]])) / 2;
            let n = module.len().min(room);
            let bytes: Vec<u8> = module[..n].iter().flat_map(|c| c.to_le_bytes()).collect();
            if n != 0 {
                self.memory.write(u64_at(&head, 8), &bytes);
            }
            self.memory.write(a.get(2), &(n as u16).to_le_bytes());
        }
        if a.get(3) != 0 && self.memory.read(a.get(3), &mut head) {
            match (&resource, module.is_empty()) {
                (Resource::Name(name), false) => {
                    let room = usize::from(u16::from_le_bytes([head[2], head[3]])) / 2;
                    let n = name.len().min(room);
                    let bytes: Vec<u8> = name[..n].iter().flat_map(|c| c.to_le_bytes()).collect();
                    if n != 0 {
                        self.memory.write(u64_at(&head, 8), &bytes);
                    }
                    self.memory.write(a.get(3), &(n as u16).to_le_bytes());
                }
                (Resource::Id(id), false) => {
                    self.memory.write(a.get(3), &0u16.to_le_bytes());
                    self.memory.write(a.get(3) + 8, &u64::from(*id).to_le_bytes());
                }
                _ => {
                    self.memory.write(a.get(3), &0u16.to_le_bytes());
                    self.memory.write(a.get(3) + 8, &0u64.to_le_bytes());
                }
            }
        }
        Status(1)
    }

    /// `NtUserGetCursorFrameInfo(光标, 第几步, 停多久, 几步)`：答这一步的句柄（[`base_nt::cursor::Icons::frame_info`]）
    pub(super) fn get_cursor_frame_info(&self, a: &Arguments) -> Status {
        if a.get(2) == 0 || a.get(3) == 0 {
            return Status(0);
        }
        let Some((handle, delay, steps)) = self.icons.frame_info(a.get(0), a.get(1) as u32) else { return Status(0) };
        self.memory.write(a.get(2), &delay.to_le_bytes());
        self.memory.write(a.get(3), &steps.to_le_bytes());
        wide(u64::from(handle))
    }

    /// 系统光标 `id`（IDC_*）的句柄：第一次回调 user32 的 LoadImage 装（[`Self::load_system_cursor`]，共享的），以后用记下的
    pub(super) fn system_cursor(&self, id: u32) -> u64 {
        if let Some(handle) = self.pointer.system_cursor(id) {
            return handle;
        }
        let handle = self.load_system_cursor(id);
        if handle != 0 {
            self.pointer.remember_system(id, handle);
        }
        handle
    }

    /// 线程 `thread` 此刻的光标：还没换过的是等待的光标（真 Windows 2022、2025 的 `Window/cursor_set_thread`：新线程 GetCursor 答 IDC_WAIT）
    fn cursor_of(&self, thread: u64) -> u64 {
        self.pointer.of(thread).cursor.unwrap_or_else(|| self.system_cursor(IDC_WAIT))
    }

    /// 屏幕上显示的是哪条线程的光标：前台窗口的线程（真 Windows 2022 的 `Window/cursor_set_thread`：别的线程 GetCursorInfo
    /// 看到的是前台那条线程换的，别的线程 SetCursor 不改它），没有前台窗口时是调用的这条
    fn showing_thread(&self) -> u64 {
        let foreground = u64::from(self.input.foreground());
        self.windows.with(foreground, |w| w.thread).filter(|_| foreground != 0).unwrap_or_else(Self::thread_id)
    }

    /// `NtUserSetCursor(光标)`（文档「SetCursor」）：换这条线程的光标，答原来的；NULL 是不显示。
    /// 认不得的答 0、错误码 1402，不换（真 Windows 的 `Window/cursor_set` 的 bad_prev）
    pub(super) fn set_cursor(&self, a: &Arguments) -> Status {
        let cursor = a.get(0);
        if cursor != 0 && !self.icons.exists(cursor) {
            self.set_last_error(ERROR_INVALID_CURSOR_HANDLE);
            return Status(0);
        }
        let me = Self::thread_id();
        let before = self.pointer.set_cursor(me, cursor);
        if before != Some(cursor) && me == self.showing_thread() {
            self.cursor_changed();
        }
        wide(before.unwrap_or_else(|| self.system_cursor(IDC_WAIT)))
    }

    /// `NtUserGetCursor()`（文档「GetCursor」）：这条线程的光标
    pub(super) fn get_cursor(&self, _: &Arguments) -> Status {
        wide(self.cursor_of(Self::thread_id()))
    }

    /// `NtUserShowCursor(显示)`（文档「ShowCursor」）：这条线程的计数加一、减一，答新的（每条线程从 0 起，
    /// 真 Windows 的 `Window/cursor_show`、`cursor_show_thread`）。计数小于 0 时 Mac 上不显示
    pub(super) fn show_cursor(&self, a: &Arguments) -> Status {
        let me = Self::thread_id();
        let count = self.pointer.show(me, a.get(0) as u32 != 0);
        if me == self.showing_thread() {
            self.cursor_changed();
        }
        Status(count as u32)
    }

    /// `NtUserGetCursorInfo(CURSORINFO)`（文档「GetCursorInfo」）：cbSize 不是 24 的答 0、错误码 87（真 Windows 的
    /// `Window/cursor_info`，大了也不行）；标志是显示的那条线程（[`Self::showing_thread`]）计数不小于 0 时 CURSOR_SHOWING，
    /// 光标是那条线程的，位置同 GetCursorPos
    pub(super) fn get_cursor_info(&self, a: &Arguments) -> Status {
        let mut size = [0u8; 4];
        if !self.memory.read(a.get(0), &mut size) {
            self.set_last_error(ERROR_NOACCESS);
            return Status(0);
        }
        if u32::from_le_bytes(size) != CURSOR_INFO_SIZE {
            self.set_last_error(ERROR_INVALID_PARAMETER);
            return Status(0);
        }
        let thread = self.showing_thread();
        let flags = if self.pointer.of(thread).count >= 0 { CURSOR_SHOWING } else { 0 };
        let cursor = self.cursor_of(thread);
        let (x, y) = self.caller_cursor();
        let mut out = [0u8; 20];
        out[0..4].copy_from_slice(&flags.to_le_bytes());
        out[4..12].copy_from_slice(&cursor.to_le_bytes());
        out[12..16].copy_from_slice(&x.to_le_bytes());
        out[16..20].copy_from_slice(&y.to_le_bytes());
        Status(u32::from(self.memory.write(a.get(0) + 4, &out)))
    }

    /// `NtUserClipCursor(矩形)`（文档「ClipCursor」）：把光标关在一块里，NULL 放开；怎么定那一块见 [`base_nt::cursor::clip_for`]
    /// （照真 Windows 2022：左大于右、整块在屏幕外的放开、答 1）。关住时光标马上挪进去。读不了矩形答 0、错误码 998
    pub(super) fn clip_cursor(&self, a: &Arguments) -> Status {
        let rect = if a.get(0) == 0 {
            None
        } else {
            let mut b = [0u8; 16];
            if !self.memory.read(a.get(0), &mut b) {
                self.set_last_error(ERROR_NOACCESS);
                return Status(0);
            }
            let at = |i: usize| i32::from_le_bytes(b[i * 4..i * 4 + 4].try_into().unwrap());
            Some(base_nt::metrics::Rect { left: at(0), top: at(1), right: at(2), bottom: at(3) })
        };
        let scale = crate::display::input_scale();
        let rect = rect.map(|r| self.desktop_area_in(r, scale));
        let screen = self.screen_at(scale).all;
        let clipped = self.pointer.set_clip(rect, screen, u64::from(std::process::id())).is_some();
        crate::cocoa::cursor::lock(clipped);
        if clipped {
            let (x, y) = *self.cursor.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            self.move_cursor(x, y, Came::made_up());
            let (x, y) = *self.cursor.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            crate::cocoa::cursor::warp(x, y);
        }
        Status(1)
    }

    /// 这个程序离开前台（Mac 上切到别的程序）：关住的光标放开（真 Windows 2022、2025 的 `Window/cursor_clip_child_take`：
    /// 前台换到别的进程就放开）
    pub(super) fn release_clip(&self) {
        if self.pointer.clip().is_some() {
            self.pointer.set_clip(None, crate::display::screen().all, 0);
            crate::cocoa::cursor::lock(false);
        }
    }

    /// `NtUserGetClipCursor(矩形)`（文档「GetClipCursor」）：关在哪，没关是整个虚拟屏幕；NULL 答 0、错误码 998
    /// （真 Windows 的 `Window/cursor_clip_edges` 的 get_null）
    pub(super) fn get_clip_cursor(&self, a: &Arguments) -> Status {
        let scale = crate::display::input_scale();
        let r = self.pointer.clip().map_or_else(|| self.caller_screen().all, |r| self.caller_area(r, scale));
        let mut b = [0u8; 16];
        for (i, v) in [r.left, r.top, r.right, r.bottom].into_iter().enumerate() {
            b[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes());
        }
        if a.get(0) == 0 || !self.memory.write(a.get(0), &b) {
            self.set_last_error(ERROR_NOACCESS);
            return Status(0);
        }
        Status(1)
    }

    /// DefWindowProc 收到 WM_SETCURSOR（光标在自己身上）换什么光标、答什么，照真 Windows 2022、2025 的 `Window/cursor_wm_setcursor`：
    /// 客户区换成类的光标（类没有光标的不换），答 0；左右边框 ↔、上下 ↕、左上右下 ⤡、右上左下 ⤢，答 1；
    /// 别的（标题栏、滚动条、菜单、HTGROWBOX、HTBORDER、外面）箭头，答 0
    pub(super) fn default_cursor(&self, hwnd: u64, hit: i16) -> i64 {
        const HTCLIENT: i16 = 1;
        let (id, answer) = match hit {
            HTCLIENT => {
                let class = self.windows.with(hwnd, |w| (w.class, w.instance));
                let cursor = class
                    .and_then(|(atom, instance)| self.classes.by_atom(atom, instance))
                    .map_or(0, |c| c.fields.cursor);
                if cursor != 0 {
                    self.set_thread_cursor(cursor);
                }
                return 0;
            }
            10 | 11 => (IDC_SIZEWE, 1),
            12 | 15 => (IDC_SIZENS, 1),
            13 | 17 => (IDC_SIZENWSE, 1),
            14 | 16 => (IDC_SIZENESW, 1),
            _ => (IDC_ARROW, 0),
        };
        let cursor = self.system_cursor(id);
        if cursor != 0 {
            self.set_thread_cursor(cursor);
        }
        answer
    }

    /// 这条线程换光标（DefWindowProc 换的）
    fn set_thread_cursor(&self, cursor: u64) {
        let me = Self::thread_id();
        if self.pointer.set_cursor(me, cursor) != Some(cursor) && me == self.showing_thread() {
            self.cursor_changed();
        }
    }

    /// 显示的光标（[`Self::showing_thread`] 的）、计数变了：告诉 Mac 那边（[`crate::cocoa::cursor`]）。计数小于 0、
    /// SetCursor(NULL) 的藏起来；还没换过光标的显示箭头；系统光标里 Mac 自带有的用 Mac 自带的，别的用程序的图
    pub(super) fn cursor_changed(&self) {
        use crate::cocoa::cursor::{set_look, Look};
        if crate::cocoa::headless() {
            return;
        }
        let shown = self.pointer.of(self.showing_thread());
        let key = match shown.cursor {
            _ if shown.count < 0 => 0,
            None => 1,
            Some(cursor) => cursor,
        };
        // 「WM_SETCURSOR」：同一个图标换到另一种感知的窗口，热点也要换。
        let scale = self
            .under_cursor(self.buttons_held())
            .map_or_else(|| self.caller_scale(), |(hwnd, ..)| self.window_scale(hwnd.into()));
        let cache = key | (u64::from(scale == 2) << 63);
        if self.shown_cursor.swap(cache, Ordering::Relaxed) == cache {
            return;
        }
        let native = |name: &'static std::ffi::CStr, resize: u64| (Some(name), resize);
        // NSCursorFrameResizePosition（`NSCursor.h`）：上 1、左 2、右 8，左上 3、右上 9
        let (native, resize) = match key {
            0 => (None, 0),
            1 => native(c"arrowCursor", 0),
            cursor => match self.pointer.system_id(cursor) {
                Some(IDC_ARROW) => native(c"arrowCursor", 0),
                Some(IDC_IBEAM) => native(c"IBeamCursor", 0),
                Some(IDC_CROSS) => native(c"crosshairCursor", 0),
                Some(IDC_HAND) => native(c"pointingHandCursor", 0),
                Some(IDC_NO) => native(c"operationNotAllowedCursor", 0),
                Some(IDC_SIZEWE) => native(c"resizeLeftRightCursor", 2),
                Some(IDC_SIZENS) => native(c"resizeUpDownCursor", 1),
                Some(IDC_SIZENWSE) => (None, 3),
                Some(IDC_SIZENESW) => (None, 9),
                _ => (None, 0),
            },
        };
        let picture = (key > 1).then(|| self.cursor_picture(key)).flatten();
        let animation = if key > 1 { self.cursor_animation(key) } else { None };
        set_look(cache, Look { scale, hidden: key == 0, resize, native, picture, animation });
    }

    /// 「DrawIconEx」和 ADR 0287：ANI 的步序和帧是两张表。先取步序，再松开图标表读位图。
    /// 只拷不同的帧，第一帧复用静态后备。额外的像素最多 16 MiB，过大或读不到退回首帧。
    fn cursor_animation(&self, key: u64) -> Option<crate::cocoa::cursor::Animation> {
        use base_nt::cursor::Body;
        let steps = self.icons.with(key, |icon| match &icon.body {
            Body::Animated { steps, .. } if steps.len() > 1 => Some(steps.clone()),
            _ => None,
        })??;
        let mut indices = std::collections::HashMap::new();
        let mut extra = Vec::new();
        let mut sequence = Vec::new();
        let mut room = 4 * 1024 * 1024usize;
        for (handle, delay) in steps {
            let next = indices.len();
            let index = *indices.entry(handle).or_insert(next);
            if index == next && next != 0 {
                let frame = self.icons.frame(handle.into(), 0)?;
                room = room.checked_sub((frame.width as usize).checked_mul(frame.height as usize)?)?;
                extra.push(self.cursor_picture(handle.into())?);
            }
            sequence.push((index, delay));
        }
        (!extra.is_empty()).then_some(crate::cocoa::cursor::Animation { extra, sequence })
    }

    /// 真 Windows 2025 Window/defproc_icon_from_big：ICON_SMALL2 是另一个句柄。
    /// 「WM_GETICON」「CopyImage」：按 SM_CXSMICON 取一个独立副本。回调 user32 时不能持有窗口锁。
    pub(super) fn copy_small_icon(&self, hwnd: u64, big: u64) -> u64 {
        if self.icons.frame(big, 0).is_none() {
            return 0;
        }
        const IMAGE_ICON: u32 = 1;
        let side = 16 * self.window_scale(hwnd);
        let mut params = [0u8; 24];
        params[..8].copy_from_slice(&big.to_le_bytes());
        params[8..12].copy_from_slice(&IMAGE_ICON.to_le_bytes());
        params[12..16].copy_from_slice(&side.to_le_bytes());
        params[16..20].copy_from_slice(&side.to_le_bytes());
        match crate::callback::user_callback(crate::wine::CALLBACK_COPY_IMAGE, &params) {
            Ok((0, data)) if data.len() >= 8 => u64_at(&data, 0),
            _ => 0,
        }
    }

    /// 只释放窗口自己建的缩图，不动程序交进来的大、小图标。
    pub(super) fn drop_icon_copy(&self, copy: u64) {
        if copy != 0 {
            if let Destroyed::Freed(bitmaps) = self.icons.destroy(copy) {
                for bitmap in bitmaps {
                    self.delete_bitmap(bitmap as u32);
                }
            }
        }
    }

    /// 删光标（DestroyCursor、DestroyIcon）：位图一起删。共享的不删
    pub(super) fn destroy_cursor(&self, a: &Arguments) -> Status {
        match self.icons.destroy(a.get(0)) {
            Destroyed::Missing => {
                self.set_last_error(ERROR_INVALID_CURSOR_HANDLE);
                Status(0)
            }
            Destroyed::Shared => Status(1),
            Destroyed::Freed(bitmaps) => {
                for b in bitmaps {
                    self.delete_bitmap(b as u32);
                }
                Status(1)
            }
        }
    }
}
