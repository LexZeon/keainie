// SPDX-License-Identifier: LGPL-2.1-or-later
//! 微软「Private Display Device Contexts」「GetDC」「BeginPaint」「ReleaseDC」。
//! CS_OWNDC 每扇窗口各有一份。选入对象、程序裁剪、SaveDC 的栈和 gdi32 直接读写的属性都跟着它。
//! 只有系统给的更新区按次进出，擦背景的窗口过程里还可能再画。

use super::*;

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// 建 DC 要查窗口坐标，在窗口表锁外建。回来按完整窗口号登记，撞车或窗口已销毁都收掉多建的。
    fn first_dc(&self, window: u32) -> Option<u32> {
        let candidate = self.make_dc(Dc { window, private: true, ..Dc::default() })?;
        let chosen = self
            .windows
            .with(window.into(), |w| {
                let slot = w.off_card().private_dc.as_mut()?;
                if *slot == 0 {
                    *slot = candidate;
                }
                Some(*slot)
            })
            .flatten();
        if chosen != Some(candidate) {
            self.retire_dc(candidate);
        }
        chosen
    }

    /// 挪窗或进出更新区只改可见矩形。其余属性（例如颜色、背景模式）是程序的。
    fn refresh_visible(&self, dc: &Dc) {
        if let Some((_, bounds)) = self.dc_place(dc) {
            self.write_attr(dc, crate::wine::dc_attr::VIS_RECT, &rect_bytes(&bounds));
            if dc.mirrored {
                self.refresh_map(dc.handle);
            }
        }
    }

    pub(super) fn client_dc(&self, window: u32, clip: Option<Rect>, region: Option<&Region>) -> Option<u32> {
        let shape = region.filter(|r| r.rects().len() > 1);
        let kept = if window == 0 { None } else { self.windows.with(window.into(), |w| w.private_dc).flatten() };
        if let Some(kept) = kept {
            let hdc = if kept == 0 { self.first_dc(window)? } else { kept };
            let dc = match clip {
                Some(rect) => self.push_paint(hdc, rect, shape)?,
                None => self.find_dc(hdc.into())?,
            };
            self.refresh_visible(&dc);
            return Some(hdc);
        }
        let hdc = self.new_dc(window, false, clip, clip.is_some())?;
        if let Some(shape) = shape {
            self.set_paint_region(hdc, shape.clone());
        }
        Some(hdc)
    }

    /// EndPaint、擦完背景和中途失败都走这里。ReleaseDC 不能替 EndPaint 退掉这一层。
    pub(super) fn finish_drawing(&self, hdc: u64) {
        let Some(dc) = self.find_dc(hdc) else { return };
        if !dc.private {
            self.drop_dc(dc);
        } else if let Some(restored) = self.pop_paint(dc.handle) {
            self.refresh_visible(&restored);
            if !restored.painting {
                if let Some(top) = self.windows.canvas_root(restored.window.into()) {
                    self.present(top);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calls::objects::tests::{Alone, TestHost};
    use base_nt::window::{Window, WS_VISIBLE};

    type Test = Calls<TestHost, Alone>;

    fn setup() -> Result<Test, &'static str> {
        let c = Test::new(Alone, crate::pages::MacPages::without_low());
        c.set_screen(base_nt::metrics::Screen::FALLBACK);
        c.set_wine_checked(true);
        c.place_gdi().map_err(|_| "建 GDI 表")?;
        Ok(c)
    }

    fn window(c: &Test, own: bool) -> Result<u32, &'static str> {
        let client = Rect { left: 0, top: 0, right: 100, bottom: 100 };
        c.windows
            .add(Window {
                private_dc: own.then_some(0),
                style: WS_VISIBLE,
                window: client,
                client,
                ..Window::default()
            })
            .ok_or("建窗口")
    }

    // Shape/mirror：200 宽的客户区只剩右边 60 列。系统区域在屏幕上从 490 起，
    // 相对客户区原点是 -60..0，GetClipBox 则答逻辑坐标 0..60。
    #[test]
    fn mirrored_client_keeps_its_axis_when_clipped() -> Result<(), &'static str> {
        let c = setup()?;
        let rect = |left, right| Rect { left, top: 0, right, bottom: 80 };
        let bounds = Rect { left: 350, top: 100, right: 550, bottom: 200 };
        let w = c
            .windows
            .add(Window {
                style: WS_VISIBLE,
                ex_style: base_nt::window::WS_EX_LAYOUTRTL,
                window: bounds,
                client: bounds,
                shape: Some(Arc::new(Region::rect(rect(140, 200)))),
                ..Window::default()
            })
            .ok_or("建镜像窗")?;
        let h = c.client_dc(w, None, None).ok_or("取 DC")?;
        let dc = c.find_dc(h.into()).ok_or("查 DC")?;
        assert_eq!(c.system_region(&dc).bounds(), Rect { left: 490, top: 100, right: 550, bottom: 180 });
        let mut clip = [0i32; 4];
        assert_eq!(c.get_app_clip_box(&Arguments::over(&[h.into(), clip.as_mut_ptr() as u64])).0, 2);
        assert_eq!(clip, [0, 0, 60, 80]);
        assert_eq!(dc.device_pixel((0, 0)), (199, 0));
        assert_eq!(dc.device_rect(rect(0, 60)), rect(140, 200));
        assert_eq!(c.mirrored_region(&dc, Region::rect(rect(3, 9))).bounds(), rect(191, 197));
        c.finish_drawing(h.into());
        // BeginPaint 的小块也不能当整扇窗口翻。
        let h = c.client_dc(w, Some(rect(158, 162)), None).ok_or("取局部 DC")?;
        let dc = c.find_dc(h.into()).ok_or("查局部 DC")?;
        assert_eq!(dc.device_pixel((0, 0)), (199, 0));
        assert_eq!(c.get_app_clip_box(&Arguments::over(&[h.into(), clip.as_mut_ptr() as u64])).0, 2);
        assert_eq!(clip, [38, 0, 42, 80]);
        c.finish_drawing(h.into());
        Ok(())
    }

    // 微软「Private Display Device Contexts」「SetLayout」：裁剪和改宽不重置程序选的布局。
    #[test]
    fn mirrored_private_dc_tracks_the_client_width() -> Result<(), &'static str> {
        let c = setup()?;
        let w = window(&c, true)?;
        c.windows.with(w.into(), |w| w.ex_style = base_nt::window::WS_EX_LAYOUTRTL);
        let get = || -> Result<_, &'static str> {
            let h = c.client_dc(w, None, None).ok_or("取私有 DC")?;
            c.find_dc(h.into()).ok_or("查私有 DC")
        };
        let first = get()?;
        assert_eq!(first.device_pixel((3, 0)), (96, 0));
        assert_eq!(c.save_dc(&Arguments::over(&[first.handle.into()])).0, 1);
        c.windows.with(w.into(), |w| {
            w.client.right = 140;
            w.window.right = 140;
        });
        assert_eq!(get()?.device_pixel((3, 0)), (136, 0));
        assert_eq!(c.set_layout(&Arguments::over(&[first.handle.into(), 0, 0])).0, 1);
        assert_eq!(get()?.device_pixel((3, 0)), (3, 0));
        assert_eq!(c.restore_dc(&Arguments::over(&[first.handle.into(), 1])).0, 1);
        let restored = c.find_dc(first.handle.into()).ok_or("恢复私有 DC")?;
        assert_eq!(restored.device_pixel((3, 0)), (136, 0));
        c.remove_window(w);
        Ok(())
    }

    #[test]
    fn private_follows_one_window() -> Result<(), &'static str> {
        let c = setup()?;
        let a = window(&c, true)?;
        let b = window(&c, true)?;
        let common = window(&c, false)?;
        let get = |w: u32| c.get_dc_simple(&Arguments::over(&[w.into()])).0;
        let first = get(a);
        let second = get(b);
        assert_ne!(first, second);
        let slot = first & 0xffff;
        c.dcs().get_mut(&slot).ok_or("取 DC")?.pen = 123;
        assert!(c.free_dc(first.into()));
        assert_eq!(get(a), first);
        assert_eq!(c.find_dc(first.into()).ok_or("私有 DC")?.pen, 123);
        assert_ne!(c.find_dc(second.into()).ok_or("另一扇窗")?.pen, 123);
        // 文档「GetDCEx」的 DCX_CACHE 和「GetWindowDC」不借用私有客户区 DC。
        let ex = |flags| c.get_dc(&Arguments::over(&[a.into(), 0, flags])).0;
        assert_eq!(ex(0), first);
        assert_eq!(ex(DCX_USESTYLE.into()), first);
        for hdc in [get(common), ex(2), ex(1), c.get_window_dc(&Arguments::over(&[a.into()])).0] {
            assert_ne!(hdc, first);
            assert!(c.free_dc(hdc.into()));
            assert!(c.find_dc(hdc.into()).is_none());
        }
        c.remove_window(a);
        assert!(c.object_of(first).is_none());
        assert_eq!(get(b), second);
        c.remove_window(b);
        c.remove_window(common);
        assert!(c.dcs().is_empty());
        Ok(())
    }

    #[test]
    fn competing_first_lookups_and_window_reuse() -> Result<(), &'static str> {
        let c = setup()?;
        let a = window(&c, true)?;
        // 两边都看到了空位，强制都走首次分配。只留胜出的，晚到的清自己那一份。
        let h = std::thread::scope(|scope| {
            let other = scope.spawn(|| c.first_dc(a));
            let mine = c.first_dc(a);
            assert_eq!(other.join().ok(), Some(mine));
            mine
        })
        .ok_or("第一次取")?;
        assert_eq!(c.dcs().len(), 1);
        c.remove_window(a);
        let b = window(&c, true)?;
        assert_ne!(a, b);
        assert_eq!(c.first_dc(a), None);
        assert!(c.dcs().is_empty());
        let fresh = c.client_dc(b, None, None).ok_or("再取")?;
        assert_ne!(fresh, h);
        c.retire_dc(h);
        assert_eq!(c.dc_window(fresh.into()), Some(Some(b)));
        c.remove_window(b);
        Ok(())
    }

    #[test]
    fn update_region_is_temporary_even_on_reentry() -> Result<(), &'static str> {
        let c = setup()?;
        let w = window(&c, true)?;
        let h = c.client_dc(w, None, None).ok_or("取 DC")?;
        let dc = || c.find_dc(h.into()).ok_or("查 DC");
        let rect = |left, right| Rect { left, top: 0, right, bottom: 20 };
        let app = Region::rect(rect(3, 27));
        c.set_clipping(&dc()?, Some(app.clone()), None);
        let parts =
            Region::rect(rect(0, 10)).combine(&Region::rect(rect(20, 30)), base_nt::region::RGN_OR).ok_or("并区")?;
        let visible = || -> Result<_, &'static str> {
            let r = c.effective_region(&dc()?);
            Ok([1, 5, 15, 25, 29].map(|x| r.contains(x, 5)))
        };
        assert_eq!(c.client_dc(w, Some(parts.bounds()), Some(&parts)), Some(h));
        assert_eq!(visible()?, [false, true, false, true, false]);
        assert_eq!(c.client_dc(w, Some(rect(10, 20)), None), Some(h));
        assert!(c.free_dc(h.into()));
        assert_eq!(visible()?, [false, false, true, false, false]);
        c.finish_drawing(h.into());
        assert!(dc()?.painting);
        assert_eq!(visible()?, [false, true, false, true, false]);
        c.finish_drawing(h.into());
        assert!(!dc()?.painting);
        assert_eq!(c.effective_region(&dc()?), app);
        c.remove_window(w);
        assert!(c.paint.clips.lock().unwrap_or_else(PoisonError::into_inner).is_empty());
        Ok(())
    }
}
