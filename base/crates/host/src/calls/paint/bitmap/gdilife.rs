// SPDX-License-Identifier: LGPL-2.1-or-later
//! Window/memdc_select、memdc_delete、dibsec_delete。把别的线程插进来的时刻固定下来，不靠延时碰运气。

use super::*;
use crate::calls::objects::tests::{Alone, TestHost};

mod clip_select;
mod ddb;
mod dib_rows;
mod ext_region;
mod skew;
mod stretch_clip;

type Test = Calls<TestHost, Alone>;

fn setup() -> Test {
    let c = Test::new(Alone, crate::pages::MacPages::without_low());
    c.set_screen(base_nt::metrics::Screen::FALLBACK);
    c.set_wine_checked(true);
    assert!(c.place_gdi().is_ok());
    c
}

fn dc(c: &Test) -> Dc {
    let handle = c.create_compatible_dc(&Arguments::over(&[0])).0;
    c.find_dc(handle.into()).unwrap()
}

fn image(c: &Test, w: i32, h: i32, pixels: &[u32]) -> Result<(u64, Target, Rect), &'static str> {
    let dc = dc(c);
    let b = c.new_dib(w, -h, 32, [0; 3]).ok_or("建图")?;
    assert_eq!(c.select_bitmap_into(&dc, b), dc.bitmap);
    let (target, area) = c.bitmap_target(b).ok_or("取图")?;
    assert!(c.edit(target, area, |s, _| s.pixels.copy_from_slice(pixels)));
    Ok((dc.handle.into(), target, area))
}

// Window/memdc_dib、memdc_dib_up：同一份缓冲再读要看见程序新写的点，实心填色只动各块内的点。
#[test]
fn reused_rows_follow_the_dib() -> Result<(), &'static str> {
    let c = setup();
    let mut pixels = vec![u32::MAX; 16];
    for height in [2, -2] {
        let h = c.new_dib(4, height, 32, [0; 3]).ok_or("建图")?;
        let (target @ Target::Dib(dib), r) = c.bitmap_target(h).ok_or("查图")? else { return Err("取图") };
        assert!(c.read_pixels_into(target, r, &mut pixels));
        assert_eq!(pixels, [0; 8]);
        assert!(c.memory.write(dib.bits, &0xaabb_ccddu32.to_le_bytes()));
        let pieces = [Rect { left: 1, top: 0, right: 4, bottom: 1 }, Rect { left: 2, top: 1, right: 3, bottom: 2 }];
        c.fill_dib32(&dib, &pieces, 0xff12_3456);
        assert!(c.read_pixels_into(target, r, &mut pixels));
        let mut want = [0, 0x12_3456, 0x12_3456, 0x12_3456, 0, 0, 0x12_3456, 0];
        want[if height > 0 { 4 } else { 0 }] = 0xaabb_ccdd;
        assert_eq!(pixels, want);
        assert!(c.delete_bitmap(h));
    }
    Ok(())
}

// 删掉 DIB 后原来的页可以另作他用。旧的读写都不能碰新主人的字节。
#[test]
fn stale_pixels() {
    for depth in [32, 8] {
        let c = setup();
        let h = c.new_dib(4, -1, depth, [0; 3]).unwrap();
        let (target, r) = c.bitmap_target(h).unwrap();
        let dib = match target {
            Target::Dib(d) => Some(d),
            _ => None,
        }
        .unwrap();
        assert!(c.delete_bitmap(h));
        let page = c.space.allocate(dib.bits, 0, PAGE, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE).unwrap();
        assert_eq!(page.start, dib.bits);
        assert!(c.memory.write(page.start, &[0x55; 16]));
        let mut out = Vec::new();
        let read = c.read_pixels_into(target, r, &mut out);
        let edited = c.edit(target, r, |s, _| s.pixels.fill(0));
        let mut after = [0; 16];
        assert!(c.memory.read(page.start, &mut after));
        assert_eq!(after, [0x55; 16]);
        assert!(!read && !edited);
    }
}

// Window/dibsec_delete：先取到图的读者在场时让删除排队，随后来的画笔拿不到旧地址。
// 只等有上限的几轮，测试不依赖系统读写锁偏向哪一边。
#[test]
fn review_delete_under_load() -> Result<(), &'static str> {
    let c = setup();
    let h = c.new_dib(32, -32, 8, [0; 3]).ok_or("建图")?;
    let (Target::Dib(dib), _) = c.bitmap_target(h).ok_or("查图")? else { return Err("取图") };
    let first = c.paint.dib_lives.access(&dib).ok_or("借图")?;
    let start = std::time::Instant::now();
    std::thread::scope(|scope| {
        let deleting = scope.spawn(|| c.delete_bitmap(h));
        while c.object_of(h).is_some() && start.elapsed() < std::time::Duration::from_secs(2) {
            std::thread::yield_now();
        }
        let removed = c.object_of(h).is_none();
        let waiting = !deleting.is_finished();
        let readers: Vec<_> =
            (0..4).map(|_| scope.spawn(|| (0..10000).all(|_| c.bitmap_target(h).is_none()))).collect();
        drop(first);
        assert!(removed && waiting);
        assert_eq!(deleting.join().ok(), Some(true));
        eprintln!("删图等候（含起线程） {:?}", start.elapsed());
        for reader in readers {
            assert_eq!(reader.join().ok(), Some(true));
        }
    });
    assert!(c.paint.dib_lives.access(&dib).is_none());
    Ok(())
}

