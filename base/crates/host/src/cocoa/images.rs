// SPDX-License-Identifier: LGPL-2.1-or-later
//! 用 Mac 自己的 ImageIO（公开的 `CGImageSource.h`）读图：WebP、HEIC、AVIF、JPEG XL 这些借来的图像组件不会的。
//! 像素照文件里的交，不换颜色，带着色彩配置一起给；和 Windows 的解码器一样由程序自己去换。

use super::pasteboard::{find, orientation, own, source, upright, Owned};
use super::Id;
use std::ffi::c_void;
use std::mem::transmute;

/// 一帧的样子
pub(crate) struct Shown {
    pub frames: u32,
    pub width: u32,
    pub height: u32,
    pub alpha: bool,
    /// 色彩配置多长，没有是 0
    pub profile: u32,
    image: Owned,
}

type Size = unsafe extern "C" fn(Id) -> usize;
type Bits = unsafe extern "C" fn(Id) -> u32;
type Of = unsafe extern "C" fn(Id) -> Id;

/// 问一个数（`CGImageGet*`）
unsafe fn size(name: &std::ffi::CStr, image: Id) -> Option<usize> {
    Some(transmute::<*mut c_void, Size>(find(name)?)(image))
}

/// CFData 里的字节，抄出来
unsafe fn copied(data: Id) -> Option<Vec<u8>> {
    let length = size(c"CFDataGetLength", data)?;
    let bytes = transmute::<*mut c_void, unsafe extern "C" fn(Id) -> *const u8>(find(c"CFDataGetBytePtr")?)(data);
    (!bytes.is_null()).then(|| std::slice::from_raw_parts(bytes, length).to_vec())
}

/// 文件里带的色彩配置。没带的 ImageIO 说是 sRGB，Windows 说一份也没有，所以平常的 sRGB 不算
unsafe fn profile_of(image: Id) -> Option<Vec<u8>> {
    let space = transmute::<*mut c_void, Of>(find(c"CGImageGetColorSpace")?)(image);
    if space.is_null() {
        return None;
    }
    if let Some(name) = own(transmute::<*mut c_void, Of>(find(c"CGColorSpaceCopyName")?)(space)) {
        let usual = *find(c"kCGColorSpaceSRGB")?.cast::<Id>();
        let same = transmute::<*mut c_void, unsafe extern "C" fn(Id, Id) -> u8>(find(c"CFEqual")?);
        if same(name.0, usual) != 0 {
            return None;
        }
    }
    copied(own(transmute::<*mut c_void, Of>(find(c"CGColorSpaceCopyICCData")?)(space))?.0)
}

/// 第 `frame` 帧。`turn`：文件里说要转的，先摆正（HEIF 的规格里转向是解码的一部分）
pub(crate) fn open(bytes: &[u8], frame: u32, turn: bool) -> Option<Shown> {
    // 安全：函数照 CGImageSource.h、CGImage.h 的样子取，Create、Copy 来的都用 Owned 放；source 活到这里结束，
    // CGImage 自己留着要用的数据
    unsafe {
        let source = source(bytes)?;
        let frames = size(c"CGImageSourceGetCount", source.0)?;
        if frame as usize >= frames {
            return None;
        }
        let at = transmute::<*mut c_void, unsafe extern "C" fn(Id, usize, Id) -> Id>(find(
            c"CGImageSourceCreateImageAtIndex",
        )?);
        let mut image = own(at(source.0, frame as usize, std::ptr::null_mut()))?;
        let both = |image: Id| Some((size(c"CGImageGetWidth", image)?, size(c"CGImageGetHeight", image)?));
        let (mut w, mut h) = both(image.0)?;
        w.checked_mul(h).filter(|n| (1..=1 << 28).contains(n))?;
        if turn && frame == 0 && matches!(orientation(source.0), Some(2..=8)) {
            image = upright(source.0, w.max(h))?;
            (w, h) = both(image.0)?;
        }
        // kCGImageAlphaNone、NoneSkipLast、NoneSkipFirst 是 0、5、6
        let kind = transmute::<*mut c_void, Bits>(find(c"CGImageGetAlphaInfo")?)(image.0);
        Some(Shown {
            frames: frames as u32,
            width: w as u32,
            height: h as u32,
            alpha: !matches!(kind, 0 | 5 | 6),
            profile: profile_of(image.0).map_or(0, |p| p.len() as u32),
            image,
        })
    }
}

impl Shown {
    pub(crate) fn profile(&self) -> Option<Vec<u8>> {
        // 安全：image 是自己留着的
        unsafe { profile_of(self.image.0) }
    }

