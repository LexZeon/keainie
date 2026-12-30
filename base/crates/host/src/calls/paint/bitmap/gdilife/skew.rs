// SPDX-License-Identifier: LGPL-2.1-or-later
//! 文档「PlgBlt」「SetWorldTransform」和真机 Window/be_plgblt_skew、sh_map_turned、sc_draw_turned。
//! 直接从系统调用画到内存位图，连裁剪、取来源和写回一起查。

use super::*;

const COPY: u64 = 0x00cc_0020;
const WHITE: u32 = 0xffffff;

fn turn(c: &Test, dst: u64) -> Result<(), &'static str> {
    let attr = c.find_dc(dst).ok_or("查目标")?.attr;
    assert!(c.memory.write(attr + crate::wine::dc_attr::GRAPHICS_MODE as u64, &2u32.to_le_bytes()));
    let map = [0.8f32, 0.6, -0.6, 0.8, 9.0, 0.0];
    assert_eq!(c.modify_world_transform(&Arguments::over(&[dst, map.as_ptr() as u64, 4])), Status(1));
    Ok(())
}

#[test]
fn plg_slanted_edges() -> Result<(), &'static str> {
    let c = setup();
    let (src, ..) = image(&c, 8, 4, &[0; 32])?;
    let (dst, target, area) = image(&c, 13, 12, &[WHITE; 156])?;
    let corners = [1i32, 1, 9, 3, 3, 9];
    let args = [dst, corners.as_ptr() as u64, src, 0, 0, 8, 4, 0, 0, 0];
    assert_eq!(c.plg_blt(&Arguments::over(&args)), Status(1));
    // Window/be_plgblt_skew 每行涂黑的列，右端不含。
    let spans = [0..0, 0..0, 2..5, 2..9, 2..10, 2..10, 3..10, 3..10, 3..11, 3..11, 7..11, 0..0];
    for (i, p) in c.read_pixels(target, area).into_iter().enumerate() {
        assert_eq!(p, if spans[i / 13].contains(&(i % 13)) { 0 } else { WHITE }, "第 {i} 点");
    }
    Ok(())
}

#[test]
fn plg_mask_stays_with_the_requested_source() -> Result<(), &'static str> {
    // Window/be_plgblt 的 turn、mask 和 clip_exclude。来源四周缺一圈的组合只核对去重前后相同。
    let c = setup();
    let (src, ..) = image(&c, 4, 2, &[1, 2, 3, 4, 5, 6, 7, 8])?;
    let mut want = [0xaa55_3322; 36];
    let (dst, target, area) = image(&c, 6, 6, &want)?;
    let mask = [0u8, 0, 0x28, 0, 0x14, 0, 0, 0];
    let bitmap = c.create_bitmap(&Arguments::over(&[8, 4, 1, 1, mask.as_ptr() as u64])).0;
    assert_ne!(bitmap, 0);
    let corners = [6i32, 0, 6, 6, 2, 0];
    assert_eq!(c.exclude_clip_rect(&Arguments::over(&[dst, 5, 3, 6, 4])), Status(3));
    let args = [dst, corners.as_ptr() as u64, src, u64::MAX, u64::MAX, 6, 4, bitmap.into(), 1, 0];
    assert_eq!(c.plg_blt(&Arguments::over(&args)), Status(1));
    want[6 + 5] = 1;
    want[12 + 4] = 6;
    want[24 + 4] = 8;
    assert_eq!(c.read_pixels(target, area), want);
    Ok(())
}

#[test]
fn turned_dc_copy_and_xor() -> Result<(), &'static str> {
    // Window/sh_map_turned 的 blt。文档「Ternary Raster Operations」：SRCINVERT 同一张再画两次复原。
    let c = setup();
    let (src, ..) = image(&c, 4, 3, &[0, 0, 0, 0xff, 0, 0xff0000, 0, 0, 0, 0, 0, 0])?;
    let mut want = [WHITE; 22 * 18];
    let (dst, target, area) = image(&c, 22, 18, &want)?;
    turn(&c, dst)?;
    for (y, x, row) in [(4, 9, "##"), (5, 8, "##r#b"), (6, 9, "####"), (7, 11, "#")] {
        for (n, color) in row.bytes().enumerate() {
            want[y * 22 + x + n] = match color {
                b'r' => 0xff0000,
                b'b' => 0xff,
                _ => 0,
            };
        }
    }
    assert_eq!(c.bit_blt(&Arguments::over(&[dst, 2, 2, 4, 3, src, 0, 0, COPY])), Status(1));
    assert_eq!(c.read_pixels(target, area), want);
    // SRCAND 取交集。画过的点和自身相与不变，外面的白点不能和占位的零相与。
    let and = [dst, 2, 2, 4, 3, src, 0, 0, 4, 3, 0x0088_00c6];
    assert_eq!(c.stretch_blt(&Arguments::over(&and)), Status(1));
    assert_eq!(c.read_pixels(target, area), want);
    for _ in 0..2 {
        let args = [dst, 2, 2, 4, 3, src, 0, 0, 4, 3, 0x0066_0046];
        assert_eq!(c.stretch_blt(&Arguments::over(&args)), Status(1));
        want[5 * 22 + 10] ^= 0xff0000;
        want[5 * 22 + 12] ^= 0xff;
        assert_eq!(c.read_pixels(target, area), want);
    }
    Ok(())
}

#[test]
fn turned_bottom_up_dib() -> Result<(), &'static str> {
    // Window/sc_draw_turned 的 dibits。第一行在内存末尾。
    let c = setup();
    let mut want = [WHITE; 22 * 18];
    let (dst, target, area) = image(&c, 22, 18, &want)?;
    turn(&c, dst)?;
    let info = [40u32, 4, 3, 1 | 32 << 16, 0, 0, 0, 0, 0, 0];
    let pixels = [0xff0000u32, 0, 0, 0xff, 0, 0xff0000, WHITE, 0, 0, 0xffff00, 0, 0xff];
    let args = [dst, 2, 2, 4, 3, 0, 0, 4, 3, pixels.as_ptr() as u64, info.as_ptr() as u64, 0, COPY, 40, 48, 0];
    assert_eq!(c.stretch_dibits(&Arguments::over(&args)), Status(3));
    want[4 * 22 + 9..4 * 22 + 11].copy_from_slice(&[0, 0xffff00]);
    want[5 * 22 + 8..5 * 22 + 13].copy_from_slice(&[0xff0000, 0xff0000, 0xff0000, 0, 0xff]);
    want[6 * 22 + 9..6 * 22 + 13].fill(0);
    want[7 * 22 + 11] = 0xff;
    assert_eq!(c.read_pixels(target, area), want);
    // 微软 Bitmap Compression。同一幅图改成 RLE8，整行和原样段交错，沿用上面的变换。
    let runs = [0u8, 4, 1, 0, 0, 2, 0, 0, 0, 4, 0, 1, 3, 0, 0, 0, 1, 0, 1, 4, 1, 0, 1, 2, 0, 1];
    let info = [40u32, 4, 3, 1 | 8 << 16, 1, runs.len() as u32, 0, 0, 5, 0, 0, 0xff0000, 0xff, WHITE, 0xffff00];
    let args = [dst, 2, 2, 4, 3, 0, 0, 4, 3, runs.as_ptr() as u64, info.as_ptr() as u64, 0, COPY, 60, 26, 0];
    assert!(c.edit(target, area, |s, _| s.pixels.fill(WHITE)));
    assert_eq!(c.stretch_dibits(&Arguments::over(&args)), Status(3));
    assert_eq!(c.read_pixels(target, area), want);
    Ok(())
}
