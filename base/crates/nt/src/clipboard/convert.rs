// SPDX-License-Identifier: MIT
//! 剪贴板里的东西在 Windows 和 Mac 之间怎么换：字、网页、图、文件列表、格式的名字。只管字节，不碰 Mac 的剪贴板
//! （那一半在宿主的 `pasteboard.rs`）。
//!
//! - 字：Windows 的 CF_UNICODETEXT 是 UTF-16、以 0 结尾、换行是 CR LF（文档「Standard Clipboard Formats」：
//!   Each line ends with a carriage return/linefeed combination, a null character signals the end of the data）；
//!   Mac 的 `public.utf8-plain-text` 是 UTF-8、换行是 LF。
//! - 网页：「HTML Format」是一段 UTF-8，前面有一段说明从第几个字节到第几个字节是整页、是选中的那块（文档「HTML Clipboard Format」）。
//! - 图：CF_DIB、CF_DIBV5 是头加像素（文档「BITMAPINFOHEADER」「BITMAPV5HEADER」）；Mac 那边给不压缩的 TIFF（TIFF 6.0 规范的基线 RGB）。
//! - 文件：CF_HDROP 是 DROPFILES 加一串以 0 结尾的路径（文档「DROPFILES」）。

use crate::dib;

/// 以 0 结尾的 UTF-16（小端）换成 Mac 的字：到第一个 0 为止，换行都是 LF
pub fn mac_text(utf16: &[u8]) -> String {
    let units: Vec<u16> =
        utf16.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).take_while(|&c| c != 0).collect();
    mac_lines(&String::from_utf16_lossy(&units))
}

/// CR LF、单个的 CR 都换成 LF
pub fn mac_lines(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}

/// Mac 的字换成 CF_UNICODETEXT 的字节：换行都是 CR LF，结尾一个 0；字里的 0 到那儿为止
pub fn windows_text(text: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len() * 2 + 2);
    let mut after_return = false;
    for unit in text.encode_utf16().take_while(|&c| c != 0) {
        const LF: u16 = 10;
        const CR: u16 = 13;
        // 单个的 LF 前面补 CR；单个的 CR（老的 Mac 换行）后面补 LF
        if unit == LF && !after_return {
            out.extend(CR.to_le_bytes());
        } else if unit != LF && after_return {
            out.extend(LF.to_le_bytes());
        }
        out.extend(unit.to_le_bytes());
        after_return = unit == CR;
    }
    if after_return {
        out.extend([10, 0]);
    }
    out.extend([0, 0]);
    out
}

/// 一种语言的 ANSI、OEM 代码页（文档「Code Page Identifiers」「Language Identifier Constants and Strings」；CF_TEXT 用前一个，
/// CF_OEMTEXT 用后一个，照 CF_LOCALE 说的语言，文档「Standard Clipboard Formats」的 CF_LOCALE）
pub fn code_page(lcid: u32, oem: bool) -> u32 {
    const SUBLANG_CHINESE_SIMPLIFIED: u32 = 2;
    const SUBLANG_CHINESE_SINGAPORE: u32 = 4;
    let (language, variant) = (lcid & 0x3ff, lcid >> 10 & 0x3f);
    let (ansi, dos) = match language {
        0x04 if matches!(variant, 0 | SUBLANG_CHINESE_SIMPLIFIED | SUBLANG_CHINESE_SINGAPORE) => (936, 936),
        0x04 => (950, 950),
        0x11 => (932, 932),
        0x12 => (949, 949),
        0x1e => (874, 874),
        0x2a => (1258, 1258),
        0x01 | 0x20 | 0x29 => (1256, 720),
        0x0d => (1255, 862),
        0x08 => (1253, 737),
        0x1f => (1254, 857),
        0x25..=0x27 => (1257, 775),
        // 捷、匈、波、罗、克罗地亚、斯洛伐克、阿尔巴尼亚、斯洛文尼亚
        0x05 | 0x0e | 0x15 | 0x18 | 0x1a | 0x1b | 0x1c | 0x24 => (1250, 852),
        // 保、俄、乌克兰、白俄罗斯、马其顿
        0x02 | 0x19 | 0x22 | 0x23 | 0x2f => (1251, 866),
        0x09 if variant <= 1 => (1252, 437),
        _ => (1252, 850),
    };
    if oem {
        dos
    } else {
        ansi
    }
}

/// 微软《Rich Text Format Specification 1.9.1》的组、控制符和 \binN，另见 GlobalSize。
/// 拖出和复制拿到的是整块分配，最外层右括号后面可能还有别的数据。只找边界，不解码正文。
/// 二进制段可含零、括号和反斜杠，长度不全时不交半份。用计数，不随嵌套层数递归。
pub fn mac_rtf(data: &[u8]) -> Option<&[u8]> {
    if !data.starts_with(br"{\rtf1") {
        return None;
    }
    let mut depth = 0usize;
    let mut pos = 0;
    while let Some(&byte) = data.get(pos) {
        pos += 1;
        match byte {
            b'{' => depth += 1,
            b'}' => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return data.get(..pos);
                }
            }
            b'\\' => {
                let next = *data.get(pos)?;
                if !next.is_ascii_alphabetic() {
                    // 控制符，尤其是 \{、\} 和 \\。
                    if next == 0 {
                        return None;
                    }
                    pos += 1;
                    continue;
                }
                let start = pos;
                while data.get(pos).is_some_and(u8::is_ascii_alphabetic) {
                    pos += 1;
                }
                if &data[start..pos] == b"bin" {
                    let digits = pos;
                    while data.get(pos).is_some_and(u8::is_ascii_digit) {
                        pos += 1;
                    }
                    let n = std::str::from_utf8(&data[digits..pos]).ok()?.parse::<usize>().ok()?;
                    // 空格作分隔符时不算在 N 里，别的非数字就是二进制的首字节。
                    pos += usize::from(data.get(pos) == Some(&b' '));
                    pos = pos.checked_add(n)?;
                }
            }
            0 => return None,
            _ => {}
        }
    }
    None
}

const START_MARK: &str = "<!--StartFragment-->";
const END_MARK: &str = "<!--EndFragment-->";

const IS_UTF_8: &str = "<meta charset=\"utf-8\">";

