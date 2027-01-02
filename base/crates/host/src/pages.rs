// SPDX-License-Identifier: LGPL-2.1-or-later
//! 程序的内存在 Mac 上真的是什么：`mmap`、`mprotect`、`munmap`、临时文件、`mach_vm_remap`（公开接口，man mmap、<mach/mach_vm.h>）。

use crate::files::{status_of, MacFile, MOST_AT_ONCE};
use base_nt::space::{Access, Pages, GRANULARITY};
use base_nt::{section, Status};
use std::io;
use std::ops::Range;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::OpenOptionsExt;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError};

/// 这个 Mac 进程的内存。
#[derive(Debug, Clone)]
pub struct MacPages {
    page: u64,
    own: Range<u64>,
}

impl MacPages {
    /// 没有低地址。arm64 的 Mac 程序不许用低 4 GB，只能这样。
    pub fn without_low() -> MacPages {
        // 安全：只是问一个数
        let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
        MacPages { page: page as u64, own: 0..0 }
    }

    /// 带上链接时划给 Windows 的低 8 GB（ADR 0132）。
    #[cfg(target_arch = "x86_64")]
    pub fn new() -> Result<MacPages, crate::Error> {
        use crate::low;
        low::prepare()?;
        Ok(MacPages { own: low::LOW.start as u64..low::LOW.end as u64, ..MacPages::without_low() })
    }

    fn place(at: u64, size: u64, fixed: libc::c_int) -> Option<u64> {
        let flags = libc::MAP_PRIVATE | libc::MAP_ANON | libc::MAP_NORESERVE | fixed;
        // 安全：带 MAP_FIXED 的只有 clear，盖掉的是程序自己的内存；别的都由系统另外挑地方
        let got = unsafe { libc::mmap(at as *mut _, size as usize, libc::PROT_NONE, flags, -1, 0) };
        (got != libc::MAP_FAILED).then_some(got as u64)
    }
}

/// 有名字、几个进程共用的 section 的内存放在哪（ADR 0288）：底座文件夹里的 `named-sections/<号>`
pub(crate) fn shared_section_path(key: u64) -> Option<std::path::PathBuf> {
    Some(crate::base_folder_from(|name| std::env::var_os(name))?.join("named-sections").join(format!("{key:016x}")))
}

/// 共享内存或者文件。两种在 macOS 上都是一个 fd。盘上的文件另记它是哪个（设备号、inode），
/// 还在的时候记在 [`crate::files`] 的映射表里（文件不能截短，ADR 0243）
#[derive(Debug)]
pub struct MacSource(OwnedFd, Option<(u64, u64)>);

impl Drop for MacSource {
    fn drop(&mut self) {
        if let Some(id) = self.1 {
            crate::files::mapped_end(id);
        }
    }
}

impl section::Source for MacSource {
    type File = MacFile;
    /// 哪个盘上的哪个文件、多大、什么时候改过
    type Identity = [i64; 7];