// dcmem/format_21：把调用方的四个点借给内存 DC，直到 forget_lent。
fn lend_row(c: &Test, device: &Dc, pixels: &mut [u32; 4]) -> (u64, u32) {
    let mut args = [pixels.as_mut_ptr() as u64, 21 | (4 << 32), 1 | (16 << 32), device.handle.into(), 0, 0, 0];
    assert_eq!(c.create_dc_from_memory(&Arguments::over(&[args.as_mut_ptr() as u64])), Status::SUCCESS);
    (args[5], args[6] as u32)
}

// dcmem/delete_bitmap、Window/memdc_select：两条线程都查到借来的图，后收尾的那条
// 不能抹掉同一格上新位图的选入记录。
#[test]
fn review_retired_lent() -> Result<(), &'static str> {
    let c = setup();
    let first = dc(&c);
    let other = dc(&c);
    let mut pixels = [0u32; 4];
    let (old, bitmap) = lend_row(&c, &first, &mut pixels);
    c.forget_lent(Some(old), Some(bitmap));
    let fresh = c.new_bitmap(4, 4, 32).ok_or("新图")?;
    assert_eq!(fresh & 0xffff, bitmap & 0xffff);
    assert_ne!(fresh, bitmap);
    assert_eq!(c.select_bitmap_into(&first, fresh), first.bitmap);
    c.forget_lent(Some(old), Some(bitmap));
    assert_eq!(c.select_bitmap_into(&other, fresh), 0);
    Ok(())
}

// 两次换图都在第一张还选着时查到了 DC。最后只能有一张占着它。
#[test]
fn overlapping_selections() {
    let c = setup();
    let first = dc(&c);
    let other = dc(&c);
    let a = c.new_bitmap(4, 4, 32).unwrap();
    let b = c.new_bitmap(8, 8, 32).unwrap();
    assert_eq!(c.select_bitmap_into(&first, a), first.bitmap);
    assert_ne!(c.select_bitmap_into(&first, b), 0);
    assert!(c.free_dc(first.handle.into()));
    for h in [a, b] {
        assert_ne!(c.select_bitmap_into(&other, h), 0);
        assert!(c.delete_bitmap(h));
        assert!(c.object_of(h).is_some());
    }
}

// DeleteDC 回收了属性块和句柄格，旧的一笔不能改变新 DC 的位图、文字位置。
#[test]
fn retired_dc() {
    let c = setup();
    let old = dc(&c);
    let h = c.new_bitmap(4, 4, 32).unwrap();
    assert!(c.free_dc(old.handle.into()));
    let new = dc(&c);
    assert_eq!(old.handle & 0xffff, new.handle & 0xffff);
    assert_eq!(old.attr, new.attr);
    c.set_position(&old, (23, 41));
    c.select_bitmap_into(&old, h);
    let now = c.find_dc(new.handle.into()).unwrap();
    assert_eq!((now.bitmap, c.position(&now)), (new.bitmap, (0, 0)));
}

// 文档「DeleteDC」「LineTo」：迟到的虚线节拍也不能写回新 DC。
#[test]
fn review_retired_dash() -> Result<(), &'static str> {
    let c = setup();
    let old = dc(&c);
    assert!(c.free_dc(old.handle.into()));
    let new = dc(&c);
    assert_eq!(old.handle & 0xffff, new.handle & 0xffff);
    c.set_dash(&old, 17);
    assert_eq!(c.find_dc(new.handle.into()).ok_or("新 DC")?.dash, new.dash);
    Ok(())
}

// 文档「DeleteDC」「BeginPath」：旧 DC 迟来的 AbortPath 不能清掉同格新 DC 的路径。
#[test]
fn review_retired_path() -> Result<(), &'static str> {
    use super::path::Tracing;
    let c = setup();
    let old = dc(&c);
    assert!(c.free_dc(old.handle.into()));
    let new = dc(&c);
    assert_eq!(old.handle & 0xffff, new.handle & 0xffff);
    c.set_path(&new, Tracing::Open, Some(Default::default()));
    c.set_path(&old, Tracing::None, None);
    let now = c.find_dc(new.handle.into()).ok_or("新 DC")?;
    assert_eq!(now.tracing, Tracing::Open);
    assert!(c.path_of(&now).is_some());
    Ok(())
}

