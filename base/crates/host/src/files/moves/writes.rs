// SPDX-License-Identifier: LGPL-2.1-or-later
//! Apple open(2)、kqueue(2)、stat(2)。目录盖普通文件要先把旧稿移到旁边，
//! 期间别的程序仍能经原描述符写入。改名本身会改 ctime，写入者也能恢复 mtime，
//! 所以从移开前听这份文件的写入、追加和属性变化（本机截短报 NOTE_ATTRIB）。
use super::super::{names, workspace};
use super::{nolinks, Metadata, Spot, Target};
use std::fs::File;
use std::hash::{DefaultHasher, Hasher};
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::fs::FileExt;

pub(in crate::files) struct Writes {
    watch: Option<Watch>,
    pub(super) file: File,
    target: Target,
    body: Option<Body>,
}

// Apple mmap(2)、kqueue(2)、pread(2)。MAP_SHARED 未刷时，原描述符能读到改写，
// 事件、长度和时间却可能都没变（cover-writes）。覆盖期间保留原文，选址时的大稿按块算校验值，
// 避免每个打印作业一直留着整份稿。超出本地读量上限的仍只听事件、查长度和时间。
pub(in crate::files) enum Body {
    Bytes(Vec<u8>),
    Blocks { len: usize, sum: u64 },
}

const BLOCK: usize = 64 * 1024;
pub(in crate::files) const CHECK_CONTENT: std::ops::RangeInclusive<u64> = 1..=1024 * 1024;

impl crate::files::Found {
    /// ADR 0321 第 3 条、Apple mmap(2)、pread(2)。续装动手前后各读一次，比的是同一份小稿的正文。
    pub(crate) fn body_sum(&self) -> io::Result<Option<u64>> {
        Ok(Body::selected(self.spot(), self.metadata)?.map(|body| body.sum()))
    }
}

impl Body {
    // ADR 0353。凭据不留原文。Rust DefaultHasher 跨版本可能不同，读不到相同值时保留文件。
    pub(in crate::files) fn sum(&self) -> u64 {
        match self {
            Self::Bytes(bytes) => {
                let mut hash = DefaultHasher::new();
                for part in bytes.chunks(BLOCK) {
                    hash.write(part);
                }
                hash.finish()
            }
            Self::Blocks { sum, .. } => *sum,
        }
    }

    // Apple stat(2)、openat(2)。云端占位不为比正文打开，只写稿也不另求读权限。
    fn readable(at: Spot, old: Metadata) -> io::Result<Option<File>> {
        // 安全：只查 stat 的 SF_DATALESS 位。打开以后还要再核对一次。
        if !old.is_file()
            || !CHECK_CONTENT.contains(&(old.0.st_size as u64))
            || unsafe { workspace::keainie_dataless(old.0.st_flags) }
        {
            return Ok(None);
        }
        match nolinks::open_file(at) {
            Err(e) if e.kind() == io::ErrorKind::PermissionDenied => Ok(None),
            other => other.map(Some),
        }
    }

    // DOC_INFO_1、EndDocPrinter、ADR 0353。选址或交出拖入稿时读一次，不一直开着目标。
    pub(in crate::files) fn selected(at: Spot, old: Metadata) -> io::Result<Option<Self>> {
        let Some(file) = Self::readable(at, old)? else { return Ok(None) };
        let Some(body) = Self::try_capture(&file, old)? else { return Ok(None) };
        let len = old.0.st_size as usize;
        Ok(Some(if len > BLOCK { Self::Blocks { len, sum: body.sum() } } else { body }))
    }

    fn capture(file: &File, old: Metadata) -> Option<Self> {
        Self::try_capture(file, old).ok().flatten()
    }