    /// 在临时文件夹里建一个文件，马上删掉名字：只有拿着 fd 的人找得到，都关了就没了。
    ///
    /// 不用 `shm_open`：macOS 不许 POSIX 共享内存映射成可以执行（`mprotect` 加 `PROT_EXEC` 得 EACCES，
    /// 也不许 `MAP_PRIVATE`），映像和 Windows 程序自己要的可执行共享内存都放不了。普通文件映射成共享的，
    /// 可以执行，几个视图也互相看得到写入（2026-12-12 在 macOS 27.2 上 arm64 和 Rosetta 下都试过，ADR 0160）。
    fn memory(size: u64) -> Option<MacSource> {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir();
        loop {
            let path = dir.join(format!("keainie-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
            let file = std::fs::OpenOptions::new().read(true).write(true).create_new(true).mode(0o600).open(&path);
            let file = match file {
                Ok(file) => file,
                // 编号一样的旧进程被强行结束时，可能来不及删掉
                Err(e) if matches!(e.kind(), io::ErrorKind::AlreadyExists | io::ErrorKind::Interrupted) => continue,
                Err(_) => return None,
            };
            // 名字删不掉也不要紧：内容照样只有这个 fd 用，只是临时文件夹里多一个空名字
            let _ = std::fs::remove_file(&path);
            let source = MacSource(file.into(), None);
            return section::Source::grow(&source, size).is_ok().then_some(source);
        }
    }

    /// 有名字的 section 几个进程共用（ADR 0288）：底座文件夹里 `named-sections/<号>` 这个普通文件（和 [`MacSource::memory`] 一样
    /// 能映射成可以执行）。新建时先删掉同号的旧文件（表被删了重建，号会从头数），只有这个用户能读写；表里这一项空出来时删掉
    fn shared(key: u64, size: u64, create: bool) -> Option<MacSource> {
        let path = shared_section_path(key)?;
        let mut options = std::fs::OpenOptions::new();
        options.read(true).write(true).custom_flags(libc::O_NOFOLLOW);
        if create {
            std::fs::create_dir_all(path.parent()?).ok()?;
            let _ = std::fs::remove_file(&path);
            options.create_new(true).mode(0o600);
        }
        let file = options.open(&path).ok()?;
        let source = MacSource(file.into(), None);
        if create {
            section::Source::grow(&source, size).ok()?;
        }
        Some(source)
    }

    fn usual_place(identity: &[i64; 7], size: u64, low: bool) -> Option<u64> {
        crate::homes::place(identity, size, low)
    }

    fn prepared(
        identity: &[i64; 7],
        home: u64,
        size: u64,
        fill: impl FnOnce(&mut [u8]) -> Result<bool, Status>,
    ) -> Result<Option<MacSource>, Status> {
        crate::prepared::open(identity, home, size, fill).map(|file| file.map(|file| MacSource(file.into(), None)))
    }

    /// 放在同一个文件里、内存后面隔开的几页上：拿着这个文件的进程都映射得到。文件不够长的先变长，几个进程一起变也是一样长
    fn marks(&self, size: u64, words: usize) -> Option<section::Marks> {
        let (at, length) = (size.next_multiple_of(MARKS_ALIGNED), words * size_of::<AtomicU64>());
        if (self.stat().ok()?.st_size as u64) < at + length as u64 {
            section::Source::grow(self, at + length as u64).ok()?;
        }
        let both = libc::PROT_READ | libc::PROT_WRITE;
        // 安全：系统另外挑一个地方；文件够长，偏移是 Mac 页的整数倍。还不还由 [`SharedWords`] 管
        let words_at = unsafe {
            libc::mmap(std::ptr::null_mut(), length, both, libc::MAP_SHARED, self.0.as_raw_fd(), at as libc::off_t)
        };
        (words_at != libc::MAP_FAILED).then(|| Box::new(SharedWords { at: words_at.cast(), words }) as section::Marks)
    }

    fn file(file: &MacFile) -> Result<MacSource, Status> {
        // 附加流没有自己的 fd，映射不了（ADR 0402）
        if file.stream().is_some() {
            return Err(Status::NOT_IMPLEMENTED);
        }
        // 安全：file 还开着
        let fd = unsafe { libc::fcntl(file.as_raw_fd(), libc::F_DUPFD_CLOEXEC, 0) };
        if fd < 0 {
            return Err(status_of(&io::Error::last_os_error()));
        }
        // 安全：刚打开的，没有别人在用。登记失败时也要关掉。
        let fd = unsafe { OwnedFd::from_raw_fd(fd) };
        let id = file.id();
        if let Some(id) = id {
            crate::files::mapped_begin(id)?;
        }
        Ok(MacSource(fd, id))
    }

    fn hold_image(&self) -> Result<Option<Box<dyn Send + Sync>>, Status> {
        let Some(id) = self.1 else { return Ok(None) };
        Ok(Some(Box::new(crate::files::ImageUse::begin(id)?)))
    }

    fn size(&self) -> Result<u64, Status> {
        let stat = self.stat()?;
        // 开着符号链接自己的：Mac 的大小是里头那条路径有多长，Windows 看是空的，映射不了（真 Windows Server 2025：1006）
        Ok(if stat.st_mode & libc::S_IFMT == libc::S_IFLNK { 0 } else { stat.st_size as u64 })
    }

    /// 问 macOS 这个 fd 是哪个文件（`man fcntl` 的 F_GETPATH）。临时文件夹里删了名字的共享内存问不出来
    fn origin(&self) -> Option<std::path::PathBuf> {
        let mut path = [0u8; libc::PATH_MAX as usize];
        // 安全：fd 开着，地方有 PATH_MAX 个字节，F_GETPATH 写的就是这么长以内、以 0 结尾的路径
        if unsafe { libc::fcntl(self.0.as_raw_fd(), libc::F_GETPATH, path.as_mut_ptr()) } < 0 {
            return None;
        }
        let end = path.iter().position(|b| *b == 0)?;
        Some(std::path::PathBuf::from(std::ffi::OsStr::from_bytes(&path[..end])))
    }

    fn identity(&self) -> Result<[i64; 7], Status> {
        let s = self.stat()?;
        let changed = [s.st_mtime, s.st_mtime_nsec, s.st_ctime, s.st_ctime_nsec];
        Ok([s.st_dev.into(), s.st_ino as i64, s.st_size, changed[0], changed[1], changed[2], changed[3]])
    }

    fn read(&self, at: u64, out: &mut [u8]) -> Result<usize, Status> {
        let mut done = 0;
        while done < out.len() {
            let rest = &mut out[done..];
            let most = rest.len().min(MOST_AT_ONCE);
            // 安全：只写进 rest
            let got = unsafe {
                libc::pread(self.0.as_raw_fd(), rest.as_mut_ptr().cast(), most, (at + done as u64) as libc::off_t)
            };
            match got {
                0 => break,
                1.. => done += got as usize,
                _ => match io::Error::last_os_error() {
                    e if e.kind() == io::ErrorKind::Interrupted => {}
                    e => return Err(status_of(&e)),
                },
            }
        }
        Ok(done)
    }

    fn edit<R>(&self, size: u64, change: impl FnOnce(&mut [u8]) -> R) -> Result<R, Status> {
        let (size, both) = (size as usize, libc::PROT_READ | libc::PROT_WRITE);
        // 安全：系统另外挑一个地方；用完就还，中间没有别人碰（见 Source::edit）。大小和建的时候一样，不会碰到末尾以外
        unsafe {
            let at = libc::mmap(std::ptr::null_mut(), size, both, libc::MAP_SHARED, self.0.as_raw_fd(), 0);
            if at == libc::MAP_FAILED {
                return Err(Status::NO_MEMORY);
            }
            let result = change(std::slice::from_raw_parts_mut(at.cast(), size));
            libc::munmap(at, size);
            Ok(result)
        }
    }

    fn grow(&self, size: u64) -> Result<(), Status> {
        // q_section.h 的 file_grows、file_smaller：小映射不截文件。上次问大小以后，
        // 另一把句柄可能已把文件加得更长。匿名共享内存没有原文件，不用登记。
        let _length = self.1.map(crate::shared::lock_length).transpose().map_err(|e| status_of(&e))?;
        if self.1.is_some() && self.size()? >= size {
            return Ok(());
        }
        // 安全：只和自己的 fd 有关
        if unsafe { libc::ftruncate(self.0.as_raw_fd(), size as libc::off_t) } != 0 {
            return Err(status_of(&io::Error::last_os_error()));
        }
        Ok(())
    }
}

/// Mac 的页，Apple 芯片上是 16 KB
const MARKS_ALIGNED: u64 = 0x4000;

/// 几个进程一起看的一片字（[`section::Source::marks`]），用完还给 Mac
struct SharedWords {
    at: *mut AtomicU64,
    words: usize,
}
// 安全：里面只有原子的字，哪条线程都能碰
unsafe impl Send for SharedWords {}
unsafe impl Sync for SharedWords {}
impl std::ops::Deref for SharedWords {
    type Target = [AtomicU64];
    fn deref(&self) -> &[AtomicU64] {
        // 安全：映射着 `words` 个字，丢掉以前一直在；文件只会变长
        unsafe { std::slice::from_raw_parts(self.at, self.words) }
    }
}
impl Drop for SharedWords {
    fn drop(&mut self) {
        // 安全：自己映射的，没有别人还指着
        unsafe { libc::munmap(self.at.cast(), self.words * size_of::<AtomicU64>()) };
    }
}

impl MacSource {
    /// 别的进程交过来的共享内存、文件（[`crate::peer`]）。是文件的（`file`）照样记着它有映射（[`crate::files::mapped_begin`]）
    pub fn handed_over(fd: OwnedFd, file: bool) -> Result<MacSource, Status> {
        let mut source = MacSource(fd, None);
        if file {
            let stat = source.stat()?;
            let id = (stat.st_dev as u64, stat.st_ino);
            crate::files::mapped_begin(id)?;
            source.1 = Some(id);
        }
        Ok(source)
    }
    pub fn as_fd(&self) -> std::os::fd::BorrowedFd<'_> {
        std::os::fd::AsFd::as_fd(&self.0)
    }
    fn stat(&self) -> Result<libc::stat, Status> {
        // 安全：stat 是自己的内存
        unsafe {
            let mut stat: libc::stat = std::mem::zeroed();
            if libc::fstat(self.0.as_raw_fd(), &mut stat) != 0 {
                return Err(status_of(&io::Error::last_os_error()));
            }
            Ok(stat)
        }
    }
}

type Port = libc::c_uint;
extern "C" {
    static mach_task_self_: Port;
    /// <mach/mach_vm.h>：把一段内存再放到另一个地方，两处是同一块
    #[allow(clippy::too_many_arguments)]
    fn mach_vm_remap(
        target: Port,
        at: *mut u64,
        size: u64,
        mask: u64,
        flags: libc::c_int,
        source: Port,
        from: u64,
        copy: libc::c_int,
        now: *mut libc::c_int,
        most: *mut libc::c_int,
        inherit: libc::c_uint,
    ) -> libc::c_int;
    /// <mach/mach_vm.h>：`at` 所在的、没有就是它后面头一段有人用着的，从哪里起、多大
    fn mach_vm_region(
        target: Port,
        at: *mut u64,
        size: *mut u64,
        flavor: libc::c_int,
        info: *mut libc::c_int,
        count: *mut libc::c_uint,
        object: *mut Port,
    ) -> libc::c_int;
}
/// <mach/vm_region.h>：最省事的那一种，和它写回来几个 int
const VM_REGION_BASIC_INFO_64: libc::c_int = 9;
const VM_REGION_BASIC_INFO_COUNT_64: usize = 9;
/// <mach/vm_statistics.h>、<mach/vm_inherit.h>
const VM_FLAGS_OVERWRITE: libc::c_int = 0x4000;
const VM_INHERIT_NONE: libc::c_uint = 2;

/// 让 `at` 那一段和 `from` 那一段是同一块内存（不抄，一边写另一边看得见），`at` 那里原来的换掉。能做什么照 `from` 的，要改另外 `mprotect`
pub(crate) fn same_memory(at: u64, from: u64, size: u64) -> bool {
    let (mut to, mut now, mut most) = (at, 0, 0);
    // 不带 VM_FLAGS_ANYWHERE，就是固定在 at
    // 安全：调用者保证 at 那一段是自己的、可以换掉
    unsafe {
        let me = mach_task_self_;
        mach_vm_remap(me, &mut to, size, 0, VM_FLAGS_OVERWRITE, me, from, 0, &mut now, &mut most, VM_INHERIT_NONE) == 0
    }
}

/// 壳在 `main` 一开头替系统库占住的（main.rs 的 `again`），还没人要的几段。占法和 [`MacPages::place`] 一样，谁要就切给谁；
/// 不先整段让出来：让出来到放好 ntdll 的那一会儿，`malloc` 又会整片拿走（三千个进程里一个）
static KEPT: Mutex<Vec<Range<u64>>> = Mutex::new(Vec::new());

/// 壳叫的：它占住了 `at` 起 `size` 字节
#[no_mangle]
pub extern "C" fn keainie_base_keeps(at: usize, size: usize) {
    KEPT.lock().unwrap_or_else(PoisonError::into_inner).push(at as u64..(at + size) as u64);
}

/// `wanted` 整个在占着的一段里就切出来，答 true。只搭着一部分的，把那部分用 `release` 还给系统，照平常的要法去要。
/// Mac 按 `page` 的整数倍给，切也照它
fn take_kept(kept: &mut Vec<Range<u64>>, wanted: &Range<u64>, page: u64, release: impl Fn(Range<u64>)) -> bool {
    let wanted = wanted.start / page * page..wanted.end.next_multiple_of(page);
    let whole = kept.iter().any(|piece| piece.start <= wanted.start && wanted.end <= piece.end);
    let mut left = vec![];
    for piece in kept.drain(..) {
        let part = piece.start.max(wanted.start)..piece.end.min(wanted.end);
        if part.is_empty() {
            left.push(piece);
            continue;
        }
        left.extend([piece.start..part.start, part.end..piece.end].into_iter().filter(|rest| !rest.is_empty()));
        if !whole {
            release(part);
        }
    }
    *kept = left;
    whole
}

impl Pages for MacPages {
    type Source = MacSource;

