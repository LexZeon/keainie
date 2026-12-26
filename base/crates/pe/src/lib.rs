// SPDX-License-Identifier: LGPL-2.1-or-later
//! 读 Windows 的 exe、dll（PE 格式），摆成装进内存以后的样子，改好重定位，查导出的函数。
//!
//! 依据：微软公开的 PE Format（learn.microsoft.com/windows/win32/debug/pe-format），下面引用的「文档」都指它。
//! 这里只处理字节，不碰真的内存映射，所以在哪种处理器上都能测。文件内容一律当成不可信的：坏文件只会得到错误，不会崩。

mod clr;

pub use clr::Clr;
use std::fmt;
use std::ops::Range;

// 文件里的 32 位数先转成 usize 再相加，64 位下加不满，所以不逐处检查；32 位下会回绕，坏文件能绕过边界检查。底座只有 64 位
#[cfg(not(target_pointer_width = "64"))]
compile_error!("base-pe 只支持 64 位");

pub const MACHINE_I386: u16 = 0x14c;
pub const MACHINE_AMD64: u16 = 0x8664;
pub const MACHINE_ARM64: u16 = 0xaa64;

/// 数据目录的序号（文档「Optional Header Data Directories」）。
pub const DIR_EXPORT: usize = 0;
pub const DIR_IMPORT: usize = 1;
/// 资源（文档「The .rsrc Section」）
pub const DIR_RESOURCE: usize = 2;
pub const DIR_RELOC: usize = 5;
pub const DIR_TLS: usize = 9;
/// 延迟导入表（文档「PE Format」的 Delay-Load Import Tables）
pub const DIR_DELAY_IMPORT: usize = 13;
/// CLR 的头（文档「PE Format」的 CLR Runtime Header，内容见 ECMA-335 II.25.3.3）：有它的是 .NET 程序
pub const DIR_CLR: usize = 14;

