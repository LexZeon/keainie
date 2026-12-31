// SPDX-License-Identifier: LGPL-2.1-or-later
//! 句柄表：程序手里的一个号码对应哪个对象、准它做什么。整张表在本进程里，查一次不用问别人。

use crate::Status;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// 程序手里的句柄值。64 位程序里是 8 字节，负数是伪句柄。
pub type Handle = i64;

/// 伪句柄：当前进程、当前线程（文档「GetCurrentProcess」「GetCurrentThread」）。
pub const CURRENT_PROCESS: Handle = -1;
pub const CURRENT_THREAD: Handle = -2;

/// 查到的东西：对象，和打开时准许的操作。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Opened<T> {
    pub object: T,
    pub access: u32,
}

/// 有名字的对象（[`crate::names`]），它的每个句柄都拿着同一个：最后一个句柄关了，这个就没了，名字也就找不到了。
/// 视图拿着对象本身，不拿这个：视图还映射着、句柄都关了，名字照样没了（NtOpenSection/named_while_mapped）。
/// 几个进程共用的（ADR 0288）还带着宿主给的「这个进程有句柄」（[`crate::shared::Record::holder`]），一起丢掉。
#[derive(Default)]
pub struct NameHold {
    holder: Option<Kept>,
    /// 名字记在哪个目录里。目录自己的句柄可以一个也没有（按整条路径走到的），名字还占着，记着它的那份目录就要还在
    _inside: Option<Kept>,
    path: Path,
}

/// 从根写起的整条名字，问起来才用得到（`NtQueryObject` 的第 1 类，tools/nt-answers/twenty/objnames.c）
#[derive(Default)]
enum Path {
    #[default]
    None,
    /// 建的时候就知道的
    Known(Vec<u16>),
    /// 几个进程共用的：写法照建它的那个进程的，问起来再去表里看
    Shared(&'static dyn crate::shared::Shelf, u64),
}
type Kept = Arc<dyn std::any::Any + Send + Sync>;

impl NameHold {
    pub fn shared(record: &crate::shared::Record) -> NameHold {
        let path = Path::Shared(record.shelf, record.serial);
        NameHold { holder: Some(record.holder.clone()), _inside: None, path }
    }
    /// 整条名字是 `path`
    pub(crate) fn called(self, path: Vec<u16>) -> NameHold {
        NameHold { path: Path::Known(path), ..self }
    }
    /// 整条名字。没有名字、问不到的是空的
    pub(crate) fn path(&self) -> Vec<u16> {
        match &self.path {
            Path::None => Vec::new(),
            Path::Known(path) => path.clone(),
            Path::Shared(shelf, serial) => crate::names::shared_path(*shelf, *serial).unwrap_or_default(),
        }
    }
    /// 是不是几个进程共用的
    pub(crate) fn is_shared(&self) -> bool {
        self.holder.is_some()
    }
    /// 同上，名字记在 `directory` 里
    pub fn inside(self, directory: Kept) -> NameHold {
        NameHold { _inside: Some(directory), ..self }
    }
}

impl std::fmt::Debug for NameHold {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(if self.is_shared() { "NameHold(shared)" } else { "NameHold" })
    }
}

/// 句柄自己的两个标志（文档「SetHandleInformation」）：子进程继承（HANDLE_FLAG_INHERIT）、保护不让关（HANDLE_FLAG_PROTECT_FROM_CLOSE）。
/// 只在这一个句柄上，同一个对象的别的句柄不受影响（NtSetInformationObject/other_handle_untouched）。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct HandleFlags {
    pub inherit: bool,
    pub protect: bool,
}

/// 要交给别的进程的一个句柄（[`Handles::lend`]、[`Handles::inheritable`]）、从别的进程拿来的（[`crate::duplicate::Elsewhere::take`]）：
/// 对象和权限、标志，还有它占着的名字。那边接好以前一直拿着：不然这边先关掉源句柄，名字会断一下，别的进程正好在找就找不到了
#[derive(Debug, Clone)]
pub struct Lent<T> {
    pub opened: Opened<T>,
    pub flags: HandleFlags,
    pub name: Option<Arc<NameHold>>,
}

