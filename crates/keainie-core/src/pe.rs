//! 读 Windows 程序（PE 文件）的头：架构、窗口程序还是命令行程序、导入了哪些 DLL、是不是 .NET 程序、
//! 版本信息里的产品名，以及是不是常见的安装包（B50a，ADR 0047）。
//!
//! 按微软公开的 PE/COFF 规范和版本资源（VS_VERSIONINFO）的格式自己写，没有抄别人的解析代码（docs/LEGAL.md）。
//! 文件可能是坏的，也可能是故意构造的：每次读都检查边界，不 panic，循环都有上限，读的数据量也有上限。

use std::collections::BTreeMap;
use std::fs::File;
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};

use anyhow::Result;
use serde::Serialize;

/// 读程序头出错时说的话（ADR 0213 第二十四轮）。keainie_core 拿不到语言文件：默认是中文原文，
/// 命令行打印出错时取好用户语言的字，照 [`PeError::say`] 说（`texts::error_text`）。`%@` 用 [`crate::runlog::fill`] 填
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Words {
    pub open_failed: String,
    pub unrecognized: String,
    pub short_file: String,
    pub missing_mz: String,
    pub incomplete_header: String,
    pub incomplete_optional_header: String,
    pub unknown_optional_header: String,
    pub incomplete_section_table: String,
}

impl Default for Words {
    fn default() -> Self {
        let owned = |s: &str| s.to_string();
        Self {
            open_failed: owned("打不开 %@"),
            unrecognized: owned("%@ 不是能识别的 Windows 程序"),
            short_file: owned("文件太短"),
            missing_mz: owned("开头不是 MZ"),
            incomplete_header: owned("PE 头不完整"),
            incomplete_optional_header: owned("可选头不完整"),
            unknown_optional_header: owned("可选头的类型不认识"),
            incomplete_section_table: owned("节表不完整"),
        }
    }
}

/// 读程序头出错（ADR 0260：到处都在用的函数出错带类型，命令行打印时换成用户的语言）
#[derive(Debug)]
pub enum PeError {
    /// 打不开、读不了大小；`source` 是 Mac 说的原因，出错链里跟在后面
    Open { path: PathBuf, source: std::io::Error },
    /// 认不出：`source` 是里面哪一处不对
    Unrecognized { path: PathBuf, source: Box<PeError> },
    /// 不够 DOS 头的 64 字节
    ShortFile,
    /// 开头不是 MZ
    MissingMz,
    /// PE 头（COFF 头）不完整
    IncompleteHeader,
    /// 可选头不完整
    IncompleteOptionalHeader,
    /// 可选头的类型不是 PE32、PE32+
    UnknownOptionalHeader,
    /// 节表不完整
    IncompleteSectionTable,
}

impl PeError {
    /// 照 `words` 说这个出错（不带原因）
    pub fn say(&self, words: &Words) -> String {
        use crate::runlog::fill;
        match self {
            Self::Open { path, .. } => fill(&words.open_failed, &[&path.display().to_string()]),
            Self::Unrecognized { path, .. } => fill(&words.unrecognized, &[&path.display().to_string()]),
            Self::ShortFile => words.short_file.clone(),
            Self::MissingMz => words.missing_mz.clone(),
            Self::IncompleteHeader => words.incomplete_header.clone(),
            Self::IncompleteOptionalHeader => words.incomplete_optional_header.clone(),
            Self::UnknownOptionalHeader => words.unknown_optional_header.clone(),
            Self::IncompleteSectionTable => words.incomplete_section_table.clone(),
        }
    }
}

impl std::fmt::Display for PeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.say(&Words::default()))
    }
}

impl std::error::Error for PeError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Open { source, .. } => Some(source),
            Self::Unrecognized { source, .. } => Some(source.as_ref()),
            _ => None,
        }
    }
}

/// 文件是什么格式。
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "format", rename_all = "lowercase")]
pub enum Exe {
    /// 32 位或 64 位的 Windows 程序（PE）。
    Pe(PeInfo),
    /// 16 位的 Windows 程序（NE）。
    Ne,
    /// OS/2、VxD 一类的 LE/LX 格式。
    Le,
    /// 只有 MZ 头的 DOS 程序。
    Dos,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct PeInfo {
    /// i386、x86_64、arm64、arm，不认识的写成 0x 开头的机器码。
    pub arch: String,
    /// 是 DLL（程序用的库），不能单独运行。
    pub dll: bool,
    /// 子系统：2 是窗口程序，3 是命令行程序。
    pub subsystem: u16,
    /// 最后一节的内容都在文件里。不是的话真 Windows 也不开（问过，底座的 image_cut_* 各题；前面几节缺了的它当 0）：没下完、拷坏了
    pub complete: bool,
    /// 有 .NET 的 CLR 头（要 Mono）。
    pub dotnet: bool,
    /// 导入的 DLL（包括延迟加载的），小写，去重排好序。
    pub imports: Vec<String>,
    /// 版本信息里的字符串（ProductName、FileDescription、CompanyName 等），取第一张字符串表。
    pub version: BTreeMap<String, String>,
    /// 认出来的安装包：inno、nsis、installshield、wix-burn。
    pub installer: Option<&'static str>,
}

impl PeInfo {
    pub fn gui(&self) -> bool {
        self.subsystem == SUBSYSTEM_GUI
    }

    /// 产品名：版本信息里的 ProductName，没有就用 FileDescription。
    pub fn product(&self) -> Option<&str> {
        ["ProductName", "FileDescription"]
            .iter()
            .filter_map(|k| self.version.get(*k))
            .map(|s| s.trim())
            .find(|s| !s.is_empty())
    }

    /// 从导入表看出来的图形接口：d3d12、d3d11、d3d10、dxgi、d3d9、d3d8、ddraw、opengl、vulkan。
    pub fn graphics_apis(&self) -> Vec<&'static str> {
        const APIS: &[(&str, &str)] = &[
            ("d3d12.dll", "d3d12"),
            ("d3d11.dll", "d3d11"),
            ("d3d10.dll", "d3d10"),
            ("d3d10_1.dll", "d3d10"),
            ("dxgi.dll", "dxgi"),
            ("d3d9.dll", "d3d9"),
            ("d3d8.dll", "d3d8"),
            ("ddraw.dll", "ddraw"),
            ("opengl32.dll", "opengl"),
            ("vulkan-1.dll", "vulkan"),
        ];
        let mut v: Vec<&'static str> =
            APIS.iter().filter(|(dll, _)| self.imports.iter().any(|i| i == dll)).map(|(_, api)| *api).collect();
        v.dedup();
        v
    }
}

pub const SUBSYSTEM_GUI: u16 = 2;
pub const SUBSYSTEM_CONSOLE: u16 = 3;

/// 读文件头。不是 MZ 开头（不是 Windows 或 DOS 程序）时报错。
pub fn read(path: &Path) -> Result<Exe> {
    let (f, len) = open(path)?;
    parse(&FileSrc { f, len })
        .map_err(|inner| PeError::Unrecognized { path: path.to_path_buf(), source: Box::new(inner) }.into())
}

/// 打开文件、读大小；出错带路径和 Mac 说的原因
fn open(path: &Path) -> std::result::Result<(File, u64), PeError> {
    let opened = |source| PeError::Open { path: path.to_path_buf(), source };
    let f = File::open(path).map_err(opened)?;
    let len = f.metadata().map_err(opened)?.len();
    Ok((f, len))
}

/// 从内存里的字节读（测试用，也给以后不落盘的场景用）。
pub fn parse_bytes(b: &[u8]) -> Result<Exe> {
    Ok(parse(&b)?)
}

/// 能按位置读的数据源。
trait Src {
    fn size(&self) -> u64;
    fn at_into(&self, off: u64, buf: &mut [u8]) -> bool;

    /// 读 `len` 字节；越界返回 None。
    fn at(&self, off: u64, len: usize) -> Option<Vec<u8>> {
        let end = off.checked_add(len as u64)?;
        if end > self.size() {
            return None;
        }
        let mut buf = vec![0; len];
        self.at_into(off, &mut buf).then_some(buf)
    }

    /// 读到文件结尾为止，最多 `len` 字节。
    fn at_most(&self, off: u64, len: usize) -> Option<Vec<u8>> {
        let avail = self.size().checked_sub(off)?;
        self.at(off, len.min(usize::try_from(avail).unwrap_or(usize::MAX)))
    }
}

impl Src for &[u8] {
    fn size(&self) -> u64 {
        self.len() as u64
    }
    fn at_into(&self, off: u64, buf: &mut [u8]) -> bool {
        let Ok(off) = usize::try_from(off) else { return false };
        match self.get(off..off + buf.len()) {
            Some(s) => {
                buf.copy_from_slice(s);
                true
            }
            None => false,
        }
    }
}

struct FileSrc {
    f: File,
    len: u64,
}

impl Src for FileSrc {
    fn size(&self) -> u64 {
        self.len
    }
    fn at_into(&self, off: u64, buf: &mut [u8]) -> bool {
        self.f.read_exact_at(buf, off).is_ok()
    }
}