    /// 每点 R、G、B、A 四个字节，没乘过透明度
    pub(crate) fn pixels(&self) -> Option<Vec<u8>> {
        let (w, h) = (self.width as usize, self.height as usize);
        let image = self.image.0;
        // 安全：同 open；CGDataProviderCopyData 给的长度先对过行长和行数再取
        unsafe {
            let bits = |name| size(name, image);
            let info = transmute::<*mut c_void, Bits>(find(c"CGImageGetBitmapInfo")?)(image);
            let (each, all, row) = (
                bits(c"CGImageGetBitsPerComponent")?,
                bits(c"CGImageGetBitsPerPixel")?,
                bits(c"CGImageGetBytesPerRow")?,
            );
            // 八位的 RGB、RGBX、RGBA 照字节的次序排着（低五位是透明度放哪，别的位是 0）：原样抄
            let plain = each == 8 && matches!((all, info), (24, 0) | (32, 3) | (32, 5));
            if plain && row >= w * all / 8 {
                let provider = transmute::<*mut c_void, Of>(find(c"CGImageGetDataProvider")?)(image);
                let data = own(transmute::<*mut c_void, Of>(find(c"CGDataProviderCopyData")?)(provider))?;
                let length = size(c"CFDataGetLength", data.0)?;
                let bytes =
                    transmute::<*mut c_void, unsafe extern "C" fn(Id) -> *const u8>(find(c"CFDataGetBytePtr")?)(data.0);
                if !bytes.is_null() && length >= row * (h - 1) + w * all / 8 {
                    let bytes = std::slice::from_raw_parts(bytes, length);
                    let mut out = Vec::with_capacity(w * h * 4);
                    for line in bytes.chunks(row).take(h) {
                        match (all, info) {
                            (32, 3) => out.extend_from_slice(&line[..w * 4]),
                            _ => line[..w * all / 8]
                                .chunks_exact(all / 8)
                                .for_each(|p| out.extend_from_slice(&[p[0], p[1], p[2], 0xff])),
                        }
                    }
                    return Some(out);
                }
            }
            self.drawn(w, h)
        }
    }

    /// 别的排法（十位的、灰的、转过的）画到一块八位的画布上，颜色空间用图自己的
    unsafe fn drawn(&self, w: usize, h: usize) -> Option<Vec<u8>> {
        type Make = unsafe extern "C" fn(*mut c_void, usize, usize, usize, usize, Id, u32) -> Id;
        #[repr(C)]
        struct Rect([f64; 4]);
        let space = transmute::<*mut c_void, Of>(find(c"CGImageGetColorSpace")?)(self.image.0);
        let make = transmute::<*mut c_void, Make>(find(c"CGBitmapContextCreate")?);
        let mut out = vec![0u8; w * h * 4];
        // kCGImageAlphaPremultipliedLast。不是 RGB 的颜色空间建不成，换成这里平常用的那个
        let context = own(make(out.as_mut_ptr().cast(), w, h, 8, w * 4, space, 1))
            .or_else(|| own(make(out.as_mut_ptr().cast(), w, h, 8, w * 4, super::graphics()?.space as Id, 1)))?;
        let draw = transmute::<*mut c_void, unsafe extern "C" fn(Id, Rect, Id)>(find(c"CGContextDrawImage")?);
        draw(context.0, Rect([0.0, 0.0, w as f64, h as f64]), self.image.0);
        drop(context);
        for p in out.as_chunks_mut::<4>().0.iter_mut().filter(|p| p[3] != 0xff) {
            let a = u32::from(p[3]);
            for c in &mut p[..3] {
                *c = ((u32::from(*c) * 0xff + a / 2).checked_div(a).unwrap_or(0)).min(0xff) as u8;
            }
        }
        Some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 一个点的 WebP：有损没有透明度，无损有
    const LOSSY: &[u8] =
        b"RIFF\x22\0\0\0WEBPVP8 \x16\0\0\0\x30\x01\0\x9d\x01\x2a\x01\0\x01\0\x0e\xc0\xfe\x25\xa4\0\x03\x70\0\0\0\0";
    const LOSSLESS: &[u8] = b"RIFF\x1a\0\0\0WEBPVP8L\x0d\0\0\0\x2f\0\0\0\x10\x07\x10\x11\x11\x88\x88\xfe\x07\0";

    #[test]
    fn reads_what_windows_components_do_not() {
        let shown = open(LOSSY, 0, false).expect("有损");
        assert_eq!((shown.frames, shown.width, shown.height, shown.alpha), (1, 1, 1, false));
        assert_eq!(shown.pixels().unwrap(), [0x82, 0x82, 0x82, 0xff]);
        assert_eq!((shown.profile, shown.profile()), (0, None), "没带色彩配置");
        let shown = open(LOSSLESS, 0, false).expect("无损");
        assert!(shown.alpha);
        assert_eq!(shown.pixels().unwrap(), [0, 0, 0, 0]);
        assert!(open(LOSSY, 1, false).is_none(), "没有第二帧");
        assert!(open(&LOSSY[..20], 0, false).is_none() && open(b"", 0, false).is_none());
    }

    /// 转过的、画出来的那条路：一张横着放的 2×1 PNG 没有方向，照样子给
    #[test]
    fn a_drawn_picture_has_the_same_pixels() {
        let shown = open(LOSSY, 0, true).unwrap();
        // 安全：image 是 shown 留着的
        assert_eq!(unsafe { shown.drawn(1, 1) }.unwrap(), shown.pixels().unwrap());
    }
}