/// [`Handles::describe`] 查到的：对象和权限、两个标志、这个进程里有几个句柄指着同一个对象。
#[derive(Debug, Clone)]
pub struct Described<T> {
    pub opened: Opened<T>,
    pub flags: HandleFlags,
    pub handles: u32,
    /// 名字和句柄一起读，免得放锁后同一个号码已被重用。
    pub name: Option<Arc<NameHold>>,
}

struct Entry<T> {
    opened: Opened<T>,
    flags: HandleFlags,
    /// 有名字的对象才有。只拿着、复制句柄时跟着走，不读
    name: Option<Arc<NameHold>>,
}

impl<T: Clone> Entry<T> {
    fn lent(&self) -> Lent<T> {
        Lent { opened: self.opened.clone(), flags: self.flags, name: self.name.clone() }
    }
}

struct Slots<T> {
    entries: Vec<Option<Entry<T>>>,
    free: Vec<usize>,
}

pub struct Handles<T> {
    slots: Mutex<Slots<T>>,
}

impl<T> Default for Handles<T> {
    fn default() -> Self {
        Handles { slots: Mutex::new(Slots { entries: Vec::new(), free: Vec::new() }) }
    }
}

/// 句柄值总是 4 的倍数，低两位不看，程序可以拿来做记号（NtClose/low_bits）。0 不是句柄（NtClose/null）。
fn index(handle: Handle) -> Option<usize> {
    usize::try_from(handle >> 2).ok()?.checked_sub(1)
}

impl<T: Clone> Handles<T> {
    // 持锁时只挪动表里的数据，不调用对象的代码，所以上一个持锁的线程即使崩了，表也是完整的
    fn lock(&self) -> MutexGuard<'_, Slots<T>> {
        self.slots.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// conptystd.c 的 quiet/inherit：号码照给、对象没来。启动时分配的其他对象不能占上这个号。
    pub fn leave_empty(&self, handle: Handle) {
        let Some(i) = index(handle).filter(|&i| i < 1 << 16) else { return };
        let mut slots = self.lock();
        while slots.entries.len() <= i {
            let n = slots.entries.len();
            slots.entries.push(None);
            slots.free.push(n);
        }
        slots.free.retain(|&n| n != i);
        slots.free.sort_unstable_by(|a, b| b.cmp(a));
    }

    pub fn insert(&self, object: T, access: u32) -> Handle {
        self.insert_named(object, access, None)
    }

    /// 同上，有名字的对象带上它的 [`NameHold`]。
    pub fn insert_named(&self, object: T, access: u32, name: Option<Arc<NameHold>>) -> Handle {
        self.insert_with(object, access, HandleFlags::default(), name)
    }

    /// 同上，一开始就带着标志（OBJECT_ATTRIBUTES 里给了 OBJ_INHERIT 的，NtQueryObject/flags_created_inheritable）。
    pub fn insert_with(&self, object: T, access: u32, flags: HandleFlags, name: Option<Arc<NameHold>>) -> Handle {
        let mut slots = self.lock();
        Self::put(&mut slots, Entry { opened: Opened { object, access }, flags, name })
    }

    fn put(slots: &mut Slots<T>, entry: Entry<T>) -> Handle {
        let entry = Some(entry);
        let index = match slots.free.pop() {
            Some(index) => {
                slots.entries[index] = entry;
                index
            }
            None => {
                slots.entries.push(entry);
                slots.entries.len() - 1
            }
        };
        (index as Handle + 1) << 2
    }