fn le16(b: &[u8], off: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(off..off + 2)?.try_into().ok()?))
}

fn le32(b: &[u8], off: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(off..off + 4)?.try_into().ok()?))
}

fn le64(b: &[u8], off: usize) -> Option<u64> {
    Some(u64::from_le_bytes(b.get(off..off + 8)?.try_into().ok()?))
}

fn align4(n: usize) -> usize {
    n.saturating_add(3) & !3
}

/// 上限：防止坏文件让我们读很多数据或者循环很久。
const MAX_SECTIONS: usize = 96;
const MAX_IMPORTS: usize = 2048;
const MAX_RES_ENTRIES: usize = 4096;
const MAX_VERSION_BYTES: usize = 64 * 1024;
const MAX_NAME: usize = 260;
/// NSIS 安装包的数据头在程序后面按 512 字节对齐的某个位置，只找前 4 MB。
const NSIS_SCAN: u64 = 4 << 20;

struct Section {
    name: String,
    va: u32,
    raw_size: u32,
    raw_ptr: u32,
}

struct Image<'a> {
    src: &'a dyn Src,
    sections: Vec<Section>,
    headers_size: u32,
    image_base: u64,
    pe32: bool,
}

impl Image<'_> {
    /// 内存地址（RVA）→ 文件里的位置。
    fn offset(&self, rva: u32) -> Option<u64> {
        for s in &self.sections {
            if rva >= s.va && rva - s.va < s.raw_size {
                return Some(u64::from(s.raw_ptr) + u64::from(rva - s.va));
            }
        }
        (rva < self.headers_size).then_some(u64::from(rva))
    }

    fn read(&self, rva: u32, len: usize) -> Option<Vec<u8>> {
        self.src.at(self.offset(rva)?, len)
    }

    /// 以 0 结尾的 ASCII 字符串（DLL 名）。
    fn cstr(&self, rva: u32) -> Option<String> {
        let b = self.src.at_most(self.offset(rva)?, MAX_NAME)?;
        let end = b.iter().position(|&c| c == 0)?;
        let s = std::str::from_utf8(&b[..end]).ok()?;
        (!s.is_empty() && s.chars().all(|c| c.is_ascii_graphic() || c == ' ')).then(|| s.to_string())
    }
}

/// 读完文件头的 PE：映像（节表）、文件头里的几个字段、数据目录。
struct Headers<'a> {
    img: Image<'a>,
    machine: u16,
    characteristics: u16,
    subsystem: u16,
    dirs: [Option<(u32, u32)>; 16],
}

impl Headers<'_> {
    /// 第 i 个数据目录（RVA，大小）；没有或者是空的返回 None。
    fn dir(&self, i: usize) -> Option<(u32, u32)> {
        self.dirs.get(i).copied().flatten()
    }
}

/// 读 DOS 头、PE 头和节表。不是 PE 的（NE、LE、纯 DOS）在 Err 里带回去。
fn headers(src: &dyn Src) -> std::result::Result<std::result::Result<Headers<'_>, Exe>, PeError> {
    let dos = src.at(0, 64).ok_or(PeError::ShortFile)?;
    if &dos[..2] != b"MZ" {
        return Err(PeError::MissingMz);
    }
    let pe_off = u64::from(le32(&dos, 0x3c).unwrap_or(0));
    match src.at(pe_off, 4).as_deref() {
        Some(b"PE\0\0") => {}
        Some([b'N', b'E', ..]) => return Ok(Err(Exe::Ne)),
        Some([b'L', b'E', ..]) | Some([b'L', b'X', ..]) => return Ok(Err(Exe::Le)),
        _ => return Ok(Err(Exe::Dos)),
    }
    let coff = src.at(pe_off + 4, 20).ok_or(PeError::IncompleteHeader)?;
    let machine = le16(&coff, 0).unwrap_or(0);
    let nsect = usize::from(le16(&coff, 2).unwrap_or(0)).min(MAX_SECTIONS);
    let opt_size = usize::from(le16(&coff, 16).unwrap_or(0));
    let characteristics = le16(&coff, 18).unwrap_or(0);
    let opt_off = pe_off + 24;
    let opt = src.at(opt_off, opt_size.min(4096)).ok_or(PeError::IncompleteOptionalHeader)?;
    let (pe32, image_base, ndirs_at, dirs_at) = match le16(&opt, 0) {
        Some(0x10b) => (true, u64::from(le32(&opt, 28).unwrap_or(0)), 92, 96),
        Some(0x20b) => (false, le64(&opt, 24).unwrap_or(0), 108, 112),
        _ => return Err(PeError::UnknownOptionalHeader),
    };
    let subsystem = le16(&opt, 68).unwrap_or(0);
    let headers_size = le32(&opt, 60).unwrap_or(0);
    let ndirs = le32(&opt, ndirs_at).unwrap_or(0).min(16) as usize;
    let mut dirs = [None; 16];
    for (i, d) in dirs.iter_mut().enumerate().take(ndirs) {
        let rva = le32(&opt, dirs_at + 8 * i).unwrap_or(0);
        let size = le32(&opt, dirs_at + 8 * i + 4).unwrap_or(0);
        *d = (rva != 0 && size != 0).then_some((rva, size));
    }

    let mut sections = Vec::new();
    let sect_off = opt_off + opt_size as u64;
    let table = src.at(sect_off, nsect * 40).ok_or(PeError::IncompleteSectionTable)?;
    for s in table.as_chunks::<40>().0 {
        let name = String::from_utf8_lossy(&s[..8]).trim_end_matches('\0').to_string();
        sections.push(Section {
            name,
            va: le32(s, 12).unwrap_or(0),
            raw_size: le32(s, 16).unwrap_or(0),
            raw_ptr: le32(s, 20).unwrap_or(0),
        });
    }
    let img = Image { src, sections, headers_size, image_base, pe32 };
    Ok(Ok(Headers { img, machine, characteristics, subsystem, dirs }))
}

fn parse(src: &dyn Src) -> std::result::Result<Exe, PeError> {
    let h = match headers(src)? {
        Ok(h) => h,
        Err(other) => return Ok(other),
    };
    let (img, machine, characteristics, subsystem) = (&h.img, h.machine, h.characteristics, h.subsystem);
    let dir = |i| h.dir(i);
    let arch = match machine {
        0x14c => "i386".to_string(),
        0x8664 => "x86_64".to_string(),
        0xaa64 => "arm64".to_string(),
        0x1c0 | 0x1c2 | 0x1c4 => "arm".to_string(),
        m => format!("0x{m:04x}"),
    };
    let mut info = PeInfo {
        arch,
        dll: characteristics & 0x2000 != 0,
        subsystem,
        complete: img.sections.last().is_none_or(|s| {
            // 从 512 的整数倍开始算，写的不是整数倍就往下取
            let end = u64::from(s.raw_ptr & !511) + u64::from(s.raw_size);
            s.raw_size == 0 || end <= src.size()
        }),
        dotnet: dir(14).is_some(),
        imports: imports(img, dir(1), dir(13)),
        version: dir(2)
            .and_then(|(rva, _)| resource(img, rva, RT_VERSION, None, MAX_VERSION_BYTES))
            .map(|b| version_strings(&b))
            .unwrap_or_default(),
        installer: None,
    };
    info.installer = installer(img, &info, dir(2));
    Ok(Exe::Pe(info))
}

/// 导入表和延迟加载导入表里的 DLL 名。
fn imports(img: &Image, table: Option<(u32, u32)>, delay: Option<(u32, u32)>) -> Vec<String> {
    let mut names = Vec::new();
    if let Some((rva, _)) = table {
        for i in 0..MAX_IMPORTS as u32 {
            let Some(d) = img.read(rva.wrapping_add(i * 20), 20) else { break };
            if d.iter().all(|&b| b == 0) {
                break;
            }
            if let Some(n) = le32(&d, 12).and_then(|n| img.cstr(n)) {
                names.push(n.to_ascii_lowercase());
            }
        }
    }
    if let Some((rva, _)) = delay {
        for i in 0..MAX_IMPORTS as u32 {
            let Some(d) = img.read(rva.wrapping_add(i * 32), 32) else { break };
            let (attrs, name) = (le32(&d, 0).unwrap_or(0), le32(&d, 4).unwrap_or(0));
            if name == 0 {
                break;
            }
            // 老的格式（属性第 0 位是 0）里存的是虚拟地址，不是 RVA，要减去映像基址；只在 32 位程序里出现。
            let name = if attrs & 1 == 0 && img.pe32 { name.wrapping_sub(img.image_base as u32) } else { name };
            if let Some(n) = img.cstr(name) {
                names.push(n.to_ascii_lowercase());
            }
        }
    }
    names.sort();
    names.dedup();
    names
}

const RT_ICON: u32 = 3;
const RT_RCDATA: u32 = 10;
const RT_GROUP_ICON: u32 = 14;
const RT_VERSION: u32 = 16;
/// 一张图标最大 1 MB（256×256 的 32 位位图约 260 KB，PNG 更小）。
const MAX_ICON_BYTES: usize = 1 << 20;

