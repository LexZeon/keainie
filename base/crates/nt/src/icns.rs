// SPDX-License-Identifier: MIT
//! 程序的图标做成 Mac 的 .icns：程序坞里的壳用（host 的 shells.rs）。
//!
//! 进来的是程序资源里的一组图标（文档「Icons in Win32」、「ICONDIRENTRY」、「BITMAPINFOHEADER」）：组里一张张的大小和编号，
//! 图按编号另放，是 PNG 或者不带文件头的位图。挑最大的、颜色最多的一张。.icns 的样子照 `man iconutil`、`sips` 认的：
//! 头 8 个字节，后面一块块，`ic07` 是 128 见方的 PNG，`ic08` 是 256 见方的。
//! 程序是外来的，每个数都先核对再用，看不懂的答没有。

/// 边最长认多少（ICONDIRENTRY 只写得下 256）
const MOST: usize = 256;
/// 一个图标最多几张。真的图标十来张（大小乘颜色）；坏文件写着 65535 张的，一张张去找要半分钟
const IMAGES: usize = 256;

/// `group` 是 RT_GROUP_ICON 的内容，`image` 答编号是几的那张图（RT_ICON）
pub fn from_group<'a>(group: &[u8], image: impl Fn(u16) -> Option<&'a [u8]>) -> Option<Vec<u8>> {
    let word = |at: usize| Some(u16::from_le_bytes(group.get(at..at + 2)?.try_into().ok()?));
    let count = usize::from(word(4)?);
    if word(2)? != 1 || count > IMAGES {
        return None;
    }
    let entries = (0..count).filter_map(|i| {
        let at = 6 + 14 * i;
        let side = |v: u8| if v == 0 { 256u32 } else { v.into() };
        let size = side(*group.get(at)?) * side(*group.get(at + 1)?);
        Some(((size, word(at + 6)?), word(at + 12)?))
    });
    let mut entries: Vec<_> = entries.collect();
    entries.sort_by_key(|(better, _)| std::cmp::Reverse(*better));
    entries.into_iter().find_map(|(_, id)| from_image(image(id)?))
}

fn from_image(image: &[u8]) -> Option<Vec<u8>> {
    if image.starts_with(b"\x89PNG\r\n\x1a\n") {
        // IHDR 是头一块：宽、高在第 16 个字节起，大端
        let side = |at: usize| Some(u32::from_be_bytes(image.get(at..at + 4)?.try_into().ok()?));
        return match (side(16)?, side(20)?) {
            (256, 256) => Some(wrap(b"ic08", image)),
            (128, 128) => Some(wrap(b"ic07", image)),
            _ => None,
        };
    }
    let (side, pixels) = bitmap(image)?;
    let (kind, to) = if side == MOST { (b"ic08", MOST) } else { (b"ic07", 128) };
    Some(wrap(kind, &png(to, &resized(side, &pixels, to))))
}

fn wrap(kind: &[u8; 4], png: &[u8]) -> Vec<u8> {
    let sized = |kind: &[u8], len: usize| [kind, &(len as u32).to_be_bytes()].concat();
    [sized(b"icns", png.len() + 16), sized(kind, png.len() + 8), png.to_vec()].concat()
}

/// 图标里的位图：不带文件头，高写的是两倍，先是颜色、后面是一位一个像素的遮罩，都从最下面一行起，一行凑满 4 个字节。
/// 答边长和从上到下的 RGBA。只认正方的
fn bitmap(image: &[u8]) -> Option<(usize, Vec<[u8; 4]>)> {
    let number = |at: usize| Some(u32::from_le_bytes(image.get(at..at + 4)?.try_into().ok()?));
    let (header, width, height) = (number(0)? as usize, number(4)? as usize, number(8)? as usize);
    let (depth, compression) = ((number(12)? >> 16) as usize, number(16)?);
    if !(40..=124).contains(&header) || width == 0 || width > MOST || height != 2 * width || compression != 0 {
        return None;
    }
    let colors = match (depth, number(32)? as usize) {
        (1 | 4 | 8, 0) => 1 << depth,
        (1 | 4 | 8, used) => used.min(1 << depth),
        (24 | 32, _) => 0,
        _ => return None,
    };
    let row = |bits: usize| (width * bits).div_ceil(32) * 4;
    let (picture, mask) = (header + 4 * colors, header + 4 * colors + row(depth) * width);
    let color = |at: usize| image.get(at..at + 3).map(|c| [c[2], c[1], c[0], 255]);
    let mut out = Vec::with_capacity(width * width);
    for y in (0..width).rev() {
        for x in 0..width {
            let at = picture + row(depth) * y;
            out.push(match depth {
                32 => [
                    color(at + 4 * x)?[0],
                    *image.get(at + 4 * x + 1)?,
                    *image.get(at + 4 * x)?,
                    *image.get(at + 4 * x + 3)?,
                ],
                24 => color(at + 3 * x)?,
                _ => {
                    let bit = x * depth;
                    let index = *image.get(at + bit / 8)? >> (8 - depth - bit % 8) & ((1u16 << depth) - 1) as u8;
                    color(header + 4 * usize::from(index).min(colors.saturating_sub(1)))?
                }
            });
        }
    }
    // 32 位的透不透明写在第四个字节里；全是 0 的是老图标，和别的一样看遮罩
    if depth != 32 || out.iter().all(|p| p[3] == 0) {
        for (i, pixel) in out.iter_mut().enumerate() {
            let (x, y) = (i % width, width - 1 - i / width);
            let clear = image.get(mask + row(1) * y + x / 8).is_some_and(|byte| byte << (x % 8) & 0x80 != 0);
            pixel[3] = if clear { 0 } else { 255 };
        }
    }
    Some((width, out))
}

