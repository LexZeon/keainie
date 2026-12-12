// SPDX-License-Identifier: LGPL-2.1-or-later
//! 读 Windows 的 exe、dll（PE 格式），摆成装进内存以后的样子，改好重定位，查导出的函数。
//!
//! 依据：微软公开的 PE Format（learn.microsoft.com/windows/win32/debug/pe-format），下面引用的「文档」都指它。
//! 这里只处理字节，不碰真的内存映射，所以在哪种处理器上都能测。文件内容一律当成不可信的：坏文件只会得到错误，不会崩。

use std::fmt;

// 文件里的 32 位数先转成 usize 再相加，64 位下加不满，所以不逐处检查；32 位下会回绕，坏文件能绕过边界检查。底座只有 64 位
#[cfg(not(target_pointer_width = "64"))]
compile_error!("base-pe 只支持 64 位");

pub const MACHINE_I386: u16 = 0x14c;
pub const MACHINE_AMD64: u16 = 0x8664;

/// 数据目录的序号（文档「Optional Header Data Directories」）。
pub const DIR_EXPORT: usize = 0;
pub const DIR_IMPORT: usize = 1;
pub const DIR_RELOC: usize = 5;

const PAGE: u32 = 0x1000;
const SCN_EXECUTE: u32 = 0x2000_0000;
const SCN_READ: u32 = 0x4000_0000;
const SCN_WRITE: u32 = 0x8000_0000;
const FILE_RELOCS_STRIPPED: u16 = 1;
const DLL_DYNAMIC_BASE: u16 = 0x40;
const BAD_RELOCS: &str = "重定位表";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// 不是 PE 文件
    NotPe,
    /// 某个位置超出了文件或映像的范围
    Truncated(&'static str),
    /// 和文档说的规则对不上
    Invalid(&'static str),
    /// 文件没错，但这种情况底座还没做
    Unsupported(&'static str),
    /// 要换地方放，但链接时去掉了重定位信息
    RelocsStripped,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::NotPe => write!(f, "不是 Windows 的 exe 或 dll"),
            Error::Truncated(what) => write!(f, "文件不完整：{what}"),
            Error::Invalid(what) => write!(f, "文件内容不合规则：{what}"),
            Error::Unsupported(what) => write!(f, "还没做：{what}"),
            Error::RelocsStripped => write!(f, "首选地址不能用，文件里又没有重定位信息"),
        }
    }
}

impl std::error::Error for Error {}

type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Dir {
    pub rva: u32,
    pub size: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Section {
    pub name: [u8; 8],
    pub rva: u32,
    pub virtual_size: u32,
    pub file_offset: u32,
    pub file_size: u32,
    pub flags: u32,
}

impl Section {
    /// 在内存里占多大。VirtualSize 是 0 时按文件里的长度算（真 Windows 的 image_section_virtual_size_zero 题）。
    pub fn size_in_memory(&self) -> u32 {
        if self.virtual_size == 0 {
            self.file_size
        } else {
            self.virtual_size
        }
    }
    /// 同上，按整页算。`Image::parse` 已经确认它不超出映像。
    pub fn pages_in_memory(&self) -> u32 {
        page_up(self.size_in_memory()).unwrap_or(u32::MAX)
    }
    pub fn readable(&self) -> bool {
        self.flags & SCN_READ != 0
    }
    pub fn writable(&self) -> bool {
        self.flags & SCN_WRITE != 0
    }
    pub fn executable(&self) -> bool {
        self.flags & SCN_EXECUTE != 0
    }
}

/// 第一次映射以后的结果，决定底座返回什么。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Placement {
    /// 放在首选地址，不用改：返回成功
    AtPreferredBase,
    /// 放在别处，重定位和文件头里的 ImageBase 都改好了：返回成功
    Relocated,
    /// 放在别处，什么都没改：返回 40000003（STATUS_IMAGE_NOT_AT_BASE），由 ntdll.dll 决定怎么办
    NotRelocated,
}

/// 导出的东西：在这个映像里，或者转给别的 dll（「dll 名.函数名」）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Export {
    Rva(u32),
    Forward(String),
}