    pub(in crate::files) fn try_capture(file: &File, old: Metadata) -> io::Result<Option<Self>> {
        if !CHECK_CONTENT.contains(&(old.0.st_size as u64)) || !old.is_file() {
            return Ok(None);
        }
        // 打印的 old 是选址时所见。按 Apple fstat(2)、fstatfs(2) 只读手里同一份本地文件。
        let now = super::held_open(file).ok_or_else(io::Error::last_os_error)?;
        if !now.is_file() || now.file() != old.file() || content(now) != content(old) {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        // 安全：只查 SF_DATALESS 和开着的描述符，卷信息写入本地变量。
        unsafe {
            let mut volume = std::mem::zeroed::<libc::statfs>();
            if libc::fstatfs(file.as_raw_fd(), &mut volume) != 0 {
                return Err(io::Error::last_os_error());
            }
            if workspace::keainie_dataless(now.0.st_flags) || volume.f_flags & libc::MNT_LOCAL as u32 == 0 {
                return Ok(None);
            }
        }
        #[cfg(test)]
        Fault::Read.check()?;
        let len = old.0.st_size as usize;
        let mut bytes = vec![0; len];
        file.read_exact_at(&mut bytes, 0)?;
        Ok(Some(Self::Bytes(bytes)))
    }

    // Apple pread(2)。按取校验值时的固定边界读，短读也不能断言没写过。
    // 最后一块多问一个字节，放锁后才追加也算改过。原描述符上的文件位置不动。
    pub(in crate::files) fn same(&self, file: &File) -> bool {
        let len = match self {
            Self::Bytes(bytes) => bytes.len(),
            Self::Blocks { len, .. } => *len,
        };
        let mut buf = vec![0; len.min(BLOCK) + 1];
        let mut hash = DefaultHasher::new();
        for at in (0..len).step_by(BLOCK) {
            let n = BLOCK.min(len - at);
            let ask = n + usize::from(at + n == len);
            if !matches!(file.read_at(&mut buf[..ask], at as u64), Ok(read) if read == n) {
                return false;
            }
            #[cfg(test)]
            if at == 0 {
                super::aside_writes::reading::first_block();
            }
            match self {
                Self::Bytes(bytes) => {
                    if buf[..n] != bytes[at..at + n] {
                        return false;
                    }
                }
                Self::Blocks { .. } => hash.write(&buf[..n]),
            }
        }
        match self {
            Self::Bytes(_) => true,
            Self::Blocks { sum, .. } => hash.finish() == *sum,
        }
    }
}

// Apple kqueue(2)。等长改写后能恢复写入时间，只有时间和长度不能判定未写。
// 要听时必须登记成功，不能把建队列或登记失败当成没有事件。
struct Watch {
    queue: OwnedFd,
    before: (i64, i64, i64),
    // 自己动手也会报的，光有这些不算别人动过。
    ours: u32,
    // 普通改名已有名字表在听。刚开即改、临时硬链接和输出稿另听源，描述符由调用方留到交付后。
    draft: Option<RawFd>,
}

fn content(m: Metadata) -> (i64, i64, i64) {
    (m.0.st_size, m.0.st_mtime, m.0.st_mtime_nsec)
}

#[cfg(test)]
use super::aside_writes::unwatched::Fault;

fn open_target(at: Spot) -> io::Result<File> {
    #[cfg(test)]
    Fault::Open.check()?;
    nolinks::open_itself(at)
}

impl Writes {
    // ADR 0353、Apple openat(2)、fstat(2)。交出拖入文件前已核对八项。
    // 收件人可能从这时起改稿，清理不能把自己刚读到的内容当成交付时的原文。
    pub(in crate::files) fn drop_sum(at: Spot, old: Metadata) -> Option<u64> {
        Some(Body::selected(at, old).ok()??.sum())
    }

    // Apple mmap(2)、pread(2)。输出稿写完或中断时才有正文，从准备清理起比对。
    // 范围内的拖入稿还必须有交付时的校验值，由 DropGuard::complete 先把关。
    pub(super) fn for_cleanup(at: Spot, old: Metadata, sum: Option<u64>) -> io::Result<Option<Self>> {
        if !CHECK_CONTENT.contains(&(old.0.st_size as u64)) {
            return Self::start(at, Target::of(old));
        }
        // 安全：同 drop_sum。交出后被卸下的云端文件也留下。
        if unsafe { workspace::keainie_dataless(old.0.st_flags) } {
            return Ok(None);
        }
        // Apple kqueue(2)、pread(2)。先听再读，移开后仍从同一描述符比对。
        let file = nolinks::open_file(at)?;
        let Some(mut writes) = Self::watch(file, Target::of(old))? else { return Ok(None) };
        let Some(body) = Body::capture(&writes.file, old) else { return Ok(None) };
        if sum.is_some_and(|expected| body.sum() != expected) {
            return Ok(None);
        }
        writes.body = Some(body);
        Ok(Some(writes))
    }