/// 放大、缩小到 `to` 见方：按透明度乘过再在相邻四个像素之间取，边上不会带出看不见的颜色
fn resized(side: usize, pixels: &[[u8; 4]], to: usize) -> Vec<[u8; 4]> {
    if side == to {
        return pixels.to_vec();
    }
    let at = |x: usize, y: usize| {
        let [r, g, b, a] = pixels[y.min(side - 1) * side + x.min(side - 1)].map(f32::from);
        [r * a, g * a, b * a, a]
    };
    let place = |i: usize| {
        let from = ((i as f32 + 0.5) * side as f32 / to as f32 - 0.5).clamp(0.0, (side - 1) as f32);
        (from as usize, from.fract())
    };
    let one = |i: usize| {
        let ((x, dx), (y, dy)) = (place(i % to), place(i / to));
        let corners = [
            (x, y, (1.0 - dx) * (1.0 - dy)),
            (x + 1, y, dx * (1.0 - dy)),
            (x, y + 1, (1.0 - dx) * dy),
            (x + 1, y + 1, dx * dy),
        ];
        let mut sum = [0f32; 4];
        for (x, y, share) in corners {
            for (sum, part) in sum.iter_mut().zip(at(x, y)) {
                *sum += part * share;
            }
        }
        let alpha = sum[3].max(1.0 / 255.0);
        [sum[0] / alpha, sum[1] / alpha, sum[2] / alpha, sum[3]].map(|v| v.round().clamp(0.0, 255.0) as u8)
    };
    (0..to * to).map(one).collect()
}

/// 一张 PNG（W3C 的 PNG 规范）：RGBA、每行不预测，zlib 里用不压的块。只做一回、几百 KB，不值得为它带一个压缩的
fn png(side: usize, pixels: &[[u8; 4]]) -> Vec<u8> {
    let mut raw = Vec::with_capacity(side * (side * 4 + 1));
    for row in pixels.chunks(side) {
        raw.push(0);
        raw.extend(row.iter().flatten());
    }
    let mut zlib = vec![0x78, 0x01];
    let mut blocks = raw.chunks(0xffff).peekable();
    while let Some(block) = blocks.next() {
        zlib.push(blocks.peek().is_none().into());
        zlib.extend((block.len() as u16).to_le_bytes());
        zlib.extend((!(block.len() as u16)).to_le_bytes());
        zlib.extend(block);
    }
    let (a, b) = raw.iter().fold((1u32, 0u32), |(a, b), &byte| {
        let a = (a + u32::from(byte)) % 65521;
        (a, (b + a) % 65521)
    });
    zlib.extend((b << 16 | a).to_be_bytes());
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let size = (side as u32).to_be_bytes();
    for (kind, body) in [(b"IHDR", [&size[..], &size, &[8, 6, 0, 0, 0]].concat()), (b"IDAT", zlib), (b"IEND", vec![])] {
        out.extend((body.len() as u32).to_be_bytes());
        let from = out.len();
        out.extend(kind);
        out.extend(body);
        let sum = crc(&out[from..]);
        out.extend(sum.to_be_bytes());
    }
    out
}