/// 资源目录里的一项（类型 → 名字 → 语言，都取数字 ID）；`name` 为 None 时取第一个。返回资源数据，超过 `limit` 的截断。
fn resource(img: &Image, root_rva: u32, kind: u32, name: Option<u32>, limit: usize) -> Option<Vec<u8>> {
    // 每一级目录：16 字节的头，后面是 8 字节一项（名字或 ID、偏移；偏移最高位是 1 表示下一级目录）。
    let entries = |rel: u32| -> Option<Vec<(u32, u32)>> {
        let hdr = img.read(root_rva.checked_add(rel)?, 16)?;
        let n = (usize::from(le16(&hdr, 12)?) + usize::from(le16(&hdr, 14)?)).min(MAX_RES_ENTRIES);
        let raw = img.read(root_rva.checked_add(rel)?.checked_add(16)?, n * 8)?;
        Some(raw.as_chunks::<8>().0.iter().map(|e| (le32(e, 0).unwrap_or(0), le32(e, 4).unwrap_or(0))).collect())
    };
    const DIR: u32 = 0x8000_0000;
    let pick = |list: Vec<(u32, u32)>, want: Option<u32>, want_dir: bool| {
        list.into_iter()
            .find(|(id, off)| want.is_none_or(|w| *id == w) && (off & DIR != 0) == want_dir)
            .map(|(_, off)| off & !DIR)
    };
    let types = pick(entries(0)?, Some(kind), true)?;
    let names = pick(entries(types)?, name, true)?;
    let data_entry = pick(entries(names)?, None, false)?;
    let d = img.read(root_rva.checked_add(data_entry)?, 16)?;
    let (rva, size) = (le32(&d, 0)?, le32(&d, 4)? as usize);
    img.read(rva, size.min(limit))
}

/// 类型 `kind` 下面每一份叫什么，照文件里的次序：编号，或者名字的位置（最高位是 1）。[`resource`] 按它找
fn resource_names(img: &Image, root_rva: u32, kind: u32) -> Vec<u32> {
    let list = |rel: u32| -> Option<Vec<(u32, u32)>> {
        let hdr = img.read(root_rva.checked_add(rel)?, 16)?;
        let n = (usize::from(le16(&hdr, 12)?) + usize::from(le16(&hdr, 14)?)).min(MAX_RES_ENTRIES);
        let raw = img.read(root_rva.checked_add(rel)?.checked_add(16)?, n * 8)?;
        Some(raw.as_chunks::<8>().0.iter().map(|e| (le32(e, 0).unwrap_or(0), le32(e, 4).unwrap_or(0))).collect())
    };
    let kinds = list(0).unwrap_or_default();
    let names = kinds.into_iter().find(|(id, to)| *id == kind && to >> 31 == 1).and_then(|(_, to)| list(to << 1 >> 1));
    names.unwrap_or_default().into_iter().map(|(id, _)| id).collect()
}

/// 程序导出了叫 `name` 的函数没有。照 PE 规范，导出名字表按字节排好序，二分找：
/// 只读文件头、导出目录、名字指针表和十几个名字，几百 MB 的程序也只读几十 KB。读不了、不是 PE、没有导出表都答 false。
pub fn exports(path: &Path, name: &str) -> bool {
    let Ok((f, len)) = open(path) else { return false };
    let src = FileSrc { f, len };
    exports_in(&src, name).unwrap_or(false)
}

/// 名字指针表最多看这么多项（真程序几千项）。
const MAX_EXPORT_NAMES: usize = 1 << 16;

fn exports_in(src: &dyn Src, name: &str) -> Option<bool> {
    let h = headers(src).ok()?.ok()?;
    let (dir_rva, _) = h.dir(0)?;
    let dir = h.img.read(dir_rva, 40)?;
    let count = (le32(&dir, 24)? as usize).min(MAX_EXPORT_NAMES);
    let table = h.img.read(le32(&dir, 32)?, 4 * count)?;
    let (mut lo, mut hi) = (0, count);
    while lo < hi {
        let mid = (lo + hi) / 2;
        let here = h.img.cstr(le32(&table, 4 * mid)?)?;
        match here.as_bytes().cmp(name.as_bytes()) {
            std::cmp::Ordering::Equal => return Some(true),
            std::cmp::Ordering::Less => lo = mid + 1,
            std::cmp::Ordering::Greater => hi = mid,
        }
    }
    Some(false)
}

/// 程序的图标：资源里第一个图标组中最大、颜色最多的那一张，包成只有这一张图的 .ico 文件（图可能是 PNG 或位图）。
/// 没有图标、不是 PE 时返回 None。给 Mac 上的启动器做图标用（B50d，ADR 0055）。
pub fn icon(path: &Path) -> Result<Option<Vec<u8>>> {
    icon_at(path, 0)
}

/// 快捷方式的图标（文档「IShellLink::SetIconLocation」「ExtractIcon」）：`path` 是 .ico 或者带资源的程序，`index` 是第几个图标组
/// （从 0 起），负的是资源编号。没有那一个时用第一个，和资源管理器画得出来的一样总有图。
pub fn icon_at(path: &Path, index: i32) -> Result<Option<Vec<u8>>> {
    let (f, len) = open(path)?;
    let src = FileSrc { f, len };
    if src.at(0, 4).is_some_and(|b| b == [0, 0, 1, 0]) {
        return Ok(ico_best(&src));
    }
    Ok(icon_from(&src, index)?)
}

pub fn icon_bytes(b: &[u8]) -> Result<Option<Vec<u8>>> {
    Ok(icon_from(&b, 0)?)
}

/// .ico 文件里最大、颜色最多的那一张，包成只有它的 .ico。每张 16 字节：前 8 个和资源里的一样，接着字节数、在文件的哪里。
fn ico_best(src: &dyn Src) -> Option<Vec<u8>> {
    let count = usize::from(le16(&src.at(4, 2)?, 0)?);
    let entries = src.at(6, 16 * count.min(256))?;
    let best = entries.as_chunks::<16>().0.iter().max_by_key(|e| icon_rank(*e))?;
    let (size, at) = (le32(best, 8)? as usize, le32(best, 12)?);
    let data = (8..=MAX_ICON_BYTES).contains(&size).then(|| src.at(at.into(), size))??;
    Some(one_icon(&best[..8], &data))
}

/// 图标组里的一张有多好：先比大小，再比颜色
fn icon_rank(e: &[u8]) -> (u32, u16) {
    let size = |v: u8| if v == 0 { 256 } else { u32::from(v) };
    (size(e[0]) * size(e[1]), le16(e, 6).unwrap_or(0))
}

/// ICONDIR + 一个 ICONDIRENTRY（16 字节，最后是数据的偏移 22），然后是图
fn one_icon(entry: &[u8], data: &[u8]) -> Vec<u8> {
    let mut ico = vec![0, 0, 1, 0, 1, 0];
    ico.extend_from_slice(entry);
    ico.extend_from_slice(&(data.len() as u32).to_le_bytes());
    ico.extend_from_slice(&22u32.to_le_bytes());
    ico.extend(data);
    ico
}

fn icon_from(src: &dyn Src, index: i32) -> std::result::Result<Option<Vec<u8>>, PeError> {
    let Ok(h) = headers(src)? else { return Ok(None) };
    let Some((root, _)) = h.dir(2) else { return Ok(None) };
    let groups = resource_names(&h.img, root, RT_GROUP_ICON);
    let asked = match usize::try_from(index) {
        Ok(nth) => groups.get(nth).copied(),
        Err(_) => Some(index.unsigned_abs()).filter(|id| groups.contains(id)),
    };
    let Some(group) = resource(&h.img, root, RT_GROUP_ICON, asked, 64 * 1024) else { return Ok(None) };
    // GRPICONDIR：保留（0）、类型（1）、张数，后面每张 14 字节：宽、高、颜色数、保留、平面数、位数、字节数、RT_ICON 的 ID
    if le16(&group, 2) != Some(1) {
        return Ok(None);
    }
    let count = usize::from(le16(&group, 4).unwrap_or(0));
    let best = (0..count).filter_map(|i| group.get(6 + 14 * i..6 + 14 * (i + 1))).max_by_key(|e| icon_rank(e));
    let Some(e) = best else { return Ok(None) };
    let id = u32::from(le16(e, 12).unwrap_or(0));
    let Some(data) = resource(&h.img, root, RT_ICON, Some(id), MAX_ICON_BYTES) else { return Ok(None) };
    if data.len() < 8 {
        return Ok(None);
    }
    Ok(Some(one_icon(&e[..8], &data)))
}

/// 版本资源里的一块：`wLength`、`wValueLength`、`wType`、以 0 结尾的 UTF-16 键名，按 4 字节对齐后是值，再后面是子块。
struct Block<'a> {
    key: String,
    /// 从值开始到这一块结尾（字符串值就在开头，以 0 结尾）。
    tail: &'a [u8],
    children: &'a [u8],
}