    // Apple kqueue(2)、mmap(2)。移开前先听再读，免得错过读取期间的普通写。
    // 不能读正文时仍用 O_EVTONLY。开到别的名字交给上层重认，读盘出错则停在移开前。
    pub(super) fn displacing(at: Spot, old: Metadata) -> io::Result<Option<Self>> {
        let target = Target::of(old);
        let file = match Body::readable(at, old) {
            Ok(Some(file)) => file,
            Ok(None) => return Self::start(at, target),
            Err(e) if super::is_gone(&e) => return Ok(None),
            Err(e) => return Err(e),
        };
        let Some(mut writes) = Self::watch(file, target)? else { return Ok(None) };
        writes.body = Body::try_capture(&writes.file, old)?;
        Ok(Some(writes))
    }

    pub(super) fn start(at: Spot, old: Target) -> io::Result<Option<Self>> {
        let flags = libc::O_EVTONLY | libc::O_NOFOLLOW_ANY | libc::O_NONBLOCK;
        let file = match nolinks::open_with(at, flags) {
            Err(e) if super::is_gone(&e) => return Ok(None),
            other => other?,
        };
        Self::watch(File::from(file), old)
    }

    fn watch(file: File, old: Target) -> io::Result<Option<Self>> {
        let queue = Self::listen(&file, libc::NOTE_ATTRIB, None)?;
        // 先听再认。开到别的文件，或登记前已经变过的，交回上层重查。
        let now = super::held_open(&file).ok_or(io::ErrorKind::PermissionDenied)?;
        let watch = Some(Watch { queue, before: content(now), ours: 0, draft: None });
        Ok((Target::of(now) == old).then_some(Self { watch, file, target: old, body: None }))
    }

    // Server 2025 的 SV/writing_* 和 race 答卷，规矩 2。Mac 程序没有登记共享方式，
    // 在核对后写进旧稿，覆盖仍会成功。用原来留副本的只读描述符听，符号链接只保留原有的盖错补救。
    // 普通覆盖在旧稿上只听正文写入，截短另比长度。仅改权限或链接数不该多一份文件。
    pub(super) fn covered(at: Spot, listen: bool, draft: Option<RawFd>) -> io::Result<Option<Self>> {
        // Apple openat(2)、renameatx_np(2)。只准改名、不准读的原来就不能克隆，
        // 显式 POSIX 也只尽力留底。普通覆盖遇到资源或读盘错误必须停在改名前。
        let file = match open_target(at) {
            Err(e) if !listen || e.kind() == io::ErrorKind::PermissionDenied => return Ok(None),
            other => other?,
        };
        let Some(now) = super::held_open(&file) else {
            return if listen { Err(io::Error::last_os_error()) } else { Ok(None) };
        };
        // Apple pread(2)。已经打开可读的普通文件，初读报错时没有原文能核对，
        // 和目录移开一样停在改名前。硬链接还没建临时名，出错也不用收回。
        let mut held = Self::listen_before_cover(file, now, listen && now.is_file(), draft)?;
        if held.watch.is_some() {
            held.body = Body::try_capture(&held.file, now)?;
        }
        Ok(Some(held))
    }

    // Apple kqueue(2)、DOC_INFO_1、EndDocPrinter。普通覆盖和打印都听手上的旧稿，
    // 不另按名字开。打印在查共享前就开始听，文件号不固定的盘仍只做覆盖前复核。
    pub(in crate::files) fn before_cover(
        file: File,
        old: Metadata,
        listen: bool,
        draft: Option<RawFd>,
        selected: Option<Body>,
    ) -> io::Result<Self> {
        let mut held = Self::listen_before_cover(file, old, listen, draft)?;
        // 打印可能只获准写。选址时读过的原文优先，不能用这时的内容顶替。
        held.body = selected.or_else(|| held.watch.as_ref().and_then(|_| Body::capture(&held.file, old)));
        Ok(held)
    }

    fn listen_before_cover(file: File, old: Metadata, listen: bool, draft: Option<RawFd>) -> io::Result<Self> {
        let watch = if listen {
            Some(Watch { queue: Self::listen(&file, 0, draft)?, before: content(old), ours: 0, draft })
        } else {
            None
        };
        Ok(Self { watch, file, target: Target::of(old), body: None })
    }

    // Apple fstat(2)、fstatat(2)。打印选址、打开旧稿和查完共享时都得是同一份。
    pub(in crate::files) fn checked(&self, to: Spot) -> io::Result<bool> {
        Ok(super::held_open(&self.file).is_some_and(|now| Target::of(now) == self.target)
            && self.target.unchanged(to)?)
    }