fn crc(bytes: &[u8]) -> u32 {
    !bytes.iter().fold(!0u32, |sum, &byte| {
        (0..8).fold(sum ^ u32::from(byte), |sum, _| sum >> 1 ^ if sum & 1 != 0 { 0xedb8_8320 } else { 0 })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 一张位图：左下角那个像素不透明的红，别的透明
    fn icon(side: u32, depth: u16) -> Vec<u8> {
        let mut out = Vec::new();
        for n in [40, side, 2 * side, u32::from(depth) << 16 | 1, 0, 0, 0, 0, 0, 0] {
            out.extend(n.to_le_bytes());
        }
        let row = |bits: usize| (side as usize * bits).div_ceil(32) * 4;
        if depth <= 8 {
            out.extend([0, 0, 0, 0, 0, 0, 255, 0]);
            out.resize(40 + (4 << depth), 0);
        }
        let picture = out.len();
        out.resize(picture + row(depth.into()) * side as usize, 0);
        match depth {
            32 => out[picture..picture + 4].copy_from_slice(&[0, 0, 255, 255]),
            24 => out[picture..picture + 3].copy_from_slice(&[0, 0, 255]),
            _ => out[picture] = 1 << (8 - depth),
        }
        let mask = out.len();
        out.resize(mask + row(1) * side as usize, 0xff);
        out[mask] = 0x7f;
        out
    }

    fn group(entries: &[(u8, u16, u16)]) -> Vec<u8> {
        let mut out = vec![0, 0, 1, 0, entries.len() as u8, 0];
        for (side, depth, id) in entries {
            out.extend([*side, *side, 0, 0, 1, 0]);
            out.extend(depth.to_le_bytes());
            out.extend([0, 0, 0, 0]);
            out.extend(id.to_le_bytes());
        }
        out
    }

    #[test]
    fn every_depth_reads_the_same_picture() {
        for depth in [1, 4, 8, 24, 32] {
            let (side, pixels) = bitmap(&icon(16, depth)).unwrap();
            assert_eq!((side, pixels.len()), (16, 256));
            assert_eq!(pixels[15 * 16], [255, 0, 0, 255], "{depth}");
            assert!(pixels.iter().enumerate().all(|(i, p)| i == 15 * 16 || p[3] == 0), "{depth}");
        }
    }

    #[test]
    fn the_largest_picture_is_taken() {
        let (small, large) = (icon(16, 32), icon(48, 24));
        let of = |id| match id {
            7 => Some(&small[..]),
            9 => Some(&large[..]),
            _ => None,
        };
        // 写着有 256 的、其实没有图：挑下一张大的，放大到 128
        let made = from_group(&group(&[(16, 32, 7), (48, 24, 9), (0, 32, 5)]), of).unwrap();
        assert_eq!(made, from_image(&large).unwrap());
        assert_eq!((&made[..4], &made[8..12]), (&b"icns"[..], &b"ic07"[..]));
        assert_eq!(u32::from_be_bytes(made[4..8].try_into().unwrap()) as usize, made.len());
        assert_eq!(made[16 + 16..16 + 24], [0, 0, 0, 128, 0, 0, 0, 128]);
        let whole = icon(255, 32);
        assert!(from_group(&group(&[(255, 32, 1)]), |_| Some(&whole)).is_some());
        let mut ready = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
        ready.extend([0, 0, 1, 0, 0, 0, 1, 0]);
        let made = from_group(&group(&[(0, 32, 1)]), |_| Some(&ready)).unwrap();
        assert_eq!((&made[8..12], &made[16..]), (&b"ic08"[..], &ready[..]));
    }

    /// 截短的、数写得很大的：答没有，不越界
    #[test]
    fn broken_icons_are_no_icons() {
        for depth in [1, 8, 32] {
            let whole = icon(16, depth);
            // 最后一行凑满 4 个字节的那几个、遮罩（64 字节）缺了还看得懂
            for cut in 0..whole.len() - 68 {
                assert!(bitmap(&whole[..cut]).is_none(), "{depth} {cut}");
            }
        }
        for (at, value) in [(0, u32::MAX), (4, u32::MAX), (8, 0), (12, 0xffff_0001), (16, 1)] {
            let mut bad = icon(16, 32);
            bad[at..at + 4].copy_from_slice(&value.to_le_bytes());
            assert!(bitmap(&bad).is_none(), "{at}");
        }
        // 写着 65535 张、真有那么多格的：一张也不去找
        let mut many = group(&[]);
        many[4..6].copy_from_slice(&[0xff, 0xff]);
        many.resize(6 + 14 * 0xffff, 0);
        let asked = std::cell::Cell::new(0);
        assert!(from_group(&many, |_| {
            asked.set(asked.get() + 1);
            None
        })
        .is_none());
        assert_eq!(asked.get(), 0);
        assert!(from_group(&[0, 0, 1, 0, 0xff, 0xff], |_| None).is_none());
        assert!(from_group(&[], |_| None).is_none());
    }

    /// 真的认得：Mac 自带的 sips 读得出大小
    #[test]
    #[cfg(target_os = "macos")]
    fn the_mac_reads_it() {
        let path = std::env::temp_dir().join(format!("keainie-icns-{}.icns", std::process::id()));
        for (side, want) in [(48, "128"), (256, "256")] {
            std::fs::write(&path, from_image(&icon(side, 32)).unwrap()).unwrap();
            let said =
                std::process::Command::new("/usr/bin/sips").args(["-g", "pixelWidth"]).arg(&path).output().unwrap();
            let said = String::from_utf8_lossy(&said.stdout).into_owned();
            assert!(said.trim_end().ends_with(&format!("pixelWidth: {want}")), "{said}");
        }
        std::fs::remove_file(&path).unwrap();
    }
}