    fn page_size(&self) -> u64 {
        self.page
    }
    fn own(&self) -> Range<u64> {
        self.own.clone()
    }

    fn reserve(&self, at: Option<u64>, size: u64) -> Option<u64> {
        if let Some(at) = at {
            if take_kept(
                &mut KEPT.lock().unwrap_or_else(PoisonError::into_inner),
                &(at..at + size),
                self.page,
                |part| {
                    self.release(part.start, part.end - part.start);
                },
            ) {
                return Some(at);
            }
            // 不带 MAP_FIXED 时地址只是建议：有人用着，系统会给别的地方，那就还回去
            let got = MacPages::place(at, size, 0)?;
            if got != at {
                self.release(got, size);
            }
            return (got == at).then_some(at);
        }
        // mmap 只保证按 Mac 的页对齐：多要一些，再把两头还回去
        let all = size.checked_add(GRANULARITY)?;
        let got = MacPages::place(0, all, 0)?;
        let start = got.next_multiple_of(GRANULARITY);
        for (from, to) in [(got, start), (start + size, got + all)] {
            if from < to {
                self.release(from, to - from);
            }
        }
        Some(start)
    }

    fn taken(&self, range: &Range<u64>) -> Option<Range<u64>> {
        let (mut at, mut size, mut object) = (range.start, 0, 0);
        let mut info = [0; VM_REGION_BASIC_INFO_COUNT_64];
        let mut count = info.len() as libc::c_uint;
        // 安全：只问自己这个进程，写回来的都是这里的地方，info 有 count 个 int
        let failed = unsafe {
            let (me, info) = (mach_task_self_, info.as_mut_ptr());
            mach_vm_region(me, &mut at, &mut size, VM_REGION_BASIC_INFO_64, info, &mut count, &mut object)
        };
        (failed == 0 && at < range.end).then(|| at..at.saturating_add(size))
    }

