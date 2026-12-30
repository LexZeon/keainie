// SPDX-License-Identifier: LGPL-2.1-or-later
//! 文档「ExtCreateRegion」「XFORM」「GetRegionData」。直接给系统调用传 RGNDATA，再读回或选进内存 DC。

use super::*;

fn data(rects: &[[i32; 4]]) -> Vec<i32> {
    let n = rects.len() as i32;
    let mut words = vec![32, 1, n, 16 * n];
    words.extend(
        rects
            .iter()
            .copied()
            .reduce(|[l, t, r, b], [x, y, u, v]| [l.min(x), t.min(y), r.max(u), b.max(v)])
            .unwrap_or_default(),
    );
    words.extend(rects.iter().flatten());
    words
}

fn create(c: &Test, words: &[i32], map: Option<&[f32; 6]>) -> u64 {
    let at = map.map_or(0, |x| x.as_ptr() as u64);
    c.ext_create_region(&Arguments::over(&[at, size_of_val(words) as u64, words.as_ptr() as u64])).0.into()
}

// Window/rgn_ext_create：交错、重叠、外框不准的三块读回五块。恒等变换不改任何点。
#[test]
fn identity() {
    let c = setup();
    let mut input = data(&[[8, 0, 9, 1], [0, 0, 4, 4], [2, 2, 6, 6]]);
    input[3..8].copy_from_slice(&[0, 0, 0, 1, 1]);
    let before = input.clone();
    for map in [None, Some(&[1., 0., 0., 1., 0., 0.])] {
        let h = create(&c, &input, map);
        assert_ne!(h, 0);
        let mut out = [0i32; 28];
        assert_eq!(c.get_region_data(&Arguments::over(&[h, 112, out.as_mut_ptr() as u64])), Status(112));
        assert_eq!(out, [32, 1, 5, 80, 0, 0, 9, 6, 0, 0, 4, 1, 8, 0, 9, 1, 0, 1, 4, 2, 0, 2, 6, 4, 2, 4, 6, 6]);
        assert_eq!(input, before);
    }
}

// 文档「SelectClipRgn」「PatBlt」。从目标像素中心反推落在哪一格，孔洞和框外仍为白色。
#[test]
fn clip_ring() -> Result<(), &'static str> {
    let c = setup();
    let input = data(&[[0, 0, 8, 2], [0, 2, 2, 4], [6, 2, 8, 4], [0, 4, 8, 6]]);
    let white = [0xffffff; 24 * 24];
    let (dst, target, area) = image(&c, 24, 24, &white)?;
    for swap in [false, true] {
        for a in [-3, -2, -1, 1, 2, 3] {
            for b in [-3, -2, -1, 1, 2, 3] {
                let (sx, sy) = (a as f32 / 2., b as f32 / 2.);
                let map = if swap { [0., sx, sy, 0., 12., 12.] } else { [sx, 0., 0., sy, 12., 12.] };
                let h = create(&c, &input, Some(&map));
                assert_ne!(h, 0, "{map:?}");
                assert_eq!(c.ext_select_clip_rgn(&Arguments::over(&[dst, h, 5])), Status(3));
                assert_eq!(c.gdi_delete_object(&Arguments::over(&[h])), Status(1));
                assert!(c.edit(target, area, |s, _| s.pixels.copy_from_slice(&white)));
                assert_eq!(c.pat_blt(&Arguments::over(&[dst, 0, 0, 24, 24, 0x42])), Status(1));
                let pixels = c.read_pixels(target, area);
                assert_eq!(pixels.len(), white.len());
                for (i, pixel) in pixels.into_iter().enumerate() {
                    let (x, y) = (i as i32 % 24, i as i32 / 24);
                    let (u, v) = if swap { (y, x) } else { (x, y) };
                    let col = (2 * u - 23) as f32 / a as f32;
                    let row = (2 * v - 23) as f32 / b as f32;
                    let inside = (0.0..8.).contains(&col) && (0.0..6.).contains(&row);
                    let hole = (2.0..6.).contains(&col) && (2.0..4.).contains(&row);
                    assert_eq!(pixel, if inside && !hole { 0 } else { 0xffffff }, "{map:?} {x},{y}");
                }
            }
        }
    }
    Ok(())
}

