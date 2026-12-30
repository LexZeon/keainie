// SPDX-License-Identifier: LGPL-2.1-or-later
//! 底座自己放 exe、dll（ADR 0139）：和程序自己调用 `NtCreateSection(SEC_IMAGE)`、`NtMapViewOfSection` 走同一条路，
//! 程序查得到、能改，查到的和真 Windows 一样。接导入的函数照 Windows 加载程序的做法写进去。不执行，所以 arm64 上也能用。

use crate::calls::Calls;
use crate::files::MacFile;
use base_nt::process::ThisProcess;
use base_nt::{Host, Status};
use base_pe::{Export, Image, Import, Imported, DIR_DELAY_IMPORT};
use std::collections::BTreeMap;
use std::ops::Range;
use std::path::Path;
use std::{fmt, io};

#[derive(Debug)]
pub enum Error {
    Image(base_pe::Error),
    /// 系统不给内存，或者不让改权限
    Memory(io::Error),
    /// 命令行这些放不下，或者里面有 0
    Start(base_nt::start::Error),
    /// 没有程序要用的 dll，或者 dll 里没有它要用的函数
    Missing(String),
    /// 没错，但底座还没做
    Unsupported(&'static str),
    /// 读不了文件
    File(std::path::PathBuf, io::Error),
    /// ADR 0391：运行时登记以外的启动都要接上共用账本。
    Registry(io::Error),
    /// 系统调用的规则说不行
    Status(Status),
    /// 链接时没有把低地址留出来：那一段实际在哪，整个程序被挪了多少（PIE 会被挪）
    NotLow {
        at: usize,
        slide: isize,
    },
}

// ADR 0260：库的 Display 留原文，命令行报错时再按用户的语言取。成功路径只传键。
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message(crate::texts::original))
    }
}

impl Error {
    pub(crate) fn message(&self, text: fn(&str, &[String]) -> String) -> String {
        use base_pe::Error as Pe;
        // base_pe 的三个错误带的是静态原文。只在这些字段里查对照，路径和程序给的名字原样传。
        let detail = |what: &str| crate::texts::pe_key(what).map_or_else(|| what.to_string(), |k| text(k, &[]));
        match self {
            Error::Image(e) => match e {
                Pe::NotMz | Pe::NotPe => text("base.not_pe", &[]),
                Pe::Truncated(what) => text("base.cut", &[detail(what)]),
                Pe::Invalid(what) => text("base.invalid", &[detail(what)]),
                Pe::Unsupported(what) => text("base.unsupported", &[detail(what)]),
                Pe::RelocsStripped => text("base.relocations", &[]),
                Pe::RelocPastTheEnd => text("base.invalid", &[text("base.pe.reloc", &[])]),
            },
            Error::Memory(e) => text("base.memory", &[e.to_string()]),
            Error::Start(base_nt::start::Error::TooLong) => text("base.too_long", &[]),
            Error::Start(base_nt::start::Error::ZeroInside) => text("base.nul", &[]),
            Error::Missing(what) => text("base.missing", std::slice::from_ref(what)),
            Error::Unsupported(key) => text("base.unsupported", &[text(key, &[])]),
            Error::File(path, e) => text("base.read", &[path.display().to_string(), e.to_string()]),
            Error::Registry(e) => text("base.registry.persist", &[e.to_string()]),
            Error::Status(status) => format!("{:08X}", status.0),
            Error::NotLow { at, slide } => text("base.address", &[format!("{at:#x}"), format!("{slide:#x}")]),
        }
    }
}

impl std::error::Error for Error {}

impl From<base_pe::Error> for Error {
    fn from(e: base_pe::Error) -> Self {
        Error::Image(e)
    }
}

/// 映像文件的开头，和整个有多大。认文件头用不着整个读进来：以前每个进程为这个留着两份 exe，开一个子进程又读一份，
/// VS Code 的 exe 有 227 MB，十个进程白占 4.5 GB
pub(crate) struct Head {
    bytes: Vec<u8>,
    size: u64,
}