    fn release(&self, at: u64, size: u64) {
        // 安全：只还 reserve 占来的
        let failed = unsafe { libc::munmap(at as *mut _, size as usize) };
        assert_eq!(failed, 0, "还不掉内存 {at:#x}，{size:#x} 字节");
    }

    fn clear(&self, at: u64, size: u64) {
        // 重新映射一次：旧的内存还给系统，新的读到的是 0。失败了就不能说「内容已经清掉」，只能停下
        assert_eq!(MacPages::place(at, size, libc::MAP_FIXED), Some(at), "清不掉内存 {at:#x}，{size:#x} 字节");
    }

    fn allow(&self, at: u64, size: u64, access: Access) -> bool {
        let mut protect = libc::PROT_NONE;
        for (yes, bit) in [
            (access.read, libc::PROT_READ),
            (access.write, libc::PROT_WRITE),
            // Windows 代码只在 x86_64 进程里执行；arm64 的 Mac 程序也不许有既能写又能执行的内存
            (access.execute && cfg!(target_arch = "x86_64"), libc::PROT_EXEC),
        ] {
            if yes {
                protect |= bit;
            }
        }
        // 安全：只改程序自己的内存
        unsafe { libc::mprotect(at as *mut _, size as usize, protect) == 0 }
    }

    fn zero(&self, at: u64, size: u64) {
        // 安全：调用的人保证这里现在能写
        unsafe { (at as *mut u8).write_bytes(0, size as usize) }
    }