// 单独跑，字体只用仓库的 KQone。每轮核对方块和字都画上去了。
#[test]
#[ignore = "单独量一万次 PatBlt 和一万次 ExtTextOutW"]
fn measure() {
    use std::time::Instant;
    crate::fonts::only_test_font();
    let c = setup();
    let dc = dc(&c);
    let h = c.new_dib(64, -64, 32, [0; 3]).unwrap();
    let lf = base_nt::font::LogFont { height: -20, ..Default::default() }.with_face("KQone");
    let font = c.add_object(GdiObject::Font(lf)).unwrap();
    let id = u64::from(dc.handle);
    assert_ne!(c.select_font(&Arguments::over(&[id, font.into()])).0, 0);
    assert_ne!(c.select_bitmap_into(&dc, h), 0);
    let units = [65u16, 66];
    let text = [id, 8, 8, 0, 0, units.as_ptr() as u64, 2, 0, 0];
    let square = [id, 0, 0, 4, 4, 0x00ff_0062];
    let (target, r) = c.bitmap_target(h).unwrap();
    for n in [1, 10000, 10000, 10000, 10000, 10000] {
        let start = Instant::now();
        for _ in 0..n {
            assert_eq!(c.pat_blt(&Arguments::over(&square)).0, 1);
        }
        let rect = start.elapsed();
        let start = Instant::now();
        for _ in 0..n {
            assert_eq!(c.ext_text_out(&Arguments::over(&text)).0, 1);
        }
        let elapsed = start.elapsed();
        let pixels = c.read_pixels(target, r);
        assert_eq!(pixels[0] & 0xffffff, 0xffffff);
        let sample = pixels.chunks(64).skip(8).take(20).flat_map(|row| &row[8..16]);
        let dark = sample.filter(|&&p| p & 0xffffff != 0xffffff).count();
        assert!(dark > 0 && dark < 160);
        println!("{n} 次 方块 {rect:?} 文字 {elapsed:?} 深色点 {dark}");
    }
}

// Window/memdc_delete、memdc_select：删除选着的位图后，DC 放掉了，位图还在，能再选。
#[test]
fn delete_selected() {
    let c = setup();
    let d = dc(&c);
    let other = dc(&c);
    let h = c.new_bitmap(4, 4, 32).unwrap();
    assert_eq!(c.select_bitmap_into(&d, h), d.bitmap);
    assert!(c.delete_bitmap(h));
    assert!(c.object_of(h).is_some());
    assert_eq!(c.select_bitmap_into(&other, h), 0);
    assert!(c.free_dc(d.handle.into()));
    assert_eq!(c.select_bitmap_into(&other, h), other.bitmap);
    assert!(c.free_dc(other.handle.into()));
    assert!(c.delete_bitmap(h));
    assert!(c.object_of(h).is_none());
}

// Window/dibsec_delete、dibpal_fill_bits_*：读完才删。直接颜色、按表换色、按号码画，
// 都得放开像素再画，写回前再认一次。先试锁，免得回归时两个线程互等。
#[test]
fn delete_while_drawing() -> Result<(), &'static str> {
    for (depth, numbers) in [(32, false), (4, false), (8, true)] {
        let c = setup();
        let d = dc(&c);
        let h = c.new_dib(4, -1, depth, [0; 3]).ok_or("建图")?;
        assert_eq!(c.select_bitmap_into(&d, h), d.bitmap);
        let (target @ Target::Dib(dib), r) = c.bitmap_target(h).ok_or("查图")? else { return Err("取图") };
        let target = if numbers { target.by_number() } else { target };
        let mut drawn = false;
        let edited = c.edit(target, r, |s, _| {
            drawn = true;
            assert!(c.paint.dib_lives.slot(h).try_write().is_ok());
            s.pixels.fill(0xffff_ffff);
            std::thread::scope(|t| {
                t.spawn(|| {
                    assert!(c.free_dc(d.handle.into()));
                    assert!(c.delete_bitmap(h));
                    let page = c.space.allocate(dib.bits, 0, PAGE, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE);
                    assert_eq!(page.ok().map(|p| p.start), Some(dib.bits));
                    assert!(c.memory.write(dib.bits, &[0x55; 16]));
                });
            });
        });
        assert!(drawn && !edited);
        let mut after = [0; 16];
        assert!(c.memory.read(dib.bits, &mut after));
        assert_eq!(after, [0x55; 16]);
    }
    Ok(())
}

// Window/dibdraw_race_4、dibpal_other_table_4：中间两点和左右邻点共用字节。
// 颜色相同的两个号码不能合并，按号码画却能从一个换到另一个。
#[test]
fn palette_edit_keeps_numbers_and_neighbors() -> Result<(), &'static str> {
    let c = setup();
    let h = c.new_dib(4, -1, 4, [0; 3]).ok_or("建图")?;
    let (target @ Target::Dib(dib), _) = c.bitmap_target(h).ok_or("查图")? else { return Err("取图") };
    let mut table = vec![0; 16];
    table[1] = 0x123456;
    table[2] = table[1];
    table[3] = 0xffffff;
    c.keep_table(h, table.into());
    let r = Rect { left: 1, top: 0, right: 3, bottom: 1 };
    assert!(c.memory.write(dib.bits, &[0x12, 0x21, 0xab, 0xcd]));
    assert!(c.edit(target, r, |s, at| {
        assert_eq!(at, Rect { left: 0, top: 0, right: 2, bottom: 1 });
        assert_eq!(s.pixels, [0x123456; 2]);
        s.pixels[1] = 0xffffff;
        assert!(c.memory.write(dib.bits, &[0x42, 0x25]));
    }));
    let mut bytes = [0; 4];
    assert!(c.memory.read(dib.bits, &mut bytes));
    assert_eq!(bytes, [0x42, 0x35, 0xab, 0xcd]);
    assert!(c.edit(target.by_number(), r, |s, _| {
        assert_eq!(s.pixels, [2, 3]);
        s.pixels[0] = 1;
    }));
    assert!(c.memory.read(dib.bits, &mut bytes));
    assert_eq!(bytes, [0x41, 0x35, 0xab, 0xcd]);
    assert!(c.delete_bitmap(h));
    Ok(())
}

