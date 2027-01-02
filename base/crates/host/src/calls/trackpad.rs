// SPDX-License-Identifier: LGPL-2.1-or-later
//! Apple NSEvent.scrollingDeltaX/Y、hasPreciseScrollingDeltas、phase、momentumPhase、
//! isDirectionInvertedFromDevice。系统已经按自然滚动调过方向，Windows 横轴正向朝右。
//! 微软 WM_MOUSEWHEEL、WM_MOUSEHWHEEL、RAWMOUSE、SCROLLINFO、SetPropW。
use super::*;
use crate::mac_input::Scroll;
use base_nt::scroll::Bar;

#[derive(Default)]
struct Motion {
    target: u32,
    fractions: [f64; 2],
    legacy: [i32; 2],
    swiping: Option<f64>,
    scrolling: bool,
    fine: bool,
    paged: bool,
}

#[derive(Default, Debug, PartialEq)]
struct Output {
    raw: [i32; 2],
    legacy: [i32; 2],
    page: u32,
}

fn blocked(bar: Bar, right: bool) -> bool {
    let end = i64::from(bar.max) - i64::from(bar.page.saturating_sub(1));
    !bar.needed() || if right { i64::from(bar.pos) >= end } else { bar.pos <= bar.min }
}

impl Motion {
    fn destination(&self, e: Scroll) -> Option<u32> {
        // NSEvent.phase 的 Ended、Cancelled 收尾上一回。光标此刻可能已在邻窗上，
        // 不能用零位移改掉给 momentumPhase 留的目标，也不能把未发完的横滚交给邻窗。
        (e.momentum != 0 || e.phase & (8 | 16) != 0).then_some(self.target)
    }

    fn take(&mut self, event: Scroll, fine: bool, edge: bool) -> Output {
        let mut out = Output::default();
        // NSEventPhaseBegan、Ended、Cancelled。松手不丢余量，惯性接着同一回走。
        if (event.phase | event.momentum) & 16 != 0 {
            *self = Self::default();
            return out;
        }
        if fine != self.fine {
            *self = Self { target: self.target, fine, ..Self::default() };
        }
        if event.phase & 1 != 0 || (event.phase == 0 && event.momentum == 0) {
            // 同一控件连续拨几下也能凑够一格，只有取消、换目标或换精度才清余量。
            self.swiping = None;
            self.scrolling = false;
            self.paged = false;
        }
        if !event.x.is_finite() || !event.y.is_finite() {
            return out;
        }
        if self.paged && event.momentum != 0 {
            return out;
        }
        let mut x = event.x;
        // 本项目的手感：在起点已到头、系统允许翻页才留横向独占的手势，松手满 72 点算一次。
        if !self.scrolling && self.swiping.is_none() && (event.x != 0. || event.y != 0.) {
            if edge
                && event.pages
                && event.precise
                && event.phase != 0
                && event.momentum == 0
                && event.x != 0.
                && event.y == 0.
            {
                self.swiping = Some(0.);
            } else {
                self.scrolling = true;
            }
        }
        if let Some(distance) = self.swiping {
            x += distance;
            // 斜着滚、反向滚回可滚区或滚动条中途改变，交回先前攒着的位移。
            if edge && event.y == 0. && event.momentum == 0 {
                self.swiping = Some(x);
                if event.phase & 8 == 0 {
                    return out;
                }
                if x.abs() >= 72. {
                    out.page = if x < 0. { 1 } else { 2 };
                    self.swiping = None;
                    self.paged = true;
                    return out;
                }
            }
            self.swiping = None;
            self.scrolling = true;
        }
        // 本项目取三行各 16 点为一格；非精确设备按格。两轴各存不足一单位和不足一格的部分。
        for (i, d) in [event.y, x].into_iter().enumerate() {
            let value = (d * if event.precise { 2.5 } else { 120. }).clamp(-32760., 32760.) + self.fractions[i];
            let step = value.trunc() as i32;
            self.fractions[i] = value - f64::from(step);
            out.raw[i] = step;
            self.legacy[i] += step;
            out.legacy[i] = if fine { self.legacy[i] } else { self.legacy[i] / 120 * 120 };
            self.legacy[i] -= out.legacy[i];
        }
        out
    }
}

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    pub(super) fn trackpad(&self, e: Scroll) {
        thread_local! {static STATE: std::cell::RefCell<Motion> = Default::default();}
        let target = STATE.with_borrow(|s| s.destination(e)).unwrap_or_else(|| self.wheel_target());
        if target == 0 || self.windows.full(target.into()).is_none() {
            // 失去目标后没有哪一窗能接这回惯性，尤其不能沿用上一次的窗口。
            STATE.with_borrow_mut(|s| *s = Motion::default());
            return;
        }
        let mut at = target;
        let atom = self.atoms.find(&"Keainie.PreciseWheel".encode_utf16().collect::<Vec<_>>()).ok();
        let (mut fine, mut edge) = (false, None);
        let right = STATE.with_borrow(|s| {
            let prior = if e.phase & 1 != 0 || s.target != target { 0. } else { s.swiping.unwrap_or_default() };
            prior + e.x > 0.
        });
        for _ in 0..64 {
            let Some((parent, precise, bar)) = self.windows.with(at.into(), |w| {
                (
                    w.parent,
                    w.props.iter().any(|p| Some(p.0) == atom && p.1 != 0),
                    w.scroll.as_ref().filter(|_| w.style & base_nt::window::WS_HSCROLL != 0).map(|b| b[0]),
                )
            }) else {
                return;
            };
            fine |= precise;
            if let Some(bar) = bar {
                edge = Some(edge.unwrap_or(true) && blocked(bar, right));
            }
            if parent == 0 {
                break;
            }
            at = parent;
        }
        let registered = self.raw_input.lock().unwrap_or_else(std::sync::PoisonError::into_inner).mouse().is_some();
        let out = STATE.with_borrow_mut(|s| {
            if s.target != target {
                *s = Motion { target, ..Motion::default() }
            }
            s.take(e, fine, !registered && edge == Some(true))
        });
        if out.page != 0 {
            // WM_APPCOMMAND，FAPPCOMMAND_MOUSE；只给一次前进或后退。
            self.notify_later(at, 0x319, target.into(), u64::from(0x8000 | out.page) << 16);
        }
        for (i, delta) in out.raw.into_iter().enumerate() {
            if delta == 0 {
                continue;
            }
            let mouse = base_nt::raw_input::Mouse {
                buttons: if i == 0 { 0x400 } else { 0x800 },
                data: delta as u16,
                ..Default::default()
            };
            if !self.raw_mouse(mouse, raw::MAC_MOUSE) {
                let d = out.legacy[i];
                let tick = if fine { d } else { d.signum() * 120 };
                if tick != 0 {
                    for _ in 0..d / tick {
                        self.wheel_to(target, tick, if i == 0 { 0x20a } else { 0x20e }, 0);
                    }
                }
            }
        }
    }
}