/// 「HTML Format」里的网页：说明里的 StartHTML 到 EndHTML，没有整页的（-1）给选中的那块；说明对不上的整个当网页。
/// 最前面都加一句是 UTF-8：这种格式总是 UTF-8（文档「HTML Clipboard Format」），里面写的 gb2312 是原来那个网页的；
/// 没写的 Mac 的程序照 Latin-1 读。写了两回编码的，头一回的算（HTML 标准「prescan a byte stream to determine its encoding」，
/// AppKit 读网页也是这样，试过）
pub fn mac_html(data: &[u8]) -> String {
    let data = &data[..data.iter().position(|&b| b == 0).unwrap_or(data.len())];
    let head = data.iter().position(|&b| b == b'<').unwrap_or(data.len());
    let number = |key: &str| {
        String::from_utf8_lossy(&data[..head])
            .lines()
            .find_map(|line| line.trim().strip_prefix(key)?.strip_prefix(':')?.trim().parse::<i64>().ok())
    };
    let part = |from: &str, to: &str| {
        let (from, to) = (usize::try_from(number(from)?).ok()?, usize::try_from(number(to)?).ok()?);
        (from < to).then(|| data.get(from..to.min(data.len()))).flatten()
    };
    let html = part("StartHTML", "EndHTML").or_else(|| part("StartFragment", "EndFragment")).unwrap_or(&data[head..]);
    let html = String::from_utf8_lossy(html);
    if html.starts_with(IS_UTF_8) {
        html.into_owned()
    } else {
        format!("{IS_UTF_8}{html}")
    }
}

/// 网页换成「HTML Format」：前面的说明，选中的那块前后各一个记号（文档「HTML Clipboard Format」），结尾一个 0。
/// 有 `<body>` 的记号放在它里面，没有的外面包一层
pub fn windows_html(html: &str) -> Vec<u8> {
    let html = &html[..html.find('\0').unwrap_or(html.len())];
    let (before, inside, after) = match body(html) {
        Some((from, to)) => (html[..from].to_string(), &html[from..to], html[to..].to_string()),
        None => ("<html><body>\r\n".into(), html, "\r\n</body></html>".into()),
    };
    // 程序从 Windows 那边拿来又放回来的，记号已经在里面
    let (open, close) =
        if inside.contains(START_MARK) && inside.contains(END_MARK) { ("", "") } else { (START_MARK, END_MARK) };
    let page = format!("{before}{open}{inside}{close}{after}");
    let head = |start_html: usize, end_html: usize, start: usize, end: usize| {
        format!(
            "Version:0.9\r\nStartHTML:{start_html:010}\r\nEndHTML:{end_html:010}\r\n\
             StartFragment:{start:010}\r\nEndFragment:{end:010}\r\n"
        )
    };
    let from = head(0, 0, 0, 0).len();
    let start = from + page.find(START_MARK).map_or(0, |at| at + START_MARK.len());
    let end = from + page.rfind(END_MARK).unwrap_or(page.len());
    let mut out = head(from, from + page.len(), start, end.max(start)).into_bytes();
    out.extend(page.as_bytes());
    out.push(0);
    out
}

/// `<body …>` 后面到 `</body>` 前面
fn body(html: &str) -> Option<(usize, usize)> {
    let tag = find_ignoring_case(html, "<body")?;
    let from = tag + html[tag..].find('>')? + 1;
    let to = html.len() - html[from..].len() + rfind_ignoring_case(&html[from..], "</body")?;
    Some((from, to))
}

/// `word` 是小写的 ASCII；ASCII 换大小写不改字节的位置
fn find_ignoring_case(text: &str, word: &str) -> Option<usize> {
    text.as_bytes().windows(word.len()).position(|w| w.eq_ignore_ascii_case(word.as_bytes()))
}
fn rfind_ignoring_case(text: &str, word: &str) -> Option<usize> {
    text.as_bytes().windows(word.len()).rposition(|w| w.eq_ignore_ascii_case(word.as_bytes()))
}

/// 一张图：一行行从上往下，0xAARRGGBB，颜色没乘过透明度
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u32>,
    /// 有透明的地方（没有的 AA 不算数）
    pub alpha: bool,
}

/// CF_DIB、CF_DIBV5 的字节（头、掩码或颜色表、像素）。不认得的（压缩的、头不对、像素不够）答 None
pub fn from_dib(data: &[u8]) -> Option<Picture> {
    Some(decode_dib(read_dib(data)?))
}

struct Dib<'a> {
    info: dib::Info,
    decoder: dib::Decoder,
    image: &'a [u8],
    mask: u32,
}

// 两条路径共用同一套长度检查、颜色表和重复掩码的判定。
fn read_dib(data: &[u8]) -> Option<Dib<'_>> {
    let info = dib::Info::parse(data)?;
    let word = |at: usize| Some(u32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?));
    let table = info.table_offset() as usize;
    // 16 位以上也可以带一张颜色表（文档「BITMAPINFOHEADER」biClrUsed：给要减颜色的显示器用），跳过去
    let entries = if info.bpp <= 8 { info.colors } else { word(32)? } as usize;
    let size = info.image_size();
    let end = table.checked_add(entries.checked_mul(4)?)?;
    let mut rest = data.get(end..)?;
    // 真 Windows 的 Window/clip_bitmap 多了三个掩码（见 with_masks_again）。微软 GlobalSize
    // 允许分配器在末尾多留空间。长度对且确实重复了头里的红绿蓝掩码才跳过。
    if info.compression == dib::BI_BITFIELDS
        && info.header_size >= 52
        && rest.len() == size + 12
        && rest.starts_with(data.get(40..52)?)
    {
        rest = rest.get(12..)?;
    }
    let image = rest.get(..size)?;
    let decoder = dib::Decoder::new(&info, data.get(40..)?, data.get(table..end)?)?;
    // 微软 BITMAPV4HEADER、BITMAPV5HEADER：BI_BITFIELDS 可以是 16 位或 32 位，
    // 从第 52 个字节取透明度掩码。40 字节的头后面只有三个颜色掩码。
    let mask = match (info.compression, info.bpp) {
        (dib::BI_BITFIELDS, 32) if info.header_size >= 56 => word(52)?,
        (dib::BI_BITFIELDS, 16) if info.header_size >= 108 => {
            // BITMAPV4HEADER 要求位段连续且互不相交。16 位以外或与颜色重叠的位不拿来盖住原图。
            let a = word(52)?;
            let rgb = word(40)? | word(44)? | word(48)?;
            let contiguous = a.leading_zeros() + a.count_ones() + a.trailing_zeros() == u32::BITS;
            if a <= 0xffff && a & rgb == 0 && contiguous {
                a
            } else {
                0
            }
        }
        _ => 0,
    };
    Some(Dib { info, decoder, image, mask })
}

