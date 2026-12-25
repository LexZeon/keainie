// SPDX-License-Identifier: LGPL-2.1-or-later
//! 映射 exe、dll（SEC_IMAGE）：照 PE 文件摆好一份放在共享内存里，几个视图、同一个文件建的几个 section 都用这一份。
//! 放进程序内存、挑地方在 [`crate::space`]。
//! 依据：文档「PE Format」「CreateFileMapping」，和 tools/nt-answers/q_image.h 里的题；为什么这样做见 ADR 0137。

use crate::section::Source;
use crate::space::{self, PAGE};
use crate::Status;
use base_pe::{Error, Piece, Relocations, MACHINE_AMD64};
use std::ops::Range;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, Weak};

/// 文件头总在文件最前面，读这么多就够。更长的先不认
pub const HEAD: u64 = 0x1_0000;

/// `NtQuerySection` 的 SectionImageInformation 多大。
pub const INFORMATION_SIZE: usize = 0x40;

/// 一个 exe 或 dll，已经摆成内存里的样子。
pub struct Image<S> {
    source: S,
    /// `source` 是几个进程共用的那份（[`Source::prepared`]），已经改成放在 `usual` 的样子。`usual` 有人占着、
    /// 要放到别处的，另抄一份自己的放在这里
    prepared: Option<OnceLock<S>>,
    size: u64,
    /// 一段一段是什么保护，从小到大。没提到的是空隙，不许碰
    parts: Vec<(Range<u64>, u32)>,
    is_64: bool,
    other_machine: bool,
    entry: u32,
    /// 第一次要知道放在哪的时候定下来，内容也改成放在那里的样子，以后不再变：后面的视图就算在别处，看到的也是这一份
    /// （image_twice、image_again）。不能换地方的一开始就定了，是文件里写的地址
    home: Mutex<Option<u64>>,
    preferred: u64,
    /// 没人占着就放这里，每个进程都一样（[`Source::usual_place`]）。只能放在低处的 32 位映像没有
    usual: Option<u64>,
    /// 系统会替它改的才有
    relocations: Option<Relocations>,
    /// 入口的地址还没填
    information: [u8; INFORMATION_SIZE],
    /// 从 Mac 上的哪个文件来的（[`Source::origin`]）
    origin: Option<std::path::PathBuf>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// 建不成时说什么（NtCreateSection/image_*）。开子进程时也照它（ADR 0211）。
pub fn status_of(error: Error) -> Status {
    match error {
        Error::NotMz => Status::INVALID_IMAGE_NOT_MZ,
        Error::NotPe => Status::INVALID_IMAGE_PROTECT,
        Error::Unsupported(_) => Status::NOT_IMPLEMENTED,
        Error::RelocPastTheEnd => Status::ACCESS_VIOLATION,
        Error::Truncated(_) | Error::Invalid(_) | Error::RelocsStripped => Status::INVALID_IMAGE_FORMAT,
    }
}

/// 一节刚映射进来时的保护（NtQueryVirtualMemory/image_section_flags）：能写的都是写时复制，除了说好要共用的。
fn protect_of(section: &base_pe::Section) -> u32 {
    match (section.executable(), section.writable(), section.readable()) {
        (false, false, false) => space::PAGE_NOACCESS,
        (false, false, true) => space::PAGE_READONLY,
        (false, true, _) if section.shared() => space::PAGE_READWRITE,
        (false, true, _) => space::PAGE_WRITECOPY,
        (true, false, false) => space::PAGE_EXECUTE,
        (true, false, true) => space::PAGE_EXECUTE_READ,
        (true, true, _) if section.shared() => space::PAGE_EXECUTE_READWRITE,
        (true, true, _) => space::PAGE_EXECUTE_WRITECOPY,
    }
}

/// 整个映像一段一段的保护：文件头只读，后面一节一段。不按节分的整个是一段（image_low_alignment）。
fn parts_of(image: &base_pe::Image) -> Vec<(Range<u64>, u32)> {
    let size = u64::from(image.size_of_image);
    if image.flat {
        return vec![(0..size, space::PAGE_EXECUTE_WRITECOPY)];
    }
    let head = 0..u64::from(image.size_of_headers).next_multiple_of(PAGE);
    let sections = image.sections.iter().map(|s| {
        let start = u64::from(s.rva);
        (start..start + u64::from(s.pages_in_memory()), protect_of(s))
    });
    std::iter::once((head, space::PAGE_READONLY)).chain(sections).collect()
}

/// 是不是说好要共用的一节（IMAGE_SCN_MEM_SHARED）：写进去的别的视图看得见
fn shared((_, protect): &(Range<u64>, u32)) -> bool {
    [space::PAGE_READWRITE, space::PAGE_EXECUTE_READWRITE].contains(protect)
}

impl<S: Source> Image<S> {
    fn open(file: &S, identity: &S::Identity) -> Result<Image<S>, Status> {
        let file_size = file.size()?;
        if file_size == 0 {
            return Err(Status::INVALID_FILE_FOR_SECTION);
        }
        // 读到一半文件被截短了，和本来就不完整一样
        let read = |at, out: &mut [u8]| {
            let got = file.read(at, out)?;
            (got == out.len()).then_some(()).ok_or(Status::INVALID_IMAGE_FORMAT)
        };
        let mut head = vec![0; file_size.min(HEAD) as usize];
        read(0, &mut head)?;
        let image = base_pe::Image::parse_head(&head, file_size).map_err(status_of)?;

        let size = u64::from(image.size_of_image);
        let fill = |memory: &mut [u8]| {
            for Piece { file, at } in image.pieces() {
                let to = at as usize..at as usize + (file.end - file.start) as usize;
                read(file.start, memory.get_mut(to).ok_or(Status::INVALID_IMAGE_FORMAT)?)?;
            }
            if !image.may_move() {
                return Ok(None);
            }
            match image.relocations(memory) {
                // 没有重定位信息，或者表不合格：不替它改（ADR 0126）
                Err(Error::RelocsStripped | Error::Invalid(_)) => Ok(None),
                relocations => relocations.map(Some).map_err(status_of),
            }
        };
        let parts = parts_of(&image);
        let preferred = image.preferred_base;
        // 32 位程序的进程里，要在 4 GB 以下的 64 位映像留在那里（[`crate::space::Space`] 的 low_for）
        let below = crate::wow::is_on() && preferred <= u32::MAX.into();
        let place = || S::usual_place(identity, size).filter(|_| !below);
        // 能挪的 64 位映像每个进程都放在同一处，摆好的样子也就一样：只摆一份大家用。有共用的节的不行，见 may_be_kept
        let alike = image.may_move() && image.is_64 && !parts.iter().any(shared);
        let common = match alike.then(place).flatten() {
            None => None,
            Some(home) => S::prepared(identity, home, size, |memory| {
                let Some(relocations) = fill(memory)? else { return Ok(false) };
                relocations.apply(home, memory).map_err(status_of)?;
                // 以后要抄一份改到别处的，得从里头再读出一样的表：表自己也被改了的不行
                Ok(image.relocations(memory).is_ok_and(|again| again == relocations))
            })?
            .map(|source| (source, home)),
        };
        let (source, usual, relocations, prepared) = match common {
            Some((source, home)) => (source, Some(home), None, Some(OnceLock::new())),
            None => {
                let source = S::memory(size).ok_or(Status::NO_MEMORY)?;
                let relocations = source.edit(size, fill)??;
                let usual = (relocations.is_some() && image.is_64).then(place).flatten();
                (source, usual, relocations, None)
            }
        };
        let moves = prepared.is_some() || relocations.is_some();
        Ok(Image {
            source,
            prepared,
            size,
            parts,
            is_64: image.is_64,
            // 32 位程序的进程里两种都是自己的（tools/nt-answers/windows32 的 NtMapViewOfSection）
            other_machine: image.machine != MACHINE_AMD64
                && !(image.machine == base_pe::MACHINE_I386 && crate::wow::is_on()),
            entry: image.entry_rva,
            home: Mutex::new((!moves).then_some(preferred)),
            preferred,
            usual,
            information: information(&image, file_size, moves),
            relocations,
            origin: file.origin(),
        })
    }

