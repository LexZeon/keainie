// SPDX-License-Identifier: LGPL-2.1-or-later
//! 能映射进程序的东西（section）：一块共享内存，或者一个文件。`NtCreateSection`、`NtQuerySection` 在这里，
//! 映射和取消映射在 [`crate::space`]，exe、dll（SEC_IMAGE）怎么摆在 [`crate::image`]。
//! 依据：文档「CreateFileMapping」「File-Mapping Security and Access Rights」「NtCreateSection」，
//! 和 tools/nt-answers/q_section.h、q_image.h 里的题。

use crate::file::{FILE_EXECUTE, FILE_READ_DATA, FILE_WRITE_DATA};
use crate::handles::{Handle, Handles, Opened};
use crate::image::{Image, Images};
use crate::space::{self, Pages, PAGE};
use crate::{Host, Object, Status};
use std::ops::Range;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

pub const SECTION_QUERY: u32 = 0x1;
pub const SECTION_MAP_WRITE: u32 = 0x2;
pub const SECTION_MAP_READ: u32 = 0x4;
pub const SECTION_MAP_EXECUTE: u32 = 0x8;
pub const SECTION_ALL_ACCESS: u32 = 0xf_001f;

const SEC_FILE: u32 = 0x80_0000;
const SEC_IMAGE: u32 = 0x100_0000;
const SEC_RESERVE: u32 = 0x400_0000;
const SEC_COMMIT: u32 = 0x800_0000;
/// 映像，但不执行：整个只读
const SEC_IMAGE_NO_EXECUTE: u32 = 0x1100_0000;
/// SEC_NOCACHE、SEC_WRITECOMBINE、SEC_LARGE_PAGES：文档里有，还没做
const MORE: u32 = 0x1000_0000 | 0x4000_0000 | 0x8000_0000;

/// Mac 这一侧真的共享内存或者文件。
pub trait Source: Sized {
    type File;
    /// 两次打开的是不是同一个文件、内容变过没有
    type Identity: PartialEq;
    /// 一块新的共享内存，内容是 0
    fn memory(size: u64) -> Option<Self>;
    /// 打开着的文件。以后文件的句柄关了，这里还能用
    fn file(file: &Self::File) -> Result<Self, Status>;
    /// 真机 deleting.c：SEC_IMAGE 只剩 section 也不能删原文件。占用跟着 section 和视图走，
    /// 不跟摆好的映像走（Images 可能把最后一份留到下次用）。没有盘上文件的不用记。
    /// ADR 0397：需要登记却记不上时返回错误，不交出其他进程看不见的映射。
    fn hold_image(&self) -> Result<Option<Box<dyn Send + Sync>>, Status> {
        Ok(None)
    }
    fn size(&self) -> Result<u64, Status>;
    /// 把文件变长，多出来的是 0
    fn grow(&self, size: u64) -> Result<(), Status>;
    fn identity(&self) -> Result<Self::Identity, Status>;
    /// 文件在 Mac 上的哪里：Wine 的 dll 要找旁边的 unix 库（ADR 0235）。不是从文件来的、问不出来的是 None
    fn origin(&self) -> Option<std::path::PathBuf> {
        None
    }
    /// 这个文件的映像平时放在哪，要 `size` 字节：真 Windows 上每个进程都一样（imgbase.c、homes32.c）。`low` 的要放在 2 GB 以下。
    /// 给不了的答 None，这时现找一处
    fn usual_place(identity: &Self::Identity, size: u64, low: bool) -> Option<u64> {
        let _ = (identity, size, low);
        None
    }
    /// 几个进程共用的一份：`identity` 这个文件摆成映像、改成放在 `home` 的样子，`size` 字节。摆过的直接打开，没有的先叫
    /// `fill` 摆好（内存先是 0；答 false 是不能共用，什么都不留）。拿到的只能映射来看、写时复制，不能改。
    /// 给不了、不能共用的答 Ok(None)，这时照样各摆各的
    fn prepared(
        identity: &Self::Identity,
        home: u64,
        size: u64,
        fill: impl FnOnce(&mut [u8]) -> Result<bool, Status>,
    ) -> Result<Option<Self>, Status> {
        let _ = (identity, home, size, fill);
        Ok(None)
    }
    /// 从文件的 `at` 读，返回读了多少。只有到了末尾才会比 `out` 少
    fn read(&self, at: u64, out: &mut [u8]) -> Result<usize, Status>;
    /// 直接改共享内存的前 `size` 个字节。这时候不能有别人在用
    fn edit<R>(&self, size: u64, change: impl FnOnce(&mut [u8]) -> R) -> Result<R, Status>;
    /// 几个进程共用的共享内存（有名字的 section，ADR 0288），按号 `key` 找：`create` 时新建一块 `size` 字节、内容是 0 的，
    /// 不然打开已经有的。做不了的答 None（这时有名字的 section 只在这个进程里）
    fn shared(key: u64, size: u64, create: bool) -> Option<Self> {
        let _ = (key, size, create);
        None
    }
    /// 一片 `words` 个字，开始是 0，跟着这块共享内存走（内存有 `size` 字节）：哪个进程从这块内存来问，拿到的都是同一片。
    /// 给不了的答 None，这时只在这个进程里记
    fn marks(&self, size: u64, words: usize) -> Option<Marks> {
        let _ = (size, words);
        None
    }
}