#[derive(Debug, Clone)]
pub struct Image<'a> {
    file: &'a [u8],
    pub machine: u16,
    /// PE32+（64 位）还是 PE32（32 位）
    pub is_64: bool,
    pub characteristics: u16,
    pub dll_characteristics: u16,
    pub entry_rva: u32,
    pub preferred_base: u64,
    /// 在内存里占多大：文件头的 SizeOfImage 按整页算
    pub size_of_image: u32,
    pub size_of_headers: u32,
    pub subsystem: u16,
    pub subsystem_version: (u16, u16),
    pub stack_reserve: u64,
    pub stack_commit: u64,
    pub dirs: [Dir; 16],
    pub sections: Vec<Section>,
    /// 文件头里 ImageBase 这一项的位置，装到别处时要跟着改
    base_field: usize,
}

fn bytes<const N: usize>(data: &[u8], at: usize, what: &'static str) -> Result<[u8; N]> {
    let end = at.checked_add(N).ok_or(Error::Truncated(what))?;
    data.get(at..end).and_then(|s| s.try_into().ok()).ok_or(Error::Truncated(what))
}
fn u16_at(data: &[u8], at: usize, what: &'static str) -> Result<u16> {
    bytes(data, at, what).map(u16::from_le_bytes)
}
fn u32_at(data: &[u8], at: usize, what: &'static str) -> Result<u32> {
    bytes(data, at, what).map(u32::from_le_bytes)
}
fn u64_at(data: &[u8], at: usize, what: &'static str) -> Result<u64> {
    bytes(data, at, what).map(u64::from_le_bytes)
}
fn page_up(n: u32) -> Option<u32> {
    n.checked_add(PAGE - 1).map(|n| n & !(PAGE - 1))
}