fn decode_dib(Dib { info, decoder, image, mask }: Dib<'_>) -> Picture {
    let mut pixels = Vec::with_capacity(info.width as usize * info.height as usize);
    for row in 0..info.height {
        let line = &image[info.line(row) as usize * info.stride()..][..info.stride()];
        let from = pixels.len();
        decoder.row(line, 0, info.width as usize, &mut pixels);
        let decoded = &mut pixels[from..];
        if info.bpp == 16 && mask != 0 {
            // 每点两字节。以解出的点数为准，奇数宽行尾的两个填充字节不算。
            for (pixel, raw) in decoded.iter_mut().zip(line.as_chunks::<2>().0) {
                *pixel |= dib::channel(u32::from(u16::from_le_bytes(*raw)), mask) << 24;
            }
        } else if info.bpp == 32 {
            // Decoder 会保留普通 32 位图的高字节。剪贴板上只有写了掩码才用。
            for (pixel, raw) in decoded.iter_mut().zip(line.as_chunks::<4>().0) {
                *pixel = (*pixel & 0x00ff_ffff) | dib::channel(u32::from_le_bytes(*raw), mask) << 24;
            }
        }
    }
    // 沿用 32 位图的兼容处理：有些程序写了掩码却没填高字节，整张为零时当作不透明。
    let alpha =
        mask != 0 && (info.bpp == 16 || pixels.iter().any(|p| p >> 24 != 0)) && pixels.iter().any(|p| p >> 24 != 0xff);
    Picture { width: info.width as u32, height: info.height as u32, pixels, alpha }
}

/// 设备位图（CF_BITMAP）的字节：文档「BITMAP」（64 位上 32 个字节）后面跟着「GetBitmapBits」给的像素，从上往下，
/// 一行对齐到 2 个字节。1 位的 0 黑 1 白，16 位 5-6-5（真 Windows 的屏幕兼容位图是 32 位），24、32 位是 B、G、R
pub fn from_bitmap(data: &[u8]) -> Option<Picture> {
    const HEAD: usize = 32;
    let word = |at: usize| Some(i32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?));
    let bpp = usize::from(u16::from_le_bytes(data.get(18..20)?.try_into().ok()?));
    if !matches!(bpp, 1 | 16 | 24 | 32) {
        return None;
    }
    let (width, height) = (usize::try_from(word(4)?).ok()?, word(8)?.unsigned_abs() as usize);
    let pixels = width.checked_mul(height).filter(|&n| n > 0 && n <= 1 << 28)?;
    let stride = (width * bpp).div_ceil(16) * 2;
    let bits = data.get(HEAD..)?.get(..stride.checked_mul(height)?)?;
    let mut out = Vec::with_capacity(pixels);
    for line in bits.chunks_exact(stride) {
        match bpp {
            1 => out.extend((0..width).map(|x| if line[x / 8] >> (7 - x % 8) & 1 != 0 { 0x00ff_ffff } else { 0 })),
            16 => out.extend(
                line.as_chunks::<2>().0[..width]
                    .iter()
                    .map(|c| dib::unpack(u32::from(u16::from_le_bytes(*c)), &[0xf800, 0x07e0, 0x001f])),
            ),
            _ => out.extend(
                line.chunks_exact(bpp / 8)
                    .take(width)
                    .map(|c| u32::from(c[0]) | u32::from(c[1]) << 8 | u32::from(c[2]) << 16),
            ),
        }
    }
    Some(Picture { width: width as u32, height: height as u32, pixels: out, alpha: false })
}

/// 不压缩的 TIFF（TIFF 6.0 规范的基线 RGB 图；有透明的多一个没乘过的 alpha 通道，ExtraSamples 是 2），72 dpi：
/// 粘进 Mac 的程序里一个像素是一个点
fn tiff_buffer(width: u32, height: u32, pixels: usize, alpha: bool) -> (Vec<u8>, usize) {
    const SHORT: u16 = 3;
    const LONG: u16 = 4;
    const RATIONAL: u16 = 5;
    let samples: u32 = if alpha { 4 } else { 3 };
    // 头 8 个字节；目录有几项、每项 12 个字节、下一个目录在哪；放不进目录的值；像素
    let count: u16 = if alpha { 14 } else { 13 };
    let extra = 8 + 2 + u32::from(count) * 12 + 4;
    let (bits, resolution) = (extra, extra + 8);
    let data = resolution + 8;
    let size = pixels * samples as usize;
    let mut out = Vec::with_capacity(data as usize + size);
    out.extend(b"II*\0");
    out.extend(8u32.to_le_bytes());
    out.extend(count.to_le_bytes());
    let mut field = |tag: u16, kind: u16, count: u32, value: u32| {
        out.extend(tag.to_le_bytes());
        out.extend(kind.to_le_bytes());
        out.extend(count.to_le_bytes());
        out.extend(value.to_le_bytes());
    };
    field(256, LONG, 1, width);
    field(257, LONG, 1, height);
    // BitsPerSample、Compression（1 是不压缩）、PhotometricInterpretation（2 是 RGB）
    field(258, SHORT, samples, bits);
    field(259, SHORT, 1, 1);
    field(262, SHORT, 1, 2);
    // StripOffsets、SamplesPerPixel、RowsPerStrip、StripByteCounts：整张一条
    field(273, LONG, 1, data);
    field(277, SHORT, 1, samples);
    field(278, LONG, 1, height);
    field(279, LONG, 1, size as u32);
    // XResolution、YResolution、PlanarConfiguration（1 是交错着放）、ResolutionUnit（2 是英寸）
    field(282, RATIONAL, 1, resolution);
    field(283, RATIONAL, 1, resolution);
    field(284, SHORT, 1, 1);
    field(296, SHORT, 1, 2);
    if alpha {
        field(338, SHORT, 1, 2);
    }
    out.extend(0u32.to_le_bytes());
    for _ in 0..4 {
        out.extend(8u16.to_le_bytes());
    }
    out.extend(72u32.to_le_bytes());
    out.extend(1u32.to_le_bytes());
    let from = out.len();
    out.resize(from + size, 0);
    (out, from)
}