    /// 共用的那份是放在 `usual` 的样子，另抄一份改成放在 `at` 的
    fn own_copy(&self, usual: u64, at: u64) -> Result<S, Status> {
        let copy = S::memory(self.size).ok_or(Status::NO_MEMORY)?;
        copy.edit(self.size, |memory| {
            if self.source.read(0, memory)? != memory.len() {
                return Err(Status::INVALID_IMAGE_FORMAT);
            }
            let head = &memory[..memory.len().min(HEAD as usize)];
            // 文件头里各节在文件的哪里不用再查，摆的时候查过了：文件多大随便给个够大的
            let image = base_pe::Image::parse_head(head, u64::from(u32::MAX) * 2).map_err(status_of)?;
            let back = image.preferred_base;
            let relocations = image.relocations(memory).map_err(status_of)?;
            // 表里记的是文件头里写的地址，现在写着的是 usual，所以照「从 usual 搬到 at」改
            debug_assert_eq!(back, usual);
            relocations.apply(at, memory).map_err(status_of)
        })??;
        Ok(copy)
    }

    /// 放在哪。还没定就定在 `at`，把内容改好。这时候还不能有视图能碰它。
    pub fn settle(&self, at: impl FnOnce() -> Option<u64>) -> Result<u64, Status> {
        let mut home = lock(&self.home);
        if let Some(home) = *home {
            return Ok(home);
        }
        let at = at().ok_or(Status::NO_MEMORY)?;
        let moved = match (&self.prepared, self.usual, &self.relocations) {
            (Some(own), Some(usual), _) => {
                if at != usual {
                    let _ = own.set(self.own_copy(usual, at)?);
                }
                true
            }
            (_, _, Some(relocations)) => self.source.edit(self.size, |memory| relocations.apply(at, memory))?.is_ok(),
            _ => false,
        };
        // 改不了的（32 位的只能放在 4 GB 以内），留着文件里写的地址，由 ntdll.dll 决定怎么办
        Ok(*home.insert(if moved { at } else { self.preferred }))
    }
}

impl<S> Image<S> {
    /// 没人用了还能留着给下一次用。有共用的节的不行：写进去的东西，都放掉以后就该没了
    fn may_be_kept(&self) -> bool {
        self.size <= KEPT_AT_MOST && !self.parts.iter().any(shared)
    }