// Window/dibdraw_bits_8_up、dcmem/bits_21：BitmapBits 的每行对齐到两字节，
// DIB 自己对齐到四字节。短句柄换到程序借来的图后，连大小也不给问。
#[test]
fn bitmap_bits_after_slot_reuse() -> Result<(), &'static str> {
    let c = setup();
    let device = dc(&c);
    let h = c.new_dib(2, 2, 8, [0; 3]).ok_or("建图")?;
    let short = u64::from(h & 0xffff);
    let (Target::Dib(dib), _) = c.bitmap_target(h).ok_or("查图")? else { return Err("取图") };
    assert!(c.memory.write(dib.bits, &[1, 2, 3, 4, 5, 6, 7, 8]));
    let mut out = [0xffu8; 5];
    let get = [short, 5, out.as_mut_ptr() as u64];
    let src = [9u8, 10, 11];
    let set = [short, 3, src.as_ptr() as u64];
    assert_eq!(c.get_bitmap_bits(&Arguments::over(&get)), Status(4));
    assert_eq!(out, [5, 6, 1, 2, 0xff]);
    assert_eq!(c.set_bitmap_bits(&Arguments::over(&set)), Status(3));
    let mut after = [0; 8];
    assert!(c.memory.read(dib.bits, &mut after));
    assert_eq!(after, [11, 2, 3, 4, 9, 10, 7, 8]);
    assert!(c.delete_bitmap(h));

    let mut pixels = [0x5555_5555u32; 4];
    let (hdc, h) = lend_row(&c, &device, &mut pixels);
    assert_eq!(u64::from(h & 0xffff), short);
    assert_eq!(c.get_bitmap_bits(&Arguments::over(&[short, 0, 0])), Status(0));
    assert_eq!(c.get_bitmap_bits(&Arguments::over(&get)), Status(0));
    assert_eq!(out, [5, 6, 1, 2, 0xff]);
    assert_eq!(c.set_bitmap_bits(&Arguments::over(&set)), Status(0));
    assert_eq!(pixels, [0x5555_5555; 4]);
    c.forget_lent(Some(hdc), Some(h));
    Ok(())
}

// dcmem/format_21、Window/memdc_fill、draw_alpha_image、dibdraw_text_*：取到画字目标后
// 归还程序借出的内存。连完整句柄也绕回原值，迟到的字、填色和贴图都不能动新图。
#[test]
fn direct_writes_after_handle_wrap() -> Result<(), &'static str> {
    let c = setup();
    let device = dc(&c);
    let mut pixels = [0x5555_5555u32; 4];
    let (hdc, h) = lend_row(&c, &device, &mut pixels);
    let old = c.find_dc(hdc).ok_or("查 DC")?;
    let (target @ Target::Dib(dib), r) = c.bitmap_target(h).ok_or("查图")? else { return Err("取图") };
    let glyph = || line::Coverage {
        mask: crate::glyphs::Mask { left: 0, top: 0, width: 2, height: 1, alpha: vec![255, 0] },
        at: (1, 0),
        pixel: 0x123456,
    };
    let mut replacement = None;
    c.plot_with_text(&old, r, 0xf0, |_, direct| {
        assert!(direct && c.paint.dib_lives.slot(h).try_write().is_ok());
        c.forget_lent(Some(hdc), Some(h));
        // gdi::Table::add 的代号从 1 到 255，下一次又从 1 起。
        for _ in 1..255 {
            assert!(c.new_bitmap(1, 1, 32).is_some_and(|b| c.delete_bitmap(b)));
        }
        replacement = Some(lend_row(&c, &device, &mut pixels));
        Some(glyph())
    });
    let (new_dc, new_h) = replacement.ok_or("未排字")?;
    assert_eq!(new_h, h);
    let fresh = c.find_dc(new_dc).ok_or("新 DC")?;
    let (new @ Target::Dib(next), _) = c.bitmap_target(h).ok_or("查新图")? else { return Err("取新图") };
    assert_eq!(next.bits, dib.bits);
    assert_ne!(next.generation, dib.generation);
    assert_eq!(pixels, [0x5555_5555; 4]);
    let copy = |to| c.draw_rop(&fresh, to, r, &[0x80ff_8822; 4], false, (&Brush::Color(0), (0, 0)), 0xcc);
    c.fill_dib32(&dib, &[r], 0xffab_cdef);
    copy(target);
    assert_eq!(pixels, [0x5555_5555; 4]);
    let mut out = vec![u32::MAX; 4];
    assert!(!c.read_pixels_into(target, r, &mut out));
    assert_eq!(out, [0; 4]);
    // 同样三笔交给新图，逐笔确认确实能画。
    c.fill_dib32(&next, &[r], 0xffab_cdef);
    assert_eq!(pixels, [0xab_cdef; 4]);
    copy(new);
    assert_eq!(pixels, [0x80ff_8822; 4]);
    c.plot_with_text(&fresh, r, 0xf0, |_, _| Some(glyph()));
    assert_eq!(pixels, [0x80ff_8822, 0x123456, 0x80ff_8822, 0x80ff_8822]);
    c.forget_lent(Some(new_dc), Some(h));
    Ok(())
}

