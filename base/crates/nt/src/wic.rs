// SPDX-License-Identifier: MIT
//! 图像组件（WIC）在注册表里的登记。
//!
//! 文档「WIC Registry Entries」：解码器、编码器、像素格式转换器、元数据读写器、像素格式各有一个类别，
//! `HKCR\CLSID\{类别}\Instance\{组件}` 列着有哪些，`HKCR\CLSID\{组件}` 写着它认哪种文件、用哪些像素格式。
//! 借来的 windowscodecs.dll 照登记找组件，没有登记就什么图也读不了、一张位图也建不出来
//! （`IWICImagingFactory::CreateBitmap` 答 E_FAIL，GDI+ 读不了 PNG）。它登记自己靠的是 `DllRegisterServer` 里的代码，
//! 像素格式比真 Windows 少几十种（48 位、64 位、多通道的都建不出来），所以在这里先登记一遍，再叫它自己登记：
//! 两边都有的留它写的（只有十来个格式的名字和真 Windows 差几个字）。
//!
//! 写什么照真 Windows 的组件自己说的（`IWICBitmapCodecInfo` 这些接口的回答，`tools/nt-answers/wic.c` 的 info，
//! 表是 `wic.tsv`），只登记借来的 dll 里真有的组件。真 Windows 自带的那些不经过注册表，那里只看得到另外装的
//! （`Reg/*`）：程序去翻注册表会比真的多看见几个，这是有意的。

use crate::registrar::{Data, Root, Step};
use std::collections::HashMap;

const TABLE: &str = include_str!("wic.tsv");

/// 各类别的 CATID（公开头文件 wincodecsdk.h）
fn category(kind: &str) -> Option<&'static str> {
    Some(match kind {
        "decoder" => "{7ED96837-96F0-4812-B211-F13C24117ED3}",
        "encoder" => "{AC757296-3522-4E11-9862-C17BE5A1767E}",
        "converter" => "{7835EAE8-BF14-49D1-93CE-533A407B2248}",
        "pixel" => "{2B46E70F-CDA7-473E-89F6-DC9630A2390B}",
        "reader" => "{05AF94D8-7174-4CD2-BE4A-4124B80EE4B8}",
        "writer" => "{ABE3B9A4-257D-4B97-BD1A-294AF496222E}",
        _ => return None,
    })
}

/// 微软自己的组件报的 GUID_VendorMicrosoft（公开头文件 wincodec.h，真 Windows 的 `Wic/*` 都答它）
const VENDOR: &str = "{F0E749CA-EDEF-4589-A73A-EE0E626A2A2B}";

/// 登记图像组件的一步步；表里有一行看不懂就是 `None`
pub fn steps() -> Option<Vec<Step>> {
    let mut out = Out { steps: Vec::new(), formats: HashMap::new() };
    for line in TABLE.lines().filter(|line| !line.starts_with('#')) {
        out.line(&line.split('\t').collect::<Vec<_>>())?;
    }
    Some(out.steps)
}

/// 这张表的指纹（FNV-1a，编的时候算好）：存着的种子按它认是不是这一版做的
pub const FINGERPRINT: u64 = {
    let (bytes, mut hash, mut at) = (TABLE.as_bytes(), 0xcbf2_9ce4_8422_2325u64, 0);
    while at < bytes.len() {
        hash = (hash ^ bytes[at] as u64).wrapping_mul(0x0100_0000_01b3);
        at += 1;
    }
    hash
};

struct Out {
    steps: Vec<Step>,
    /// 像素格式的名字（wincodec.h 里 `GUID_WICPixelFormat` 后面那段）→ GUID，表里排在前面
    formats: HashMap<String, String>,
}

impl Out {
    fn key(&mut self, path: &[&str]) {
        let path = std::iter::once("CLSID").chain(path.iter().copied()).map(str::to_string).collect();
        self.steps.push(Step::Key { root: Root::ClassesRoot, path, replace: false, default: None });
    }

    fn value(&mut self, path: &[&str], name: &str, data: Data) {
        let path = std::iter::once("CLSID").chain(path.iter().copied()).map(str::to_string).collect();
        self.steps.push(Step::Value { root: Root::ClassesRoot, path, name: name.into(), data });
    }

