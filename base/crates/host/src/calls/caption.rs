// SPDX-License-Identifier: LGPL-2.1-or-later
//! 标题栏按钮。真 Windows 2025 的 CB/*（tools/nt-answers/chromium/caption.c）。

use super::*;
use base_nt::metrics::Rect;
use base_nt::window::*;
use base_nt::zoom::{SC_MAXIMIZE, SC_MINIMIZE, SC_RESTORE};

const INVISIBLE: u32 = 0x8000;
const WS_EX_CONTEXTHELP: u32 = 0x400;
const CS_NOCLOSE: u32 = 0x200;
const HITS: [(usize, u64); 4] = [(5, 20), (2, 8), (3, 9), (4, 21)];

#[derive(Clone, Copy)]
pub(super) struct Button {
    pub(super) rect: Rect,
    pub(super) state: u32,
}

impl Button {
    fn contains(self, (x, y): (i32, i32)) -> bool {
        (self.rect.left..self.rect.right).contains(&x) && (self.rect.top..self.rect.bottom).contains(&y)
    }
}

/// 文档「TITLEBARINFOEX」里的序号。CB/rect_* 给的是离窗口右边和上边的距离。
/// ADR 0331：按钮按窗口 DPI 排，不能把屏幕原点也一起乘。
pub(super) fn buttons(style: u32, ex: u32, r: Rect, whole: bool) -> [Button; 6] {
    let mut b = [Button { rect: Rect::default(), state: INVISIBLE }; 6];
    let s = base_nt::metrics::layout_scale();
    let at = |left, top, right, bottom| Button {
        rect: Rect {
            left: r.right + left * s,
            top: r.top + top * s,
            right: r.right + right * s,
            bottom: r.top + bottom * s,
        },
        state: 0,
    };
    // CB/rect_popup、rect_whole：经典按钮。第 4 格是边框里面整块，不能拿它当问号按钮。
    if whole {
        let edge = inner_rect(style, ex, r).left - r.left;
        let d = edge / s;
        for (index, offset) in [(5, 0), (3, 22), (2, 44)] {
            b[index] = at(-23 - d - offset, d - 1, 1 - d - offset, d + 23);
        }
        b[4] = Button {
            rect: Rect { left: r.left + edge, top: r.top + edge, right: r.right - edge, bottom: r.bottom - edge },
            state: 0,
        };
    } else if style & WS_SYSMENU != 0 && style & WS_CAPTION == WS_CAPTION {
        if ex & WS_EX_TOOLWINDOW != 0 {
            b[5] = at(-29, 7, -8, 28);
            return b;
        }
        let boxes = style & (WS_MINIMIZEBOX | WS_MAXIMIZEBOX) != 0;
        let help = !boxes && ex & WS_EX_CONTEXTHELP != 0;
        let fixed = style & WS_THICKFRAME == 0;
        let zoomed = style & WS_MAXIMIZE != 0;
        let (right, top, bottom) = if zoomed {
            (-8, 8, 30)
        } else if fixed {
            (-2, 1, 26)
        } else {
            (-7, 1, 31)
        };
        let left = right
            - if !boxes && !help {
                34
            } else if zoomed {
                48
            } else {
                47
            };
        b[5] = at(left, top, right, bottom);
        if boxes {
            b[3] = at(left - 46, top, left, bottom);
            b[2] = at(left - 93, top, left - 46, bottom);
            b[3].state = u32::from(style & WS_MAXIMIZEBOX == 0);
            b[2].state = u32::from(style & WS_MINIMIZEBOX == 0);
        } else if help {
            b[4] = at(left - 47, top, left, bottom);
        }
    }
    b
}