// 文档「AlphaBlend」「Clipping Regions」、Window/be_alpha_stretch、clip_exclude：
// 先取好目标，再缩窗。只能写还在画布里的点，来源行距仍按缩窗前算。
#[test]
fn review_shrink_width_before_blend() -> Result<(), &'static str> {
    check_shrink(5, 5, None)
}

#[test]
fn review_shrink_height_before_blend() -> Result<(), &'static str> {
    check_shrink(8, 3, None)
}

#[test]
fn review_shrink_past_blend() -> Result<(), &'static str> {
    check_shrink(1, 1, None)
}

#[test]
fn review_shrink_across_clip_hole() -> Result<(), &'static str> {
    check_shrink(5, 5, Some([3, 2, 6, 3]))
}

// Window/clip_intersect_simple_after_hole、clip_exclude_all：两块缩成一块或空，仍要避开挖掉的点。
#[test]
fn review_shrink_to_simple_clip() -> Result<(), &'static str> {
    check_shrink(5, 5, Some([3, 0, 6, 5]))
}

#[test]
fn review_shrink_to_empty_clip() -> Result<(), &'static str> {
    check_shrink(5, 3, Some([0, 0, 6, 4]))
}

fn check_shrink(width: i32, height: i32, hole: Option<[u64; 4]>) -> Result<(), &'static str> {
    let source = std::array::from_fn(|i| i as u32 + 1);
    check_canvas(width, height, hole, source, |c, dst, target, _, block| {
        c.put_block(dst, target, block, &source, |s, d| base_nt::blend::over(s, d, 255, false));
    })
}

// Window/stretch_wide、stretch_tall、clip_exclude：先取 8×5 的画布范围，再缩窗。
// want 是按原比例画在 (1,1) 的 6×3，缩窗和挖洞都只能裁掉点。
fn check_canvas(
    width: i32,
    height: i32,
    hole: Option<[u64; 4]>,
    want: [u32; 18],
    draw: impl FnOnce(&Test, &Dc, Target, Rect, Rect),
) -> Result<(), &'static str> {
    use base_nt::window::{Window, WS_POPUP, WS_VISIBLE};
    let c = setup();
    let old = Rect { left: 0, top: 0, right: 8, bottom: 5 };
    let style = WS_POPUP | WS_VISIBLE;
    let hwnd = c.windows.add(Window { style, window: old, client: old, ..Window::default() }).ok_or("建窗")?;
    let handle = c.new_dc(hwnd, false, None, true).ok_or("建 DC")?;
    let dst = c.find_dc(handle.into()).ok_or("查 DC")?;
    let (target, _, bounds) = c.pixels_of(&dst).ok_or("查画布")?;
    assert_eq!(bounds, old);
    let block = Rect { left: 1, top: 1, right: 7, bottom: 4 };
    if let Some([l, t, r, b]) = hole {
        assert_eq!(c.exclude_clip_rect(&Arguments::over(&[handle.into(), l, t, r, b])), Status(3));
    }
    assert_eq!(c.mask_of_dc(&dst, block).is_some(), hole.is_some());
    let now = Rect { right: width, bottom: height, ..old };
    c.windows
        .with(hwnd.into(), |w| {
            w.window = now;
            w.client = now;
        })
        .ok_or("缩窗")?;
    c.edit(target, now, |s, _| s.pixels.fill(0));
    draw(&c, &dst, target, old, block);
    let expected: Vec<_> = (0..height)
        .flat_map(|y| {
            (0..width).map(move |x| {
                let excluded =
                    hole.is_some_and(|[l, t, r, b]| (l..r).contains(&(x as u64)) && (t..b).contains(&(y as u64)));
                if (1..7).contains(&x) && (1..4).contains(&y) && !excluded {
                    want[((y - 1) * 6 + x - 1) as usize]
                } else {
                    0
                }
            })
        })
        .collect();
    assert_eq!(c.read_pixels(target, now), expected);
    Ok(())
}