    // Apple pread(2)、kqueue(2)。先比旧稿，等临时稿也比完才收写入事件。
    pub(in crate::files) fn check_body(&self) -> io::Result<()> {
        #[cfg(test)]
        super::aside_writes::step("查完共享");
        if self.body.as_ref().is_some_and(|body| !body.same(&self.file)) {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        Ok(())
    }

    // Apple renameatx_np(2)、clonefile(2)。复核后从旧描述符写入也可能丢掉最后一个名字。
    // 同普通覆盖，只在原目录留副本，不再改正名。交付成功后，留副本失败也不能重交。
    pub(in crate::files) fn publish(self, draft: Spot, to: Spot) -> io::Result<super::After> {
        if !self.still_quiet() || !self.target.unchanged(to)? {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        super::cover(draft, to)?;
        let mut after = super::After::default();
        self.keep_if_needed(to, &mut after);
        Ok(after)
    }

    pub(super) fn matches(&self, old: Target) -> bool {
        self.target == old
    }

    pub(super) fn keep_if_needed(mut self, to: Spot, after: &mut super::After) {
        // 规矩 2。还有别名就不另存。已听到改写或认出盖错，照旧立即补救。
        // 否则把旧描述符和原文带到放锁以后再比，不再按名字打开。
        if self.watch.is_none() {
            return;
        }
        let Some(now) = super::held_open(&self.file).filter(|m| m.nlink() == 0) else { return };
        if !self.unchanged(now, Some(to)) {
            after.keep(self.file, to);
        } else if self.body.is_some() {
            // Apple kqueue(2)、pread(2)。放锁后逐块读回时，别人仍能写已读过的部分。
            // 留住旧稿的队列。源改名已经核过，放锁后不能再借用源描述符，也不管下一次改名。
            if let Some(watch) = &mut self.watch {
                watch.draft = None;
            }
            after.copy = Some(super::Pending::Compare(self));
        }
    }

    fn listen(file: &File, extra: u32, draft: Option<RawFd>) -> io::Result<OwnedFd> {
        #[cfg(test)]
        Fault::Queue.check()?;
        // 安全：kqueue 返回独占的新描述符或 -1。和名字表的队列分开，不能取走别人的事件。
        let fd = unsafe { libc::kqueue() };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        // 安全：上面取得的描述符只交给 queue。
        let queue = unsafe { OwnedFd::from_raw_fd(fd) };
        // 安全：只改新建队列的标志。
        if unsafe { libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC) } < 0 {
            return Err(io::Error::last_os_error());
        }
        #[cfg(test)]
        Fault::Register.check()?;
        let entry = |fd: RawFd, fflags| libc::kevent64_s {
            ident: fd as u64,
            filter: libc::EVFILT_VNODE,
            flags: libc::EV_ADD | libc::EV_CLEAR,
            fflags,
            data: 0,
            udata: 0,
            ext: [0; 2],
        };
        // Apple kqueue(2)。同一次登记，两份文件各一项。任一出错就随队列一起撤销。
        let changes = [
            entry(file.as_raw_fd(), libc::NOTE_WRITE | libc::NOTE_EXTEND | extra),
            entry(draft.unwrap_or_default(), libc::NOTE_RENAME),
        ];
        let count = if draft.is_some() { 2 } else { 1 };
        // 安全：只交前 count 项，不收事件。文件和队列都活到收尾。
        if unsafe { libc::kevent64(fd, changes.as_ptr(), count, std::ptr::null_mut(), 0, 0, std::ptr::null()) } != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(queue)
    }

    // 改名自己会报 NOTE_ATTRIB 的盘，改完再说。写入、追加照样听，长度、时间和正文照样比。
    pub(super) fn expect_attributes(&mut self) {
        if let Some(watch) = &mut self.watch {
            watch.ours = libc::NOTE_ATTRIB;
        }
    }

    // 没听到写入，也比长度和写入时间。查不清时不把移开的稿件当成可删的旧稿。
    pub(super) fn quiet(&self) -> bool {
        // Apple kqueue(2)。改过刚读完的块再还原时间，只有读完以后收事件才能发现。
        self.body.as_ref().is_none_or(|body| body.same(&self.file)) && self.still_quiet()
    }

    fn still_quiet(&self) -> bool {
        super::held_open(&self.file).is_some_and(|now| self.unchanged(now, None))
    }

    fn unchanged(&self, now: Metadata, to: Option<Spot>) -> bool {
        let Some(watch) = &self.watch else { return true };
        if content(now) != watch.before {
            return false;
        }
        let mut events = [std::mem::MaybeUninit::<libc::kevent64_s>::uninit(); 2];
        let zero = libc::timespec { tv_sec: 0, tv_nsec: 0 };
        // 安全：两个描述符各有一个过滤器，零超时一次收完。只读系统返回的项。
        let count = unsafe {
            libc::kevent64(watch.queue.as_raw_fd(), std::ptr::null(), 0, events.as_mut_ptr().cast(), 2, 0, &zero)
        };
        if count < 0 {
            return false;
        }
        let mut renamed = false;
        for event in events.iter().take(count as usize) {
            // 安全：在上面返回的项数之内。
            let event = unsafe { event.assume_init_ref() };
            let own = event.ident == self.file.as_raw_fd() as u64;
            if event.flags & libc::EV_ERROR != 0 || own && event.fflags & !watch.ours != 0 {
                return false;
            }
            renamed |= watch.draft.is_some() && event.fflags & libc::NOTE_RENAME != 0;
        }
        // RC/saving_together。正名已经是下一稿，可能只是交付后又存了一次。源没报改名，
        // 且按原目录查到正名确实是别的文件，才按盖错补救。查不到不能断定盖错。
        let (Some(to), Some(fd)) = (to, watch.draft) else { return !renamed };
        renamed
            || names::stat(fd)
                .zip(Metadata::direct(to).ok())
                .is_none_or(|(src, dest)| Metadata(src).file() == dest.file())
    }
}

// Apple pread(2)、fstat(2)。不能借选址时的长度读到替换稿，也不能动原句柄的文件位置。
#[cfg(test)]
#[test]
fn bounded_read() -> io::Result<()> {
    use std::io::{Seek, SeekFrom};
    let dir = super::tests::empty_folder("cover-bytes");
    let path = dir.join("doc");
    let mut file = File::create_new(&path)?;
    let capture = || Metadata::direct(&path);
    assert!(Body::capture(&file, capture()?).is_none());
    file.set_len(1048577)?;
    assert!(Body::capture(&file, capture()?).is_none());
    file.set_len(65536)?;
    file.seek(SeekFrom::Start(42))?;
    let old = capture()?;
    let write_only = File::options().write(true).open(&path)?;
    assert!(Body::capture(&write_only, old).is_none());
    let other = File::create_new(dir.join("other"))?;
    other.set_len(65536)?;
    assert!(Body::capture(&other, old).is_none());
    let body = Body::capture(&file, old).ok_or(io::ErrorKind::InvalidData)?;
    assert!(body.same(&file));
    assert!(!body.same(&write_only));
    file.set_len(65537)?;
    assert!(!body.same(&file));
    file.set_len(65535)?;
    assert!(!body.same(&file));
    assert_eq!(file.stream_position()?, 42);
    std::fs::remove_dir_all(dir)
}

// Apple pread(2)。两种保留方式都只认全部字节和原长度，文件位置始终不动。
#[cfg(test)]
#[test]
fn multi_block_read() -> io::Result<()> {
    use std::io::{Seek, SeekFrom};
    let dir = super::tests::empty_folder("cover-block-read");
    let path = dir.join("doc");
    let mut file = File::create_new(&path)?;
    let write_only = File::options().write(true).open(&path)?;
    file.seek(SeekFrom::Start(42))?;
    for len in [65537, 131072, 196611, 1048576] {
        file.set_len(0)?;
        file.set_len(len)?;
        let old = Metadata::direct(&path)?;
        let held = Body::capture(&file, old).ok_or(io::ErrorKind::InvalidData)?;
        let selected = Body::selected(path.as_path().into(), old)?.ok_or(io::ErrorKind::InvalidData)?;
        assert!(matches!(held, Body::Bytes(_)));
        assert!(matches!(selected, Body::Blocks { .. }));
        assert_eq!(held.sum(), selected.sum());
        for body in [held, selected] {
            assert!(body.same(&file));
            assert!(!body.same(&write_only));
            for offset in [0, 65535, 65536, len - 1] {
                file.write_all_at(&[1], offset)?;
                assert!(!body.same(&file));
                file.write_all_at(&[0], offset)?;
            }
            file.set_len(len + 1)?;
            assert!(!body.same(&file));
            file.set_len(len - 1)?;
            assert!(!body.same(&file));
            file.set_len(len)?;
            assert!(body.same(&file));
        }
        assert_eq!(file.stream_position()?, 42);
    }
    std::fs::remove_dir_all(dir)
}