impl Head {
    pub(crate) fn read(path: &Path) -> std::io::Result<Head> {
        use std::io::Read;
        let file = std::fs::File::open(path)?;
        let size = file.metadata()?.len();
        let mut bytes = Vec::new();
        file.take(base_nt::image::HEAD).read_to_end(&mut bytes)?;
        // 边读边变长的，照读到的算
        Ok(Head { size: size.max(bytes.len() as u64), bytes })
    }

    pub(crate) fn image(&self) -> Result<Image<'_>, base_pe::Error> {
        Image::parse_head(&self.bytes, self.size)
    }

    /// `path` 的 CLR 头（.NET 程序才有）。它可以在文件的任何地方，不一定在读进来的这一段里
    #[cfg(target_arch = "x86_64")]
    pub(crate) fn clr(&self, path: &Path) -> Option<base_pe::Clr> {
        use std::os::unix::fs::FileExt;
        let place = self.image().ok()?.clr_header()?;
        let mut header = [0; base_pe::Clr::SIZE];
        std::fs::File::open(path).ok()?.read_exact_at(&mut header, place.start).ok()?;
        Some(base_pe::Clr::parse(&header))
    }
}

/// 放进程序内存里的一个映像。内存归程序（内存表）：放掉它不还内存，程序自己能取消，和真 Windows 一样。
/// 所以只在程序开始执行以前用它查导出、编号。
pub struct Placed {
    range: Range<u64>,
    /// 查导出、系统调用编号时要按文件头找
    head: Head,
}

/// 只放 `path` 这个映像，不接导入：走 ntdll.dll 自己的启动流程时，导入（包括延迟导入）由它的装载器接（ADR 0162）。
///
/// 放不回自己的地址、没改重定位的（40000003）也交给它：真 Windows 的装载器收到这个结果会自己改。给别的处理器的（4000000E）拒绝，
/// 除非 `any_width`：不挑处理器的 .NET 程序，文件头由 ntdll.dll 改成 64 位的。
pub fn map<H: Host<File = MacFile>, P: ThisProcess>(
    calls: &Calls<H, P>,
    path: &Path,
    any_width: bool,
) -> Result<Placed, Error> {
    let head = Head::read(path).map_err(|e| Error::File(path.to_path_buf(), e))?;
    head.image()?;
    let opened = std::fs::File::open(path).map_err(|e| Error::File(path.to_path_buf(), e))?;
    let (range, status) = calls.map_image(opened).map_err(Error::Status)?;
    if status == Status::IMAGE_MACHINE_TYPE_MISMATCH && !any_width {
        let _ = calls.space.unmap_view(range.start);
        return Err(Error::Unsupported("base.machine"));
    }
    Ok(Placed { range, head })
}

/// 放 `path` 这个映像。它要导入的每个东西用 `find` 找地址。
///
/// 放不回自己的地址又要改重定位的（40000003）、给别的处理器的（4000000E），底座的近路还不会处理，拒绝；
/// 中途出错时放好的那一份取消掉，不留在程序的内存里。
pub fn place<H: Host<File = MacFile>, P: ThisProcess>(
    calls: &Calls<H, P>,
    path: &Path,
    mut find: impl FnMut(&Import) -> Result<u64, Error>,
) -> Result<Placed, Error> {
    let head = Head::read(path).map_err(|e| Error::File(path.to_path_buf(), e))?;
    let parsed = head.image()?;
    // 延迟导入要程序里的一段代码在第一次调用时去接，近路没有，先拒绝，别让它跳进没接好的地址（顾问 19:00）
    if parsed.dirs[DIR_DELAY_IMPORT].size != 0 {
        return Err(Error::Unsupported("base.delay"));
    }
    let is_64 = parsed.is_64;
    let opened = std::fs::File::open(path).map_err(|e| Error::File(path.to_path_buf(), e))?;
    let (range, status) = calls.map_image(opened).map_err(Error::Status)?;
    let placed = Placed { range, head };
    let mut bind = || -> Result<(), Error> {
        match status {
            Status::SUCCESS => {}
            Status::IMAGE_MACHINE_TYPE_MISMATCH => return Err(Error::Unsupported("base.machine")),
            _ => return Err(Error::Unsupported("base.rebase")),
        }
        let pointer = if is_64 { 8 } else { 4 };
        for import in placed.image().imports(placed.memory()?)? {
            let address = find(&import)?.to_le_bytes();
            if address[pointer..].iter().any(|b| *b != 0) {
                return Err(base_pe::Error::Invalid("给 32 位映像的地址超过 4 GB").into());
            }
            // imports 已经确认不超出映像
            calls.patch(placed.range.start + u64::from(import.slot), &address[..pointer]).map_err(Error::Status)?;
        }
        Ok(())
    };
    match bind() {
        Ok(()) => Ok(placed),
        Err(e) => {
            let _ = calls.space.unmap_view(placed.range.start);
            Err(e)
        }
    }
}