// Window/be_alpha_stretch、be_transparent_down、clip_exclude：原图画在 (-2,-1) 起的 10×6 上，
// 先裁出 (1,1) 起的 6×3，取来源后再缩窗。两次裁剪都不改中点，重复用同一行时也不能盖住洞。
#[test]
fn blend_scaled_before_shrink() -> Result<(), &'static str> {
    for (w, h) in [(1, 1), (4, 2), (10, 6), (10, 3), (11, 7), (17, 13)] {
        let source: Vec<_> = (1..=w * h).collect();
        let want = std::array::from_fn(|i| {
            let x = (2 * (i % 6 + 3) + 1) * w as usize / 20;
            let y = (2 * (i / 6 + 2) + 1) * h as usize / 12;
            source[y * w as usize + x]
        });
        for (width, height, hole) in [(8, 5, None), (5, 3, Some([3, 2, 6, 3])), (1, 1, None)] {
            check_canvas(width, height, hole, want, |c, dst, target, _, block| {
                let place = Rect { left: -2, top: -1, right: 8, bottom: 5 };
                c.blend_block(dst, target, block, place, (w as i32, h as i32), &source, |s, _| s);
            })?;
        }
    }
    Ok(())
}

#[test]
fn review_shrink_double_width() -> Result<(), &'static str> {
    use base_nt::stretch::Axis;
    // 3×2 放到 6×3，上下翻。缩后右端只留半对，孔洞里不画。
    let want = [4, 4, 5, 5, 6, 6, 1, 1, 2, 2, 3, 3, 1, 1, 2, 2, 3, 3];
    for (w, h) in [(6, 5), (8, 3), (4, 3), (2, 2), (1, 1)] {
        check_canvas(w, h, Some([3, 2, 6, 3]), want, |c, dst, target, bounds, block| {
            let x = Axis { from: 3, to: 6, flip: false, middle: true };
            let y = Axis { from: 2, to: 3, flip: true, middle: true };
            c.draw_stretched(dst, target, bounds, block, (x, y), 0xcc, &[1, 2, 3, 4, 5, 6]);
        })?;
    }
    Ok(())
}

#[test]
fn review_shrink_after_odd_clip() -> Result<(), &'static str> {
    use base_nt::stretch::Axis;
    // Window/stretch_dibits、clip_exclude：缩窗前左上已各裁一格，第一对只剩一个点。
    let want = [1, 2, 2, 3, 3, 4, 5, 6, 6, 7, 7, 8, 5, 6, 6, 7, 7, 8];
    check_canvas(5, 4, None, want, |c, dst, target, _, block| {
        let x = Axis { from: 4, to: 8, flip: false, middle: true };
        let y = Axis { from: 3, to: 6, ..x };
        let place = Rect { left: 0, top: 0, right: 8, bottom: 6 };
        let pixels = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12];
        c.draw_stretched(dst, target, block, place, (x, y), 0xcc, &pixels);
    })
}

#[test]
fn half_width_keeps_pairs_after_clip_and_shrink() -> Result<(), &'static str> {
    use base_nt::stretch::{Axis, BLACKONWHITE, COLORONCOLOR, WHITEONBLACK};
    // Window/stretch_shrink、stretch_combine_1、_2、clip_exclude：16×10 缩到 8×5，
    // 先裁成中间的 6×3，再缩窗。每四点按原来的位置合，洞和最高字节也要核对。
    let pixels: Vec<_> = (0..160u32).map(|i| 0x8100_0000 | i.wrapping_mul(0x7123_4567)).collect();
    for mode in [BLACKONWHITE, WHITEONBLACK, COLORONCOLOR] {
        let want = std::array::from_fn(|i| {
            let k = (i / 6 + 1) * 32 + (i % 6 + 1) * 2;
            let [a, b, c, d] = [k, k + 1, k + 16, k + 17].map(|j| pixels[j]);
            match mode {
                BLACKONWHITE => a & b & c & d,
                WHITEONBLACK => a | b | c | d,
                _ => d,
            }
        });
        check_canvas(6, 4, Some([3, 2, 5, 3]), want, |c, dst, target, place, block| {
            assert!(c.memory.write(dst.attr + crate::wine::dc_attr::STRETCH_BLT_MODE as u64, &mode.to_le_bytes()));
            let x = Axis { from: 16, to: 8, flip: false, middle: false };
            let y = Axis { from: 10, to: 5, ..x };
            c.draw_stretched(dst, target, block, place, (x, y), 0xcc, &pixels);
        })?;
    }
    Ok(())
}

#[test]
fn review_shrink_three_halves() -> Result<(), &'static str> {
    use base_nt::stretch::Axis;
    // 4×3 放到 6×3，走先缩放再写回的路。每行取 0、1、1、2、3、3 列。
    let want = [1, 2, 2, 3, 4, 4, 5, 6, 6, 7, 8, 8, 9, 10, 10, 11, 12, 12];
    for rop in [0xcc, 0x66] {
        check_canvas(5, 5, None, want, |c, dst, target, bounds, block| {
            let x = Axis { from: 4, to: 6, flip: false, middle: true };
            let y = Axis { from: 3, to: 3, ..x };
            let pixels = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12];
            c.draw_stretched(dst, target, bounds, block, (x, y), rop, &pixels);
        })?;
    }
    Ok(())
}