fn block(b: &[u8]) -> Option<(Block<'_>, usize)> {
    let len = usize::from(le16(b, 0)?);
    if len < 6 || len > b.len() {
        return None;
    }
    let vlen = usize::from(le16(b, 2)?);
    let text = le16(b, 4)? == 1;
    let b = &b[..len];
    let (key, after) = utf16z(b, 6)?;
    let vstart = align4(after).min(len);
    let vbytes = if text { vlen.saturating_mul(2) } else { vlen };
    let cstart = align4(vstart.saturating_add(vbytes)).min(len);
    Some((Block { key, tail: &b[vstart..], children: &b[cstart..] }, align4(len)))
}

/// 从 `start` 开始的以 0 结尾的 UTF-16 字符串，和 0 后面的位置。
fn utf16z(b: &[u8], start: usize) -> Option<(String, usize)> {
    let mut units = Vec::new();
    let mut p = start;
    loop {
        let u = le16(b, p)?;
        p += 2;
        if u == 0 {
            break;
        }
        units.push(u);
    }
    Some((String::from_utf16_lossy(&units), p))
}

fn children(mut b: &[u8]) -> Vec<Block<'_>> {
    let mut v = Vec::new();
    while b.len() >= 6 && v.len() < 256 {
        let Some((blk, total)) = block(b) else { break };
        v.push(blk);
        b = &b[total.min(b.len())..];
    }
    v
}

/// 版本资源里第一张字符串表的所有字符串。
fn version_strings(data: &[u8]) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let Some((root, _)) = block(data) else { return out };
    if root.key != "VS_VERSION_INFO" {
        return out;
    }
    for sfi in children(root.children).into_iter().filter(|b| b.key == "StringFileInfo") {
        // StringFileInfo 自己没有值，子块直接从键名后开始
        let Some(table) = children(sfi.children).into_iter().next() else { continue };
        for s in children(table.children) {
            let value = utf16z(s.tail, 0).map(|(v, _)| v).unwrap_or_else(|| {
                let units: Vec<u16> = s.tail.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
                String::from_utf16_lossy(&units)
            });
            out.entry(s.key).or_insert_with(|| value.trim().to_string());
        }
        break;
    }
    out
}

/// 常见安装包的特征：都是公开的格式标记，不是别人的代码。
fn installer(img: &Image, info: &PeInfo, res: Option<(u32, u32)>) -> Option<&'static str> {
    let in_version = |needle: &str| info.version.values().any(|v| v.contains(needle));
    // Inno Setup：版本信息的说明里写着，或者 RCDATA 资源 11111 是它的偏移表（以 rDlPtS 开头）
    if in_version("Inno Setup")
        || res
            .and_then(|(rva, _)| resource(img, rva, RT_RCDATA, Some(11111), 64))
            .is_some_and(|d| d.starts_with(b"rDlPtS"))
    {
        return Some("inno");
    }
    // WiX 的 Burn 引导程序有一个 .wixburn 节
    if img.sections.iter().any(|s| s.name == ".wixburn") {
        return Some("wix-burn");
    }
    if in_version("InstallShield") {
        return Some("installshield");
    }
    // NSIS：程序后面的数据头，第 4 字节起是 0xDEADBEEF 和 NullsoftInst，位置按 512 字节对齐
    let end = img.sections.iter().map(|s| u64::from(s.raw_ptr) + u64::from(s.raw_size)).max()?;
    let mut pos = end.div_ceil(512) * 512;
    let stop = end.saturating_add(NSIS_SCAN).min(img.src.size());
    while pos + 20 <= stop {
        if img.src.at(pos + 4, 16).is_some_and(|b| b == b"\xef\xbe\xad\xdeNullsoftInst") {
            return Some("nsis");
        }
        pos += 512;
    }
    None
}

/// 打开程序前要知道的全部信息：文件头，加上旁边的文件（反作弊）。
#[derive(Debug, Clone, Serialize)]
pub struct Inspection {
    pub path: PathBuf,
    #[serde(flatten)]
    pub exe: Exe,
    /// 认出来的反作弊：EasyAntiCheat、BattlEye、nProtect GameGuard、XIGNCODE3。
    pub anti_cheat: Vec<&'static str>,
    /// 只提醒、不拒绝的反作弊（HoYoKProtect，ADR 0082）：在 Wine 里能不能玩、会不会被封号都不确定，让用户自己决定。
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub anti_cheat_remind: Vec<&'static str>,
    /// exe 所在文件夹里认出来的光盘防拷贝（SafeDisc、SecuROM……）：只用来提示，见 [`copy_protection`]。
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub copy_protection: Vec<&'static str>,
    /// 从文件名、版本信息看像安装程序（写着 setup、install）。文件头里认出来的安装包格式在 `installer`。看的是微软文档
    /// 「User Account Control architecture」的 Installer detection technology 里列的那几处
    pub named_like_installer: bool,
    /// 从文件名看是卸载程序（uninstall、uninst、Inno 的 unins000）。卸载程序常和安装程序是同一种格式
    /// （Steam 的 uninstall.exe 也是 NSIS），这时不算安装程序。
    pub uninstaller: bool,
    /// 从导入表看出来的图形接口。
    pub graphics_apis: Vec<&'static str>,
}

impl Inspection {
    pub fn pe(&self) -> Option<&PeInfo> {
        match &self.exe {
            Exe::Pe(p) => Some(p),
            _ => None,
        }
    }

    pub fn installer(&self) -> bool {
        !self.uninstaller && (self.pe().is_some_and(|p| p.installer.is_some()) || self.named_like_installer)
    }

    /// 装完多出来的程序里，这一个是不是安装包（带来的运行库、更新包），不是主程序。只看格式和文件名，不看版本信息：
    /// 做安装包的软件，说明里也写着 Setup
    pub fn installer_among_programs(&self) -> bool {
        self.installer() && (self.pe().is_some_and(|p| p.installer.is_some()) || sounds_like_setup(&stem(&self.path)))
    }
}

/// 小写的文件名，不带扩展名
fn stem(path: &Path) -> String {
    path.file_stem().map(|s| s.to_string_lossy().to_ascii_lowercase()).unwrap_or_default()
}

/// 小写的 `text` 里写着 setup、install
fn sounds_like_setup(text: &str) -> bool {
    ["setup", "install"].iter().any(|word| text.contains(word))
}

/// 版本信息说自己是安装程序：7-Zip 的安装包是自己写的格式，文件名是 7z2606-x64.exe，说明里写着 7-Zip Installer
fn described_as_setup(exe: &Exe) -> bool {
    let Exe::Pe(pe) = exe else { return false };
    let said = ["FileDescription", "ProductName", "OriginalFilename", "InternalName"].map(|name| pe.version.get(name));
    let said: Vec<String> = said.into_iter().flatten().map(|text| text.to_ascii_lowercase()).collect();
    said.iter().any(|text| sounds_like_setup(text)) && !said.iter().any(|text| text.contains("uninst"))
}

pub fn inspect(path: &Path) -> Result<Inspection> {
    let exe = read(path)?;
    let stem = stem(path);
    let graphics_apis = match &exe {
        Exe::Pe(p) => p.graphics_apis(),
        _ => Vec::new(),
    };
    let uninstaller = stem.starts_with("unins") || stem.contains("uninst");
    Ok(Inspection {
        path: path.to_path_buf(),
        anti_cheat: anti_cheat(path),
        anti_cheat_remind: path.parent().map(anti_cheat_remind).unwrap_or_default(),
        copy_protection: path.parent().map(|d| copy_protection(d, 0)).unwrap_or_default(),
        named_like_installer: !uninstaller && (sounds_like_setup(&stem) || described_as_setup(&exe)),
        uninstaller,
        graphics_apis,
        exe,
    })
}