impl<'a> Image<'a> {
    pub fn parse(file: &'a [u8]) -> Result<Image<'a>> {
        // 文档「MS-DOS Stub」：0x3c 处是 PE 签名的位置
        if file.get(..2) != Some(b"MZ") {
            return Err(Error::NotPe);
        }
        let pe = u32_at(file, 0x3c, "DOS 头")? as usize;
        if bytes::<4>(file, pe, "PE 签名").map_err(|_| Error::NotPe)? != *b"PE\0\0" {
            return Err(Error::NotPe);
        }
        let coff = pe + 4;
        let machine = u16_at(file, coff, "COFF 头")?;
        let section_count = u16_at(file, coff + 2, "COFF 头")? as usize;
        let optional_size = u16_at(file, coff + 16, "COFF 头")? as usize;
        let characteristics = u16_at(file, coff + 18, "COFF 头")?;

        let opt = coff + 20;
        let is_64 = match u16_at(file, opt, "可选头")? {
            0x10b => false,
            0x20b => true,
            _ => return Err(Error::Invalid("可选头的类型")),
        };
        // PE32 和 PE32+ 从 ImageBase 开始位置不同（文档「Optional Header Windows-Specific Fields」）
        let what = "可选头";
        let word = |at: usize| if is_64 { u64_at(file, at, what) } else { u32_at(file, at, what).map(u64::from) };
        let base_field = opt + if is_64 { 24 } else { 28 };
        let (stack_at, count_at) = (opt + 72, opt + if is_64 { 108 } else { 92 });
        let pointer = if is_64 { 8 } else { 4 };
        let section_alignment = u32_at(file, opt + 32, what)?;
        let file_alignment = u32_at(file, opt + 36, what)?;
        // 文档说 SizeOfImage 必须是 SectionAlignment 的倍数，真 Windows 不是也能装（image_size_not_aligned 题）
        let size_of_image = page_up(u32_at(file, opt + 56, what)?).ok_or(Error::Invalid("SizeOfImage"))?;
        let size_of_headers = u32_at(file, opt + 60, what)?;

        if !file_alignment.is_power_of_two() || !section_alignment.is_power_of_two() {
            return Err(Error::Invalid("对齐大小不是 2 的幂"));
        }
        if section_alignment < PAGE {
            return Err(Error::Unsupported("节的对齐小于 4 KB"));
        }
        if size_of_image == 0 {
            return Err(Error::Invalid("SizeOfImage"));
        }

        let mut dirs = [Dir::default(); 16];
        let dir_count = (u32_at(file, count_at, what)? as usize).min(16);
        if count_at + 4 + dir_count * 8 > opt + optional_size {
            return Err(Error::Invalid("数据目录超出可选头"));
        }
        for (i, d) in dirs.iter_mut().take(dir_count).enumerate() {
            let at = count_at + 4 + i * 8;
            *d = Dir { rva: u32_at(file, at, "数据目录")?, size: u32_at(file, at + 4, "数据目录")? };
        }

        let table = opt + optional_size;
        let headers_end = table + section_count * 40;
        if headers_end > size_of_headers as usize || size_of_headers as usize > file.len() {
            return Err(Error::Invalid("SizeOfHeaders"));
        }
        let mut sections = Vec::with_capacity(section_count);
        // 文档「Section Table」：地址从小到大、一个挨一个，都按 SectionAlignment 对齐
        let mut next =
            size_of_headers.checked_next_multiple_of(section_alignment).ok_or(Error::Invalid("SizeOfHeaders"))?;
        for i in 0..section_count {
            let at = table + i * 40;
            let s = Section {
                name: bytes(file, at, "节表")?,
                virtual_size: u32_at(file, at + 8, "节表")?,
                rva: u32_at(file, at + 12, "节表")?,
                file_size: u32_at(file, at + 16, "节表")?,
                file_offset: u32_at(file, at + 20, "节表")?,
                flags: u32_at(file, at + 36, "节表")?,
            };
            if s.size_in_memory() == 0 {
                return Err(Error::Unsupported("空的节"));
            }
            // 中间空一页的，真 Windows 在 NtCreateSection 就拒绝（image_gap_between_sections 题）
            if s.rva != next {
                return Err(Error::Invalid("节的地址没有一个挨一个"));
            }
            let pages_end = s.rva.checked_add(s.size_in_memory()).and_then(page_up).filter(|e| *e <= size_of_image);
            next = pages_end
                .ok_or(Error::Invalid("节超出 SizeOfImage"))?
                .checked_next_multiple_of(section_alignment)
                .ok_or(Error::Invalid("节超出 SizeOfImage"))?;
            let end = (s.file_offset as usize).checked_add(s.file_size as usize);
            if s.file_size != 0 && end.is_none_or(|e| e > file.len()) {
                return Err(Error::Truncated("节的内容"));
            }
            sections.push(s);
        }

        Ok(Image {
            file,
            machine,
            is_64,
            characteristics,
            dll_characteristics: u16_at(file, opt + 70, what)?,
            entry_rva: u32_at(file, opt + 16, what)?,
            preferred_base: word(base_field)?,
            size_of_image,
            size_of_headers,
            subsystem: u16_at(file, opt + 68, what)?,
            subsystem_version: (u16_at(file, opt + 48, what)?, u16_at(file, opt + 50, what)?),
            stack_reserve: word(stack_at)?,
            stack_commit: word(stack_at + pointer)?,
            dirs,
            sections,
            base_field,
        })
    }

    /// 摆成第一次映射到 `base` 以后的样子，写进 `out`（长度正好是 `size_of_image`，内容要先清零）。
    ///
    /// 依据是真 Windows Server 2022、2025 的答案（tools/nt-answers 的 image_* 题，ADR 0122、0125）：不在首选地址时，只有带 DYNAMICBASE、
    /// 重定位表又合格的由系统改好；其他的一个字节都不改，映射照样成功。
    pub fn lay_out(&self, base: u64, out: &mut [u8]) -> Result<Placement> {
        self.copy_sections(out)?;
        if base == self.preferred_base {
            return Ok(Placement::AtPreferredBase);
        }
        if self.dll_characteristics & DLL_DYNAMIC_BASE == 0 {
            return Ok(Placement::NotRelocated);
        }
        match self.relocate(base, out) {
            Ok(()) => Ok(Placement::Relocated),
            // 没有重定位信息，或者表不合格：没有动过内容
            Err(Error::RelocsStripped | Error::Invalid(BAD_RELOCS)) => Ok(Placement::NotRelocated),
            Err(e) => Err(e),
        }
    }

    /// 同上，但不管有没有 DYNAMICBASE 都改好；没有重定位信息就报错。装 ntdll.dll 自己时用：没有别人替它改。
    pub fn lay_out_relocated(&self, base: u64, out: &mut [u8]) -> Result<()> {
        self.copy_sections(out)?;
        if base != self.preferred_base {
            self.relocate(base, out)?;
        }
        Ok(())
    }

    fn copy_sections(&self, out: &mut [u8]) -> Result<()> {
        if out.len() != self.size_of_image as usize {
            return Err(Error::Invalid("给的内存大小不是 SizeOfImage"));
        }
        let headers = self.size_of_headers as usize;
        out.get_mut(..headers).ok_or(Error::Invalid("SizeOfHeaders"))?.copy_from_slice(&self.file[..headers]);
        for s in &self.sections {
            // 文档：VirtualSize 比文件里的长，后面补零；文件里的因为按 FileAlignment 取整，可能比 VirtualSize 长。
            // 长出来的部分在同一页里的保留，和真 Windows 一样（tools/nt-answers 的 image_tail_after_virtual_size 题）。
            let room = page_up(s.size_in_memory()).ok_or(Error::Invalid("VirtualSize"))?;
            let n = s.file_size.min(room) as usize;
            let (from, to) = (s.file_offset as usize, s.rva as usize);
            let src =
                if n == 0 { &[][..] } else { self.file.get(from..from + n).ok_or(Error::Truncated("节的内容"))? };
            out.get_mut(to..to + n).ok_or(Error::Invalid("节超出 SizeOfImage"))?.copy_from_slice(src);
        }
        Ok(())
    }

    /// 改好重定位和文件头里的 ImageBase。出错时 `out` 一个字节都没改：先查完整张表，再动手。
    ///
    /// 文档「The .reloc Section」：每块管一页，4 字节页地址、4 字节块长度，后面每 2 字节一项（高 4 位是类型，低 12 位是页内位置）。
    /// 坏表怎么办照真 Windows 的 image_reloc_* 题（ADR 0126）。目录是空的也算合格，只改 ImageBase。
    fn relocate(&self, base: u64, out: &mut [u8]) -> Result<()> {
        if self.characteristics & FILE_RELOCS_STRIPPED != 0 {
            return Err(Error::RelocsStripped);
        }
        if !self.is_64 && base > u64::from(u32::MAX) {
            return Err(Error::Invalid("32 位映像放到了 4 GB 以上"));
        }
        let delta = base.wrapping_sub(self.preferred_base);
        let dir = self.dirs[DIR_RELOC];
        // 复制一份：坏文件的重定位可能正好指着表自己。表或者要改的位置超出映像时真 Windows 怎么办还没测，先当坏表
        let table =
            out.get(dir.rva as usize..dir.rva as usize + dir.size as usize).ok_or(Error::Invalid(BAD_RELOCS))?.to_vec();
        for_each_reloc(&table, |target, kind| match kind {
            0 => Ok(()), // ABSOLUTE：只用来凑 4 字节对齐
            3 if target + 4 <= out.len() => Ok(()),
            10 if target + 8 <= out.len() => Ok(()),
            1 | 2 | 4 | 5 | 7 | 8 | 9 => Err(Error::Unsupported("这种重定位类型")),
            _ => Err(Error::Invalid(BAD_RELOCS)),
        })?;
        for_each_reloc(&table, |target, kind| {
            match kind {
                3 => {
                    let v = u32_at(out, target, "重定位的位置")?.wrapping_add(delta as u32);
                    out[target..target + 4].copy_from_slice(&v.to_le_bytes());
                }
                10 => {
                    let v = u64_at(out, target, "重定位的位置")?.wrapping_add(delta);
                    out[target..target + 8].copy_from_slice(&v.to_le_bytes());
                }
                _ => {}
            }
            Ok(())
        })?;
        // 真 Windows 第一次映射时也改文件头里的 ImageBase（tools/nt-answers 的 image_first_view_header 题，ADR 0122）
        if self.is_64 {
            out[self.base_field..self.base_field + 8].copy_from_slice(&base.to_le_bytes());
        } else {
            out[self.base_field..self.base_field + 4].copy_from_slice(&(base as u32).to_le_bytes());
        }
        Ok(())
    }

    /// 有没有要从别的 dll 导入的东西。文档「Import Directory Table」：每项 20 字节，全是 0 的一项是结尾；
    /// 工具链可能留一张只有结尾的空表。
    pub fn has_imports(&self, image: &[u8]) -> Result<bool> {
        let dir = self.dirs[DIR_IMPORT];
        Ok(dir.size != 0 && bytes::<20>(image, dir.rva as usize, "导入表")? != [0; 20])
    }

    /// 在摆好的映像里按名字找导出。文档「Export Name Pointer Table」：名字按字节从小到大排好，可以二分查找。
    pub fn export(&self, image: &[u8], name: &str) -> Result<Option<Export>> {
        let dir = self.dirs[DIR_EXPORT];
        if dir.size == 0 {
            return Ok(None);
        }
        let (d, what) = (dir.rva as usize, "导出表");
        let functions = u32_at(image, d + 20, what)? as usize;
        let names = u32_at(image, d + 24, what)? as usize;
        let function_table = u32_at(image, d + 28, what)? as usize;
        let name_table = u32_at(image, d + 32, what)? as usize;
        let ordinal_table = u32_at(image, d + 36, what)? as usize;
        let (mut lo, mut hi) = (0, names);
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            let here = c_str(image, u32_at(image, name_table + mid * 4, what)? as usize)?;
            match here.cmp(name.as_bytes()) {
                std::cmp::Ordering::Less => lo = mid + 1,
                std::cmp::Ordering::Greater => hi = mid,
                std::cmp::Ordering::Equal => {
                    let index = u16_at(image, ordinal_table + mid * 2, what)? as usize;
                    if index >= functions {
                        return Err(Error::Invalid(what));
                    }
                    let rva = u32_at(image, function_table + index * 4, what)?;
                    // 文档「Export Address Table」：地址落在导出表自己的范围里，就是转给别的 dll 的名字
                    if rva >= dir.rva && rva - dir.rva < dir.size {
                        let to = String::from_utf8_lossy(c_str(image, rva as usize)?).into_owned();
                        return Ok(Some(Export::Forward(to)));
                    }
                    return Ok(Some(Export::Rva(rva)));
                }
            }
        }
        Ok(None)
    }
}