/// 微软 BITMAPINFOHEADER、BITMAPV5HEADER 和 TIFF 6.0。常用的 BGR、BGRX、BGRA
/// 可以逐行换成 RGB 或 RGBA，直接填 TIFF，免去一整张解码后的像素。
pub fn dib_to_tiff(data: &[u8]) -> Option<Vec<u8>> {
    let dib = read_dib(data)?;
    let Dib { info, ref decoder, image, mask } = dib;
    if info.bpp != 24 && !(decoder.is_bgra() && matches!(mask, 0 | 0xff00_0000)) {
        return Some(to_tiff(&decode_dib(dib)));
    }
    // 和整张解码一样，高字节全零或全满都交 RGB。32 位每行正好排满，没有填充字节。
    let alpha = mask != 0 && {
        let pixels = image.as_chunks::<4>().0;
        pixels.iter().any(|p| p[3] != 0) && pixels.iter().any(|p| p[3] != 255)
    };
    let width = info.width as usize;
    let (mut out, from) = tiff_buffer(info.width as u32, info.height as u32, width * info.height as usize, alpha);
    let stride = info.stride();
    let rows = out[from..].chunks_exact_mut(width * if alpha { 4 } else { 3 });
    for (y, dest) in (0..info.height).zip(rows) {
        let src = &image[info.line(y) as usize * stride..][..stride];
        if info.bpp == 24 {
            // 行尾补到四字节，按目标宽度停，三个填充字节也不能算一个点。
            for (to, &[b, g, r]) in dest.as_chunks_mut::<3>().0.iter_mut().zip(src.as_chunks::<3>().0) {
                *to = [r, g, b];
            }
        } else {
            write_bgra(dest, src.as_chunks::<4>().0.iter().copied(), alpha);
        }
    }
    Some(out)
}

/// 已经解码的图换成同一种 TIFF。
pub fn to_tiff(picture: &Picture) -> Vec<u8> {
    let (mut out, from) = tiff_buffer(picture.width, picture.height, picture.pixels.len(), picture.alpha);
    write_bgra(&mut out[from..], picture.pixels.iter().map(|pixel| pixel.to_le_bytes()), picture.alpha);
    out
}

// TIFF 6.0：不透明图每点只写三个字节。两种分开写，免得每点都要问有没有透明。
fn write_bgra(dest: &mut [u8], points: impl Iterator<Item = [u8; 4]>, alpha: bool) {
    if alpha {
        dest.as_chunks_mut::<4>().0.iter_mut().zip(points).for_each(|(to, [b, g, r, a])| *to = [r, g, b, a]);
    } else {
        dest.as_chunks_mut::<3>().0.iter_mut().zip(points).for_each(|(to, [b, g, r, _])| *to = [r, g, b]);
    }
}

/// 从下往上的 32 位像素
fn bottom_up(picture: &Picture, out: &mut Vec<u8>, pixel: impl Fn(u32) -> u32) {
    for line in picture.pixels.chunks_exact((picture.width as usize).max(1)).rev() {
        out.extend(line.iter().flat_map(|&p| pixel(p).to_le_bytes()));
    }
}

/// CF_DIB 的字节：BITMAPINFOHEADER、32 位 BI_RGB、从下往上。BI_RGB 的 32 位没有透明这一说（文档：高字节不用），
/// 有透明的地方垫白底，不然不看透明的程序粘出来是黑的
pub fn to_dib(picture: &Picture) -> Vec<u8> {
    let mut out = Vec::with_capacity(40 + picture.pixels.len() * 4);
    out.extend(40u32.to_le_bytes());
    out.extend(picture.width.to_le_bytes());
    out.extend(picture.height.to_le_bytes());
    out.extend([1, 0, 32, 0]);
    out.extend(dib::BI_RGB.to_le_bytes());
    out.extend((picture.pixels.len() as u32 * 4).to_le_bytes());
    out.extend([0; 16]);
    let over_white = |p: u32| {
        let alpha = p >> 24;
        let one = |shift: u32| (((p >> shift & 0xff) * alpha + 0xff * (0xff - alpha) + 0x7f) / 0xff) << shift;
        one(0) | one(8) | one(16)
    };
    if picture.alpha {
        bottom_up(picture, &mut out, over_white);
    } else {
        bottom_up(picture, &mut out, |p| p & 0x00ff_ffff);
    }
    out
}

/// CF_DIBV5 的字节：BITMAPV5HEADER（124 个字节）、BI_BITFIELDS、带 alpha 的掩码、sRGB、从下往上
pub fn to_dib_v5(picture: &Picture) -> Vec<u8> {
    const HEAD: usize = 124;
    const LCS_SRGB: u32 = u32::from_be_bytes(*b"sRGB");
    const LCS_GM_IMAGES: u32 = 4;
    let mut head = [0u8; HEAD];
    let mut put = |at: usize, value: u32| head[at..at + 4].copy_from_slice(&value.to_le_bytes());
    put(0, HEAD as u32);
    put(4, picture.width);
    put(8, picture.height);
    put(12, 32 << 16 | 1);
    put(16, dib::BI_BITFIELDS);
    put(20, picture.pixels.len() as u32 * 4);
    for (i, mask) in [0x00ff_0000, 0x0000_ff00, 0x0000_00ff, 0xff00_0000].into_iter().enumerate() {
        put(40 + i * 4, mask);
    }
    // bV5CSType、bV5Intent
    put(56, LCS_SRGB);
    put(108, LCS_GM_IMAGES);
    let mut out = Vec::with_capacity(HEAD + picture.pixels.len() * 4);
    out.extend(head);
    let opaque = if picture.alpha { 0 } else { 0xff00_0000 };
    bottom_up(picture, &mut out, |p| p | opaque);
    out
}

/// 真 Windows 自己换出来的 CF_DIBV5，是 BI_BITFIELDS 的在 124 个字节的头后面又放一遍红绿蓝的掩码
/// （`Window/clip_bitmap` 的 v5 是 160 个字节；24 位 BI_RGB 的没有，`clip_dib` 的是 140）：程序照这个找点从哪开始。
/// 没放的补上；不是这样的、放过了的答 None
pub fn with_masks_again(data: &[u8]) -> Option<Vec<u8>> {
    const HEAD: usize = 124;
    let info = dib::Info::parse(data)?;
    if info.header_size as usize != HEAD
        || info.compression != dib::BI_BITFIELDS
        || data.len() != HEAD + info.image_size()
    {
        return None;
    }
    // bV5RedMask、bV5GreenMask、bV5BlueMask
    Some([&data[..HEAD], &data[40..52], &data[HEAD..]].concat())
}