/// [`Source::marks`] 给的
pub type Marks = Box<dyn std::ops::Deref<Target = [AtomicU64]> + Send + Sync>;

/// 先预留的 section（SEC_RESERVE）哪些页提交过了。提交是对 section 说的，不是对哪个视图说的，所以别的视图、别的进程的视图
/// 也算数（NtQueryVirtualMemory/reserve_other_view，xcommit.c 的 `after`、`named_after`）：记在跟着这块内存走的一片字里。
/// 头一个字是改过几次，后面一页一位
struct Committed(Marks);

impl Committed {
    fn of<S: Source>(source: &S, size: u64) -> Committed {
        let words = Self::words(size);
        source.marks(size, words).map_or_else(|| Self::alone(size), Committed)
    }
    /// 只在这个进程里记
    fn alone(size: u64) -> Committed {
        let words: Vec<AtomicU64> = std::iter::repeat_with(AtomicU64::default).take(Self::words(size)).collect();
        Committed(Box::new(words))
    }
    fn words(size: u64) -> usize {
        1 + size.div_ceil(PAGE).div_ceil(64) as usize
    }
    fn times(&self) -> u64 {
        self.0[0].load(Ordering::Acquire)
    }
    fn add(&self, range: &Range<u64>) {
        for page in range.start / PAGE..range.end.div_ceil(PAGE) {
            if let Some(word) = self.0.get(1 + (page / 64) as usize) {
                word.fetch_or(1 << (page % 64), Ordering::Relaxed);
            }
        }
        // 先改位再加次数：看到新次数的，位一定也看得到
        self.0[0].fetch_add(1, Ordering::Release);
    }
    /// `range` 里提交过的几段，挨着的连成一段
    fn within(&self, range: Range<u64>) -> Vec<Range<u64>> {
        let mut pieces: Vec<Range<u64>> = Vec::new();
        let mut page = range.start / PAGE;
        while page * PAGE < range.end {
            let word = self.0.get(1 + (page / 64) as usize).map_or(0, |word| word.load(Ordering::Relaxed));
            let rest = word >> (page % 64);
            if rest == 0 {
                page = (page / 64 + 1) * 64;
                continue;
            }
            page += u64::from(rest.trailing_zeros());
            let long = u64::from((!(word >> (page % 64))).trailing_zeros()).min(64 - page % 64);
            let piece = (page * PAGE).max(range.start)..((page + long) * PAGE).min(range.end);
            page += long;
            match pieces.last_mut() {
                _ if piece.start >= piece.end => {}
                Some(last) if last.end == piece.start => last.end = piece.end,
                _ => pieces.push(piece),
            }
        }
        pieces
    }
}