#[test]
fn review_shrink_copy_pitch() -> Result<(), &'static str> {
    // Window/memdc_blt、draw_alpha_image：原宽和最高字节都保留。
    let source = std::array::from_fn(|i| 0x8712_3400 + i as u32);
    check_canvas(5, 3, Some([3, 0, 6, 5]), source, |c, dst, target, _, block| {
        c.draw_rop(dst, target, block, &source, false, (&Brush::Color(0), (0, 0)), 0xcc);
    })
}

#[test]
fn review_shrink_tile_origin() -> Result<(), &'static str> {
    // Window/pattern_moved、dibdraw_tile_*：图案按原来的设备坐标对齐，PATCOPY 不需来源。
    let want = [4, 3, 4, 3, 4, 3, 2, 1, 2, 1, 2, 1, 4, 3, 4, 3, 4, 3];
    check_canvas(6, 3, None, want, |c, dst, target, _, block| {
        let tile = Tile { width: 2, height: 2, pixels: vec![1, 2, 3, 4], holes: false };
        let brush = Brush::Tiled(std::sync::Arc::new(tile), 0, 0);
        c.draw_rop(dst, target, block, &[], false, (&brush, (1, 1)), 0xf0);
    })
}

// Window/al_stretchdi_rgb、al_stretchdi_fields、dib_to_device：从给的第一条扫描线起算，
// 裁掉首尾两列仍按整图行距，标准掩码保留高字节。没给的行按 read_source 的约定清零。
#[test]
fn raw_dib_rows_keep_pitch_and_high_byte() -> Result<(), &'static str> {
    use base_nt::dib::{self, Decoder, Info};

    let c = setup();
    let src = [0x1234_5678u32, 0x8012_3456, 0x0034_5678, 0xffff_ffff, 4, 5, 6, 7];
    let bits = src.as_ptr() as u64;
    let area = Rect { left: 1, top: 0, right: 3, bottom: 4 };
    let mut out = vec![u32::MAX; 8];
    for (compression, masks) in [(dib::BI_RGB, &[][..]), (dib::BI_BITFIELDS, &STANDARD_MASKS[..])] {
        for top_down in [true, false] {
            let info = Info { header_size: 40, width: 4, height: 4, top_down, bpp: 32, compression, colors: 0 };
            let decoder = Decoder::new(&info, masks, &[]).ok_or("读掩码")?;
            let source = stretch::Source { info, decoder, bits, start: 1, lines: 2 };
            c.read_source(&source, area, &mut out);
            let mut want = [0, 0, src[1], src[2], src[5], src[6], 0, 0];
            if !top_down {
                want[2..6].rotate_left(2);
            }
            assert_eq!(out, want);
        }
    }
    Ok(())
}

// Window/stretch_dibits、al_stretchdi_rgb、clip_exclude：放大两倍后左上各裁一个点，
// 中间挖洞。两次用同一个来源地址，第二次应当重新读。只建进程内画布。
#[test]
fn raw_dib_enlarges_into_clipped_canvas() -> Result<(), &'static str> {
    use base_nt::window::{Window, WS_POPUP, WS_VISIBLE};
    let c = setup();
    let area = Rect { left: 0, top: 0, right: 6, bottom: 4 };
    let style = WS_POPUP | WS_VISIBLE;
    let hwnd = c.windows.add(Window { style, window: area, client: area, ..Window::default() }).ok_or("建窗")?;
    let handle = c.new_dc(hwnd, false, None, true).ok_or("建 DC")?;
    let dst = c.find_dc(handle.into()).ok_or("查 DC")?;
    let (target, _, _) = c.pixels_of(&dst).ok_or("查画布")?;
    c.edit(target, area, |s, _| s.pixels.fill(0x1234_5678));
    assert_eq!(c.exclude_clip_rect(&Arguments::over(&[handle.into(), 2, 1, 5, 3])), Status(3));
    let info = [40u32, 4, (-3i32) as u32, 1 | 32 << 16, 0, 0, 0, 0, 0, 0];
    let mut pixels = [0u32; 12];
    for first in [0x8012_3456, 0x0034_5678] {
        for (i, p) in pixels.iter_mut().enumerate() {
            *p = first + i as u32;
        }
        let args = [
            handle.into(),
            u64::MAX,
            u64::MAX,
            8,
            6,
            0,
            0,
            4,
            3,
            pixels.as_ptr() as u64,
            info.as_ptr() as u64,
            0,
            0x00cc_0020,
            40,
            48,
            0,
        ];
        assert_eq!(c.stretch_dibits(&Arguments::over(&args)), Status(3));
        let actual = c.read_pixels(target, area);
        for y in 0usize..4 {
            for x in 0usize..6 {
                let hidden = (2..5).contains(&x) && (1..3).contains(&y);
                let picked = pixels[y.div_ceil(2) * 4 + x.div_ceil(2)];
                assert_eq!(actual[y * 6 + x], if hidden { 0x1234_5678 } else { picked });
            }
        }
    }
    Ok(())
}