// Window/rgn_ext_bad_*：不够放第二块。小数边、奇异和斜切留给真机，不能只建第一块。
#[test]
fn all_or_none() {
    let c = setup();
    let input = data(&[[0, 0, 2, 2], [4, 0, 7, 2]]);
    let map = [1., 0., 0., 1., -2., -3.];
    assert_eq!(create(&c, &input[..15], Some(&map)), 0);
    for bad in [
        [0.5, 0., 0., 1., 0., 0.],
        [1., 1., 0., 1., 0., 0.],
        [0., 0., 0., 1., 0., 0.],
        [1., 0., 0., 1., f32::NAN, 0.],
        [f32::MAX, 0., 0., 1., 0., 0.],
    ] {
        assert_eq!(create(&c, &input, Some(&bad)), 0);
    }
    let h = create(&c, &input, Some(&map));
    assert_ne!(h, 0);
    let mut out = [0i32; 16];
    assert_eq!(c.get_region_data(&Arguments::over(&[h, 64, out.as_mut_ptr() as u64])), Status(64));
    assert_eq!(out, [32, 1, 2, 32, -2, -3, 5, -1, -2, -3, 0, -1, 2, -3, 5, -1]);
}

// Window/rgn_touching：相接的横线接起来。第三批最后一块也要查到，不能在前两批成功后漏掉。
#[test]
fn batches() {
    let c = setup();
    let strips: Vec<_> = (0..513).map(|x| [2 * x, 0, 2 * x + 2, 2]).collect();
    let mut input = data(&strips);
    for map in [None, Some(&[-0.5, 0., 0., 1., 513., 0.])] {
        let h = create(&c, &input, map);
        assert_ne!(h, 0);
        let mut out = [0i32; 12];
        assert_eq!(c.get_region_data(&Arguments::over(&[h, 48, out.as_mut_ptr() as u64])), Status(48));
        let width = if map.is_some() { 513 } else { 1026 };
        assert_eq!(out, [32, 1, 1, 16, 0, 0, width, 2, 0, 0, width, 2]);
    }
    input[8 + 512 * 4 + 2] -= 1;
    assert_eq!(create(&c, &input, Some(&[0.5, 0., 0., 1., 0., 0.])), 0);
}

// 只接整数结果。平移抵掉半格时有精确答案，微小的尾数相加丢掉时仍留给真机。
// Window/rgn_rect_limit 的两端只用作本地保护界限。
#[test]
fn exact_edges() {
    let c = setup();
    let input = data(&[[1, 1, 7, 5]]);
    let h = create(&c, &input, Some(&[0.5, 0., 0., 0.5, -0.5, 0.5]));
    assert_ne!(h, 0);
    let mut out = [0i32; 12];
    assert_eq!(c.get_region_data(&Arguments::over(&[h, 48, out.as_mut_ptr() as u64])), Status(48));
    assert_eq!(out, [32, 1, 1, 16, 0, 1, 3, 3, 0, 1, 3, 3]);
    assert_eq!(create(&c, &input, Some(&[1., 0., 0., 1., f32::MIN_POSITIVE, 0.])), 0);
    let wide = data(&[[-0x800_0000, 0, 0x7ff_ffff, 1]]);
    for dx in [-1., 0., 1.] {
        assert_eq!(create(&c, &wide, Some(&[1., 0., 0., 1., dx, 0.])) != 0, dx == 0.);
    }
}

// Window/rgn_draw_fill、rgn_draw_invert、clip_exclude：先取原画布和裁剪，缩窗后只去掉看不见的点。
fn shrink(
    size: (i32, i32),
    hole: Option<[u64; 4]>,
    brush: Brush,
    rop: u8,
    want: [u32; 18],
) -> Result<(), &'static str> {
    check_canvas(size.0, size.1, hole, want, |c, dc, target, bounds, block| {
        let mask = hole.map(|[l, t, r, b]| {
            let hole = Rect { left: l as i32, top: t as i32, right: r as i32, bottom: b as i32 };
            Region::rect(bounds).without(&[hole])
        });
        let place = Place { target, to: (0, 0), bounds, mask };
        c.paint_rects_at(dc, place, &[block], &brush, rop);
    })
}

#[test]
fn shrink_fill() -> Result<(), &'static str> {
    shrink((5, 5), None, Brush::Color(0x123456), 0xf0, [0x123456; 18])
}

#[test]
fn shrink_invert() -> Result<(), &'static str> {
    shrink((8, 3), Some([3, 1, 5, 4]), Brush::Color(0), 0x55, [u32::MAX; 18])
}