    fn map(&self, at: Option<u64>, size: u64, source: &MacSource, offset: u64) -> Option<u64> {
        // 先占好一段对齐到 64 KB 的地方，再盖上去；自己的低地址本来就占着
        let at = at.filter(|at| self.own.contains(at)).or_else(|| self.reserve(at, size))?;
        self.map_over(at, size, source, offset)
    }

    fn map_over(&self, at: u64, size: u64, source: &MacSource, offset: u64) -> Option<u64> {
        let (flags, fd) = (libc::MAP_SHARED | libc::MAP_FIXED, source.0.as_raw_fd());
        // 安全：盖掉的是占好了、还没有人用的地方
        let got = unsafe { libc::mmap(at as *mut _, size as usize, libc::PROT_NONE, flags, fd, offset as libc::off_t) };
        if got == libc::MAP_FAILED {
            if !self.own.contains(&at) {
                self.release(at, size);
            }
            return None;
        }
        Some(at)
    }

    fn unshare(&self, at: u64, size: u64, access: Access) -> bool {
        let Some(copy) = MacPages::place(0, size, 0) else { return false };
        // 先在别处抄好、定好能做什么，再让 macOS 一步换过来：换之前读到旧的那页，换之后读到内容一样的新的那页
        let plain = Access { read: true, write: true, execute: false };
        let copied = self.allow(copy, size, plain) && {
            // 安全：copy 是刚要来的；at 那里现在能读
            unsafe { (copy as *mut u8).copy_from_nonoverlapping(at as *const u8, size as usize) };
            access == plain || self.allow(copy, size, access)
        };
        // 换掉的是程序自己的内存
        let done = copied && same_memory(at, copy, size);
        self.release(copy, size);
        done
    }
    /// 盘上的文件才写回：`msync` 等写完（文档「FlushViewOfFile」：写到盘上才返回，不等盘自己的缓存）。
    /// 共享内存是删了名字的临时文件，没人再读它，不写
    fn flush(&self, at: u64, size: u64, source: &MacSource) {
        if source.1.is_none() {
            return;
        }
        // 安全：这一段是视图占着的地方，msync 只把内容写回文件，不改内存
        unsafe { libc::msync(at as *mut _, size as usize, libc::MS_SYNC) };
    }