/// CF_HDROP 里的一串路径
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Dropped {
    Wide(Vec<Vec<u16>>),
    /// fWide 是 0：ANSI 代码页的字节
    Ansi(Vec<Vec<u8>>),
}

/// 文档「DROPFILES」：偏移按字节算，fWide 是四字节的 BOOL。
fn drop_list(data: &[u8]) -> Option<(usize, bool, &[u8])> {
    let word = |at: usize| Some(u32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?));
    let (from, wide) = (word(0)? as usize, word(16)? != 0);
    Some((from, wide, data.get(from..)?))
}

/// 别的程序投来的名单，交给 DragQueryFile 以前补齐结尾。
///
/// 真 Windows（postdrop.c）不看名单完不完整，照样投到，DragQueryFile 就读过了界；这里在后面补上零，
/// 消息照到，读不出界。头不对的（文档「DROPFILES」：pFiles 是从块头数的字节）不收。
pub fn closed_drop(mut data: Vec<u8>) -> Option<Vec<u8>> {
    let (from, wide, list) = drop_list(&data)?;
    if from < 20 || data.len() as u64 > crate::remote::LARGEST {
        return None;
    }
    let closed = if wide {
        list.as_chunks::<2>().0.windows(2).any(|pair| pair == [[0; 2]; 2])
    } else {
        list.windows(2).any(|pair| pair == [0, 0])
    };
    if !closed {
        // 宽字符的块可能停在半个字上，多补一个
        data.extend([0; 5]);
    }
    Some(data)
}

/// 读 CF_HDROP（文档「DROPFILES」：路径从哪个字节起、POINT、fNC、fWide，后面一个个以 0 结尾、最后多一个 0）
pub fn from_drop(data: &[u8]) -> Option<Dropped> {
    let (_, wide, list) = drop_list(data)?;
    fn split<T: Copy + PartialEq + Default>(list: &[T]) -> Vec<Vec<T>> {
        list.split(|&c| c == T::default()).take_while(|name| !name.is_empty()).map(<[T]>::to_vec).collect()
    }
    Some(if wide {
        let units: Vec<u16> = list.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
        Dropped::Wide(split(&units))
    } else {
        Dropped::Ansi(split(list))
    })
}

/// 一串 Windows 路径换成 CF_HDROP
pub fn to_drop(paths: &[String]) -> Vec<u8> {
    let mut out = vec![0u8; 20];
    out[0] = 20;
    out[16] = 1;
    for path in paths {
        out.extend(path.encode_utf16().chain([0]).flat_map(u16::to_le_bytes));
    }
    out.extend([0, 0]);
    out
}

/// 原样放在 Mac 剪贴板上的 Windows 格式叫什么：预先定义的用号，注册的用名字（号每次开机都可能不一样，文档「RegisterClipboardFormatW」）
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RawName {
    Number(u32),
    Name(Vec<u16>),
    /// 自动有的，从 `from` 换（[`super::Source::Made`]）：没有内容，看见的程序自己换
    Made {
        format: u32,
        from: u32,
    },
}

const RAW_NUMBER: &str = "org.keainie.windows-format.number.";
/// 名字前面固定有个 n：点后面紧跟减号的，AppKit 说不是类型名，不收（「中文格式」「_x」「{GUID}」这些头一个字就要写成 `-xxxx`）
const RAW_NAME: &str = "org.keainie.windows-format.name.n";
const RAW_MADE: &str = "org.keainie.windows-format.made.";
/// 和上面的一起放：在别的底座程序放的上面加的，没清空，主人还是主人（[`super::Clipboard::is_theirs`]）
pub const RAW_ADDED: &str = "org.keainie.windows-format.added";

impl RawName {
    /// 类型名只用字母、数字、点、减号（苹果文档「Uniform Type Identifiers Overview」）；名字里的字母数字照写，别的写成 `-` 加四位十六进制
    pub fn to_type(&self) -> String {
        match self {
            RawName::Number(number) => format!("{RAW_NUMBER}{number}"),
            RawName::Made { format, from } => format!("{RAW_MADE}{format}.{from}"),
            RawName::Name(name) => {
                let mut out = RAW_NAME.to_string();
                for &unit in name {
                    match u8::try_from(unit) {
                        Ok(byte) if byte.is_ascii_alphanumeric() => out.push(char::from(byte)),
                        _ => out.push_str(&format!("-{unit:04x}")),
                    }
                }
                out
            }
        }
    }

