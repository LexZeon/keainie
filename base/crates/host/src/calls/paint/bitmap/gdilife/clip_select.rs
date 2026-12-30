// SPDX-License-Identifier: LGPL-2.1-or-later
//! ADR 0289、Window/clip_ext_*、path_clip_*。分开查存下的裁剪、能画的部分和实际落下的点。

use super::*;
use crate::calls::abroad::for_another;
use base_nt::region::{Region, RGN_AND, RGN_COPY, RGN_DIFF, RGN_OR, RGN_XOR};

fn path(c: &Test, h: u64, rect: [u64; 4]) {
    let [l, t, r, b] = rect;
    assert_eq!(c.begin_path(&Arguments::over(&[h])), Status(1));
    assert_eq!(c.rectangle(&Arguments::over(&[h, l, t, r, b])), Status(1));
    assert_eq!(c.end_path(&Arguments::over(&[h])), Status(1));
}

// Window/clip_ext_fresh_and：图只有八行，裁剪仍能到第十二行。路径里的 Rectangle 右下各少一点。
#[test]
fn five_modes() -> Result<(), &'static str> {
    let c = setup();
    let white = [0xffffff; 16 * 8];
    let (h, target, area) = image(&c, 16, 8, &white)?;
    let r = c.create_rect_rgn(&Arguments::over(&[4, 4, 12, 12])).0;
    assert_ne!(r, 0);
    for fresh in [true, false] {
        for from_path in [false, true] {
            for mode in RGN_AND..=RGN_COPY {
                assert_eq!(c.ext_select_clip_rgn(&Arguments::over(&[h, 0, RGN_COPY.into()])), Status(2));
                if !fresh {
                    assert_eq!(c.intersect_clip_rect(&Arguments::over(&[h, 0, 0, 8, 8])), Status(3));
                }
                let kind = if mode == RGN_XOR || mode == RGN_DIFF || (mode == RGN_OR && !fresh) { 3 } else { 2 };
                if from_path {
                    path(&c, h, [4, 4, 13, 13]);
                    assert_eq!(c.select_clip_path(&Arguments::over(&[h, mode.into()])), Status(1));
                    assert_eq!(c.get_path(&Arguments::over(&[h, 0, 0, 0])), Status(u32::MAX));
                } else {
                    assert_eq!(c.ext_select_clip_rgn(&Arguments::over(&[h, r.into(), mode.into()])), Status(kind));
                }
                let dc = c.find_dc(h).ok_or("查 DC")?;
                let clip = c.clipping(&dc).clip.ok_or("缺裁剪")?;
                assert_eq!(c.effective_region(&dc).kind() as u32, kind);
                assert!(c.edit(target, area, |s, _| s.pixels.copy_from_slice(&white)));
                assert_eq!(c.pat_blt(&Arguments::over(&[h, 0, 0, 16, 8, 0x42])), Status(1));
                let pixels = c.read_pixels(target, area);
                assert_eq!(pixels.len(), white.len());
                for y in 0..13 {
                    for x in 0..16 {
                        let a = y < 8 && (fresh || x < 8);
                        let b = (4..12).contains(&x) && (4..12).contains(&y);
                        let ink = match mode {
                            RGN_AND => (fresh || a) && b,
                            RGN_OR => a || b,
                            RGN_XOR => a ^ b,
                            RGN_DIFF => a && !b,
                            _ => b,
                        };
                        assert_eq!(clip.contains(x, y), ink, "{fresh} {from_path} {mode} ({x},{y})");
                        if y < 8 {
                            assert_eq!(pixels[(y * 16 + x) as usize], if ink { 0 } else { 0xffffff });
                        }
                    }
                }
            }
        }
    }
    Ok(())
}

// Window/clip_ext_null_and、clip_ext_bad_mode、path_left_bad_mode、path_left_empty。
#[test]
fn rejected_selections() -> Result<(), &'static str> {
    let c = setup();
    let (h, _, _) = image(&c, 16, 8, &[0; 128])?;
    let dc = c.find_dc(h).ok_or("查 DC")?;
    let r = c.create_rect_rgn(&Arguments::over(&[1, 1, 2, 2])).0;
    assert_eq!(c.intersect_clip_rect(&Arguments::over(&[h, 0, 0, 8, 8])), Status(3));
    let before = c.clipping(&dc).clip;
    let select = |r, mode| for_another(1, || c.ext_select_clip_rgn(&Arguments::over(&[h, r, mode])));
    assert_eq!(select(0, 1), (Status(0), None));
    assert_eq!(c.clipping(&dc).clip, before);
    assert_eq!(select(r.into(), 0), (Status(0), Some(87)));
    assert_eq!(c.clipping(&dc).clip, before);
    path(&c, h, [20, 5, 50, 30]);
    assert_eq!(c.select_clip_path(&Arguments::over(&[h, 9])), Status(0));
    assert_eq!(c.get_path(&Arguments::over(&[h, 0, 0, 0])), Status(4));
    assert_eq!(c.clipping(&dc).clip, before);
    assert_eq!(c.begin_path(&Arguments::over(&[h])), Status(1));
    assert_eq!(c.end_path(&Arguments::over(&[h])), Status(1));
    assert_eq!(c.select_clip_path(&Arguments::over(&[h, 5])), Status(0));
    assert_eq!(c.get_path(&Arguments::over(&[h, 0, 0, 0])), Status(u32::MAX));
    assert_eq!(c.clipping(&dc).clip, before);
    assert_eq!(select(0, 5), (Status(2), None));
    assert!(c.clipping(&dc).clip.is_none());
    Ok(())
}

