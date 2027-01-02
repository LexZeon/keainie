// SPDX-License-Identifier: LGPL-2.1-or-later
//! 合成画面里挂着「输入口」的那几块，鼠标改交给输入口说的窗口（[`base_nt::sink`]）。规矩照真 Windows 2025 的
//! `twenty/inputsink.cpp`：不问点在哪、不问要不要激活；按下时挂着的那个顶层窗口自己到前面来。

use super::*;
use base_nt::sink::*;

const ERROR_NO_DATA: u32 = 232;
const ERROR_NOACCESS: u32 = 998;
const ERROR_INVALID_PARAMETER: u32 = 87;

/// 这一点归谁
pub(super) enum Under {
    /// 没有输入口管着，照旧
    Window,
    /// 有，但是没人收
    Nobody,
    Sink(u32),
}

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// `NtCreateCompositionInputSink(单子, 放句柄的地方)`
    pub(super) fn create_input_sink(&self, a: &Arguments) -> Status {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        if a.get(0) == 0 || a.get(1) == 0 {
            return Status::INVALID_PARAMETER;
        }
        let mut sheet = [0; SHEET];
        if !self.memory.read(a.get(0), &mut sheet) {
            return Status::ACCESS_VIOLATION;
        }
        let window = |hwnd: u32| self.windows.with(hwnd.into(), |_| ()).is_some();
        match InputSink::read(&sheet, NEXT.fetch_add(1, Ordering::Relaxed), window) {
            Ok(sink) => self.put_new(a.get(1), 3, 0, Object::InputSink(Arc::new(sink))).unwrap_or_else(|status| status),
            Err(status) => status,
        }
    }

    fn input_sink(&self, handle: Handle) -> Result<Arc<InputSink>, Status> {
        match self.handles.get(handle)? {
            Opened { object: Object::InputSink(sink), .. } => Ok(sink),
            _ => Err(Status::OBJECT_TYPE_MISMATCH),
        }
    }

    /// `NtQueryCompositionInputSinkLuid(句柄, 放 LUID 的地方)`
    pub(super) fn input_sink_luid(&self, a: &Arguments) -> Status {
        match self.input_sink(a.handle(0)) {
            Ok(sink) if self.memory.write(a.get(1), &sink.luid.to_le_bytes()) => Status::SUCCESS,
            Ok(_) => Status::ACCESS_VIOLATION,
            Err(status) => status,
        }
    }

    /// 是不是输入口（合成库往可视块上挂以前问，补丁 0998）
    pub(super) fn is_input_sink(&self, a: &Arguments) -> Status {
        Status(self.input_sink(a.get(0) as Handle).is_ok().into())
    }

    /// 合成库（dcomp，补丁 0998）报来：窗口的这一层上，哪几块归哪个输入口。单子头两格是哪一层、几块
    pub(super) fn set_window_hits(&self, hwnd: u32, at: u64) -> Status {
        let mut head = [0; 8];
        if self.windows.with(hwnd.into(), |_| ()).is_none() || !self.memory.read(at, &mut head) {
            return Status(0);
        }
        let [top, count] = [0, 4].map(|i| u32::from_le_bytes(head[i..i + 4].try_into().unwrap_or_default()));
        let mut bytes = vec![0; (count as usize).min(MOST) * HIT];
        if !self.memory.read(at + 8, &mut bytes) {
            return Status(0);
        }
        let sink = |handle: u64| self.input_sink(handle as Handle).ok();
        self.sinks.set(
            hwnd,
            top != 0,
            bytes.as_chunks::<HIT>().0.iter().filter_map(|one| Hit::read(one, sink)).collect(),
        );
        Status(1)
    }

    /// `pt`（输入坐标）平常归 `under`；这一点上有没有输入口管着。
    /// 盖在上面的子窗口自己单独合成的（WS_EX_LAYERED）挡得住，和父窗口画在一张上的挡不住（glass、kid、low 几段）
    pub(super) fn sink_under(&self, under: u32, pt: (i32, i32)) -> Under {
        const WS_EX_LAYERED: u32 = 0x8_0000;
        let Some(top) = self.windows.root(under.into()) else { return Under::Window };
        let mut chain = vec![under];
        let mut covered = false;
        while let Some((up, layered)) =
            self.windows.see(u64::from(chain[chain.len() - 1]), |w| (w.parent, w.ex_style & WS_EX_LAYERED != 0))
        {
            if up == 0 || chain.len() > 100 {
                break;
            }
            covered |= layered;
            chain.push(up);
        }
        let mut boards = self.sinks.windows();
        boards.retain(|&hwnd| chain.contains(&hwnd) || (!covered && self.windows.root(hwnd.into()) == Some(top)));
        boards.sort_by_key(|hwnd| chain.iter().position(|up| up == hwnd).unwrap_or(usize::MAX));
        for hwnd in boards {
            let Some(client) = self.windows.with(hwnd.into(), |w| w.client) else { continue };
            if !self.window_shown(hwnd) {
                continue;
            }
            let Some(sink) = self.sinks.at(hwnd, client.local(self.window_point(hwnd, pt))).and_then(|h| h.sink) else {
                continue;
            };
            // 没说鼠标给谁的、那个窗口没了的，等于没挂
            let Some(takes) =
                self.windows.with(sink.hwnd.into(), |w| w.message || w.style & base_nt::window::WS_VISIBLE != 0)
            else {
                continue;
            };
            return if takes && self.takes_mouse(hwnd) { Under::Sink(sink.hwnd) } else { Under::Nobody };
        }
        Under::Window
    }

    /// 光标底下那一块有输入口管着、又没人收
    pub(super) fn sinks_nobody(&self) -> bool {
        let at = *self.cursor.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        self.window_under(at.0, at.1).is_some_and(|under| matches!(self.sink_under(under, at), Under::Nobody))
    }

    /// `hwnd` 和它的父窗口都看得见
    fn window_shown(&self, hwnd: u32) -> bool {
        let mut at = hwnd;
        for _ in 0..100 {
            match self.windows.see(at.into(), |w| (w.parent, w.style & base_nt::window::WS_VISIBLE != 0)) {
                Some((0, shown)) => return shown,
                Some((up, true)) => at = up,
                _ => return false,
            }
        }
        false
    }

    /// 取走的这条是经输入口来的：答挂着它的窗口，和那一块的坐标怎么换到屏幕上
    pub(super) fn sunk(&self, m: &base_nt::queue::Message) -> Option<(u32, [f32; 16])> {
        if !self.sinks.any() || self.input.of(Self::thread_id()).capture != 0 {
            return None;
        }
        let (hwnd, last) = self.sinks.of(m.hwnd)?;
        let client = self.windows.with(hwnd.into(), |w| w.client)?;
        let at = client.local(self.window_point(hwnd, m.pt));
        let mut world =
            self.sinks.at(hwnd, at).filter(|h| h.sink.as_ref().is_some_and(|s| s.hwnd == m.hwnd)).unwrap_or(last).world;
        let screen = self.message_screen(m.pt);
        for (cell, by) in [(12, screen.0 - at.0), (13, screen.1 - at.1)] {
            world[cell] += by as f32;
        }
        Some((hwnd, world))
    }

    /// 经输入口来的那条怎么给（[`Calls::hardware_mouse`] 的另一半）
    pub(super) fn sunk_mouse(
        &self,
        m: &base_nt::queue::Message,
        (turn, again): (bool, bool),
        (window, world): (u32, [f32; 16]),
        out: &mut base_nt::queue::Message,
    ) -> bool {
        use base_nt::window::*;
        const WM_XBUTTONDOWN: u32 = 0x020B;
        const PRESSED: [u32; 7] = [0x0201, 0x0203, 0x0204, 0x0206, 0x0207, 0x0209, 0x020B];
        self.hover_taken(m.hwnd, true);
        let shown = self.windows.with(m.hwnd.into(), |w| !w.message) == Some(true);
        if shown {
            // 看得见的那种：每一遍都问光标（滚轮不问），按下不换前台
            if m.message < base_nt::input::WM_MOUSEWHEEL || m.message == WM_XBUTTONDOWN {
                let code = low_high(HTCLIENT as i32, m.message as i32);
                let _ = self.send(m.hwnd, WM_SETCURSOR, m.hwnd.into(), code);
            }
        } else if !again && PRESSED.contains(&m.message) {
            if let Some(top) = self.windows.root(window.into()).filter(|&top| top != self.input.foreground()) {
                self.set_foreground_how(top, WA_ACTIVE, false);
            }
        }
        if !turn {
            return self.mouse_hook((m.message, m.wparam), self.message_screen(m.pt), m.hwnd, HTCLIENT as u32);
        }
        self.leave_pointer(m.hwnd);
        self.give_pointer(m, false, out);
        self.with_queue_left(|q| q.pointer.moved_by(world));
        true
    }

    /// 文档「GetPointerInputTransform」：经输入口来的才有，从那个可视块自己的坐标换到屏幕；别的答 FALSE、错误码 232。
    /// 号和个数借来的 user32 先核对过（补丁 0997）
    pub(super) fn pointer_transform(&self, a: &Arguments) -> Status {
        let mut last = (false, None);
        self.with_queue_left(|q| last = (q.pointer.last.is_some(), q.pointer.world));
        let error = match last {
            (false, _) => ERROR_INVALID_PARAMETER,
            (true, None) => ERROR_NO_DATA,
            (true, Some(world)) => {
                let bytes: Vec<u8> = world.iter().flat_map(|cell| cell.to_le_bytes()).collect();
                if self.memory.write(a.get(0), &bytes) {
                    return Status(1);
                }
                ERROR_NOACCESS
            }
        };
        self.set_last_error(error);
        Status(0)
    }
}