/// 读、写、执行三样，用 SECTION_MAP_* 的位表示。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rights(u32);

impl Rights {
    /// 按这种保护映射，以后最多能做什么（NtMapViewOfSection/of_*）。
    fn given_by(protect: u32) -> Rights {
        let mut rights = 0;
        if protect & !(space::PAGE_NOACCESS | space::PAGE_EXECUTE) & 0xff != 0 {
            rights |= SECTION_MAP_READ;
        }
        if protect & (space::PAGE_READWRITE | space::PAGE_EXECUTE_READWRITE) != 0 {
            rights |= SECTION_MAP_WRITE;
        }
        if protect & 0xf0 != 0 {
            rights |= SECTION_MAP_EXECUTE;
        }
        Rights(rights)
    }
    /// 想要这种保护，得先有什么。能写的不另外要求能读（NtMapViewOfSection/handle_write）。
    fn needed_by(protect: u32) -> Rights {
        let given = Rights::given_by(protect).0;
        Rights(if given & SECTION_MAP_WRITE != 0 { given & !SECTION_MAP_READ } else { given })
    }
    /// 已经按 `has` 映射的（或者按它建的 section），能不能改成 `wanted`。
    pub fn allow(has: u32, wanted: u32) -> bool {
        Rights::needed_by(wanted).0 & !Rights::given_by(has).0 == 0
    }
    /// 映射要的句柄权限。PAGE_NOACCESS 也要能读（NtMapViewOfSection/handle_write、handle_execute）。
    pub fn handle_access(protect: u32) -> u32 {
        match Rights::needed_by(protect).0 {
            0 => SECTION_MAP_READ,
            rights => rights,
        }
    }
}

enum Content<S> {
    /// 共享内存，或者照原样映射的文件
    Plain(S),
    /// `runs`：会不会执行。不会的整个只读
    Image { image: Arc<Image<S>>, runs: bool, _held: Option<Box<dyn Send + Sync>> },
}

/// 一个 section。
pub struct Section<S> {
    content: Content<S>,
    protect: u32,
    attributes: u32,
    size: u64,
    /// 先预留的 section：哪些页提交过了。别的种类全都提交了，是 None
    committed: Option<Committed>,
    /// 几个进程共用的（ADR 0288）：拿着表里那一项
    link: Option<crate::shared::Link>,
    pub(crate) security: crate::security::Secured,
}

impl<S: Source> Section<S> {
    /// 几个进程共用的有名字的 section（ADR 0288）：内存是表里那一项的号对应的那一块。`made` 是这个进程刚给它建好的那一块
    pub fn shared(record: &crate::shared::Record, made: Option<S>) -> Option<Section<S>> {
        let state = record.state.load(std::sync::atomic::Ordering::Acquire);
        let (protect, attributes, size) = (state as u32, (state >> 32) as u32, record.extra);
        let source = made.or_else(|| S::shared(record.serial, size, false))?;
        let committed = (attributes == SEC_RESERVE).then(|| Committed::of(&source, size));
        let link = Some(crate::shared::Link::of(record));
        Some(Section {
            content: Content::Plain(source),
            protect,
            attributes,
            size,
            committed,
            link,
            security: crate::security::Secured::shared(record),
        })
    }
}

/// 交给别的进程时，除了那块内存（文件）本身还要说的：保护、种类、多大。先预留的提交过哪些跟着内存走（[`Source::marks`]）
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shape {
    pub protect: u32,
    pub attributes: u32,
    pub size: u64,
}

impl Shape {
    /// 是从文件来的，不是一块共享内存
    pub fn has_file(&self) -> bool {
        self.attributes & SEC_FILE != 0
    }
}