/// 第 ① 关的近路只认 ntdll.dll（ADR 0133）：要导入的东西从它的导出里按名字找。
/// 按序号导入、转给别的 dll 的导出都还接不了，拒绝并说明，不接错（顾问 19:00）。
pub fn from_ntdll(ntdll: &Placed, import: &Import) -> Result<u64, Error> {
    if !import.dll.eq_ignore_ascii_case("ntdll.dll") {
        return Err(Error::Missing(import.dll.clone()));
    }
    match &import.what {
        Imported::Name(name) => {
            ntdll.export(name)?.ok_or_else(|| Error::Missing(crate::texts::say!("base.export", name, import.dll)))
        }
        Imported::Ordinal(_) => Err(Error::Unsupported("base.ordinal")),
    }
}

impl Placed {
    pub fn base(&self) -> u64 {
        self.range.start
    }

    pub fn size(&self) -> u64 {
        self.range.end - self.range.start
    }

    fn image(&self) -> Image<'_> {
        self.head.image().expect("放的时候读过一遍")
    }

    /// 入口的地址；没有入口的 dll 返回 None。
    pub fn entry(&self) -> Option<u64> {
        let rva = self.image().entry_rva;
        (rva != 0 && u64::from(rva) < self.size()).then(|| self.range.start + u64::from(rva))
    }

    /// 按名字找导出的函数或变量。
    pub fn export(&self, name: &str) -> Result<Option<u64>, Error> {
        match self.image().export(self.memory()?, name)? {
            None => Ok(None),
            Some(Export::Rva(rva)) => Ok((u64::from(rva) < self.size()).then(|| self.range.start + u64::from(rva))),
            Some(Export::Forward(_)) => Err(Error::Unsupported("base.forward")),
        }
    }

    /// 这个映像是 ntdll.dll 时，它用的系统调用编号。
    pub fn system_calls(&self) -> Result<BTreeMap<u32, String>, Error> {
        Ok(base_nt::numbers::read(&self.image(), self.memory()?)?)
    }

    /// 整段内存，只读。程序开始执行以后不能再用：程序可能已经把这块取消了。
    fn memory(&self) -> Result<&[u8], Error> {
        // 有哪一节不让读，碰到就是整个进程崩掉，所以先拒绝
        if self.image().sections.iter().any(|s| !(s.readable() || s.writable() || s.executable())) {
            return Err(Error::Unsupported("base.unreadable"));
        }
        // 安全：程序还没开始执行，映像是刚放好的，各节都能读
        Ok(unsafe { std::slice::from_raw_parts(self.range.start as *const u8, self.size() as usize) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 看文件头时只读开头：程序有多大，进程就白占多大内存的毛病不许回来
    #[test]
    fn only_the_beginning_of_an_image_is_read() {
        let folder = std::env::temp_dir().join(format!("keainie-head-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("large.exe");
        let file = std::fs::File::create(&path).unwrap();
        file.set_len(1 << 30).unwrap();
        let head = Head::read(&path).unwrap();
        assert_eq!((head.bytes.len() as u64, head.size), (base_nt::image::HEAD, 1 << 30));
        assert!(matches!(head.image(), Err(base_pe::Error::NotMz)));
        // 比那一块还短的照样认
        std::fs::write(&path, b"MZ").unwrap();
        let head = Head::read(&path).unwrap();
        assert_eq!((head.bytes.as_slice(), head.size), (b"MZ".as_slice(), 2));
        assert!(Head::read(&folder).is_err());
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