// Window/be_transparent、be_transparent_down、clip_exclude：只比来源 RGB，抠掉的点和洞里
// 连原来的最高字节一起留着。取中点后才比也得一样，尤其是缩小时跳过的点。
#[test]
fn transparent_samples_keep_the_destination() -> Result<(), &'static str> {
    let c = setup();
    let (src, dst) = (dc(&c), dc(&c));
    let a = c.new_dib(8, -1, 32, [0; 3]).ok_or("建来源")?;
    let b = c.new_dib(16, 1, 32, [0; 3]).ok_or("建目标")?;
    assert_eq!(c.select_bitmap_into(&src, a), src.bitmap);
    assert_eq!(c.select_bitmap_into(&dst, b), dst.bitmap);
    let (from, line) = c.bitmap_target(a).ok_or("取来源")?;
    let (to, area) = c.bitmap_target(b).ok_or("取目标")?;
    let s = [0xff00_0000, 0x8012_3456, 0, 0xff23_4567, 0x0012_3456, 0xff12_3456, 0x7f12_3457, 0x80ff_ffff];
    assert!(c.edit(from, line, |surface, _| surface.pixels.copy_from_slice(&s)));
    let h = u64::from(dst.handle);
    assert_eq!(c.exclude_clip_rect(&Arguments::over(&[h, 2, 0, 3, 1])), Status(3));
    for width in [4, 8, 16] {
        let mut want: Vec<u32> = (0..16).map(|i| 0xaabb_cc00 + i).collect();
        assert!(c.edit(to, area, |surface, _| surface.pixels.copy_from_slice(&want)));
        let args = [h, 0, 0, width, 1, src.handle.into(), 0, 0, 8, 1, 0x563412];
        assert_eq!(c.transparent_blt(&Arguments::over(&args)), Status(1));
        for i in 0..width as usize {
            let rgb = s[(2 * i + 1) * 4 / width as usize] & 0xff_ffff;
            if i != 2 && rgb != 0x12_3456 {
                want[i] = rgb;
            }
        }
        assert_eq!(c.read_pixels(to, area), want);
    }
    Ok(())
}

// Window/ro_mono：绿色更接近黑色。先按黑白抠色，再把白色画成目标背景色（恰好也是绿）。
#[test]
fn transparent_compares_before_mono_conversion() -> Result<(), &'static str> {
    let c = setup();
    let (src, dst) = (dc(&c), dc(&c));
    let bits = [0x50u8, 0];
    let a = c.create_bitmap(&Arguments::over(&[4, 1, 1, 1, bits.as_ptr() as u64])).0;
    let b = c.new_dib(4, -1, 32, [0; 3]).ok_or("建目标")?;
    assert_eq!(c.select_bitmap_into(&src, a), src.bitmap);
    assert_eq!(c.select_bitmap_into(&dst, b), dst.bitmap);
    let (to, area) = c.bitmap_target(b).ok_or("取目标")?;
    let old = [0xff33_6699, 0x4033_6699, 0x0f0f_0f0f, 0x00ff_ffff];
    assert!(c.edit(to, area, |surface, _| surface.pixels.copy_from_slice(&old)));
    let back = dst.attr + crate::wine::dc_attr::BACKGROUND_COLOR as u64;
    assert!(c.memory.write(back, &0x00ff00u32.to_le_bytes()));
    let args = [dst.handle.into(), 0, 0, 4, 1, src.handle.into(), 0, 0, 4, 1, 0x00ff00];
    assert_eq!(c.transparent_blt(&Arguments::over(&args)), Status(1));
    assert_eq!(c.read_pixels(to, area), [old[0], 0x00ff00, old[2], 0x00ff00]);
    Ok(())
}

// Window/al_to_mono、be_transparent：抠色忽略最高字节，转单色比背景色时却要看它。
// 头两点 RGB 一样，只有第一个转成白；后两点都是透明色，保留原来的白和黑。
#[test]
fn transparent_and_background_compare_different_bytes() -> Result<(), &'static str> {
    let c = setup();
    let (src, dst) = (dc(&c), dc(&c));
    let a = c.new_dib(4, -1, 32, [0; 3]).ok_or("建来源")?;
    let b = c.new_bitmap(4, 1, 1).ok_or("建目标")?;
    assert_eq!(c.select_bitmap_into(&src, a), src.bitmap);
    assert_eq!(c.select_bitmap_into(&dst, b), dst.bitmap);
    let (from, line) = c.bitmap_target(a).ok_or("取来源")?;
    let (to, area) = c.bitmap_target(b).ok_or("取目标")?;
    let s = [0x0070_8090, 0xff70_8090, 0x8012_3456, 0x0012_3456];
    let white = 0x00ff_ffff;
    assert!(c.edit(from, line, |surface, _| surface.pixels.copy_from_slice(&s)));
    assert!(c.edit(to, area, |surface, _| surface.pixels.copy_from_slice(&[0, white, white, 0])));
    let back = src.attr + crate::wine::dc_attr::BACKGROUND_COLOR as u64;
    assert!(c.memory.write(back, &0x908070u32.to_le_bytes()));
    let args = [dst.handle.into(), 0, 0, 4, 1, src.handle.into(), 0, 0, 4, 1, 0x563412];
    assert_eq!(c.transparent_blt(&Arguments::over(&args)), Status(1));
    assert_eq!(c.read_pixels(to, area), [white, 0, white, 0]);
    Ok(())
}
