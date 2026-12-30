// SPDX-License-Identifier: LGPL-2.1-or-later
//! 微软 BITMAPINFOHEADER、BITMAPV5HEADER 和 TIFF 6.0。整张解码的结果留作逐字节对照。
use super::*;

fn through_picture(data: &[u8]) -> Option<Vec<u8>> {
    from_dib(data).map(|picture| to_tiff(&picture))
}

// 颜色随位置变，V5 的高字节单独指定。
fn sample(width: u32, height: i32, bits: u16, alpha: Option<u8>) -> Vec<u8> {
    let head = if alpha.is_some() { 124u32 } else { 40 };
    let stride = dib::stride(width as i32, bits);
    let mut data = vec![0; head as usize];
    let fields = [head, width, height as u32, u32::from(bits) << 16 | 1, if alpha.is_some() { 3 } else { 0 }];
    for (slot, field) in data.as_chunks_mut::<4>().0.iter_mut().zip(fields) {
        slot.copy_from_slice(&field.to_le_bytes());
    }
    if let Some(a) = alpha {
        for (slot, mask) in data[40..56].as_chunks_mut::<4>().0.iter_mut().zip([0xff0000u32, 0xff00, 0xff, 0xff000000])
        {
            slot.copy_from_slice(&mask.to_le_bytes());
        }
        data.extend((0..width * height.unsigned_abs()).flat_map(|i| [i as u8, (i >> 8) as u8, !i as u8, a]));
    } else {
        data.extend((0..stride * height.unsigned_abs() as usize).map(|i| (i * 73 + 17) as u8));
    }
    data
}

#[test]
#[ignore = "手量 4K 位图转 TIFF，用 release 单跑"]
fn tiff_cost() -> Result<(), &'static str> {
    use std::hint::black_box;
    use std::time::Instant;

    for (kind, bits, alpha) in
        [("BGR", 24, None), ("BGRX", 32, None), ("V5", 32, Some(255)), ("V5半透明", 32, Some(128))]
    {
        let data = sample(3840, 2160, bits, alpha);
        let picture = from_dib(&data).ok_or("读不了图")?;
        let extra = picture.pixels.capacity() * size_of::<u32>();
        let expected = to_tiff(&picture);
        drop(picture);
        let actual = dib_to_tiff(&data).ok_or("转不了图")?;
        assert!(actual == expected);
        eprintln!("{kind} 输入 {} 输出 {} 整图中间像素 {extra}", data.len(), actual.len());
        drop((expected, actual));
        let mut times = [Vec::with_capacity(10), Vec::with_capacity(10)];
        for i in 0..10 {
            for j in [i % 2, 1 - i % 2] {
                let convert = [through_picture, dib_to_tiff][j];
                let start = Instant::now();
                let bytes = convert(black_box(&data)).ok_or("转不了图")?;
                black_box(bytes);
                times[j].push(start.elapsed().as_micros());
            }
        }
        for (name, mut us) in ["整图", "直接"].into_iter().zip(times) {
            us.sort_unstable();
            eprintln!("{kind} {name} 微秒 {us:?} 中位 {}", (us[4] + us[5]) as f64 / 2.0);
        }
    }
    Ok(())
}

fn compare(data: &[u8]) -> Result<(), &'static str> {
    let expected = through_picture(data).ok_or("样本应能整张解码")?;
    assert_eq!(dib_to_tiff(data).as_deref(), Some(expected.as_slice()));
    Ok(())
}

#[test]
fn rows_with_padding_and_both_orders() -> Result<(), &'static str> {
    for width in [1, 2, 3, 4, 17, 65] {
        for height in [1, -3, 4] {
            for (bits, alpha) in [(24, None), (32, None), (32, Some(0)), (32, Some(255)), (32, Some(117))] {
                let mut data = sample(width, height, bits, alpha);
                compare(&data)?;
                // 最后一点才知道整张有透明，或高字节并非全零。
                if let Some(a) = alpha {
                    *data.last_mut().ok_or("没有像素")? = 255 - a;
                    compare(&data)?;
                }
                data[32..36].copy_from_slice(&2u32.to_le_bytes());
                let head = data[0] as usize;
                data.splice(head..head, [0x7f; 8]);
                compare(&data)?;
            }
        }
    }
    Ok(())
}

#[test]
fn extra_masks_slack_and_unusual_channels() -> Result<(), &'static str> {
    let v5 = sample(5, 3, 32, Some(144));
    compare(&with_masks_again(&v5).ok_or("没补掩码")?)?;
    let mut slack = v5.clone();
    slack.extend([0; 12]);
    compare(&slack)?;
    for mask in [0, 0x80000000u32, 0x0f000000] {
        let mut data = v5.clone();
        data[52..56].copy_from_slice(&mask.to_le_bytes());
        compare(&data)?;
    }
    let mut swapped = v5;
    swapped[40..52].rotate_left(4);
    compare(&swapped)?;
    compare(&sample(3, -5, 16, None))?;
    let mut indexed = sample(3, 3, 1, None);
    indexed.splice(40..40, [0, 0, 0, 0, 50, 60, 70, 0]);
    compare(&indexed)
}

#[test]
fn no_output_for_partial_images() {
    for data in [sample(3, 2, 24, None), sample(4, -3, 32, None), sample(5, 3, 32, Some(128))] {
        for n in 0..data.len() {
            assert_eq!(dib_to_tiff(&data[..n]), None, "{n}");
        }
    }
}