    fn text(&mut self, path: &[&str], name: &str, text: &str) {
        self.value(path, name, Data::Text(text.into()));
    }

    fn number(&mut self, path: &[&str], name: &str, number: u32) {
        self.value(path, name, Data::Number(number));
    }

    fn line(&mut self, cells: &[&str]) -> Option<()> {
        let [kind, clsid, rest @ ..] = cells else { return None };
        let clsid = clsid.to_uppercase();
        let name = *if *kind == "pixel" { rest.get(1) } else { rest.first() }?;
        let instance = [category(kind)?, "Instance", &clsid];
        self.text(&instance, "CLSID", &clsid);
        self.text(&instance, "FriendlyName", name);
        let me = [clsid.as_str()];
        self.text(&me, "FriendlyName", name);
        self.text(&me, "Author", "Microsoft");
        self.text(&me, "Vendor", VENDOR);
        if *kind != "pixel" {
            self.text(&me, "Version", "1.0.0.0");
            self.text(&me, "SpecVersion", "1.0.0.0");
        }
        match (*kind, rest) {
            ("pixel", [short, _, bits, channels, numeric, transparent, masks]) => {
                self.formats.insert(short.to_string(), clsid.clone());
                self.number(&me, "BitLength", bits.parse().ok()?);
                self.number(&me, "ChannelCount", channels.parse().ok()?);
                self.number(&me, "NumericRepresentation", numeric.parse().ok()?);
                self.number(&me, "SupportsTransparency", transparent.parse().ok()?);
                for (i, mask) in masks.split(',').filter(|m| !m.is_empty()).enumerate() {
                    self.value(&[&clsid, "ChannelMasks"], &i.to_string(), Data::Bytes(bytes(mask)?));
                }
            }
            ("decoder" | "encoder", [_, container, extensions, mimes, formats, patterns]) => {
                self.text(&me, "ContainerFormat", &container.to_uppercase());
                self.text(&me, "FileExtensions", extensions);
                self.text(&me, "MimeTypes", mimes);
                self.formats(&clsid, "Formats", formats)?;
                for (i, pattern) in patterns.split(',').filter(|p| !p.is_empty()).enumerate() {
                    let Pattern { at, bytes, mask, .. } = Pattern::read(pattern)?;
                    let path = [&clsid, "Patterns", &i.to_string()];
                    self.number(&path, "Position", at);
                    self.number(&path, "Length", bytes.len() as u32);
                    self.value(&path, "Pattern", Data::Bytes(bytes));
                    self.value(&path, "Mask", Data::Bytes(mask));
                }
            }
            ("converter", [_, formats]) => self.formats(&clsid, "PixelFormats", formats)?,
            ("reader" | "writer", [_, metadata, does, containers]) => {
                self.text(&me, "MetadataFormat", &metadata.to_uppercase());
                for (name, yes) in
                    ["RequiresFullStream", "SupportsPadding", "RequiresFixedSize"].iter().zip(does.chars())
                {
                    self.number(&me, name, u32::from(yes == '1'));
                }
                for container in containers.split(' ').filter(|c| !c.is_empty()) {
                    let (guid, patterns) = container.split_once('=')?;
                    let guid = guid.to_uppercase();
                    self.key(&[&clsid, "Containers", &guid]);
                    for (i, pattern) in patterns.split(',').filter(|p| !p.is_empty()).enumerate() {
                        let Pattern { at, bytes, mask, data } = Pattern::read(pattern)?;
                        let path = [&clsid, "Containers", &guid, &i.to_string()];
                        self.number(&path, "Position", at);
                        self.value(&path, "Pattern", Data::Bytes(bytes));
                        self.value(&path, "Mask", Data::Bytes(mask));
                        // −1（没有另外说从哪读）就不写：文档说不写的当 0，从特征的开头读
                        if let Ok(data) = u32::try_from(data) {
                            self.number(&path, "DataOffset", data);
                        }
                    }
                }
            }
            _ => return None,
        }
        Some(())
    }