    /// 不是我们放的、写坏了的答 None
    pub fn from_type(kind: &str) -> Option<RawName> {
        if let Some(number) = kind.strip_prefix(RAW_NUMBER) {
            return number.parse().ok().map(RawName::Number);
        }
        if let Some((format, from)) = kind.strip_prefix(RAW_MADE).and_then(|rest| rest.split_once('.')) {
            return Some(RawName::Made { format: format.parse().ok()?, from: from.parse().ok()? });
        }
        let mut rest = kind.strip_prefix(RAW_NAME)?.as_bytes();
        let mut name = Vec::new();
        while let [first, tail @ ..] = rest {
            if *first == b'-' {
                let digits = std::str::from_utf8(tail.get(..4)?).ok()?;
                name.push(u16::from_str_radix(digits, 16).ok()?);
                rest = &tail[4..];
            } else {
                name.push(u16::from(*first));
                rest = tail;
            }
        }
        (!name.is_empty()).then_some(RawName::Name(name))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wide(text: &str) -> Vec<u8> {
        text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect()
    }

    #[test]
    fn text_changes_its_line_ends() {
        assert_eq!(mac_text(&wide("一\r\n二\r三\n")), "一\n二\n三\n");
        assert_eq!(windows_text("一\n二\r\n三\r"), wide("一\r\n二\r\n三\r\n"));
        assert_eq!(windows_text("a\rb"), wide("a\r\nb"));
        assert_eq!(windows_text(""), [0, 0]);
        // 到第一个 0 为止；单数个字节、没有 0、不成对的代理都不会坏
        assert_eq!(mac_text(&[b'a', 0, 0, 0, b'b', 0]), "a");
        assert_eq!(mac_text(&[b'a', 0, b'b']), "a");
        assert_eq!(mac_text(&[0x3d, 0xd8]), "\u{fffd}");
        assert_eq!(windows_text("a\0b"), wide("a"));
        assert_eq!(windows_text("😀"), wide("😀"));
    }

    #[test]
    fn code_pages_follow_the_language() {
        assert_eq!((code_page(0x0804, false), code_page(0x0804, true)), (936, 936));
        assert_eq!(code_page(0x0404, false), 950);
        assert_eq!((code_page(0x0409, false), code_page(0x0409, true)), (1252, 437));
        assert_eq!((code_page(0x0407, false), code_page(0x0407, true)), (1252, 850));
        assert_eq!((code_page(0x0419, false), code_page(0x0411, false)), (1251, 932));
    }

    #[test]
    fn rtf_ends_at_the_outer_group() {
        for doc in [
            br"{\rtf1\ansi {\b \u23383?}\{\}\\}".as_slice(),
            b"{\\rtf1{\\pict\\bin4 \0}\\{}after}",
            b"{\\rtf1\\bin2}\0\\bin0 end}",
            br"{\rtf1\\bin33{abc}\binary}",
        ] {
            for len in 0..doc.len() {
                assert_eq!(mac_rtf(&doc[..len]), None, "{len}");
            }
            for tail in [b"".as_slice(), b"\r\n\0", b"more}\0", br"{\rtf1 another}"] {
                assert_eq!(mac_rtf(&[doc, tail].concat()), Some(doc));
            }
        }
    }

    #[test]
    fn rtf_large_binary_and_nested_groups() {
        // RTF 1.9.1 的 \binN 按字节计。256 种字节各出现 256 次，任意位置都可能是零。
        let mut data = br"{\rtf1".to_vec();
        data.extend([b'{'; 4096]);
        data.extend(br"\pict\bin65536 ");
        for _ in 0..256 {
            data.extend(0..=255);
        }
        data.extend([b'}'; 4096]);
        assert_eq!(mac_rtf(&data), None);
        data.extend(b"end}");
        assert_eq!(mac_rtf(&data), Some(data.as_slice()));
    }

    #[test]
    fn rtf_refuses_incomplete_binary() {
        for bad in [
            b"".as_slice(),
            b"{other}",
            b"{\\rtf1\0}",
            b"{\\rtf1\\\0}",
            br"{\rtf1\bin1 }",
            br"{\rtf1\bin-1 }",
            br"{\rtf1\bin }",
            br"{\rtf1\bin18446744073709551615 }",
            br"{\rtf1\bin18446744073709551616 }",
        ] {
            assert_eq!(mac_rtf(bad), None);
        }
    }

    #[test]
    fn html_keeps_its_offsets_right() {
        let made = windows_html("<p>中文</p>");
        let text = String::from_utf8(made.clone()).unwrap();
        assert_eq!(made.last(), Some(&0));
        let number = |key: &str| -> usize {
            text.lines().find_map(|l| l.strip_prefix(key)?.strip_prefix(':')?.parse().ok()).unwrap()
        };
        assert_eq!(&made[number("StartFragment")..number("EndFragment")], "<p>中文</p>".as_bytes());
        assert!(made[number("StartHTML")..].starts_with(b"<html>"));
        assert_eq!(number("EndHTML"), made.len() - 1);
        assert_eq!(
            mac_html(&made),
            "<meta charset=\"utf-8\"><html><body>\r\n<!--StartFragment--><p>中文</p><!--EndFragment-->\r\n</body></html>"
        );
        // 自己有 body 的：记号放在里面，外面的样式还在
        let page = "<HTML><style>p{}</style><BODY class=x><i>a</i></BODY></HTML>";
        let made = String::from_utf8(windows_html(page)).unwrap();
        assert!(made.contains("<BODY class=x><!--StartFragment--><i>a</i><!--EndFragment--></BODY>"), "{made}");
        // 已经有记号的不再加
        assert_eq!(windows_html(&made[made.find('<').unwrap()..]).len(), made.len());
    }

    #[test]
    fn html_with_a_wrong_head_is_still_read() {
        let fragment = "Version:0.9\r\nStartHTML:-1\r\nEndHTML:-1\r\nStartFragment:76\r\nEndFragment:79\r\n<b>xyz</b>";
        assert_eq!(fragment.find('<'), Some(73), "说明有多长");
        assert_eq!(mac_html(fragment.as_bytes()), "<meta charset=\"utf-8\">xyz");
        assert_eq!(mac_html(b"StartHTML:900\r\nEndHTML:9999\r\n<b>a</b>\0zz"), "<meta charset=\"utf-8\"><b>a</b>");
        assert_eq!(mac_html(b"StartHTML:9\r\nEndHTML:3\r\n<b>a"), "<meta charset=\"utf-8\"><b>a");
        // 正文里有 charset 这个词的、写着原来那个网页的编码的，照样先说是 UTF-8；说过的不再说
        assert_eq!(mac_html(b"<p>charset x</p>"), "<meta charset=\"utf-8\"><p>charset x</p>");
        assert_eq!(mac_html(b"<meta CHARSET=gbk>a"), "<meta charset=\"utf-8\"><meta CHARSET=gbk>a");
        assert_eq!(mac_html(b"<meta charset=\"utf-8\">a"), "<meta charset=\"utf-8\">a");
        assert_eq!(mac_html(b""), "<meta charset=\"utf-8\">");
        // 切在一个字中间也不坏
        mac_html("StartHTML:0000000040\r\nEndHTML:0000000041\r\n中".as_bytes());
    }

    fn two_by_two(alpha: bool) -> Picture {
        let top = if alpha { 0x8000_0000 } else { 0 };
        Picture { width: 2, height: 2, pixels: vec![top | 0xff0000, 0x00ff00, 0x0000ff, 0x123456], alpha }
    }

    #[test]
    fn pictures_go_to_dib_and_back() {
        let plain = two_by_two(false);
        assert_eq!(from_dib(&to_dib(&plain)), Some(plain.clone()));
        let back = from_dib(&to_dib_v5(&plain)).unwrap();
        assert!(!back.alpha, "整张不透明的不算有透明");
        assert!(back.pixels.iter().zip(&plain.pixels).all(|(a, b)| a & 0xffffff == b & 0xffffff));
        let clear = two_by_two(true);
        assert_eq!(from_dib(&to_dib_v5(&clear)), Some(clear.clone()));
        // 不认透明的那一份垫白底：一半透明的红是 FF7F7F，全透明的是白
        assert_eq!(from_dib(&to_dib(&clear)).unwrap().pixels, [0xff7f7f, 0xffffff, 0xffffff, 0xffffff]);
    }

    // 微软 BITMAPV4HEADER、BITMAPV5HEADER。宽三点，填到四字节边界的两个字节故意全置一。
    fn dib16(head: u32, height: i32, masks: [u32; 4], rows: &[[u16; 3]]) -> Vec<u8> {
        let mut data = vec![0; head as usize];
        for (at, value) in [(0, head), (4, 3), (8, height as u32), (12, 16 << 16 | 1), (16, dib::BI_BITFIELDS)] {
            data[at..at + 4].copy_from_slice(&value.to_le_bytes());
        }
        for (dest, mask) in data[40..56].as_chunks_mut::<4>().0.iter_mut().zip(masks) {
            dest.copy_from_slice(&mask.to_le_bytes());
        }
        for row in rows {
            data.extend(row.iter().flat_map(|p| p.to_le_bytes()));
            data.extend([0xff, 0xff]);
        }
        data
    }

    #[test]
    fn clipboard_bitfields_keep_alpha_for_every_pixel() {
        // 从上往下，最低四位是透明度。只要一行没按每点两字节取，后两点和下一行都对不上。
        let rows = [[0xf000, 0x0f08, 0x00ff], [0x1234, 0xabcd, 0xfff1]];
        let data = dib16(108, -2, [0xf000, 0x0f00, 0x00f0, 0x000f], &rows);
        let pixels = vec![0x00ff0000, 0x8800ff00, 0xff0000ff, 0x44112233, 0xddaabbcc, 0x11ffffff];
        assert_eq!(from_dib(&data), Some(Picture { width: 3, height: 2, pixels, alpha: true }));
        for len in 0..data.len() {
            assert_eq!(from_dib(&data[..len]), None, "{len}");
        }
        // 从下往上，最高一位是透明度。
        let bottom = [0x801f, 0x03e0, 0xfc00];
        let top = [0x7fff, 0x8000, 0xffff];
        let data = dib16(124, 2, [0x7c00, 0x03e0, 0x001f, 0x8000], &[bottom, top]);
        let pixels = vec![0x00ffffff, 0xff000000, 0xffffffff, 0xff0000ff, 0x0000ff00, 0xffff0000];
        let expected = Picture { width: 3, height: 2, pixels, alpha: true };
        assert_eq!(from_dib(&data), Some(expected.clone()));
        assert_eq!(with_masks_again(&data).as_deref().and_then(from_dib), Some(expected));
    }

    #[test]
    fn clipboard_bitfields_only_use_declared_alpha() -> Result<(), &'static str> {
        // BITMAPV5HEADER。16 位图里的透明度全是零仍是透明的，行尾填充值不算。
        let rows = [[0x0f00, 0x00f0, 0x000f]];
        let make = |a| dib16(124, 1, [0x0f00, 0x00f0, 0x000f, a], &rows);
        assert!(from_dib(&make(0xf000)).ok_or("读不了全透明图")?.alpha);
        for mask in [0, 0xff00, 0x5000, 0xff000000] {
            let image = from_dib(&make(mask)).ok_or("读不了颜色")?;
            assert!(!image.alpha);
            assert_eq!(image.pixels, [0xff0000, 0x00ff00, 0x0000ff]);
        }
        let mut rgb = make(0x8000);
        rgb[16] = 0; // BI_RGB，透明度掩码无效
        assert!(!from_dib(&rgb).ok_or("读不了 BI_RGB")?.alpha);
        // 32 位图沿用原来的全零兼容处理。
        let mut empty = two_by_two(true);
        empty.pixels.fill(0);
        assert!(!from_dib(&to_dib_v5(&empty)).ok_or("读不了 32 位图")?.alpha);
        Ok(())
    }