const PAGE: u32 = 0x1000;
/// 节的内容在文件里从这个大小的整数倍开始，写的不是整数倍就往下取（image_content_section_start_* 各题）
const SECTOR: u64 = 0x200;
const SCN_SHARED: u32 = 0x1000_0000;
const SCN_EXECUTE: u32 = 0x2000_0000;
const SCN_READ: u32 = 0x4000_0000;
const SCN_WRITE: u32 = 0x8000_0000;
const FILE_RELOCS_STRIPPED: u16 = 1;
const FILE_LARGE_ADDRESS_AWARE: u16 = 0x20;
const DLL_HIGH_ENTROPY_VA: u16 = 0x20;
const FILE_EXECUTABLE: u16 = 2;
/// `Image::characteristics` 里的一位：是 dll，不是 exe
pub const FILE_DLL: u16 = 0x2000;
const DLL_DYNAMIC_BASE: u16 = 0x40;
const BAD_RELOCS: &str = "重定位表";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// 开头不是 MZ
    NotMz,
    /// 开头是 MZ，但没有完整的 PE 文件头：DOS 程序、16 位程序，或者文件在这里断了
    NotPe,
    /// 某个位置超出了文件或映像的范围
    Truncated(&'static str),
    /// 和文档说的规则对不上
    Invalid(&'static str),
    /// 文件没错，但这种情况底座还没做
    Unsupported(&'static str),
    /// 要换地方放，但链接时去掉了重定位信息
    RelocsStripped,
    /// 有一项重定位的开头在映像的最后一页里，结尾超出去了。真 Windows 对它和别的坏表不一样（image_reloc_last_bytes_of_image）
    RelocPastTheEnd,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::NotMz | Error::NotPe => write!(f, "不是 Windows 的 exe 或 dll"),
            Error::Truncated(what) => write!(f, "文件不完整：{what}"),
            Error::Invalid(what) => write!(f, "文件内容不合规则：{what}"),
            Error::Unsupported(what) => write!(f, "还没做：{what}"),
            Error::RelocsStripped => write!(f, "首选地址不能用，文件里又没有重定位信息"),
            Error::RelocPastTheEnd => write!(f, "文件内容不合规则：{BAD_RELOCS}"),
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
    /// 写的内容，映射了同一个文件的都看得见
    pub fn shared(&self) -> bool {
        self.flags & SCN_SHARED != 0
    }
}

/// 文件里的一段，要放到映像的 `at`。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Piece {
    pub file: Range<u64>,
    pub at: u32,
}

/// 把摆好的映像改成放在别处的样子要用的东西，已经查过每一项都合格。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Relocations {
    table: Vec<u8>,
    preferred_base: u64,
    base_field: usize,
    is_64: bool,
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

/// 要从别的 dll 导入的一个函数或变量。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Import {
    pub dll: String,
    pub what: Imported,
    /// 找到以后，把它的地址写在映像的这个位置（64 位写 8 个字节，32 位写 4 个）
    pub slot: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Imported {
    Name(String),
    Ordinal(u16),
}

#[derive(Debug, Clone)]
pub struct Image<'a> {
    /// 整个文件，或者只有开头
    file: &'a [u8],
    file_size: u64,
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
    /// 节的对齐小于一页：内存里和文件里一模一样，不按节分（image_low_alignment）
    pub flat: bool,
    pub subsystem: u16,
    pub subsystem_version: (u16, u16),
    pub os_version: (u16, u16),
    pub checksum: u32,
    pub loader_flags: u32,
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
        Image::parse_head(file, file.len() as u64)
    }

    /// 同上，但只给文件的开头一段：安装程序后面常常跟着几 GB 别的东西，不用读。节的内容按 [`Image::pieces`] 自己去读。
    pub fn parse_head(head: &'a [u8], file_size: u64) -> Result<Image<'a>> {
        let file = head;
        // 文件里真的没有，和只是没给，是两回事
        let missing =
            if (head.len() as u64) < file_size { Error::Unsupported("文件头太长") } else { Error::NotPe };
        let cut = |_| missing.clone();
        // 文档「MS-DOS Stub」：0x3c 处是 PE 签名的位置
        if file.get(..2) != Some(b"MZ") {
            return Err(Error::NotMz);
        }
        let pe = u32_at(file, 0x3c, "DOS 头").map_err(cut)? as usize;
        if pe as u64 >= file_size || bytes::<4>(file, pe, "PE 签名").map_err(cut)? != *b"PE\0\0" {
            return Err(Error::NotPe);
        }
        let coff = pe + 4;
        // 到节表为止都要在文件里，断在中间的不算 PE 文件（image_cut_in_headers）
        let optional_size = u16_at(file, coff + 16, "COFF 头").map_err(cut)? as usize;
        let section_count = u16_at(file, coff + 2, "COFF 头").map_err(cut)? as usize;
        let table = coff + 20 + optional_size;
        if table + section_count * 40 > file.len() {
            return Err(missing);
        }
        let machine = u16_at(file, coff, "COFF 头")?;
        let characteristics = u16_at(file, coff + 18, "COFF 头")?;
        if ![MACHINE_I386, MACHINE_AMD64, MACHINE_ARM64].contains(&machine) {
            return Err(Error::Invalid("处理器的种类"));
        }
        if characteristics & FILE_EXECUTABLE == 0 {
            return Err(Error::Invalid("链接时出过错"));
        }
        if section_count == 0 {
            return Err(Error::Invalid("没有节"));
        }

        let opt = coff + 20;
        let is_64 = match u16_at(file, opt, "可选头")? {
            0x10b => false,
            0x20b => true,
            _ => return Err(Error::Invalid("可选头的类型")),
        };
        if is_64 == (machine == MACHINE_I386) {
            return Err(Error::Invalid("处理器的种类和可选头的类型对不上"));
        }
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

        // 文档「Optional Header Windows-Specific Fields」：都是 2 的幂；文件里的对齐是 512 字节到 64 KB，不比节的对齐大；
        // 节的对齐小于一页时两个要一样
        let flat = section_alignment < PAGE;
        let file_alignment_ok = if flat {
            file_alignment == section_alignment
        } else {
            (0x200..=0x1_0000.min(section_alignment)).contains(&file_alignment)
        };
        if !file_alignment.is_power_of_two() || !section_alignment.is_power_of_two() || !file_alignment_ok {
            return Err(Error::Invalid("对齐的大小"));
        }
        if size_of_image == 0 {
            return Err(Error::Invalid("SizeOfImage"));
        }
        let preferred_base = word(base_field)?;
        if !preferred_base.is_multiple_of(0x1_0000) {
            return Err(Error::Invalid("ImageBase 不是 64 KB 的整数倍"));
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

        // 比真的文件头小也行，内存里就少几个字节（image_content_header_cut_at_100）。整个照搬的写 0 也行（image_low_alignment_headers_size_zero）；
        // 别的写 0，第一节就不是紧挨着文件头了，下面会拒绝（image_headers_size_zero）
        if u64::from(size_of_headers) > file_size {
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
                return Err(Error::Invalid("空的节"));
            }
            // 中间空一页的，真 Windows 在 NtCreateSection 就拒绝（image_gap_between_sections 题）。
            // 整个照搬的只要不重叠：位置跟着文件走，文件里是按另一种对齐排的（image_low_alignment_20）
            if if flat { s.rva < next } else { s.rva != next } {
                return Err(Error::Invalid("节的地址没有一个挨一个"));
            }
            // 不按节分的不用补满一页（image_low_alignment）
            let end = s.rva.checked_add(s.size_in_memory());
            let pages_end = if flat { end } else { end.and_then(page_up) }.filter(|e| *e <= size_of_image);
            next = pages_end
                .ok_or(Error::Invalid("节超出 SizeOfImage"))?
                .checked_next_multiple_of(section_alignment)
                .ok_or(Error::Invalid("节超出 SizeOfImage"))?;
            // 只有最后一节的内容要完整在文件里；前面的超出去也行，超出的部分是 0（image_section_past_the_file、image_cut_*）
            let last = i + 1 == section_count;
            if last && s.file_size != 0 && u64::from(s.file_offset) + u64::from(s.file_size) > file_size {
                return Err(Error::Truncated("节的内容"));
            }
            // 整个照搬的，两边的位置要一样（image_low_alignment_content_from_elsewhere）
            if flat && s.file_size != 0 && s.file_offset != s.rva {
                return Err(Error::Invalid("节的对齐小于 4 KB，内存里和文件里的位置又不一样"));
            }
            sections.push(s);
        }

        Ok(Image {
            file,
            file_size,
            machine,
            is_64,
            characteristics,
            dll_characteristics: u16_at(file, opt + 70, what)?,
            entry_rva: u32_at(file, opt + 16, what)?,
            preferred_base,
            size_of_image,
            size_of_headers,
            flat,
            subsystem: u16_at(file, opt + 68, what)?,
            subsystem_version: (u16_at(file, opt + 48, what)?, u16_at(file, opt + 50, what)?),
            os_version: (u16_at(file, opt + 40, what)?, u16_at(file, opt + 42, what)?),
            checksum: u32_at(file, opt + 64, what)?,
            loader_flags: u32_at(file, count_at - 4, what)?,
            stack_reserve: word(stack_at)?,
            stack_commit: word(stack_at + pointer)?,
            dirs,
            sections,
            base_field,
        })
    }

    /// 文件里的哪些内容要放进内存、放在哪。没提到的地方都是 0。
    ///
    /// 文档「Section Table」：VirtualSize 比文件里的长，后面补零；文件里的因为按 FileAlignment 取整，可能比 VirtualSize 长。
    /// 长出来的部分在同一页里的保留，和真 Windows 一样（image_tail_after_virtual_size、image_content_* 各题）。
    pub fn pieces(&self) -> Vec<Piece> {
        if self.flat {
            return vec![Piece { file: 0..self.file_size.min(self.size_of_image.into()), at: 0 }];
        }
        let sections = self.sections.iter().filter(|s| s.file_size != 0 && s.file_offset != 0).map(|s| {
            let from = (u64::from(s.file_offset) & !(SECTOR - 1)).min(self.file_size);
            let end = (u64::from(s.file_offset) + u64::from(s.file_size)).next_multiple_of(SECTOR);
            Piece { file: from..end.min(from + u64::from(s.pages_in_memory())).min(self.file_size), at: s.rva }
        });
        std::iter::once(Piece { file: 0..self.size_of_headers.into(), at: 0 }).chain(sections).collect()
    }

    /// 链接时有没有说可以换地方放。没说的，系统不替它改重定位（ADR 0125）。
    pub fn may_move(&self) -> bool {
        self.dll_characteristics & DLL_DYNAMIC_BASE != 0
    }

    /// 是不是 .NET 程序（[`DIR_CLR`]）
    pub fn is_managed(&self) -> bool {
        self.dirs[DIR_CLR].rva != 0 && self.dirs[DIR_CLR].size != 0
    }

    /// CLR 的头在文件的哪里。不是 .NET 的、头不完整的 None
    pub fn clr_header(&self) -> Option<Range<u64>> {
        let at = self.is_managed().then_some(self.dirs[DIR_CLR].rva)?;
        let holds = |s: &&Section| at.checked_sub(s.rva).is_some_and(|within| within < s.file_size);
        let start = match self.sections.iter().find(holds) {
            Some(section) => u64::from(section.file_offset) + u64::from(at - section.rva),
            None => return None,
        };
        let end = start + Clr::SIZE as u64;
        (end <= self.file_size).then_some(start..end)
    }

    /// 是 dll 还是 exe（文档「PE Format」的 IMAGE_FILE_DLL）
    pub fn is_dll(&self) -> bool {
        self.characteristics & FILE_DLL != 0
    }

    /// 能不能放在 2 GB 以上（文档「PE Format」的 IMAGE_FILE_LARGE_ADDRESS_AWARE）
    pub fn large_address_aware(&self) -> bool {
        self.characteristics & FILE_LARGE_ADDRESS_AWARE != 0
    }

    /// 自下而上挑的地址能不能放到很高处（文档「PE Format」的 IMAGE_DLLCHARACTERISTICS_HIGH_ENTROPY_VA）
    pub fn high_entropy(&self) -> bool {
        self.dll_characteristics & DLL_HIGH_ENTROPY_VA != 0
    }

    /// 摆成第一次映射到 `base` 以后的样子，写进 `out`（长度正好是 `size_of_image`，内容要先清零）。
    ///
    /// 依据是真 Windows Server 2022、2025 的答案（tools/nt-answers 的 image_* 题，ADR 0122、0125）：不在首选地址时，只有带 DYNAMICBASE、
    /// 重定位表又合格的由系统改好；其他的一个字节都不改，映射照样成功。
    pub fn lay_out(&self, base: u64, out: &mut [u8]) -> Result<Placement> {
        self.copy_pieces(out)?;
        if base == self.preferred_base {
            return Ok(Placement::AtPreferredBase);
        }
        if !self.may_move() {
            return Ok(Placement::NotRelocated);
        }
        match self.relocations(out) {
            Ok(relocations) => relocations.apply(base, out).map(|()| Placement::Relocated),
            // 没有重定位信息，或者表不合格：没有动过内容
            Err(Error::RelocsStripped | Error::Invalid(BAD_RELOCS)) => Ok(Placement::NotRelocated),
            Err(e) => Err(e),
        }
    }

    /// 同上，但不管有没有 DYNAMICBASE 都改好；没有重定位信息就报错。装 ntdll.dll 自己时用：没有别人替它改。
    pub fn lay_out_relocated(&self, base: u64, out: &mut [u8]) -> Result<()> {
        self.copy_pieces(out)?;
        if base != self.preferred_base {
            self.relocations(out)?.apply(base, out)?;
        }
        Ok(())
    }

    fn copy_pieces(&self, out: &mut [u8]) -> Result<()> {
        if out.len() != self.size_of_image as usize {
            return Err(Error::Invalid("给的内存大小不是 SizeOfImage"));
        }
        for Piece { file, at } in self.pieces() {
            let from = self.file.get(file.start as usize..file.end as usize).ok_or(Error::Truncated("节的内容"))?;
            let to = at as usize..at as usize + from.len();
            out.get_mut(to).ok_or(Error::Invalid("节超出 SizeOfImage"))?.copy_from_slice(from);
        }
        Ok(())
    }

    /// 从摆好、还没改过的映像里取出重定位表，每一项都查一遍：改到一半才发现表是坏的，就收不回来了。
    ///
    /// 文档「The .reloc Section」：每块管一页，4 字节页地址、4 字节块长度，后面每 2 字节一项（高 4 位是类型，低 12 位是页内位置）。
    /// 坏表怎么办照真 Windows 的 image_reloc_* 题（ADR 0126、0137）。目录是空的也算合格，只改 ImageBase。
    pub fn relocations(&self, image: &[u8]) -> Result<Relocations> {
        if self.characteristics & FILE_RELOCS_STRIPPED != 0 {
            return Err(Error::RelocsStripped);
        }
        let dir = self.dirs[DIR_RELOC];
        // 复制一份：坏文件的重定位可能正好指着表自己
        let table = image.get(dir.rva as usize..dir.rva as usize + dir.size as usize);
        let table = table.ok_or(Error::Invalid(BAD_RELOCS))?.to_vec();
        for_each_reloc(&table, |target, kind| {
            let size = match kind {
                0 => return Ok(()), // ABSOLUTE：只用来凑 4 字节对齐
                3 => 4,
                10 => 8,
                // 别的类型真 Windows 在 x86 和 x64 上都不认（image_reloc_types）
                _ => return Err(Error::Invalid(BAD_RELOCS)),
            };
            match image.len().checked_sub(target) {
                None | Some(0) => Err(Error::Invalid(BAD_RELOCS)),
                Some(room) if room < size => Err(Error::RelocPastTheEnd),
                Some(_) => Ok(()),
            }
        })?;
        let Image { preferred_base, base_field, is_64, .. } = *self;
        Ok(Relocations { table, preferred_base, base_field, is_64 })
    }

    /// 摆好的映像要从别的 dll 导入的全部东西，顺序和文件里一样。延迟导入的不算：那些由程序自己用到时再找。
    ///
    /// 文档「The .idata Section」：每个 dll 一项，指着两张一样的表；装载的人照着第一张找，把地址写进第二张。没有第一张的，
    /// 第二张里写的就是要找什么。
    pub fn imports(&self, image: &[u8]) -> Result<Vec<Import>> {
        let (dir, what) = (self.dirs[DIR_IMPORT], "导入表");
        let (pointer, by_ordinal) = if self.is_64 { (8, 1u64 << 63) } else { (4, 1 << 31) };
        let text = |at: usize| Ok(String::from_utf8_lossy(c_str(image, at)?).into_owned());
        let mut all = Vec::new();
        let mut at = dir.rva as usize;
        while dir.size != 0 && bytes::<20>(image, at, what)? != [0; 20] {
            let [lookup, name, addresses] = [0, 12, 16].map(|field| u32_at(image, at + field, what));
            let (lookup, dll, addresses) = (lookup? as usize, text(name? as usize)?, addresses? as usize);
            let lookup = if lookup == 0 { addresses } else { lookup };
            for i in 0.. {
                let entry = if self.is_64 {
                    u64_at(image, lookup + i * pointer, what)?
                } else {
                    u32_at(image, lookup + i * pointer, what)?.into()
                };
                if entry == 0 {
                    break;
                }
                let slot = addresses + i * pointer;
                if slot + pointer > image.len() {
                    return Err(Error::Truncated(what));
                }
                let what = if entry & by_ordinal != 0 {
                    Imported::Ordinal(entry as u16)
                } else {
                    // 前两个字节是「猜它排第几」，只为了找得快
                    Imported::Name(text((entry & 0x7fff_ffff) as usize + 2)?)
                };
                all.push(Import { dll: dll.clone(), what, slot: slot as u32 });
                // 坏文件可以让许多项共用一张大表，读几 GB 出来；正常的每一格只用一次
                if all.len() > image.len() / pointer {
                    return Err(Error::Invalid("导入表"));
                }
            }
            at += 20;
        }
        Ok(all)
    }

    /// 给每个要导入的东西找到地址（`find`），写进映像里留给它的位置。有一个找不到就停，`find` 的错误原样返回。
    pub fn bind<E: From<Error>>(
        &self,
        image: &mut [u8],
        mut find: impl FnMut(&Import) -> std::result::Result<u64, E>,
    ) -> std::result::Result<(), E> {
        for import in self.imports(image)? {
            let address = find(&import)?.to_le_bytes();
            let pointer = if self.is_64 { 8 } else { 4 };
            if address[pointer..].iter().any(|b| *b != 0) {
                return Err(Error::Invalid("给 32 位映像的地址超过 4 GB").into());
            }
            // imports 已经确认不超出映像
            let slot = import.slot as usize;
            image[slot..slot + pointer].copy_from_slice(&address[..pointer]);
        }
        Ok(())
    }

    /// 文件里某一类资源的全部内容（文档「The .rsrc Section」：类型、名字、语言三层目录，叶子是数据项）。
    /// `kind` 是类型的名字（按名字登记的类型，比较时不分大小写，和文档「FindResource」一样）；按编号登记的类型不在这里找。
    /// 次序照文件里的：名字、语言都按目录里的次序。没有资源、没有这一类答空的。只读文件里的字节，不用摆进内存
    pub fn resources(&self, kind: &str) -> Result<Vec<&'a [u8]>> {
        let dir = self.dirs[DIR_RESOURCE];
        if dir.rva == 0 || dir.size == 0 {
            return Ok(Vec::new());
        }
        let section = self.file_bytes(dir.rva, dir.size)?;
        resource_data(section, kind)?.into_iter().map(|(rva, size)| self.file_bytes(rva, size)).collect()
    }

    /// 按编号的类型 `kind`（文档「Resource Types」：清单是 24）里、名字以 `prefix` 开头的资源，每种语言一份；按编号的名字不算
    pub fn named_resources(&self, kind: u16, prefix: &str) -> Result<Vec<&'a [u8]>> {
        let dir = self.dirs[DIR_RESOURCE];
        if dir.rva == 0 || dir.size == 0 {
            return Ok(Vec::new());
        }
        let section = self.file_bytes(dir.rva, dir.size)?;
        let wanted = |name: Option<&str>| name.is_some_and(|n| n.starts_with(prefix));
        resource_data_named(section, kind, wanted)?.into_iter().map(|(rva, size)| self.file_bytes(rva, size)).collect()
    }

    /// 按编号的类型 `kind` 里的每一份，不管名字是字还是编号
    pub fn numbered_resources(&self, kind: u16) -> Result<Vec<&'a [u8]>> {
        let dir = self.dirs[DIR_RESOURCE];
        if dir.rva == 0 || dir.size == 0 {
            return Ok(Vec::new());
        }
        let section = self.file_bytes(dir.rva, dir.size)?;
        resource_data_named(section, kind, |_| true)?
            .into_iter()
            .map(|(rva, size)| self.file_bytes(rva, size))
            .collect()
    }

    /// 按编号的类型 `kind` 里编号是 `id` 的那一份（有几种语言的给头一种）
    pub fn numbered_resource(&self, kind: u16, id: u16) -> Result<Option<&'a [u8]>> {
        let dir = self.dirs[DIR_RESOURCE];
        if dir.rva == 0 || dir.size == 0 {
            return Ok(None);
        }
        let section = self.file_bytes(dir.rva, dir.size)?;
        let numbered = |at: usize, wanted: u16| -> Result<Option<u32>> {
            let entries = directory_with_ids(section, at)?;
            Ok(entries
                .into_iter()
                .find(|(name, id, _)| name.is_none() && *id == u32::from(wanted))
                .map(|(_, _, next)| next))
        };
        let Some(names) = numbered(0, kind)? else { return Ok(None) };
        let Some(languages) = numbered(sub_directory(names)?, id)? else { return Ok(None) };
        let Some((_, _, leaf)) = directory_with_ids(section, sub_directory(languages)?)?.into_iter().next() else {
            return Ok(None);
        };
        if leaf & 0x8000_0000 != 0 {
            return Err(Error::Invalid(BAD_RESOURCES));
        }
        let at = leaf as usize;
        self.file_bytes(u32_at(section, at, BAD_RESOURCES)?, u32_at(section, at + 4, BAD_RESOURCES)?).map(Some)
    }

    /// 映像里 `rva` 起的 `size` 个字节在文件里的样子（照 [`Image::pieces`] 的摆法换算）；不在文件里的答 Truncated
    fn file_bytes(&self, rva: u32, size: u32) -> Result<&'a [u8]> {
        let (rva, size) = (u64::from(rva), u64::from(size));
        let piece = self
            .pieces()
            .into_iter()
            .rev()
            .find(|p| u64::from(p.at) <= rva && rva + size <= u64::from(p.at) + (p.file.end - p.file.start))
            .ok_or(Error::Truncated("资源"))?;
        let from = piece.file.start + (rva - u64::from(piece.at));
        self.file.get(from as usize..(from + size) as usize).ok_or(Error::Truncated("资源"))
    }

    /// 摆好的映像里所有按名字导出的东西，顺序和文件里一样。
    pub fn export_names(&self, image: &[u8]) -> Result<Vec<String>> {
        let dir = self.dirs[DIR_EXPORT];
        if dir.size == 0 {
            return Ok(Vec::new());
        }
        let (d, what) = (dir.rva as usize, "导出表");
        let names = u32_at(image, d + 24, what)? as usize;
        let name_table = u32_at(image, d + 32, what)? as usize;
        // 名字的个数来自文件，坏文件可以写得很大：一个一个读，读出界就停，不先按它分配内存
        let name = |i| c_str(image, u32_at(image, name_table + i * 4, what)? as usize);
        (0..names).map(|i| Ok(String::from_utf8_lossy(name(i)?).into_owned())).collect()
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

impl Relocations {
    /// 把摆好、还没改过的映像改成放在 `base` 的样子：每一项重定位，和文件头里的 ImageBase（image_first_view_header，ADR 0122）。
    /// 出错时一个字节都没改。
    pub fn apply(&self, base: u64, image: &mut [u8]) -> Result<()> {
        if !self.is_64 && base > u64::from(u32::MAX) {
            return Err(Error::Invalid("32 位映像放到了 4 GB 以上"));
        }
        let delta = base.wrapping_sub(self.preferred_base);
        for_each_reloc(&self.table, |target, kind| {
            match kind {
                3 => {
                    let v = u32_at(image, target, BAD_RELOCS)?.wrapping_add(delta as u32);
                    image[target..target + 4].copy_from_slice(&v.to_le_bytes());
                }
                10 => {
                    let v = u64_at(image, target, BAD_RELOCS)?.wrapping_add(delta);
                    image[target..target + 8].copy_from_slice(&v.to_le_bytes());
                }
                _ => {}
            }
            Ok(())
        })?;
        // 文件头里没写进内存的那部分（SizeOfHeaders 写小了）也在第一页里，所以总是放得下
        let size = if self.is_64 { 8 } else { 4 };
        let field = image.get_mut(self.base_field..self.base_field + size).ok_or(Error::Truncated("可选头"))?;
        field.copy_from_slice(&base.to_le_bytes()[..size]);
        Ok(())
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
        if !page.is_multiple_of(PAGE as usize) || size < 8 || !size.is_multiple_of(2) || size > table.len() - at {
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

const BAD_RESOURCES: &str = "资源目录";

/// 资源节里找类型名是 `kind` 的那一类，答每个数据项的（RVA，大小）。`section` 是整个资源节（目录的偏移都从它的开头算）。
/// 目录（文档「Resource Directory Table」）16 个字节，后面按名字的项在前、按编号的在后，每项 8 个字节：
/// 名字或编号（最高位是 1 就是名字，低 31 位是名字在节里的偏移，名字是 2 字节长度加 UTF-16）、
/// 下一层（最高位是 1 是子目录，不然是数据项「Resource Data Entry」：RVA、大小、代码页、保留）
fn resource_data(section: &[u8], kind: &str) -> Result<Vec<(u32, u32)>> {
    let mut found = Vec::new();
    for (name, next) in directory(section, 0)? {
        if name.as_deref().is_none_or(|n| !n.eq_ignore_ascii_case(kind)) {
            continue;
        }
        let names = sub_directory(next)?;
        for (_, language_dir) in directory(section, names)? {
            for (_, leaf) in directory(section, sub_directory(language_dir)?)? {
                if leaf & 0x8000_0000 != 0 {
                    return Err(Error::Invalid(BAD_RESOURCES));
                }
                let at = leaf as usize;
                found.push((u32_at(section, at, BAD_RESOURCES)?, u32_at(section, at + 4, BAD_RESOURCES)?));
            }
        }
    }
    Ok(found)
}

/// 按编号的类型 `kind` 下面、名字是 `wanted` 要的（按编号的名字给 None）每一项的每种语言：（rva，长度）
fn resource_data_named(section: &[u8], kind: u16, wanted: impl Fn(Option<&str>) -> bool) -> Result<Vec<(u32, u32)>> {
    let mut found = Vec::new();
    for (name, id, next) in directory_with_ids(section, 0)? {
        if name.is_some() || id != u32::from(kind) {
            continue;
        }
        for (name, _, language_dir) in directory_with_ids(section, sub_directory(next)?)? {
            if !wanted(name.as_deref()) {
                continue;
            }
            for (_, _, leaf) in directory_with_ids(section, sub_directory(language_dir)?)? {
                if leaf & 0x8000_0000 != 0 {
                    return Err(Error::Invalid(BAD_RESOURCES));
                }
                let at = leaf as usize;
                found.push((u32_at(section, at, BAD_RESOURCES)?, u32_at(section, at + 4, BAD_RESOURCES)?));
            }
        }
    }
    Ok(found)
}

/// [`directory`] 再带上按编号那些的编号（按名字的是 0）
fn directory_with_ids(section: &[u8], at: usize) -> Result<Vec<(Option<String>, u32, u32)>> {
    let named = u16_at(section, at + 12, BAD_RESOURCES)? as usize;
    let ids = u16_at(section, at + 14, BAD_RESOURCES)? as usize;
    let names = directory(section, at)?;
    (0..named + ids)
        .zip(names)
        .map(|(i, (name, next))| {
            let id = u32_at(section, at + 16 + i * 8, BAD_RESOURCES)?;
            Ok((name, if id & 0x8000_0000 != 0 { 0 } else { id }, next))
        })
        .collect()
}

fn sub_directory(next: u32) -> Result<usize> {
    if next & 0x8000_0000 == 0 {
        return Err(Error::Invalid(BAD_RESOURCES));
    }
    Ok((next & 0x7fff_ffff) as usize)
}

/// 一层目录的每一项：（名字，按编号的是 None；下一层那个数）
fn directory(section: &[u8], at: usize) -> Result<Vec<(Option<String>, u32)>> {
    let named = u16_at(section, at + 12, BAD_RESOURCES)? as usize;
    let ids = u16_at(section, at + 14, BAD_RESOURCES)? as usize;
    (0..named + ids)
        .map(|i| {
            let entry = at + 16 + i * 8;
            let id = u32_at(section, entry, BAD_RESOURCES)?;
            let next = u32_at(section, entry + 4, BAD_RESOURCES)?;
            let name = if id & 0x8000_0000 != 0 {
                let name_at = (id & 0x7fff_ffff) as usize;
                let length = u16_at(section, name_at, BAD_RESOURCES)? as usize;
                let units =
                    section.get(name_at + 2..name_at + 2 + length * 2).ok_or(Error::Truncated(BAD_RESOURCES))?;
                let units: Vec<u16> = units.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
                Some(String::from_utf16_lossy(&units))
            } else {
                None
            };
            Ok((name, next))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 手搭一个资源节：根目录两项（按名字的 "WINE_REGISTRY"、按编号的 16），名字那一类下面一个名字、两种语言
    fn section() -> Vec<u8> {
        let mut s = vec![0u8; 0x100];
        let dir = |s: &mut Vec<u8>, at: usize, named: u16, ids: u16| {
            s[at + 12..at + 14].copy_from_slice(&named.to_le_bytes());
            s[at + 14..at + 16].copy_from_slice(&ids.to_le_bytes());
        };
        let entry = |s: &mut Vec<u8>, at: usize, id: u32, next: u32| {
            s[at..at + 4].copy_from_slice(&id.to_le_bytes());
            s[at + 4..at + 8].copy_from_slice(&next.to_le_bytes());
        };
        dir(&mut s, 0, 1, 1);
        entry(&mut s, 16, 0x8000_00c0, 0x8000_0030);
        entry(&mut s, 24, 16, 0x8000_0030);
        dir(&mut s, 0x30, 0, 1);
        entry(&mut s, 0x40, 1, 0x8000_0048);
        dir(&mut s, 0x48, 0, 2);
        entry(&mut s, 0x58, 0x409, 0xa0);
        entry(&mut s, 0x60, 0x804, 0xb0);
        s[0xa0..0xa8].copy_from_slice(&[0x00, 0x20, 0, 0, 5, 0, 0, 0]);
        s[0xb0..0xb8].copy_from_slice(&[0x10, 0x20, 0, 0, 7, 0, 0, 0]);
        let name: Vec<u8> = "WINE_REGISTRY".encode_utf16().flat_map(u16::to_le_bytes).collect();
        s[0xc0..0xc2].copy_from_slice(&13u16.to_le_bytes());
        s[0xc2..0xc2 + name.len()].copy_from_slice(&name);
        s
    }

    /// 再让按编号的 16 那一类下面有一个按名字的（"WINE_MANIFEST_2"，两种语言）和一个按编号的 1
    fn section_with_named_ids() -> Vec<u8> {
        let mut s = section();
        s[24 + 4..24 + 8].copy_from_slice(&0x8000_0070u32.to_le_bytes());
        s[0x70 + 12..0x70 + 14].copy_from_slice(&1u16.to_le_bytes());
        s[0x70 + 14..0x70 + 16].copy_from_slice(&1u16.to_le_bytes());
        s[0x80..0x84].copy_from_slice(&0x8000_00e0u32.to_le_bytes());
        s[0x84..0x88].copy_from_slice(&0x8000_0048u32.to_le_bytes());
        s[0x88..0x8c].copy_from_slice(&1u32.to_le_bytes());
        s[0x8c..0x90].copy_from_slice(&0x8000_0048u32.to_le_bytes());
        let name: Vec<u8> = "WINE_MANIFEST_2".encode_utf16().flat_map(u16::to_le_bytes).collect();
        s[0xe0..0xe2].copy_from_slice(&15u16.to_le_bytes());
        s[0xe2..0xe2 + name.len()].copy_from_slice(&name);
        s
    }

    /// 按编号的类型（清单是 24）里名字以给的开头的那些（Wine 的清单资源叫 `WINE_MANIFEST…`）；按编号的名字不算
    #[test]
    fn finds_named_resources_of_a_numbered_kind() {
        let s = section_with_named_ids();
        let starts = |prefix: &'static str| move |name: Option<&str>| name.is_some_and(|n| n.starts_with(prefix));
        assert_eq!(resource_data_named(&s, 16, starts("WINE_MANIFEST")).unwrap(), [(0x2000, 5), (0x2010, 7)]);
        assert!(resource_data_named(&s, 16, starts("OTHER")).unwrap().is_empty());
        assert!(resource_data_named(&s, 24, starts("WINE_MANIFEST")).unwrap().is_empty());
        assert_eq!(resource_data(&s, "WINE_REGISTRY").unwrap().len(), 2);
    }

    #[test]
    fn finds_every_language_of_a_named_kind() {
        let s = section();
        assert_eq!(resource_data(&s, "WINE_REGISTRY").unwrap(), [(0x2000, 5), (0x2010, 7)]);
        assert_eq!(resource_data(&s, "wine_registry").unwrap().len(), 2, "类型名不分大小写");
        assert!(resource_data(&s, "OTHER").unwrap().is_empty());
    }

    #[test]
    fn bad_directories_are_errors_not_panics() {
        let mut s = section();
        s.truncate(0x50);
        assert!(resource_data(&s, "WINE_REGISTRY").is_err());
        let mut s = section();
        s[0x5c..0x60].copy_from_slice(&0x8000_0000u32.to_le_bytes());
        assert!(resource_data(&s, "WINE_REGISTRY").is_err(), "叶子不能是目录");
        assert!(resource_data(&[0u8; 4], "X").is_err());
    }
}