/// 在程序所在的文件夹和往上 3 层找反作弊的文件（游戏的 exe 常在 Binaries/Win64 里，反作弊在游戏根目录）。
/// 要靠 Windows 驱动的光盘防拷贝（ADR 0074）：只看文件名，用来提示「游戏可能启动不了」，不拒绝，也绝不绕过。
/// 看 `dir` 里的文件，`depth` 为 1 时再看下一层文件夹。名字的出处（维基百科、BinaryObjectScanner 的公开源码）见 ADR 0074；
/// 只收这些出处里写明的、不像普通文件的名字。按 SafeDisc、SecuROM、StarForce、LaserLock、TAGES 的顺序返回。
pub fn copy_protection(dir: &Path, depth: u32) -> Vec<&'static str> {
    const ORDER: [&str; 5] = ["SafeDisc", "SecuROM", "StarForce", "LaserLock", "TAGES"];
    // （名字小写，哪种防拷贝）
    const FILES: &[(&str, &str)] = &[
        ("00000001.tmp", "SafeDisc"),
        ("clcd16.dll", "SafeDisc"),
        ("clcd32.dll", "SafeDisc"),
        ("clokspl.exe", "SafeDisc"),
        ("dplayerx.dll", "SafeDisc"),
        ("drvmgt.dll", "SafeDisc"),
        ("secdrv.sys", "SafeDisc"),
        ("cms16.dll", "SecuROM"),
        ("cms_95.dll", "SecuROM"),
        ("cms_nt.dll", "SecuROM"),
        ("cms32_95.dll", "SecuROM"),
        ("cms32_nt.dll", "SecuROM"),
        ("protect.x86", "StarForce"),
        ("protect.x64", "StarForce"),
        ("laserlok.in", "LaserLock"),
        ("laserlok.o10", "LaserLock"),
        ("laserlok.o11", "LaserLock"),
        ("laserlok.o12", "LaserLock"),
        ("laserlok.out", "LaserLock"),
        ("l16dll.dll", "LaserLock"),
        ("atksgt.sys", "TAGES"),
        ("enodpl.sys", "TAGES"),
        ("hwpsgt.sys", "TAGES"),
        ("ithsgt.sys", "TAGES"),
        ("lemsgt.sys", "TAGES"),
        ("lilsgt.sys", "TAGES"),
        ("lirsgt.sys", "TAGES"),
        ("litdpl.sys", "TAGES"),
        ("tandpl.sys", "TAGES"),
    ];
    // StarForce 的这几个名字单独出现太普通，同一个文件夹里有两个才算
    const STARFORCE_PAIR: [&str; 3] = ["protect.dll", "protect.exe", "protect.msg"];
    let mut found = [false; ORDER.len()];
    let mut mark = |which: &str| {
        if let Some(i) = ORDER.iter().position(|o| *o == which) {
            found[i] = true;
        }
    };
    let mut dirs = vec![(dir.to_path_buf(), 0)];
    let mut seen = 0;
    while let Some((d, level)) = dirs.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        let mut pair = 0;
        for e in rd.flatten() {
            seen += 1;
            if seen > 10_000 {
                break;
            }
            let raw = e.file_name().to_string_lossy().to_ascii_lowercase();
            // ISO9660 的文件名可能带版本号「;1」
            let name = raw.strip_suffix(";1").unwrap_or(&raw);
            if e.file_type().is_ok_and(|t| t.is_dir()) {
                if name == "laserlok" {
                    mark("LaserLock");
                }
                if level < depth {
                    dirs.push((e.path(), level + 1));
                }
                continue;
            }
            if let Some((_, which)) = FILES.iter().find(|(f, _)| *f == name) {
                mark(which);
            }
            // 维基百科：SafeDisc 加密的光盘都有一个 .ICD 文件（游戏 exe 改名而来）
            if name.ends_with(".icd") {
                mark("SafeDisc");
            }
            if STARFORCE_PAIR.contains(&name) {
                pair += 1;
            }
        }
        if pair >= 2 {
            mark("StarForce");
        }
    }
    ORDER.iter().zip(found).filter(|(_, f)| *f).map(|(o, _)| *o).collect()
}

/// 只提醒的反作弊（ADR 0082）：在 `dir` 和它下面三层里找这些驱动文件。
/// 米哈游的游戏在 Steam 上是启动器（HoYoPlay 的 HYP.exe）在安装目录、游戏和驱动在 `games/<游戏> Game/` 下面，
/// 所以要往下找，不是往上找。
pub fn anti_cheat_remind(dir: &Path) -> Vec<&'static str> {
    /// （文件名小写，哪个反作弊）
    const MARKERS: &[(&str, &str)] = &[("hoyokprotect.sys", "HoYoKProtect")];
    fn walk(dir: &Path, depth: u32, budget: &mut u32, found: &mut Vec<&'static str>) {
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        for e in rd.flatten() {
            if *budget == 0 {
                return;
            }
            *budget -= 1;
            let name = e.file_name().to_string_lossy().to_ascii_lowercase();
            let Ok(t) = e.file_type() else { continue };
            if t.is_dir() {
                if depth < 3 {
                    walk(&e.path(), depth + 1, budget, found);
                }
            } else if let Some((_, which)) = MARKERS.iter().find(|(m, _)| *m == name) {
                if !found.contains(which) {
                    found.push(which);
                }
            }
        }
    }
    let mut found = Vec::new();
    // 最多看 20000 个条目：大游戏的资源文件夹很深很大，只是找驱动不用全扫
    walk(dir, 0, &mut 20_000, &mut found);
    found
}