impl<S> Section<S> {
    /// 交给别的进程时说的（[`Shape`]）。映像的是 None
    pub fn shape(&self) -> Option<Shape> {
        let Content::Plain(_) = self.content else { return None };
        Some(Shape { protect: self.protect, attributes: self.attributes, size: self.size })
    }
    /// 在几个进程共用的表里的（有名字的），是哪一项
    pub fn in_table(&self) -> Option<crate::shared::Shared> {
        self.link.as_ref().map(crate::shared::Shared::from)
    }
    /// 别的进程交过来的：`source` 是同一块内存（同一个文件）；在共用的表里的，`record` 是那一项，描述符看它的
    pub fn handed_over(source: S, shape: Shape, record: Option<&crate::shared::Record>) -> Section<S>
    where
        S: Source,
    {
        let Shape { protect, attributes, size } = shape;
        let committed = (attributes & SEC_RESERVE != 0).then(|| Committed::of(&source, size));
        Section {
            content: Content::Plain(source),
            protect,
            attributes,
            size,
            committed,
            link: record.map(crate::shared::Link::of),
            security: record.map_or_else(Default::default, crate::security::Secured::shared),
        }
    }
    #[cfg(test)]
    pub(crate) fn for_test(source: S, size: u64, protect: u32, reserved: bool) -> Section<S>
    where
        S: Source,
    {
        let attributes = if reserved { SEC_RESERVE } else { SEC_COMMIT };
        let committed = reserved.then(|| Committed::of(&source, size));
        Section {
            content: Content::Plain(source),
            protect,
            attributes,
            size,
            committed,
            link: None,
            security: Default::default(),
        }
    }
    /// 几个进程共用的样子：没有文件、不是映像的才能共用（[`Source::shared`]）；保护和种类放在状态字里，大小放在 extra 里
    pub fn fresh(&self) -> Option<crate::shared::Fresh> {
        let plain = matches!(self.content, Content::Plain(_)) && self.attributes & SEC_FILE == 0;
        plain.then(|| crate::shared::Fresh {
            kind: crate::shared::SharedKind::Section,
            state: u64::from(self.protect) | u64::from(self.attributes) << 32,
            extra: self.size,
            security: Vec::new(),
        })
    }
    pub fn source(&self) -> &S {
        match &self.content {
            Content::Plain(source) => source,
            Content::Image { image, .. } => image.source(),
        }
    }
    pub fn image(&self) -> Option<&Arc<Image<S>>> {
        match &self.content {
            Content::Plain(_) => None,
            Content::Image { image, .. } => Some(image),
        }
    }
    /// 会执行的映像才特意放到它自己的地址上（image_no_execute_dynamicbase、image_all_writable）
    pub fn wants_home(&self) -> bool {
        matches!(&self.content, Content::Image { image, runs: true, .. } if image.has_code())
    }
    /// 映射时能不能要这种保护。
    pub fn check_view(&self, protect: u32) -> Result<(), Status> {
        match self.content {
            Content::Plain(_) if !Rights::allow(self.protect, protect) => Err(Status::SECTION_PROTECTION),
            // 文档「ZwMapViewOfSection」：映像不看这个参数，不执行的映像只能写 PAGE_READONLY
            Content::Image { runs: false, .. } if protect != space::PAGE_READONLY => {
                Err(Status::INVALID_PAGE_PROTECTION)
            }
            _ => Ok(()),
        }
    }
    /// 映射以后，这一块「申请时的保护」是什么（NtQueryVirtualMemory/image_header、image_no_execute_code）
    pub fn view_protect(&self, protect: u32) -> u32 {
        match self.content {
            Content::Image { runs: true, .. } => space::PAGE_EXECUTE_WRITECOPY,
            _ => protect,
        }
    }
    /// 刚映射好时，`range` 里哪些地方能碰、各是什么保护。`protect` 是映射时写的
    pub fn pieces(&self, range: Range<u64>, protect: u32) -> Vec<(Range<u64>, u32)> {
        match &self.content {
            Content::Plain(_) => self.committed_in(range).into_iter().map(|piece| (piece, protect)).collect(),
            Content::Image { image, runs, .. } => {
                let only_read = |own| if *runs { own } else { space::PAGE_READONLY };
                image.parts_in(&range).into_iter().map(|(part, own)| (part, only_read(own))).collect()
            }
        }
    }
    /// 能映射多少：往上取到整页
    pub fn mappable(&self) -> u64 {
        self.size.next_multiple_of(PAGE)
    }
    /// 内容在程序给的文件里（不是没有文件的共享内存，也不是映像）
    pub fn is_file(&self) -> bool {
        matches!(self.content, Content::Plain(_)) && self.attributes & SEC_FILE != 0
    }
    pub fn is_reserved(&self) -> bool {
        self.committed.is_some()
    }