/// 对重定位表里的每一项调用 `f(要改的位置, 类型)`。
fn for_each_reloc(table: &[u8], mut f: impl FnMut(usize, u16) -> Result<()>) -> Result<()> {
    let mut at = 0;
    // 正好剩 8 个字节就结束，不看里面写的什么
    while at != table.len() && table.len() - at != 8 {
        let bad = |_| Error::Invalid(BAD_RELOCS);
        let page = u32_at(table, at, BAD_RELOCS).map_err(bad)? as usize;
        let size = u32_at(table, at + 4, BAD_RELOCS).map_err(bad)? as usize;
        if size < 8 || !size.is_multiple_of(2) || size > table.len() - at {
            return Err(Error::Invalid(BAD_RELOCS));
        }
        for entry in table[at + 8..at + size].as_chunks::<2>().0 {
            let e = u16::from_le_bytes(*entry);
            f(page + (e & 0xfff) as usize, e >> 12)?;
        }
        at += size;
    }
    Ok(())
}

fn c_str(image: &[u8], at: usize) -> Result<&[u8]> {
    let rest = image.get(at..).ok_or(Error::Truncated("名字"))?;
    let end = rest.iter().position(|b| *b == 0).ok_or(Error::Truncated("名字"))?;
    Ok(&rest[..end])
}