    /// `NtDuplicateObject` 在这个进程里（ADR 0171）：再开一个句柄指着同一个对象，名字跟着走，最后一个句柄关了名字才没。
    /// `access` 从对象和源句柄的权限算出新句柄的权限，不给的不建。`flags` 从源句柄的标志算出新句柄的：
    /// 照搬时关不掉的新句柄也关不掉（NtDuplicateObject/protected_same_attributes），不然关得掉（/protected_plain）。
    /// `close_source` 时先关源句柄，新句柄就落在它空出来的号码上（/close_source 的新句柄和源句柄一样），权限不给的也关
    /// （chromium/secname.c 的 `dup access`）；源句柄关不掉时不关，复制照样成功（/protected_close_source）。
    pub fn duplicate(
        &self,
        handle: Handle,
        access: impl FnOnce(&T, u32) -> Result<u32, Status>,
        flags: impl FnOnce(HandleFlags) -> HandleFlags,
        close_source: bool,
    ) -> Result<Handle, Status> {
        let mut slots = self.lock();
        let i = index(handle).ok_or(Status::INVALID_HANDLE)?;
        let source = slots.entries.get(i).and_then(Option::as_ref).ok_or(Status::INVALID_HANDLE)?;
        let object = source.opened.object.clone();
        let access = access(&object, source.opened.access);
        let (flags, name) = (flags(source.flags), source.name.clone());
        let closed = if close_source && !source.flags.protect {
            slots.free.push(i);
            slots.entries[i].take()
        } else {
            None
        };
        let new = access.map(|access| {
            Self::put(
                &mut slots,
                Entry { opened: Opened { object: object.clone(), access }, flags, name: name.clone() },
            )
        });
        drop(slots);
        // 和 close 一样，放开锁以后才丢掉对象（没建成的，手里这份也是）
        drop((closed, object, name));
        new
    }

    /// 子进程从父进程继承来的句柄，放在父进程那边同一个号码上（文档「Handle Inheritance」：
    /// 「same value and access privileges」）。要在子进程开别的句柄以前放；号码已经有人用、不是句柄的号码，答 INVALID_HANDLE。
    /// 前面空出来的号码之后新开的句柄从小到大补上。
    /// 有名字的对象，子进程的句柄也占着名字：父进程的都关了，按名字照样找得到（tools/nt-answers/names.c 的 `inherited_*`）。
    pub fn insert_at(&self, handle: Handle, lent: Lent<T>) -> Result<(), Status> {
        // 子进程照父进程的表放，表本身不会大到这样；挡住乱给的大号码，不一下子要一大块内存
        const MOST: usize = 1 << 20;
        let i = index(handle).filter(|_| handle & 3 == 0).ok_or(Status::INVALID_HANDLE)?;
        if i >= MOST {
            return Err(Status::INSUFFICIENT_RESOURCES);
        }
        let mut slots = self.lock();
        if slots.entries.get(i).is_some_and(Option::is_some) {
            return Err(Status::INVALID_HANDLE);
        }
        while slots.entries.len() <= i {
            let n = slots.entries.len();
            slots.entries.push(None);
            slots.free.push(n);
        }
        slots.free.retain(|&free| free != i);
        // 新开的句柄从 free 的末尾拿：倒着排，先拿小的
        slots.free.sort_unstable_by(|a, b| b.cmp(a));
        let Lent { opened, flags, name } = lent;
        slots.entries[i] = Some(Entry { opened, flags, name });
        Ok(())
    }

    /// 标了继承的句柄（文档「Handle Inheritance」：只有这些交给子进程），带着号码、权限和标志，按号码从小到大。
    pub fn inheritable(&self) -> Vec<(Handle, Lent<T>)> {
        self.snapshot(true)
    }

    /// HT/snapshot_head：数量和每一项来自同一刻。锁内只复制表项，放锁以后再认对象和数重号。
    pub(crate) fn snapshot(&self, inherited_only: bool) -> Vec<(Handle, Lent<T>)> {
        let slots = self.lock();
        let kept = slots.entries.iter().enumerate().filter_map(|(i, entry)| {
            let entry = entry.as_ref().filter(|e| !inherited_only || e.flags.inherit)?;
            Some(((i as Handle + 1) << 2, entry.lent()))
        });
        kept.collect()
    }

    /// 查一个真句柄，连同它的标志、它占着的名字：要交给别的进程的，那边接好了再丢（[`Lent`]）
    pub fn lend(&self, handle: Handle) -> Result<Lent<T>, Status> {
        let slots = self.lock();
        let entry = index(handle).and_then(|i| slots.entries.get(i)?.as_ref());
        entry.map(Entry::lent).ok_or(Status::INVALID_HANDLE)
    }

    /// 现在开着的句柄，从小到大（`NtQueryInformationProcess` 第 58 类，HT/table_shape）。
    pub fn open(&self) -> Vec<Handle> {
        let slots = self.lock();
        slots
            .entries
            .iter()
            .enumerate()
            .filter(|(_, entry)| entry.is_some())
            .map(|(i, _)| (i as Handle + 1) << 2)
            .collect()
    }