    #[test]
    fn clipboard_bitfields_do_not_mistake_slack_for_masks() {
        // 微软 GlobalSize：分到的内存可以比所要的大。多出来的字节不能把头三个点挤掉。
        let image = two_by_two(true);
        let mut data = to_dib_v5(&image);
        data.extend([0; 12]);
        assert_eq!(from_dib(&data), Some(image));
    }

    #[test]
    fn clipboard_bitfields_skip_the_whole_color_table() {
        // 微软 BITMAPINFOHEADER 的 biClrUsed。16 位的可选颜色表只供显示器选色，像素仍用掩码。
        let mut data = dib16(108, 1, [0xf800, 0x07e0, 0x001f, 0], &[[0xf800, 0x07e0, 0x001f]]);
        data[32..36].copy_from_slice(&257u32.to_le_bytes());
        data.splice(108..108, [0; 257 * 4]);
        let pixels = vec![0xff0000, 0x00ff00, 0x0000ff];
        assert_eq!(from_dib(&data), Some(Picture { width: 3, height: 1, pixels, alpha: false }));
        data.pop();
        assert_eq!(from_dib(&data), None);
    }

    #[test]
    fn broken_dibs_are_refused() {
        let good = to_dib(&two_by_two(false));
        for length in 0..good.len() {
            assert_eq!(from_dib(&good[..length]), None, "{length}");
        }
        let v5 = to_dib_v5(&two_by_two(true));
        for length in 0..v5.len() {
            assert_eq!(from_dib(&v5[..length]), None, "{length}");
        }
        // 颜色表说有 40 亿项的、宽高大得离谱的
        let mut wild = good.clone();
        wild[32..36].fill(0xff);
        assert_eq!(from_dib(&wild), None);
        let mut wild = good;
        wild[4..12].fill(0x7f);
        assert_eq!(from_dib(&wild), None);
    }

    /// `Window/clip_dib` 的那一张：24 位、从下往上，头一行在最后
    #[test]
    fn a_24_bit_dib_is_read_bottom_up() {
        let mut data = vec![0u8; 40];
        data[0] = 40;
        data[4] = 2;
        data[8] = 2;
        data[12] = 1;
        data[14] = 24;
        data.extend([1, 2, 3, 4, 5, 6, 0, 0, 7, 8, 9, 10, 11, 12, 0, 0]);
        assert_eq!(from_dib(&data).unwrap().pixels, [0x090807, 0x0c0b0a, 0x030201, 0x060504]);
    }