    /// 从 Mac 上的哪个文件来的。问不出来的是 None
    pub fn origin(&self) -> Option<&std::path::Path> {
        self.origin.as_deref()
    }
    pub fn source(&self) -> &S {
        self.prepared.as_ref().and_then(OnceLock::get).unwrap_or(&self.source)
    }
    pub fn size(&self) -> u64 {
        self.size
    }
    pub fn is_64(&self) -> bool {
        self.is_64
    }
    /// 定了就是定在哪
    pub fn home(&self) -> Option<u64> {
        *lock(&self.home)
    }
    /// 第一次挑地方时要躲开的地址。能挪、还没定的映像，真 Windows 随机放（ASLR），文件里写的地址空着也不用
    /// （NtMapViewOfSection/image_dynamicbase_base_is_free）；挪不了的建的时候就定在那里了（image_no_dynamicbase_base_is_free）。
    pub fn not_at(&self) -> Option<u64> {
        self.home().is_none().then_some(self.preferred)
    }
    /// 文件里写的地址。[`Image::settle`] 里定地方时用（那里已经拿着锁，不能再问 [`Image::not_at`]）
    pub fn preferred(&self) -> u64 {
        self.preferred
    }
    /// 放在哪：定了的，还没定的是平时放的地方（[`Source::usual_place`]）
    pub fn home_or_usual(&self) -> Option<u64> {
        self.home().or(self.usual)
    }
    /// 平时放的地方。[`Image::settle`] 里定地方时用，和 [`Image::preferred`] 一样不碰锁
    pub fn usual(&self) -> Option<u64> {
        self.usual
    }
    /// 有没有能执行的节。没有的不会特意放到自己的地址上（image_all_writable）
    pub fn has_code(&self) -> bool {
        self.parts.iter().any(|(_, protect)| protect & 0xf0 != 0)
    }
    /// `range` 里一段一段的保护
    pub fn parts_in(&self, range: &Range<u64>) -> Vec<(Range<u64>, u32)> {
        let clip = |part: &Range<u64>| part.start.max(range.start)..part.end.min(range.end);
        let parts = self.parts.iter().map(|(part, protect)| (clip(part), *protect));
        parts.filter(|(part, _)| part.start < part.end).collect()
    }
    /// 映射成功时说什么：不在自己的地址上、不是给这种处理器的，都算成功，但要说出来。
    pub fn status_at(&self, start: u64) -> Status {
        if self.other_machine {
            Status::IMAGE_MACHINE_TYPE_MISMATCH
        } else if self.home() != Some(start) {
            Status::IMAGE_NOT_AT_BASE
        } else {
            Status::SUCCESS
        }
    }
    /// `NtQuerySection` 的 SectionImageInformation（NtQuerySection/image_info*）。
    pub fn information(&self, home: u64) -> [u8; INFORMATION_SIZE] {
        let mut bytes = self.information;
        bytes[..8].copy_from_slice(&home.wrapping_add(self.entry.into()).to_le_bytes());
        bytes
    }
}

/// 微软没有公开这个结构。每一项在哪，是把文件头的每一项写成不同的数，从真 Windows 的答案里认出来的（image_info、image_info_flags_*）。
fn information(image: &base_pe::Image, file_size: u64, movable: bool) -> [u8; INFORMATION_SIZE] {
    let mut bytes = [0; INFORMATION_SIZE];
    let mut put = |at: usize, value: &[u8]| bytes[at..at + value.len()].copy_from_slice(value);
    put(0x10, &image.stack_reserve.to_le_bytes());
    put(0x18, &image.stack_commit.to_le_bytes());
    put(0x20, &u32::from(image.subsystem).to_le_bytes());
    // 子系统的版本小的在前，系统的版本大的在前
    put(0x24, &image.subsystem_version.1.to_le_bytes());
    put(0x26, &image.subsystem_version.0.to_le_bytes());
    put(0x28, &image.os_version.0.to_le_bytes());
    put(0x2a, &image.os_version.1.to_le_bytes());
    put(0x2c, &image.characteristics.to_le_bytes());
    put(0x2e, &image.dll_characteristics.to_le_bytes());
    put(0x30, &image.machine.to_le_bytes());
    let has_code = image.entry_rva != 0 || image.sections.iter().any(|s| s.executable());
    put(0x32, &[has_code.into(), u8::from(movable) << 2 | u8::from(image.flat) << 3]);
    put(0x34, &image.loader_flags.to_le_bytes());
    put(0x38, &(file_size as u32).to_le_bytes());
    put(0x3c, &image.checksum.to_le_bytes());
    bytes
}

/// 哪个文件摆成了哪一份。
type Known<S> = (<S as Source>::Identity, Weak<Image<S>>);

/// 现在有人用着的映像。同一个文件的只摆一份：再建一个 section，看到的是同一份（image_other_section）。
///
/// 最近一份没人用了也先留着，等下一份来了再扔：程序常把同一个 dll 装了又放、放了又装，取一句文字就是一回
/// （RegLoadMUIString、LoadString）。文件改过没有看 [`Source::identity`]，改过的重摆；原文件不拿着，删、改都不碍事
pub struct Images<S: Source>(Mutex<Placed<S>>);

struct Placed<S: Source> {
    known: Vec<Known<S>>,
    last: Option<Arc<Image<S>>>,
}

/// 比这大的不留：没人用了还占着内存不值得
const KEPT_AT_MOST: u64 = 4 << 20;

impl<S: Source> Default for Images<S> {
    fn default() -> Self {
        Images(Mutex::new(Placed { known: Vec::new(), last: None }))
    }
}

impl<S: Source> Images<S> {
    pub fn open(&self, file: &S) -> Result<Arc<Image<S>>, Status> {
        let identity = file.identity()?;
        // 摆的时候一直锁着：别的线程正好也要同一个的话，等它摆完直接用
        let mut placed = lock(&self.0);
        placed.known.retain(|(_, image)| image.strong_count() > 0);
        let found = placed.known.iter().find(|(known, _)| *known == identity).and_then(|(_, image)| image.upgrade());
        let image = match found {
            Some(image) => image,
            None => {
                let image = Arc::new(Image::open(file, &identity)?);
                placed.known.push((identity, Arc::downgrade(&image)));
                image
            }
        };
        placed.last = image.may_be_kept().then(|| Arc::clone(&image));
        Ok(image)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};