    /// 有没有地方在 `seen` 那次以后提交过；有的答现在是第几次（全都提交了的答 None）
    pub fn committed_since(&self, seen: u64) -> Option<u64> {
        self.committed.as_ref().map(Committed::times).filter(|times| *times != seen)
    }
    /// `range` 里提交过的几段
    pub fn committed_in(&self, range: Range<u64>) -> Vec<Range<u64>> {
        self.committed.as_ref().map_or_else(|| vec![range.clone()], |committed| committed.within(range.clone()))
    }
    pub fn commit(&self, range: &Range<u64>) {
        if let Some(committed) = &self.committed {
            committed.add(range);
        }
    }
}

/// `NtCreateSection` 的参数。
#[derive(Debug, Clone, Copy)]
pub struct Create {
    pub access: u32,
    /// 没给大小的指针是 None
    pub size: Option<i64>,
    pub protect: u32,
    pub attributes: u32,
    /// 没有文件是 0
    pub file: Handle,
}

/// 新建的句柄有哪些权限：通用权限对应哪些见 [`crate::security::Class`]（NtMapViewOfSection/generic_*、NtQuerySection/generic_rights）。
pub fn specific_access(access: u32) -> u32 {
    crate::security::SECTION.specific(access)
}

/// `NtCreateSection`，没有名字的。返回新的句柄。
pub fn create<H: Host>(
    handles: &Handles<Object<H>>,
    images: &Images<<H::Pages as Pages>::Source>,
    call: Create,
) -> Result<Handle, Status> {
    let section = build(handles, images, call)?;
    Ok(handles.insert(Object::Section(section), specific_access(call.access)))
}