    /// 查一个真句柄。伪句柄（-1 到 -6）指什么，由用到它的调用自己决定，这里一律算无效。
    pub fn get(&self, handle: Handle) -> Result<Opened<T>, Status> {
        let slots = self.lock();
        let entry = index(handle).and_then(|i| slots.entries.get(i)?.as_ref());
        entry.map(|e| e.opened.clone()).ok_or(Status::INVALID_HANDLE)
    }

    /// 指着 `matches` 说是的对象的句柄，从此指着 `new`；号码、权限、标志都照旧。旧的对象放了锁再丢（关它会叫宿主的代码）
    pub fn replace(&self, matches: impl Fn(&T) -> bool, new: &T) {
        let mut old = Vec::new();
        for entry in self.lock().entries.iter_mut().flatten().filter(|e| matches(&e.opened.object)) {
            old.push(std::mem::replace(&mut entry.opened.object, new.clone()));
        }
    }

    /// 这个进程里有几个句柄指着 `matches` 说是的对象。
    pub fn count(&self, matches: impl Fn(&T) -> bool) -> u32 {
        self.lock().entries.iter().flatten().filter(|e| matches(&e.opened.object)).count() as u32
    }

    /// 查一个真句柄，连同它的标志、这个进程里指着同一个对象的句柄有几个（`same` 说两个对象是不是同一个）。
    /// 文档「NtQueryObject」的 PUBLIC_OBJECT_BASIC_INFORMATION 要 HandleCount（NtQueryObject/basic_second_handle）。
    pub fn describe(&self, handle: Handle, same: impl Fn(&T, &T) -> bool) -> Result<Described<T>, Status> {
        let slots = self.lock();
        let entry = index(handle).and_then(|i| slots.entries.get(i)?.as_ref()).ok_or(Status::INVALID_HANDLE)?;
        let count = slots.entries.iter().flatten().filter(|e| same(&e.opened.object, &entry.opened.object)).count();
        Ok(Described {
            opened: entry.opened.clone(),
            flags: entry.flags,
            handles: count as u32,
            name: entry.name.clone(),
        })
    }

    /// 改一个真句柄的两个标志（`NtSetInformationObject` 的第 4 类）。
    pub fn set_flags(&self, handle: Handle, flags: HandleFlags) -> Result<(), Status> {
        let mut slots = self.lock();
        let entry = index(handle).and_then(|i| slots.entries.get_mut(i)?.as_mut());
        entry.ok_or(Status::INVALID_HANDLE)?.flags = flags;
        Ok(())
    }

    /// 文档「SetHandleInformation」的 HANDLE_FLAG_PROTECT_FROM_CLOSE：保护以后关不掉。继承那个标志不动。
    pub fn protect_from_close(&self, handle: Handle, protected: bool) -> Result<(), Status> {
        let mut slots = self.lock();
        let entry = index(handle).and_then(|i| slots.entries.get_mut(i)?.as_mut());
        entry.ok_or(Status::INVALID_HANDLE)?.flags.protect = protected;
        Ok(())
    }

    /// `NtClose`。文档「NtClose function (winternl.h)」。
    ///
    /// -1、-2 是当前进程和线程，-4、-5、-6 是当前令牌（文档「GetCurrentProcessToken」等），关它们什么都不做、算成功；
    /// -3 没有文档，真 Windows 也算成功（NtClose/minus_3）。
    pub fn close(&self, handle: Handle) -> Status {
        if (-6..=-1).contains(&handle) {
            return Status::SUCCESS;
        }
        let closed = {
            let mut slots = self.lock();
            let Some(i) = index(handle) else { return Status::INVALID_HANDLE };
            let Some(slot) = slots.entries.get_mut(i) else { return Status::INVALID_HANDLE };
            match slot {
                None => return Status::INVALID_HANDLE,
                Some(entry) if entry.flags.protect => return Status::HANDLE_NOT_CLOSABLE,
                Some(_) => {}
            }
            let closed = slot.take();
            slots.free.push(i);
            closed
        };
        // 放开锁以后才丢掉对象：关文件可能要等磁盘，不能让别的线程跟着等
        drop(closed);
        Status::SUCCESS
    }
}