    /// 内容放在内存里的来源；共用的那几份记在线程自己的一张表里，摆了几次记在旁边
    struct Fake(RefCell<Vec<u8>>, bool);
    thread_local! {
        static COMMON: RefCell<Vec<(u64, Vec<u8>)>> = const { RefCell::new(Vec::new()) };
        static MADE: Cell<usize> = const { Cell::new(0) };
    }
    /// 和文件里写的差 0x7ff0_0001_0000：加在重定位表自己身上，表变了、还合格
    const USUAL: u64 = 0x7ff1_8001_0000;
    const PREFERRED: u64 = 0x1_8000_0000;

    impl Source for Fake {
        type File = ();
        type Identity = u64;
        fn memory(size: u64) -> Option<Fake> {
            Some(Fake(RefCell::new(vec![0; size as usize]), true))
        }
        fn file(_: &()) -> Result<Fake, Status> {
            Err(Status::NOT_IMPLEMENTED)
        }
        fn size(&self) -> Result<u64, Status> {
            Ok(self.0.borrow().len() as u64)
        }
        fn grow(&self, _: u64) -> Result<(), Status> {
            Err(Status::NOT_IMPLEMENTED)
        }
        /// 一个字节不同就算另一个文件
        fn identity(&self) -> Result<u64, Status> {
            Ok(self.0.borrow().iter().fold(7, |h: u64, b| h.wrapping_mul(31).wrapping_add((*b).into())))
        }
        fn usual_place(_: &u64, _: u64) -> Option<u64> {
            Some(USUAL)
        }
        fn prepared(
            identity: &u64,
            home: u64,
            size: u64,
            fill: impl FnOnce(&mut [u8]) -> Result<bool, Status>,
        ) -> Result<Option<Fake>, Status> {
            assert_eq!(home, USUAL);
            let found = COMMON.with_borrow(|all| all.iter().find(|(id, _)| id == identity).map(|(_, m)| m.clone()));
            let bytes = match found {
                Some(bytes) => bytes,
                None => {
                    let mut bytes = vec![0; size as usize];
                    if !fill(&mut bytes)? {
                        return Ok(None);
                    }
                    MADE.set(MADE.get() + 1);
                    COMMON.with_borrow_mut(|all| all.push((*identity, bytes.clone())));
                    bytes
                }
            };
            Ok(Some(Fake(RefCell::new(bytes), false)))
        }
        fn read(&self, at: u64, out: &mut [u8]) -> Result<usize, Status> {
            let bytes = self.0.borrow();
            let rest = bytes.get(at as usize..).unwrap_or(&[]);
            let n = rest.len().min(out.len());
            out[..n].copy_from_slice(&rest[..n]);
            Ok(n)
        }
        fn edit<R>(&self, size: u64, change: impl FnOnce(&mut [u8]) -> R) -> Result<R, Status> {
            assert!(self.1, "共用的那份不许改");
            Ok(change(&mut self.0.borrow_mut()[..size as usize]))
        }
    }