/// `NtCreateSection` 建出来的 section，还没放进句柄表，也还没起名字（名字见 [`crate::names`]）。
/// 句柄的权限是 `specific_access(call.access)`。
pub fn build<H: Host>(
    handles: &Handles<Object<H>>,
    images: &Images<<H::Pages as Pages>::Source>,
    call: Create,
) -> Result<Arc<Section<<H::Pages as Pages>::Source>>, Status> {
    let protect = call.protect;
    // 八种里除了 PAGE_NOACCESS 都行，什么都不能加（/every_protect、/guard_nocache_writecombine_two）
    if protect & !0xfe != 0 || protect.count_ones() != 1 {
        return Err(Status::INVALID_PAGE_PROTECTION);
    }
    let runs = call.attributes != SEC_IMAGE_NO_EXECUTE;
    let kind = if runs { call.attributes & !MORE } else { SEC_IMAGE };
    // 文档「CreateFileMapping」：映像不能再加别的（/image_and_commit_reserve_no_execute）
    let alone = kind != SEC_IMAGE || !runs || call.attributes == SEC_IMAGE;
    if ![SEC_COMMIT, SEC_RESERVE, SEC_IMAGE].contains(&kind) || !alone {
        return Err(Status::INVALID_PARAMETER_6);
    }
    if !runs && protect != space::PAGE_READONLY {
        return Err(Status::INVALID_PAGE_PROTECTION);
    }
    if kind == SEC_IMAGE && call.file == 0 {
        return Err(Status::INVALID_FILE_FOR_SECTION);
    }
    if kind != SEC_IMAGE && call.attributes & MORE != 0 {
        return Err(Status::NOT_IMPLEMENTED);
    }
    let wanted = match call.size {
        None => 0,
        Some(size) => u64::try_from(size).map_err(|_| Status::SECTION_TOO_BIG)?,
    };
    let section = if call.file == 0 {
        if wanted == 0 {
            return Err(Status::INVALID_PARAMETER_4);
        }
        // 比整个地址空间还大的，建了也映射不了
        if wanted > space::HIGHEST {
            return Err(Status::SECTION_TOO_BIG);
        }
        let size = wanted.next_multiple_of(PAGE);
        let source = <H::Pages as Pages>::Source::memory(size).ok_or(Status::NO_MEMORY)?;
        let committed = (kind == SEC_RESERVE).then(|| Committed::of(&source, size));
        Section {
            content: Content::Plain(source),
            protect,
            attributes: kind,
            size,
            committed,
            link: None,
            security: Default::default(),
        }
    } else {
        let Opened { object, access } = handles.get(call.file)?;
        let Object::File(file) = object else { return Err(Status::OBJECT_TYPE_MISMATCH) };
        if file_access(protect) & !access != 0 {
            return Err(Status::ACCESS_DENIED);
        }
        if !file.is_disk() {
            return Err(Status::INVALID_FILE_FOR_SECTION);
        }
        let source = <H::Pages as Pages>::Source::file(file.storage())?;
        if kind == SEC_IMAGE {
            let image = images.open(&source)?;
            let size = if wanted == 0 { image.size() } else { wanted };
            if size > image.size() {
                return Err(Status::SECTION_TOO_BIG);
            }
            // deleting.c 只问了 SEC_IMAGE。SEC_IMAGE_NO_EXECUTE 留待真机补问。
            let held = if runs { source.hold_image()? } else { None };
            let content = Content::Image { image, runs, _held: held };
            return Ok(Arc::new(Section {
                content,
                protect,
                attributes: SEC_IMAGE | SEC_FILE,
                size,
                committed: None,
                link: None,
                security: Default::default(),
            }));
        }
        let size = source.size()?;
        if wanted > size {
            // 比文件大：能写的就把文件变长，不能写的不行（/file_grows、/file_too_big_writecopy）
            if file_access(protect) & FILE_WRITE_DATA == 0 {
                return Err(Status::SECTION_TOO_BIG);
            }
            source.grow(wanted)?;
        }
        let size = if wanted == 0 { size } else { wanted };
        if size == 0 {
            return Err(Status::MAPPED_FILE_SIZE_ZERO);
        }
        // 文档：SEC_RESERVE 对文件不起作用
        Section {
            content: Content::Plain(source),
            protect,
            attributes: SEC_FILE,
            size,
            committed: None,
            link: None,
            security: Default::default(),
        }
    };
    Ok(Arc::new(section))
}

/// 建这种保护的 section，文件的句柄要有什么权限（NtCreateSection/file_*）。
fn file_access(protect: u32) -> u32 {
    match protect {
        space::PAGE_READWRITE => FILE_READ_DATA | FILE_WRITE_DATA,
        space::PAGE_EXECUTE => FILE_EXECUTE,
        space::PAGE_EXECUTE_READ | space::PAGE_EXECUTE_WRITECOPY => FILE_READ_DATA | FILE_EXECUTE,
        space::PAGE_EXECUTE_READWRITE => FILE_READ_DATA | FILE_WRITE_DATA | FILE_EXECUTE,
        _ => FILE_READ_DATA,
    }
}