    fn touch(&self, at: u64) {
        // 用汇编写：编译器会把「原子加 0」换成只读一下，那样 Mac 不知道写过。只有 x86_64 的进程里有能执行的页
        // 安全：调用的人锁着表，这一页现在能写；加 0 不改内容，别的线程同时写也不会丢
        #[cfg(target_arch = "x86_64")]
        unsafe {
            std::arch::asm!("lock add byte ptr [{}], 0", in(reg) at, options(nostack))
        };
        #[cfg(not(target_arch = "x86_64"))]
        let _ = at;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::ProgramMemory;
    use base_nt::space::*;
    use base_nt::{Memory, Status};

    // 占着的一段里切：整个在里头的直接给，搭着边的把那部分还掉，不相干的不动
    #[test]
    #[allow(clippy::single_range_in_vec_init)]
    fn kept_places_are_cut_to_order() {
        let released = std::cell::RefCell::new(vec![]);
        let mut kept = vec![0x10_0000..0x50_0000];
        let mut take = |wanted| take_kept(&mut kept, &wanted, 0x4000, |part| released.borrow_mut().push(part));
        assert!(!take(0x60_0000..0x61_0000));
        assert!(take(0x10_0000..0x1b_8000));
        // 半页也归要它的
        assert!(take(0x20_0000..0x20_1000));
        assert!(!take(0x20_0000..0x20_1000), "给过的不再给");
        assert!(released.borrow().is_empty());
        assert!(!take(0x4f_0000..0x51_0000));
        assert_eq!(released.take(), [0x4f_0000..0x50_0000]);
        assert_eq!(kept, [0x1b_8000..0x20_0000, 0x20_4000..0x4f_0000]);
    }

    // 占着的真给出去以后，和平常要来的一样用、一样还
    #[test]
    fn a_kept_place_becomes_ordinary_memory() {
        let pages = MacPages::without_low();
        let at = pages.reserve(None, 4 * GRANULARITY).unwrap();
        keainie_base_keeps(at as usize, 4 * GRANULARITY as usize);
        assert_eq!(pages.reserve(Some(at + GRANULARITY), GRANULARITY), Some(at + GRANULARITY));
        assert!(pages.allow(at + GRANULARITY, GRANULARITY, Access { read: true, write: true, execute: false }));
        // 安全：刚要来的，能读写
        unsafe { ((at + GRANULARITY) as *mut u8).write(7) };
        pages.release(at + GRANULARITY, GRANULARITY);
        assert_eq!(pages.reserve(Some(at + GRANULARITY), GRANULARITY), Some(at + GRANULARITY), "还了的谁都能再要");
        assert_eq!(pages.reserve(Some(at + GRANULARITY), GRANULARITY), None, "占着的不给第二次");
    }

    /// 表里写的和真的内存一样：能读、能写、不能碰，各碰一下。
    #[test]
    fn real_pages_follow_the_table() {
        let (space, memory) = (Space::new(MacPages::without_low()), ProgramMemory::new());
        let can = |at: u64| (memory.can_read(at, 1), memory.can_write(at, 1));
        // 每一项用整个 64 KB，这样 4 KB 和 16 KB 的页都一样
        let p = space.allocate(0, 0, 5 * GRANULARITY, MEM_RESERVE, PAGE_READWRITE).unwrap().start;
        let part = |which: u64| p + which * GRANULARITY;
        assert_eq!(can(p), (false, false));
        for (which, protect, want) in [
            (0, PAGE_READWRITE, (true, true)),
            (1, PAGE_READONLY, (true, false)),
            (2, PAGE_NOACCESS, (false, false)),
            (3, PAGE_READWRITE | PAGE_GUARD, (false, false)),
            (4, PAGE_EXECUTE_READ, (true, false)),
        ] {
            space.allocate(part(which), 0, GRANULARITY, MEM_COMMIT, protect).unwrap();
            assert_eq!(can(part(which)), want, "{protect:#x}");
            assert_eq!(can(part(which + 1) - 1), want, "{protect:#x}");
        }
        let last = p + GRANULARITY - 8;
        assert!(memory.write(p, &[42; 8]) && memory.write(last, &[42; 8]));
        space.protect(p, GRANULARITY, PAGE_READONLY).unwrap();
        assert_eq!((can(p), memory.read_i64(p)), ((true, false), Some(0x2a2a_2a2a_2a2a_2a2a)));
        space.free(p, GRANULARITY, MEM_DECOMMIT).unwrap();
        assert_eq!(can(p), (false, false));
        space.allocate(p, 0, GRANULARITY, MEM_COMMIT, PAGE_READWRITE).unwrap();
        assert_eq!([p, last].map(|at| memory.read_i64(at)), [Some(0); 2], "取消提交以后，旧的内容不能还在");
        space.free(p, 0, MEM_RELEASE).unwrap();
        // 还了以后别的线程可能马上拿去用，所以不碰，只问表
        assert_eq!(space.query(p).unwrap().state, MEM_FREE);
    }

    /// 一次要来、整块提交的，在 Mac 上分成几段的话，界线都在 64 KB 上。Metal 拿程序的内存直接当缓冲时
    /// （`newBufferWithBytesNoCopy:length:options:deallocator:`），界线落在 16 KB 的一页中间就不收，答空的：DXMT 每次画图的参数
    /// 放在这样一块 malloc 来的 4 MB 里，没建成就什么也画不出来，整个窗口是黑的
    #[test]
    fn a_whole_block_is_not_split_inside_a_page_of_the_graphics_card() {
        const BIG: u64 = 0x40_1000;
        let (space, pages) = (Space::new(MacPages::without_low()), MacPages::without_low());
        let commit = |size: u64| {
            let range = space.allocate(0, 0, size, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE).unwrap();
            for page in range.clone().step_by(PAGE as usize) {
                // 安全：刚提交的，没有别人用
                unsafe { (page as *mut u8).write_volatile(1) };
            }
            range
        };
        let mut seed = 0x1234_5678u64;
        let mut random = |below: u64| {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            (seed >> 33) % below
        };
        let mut held = vec![];
        for round in 0..600 {
            if round % 6 == 5 {
                let whole = commit(BIG);
                let mut at = whole.start;
                while let Some(part) = pages.taken(&(at..whole.end)) {
                    let end = part.end;
                    assert!(
                        end >= whole.end || end.is_multiple_of(GRANULARITY),
                        "第 {round} 步 {whole:x?} 里界线在 {end:#x}"
                    );
                    at = end;
                }
                held.push(whole.start);
            } else if random(2) == 0 {
                held.push(commit(PAGE * (1 + random(0x60))).start);
            }
            if held.len() > 12 {
                let at = held.swap_remove(random(held.len() as u64) as usize);
                space.free(at, 0, MEM_RELEASE).unwrap();
            }
        }
        for at in held {
            space.free(at, 0, MEM_RELEASE).unwrap();
        }
    }

    /// section 的内存要能映射成可以执行：映像的代码就放在这里（ADR 0160）。直接问 macOS，arm64 上也查得到。
    /// 名字建好就删了，别人找不到，用完不留东西。
    #[test]
    fn section_memory_can_run_code_and_has_no_name() {
        let source = <MacSource as section::Source>::memory(GRANULARITY).unwrap();
        assert_eq!(source.stat().unwrap().st_nlink, 0);
        let size = GRANULARITY as usize;
        // 安全：系统另外挑地方，用完就还
        let error = unsafe {
            let at = libc::mmap(std::ptr::null_mut(), size, libc::PROT_READ, libc::MAP_SHARED, source.0.as_raw_fd(), 0);
            assert_ne!(at, libc::MAP_FAILED);
            let error =
                (libc::mprotect(at, size, libc::PROT_READ | libc::PROT_EXEC) != 0).then(io::Error::last_os_error);
            libc::munmap(at, size);
            error
        };
        assert!(error.is_none(), "{error:?}");
    }

    /// 带下限的（真 Windows 的 PH/req_low_64g）：Mac 进程里 63 GB 到 448 GB 一直占着，小的也要跨得过去；上限也在里面的真放不了
    #[test]
    fn a_lower_limit_steps_over_what_the_mac_keeps() {
        let space = Space::new(MacPages::without_low());
        for lowest in [0xf_c000_0000, 0x10_0000_0000, 0x20_0000_0000, 0x60_0000_0000] {
            for size in [GRANULARITY, 0x10_0000, 0x400_0000] {
                let place = Place { lowest, ..Place::default() };
                let range = space.allocate_ex(0, size, MEM_RESERVE, PAGE_READWRITE, place).unwrap();
                assert!(
                    range.start >= lowest && range.start.is_multiple_of(GRANULARITY),
                    "{lowest:#x} {size:#x} {range:x?}"
                );
                space.free(range.start, 0, MEM_RELEASE).unwrap();
            }
        }
        let place = Place { lowest: 0x20_0000_0000, highest: 0x2f_ffff_ffff, align: 0 };
        let got = space.allocate_ex(0, GRANULARITY, MEM_RESERVE, PAGE_READWRITE, place);
        assert_eq!(got, Err(Status::NO_MEMORY));
    }

    /// Mac 自己用着的地方不能给程序：盖掉就坏了。
    #[test]
    fn memory_the_mac_uses_is_never_handed_out() {
        let space = Space::new(MacPages::without_low());
        let mine = vec![7u8; 4 * GRANULARITY as usize];
        let at = (mine.as_ptr() as u64).next_multiple_of(GRANULARITY);
        assert_eq!(
            space.allocate(at, 0, GRANULARITY, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE),
            Err(Status::CONFLICTING_ADDRESSES)
        );
        assert!(mine.iter().all(|b| *b == 7));
        // 查着也不是空的
        let info = space.query_for_program(at).unwrap();
        assert_eq!((info.state, info.size >= GRANULARITY), (base_nt::space::MEM_RESERVE, true));
    }

    /// 共享内存：几处看到的是同一份，关掉来源以后也还在；换成自己的一份以后互不相干。
    #[test]
    fn views_share_until_unshared() {
        let (pages, memory) = (MacPages::without_low(), ProgramMemory::new());
        let source = <MacSource as section::Source>::memory(4 * GRANULARITY).unwrap();
        let both = Access { read: true, write: true, execute: false };
        let view = |offset| {
            let at = pages.map(None, GRANULARITY, &source, offset).unwrap();
            assert_eq!(at % GRANULARITY, 0);
            assert!(!memory.can_read(at, 1), "刚放好时不许碰");
            assert!(pages.allow(at, GRANULARITY, both));
            at
        };
        let (a, b, other) = (view(0), view(0), view(GRANULARITY));
        drop(source);
        assert_eq!(memory.read_i64(a), Some(0));
        memory.write(a, &[7; 8]);
        assert_eq!([b, other].map(|at| memory.read_i64(at)), [Some(0x0707_0707_0707_0707), Some(0)]);
        assert!(pages.unshare(b, pages.page_size(), both));
        memory.write(a, &[1; 8]);
        assert_eq!(memory.read_i64(b), Some(0x0707_0707_0707_0707), "内容照旧，别人改的看不见了");
        memory.write(b, &[2; 8]);
        assert_eq!(memory.read_i64(a), Some(0x0101_0101_0101_0101));
        // 只换了一页，后面的还是共用的
        let next = pages.page_size();
        memory.write(a + next, &[3; 8]);
        assert_eq!(memory.read_i64(b + next), Some(0x0303_0303_0303_0303));
        // 指定的地方有人用着，不能盖上去
        let source = <MacSource as section::Source>::memory(GRANULARITY).unwrap();
        assert_eq!(pages.map(Some(a), GRANULARITY, &source, 0), None);
        assert_eq!(memory.read_i64(a), Some(0x0101_0101_0101_0101));
        for at in [a, b, other] {
            pages.release(at, GRANULARITY);
        }
    }

    /// 换成自己的一份时，别的线程一直在读：不能读到 0，也不能读不到。
    #[test]
    fn readers_never_see_a_half_made_copy() {
        use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
        let (pages, memory) = (MacPages::without_low(), ProgramMemory::new());
        let source = <MacSource as section::Source>::memory(GRANULARITY).unwrap();
        let at = pages.map(None, GRANULARITY, &source, 0).unwrap();
        let both = Access { read: true, write: true, execute: false };
        pages.allow(at, GRANULARITY, both);
        memory.write(at, &[7; GRANULARITY as usize]);
        let (stop, reads) = (AtomicBool::new(false), AtomicU64::new(0));
        std::thread::scope(|threads| {
            let readers = [0, 1, 2].map(|which| {
                let (memory, stop, reads) = (&memory, &stop, &reads);
                threads.spawn(move || {
                    while !stop.load(Ordering::Relaxed) {
                        assert_eq!(memory.read_i64(at + which * 0x800), Some(0x0707_0707_0707_0707));
                        reads.fetch_add(1, Ordering::Relaxed);
                    }
                })
            });
            let mut rounds = 0;
            // 读的线程出错退出了就不用再等
            while (rounds < 2000 || reads.load(Ordering::Relaxed) < 2000) && !readers.iter().any(|r| r.is_finished()) {
                assert!(pages.unshare(at, pages.page_size(), both));
                rounds += 1;
            }
            stop.store(true, Ordering::Relaxed);
        });
        pages.release(at, GRANULARITY);
    }

    /// 预留不占内存，所以几百 GB 也行（.NET、浏览器都这样用）。
    #[test]
    fn huge_reservations_cost_nothing() {
        let space = Space::new(MacPages::without_low());
        let range = space.allocate(0, 0, 256 << 30, MEM_RESERVE, PAGE_READWRITE).unwrap();
        space.allocate(range.end - 0x1000, 0, 0x1000, MEM_COMMIT, PAGE_READWRITE).unwrap();
        assert!(ProgramMemory::new().write(range.end - 1, &[1]));
        space.free(range.start, 0, MEM_RELEASE).unwrap();
    }
}