    /// 一个小 dll：.text 的 0x1008 是指着自己开头的地址，.reloc 说要改它。`text` 是 .text 的标志，`target` 是要改哪里
    fn dll(text: u32, target: u32) -> Fake {
        let mut f = vec![0u8; 0x800];
        let mut put = |at: usize, bytes: &[u8]| f[at..at + bytes.len()].copy_from_slice(bytes);
        put(0, b"MZ");
        put(0x3c, &0x80u32.to_le_bytes());
        put(0x80, b"PE\0\0");
        for (at, value) in [(0x84, MACHINE_AMD64), (0x86, 2), (0x94, 240), (0x96, 0x2022), (0x98, 0x20b)] {
            put(at, &value.to_le_bytes());
        }
        let o = 0x98;
        put(o + 16, &0x1000u32.to_le_bytes());
        put(o + 24, &PREFERRED.to_le_bytes());
        for (at, value) in [(32, 0x1000u32), (36, 0x200), (56, 0x3000), (60, 0x400), (108, 16)] {
            put(o + at, &value.to_le_bytes());
        }
        for (at, value) in [(40, 6u16), (48, 6), (68, 3), (70, 0x160)] {
            put(o + at, &value.to_le_bytes());
        }
        // 目录第 5 项：重定位
        put(o + 112 + 40, &0x2000u32.to_le_bytes());
        put(o + 112 + 44, &12u32.to_le_bytes());
        for (at, name, rva, raw, flags) in
            [(o + 240, b".text\0\0\0", 0x1000u32, 0x400u32, text), (o + 280, b".reloc\0\0", 0x2000, 0x600, 0x4200_0040)]
        {
            put(at, name);
            for (i, value) in [0x200, rva, 0x200, raw].into_iter().enumerate() {
                put(at + 8 + i * 4, &value.to_le_bytes());
            }
            put(at + 36, &flags.to_le_bytes());
        }
        put(0x408, &(PREFERRED + 0x1000).to_le_bytes());
        // 一块：管哪一页、多长，一项 DIR64、一项凑数
        put(0x600, &(target & !0xfff).to_le_bytes());
        put(0x604, &12u32.to_le_bytes());
        put(0x608, &(0xa000 | (target & 0xfff) as u16).to_le_bytes());
        Fake(RefCell::new(f), true)
    }
    const CODE: u32 = 0x6000_0020;