// Window/clip_meta_more、clip_restore_last、clip_exclude_all、clip_intersect_to_empty。
#[test]
fn rectangles_keep_meta_and_saved_clip() -> Result<(), &'static str> {
    let c = setup();
    let (h, _, _) = image(&c, 16, 8, &[0; 128])?;
    let dc = c.find_dc(h).ok_or("查 DC")?;
    assert_eq!(c.intersect_clip_rect(&Arguments::over(&[h, 9, 6, 0, 0])), Status(3));
    assert_eq!(c.exclude_clip_rect(&Arguments::over(&[h, 3, 2, 6, 4])), Status(3));
    let ring = c.clipping(&dc).clip.ok_or("缺框")?;
    assert_eq!(c.set_meta_rgn(&Arguments::over(&[h])), Status(3));
    assert!(c.clipping(&dc).clip.is_none());
    assert_eq!(c.intersect_clip_rect(&Arguments::over(&[h, 0, 0, 3, 8])), Status(3));
    assert_eq!(c.effective_region(&dc), Region::rect(Rect { left: 0, top: 0, right: 3, bottom: 6 }));
    assert_eq!(c.save_dc(&Arguments::over(&[h])), Status(1));
    assert_eq!(c.exclude_clip_rect(&Arguments::over(&[h, 0, 0, 3, 8])), Status(1));
    assert_eq!(c.intersect_clip_rect(&Arguments::over(&[h, 0, 0, 3, 8])), Status(3));
    assert!(c.effective_region(&dc).is_empty());
    assert_eq!(c.restore_dc(&Arguments::over(&[h, 1])), Status(1));
    assert_eq!(c.clipping(&dc).clip, Some(Region::rect(Rect { left: 0, top: 0, right: 3, bottom: 8 })));
    assert_eq!(c.ext_select_clip_rgn(&Arguments::over(&[h, 0, 5])), Status(3));
    assert_eq!(c.effective_region(&dc), ring);
    Ok(())
}

// Window/clip_meta、clip_meta_more、clip_exclude：元区域和后来选的裁剪各有一个洞，落笔时两个都要留白。
#[test]
fn both_clips_keep_their_holes() -> Result<(), &'static str> {
    let c = setup();
    let (h, target, area) = image(&c, 16, 8, &[0xffffff; 128])?;
    assert_eq!(c.intersect_clip_rect(&Arguments::over(&[h, 0, 0, 9, 6])), Status(3));
    assert_eq!(c.exclude_clip_rect(&Arguments::over(&[h, 3, 2, 6, 4])), Status(3));
    assert_eq!(c.set_meta_rgn(&Arguments::over(&[h])), Status(3));
    assert_eq!(c.intersect_clip_rect(&Arguments::over(&[h, 1, 0, 16, 8])), Status(3));
    assert_eq!(c.exclude_clip_rect(&Arguments::over(&[h, 5, 3, 8, 5])), Status(3));
    assert_eq!(c.pat_blt(&Arguments::over(&[h, 0, 0, 16, 8, 0x42])), Status(1));
    let pixels = c.read_pixels(target, area);
    assert_eq!(pixels.len(), 128);
    for (i, pixel) in pixels.into_iter().enumerate() {
        let (x, y) = (i % 16, i / 16);
        let meta = x < 9 && y < 6 && !((3..6).contains(&x) && (2..4).contains(&y));
        let clip = x >= 1 && !((5..8).contains(&x) && (3..5).contains(&y));
        assert_eq!(pixel, if meta && clip { 0 } else { 0xffffff }, "({x},{y})");
    }
    Ok(())
}

// 文档「DeleteDC」「SelectClipRgn」：在取完区域、换掉裁剪之前回收 DC，旧图的空裁剪不能抹掉新图的一笔。
#[test]
fn retired_clip() -> Result<(), &'static str> {
    let c = setup();
    let old = dc(&c);
    assert!(c.free_dc(old.handle.into()));
    let (h, target, area) = image(&c, 4, 1, &[0xffffff; 4])?;
    assert_eq!(old.handle & 0xffff, h as u32 & 0xffff);
    assert_ne!(old.handle, h as u32);
    assert_eq!(c.intersect_clip_rect(&Arguments::over(&[h, 1, 0, 4, 1])), Status(3));
    c.set_clipping(&old, Some(Region::empty()), None);
    assert_eq!(c.pat_blt(&Arguments::over(&[h, 0, 0, 4, 1, 0x42])), Status(1));
    assert_eq!(c.read_pixels(target, area), [0xffffff, 0, 0, 0]);
    Ok(())
}

// Window/lk_exclude：客户区和屏幕原点不同，扣掉更新区后问里外各一点。
#[test]
fn exclude_update() -> Result<(), &'static str> {
    use base_nt::window::{Window, WS_POPUP, WS_VISIBLE};
    let c = setup();
    let client = Rect { left: 8, top: 31, right: 332, bottom: 252 };
    let style = WS_POPUP | WS_VISIBLE;
    let w = c.windows.add(Window { style, window: client, client, ..Window::default() }).ok_or("建窗")?;
    let h = u64::from(c.new_dc(w, false, None, false).ok_or("建 DC")?);
    let exclude = || c.exclude_update_rgn(&Arguments::over(&[h, w.into()]));
    assert_eq!(exclude(), Status(2));
    c.windows
        .with(w.into(), |window| {
            window.update.invalidate(Rect { left: 200, top: 100, right: 260, bottom: 160 }, false);
        })
        .ok_or("记更新区")?;
    assert_eq!(exclude(), Status(3));
    assert_eq!(c.pt_visible(&Arguments::over(&[h, 230, 130])), Status(0));
    assert_eq!(c.pt_visible(&Arguments::over(&[h, 190, 130])), Status(1));
    Ok(())
}