pub fn anti_cheat(path: &Path) -> Vec<&'static str> {
    // （名字小写，是文件夹还是文件，哪个反作弊）
    const MARKERS: &[(&str, bool, &str)] = &[
        ("easyanticheat", true, "EasyAntiCheat"),
        ("start_protected_game.exe", false, "EasyAntiCheat"),
        ("easyanticheat_eos_setup.exe", false, "EasyAntiCheat"),
        ("battleye", true, "BattlEye"),
        ("beservice.exe", false, "BattlEye"),
        ("beservice_x64.exe", false, "BattlEye"),
        ("gameguard", true, "nProtect GameGuard"),
        ("xigncode", true, "XIGNCODE3"),
    ];
    let mut found = Vec::new();
    let exe_name = path.file_name().map(|s| s.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    if exe_name.ends_with("_be.exe") {
        found.push("BattlEye");
    }
    for dir in path.ancestors().skip(1).take(4) {
        let Ok(rd) = std::fs::read_dir(dir) else { continue };
        for e in rd.flatten().take(10_000) {
            let name = e.file_name().to_string_lossy().to_ascii_lowercase();
            let is_dir = e.file_type().is_ok_and(|t| t.is_dir());
            for (marker, want_dir, which) in MARKERS {
                if name == *marker && is_dir == *want_dir && !found.contains(which) {
                    found.push(which);
                }
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 导出名照 PE 规范是排好序的，二分找；没有导出表、文件坏了、文件没有都答 false（B96）
    #[test]
    fn exported_names_are_found() {
        let dir = std::env::temp_dir().join(format!("keainie-exports-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let write = |name: &str, bytes: &[u8]| {
            let p = dir.join(name);
            std::fs::write(&p, bytes).unwrap();
            p
        };
        let names = vec!["Cr_z_adler32", "GetHandleVerifier", "IsSandboxedProcess", "napi_open", "uv_loop_init"];
        let exe = write("app.exe", &Fake { exports: names.clone(), ..Fake::default() }.build());
        for name in &names {
            assert!(exports(&exe, name), "{name}");
        }
        for name in ["GetHandleVerifie", "GetHandleVerifierX", "gethandleverifier", "A", "zzz", ""] {
            assert!(!exports(&exe, name), "{name} 不该找到");
        }
        // 32 位、只导出一个
        let one = write(
            "one.exe",
            &Fake { pe64: false, machine: 0x14c, exports: vec!["GetHandleVerifier"], ..Fake::default() }.build(),
        );
        assert!(exports(&one, "GetHandleVerifier"));
        // 没有导出表、文件被截断、不是 PE、文件没有
        let none = write("none.exe", &Fake::default().build());
        assert!(!exports(&none, "GetHandleVerifier"));
        let full = Fake { exports: names.clone(), ..Fake::default() }.build();
        let cut = write("cut.exe", &full[..0x408]);
        assert!(!exports(&cut, "uv_loop_init"));
        let text = write("text.exe", b"not a program");
        assert!(!exports(&text, "GetHandleVerifier"));
        assert!(!exports(&dir.join("missing.exe"), "GetHandleVerifier"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 读程序头出错带类型，照 `Words` 说（ADR 0213 第二十四轮、ADR 0260）：8 种都真的造出来，中文和以前一字不差
    #[test]
    fn pe_errors_have_a_type_and_follow_words() {
        let kind = |e: &anyhow::Error| {
            e.downcast_ref::<PeError>().map(|e| format!("{e:?}").split([' ', '{', '(']).next().unwrap().to_string())
        };
        // 打不开：带路径，Mac 的原因在后面
        let missing = std::env::temp_dir().join(format!("keainie-no-such-{}.exe", std::process::id()));
        let error = read(&missing).unwrap_err();
        assert_eq!(kind(&error).as_deref(), Some("Open"));
        assert!(format!("{error:#}").starts_with(&format!("打不开 {}: ", missing.display())), "{error:#}");
        // 头坏了的几种
        let dos = |pe_at: u32| {
            let mut b = vec![0u8; 64];
            b[..2].copy_from_slice(b"MZ");
            b[0x3c..0x40].copy_from_slice(&pe_at.to_le_bytes());
            b
        };
        let coff = |sections: u16, optional: u16| {
            let mut b = dos(0x40);
            b.extend_from_slice(b"PE\0\0");
            let mut c = [0u8; 20];
            c[..2].copy_from_slice(&0x8664u16.to_le_bytes());
            c[2..4].copy_from_slice(&sections.to_le_bytes());
            c[16..18].copy_from_slice(&optional.to_le_bytes());
            b.extend_from_slice(&c);
            b
        };
        let mut bad_magic = coff(0, 2);
        bad_magic.extend_from_slice(&[0, 0]);
        let mut no_sections = coff(1, 2);
        no_sections.extend_from_slice(&0x20bu16.to_le_bytes());
        let mut header_cut = dos(0x40);
        header_cut.extend_from_slice(b"PE\0\0");
        for (bytes, want_kind, want) in [
            (b"MZ".to_vec(), "ShortFile", "文件太短"),
            (vec![0u8; 64], "MissingMz", "开头不是 MZ"),
            (header_cut, "IncompleteHeader", "PE 头不完整"),
            (coff(0, 0xf0), "IncompleteOptionalHeader", "可选头不完整"),
            (bad_magic, "UnknownOptionalHeader", "可选头的类型不认识"),
            (no_sections, "IncompleteSectionTable", "节表不完整"),
        ] {
            let error = parse_bytes(&bytes).unwrap_err();
            assert_eq!(kind(&error).as_deref(), Some(want_kind), "{want}");
            assert_eq!(format!("{error:#}"), want);
        }
        // 认不出：外面一层带路径，里面那层是原因；{:#} 和以前的 with_context 一样
        let file = std::env::temp_dir().join(format!("keainie-not-pe-{}.exe", std::process::id()));
        std::fs::write(&file, vec![0u8; 64]).unwrap();
        let error = read(&file).unwrap_err();
        std::fs::remove_file(&file).unwrap();
        assert_eq!(kind(&error).as_deref(), Some("Unrecognized"));
        assert_eq!(format!("{error:#}"), format!("{} 不是能识别的 Windows 程序: 开头不是 MZ", file.display()));
        // 给了字照字说
        let words = Words {
            open_failed: "cannot open %@".into(),
            unrecognized: "%@ is not a program".into(),
            ..Words::default()
        };
        let opened = PeError::Open { path: "/x.exe".into(), source: std::io::Error::other("why") };
        assert_eq!(opened.say(&words), "cannot open /x.exe");
        assert_eq!(
            PeError::Unrecognized { path: "/y.exe".into(), source: Box::new(PeError::MissingMz) }.say(&words),
            "/y.exe is not a program"
        );
    }

    /// 拼一个最小的 PE 文件：一个节（.rdata），里面放导入表、延迟导入表和版本资源。
    pub(crate) struct Fake {
        pub machine: u16,
        pub pe64: bool,
        pub subsystem: u16,
        pub dll: bool,
        pub imports: Vec<&'static str>,
        pub delay: Vec<&'static str>,
        pub version: Vec<(&'static str, &'static str)>,
        pub clr: bool,
        pub extra_section: Option<&'static str>,
        pub overlay: Vec<u8>,
        /// 其他资源：（类型，ID，数据）
        pub resources: Vec<(u32, u32, Vec<u8>)>,
        /// 导出的函数名，照写的次序放进名字表（规范要排好序，测试可以故意不排）
        pub exports: Vec<&'static str>,
    }

    impl Default for Fake {
        fn default() -> Self {
            Fake {
                machine: 0x8664,
                pe64: true,
                subsystem: SUBSYSTEM_GUI,
                dll: false,
                imports: vec!["KERNEL32.dll"],
                delay: vec![],
                version: vec![],
                clr: false,
                extra_section: None,
                overlay: vec![],
                resources: vec![],
                exports: vec![],
            }
        }
    }

    fn put16(b: &mut [u8], at: usize, v: u16) {
        b[at..at + 2].copy_from_slice(&v.to_le_bytes());
    }
    fn put32(b: &mut [u8], at: usize, v: u32) {
        b[at..at + 4].copy_from_slice(&v.to_le_bytes());
    }
    fn utf16(s: &str) -> Vec<u8> {
        s.encode_utf16().chain([0]).flat_map(|u| u.to_le_bytes()).collect()
    }
    fn pad4(b: &mut Vec<u8>) {
        while !b.len().is_multiple_of(4) {
            b.push(0);
        }
    }

    /// 版本资源的一块。
    fn vblock(key: &str, value: &[u8], text: bool, kids: &[Vec<u8>]) -> Vec<u8> {
        let mut b = vec![0u8; 6];
        b.extend(utf16(key));
        pad4(&mut b);
        b.extend(value);
        pad4(&mut b);
        for k in kids {
            b.extend(k);
            pad4(&mut b);
        }
        let len = b.len() as u16;
        put16(&mut b, 0, len);
        let vlen = if text { (value.len() / 2) as u16 } else { value.len() as u16 };
        put16(&mut b, 2, vlen);
        put16(&mut b, 4, u16::from(text));
        b
    }

    pub(crate) fn version_blob(strings: &[(&str, &str)]) -> Vec<u8> {
        let strs: Vec<Vec<u8>> = strings.iter().map(|(k, v)| vblock(k, &utf16(v), true, &[])).collect();
        let table = vblock("040904b0", &[], true, &strs);
        let sfi = vblock("StringFileInfo", &[], true, &[table]);
        let fixed = [0u8; 52];
        vblock("VS_VERSION_INFO", &fixed, false, &[sfi])
    }

    impl Fake {
        pub(crate) fn build(&self) -> Vec<u8> {
            const SECT_VA: u32 = 0x1000;
            const SECT_RAW: usize = 0x400;
            let opt_size: usize = if self.pe64 { 240 } else { 224 };
            let nsect = 1 + usize::from(self.extra_section.is_some());
            // 节里的内容
            let mut s: Vec<u8> = Vec::new();
            let rva = |off: usize| SECT_VA + off as u32;
            // 导入表：描述符数组，后面是名字
            let imp_at = s.len();
            s.resize(imp_at + 20 * (self.imports.len() + 1), 0);
            for (i, name) in self.imports.iter().enumerate() {
                let n = s.len();
                s.extend(name.as_bytes());
                s.push(0);
                let r = rva(n);
                put32(&mut s, imp_at + 20 * i + 12, r);
            }
            pad4(&mut s);
            let delay_at = s.len();
            s.resize(delay_at + 32 * (self.delay.len() + 1), 0);
            for (i, name) in self.delay.iter().enumerate() {
                let n = s.len();
                s.extend(name.as_bytes());
                s.push(0);
                put32(&mut s, delay_at + 32 * i, 1);
                let r = rva(n);
                put32(&mut s, delay_at + 32 * i + 4, r);
            }
            pad4(&mut s);
            // 资源：类型目录 → 名字目录 → 语言目录（0x409）→ 数据项 → 数据
            let res_at = s.len();
            let mut items = self.resources.clone();
            if !self.version.is_empty() {
                items.push((RT_VERSION, 1, version_blob(&self.version)));
            }
            let has_res = !items.is_empty();
            if has_res {
                s.extend(rsrc(&items, rva(res_at)));
            }
            pad4(&mut s);
            let clr_at = s.len();
            if self.clr {
                s.extend([0u8; 72]);
            }
            // 导出表：40 字节的目录，后面是名字指针表、序号表、名字
            let exp_at = s.len();
            if !self.exports.is_empty() {
                let n = self.exports.len();
                s.resize(exp_at + 40 + 6 * n, 0);
                put32(&mut s, exp_at + 24, n as u32);
                put32(&mut s, exp_at + 32, rva(exp_at + 40));
                put32(&mut s, exp_at + 36, rva(exp_at + 40 + 4 * n));
                for (i, name) in self.exports.iter().enumerate() {
                    let at = s.len();
                    s.extend(name.as_bytes());
                    s.push(0);
                    let r = rva(at);
                    put32(&mut s, exp_at + 40 + 4 * i, r);
                    put16(&mut s, exp_at + 40 + 4 * n + 2 * i, i as u16);
                }
                pad4(&mut s);
            }
            let raw_size = s.len().div_ceil(0x200) * 0x200;
            s.resize(raw_size, 0);

            let pe_off = 0x80usize;
            let mut b = vec![0u8; SECT_RAW];
            b[0..2].copy_from_slice(b"MZ");
            put32(&mut b, 0x3c, pe_off as u32);
            b[pe_off..pe_off + 4].copy_from_slice(b"PE\0\0");
            let c = pe_off + 4;
            put16(&mut b, c, self.machine);
            put16(&mut b, c + 2, nsect as u16);
            put16(&mut b, c + 16, opt_size as u16);
            put16(&mut b, c + 18, if self.dll { 0x2022 } else { 0x0022 });
            let o = c + 20;
            put16(&mut b, o, if self.pe64 { 0x20b } else { 0x10b });
            if self.pe64 {
                b[o + 24..o + 32].copy_from_slice(&0x1_4000_0000u64.to_le_bytes());
            } else {
                put32(&mut b, o + 28, 0x40_0000);
            }
            put32(&mut b, o + 60, SECT_RAW as u32);
            put16(&mut b, o + 68, self.subsystem);
            let (nd, dd) = if self.pe64 { (108, 112) } else { (92, 96) };
            put32(&mut b, o + nd, 16);
            let mut set_dir = |i: usize, r: u32, size: u32| {
                put32(&mut b, o + dd + 8 * i, r);
                put32(&mut b, o + dd + 8 * i + 4, size);
            };
            set_dir(1, rva(imp_at), 20);
            if !self.exports.is_empty() {
                set_dir(0, rva(exp_at), 40);
            }
            if !self.delay.is_empty() {
                set_dir(13, rva(delay_at), 32);
            }
            if has_res {
                set_dir(2, rva(res_at), 72);
            }
            if self.clr {
                set_dir(14, rva(clr_at), 72);
            }
            let sh = o + opt_size;
            b[sh..sh + 6].copy_from_slice(b".rdata");
            put32(&mut b, sh + 8, raw_size as u32);
            put32(&mut b, sh + 12, SECT_VA);
            put32(&mut b, sh + 16, raw_size as u32);
            put32(&mut b, sh + 20, SECT_RAW as u32);
            if let Some(name) = self.extra_section {
                let sh2 = sh + 40;
                b[sh2..sh2 + name.len()].copy_from_slice(name.as_bytes());
                put32(&mut b, sh2 + 12, SECT_VA + raw_size as u32 + 0x1000);
            }
            b.extend(s);
            b.extend(&self.overlay);
            b
        }
    }

    /// 按规范拼资源树：类型按 ID 排序，每项一个名字目录项和一个语言目录项。`base` 是资源段开头的 RVA。
    fn rsrc(items: &[(u32, u32, Vec<u8>)], base: u32) -> Vec<u8> {
        let mut by_type: std::collections::BTreeMap<u32, Vec<(u32, &Vec<u8>)>> = Default::default();
        for (t, id, d) in items {
            by_type.entry(*t).or_default().push((*id, d));
        }
        let dir_size = |n: usize| 16 + 8 * n;
        // 先排目录的位置：根、每个类型的名字目录、每一项的语言目录、数据项，最后是数据
        let mut off = dir_size(by_type.len());
        let mut name_dirs = Vec::new();
        for list in by_type.values() {
            name_dirs.push(off);
            off += dir_size(list.len());
        }
        let n = items.len();
        let lang_dirs: Vec<usize> = (0..n).map(|i| off + i * dir_size(1)).collect();
        off += n * dir_size(1);
        let entries: Vec<usize> = (0..n).map(|i| off + i * 16).collect();
        off += n * 16;
        let mut r = vec![0u8; off];
        put16(&mut r, 14, by_type.len() as u16);
        let mut k = 0;
        for (ti, (t, list)) in by_type.iter().enumerate() {
            put32(&mut r, 16 + 8 * ti, *t);
            put32(&mut r, 20 + 8 * ti, name_dirs[ti] as u32 | 0x8000_0000);
            let nd = name_dirs[ti];
            put16(&mut r, nd + 14, list.len() as u16);
            for (ni, (id, data)) in list.iter().enumerate() {
                put32(&mut r, nd + 16 + 8 * ni, *id);
                put32(&mut r, nd + 20 + 8 * ni, lang_dirs[k] as u32 | 0x8000_0000);
                let ld = lang_dirs[k];
                put16(&mut r, ld + 14, 1);
                put32(&mut r, ld + 16, 0x409);
                put32(&mut r, ld + 20, entries[k] as u32);
                pad4(&mut r);
                let at = r.len();
                r.extend(data.iter());
                put32(&mut r, entries[k], base + at as u32);
                put32(&mut r, entries[k] + 4, data.len() as u32);
                k += 1;
            }
        }
        r
    }

    /// 图标组：每张（宽，高，位数，RT_ICON 的 ID）。
    fn icon_group(entries: &[(u8, u8, u16, u16)]) -> Vec<u8> {
        let mut g = vec![0, 0, 1, 0];
        g.extend((entries.len() as u16).to_le_bytes());
        for (w, h, bits, id) in entries {
            g.extend([*w, *h, 0, 0]);
            g.extend(1u16.to_le_bytes());
            g.extend(bits.to_le_bytes());
            g.extend(100u32.to_le_bytes());
            g.extend(id.to_le_bytes());
        }
        g
    }

    #[test]
    fn extracts_the_biggest_icon() {
        let png = [b"\x89PNG\r\n\x1a\n".as_slice(), &[7u8; 40]].concat();
        let f = Fake {
            version: vec![("ProductName", "Icon Test")],
            resources: vec![
                (RT_ICON, 1, vec![1u8; 40]),
                (RT_ICON, 2, vec![2u8; 60]),
                (RT_ICON, 3, png.clone()),
                (RT_ICON, 4, vec![4u8; 50]),
                // 第一个图标组：32×32 8 位、48×48 32 位、256×256（宽高写 0）32 位、48×48 8 位
                (RT_GROUP_ICON, 101, icon_group(&[(32, 32, 8, 1), (48, 48, 32, 2), (0, 0, 32, 3), (48, 48, 8, 4)])),
                // 后面的组不用
                (RT_GROUP_ICON, 200, icon_group(&[(16, 16, 4, 1)])),
            ],
            ..Default::default()
        };
        let b = f.build();
        // 版本资源照样读得到
        assert_eq!(pe(&b).product(), Some("Icon Test"));
        let ico = icon_bytes(&b).unwrap().unwrap();
        assert_eq!(&ico[..6], &[0, 0, 1, 0, 1, 0]);
        assert_eq!((ico[6], ico[7]), (0, 0));
        assert_eq!(le32(&ico, 14), Some(png.len() as u32));
        assert_eq!(le32(&ico, 18), Some(22));
        assert_eq!(&ico[22..], &png[..]);
        // 快捷方式说的第几个、哪个编号；没有那一个的用第一个
        let at = |index| icon_from(&&b[..], index).unwrap().unwrap()[6];
        assert_eq!([at(0), at(1), at(-200), at(-100), at(9), at(-9)], [0, 16, 16, 0, 0, 0]);
        // 从 .ico 里挑最大的一张，图还是那张图
        let mut file = vec![0, 0, 1, 0, 2, 0];
        for (side, size, at) in [(16u8, 8u32, 38u32), (0, png.len() as u32, 46)] {
            file.extend([side, side, 0, 0, 1, 0, 32, 0]);
            file.extend(size.to_le_bytes());
            file.extend(at.to_le_bytes());
        }
        file.extend([1; 8]);
        file.extend(&png);
        let best = ico_best(&&file[..]).unwrap();
        assert_eq!((best[6], &best[22..]), (0, &png[..]));
        for cut in 0..file.len() {
            let _ = ico_best(&&file[..cut]);
        }
        file[38 - 8..38 - 4].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(ico_best(&&file[..]), None);
        // 没有图标资源、不是 PE
        assert_eq!(icon_bytes(&Fake::default().build()).unwrap(), None);
        let mut dos = vec![0u8; 64];
        dos[..2].copy_from_slice(b"MZ");
        assert_eq!(icon_bytes(&dos).unwrap(), None);
        // 截断、改坏都不 panic
        for n in 0..b.len() {
            let _ = icon_bytes(&b[..n]);
        }
        for i in (0..b.len()).step_by(3) {
            let mut m = b.clone();
            m[i] ^= 0xFF;
            let _ = icon_bytes(&m);
        }
    }

    fn pe(b: &[u8]) -> PeInfo {
        match parse_bytes(b).unwrap() {
            Exe::Pe(p) => p,
            other => panic!("不是 PE：{other:?}"),
        }
    }

    #[test]
    fn reads_arch_subsystem_imports_and_version() {
        let f = Fake {
            imports: vec!["KERNEL32.dll", "d3d11.dll", "DXGI.dll", "USER32.dll"],
            delay: vec!["XInput1_4.dll"],
            version: vec![("CompanyName", "Example"), ("ProductName", "Example Game"), ("FileVersion", "1.2.3")],
            ..Default::default()
        };
        let p = pe(&f.build());
        assert_eq!(p.arch, "x86_64");
        assert!(p.gui() && !p.dll && !p.dotnet);
        assert_eq!(p.imports, ["d3d11.dll", "dxgi.dll", "kernel32.dll", "user32.dll", "xinput1_4.dll"]);
        assert_eq!(p.product(), Some("Example Game"));
        assert_eq!(p.version["FileVersion"], "1.2.3");
        assert_eq!(p.graphics_apis(), ["d3d11", "dxgi"]);
        assert_eq!(p.installer, None);
    }

    #[test]
    fn reads_32_bit_console_dotnet_and_dll() {
        let f = Fake { machine: 0x14c, pe64: false, subsystem: SUBSYSTEM_CONSOLE, clr: true, ..Default::default() };
        let p = pe(&f.build());
        assert_eq!(p.arch, "i386");
        assert!(!p.gui() && p.dotnet && p.product().is_none());
        let p = pe(&Fake { dll: true, machine: 0xaa64, ..Default::default() }.build());
        assert!(p.dll);
        assert_eq!(p.arch, "arm64");
    }

    #[test]
    fn recognizes_installers() {
        let inno =
            Fake { version: vec![("Comments", "This installation was built with Inno Setup.")], ..Default::default() };
        assert_eq!(pe(&inno.build()).installer, Some("inno"));
        let burn = Fake { extra_section: Some(".wixburn"), ..Default::default() };
        assert_eq!(pe(&burn.build()).installer, Some("wix-burn"));
        let mut overlay = vec![0u8; 512 * 3];
        overlay[512 + 4..512 + 20].copy_from_slice(b"\xef\xbe\xad\xdeNullsoftInst");
        let nsis = Fake { overlay, ..Default::default() };
        assert_eq!(pe(&nsis.build()).installer, Some("nsis"));
        // 标记不在 512 字节对齐的位置上：不算
        let mut overlay = vec![0u8; 512 * 3];
        overlay[100..116].copy_from_slice(b"\xef\xbe\xad\xdeNullsoftInst");
        assert_eq!(pe(&Fake { overlay, ..Default::default() }.build()).installer, None);
    }

    #[test]
    fn legacy_and_non_executables() {
        let mut dos = vec![0u8; 128];
        dos[..2].copy_from_slice(b"MZ");
        assert!(matches!(parse_bytes(&dos).unwrap(), Exe::Dos));
        put32(&mut dos, 0x3c, 0x40);
        dos[0x40..0x42].copy_from_slice(b"NE");
        assert!(matches!(parse_bytes(&dos).unwrap(), Exe::Ne));
        assert!(parse_bytes(b"#!/bin/sh\necho hi\n").is_err());
        assert!(parse_bytes(b"MZ").is_err());
    }

    #[test]
    fn rejects_an_incomplete_section_table() {
        for pe64 in [false, true] {
            let b = Fake { pe64, ..Default::default() }.build();
            let pe_off = le32(&b, 0x3c).unwrap() as usize;
            let opt_size = usize::from(le16(&b, pe_off + 20).unwrap());
            let table = pe_off + 24 + opt_size;
            for end in table..table + 40 {
                assert!(parse_bytes(&b[..end]).is_err(), "截到 {end} 字节");
                assert!(icon_bytes(&b[..end]).is_err());
            }
            assert!(matches!(parse_bytes(&b), Ok(Exe::Pe(_))));
        }
    }

    #[test]
    fn preserves_fields_across_100000_header_variations() {
        let mut b = Fake::default().build();
        let coff = le32(&b, 0x3c).unwrap() as usize + 4;
        let mut state = 0x50_45_32_u32;
        for _ in 0..100_000 {
            state = state.wrapping_mul(1664525).wrapping_add(1013904223);
            let subsystem = (state >> 16) as u16;
            let dll = state & 1 != 0;
            put16(&mut b, coff + 20 + 68, subsystem);
            put16(&mut b, coff + 18, if dll { 0x2022 } else { 0x0022 });
            let info = pe(&b);
            assert_eq!((info.subsystem, info.dll), (subsystem, dll));
        }
    }

    /// 坏文件不能让解析 panic：把好文件截断在每个长度、把每个字节改掉都试一遍。
    #[test]
    fn damaged_files_do_not_panic() {
        let good = Fake {
            imports: vec!["d3d9.dll"],
            delay: vec!["winmm.dll"],
            version: vec![("ProductName", "X")],
            clr: true,
            ..Default::default()
        }
        .build();
        for len in 0..good.len() {
            let _ = parse_bytes(&good[..len]);
        }
        for i in 0..good.len().min(4096) {
            for v in [0x00, 0xff, 0x7f, 0x80] {
                let mut b = good.clone();
                b[i] = v;
                let _ = parse_bytes(&b);
            }
        }
    }

    #[test]
    fn finds_copy_protection_markers() {
        let root = std::env::temp_dir().join(format!("keainie-pe-cp-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let touch = |rel: &str| {
            let p = root.join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, b"x").unwrap();
            p
        };
        // 干净的光盘：只有安装程序和普通文件
        let setup = touch("clean/SETUP.EXE");
        touch("clean/DATA/protect.dll"); // 单独一个 protect.dll 不算 StarForce
        touch("clean/README.TXT");
        assert!(copy_protection(&root.join("clean"), 1).is_empty());
        let _ = setup;
        // SafeDisc：游戏 exe 旁边的 .ICD；ISO9660 的 ;1 版本号也认
        touch("safedisc/GAME.EXE");
        touch("safedisc/GAME.ICD;1");
        assert_eq!(copy_protection(&root.join("safedisc"), 0), ["SafeDisc"]);
        // TAGES 的驱动在下一层：depth 0 看不到，depth 1 看得到
        touch("tages/NT/LEMSGT.SYS");
        assert!(copy_protection(&root.join("tages"), 0).is_empty());
        assert_eq!(copy_protection(&root.join("tages"), 1), ["TAGES"]);
        // StarForce 要两个 protect.* 在同一个文件夹；LaserLock 的文件夹；SecuROM 的 CMS 库；按固定顺序列出
        touch("many/protect.dll");
        touch("many/Protect.EXE");
        touch("many/LASERLOK/x.bin");
        touch("many/CMS32_NT.DLL");
        touch("many/Bin/DPlayerX.dll");
        assert_eq!(copy_protection(&root.join("many"), 1), ["SafeDisc", "SecuROM", "StarForce", "LaserLock"]);
        // inspect 只看 exe 所在的文件夹
        let exe = root.join("safedisc/GAME.EXE");
        std::fs::write(&exe, Fake::default().build()).unwrap();
        assert_eq!(inspect(&exe).unwrap().copy_protection, ["SafeDisc"]);
        let deep = root.join("tages/game.exe");
        std::fs::write(&deep, Fake::default().build()).unwrap();
        assert!(inspect(&deep).unwrap().copy_protection.is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn finds_remind_only_anti_cheat_below_the_launcher() {
        // 绝区零的 Steam 版：启动器 HYP.exe 在安装目录，驱动在 games/ZenlessZoneZero Game/ 下面
        let root = std::env::temp_dir().join(format!("keainie-pe-remind-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let game = root.join("games").join("ZenlessZoneZero Game");
        std::fs::create_dir_all(&game).unwrap();
        std::fs::write(game.join("HoYoKProtect.sys"), b"driver").unwrap();
        let launcher = root.join("HYP.exe");
        std::fs::write(&launcher, Fake::default().build()).unwrap();
        let exe = game.join("ZenlessZoneZero.exe");
        std::fs::write(&exe, Fake::default().build()).unwrap();
        assert_eq!(anti_cheat_remind(&root), ["HoYoKProtect"]);
        assert_eq!(anti_cheat_remind(&game), ["HoYoKProtect"]);
        // 不算会拒绝的那一类；inspect 两个 exe 都带上提醒
        assert!(anti_cheat(&launcher).is_empty() && anti_cheat(&exe).is_empty());
        assert_eq!(inspect(&launcher).unwrap().anti_cheat_remind, ["HoYoKProtect"]);
        assert_eq!(inspect(&exe).unwrap().anti_cheat_remind, ["HoYoKProtect"]);
        // 太深的不找（只看三层）
        let deep = root.join("x");
        std::fs::create_dir_all(deep.join("a/b/c/d")).unwrap();
        std::fs::write(deep.join("a/b/c/d/HoYoKProtect.sys"), b"").unwrap();
        assert!(anti_cheat_remind(&deep).is_empty());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn finds_anti_cheat_near_the_game() {
        let root = std::env::temp_dir().join(format!("keainie-pe-ac-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let bin = root.join("Game").join("Binaries").join("Win64");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::create_dir_all(root.join("Game").join("EasyAntiCheat")).unwrap();
        let exe = bin.join("Game-Win64-Shipping.exe");
        std::fs::write(&exe, Fake::default().build()).unwrap();
        assert_eq!(anti_cheat(&exe), ["EasyAntiCheat"]);
        let be = root.join("Other").join("Game_BE.exe");
        std::fs::create_dir_all(be.parent().unwrap()).unwrap();
        std::fs::write(&be, Fake::default().build()).unwrap();
        assert_eq!(anti_cheat(&be), ["BattlEye"]);
        let setup = root.join("Other").join("MyGame-Setup.exe");
        std::fs::write(&setup, Fake::default().build()).unwrap();
        let i = inspect(&setup).unwrap();
        assert!(i.named_like_installer && i.installer() && !i.uninstaller && i.anti_cheat.is_empty());
        // 只有说明里写着的：用户双击的那一个算，装出来的程序里不算
        for (name, said) in [("7z2606-x64.exe", "7-Zip Installer"), ("Compiler.exe", "Foo Setup Studio")] {
            let exe = root.join("Other").join(name);
            std::fs::write(&exe, Fake { version: vec![("FileDescription", said)], ..Default::default() }.build())
                .unwrap();
            let i = inspect(&exe).unwrap();
            assert!(i.named_like_installer && i.installer() && !i.installer_among_programs(), "{name}");
        }
        assert!(i.installer_among_programs());
        // 卸载程序不算安装程序，哪怕文件头是安装包格式（Steam 的 uninstall.exe 是 NSIS）
        let mut overlay = vec![0u8; 1024];
        overlay[4..20].copy_from_slice(b"\xef\xbe\xad\xdeNullsoftInst");
        for name in ["uninstall.exe", "Uninstall Game.exe", "unins000.exe", "uninst.exe"] {
            let p = root.join("Other").join(name);
            std::fs::write(&p, Fake { overlay: overlay.clone(), ..Default::default() }.build()).unwrap();
            let i = inspect(&p).unwrap();
            assert!(i.uninstaller && !i.named_like_installer && !i.installer(), "{name}");
            assert_eq!(i.pe().unwrap().installer, Some("nsis"), "{name}");
        }
        let _ = std::fs::remove_dir_all(&root);
    }
}
