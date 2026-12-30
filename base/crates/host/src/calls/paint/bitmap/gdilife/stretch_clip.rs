// SPDX-License-Identifier: LGPL-2.1-or-later
//! 据 Window/stretch_mirror、stretch_rop、stretch_dibits、stretch_tall 和 sc_draw_half。
//! 两个入口画同一块，来源的行号和缩小一格时的取样分别核对。

use super::*;

const COPY: u64 = 0x00cc_0020;
const BG: u32 = 0xaabb_ccdd;
const PIXELS: [u32; 12] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12];

fn draw(dib: bool, to: [i32; 4], from: [i32; 4]) -> Result<Vec<u32>, &'static str> {
    let c = setup();
    let (dst, target, area) = image(&c, 8, 4, &[BG; 32])?;
    let attr = c.find_dc(dst).ok_or("查目标")?.attr;
    assert!(c
        .memory
        .write(attr + crate::wine::dc_attr::STRETCH_BLT_MODE as u64, &base_nt::stretch::COLORONCOLOR.to_le_bytes()));
    let [x, y, w, h] = to.map(|v| v as u64);
    let [a, b, m, n] = from.map(|v| v as u64);
    if dib {
        let info = [40u32, 4, (-3i32) as u32, 1 | 32 << 16, 0, 0, 0, 0, 0, 0];
        let args = [dst, x, y, w, h, a, b, m, n, PIXELS.as_ptr() as u64, info.as_ptr() as u64, 0, COPY, 40, 48, 0];
        c.stretch_dibits(&Arguments::over(&args));
    } else {
        let (src, ..) = image(&c, 4, 3, &PIXELS)?;
        c.stretch_blt(&Arguments::over(&[dst, x, y, w, h, src, a, b, m, n, COPY]));
    }
    Ok(c.read_pixels(target, area))
}

// 来源整块在图外。这里只核对不改目标，返回值和最后错误另问真机。
#[test]
fn far_left() -> Result<(), &'static str> {
    for dib in [false, true] {
        assert_eq!(draw(dib, [1, 1, 4, 2], [i32::MIN, 0, 2, 1])?, [BG; 32]);
    }
    Ok(())
}

#[test]
fn far_right() -> Result<(), &'static str> {
    for dib in [false, true] {
        assert_eq!(draw(dib, [1, 1, 4, 2], [i32::MAX, 0, 2, 1])?, [BG; 32]);
    }
    Ok(())
}

#[test]
fn far_below_dib() -> Result<(), &'static str> {
    assert_eq!(draw(true, [1, 1, 4, 2], [0, i32::MIN, 2, 1])?, [BG; 32]);
    Ok(())
}

#[test]
fn far_same_size() -> Result<(), &'static str> {
    assert_eq!(draw(false, [1, 1, 2, 1], [i32::MIN + 1, 0, 2, 1])?, [BG; 32]);
    Ok(())
}

#[test]
fn far_negative_width() -> Result<(), &'static str> {
    for dib in [false, true] {
        assert_eq!(draw(dib, [1, 1, 4, 2], [i32::MIN, 0, -2, 1])?, [BG; 32]);
    }
    Ok(())
}

#[test]
fn mirrored_past_right() -> Result<(), &'static str> {
    // Window/stretch_mirror 的 src，来源 1～4 裁成 1～3，目标从右裁去两点。DIB 取最下一行。
    for dib in [false, true] {
        let mut want = [BG; 32];
        let p = if dib { 12 } else { 4 };
        want[8..14].copy_from_slice(&[p, p, p - 1, p - 1, p - 2, p - 2]);
        assert_eq!(draw(dib, [0, 1, 8, 1], [4, 0, -4, 1])?, want);
    }
    Ok(())
}

#[test]
fn one_less() -> Result<(), &'static str> {
    for dib in [false, true] {
        let mut want = [BG; 32];
        want[9..12].copy_from_slice(if dib { &[1, 3, 4] } else { &[1, 2, 3] });
        want[17..20].copy_from_slice(if dib { &[9, 11, 12] } else { &[5, 6, 7] });
        assert_eq!(draw(dib, [1, 1, 3, 2], [0, 0, 4, 3])?, want);
    }
    Ok(())
}

// Window/memdc_negative、stretch_mirror 的 both：同宽同高一起往回挪，不翻图。
// 两个入口的参数数目不同，来源从第二列起，目标最左一列在画布外。
#[test]
fn negative_copy() -> Result<(), &'static str> {
    let c = setup();
    let (src, ..) = image(&c, 4, 3, &PIXELS)?;
    let mut want = [BG; 32];
    want[8..10].copy_from_slice(&[7, 8]);
    want[16..18].copy_from_slice(&[11, 12]);
    let (dst, target, area) = image(&c, 8, 4, &[BG; 32])?;
    let args = [dst, 2, 3, (-3i32) as u64, (-2i32) as u64, src, 4, 3, COPY];
    assert_eq!(c.bit_blt(&Arguments::over(&args)), Status(1));
    assert_eq!(c.read_pixels(target, area), want);
    assert_eq!(draw(false, [2, 3, -3, -2], [4, 3, -3, -2])?, want);
    Ok(())
}

// Window/stretch_rop：BLACKNESS 不读来源，SRCCOPY 不能少来源。画布外和洞里不动。
#[test]
fn without_source() -> Result<(), &'static str> {
    let c = setup();
    let mut want = [BG; 32];
    let (dst, target, area) = image(&c, 8, 4, &want)?;
    assert_eq!(c.exclude_clip_rect(&Arguments::over(&[dst, 1, 1, 2, 3])), Status(3));
    for stretch in [false, true] {
        let draw = |op| {
            if stretch {
                c.stretch_blt(&Arguments::over(&[dst, u64::MAX, 1, 4, 2, 0, 0, 0, 3, 1, op]))
            } else {
                c.bit_blt(&Arguments::over(&[dst, u64::MAX, 1, 4, 2, 0, 0, 0, op]))
            }
        };
        assert_eq!(draw(COPY), Status(0));
        assert_eq!(c.read_pixels(target, area), want);
        assert_eq!(draw(0x42), Status(1));
        for i in [8, 10, 16, 18] {
            want[i] = 0;
        }
        assert_eq!(c.read_pixels(target, area), want);
        want.fill(BG);
        assert!(c.edit(target, area, |s, _| s.pixels.fill(BG)));
    }
    Ok(())
}