/// CB/close_click、help_click、*_bare、min_nobox：系统标题栏这里直接给非客户区消息，
/// 没问程序 WM_NCHITTEST。客户区伸进来的（*_whole、kid_*）照常问，直接调 DefWindowProc
/// 的 WM_NCHITTEST 也仍照 Window/he_*。只在实际鼠标输入、标题栏按钮这一段用。
pub(super) fn system_hit(style: u32, ex: u32, r: Rect, client: Rect, pt: (i32, i32), s: i32) -> Option<i64> {
    // CB/rect_zoomed 的最左边界。窗口外、客户区、菜单栏都不能截走。
    if style & WS_CAPTION != WS_CAPTION || pt.1 >= client.top || pt.0 < r.right.saturating_sub(149 * s) {
        return None;
    }
    let _units = base_nt::metrics::layout_at(s);
    if pt.1 >= inner_rect(style, ex, r).top || own_caption(style, ex, r, client) {
        return None;
    }
    let b = buttons(style, ex, r, false);
    for (i, hit) in HITS {
        if b[i].contains(pt) {
            return Some(hit as i64);
        }
    }
    (hit_edges(style, ex, r, pt.0, pt.1) == 2).then_some(2)
}

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// CB/rect_gray、rect_noclose、close_gray、close_noclose。没取过菜单不用为问状态去装资源。
    pub(super) fn close_disabled(&self, hwnd: u32) -> bool {
        let Some((class, instance, menu)) = self.windows.with(hwnd.into(), |w| (w.class, w.instance, w.system_menu))
        else {
            return true;
        };
        if self.classes.by_atom(class, instance).is_some_and(|c| c.fields.style & CS_NOCLOSE != 0) {
            return true;
        }
        menu != 0
            && self
                .icons
                .with_menu(menu, |m| {
                    // 真 Windows captionmore.c 的 removed：删掉关闭项也算禁用。
                    !m.items.iter().any(|i| {
                        i.id == SC_CLOSE && i.state & (base_nt::menu::MF_GRAYED | base_nt::menu::MF_DISABLED) == 0
                    })
                })
                .unwrap_or(false)
    }

    /// 文档「WM_GETTITLEBARINFOEX」「TITLEBARINFOEX」：两种位数都是 140 字节，先核对 cbSize。
    pub(super) fn title_info_ex(&self, hwnd: u32, dest: u64) -> i64 {
        let mut size = [0; 4];
        if !self.memory.read(dest, &mut size) || u32::from_le_bytes(size) != 140 {
            return 0;
        }
        let Some((style, ex, r, c)) = self.windows.with(hwnd.into(), |w| (w.style, w.ex_style, w.window, w.client))
        else {
            return 0;
        };
        let scale = self.window_scale(hwnd.into());
        let _units = base_nt::metrics::layout_at(scale);
        // 真 Windows captionmore.c（96 DPI）：未显示的普通标题栏用经典按钮的矩形。
        // 和 CB/rect_whole 不同，第 4 格仍不可见。这里只改查询，不改命中区。
        let classic = style & (WS_VISIBLE | WS_CAPTION | WS_SYSMENU | WS_THICKFRAME)
            == WS_CAPTION | WS_SYSMENU | WS_THICKFRAME
            && ex & WS_EX_TOOLWINDOW == 0
            && r != c;
        let mut b = buttons(style, ex, r, r == c);
        if classic {
            let old = buttons(style, ex, r, true);
            for index in [2, 3, 5] {
                if b[index].state != INVISIBLE {
                    b[index].rect = old[index].rect;
                }
            }
        }
        if b[5].state == 0 && self.close_disabled(hwnd) {
            b[5].state = 1;
        }
        let (title, states) = relate::title_bar(style, ex, r);
        // CM/usual：标题栏本身在 rcTitleBar，第 0 个子项的矩形留空。
        b[0] = Button { rect: Rect::default(), state: states[0] };
        let mut out = [0; 140];
        out[..4].copy_from_slice(&size);
        out[4..20].copy_from_slice(&rect_bytes(self.caller_area(title, scale)));
        for (i, button) in b.iter().enumerate() {
            out[20 + i * 4..24 + i * 4].copy_from_slice(&button.state.to_le_bytes());
            if button.state != INVISIBLE {
                out[44 + i * 16..60 + i * 16].copy_from_slice(&rect_bytes(self.caller_area(button.rect, scale)));
            }
        }
        i64::from(self.memory.write(dest, &out))
    }

    /// 文档「WM_NCMOUSEMOVE」「WM_NCMOUSELEAVE」。只画底座自己的框，状态没变就不重画。
    pub(super) fn light_caption(&self, hwnd: u32, hit: u8, pressed: bool) {
        let changed = self.windows.with(hwnd.into(), |w| {
            if !w.draws_frame() || w.style & WS_CAPTION != WS_CAPTION {
                return false;
            }
            let now = (hit, pressed);
            std::mem::replace(&mut w.off_card().kept.caption_button, now) != now
        });
        if changed == Some(true) {
            self.draw_frame_in(hwnd, || self.frame_part(hwnd, 1));
        }
    }

    pub(super) fn hover_caption(&self, hwnd: u32, hit: u64) {
        let on = matches!(hit, 8 | 9 | 20);
        let previous = self.with_own_queue(|q| {
            if on {
                q.hot_caption.replace(hwnd)
            } else if q.hot_caption == Some(hwnd) {
                q.hot_caption.take()
            } else {
                None
            }
        });
        if let Some(old) = previous.filter(|&old| old != hwnd || !on) {
            self.light_caption(old, 0, false);
        }
        if on {
            self.light_caption(hwnd, hit as u8, false);
        }
    }

    /// CB/*_direct、*_middle、*_back、close_turn_*。按下即抓，松开看系统按钮矩形，
    /// 不再问程序命中。WM_CAPTURECHANGED 在命令前面，命令带按下时的屏幕坐标。
    pub(super) fn press_caption(&self, hwnd: u32, hit: u64, down: u64) {
        if !self.owns(hwnd) {
            return;
        }
        let Some((index, _)) = HITS.into_iter().find(|&(_, h)| h == hit) else { return };
        let Some((style, ex, r, c)) = self.windows.with(hwnd.into(), |w| (w.style, w.ex_style, w.window, w.client))
        else {
            return;
        };
        let button = {
            let _units = base_nt::metrics::layout_at(self.window_scale(hwnd.into()));
            buttons(style, ex, r, r == c)[index]
        };
        // 微软 WM_CANCELMODE、WM_CAPTURECHANGED 和 Window/capture_switch、capture_same：
        // 同步通知里放开再抓回原窗是新的一次。旧按下不能替它取松开或执行关闭命令。
        let me = Self::thread_id();
        let (_, capture) = self.change_capture(hwnd);
        if !self.input.still_captured(me, capture) || !self.owns(hwnd) {
            return;
        }
        let mut pressed = button.contains(self.inside_point(hwnd, (down as i16 as i32, (down >> 16) as i16 as i32)));
        self.light_caption(hwnd, if pressed { hit as u8 } else { 0 }, pressed);
        let mut inside = false;
        loop {
            use drag::Next;
            let next = self.drag_message(drag::Wait::Button(capture));
            let (Next::To(pt) | Next::Drop(pt)) = next else { break };
            let over = button.contains(self.window_point(hwnd, pt));
            if matches!(next, Next::Drop(_)) {
                inside = over;
                break;
            }
            if over != pressed {
                pressed = over;
                self.light_caption(hwnd, if over { hit as u8 } else { 0 }, over);
            }
        }
        self.light_caption(hwnd, 0, false);
        // CB/min_pass、max_pass：先释放、通知，再执行命令，最后才看光标下面的窗口。
        // AttachThreadInput 连着的线程也能换捕获，核对和放开不能分两步。
        if !self.input.release_if_captured(me, capture) {
            return;
        }
        self.announce_window(base_nt::win_event::EVENT_SYSTEM_CAPTUREEND, hwnd);
        self.capture_changed(hwnd, 0);
        if inside && button.state == 0 {
            self.caption_command(hwnd, hit, down);
        }
        self.pointer_again();
    }

    // CB/close_gray、max_nomax、max_zoomed：放开以后窗口过程可以改菜单、毁窗口。
    fn caption_command(&self, hwnd: u32, hit: u64, down: u64) {
        let Some(style) = self.windows.with(hwnd.into(), |w| w.style) else { return };
        if style & WS_SYSMENU == 0 {
            return;
        }
        let command = match hit {
            20 if !self.close_disabled(hwnd) => SC_CLOSE,
            8 if style & WS_MINIMIZEBOX != 0 => SC_MINIMIZE,
            9 if style & WS_MAXIMIZEBOX != 0 => {
                if style & WS_MAXIMIZE != 0 {
                    SC_RESTORE
                } else {
                    SC_MAXIMIZE
                }
            }
            _ => return,
        };
        let _ = self.send(hwnd, WM_SYSCOMMAND, command.into(), down);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// CB/rect_full、rect_nomax、rect_gray，右边不含；ADR 0331 按窗口的倍数排。
    #[test]
    fn caption_buttons_at_both_scales() {
        for s in [1, 2] {
            let _units = base_nt::metrics::layout_at(s);
            let r = Rect { left: -500, top: -50, right: 0, bottom: 250 }.scaled(s);
            let style = WS_CAPTION | WS_THICKFRAME | WS_SYSMENU | WS_MINIMIZEBOX;
            let b = buttons(style, 0, r, false);
            assert_eq!(b[2].rect, Rect { left: -147, top: -49, right: -100, bottom: -19 }.scaled(s));
            assert!(b[2].contains((-101 * s, -20 * s)));
            assert!(!b[2].contains((-100 * s, -20 * s)));
            assert_eq!(b[3].state, 1);
            assert_eq!(b[4].state, INVISIBLE);
            assert_eq!(b[5].state, 0);
        }
    }

    /// CB/close_whole、min_whole、max_whole、close_popup：客户区占满时系统按钮位置变了。
    #[test]
    fn caption_whole_client() {
        let _units = base_nt::metrics::layout_at(1);
        let r = Rect { left: 0, top: 0, right: 500, bottom: 300 };
        let b = buttons(WS_CAPTION | WS_THICKFRAME | WS_SYSMENU, 0, r, true);
        assert!(b[5].contains((473, 18)));
        assert!(!b[2].contains((380, 18)));
        assert!(!b[3].contains((426, 18)));
        assert_eq!(buttons(WS_POPUP, 0, r, true)[4].rect, r);
    }

    // Window/enable_click_top、CB/close_click：消息排队后弹出模态对话框，
    // 取走时已经禁用的主人不能再收到关闭按钮的按下。
    #[test]
    fn queued_caption_click_cannot_reach_disabled_owner() -> Result<(), &'static str> {
        use super::super::objects::tests::{Alone, TestHost};
        let calls = Calls::<TestHost, Alone>::new(Alone, crate::pages::MacPages::without_low());
        let window = Rect { left: 0, top: 0, right: 500, bottom: 300 };
        let style = WS_VISIBLE | WS_CAPTION | WS_THICKFRAME | WS_SYSMENU;
        let client = Rect { top: 31, ..window };
        let hwnd = calls.windows.add(Window { style, window, client, ..Default::default() }).ok_or("没建成窗口")?;
        let pt = base_nt::metrics::point_in((475, 15), 1, crate::display::input_scale());
        let m = base_nt::queue::Message { hwnd, pt, message: 0x201, wparam: 1, lparam: 0, time: 1 };
        assert_eq!(calls.pass_through(hwnd, pt), Some((hwnd, Some(20))));
        calls.windows.with(hwnd.into(), |w| w.style |= WS_DISABLED);
        assert!(!calls.hardware_mouse(&m, 0));
        // Window/enable_top_child：子窗口自己的样式不变，也不能收到排队中的按下。
        let child = calls
            .windows
            .add(Window { parent: hwnd, style: WS_VISIBLE | WS_CHILD, window: client, client, ..Default::default() })
            .ok_or("没建成子窗口")?;
        let pt = base_nt::metrics::point_in((50, 50), 1, crate::display::input_scale());
        assert!(!calls.hardware_mouse(&base_nt::queue::Message { hwnd: child, pt, ..m }, 0));
        Ok(())
    }
}