#[test]
fn axes_momentum_and_pages_do_not_double_count() {
    let mut s = Motion::default();
    let mut e = Scroll { x: -8., y: 12., precise: true, pages: true, phase: 1, momentum: 0 };
    assert_eq!(s.take(e, false, true).raw, [30, -20]);
    e.phase = 8;
    assert_eq!(s.take(e, false, true).legacy, [0, 0]);
    e.phase = 0;
    e.momentum = 1;
    e.y = 24.;
    assert_eq!(s.take(e, false, true).legacy, [120, 0]);
    e.phase = 1;
    e.momentum = 0;
    assert_eq!(s.take(e, true, true).legacy, [60, -20]);
    e.x = -80.;
    e.y = 0.;
    assert_eq!(s.take(e, false, true), Output::default());
    e.phase = 8;
    e.x = 0.;
    assert_eq!(s.take(e, false, true).page, 1);
    e.phase = 0;
    e.momentum = 1;
    e.x = -80.;
    assert_eq!(s.take(e, false, true), Output::default());
    e.phase = 1;
    e.momentum = 0;
    assert_eq!(s.take(e, false, false).legacy, [0, -120]);
    assert!(blocked(Bar { pos: 91, page: 10, ..Default::default() }, true));
    assert!(!blocked(Bar { pos: 90, page: 10, ..Default::default() }, true));
}

#[test]
fn short_moves_accumulate_and_a_reversal_returns_to_scroll() {
    let mut s = Motion::default();
    let mut e = Scroll { x: 0., y: 16., precise: true, pages: true, phase: 1, momentum: 0 };
    assert_eq!([1, 2, 3].map(|_| s.take(e, false, false).legacy[0]), [0, 0, 120]);
    e.x = 30.;
    e.y = 0.;
    assert_eq!(s.take(e, false, true), Output::default());
    e.phase = 4;
    e.x = -78.;
    assert_eq!(s.take(e, false, false).legacy, [0, -120]);
    e.x = 100.;
    e.y = 1.;
    e.phase = 1;
    assert_eq!(s.take(e, true, true).legacy, [2, 250]);
    e.phase = 16;
    assert_eq!(s.take(e, true, true), Output::default());
}

// Apple NSEvent.phase、momentumPhase。手指离板的零位移不能把余量和后续惯性送到邻窗。
#[test]
fn fourth_end_over_another_window() {
    let mut s = Motion { target: 11, ..Default::default() };
    let mut e = Scroll { x: -32., y: 32., precise: true, pages: false, phase: 1, momentum: 0 };
    assert_eq!(s.take(e, false, false).legacy, [0, 0]);
    e.phase = 8;
    e.x = 0.;
    e.y = 0.;
    assert_eq!(s.destination(e).unwrap_or(22), 11);
    assert_eq!(s.take(e, false, false), Output::default());
    e = Scroll { x: -16., y: 16., phase: 0, momentum: 1, ..e };
    assert_eq!(s.destination(e).unwrap_or(22), 11);
    assert_eq!(s.take(e, false, false).legacy, [120, -120]);
    e.momentum = 16;
    assert_eq!(s.take(e, false, false), Output::default());
    assert_eq!(s.destination(e), Some(0));
    e.momentum = 0;
    assert_eq!(s.destination(e).unwrap_or(22), 22);
    e.phase = 1;
    assert_eq!(s.destination(e).unwrap_or(22), 22);
}