// Window/dibdraw_tile_0_region：裁成几块，左上角仍按各块的设备坐标取图案。
#[test]
fn shrink_pattern() -> Result<(), &'static str> {
    let tile = Tile { width: 3, height: 2, pixels: vec![1, 2, 3, 4, 5, 6], holes: false };
    let brush = Brush::Tiled(std::sync::Arc::new(tile), 0, 0);
    let want = [5, 6, 4, 5, 6, 4, 2, 3, 1, 2, 3, 1, 5, 6, 4, 5, 6, 4];
    shrink((6, 3), Some([2, 2, 4, 3]), brush, 0xf0, want)
}

// XG/clipping_fill：两张表只在进程内传画面。测试替身没实现读图，用白底模拟在主人涂黑前读到的旧图。
fn remote(draw: impl FnOnce(&Test, u32, Rect) -> Result<(), &'static str>) -> Result<Vec<u32>, &'static str> {
    use base_nt::window::{Window, WS_POPUP, WS_VISIBLE};
    let [owner, painter] = crate::calls::family::tests::tables();
    for c in [&owner, &painter] {
        c.set_screen(base_nt::metrics::Screen::FALLBACK);
        c.place_gdi().map_err(|_| "画布")?;
    }
    let area = Rect { left: 0, top: 0, right: 12, bottom: 8 };
    let style = WS_VISIBLE | WS_POPUP;
    let hwnd = owner.windows.add(Window { style, window: area, client: area, ..Window::default() }).ok_or("建窗")?;
    let target = Target::Canvas(hwnd);
    assert!(owner.edit(target, area, |s, _| s.pixels.fill(0)));
    draw(&painter, hwnd, area)?;
    let pixels = owner.read_pixels(target, area);
    assert_eq!(pixels.len(), 96);
    Ok(pixels)
}

// Window/rgn_draw_fill、clip_exclude：原图的孔、裁剪排掉的点都必须留黑。
#[test]
fn remote_ring() -> Result<(), &'static str> {
    let pixels = remote(|painter, hwnd, _| {
        let handle = painter.new_dc(hwnd, false, None, true).ok_or("建 DC")?;
        assert_eq!(painter.exclude_clip_rect(&Arguments::over(&[handle.into(), 5, 0, 7, 8])), Status(3));
        let dc = painter.find_dc(handle.into()).ok_or("查 DC")?;
        let input = data(&[[0, 0, 8, 2], [0, 2, 2, 4], [6, 2, 8, 4], [0, 4, 8, 6]]);
        let h = create(painter, &input, Some(&[-1., 0., 0., 1., 10., 1.]));
        let ring = painter.region_of(h as u32).ok_or("建框")?;
        painter.paint_region(&dc, &ring, &Brush::Color(0x123456), 0xf0);
        Ok(())
    })?;
    for (i, p) in pixels.into_iter().enumerate() {
        let (x, y) = (i % 12, i / 12);
        let inside = (2..10).contains(&x) && (1..7).contains(&y);
        let hole = (4..8).contains(&x) && (3..5).contains(&y);
        let draw = inside && !hole && !(5..7).contains(&x);
        assert_eq!(p, if draw { 0x123456 } else { 0 }, "{x},{y}");
    }
    Ok(())
}

// Window/clip_exclude、clip_exclude_all：其他画法的裁剪可以比脏矩形大，也能只露出两头或者完全错开。
#[test]
fn remote_partial() -> Result<(), &'static str> {
    for (l, r) in [(0, 12), (4, 8), (1, 11), (0, 2)] {
        let pixels = remote(|painter, hwnd, area| {
            let mask = Region::rect(area).without(&[Rect { left: l, right: r, ..area }]);
            let block = Rect { left: 2, top: 1, right: 10, bottom: 7 };
            painter.edit_in(Some(&mask), Target::Afar(1, hwnd), area, |s, _| s.fill(block, Fill::Color(0x123456)));
            Ok(())
        })?;
        for (i, p) in pixels.into_iter().enumerate() {
            let (x, y) = (i as i32 % 12, i as i32 / 12);
            let draw = (2..10).contains(&x) && (1..7).contains(&y) && !(l..r).contains(&x);
            assert_eq!(p, if draw { 0x563412 } else { 0 }, "{l}..{r} {x},{y}");
        }
    }
    Ok(())
}