    fn formats(&mut self, clsid: &str, key: &str, names: &str) -> Option<()> {
        for name in names.split(',').filter(|n| !n.is_empty()) {
            let format = self.formats.get(name)?.clone();
            self.key(&[clsid, key, &format]);
        }
        Some(())
    }
}

/// 认文件的特征：`在哪:字节/掩码[:正文从哪读]`
struct Pattern {
    at: u32,
    bytes: Vec<u8>,
    mask: Vec<u8>,
    data: i64,
}

impl Pattern {
    fn read(text: &str) -> Option<Pattern> {
        let mut parts = text.split(':');
        let at = parts.next()?.parse().ok()?;
        let (pattern, mask) = parts.next()?.split_once('/')?;
        let data = parts.next().map_or(Some(0), |t| t.parse().ok())?;
        let (pattern, mask) = (bytes(pattern)?, bytes(mask)?);
        (pattern.len() == mask.len()).then_some(Pattern { at, bytes: pattern, mask, data })
    }
}

fn bytes(hex: &str) -> Option<Vec<u8>> {
    (0..hex.len()).step_by(2).map(|i| u8::from_str_radix(hex.get(i..i + 2)?, 16).ok()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn value<'a>(steps: &'a [Step], path: &[&str], name: &str) -> Option<&'a Data> {
        steps.iter().rev().find_map(|step| match step {
            Step::Value { path: p, name: n, data, .. } if n == name && p[1..] == *path => Some(data),
            _ => None,
        })
    }

    /// 表的每一行都看得懂；PNG 解码器认的开头、类型、格式照真 Windows 的 `Wic/decoder_{389ea17b-…}`，
    /// 32bppBGRA 照 `Wic/format_32bppBGRA`
    #[test]
    fn the_png_decoder_and_the_pixel_formats_are_registered() {
        let steps = steps().unwrap();
        let png = "{389EA17B-5078-4CDE-B6EF-25C15175C751}";
        let bgra = "{6FDDC324-4E03-4BFE-B185-3D77768DC90F}";
        let listed = ["{7ED96837-96F0-4812-B211-F13C24117ED3}", "Instance", png];
        assert_eq!(value(&steps, &listed, "CLSID"), Some(&Data::Text(png.into())));
        assert_eq!(value(&steps, &[png], "FileExtensions"), Some(&Data::Text(".png".into())));
        assert_eq!(value(&steps, &[png], "MimeTypes"), Some(&Data::Text("image/png".into())));
        let start = value(&steps, &[png, "Patterns", "0"], "Pattern");
        assert_eq!(start, Some(&Data::Bytes(b"\x89PNG\r\n\x1a\n".to_vec())));
        assert_eq!(value(&steps, &[png, "Patterns", "0"], "Length"), Some(&Data::Number(8)));
        let key = ["CLSID", png, "Formats", bgra].map(str::to_string);
        assert!(steps.iter().any(|s| matches!(s, Step::Key { path, .. } if *path == key)));
        for (name, number) in [("BitLength", 32), ("ChannelCount", 4), ("SupportsTransparency", 1)] {
            assert_eq!(value(&steps, &[bgra], name), Some(&Data::Number(number)), "{name}");
        }
        assert_eq!(value(&steps, &[bgra, "ChannelMasks"], "3"), Some(&Data::Bytes(vec![0, 0, 0, 0xff])));
    }

    /// EXIF 读法：从特征开头读的不写 DataOffset，App1 的正文在第 4 个字节
    #[test]
    fn metadata_readers_say_where_the_data_starts() {
        let steps = steps().unwrap();
        let (exif, ifd) = ("{D9403860-297F-4A49-BF9B-77898150A442}", "{537396C6-2D8A-4BB6-9BF8-2F0A8E2A3ADF}");
        assert_eq!(value(&steps, &[exif, "Containers", ifd, "0"], "DataOffset"), None);
        assert!(value(&steps, &[exif, "Containers", ifd, "0"], "Pattern").is_some());
        let (app1, jpeg) = ("{DDE33513-774E-4BCD-AE79-02F4ADFE62FC}", "{19E4A5AA-5662-4FC5-A0C0-1758028E1057}");
        assert_eq!(value(&steps, &[app1, "Containers", jpeg, "0"], "DataOffset"), Some(&Data::Number(4)));
    }
}