    #[test]
    fn device_bitmaps_are_read_top_down() {
        let head = |width: i32, height: i32, bpp: u16| {
            let mut b = vec![0u8; 32];
            b[4..8].copy_from_slice(&width.to_le_bytes());
            b[8..12].copy_from_slice(&height.to_le_bytes());
            b[18..20].copy_from_slice(&bpp.to_le_bytes());
            b
        };
        let mut b = head(1, 2, 32);
        b.extend([1, 2, 3, 0xff, 4, 5, 6, 0]);
        assert_eq!(from_bitmap(&b).unwrap().pixels, [0x030201, 0x060504]);
        let mut b = head(3, 1, 1);
        b.extend([0b1010_0000, 0]);
        assert_eq!(from_bitmap(&b).unwrap().pixels, [0xffffff, 0, 0xffffff]);
        let mut b = head(1, 1, 16);
        b.extend(0xf800u16.to_le_bytes());
        assert_eq!(from_bitmap(&b).unwrap().pixels, [0xff0000]);
        for bad in [head(1, 1, 32), head(-1, 1, 32), head(i32::MAX, i32::MIN, 32), head(1, 1, 7), Vec::new()] {
            assert_eq!(from_bitmap(&bad), None);
        }
        // 位数是 0 的（把字体当 CF_BITMAP 放的就是这样）、不认的，像素给够了也不要
        for bpp in [0, 2, 4, 8, 15, 48, 64, u16::MAX] {
            let mut bad = head(2, 2, bpp);
            bad.resize(1 << 16, 0);
            assert_eq!(from_bitmap(&bad), None, "{bpp}");
        }
    }

    #[test]
    fn a_tiff_says_where_its_pixels_are() {
        for (alpha, samples) in [(false, 3), (true, 4)] {
            let made = to_tiff(&two_by_two(alpha));
            let word = |at: usize| u32::from_le_bytes(made[at..at + 4].try_into().unwrap()) as usize;
            let fields = usize::from(u16::from_le_bytes([made[8], made[9]]));
            let value = |tag: u16| {
                (0..fields)
                    .map(|i| 10 + i * 12)
                    .find(|&at| made[at..at + 2] == tag.to_le_bytes())
                    .map(|at| word(at + 8))
                    .unwrap()
            };
            assert_eq!((value(256), value(257), value(277)), (2, 2, samples));
            assert_eq!(value(273) + value(279), made.len());
            assert_eq!(made[value(273)..][..3], [0xff, 0, 0]);
            assert_eq!(word(10 + fields * 12), 0, "只有一个目录");
            assert_eq!(made[value(258)..][..samples * 2], [8, 0].repeat(samples));
            assert_eq!((word(value(282)), word(value(282) + 4)), (72, 1));
        }
    }

    #[test]
    fn dropped_files_are_a_list() {
        let paths = ["Z:\\图\\a b.txt".to_string(), "C:\\x".into()];
        let made = to_drop(&paths);
        let wide = paths.iter().map(|p| p.encode_utf16().collect()).collect();
        assert_eq!(from_drop(&made), Some(Dropped::Wide(wide)));
        let mut ansi = vec![0u8; 20];
        ansi[0] = 20;
        ansi.extend(b"C:\\a\0D:\\b\0\0junk");
        assert_eq!(from_drop(&ansi), Some(Dropped::Ansi(vec![b"C:\\a".to_vec(), b"D:\\b".to_vec()])));
        // 从哪起写得比整块还远、整块不够一个头、没有结尾的 0
        ansi[0..4].fill(0xff);
        assert_eq!(from_drop(&ansi), None);
        assert_eq!(from_drop(&made[..19]), None);
        assert_eq!(from_drop(&made[..24]), Some(Dropped::Wide(vec!["Z:".encode_utf16().collect()])));
    }

    #[test]
    fn a_list_from_elsewhere_is_closed_before_anyone_reads_it() {
        let names = [r"C:\一".to_string(), r"D:\b".to_string()];
        let wide = to_drop(&names);
        assert_eq!(closed_drop(wide.clone()).as_deref(), Some(&wide[..]));
        for end in 0..wide.len() {
            let Some(closed) = closed_drop(wide[..end].to_vec()) else {
                assert!(end < 20, "{end}");
                continue;
            };
            assert_eq!(closed_drop(closed.clone()).as_deref(), Some(&closed[..]), "{end}");
        }
        for offset in [0, 19, wide.len() as u32 + 1, u32::MAX] {
            let mut bad = wide.clone();
            bad[..4].copy_from_slice(&offset.to_le_bytes());
            assert_eq!(closed_drop(bad), None, "{offset}");
        }
        assert_eq!(closed_drop(vec![0; crate::remote::LARGEST as usize + 1]), None);
    }

    #[test]
    fn raw_formats_have_names_mac_accepts() {
        for name in [
            RawName::Number(17),
            RawName::Name("HTML Format".encode_utf16().collect()),
            RawName::Name(vec![0x4e2d, 0x2e]),
            RawName::Name("_x".encode_utf16().collect()),
            RawName::Made { format: 13, from: 1 },
        ] {
            let kind = name.to_type();
            assert!(kind.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-'), "{kind}");
            assert!(!kind.contains(".-"), "AppKit 不收：{kind}");
            assert_eq!(RawName::from_type(&kind), Some(name));
        }
        assert_eq!(RawName::Name("A b".encode_utf16().collect()).to_type(), "org.keainie.windows-format.name.nA-0020b");
        for bad in [
            "public.html",
            RAW_NAME,
            "org.keainie.windows-format.name.na-00",
            "org.keainie.windows-format.name.n-zzzz",
            "org.keainie.windows-format.number.x",
            "org.keainie.windows-format.made.13",
            "org.keainie.windows-format.made.13.x",
        ] {
            assert_eq!(RawName::from_type(bad), None, "{bad}");
        }
    }

    /// Window/clip_bitmap 的 v5（3 乘 2、32 位的是 160 个字节）、clip_dib 的 v5（2 乘 2、24 位 BI_RGB 的是 140）
    #[test]
    fn masks_are_put_again_after_a_v5_head() {
        let picture = Picture { width: 3, height: 2, pixels: vec![0xff10_2030; 6], alpha: false };
        let plain = to_dib_v5(&picture);
        assert_eq!(plain.len(), 148);
        let again = with_masks_again(&plain).unwrap();
        assert_eq!(again.len(), 160);
        assert_eq!(again[124..136], plain[40..52]);
        assert_eq!(from_dib(&again), from_dib(&plain));
        assert_eq!(with_masks_again(&again), None, "放过了");
        let mut rgb = plain[..124].to_vec();
        (rgb[14], rgb[16]) = (24, 0);
        rgb.extend([0; 24]);
        assert_eq!(with_masks_again(&rgb), None);
        assert_eq!(with_masks_again(&to_dib(&picture)), None);
        assert_eq!(with_masks_again(&plain[..100]), None);
    }
}

#[cfg(test)]
mod tiff_tests;