/// 按句柄找 section，`access` 里的权限要都有。
pub fn find<H: Host>(
    handles: &Handles<Object<H>>,
    handle: Handle,
    access: u32,
) -> Result<Arc<Section<<H::Pages as Pages>::Source>>, Status> {
    let Opened { object, access: has } = handles.get(handle)?;
    let Object::Section(section) = object else { return Err(Status::OBJECT_TYPE_MISMATCH) };
    if access & !has != 0 {
        return Err(Status::ACCESS_DENIED);
    }
    Ok(section)
}

/// `NtQuerySection` 的 SectionBasicInformation 多大：基址、属性、大小。
pub const BASIC_INFORMATION_SIZE: usize = 0x18;

impl<S> Section<S> {
    /// 64 位程序里的样子。基址总是 0（NtQuerySection/commit）。
    pub fn basic_information(&self) -> [u8; BASIC_INFORMATION_SIZE] {
        let mut bytes = [0; BASIC_INFORMATION_SIZE];
        bytes[0x08..0x0c].copy_from_slice(&self.attributes.to_le_bytes());
        bytes[0x10..].copy_from_slice(&self.size.to_le_bytes());
        bytes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 只要大小的内容
    impl Source for () {
        type File = ();
        type Identity = ();
        fn memory(_: u64) -> Option<()> {
            Some(())
        }
        fn file((): &()) -> Result<(), Status> {
            unreachable!()
        }
        fn size(&self) -> Result<u64, Status> {
            unreachable!()
        }
        fn grow(&self, _: u64) -> Result<(), Status> {
            unreachable!()
        }
        fn identity(&self) -> Result<(), Status> {
            unreachable!()
        }
        fn read(&self, _: u64, _: &mut [u8]) -> Result<usize, Status> {
            unreachable!()
        }
        fn edit<R>(&self, _: u64, _: impl FnOnce(&mut [u8]) -> R) -> Result<R, Status> {
            unreachable!()
        }
    }

    /// 一页一位，记在一个个 64 位的字里：段跨过字的边、一整个字都是、最后不满一个字，拼出来都是连着的一段；要的范围不从页边开始也行
    #[test]
    fn committed_pieces_cross_the_words_they_are_kept_in() {
        let page = |n: u64| n * PAGE;
        let s = Section::for_test((), page(300), space::PAGE_READWRITE, true);
        let first = s.committed_since(0);
        assert_eq!(first, None, "还没提交过");
        s.commit(&(page(60)..page(200)));
        s.commit(&(page(299)..page(300)));
        assert_eq!(s.committed_in(0..page(300)), [page(60)..page(200), page(299)..page(300)]);
        let across = page(63) + 0x10..page(128) + 1;
        assert_eq!(s.committed_in(across.clone()), std::slice::from_ref(&across));
        assert_eq!(s.committed_in(page(200)..page(299)), []);
        let twice = s.committed_since(0).unwrap();
        assert_eq!(s.committed_since(twice), None, "没有新的");
        s.commit(&(page(1)..page(2)));
        assert!(s.committed_since(twice).is_some_and(|times| times != twice));
    }

    #[test]
    fn committed_pieces_join_up() {
        let s = Section::for_test((), 0x10000, space::PAGE_READWRITE, true);
        let all = |s: &Section<()>| s.committed_in(0..0x10000);
        assert!(all(&s).is_empty());
        for range in [0x1000..0x2000, 0x5000..0x6000, 0x8000..0x9000] {
            s.commit(&range);
        }
        assert_eq!(all(&s), [0x1000..0x2000, 0x5000..0x6000, 0x8000..0x9000]);
        s.commit(&(0x2000..0x3000)); // 紧挨着
        s.commit(&(0x4000..0x8800)); // 盖住一段、碰到一段
        assert_eq!(all(&s), [0x1000..0x3000, 0x4000..0x9000]);
        s.commit(&(0x4000..0x5000)); // 已经有了
        assert_eq!(all(&s), [0x1000..0x3000, 0x4000..0x9000]);
        assert_eq!(s.committed_in(0x2000..0x4001), [0x2000..0x3000, 0x4000..0x4001]);
    }
}