    /// 指针改成了什么、文件头里写着放在哪
    fn says(source: &Fake) -> (u64, u64) {
        let memory = source.0.borrow();
        let at = |i: usize| u64::from_le_bytes(memory[i..i + 8].try_into().unwrap());
        (at(0x1008), at(0x98 + 24))
    }

    /// 两个进程（各有各的表）用同一个文件：只摆一次。常放的地方有人占着的，自己另抄一份改对，不动大家的
    #[test]
    fn processes_share_one_laid_out_copy() {
        let file = dll(CODE, 0x1008);
        let (first, second) = (Images::default().open(&file).unwrap(), Images::default().open(&file).unwrap());
        assert_eq!(MADE.get(), 1);
        assert_eq!((first.home(), first.usual(), first.not_at()), (None, Some(USUAL), Some(PREFERRED)));
        assert_eq!(first.settle(|| Some(USUAL)), Ok(USUAL));
        assert_eq!(says(first.source()), (USUAL + 0x1000, USUAL));
        let elsewhere = 0x1234_0000;
        assert_eq!(second.settle(|| Some(elsewhere)), Ok(elsewhere));
        assert_eq!(says(second.source()), (elsewhere + 0x1000, elsewhere));
        assert_eq!((second.home(), says(first.source())), (Some(elsewhere), (USUAL + 0x1000, USUAL)));
        // 定下来就不再变
        assert_eq!(second.settle(|| panic!("定过了")), Ok(elsewhere));
        assert_eq!(first.information(USUAL)[..8], (USUAL + 0x1000).to_le_bytes());
        // 改过内容的是另一个文件
        Images::default().open(&dll(CODE | 0x4000_0000, 0x1010)).unwrap();
        assert_eq!(MADE.get(), 2);
    }

    /// 不能共用的照旧各摆各的：有说好要共用、能写的节，重定位改到表自己，表不合格
    #[test]
    fn some_images_are_never_shared() {
        for (file, moves) in [(dll(0xd000_0020, 0x1008), true), (dll(CODE, 0x2008), true), (dll(CODE, 0x9000), false)] {
            let image = Images::default().open(&file).unwrap();
            assert!(image.prepared.is_none());
            let home = image.settle(|| Some(USUAL)).unwrap();
            assert_eq!(home, if moves { USUAL } else { PREFERRED });
            assert_eq!(says(image.source()).1, home);
        }
        assert_eq!(MADE.get(), 0);
    }
}
