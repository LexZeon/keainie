// SPDX-License-Identifier: LGPL-2.1-or-later
//! D3DKMT 里共用的那几样（文档「D3DKMTCreateAllocation2」「D3DKMTOpenResource2」「D3DKMTShareObjects」「D3DKMTCreateKeyedMutex2」……）：
//! Direct3D 11 的共享贴图建、拿句柄、在别的设备和进程里打开、键控互斥都走这里。规矩在 [`base_nt::dxgk`]，这里读写程序的结构。
//! 结构的摆法照文档（64 位的；32 位程序的由 wow64win 换好），参数怎么算不对照 Wine 的 `dlls/win32u/d3dkmt.c`，
//! 键控互斥照真 Windows 2025（`tools/nt-answers/kmtkey.c`）。
//!
//! 内存不在这里建：画图那一层（DXMT）建好贴图，用 [`Calls::kmt_escape`] 告诉这边留着哪一块（文档「D3DKMTEscape」：
//! 用户态驱动和内核态驱动之间说自己的话的地方，两头都是我们的）。

use super::*;
use crate::shared::named::OWNER_CHECK;
use crate::surfaces;
use base_nt::dxgk::{Bundle, Local, Part, Took};
use base_nt::shared::SharedKind;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// 这个进程的本地句柄；号码和适配器、设备的一起发（[`base_nt::display::Adapters::number`]），不会重
pub(super) type Locals = std::sync::Mutex<HashMap<u32, Local>>;

/// 附带的数据最多这么长：放在共用表的一项里
const MOST_DATA: u32 = 4096;

/// [`Calls::kmt_escape`] 的一条：记号、做什么、哪个本地句柄、哪种内存、值、等多少毫秒
const ESCAPE_MARK: u32 = 0x4D54_4B4B;
const ESCAPE_SIZE: usize = 32;
const KIND_SURFACE: u32 = 1;
const KIND_OBJECT: u32 = 2;

fn long(b: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(b[at..at + 8].try_into().unwrap())
}
fn half(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(b[at..at + 4].try_into().unwrap())
}

const BAD: Status = Status::INVALID_PARAMETER;

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    fn kmt<const N: usize>(&self, a: &Arguments) -> Result<[u8; N], Status> {
        let mut b = [0u8; N];
        (a.get(0) != 0 && self.memory.read(a.get(0), &mut b)).then_some(b).ok_or(BAD)
    }
    fn kmt_put(&self, at: u64, bytes: &[u8]) -> Result<(), Status> {
        self.memory.write(at, bytes).then_some(()).ok_or(Status::ACCESS_VIOLATION)
    }
    fn kmt_data(&self, at: u64, length: u32) -> Result<Vec<u8>, Status> {
        if length > MOST_DATA {
            return Err(BAD);
        }
        let mut data = vec![0; length as usize];
        (length == 0 || at != 0 && self.memory.read(at, &mut data)).then_some(data).ok_or(BAD)
    }
    fn kmt_local(&self, local: Local) -> u32 {
        let handle = self.kmt_adapters.lock().unwrap().number();
        self.kmt_locals.lock().unwrap().insert(handle, local);
        handle
    }
    fn kmt_part(&self, handle: u32) -> Result<Arc<Part>, Status> {
        self.kmt_locals.lock().unwrap().get(&handle).and_then(Local::part).cloned().ok_or(BAD)
    }
    fn kmt_mutex(&self, handle: u32) -> Result<Arc<Part>, Status> {
        self.kmt_part(handle).ok().filter(|part| part.kind == SharedKind::KmtMutex).ok_or(BAD)
    }
    fn kmt_device(&self, handle: u32) -> Result<(), Status> {
        self.kmt_adapters.lock().unwrap().has_device(handle).then_some(()).ok_or(BAD)
    }
    /// NT 句柄里的那一样。不是这种句柄 C0000024，没有这个句柄 C0000008（kmtkey/from an event、from null）；
    /// 没要读的权限的打不开（shopen/open write only）
    fn kmt_handed(&self, handle: u64, sync: bool) -> Result<Arc<Part>, Status> {
        /// 要了 GENERIC_READ 就有（[`base_nt::security::Class`]）
        const READ: u32 = 0x2_0000;
        match self.handles.get(handle as Handle)? {
            Opened { object: Object::Dxgk(bundle), .. } if bundle.is_sync() != sync => Err(BAD),
            Opened { object: Object::Dxgk(_), access } if access & READ == 0 => Err(Status::ACCESS_DENIED),
            Opened { object: Object::Dxgk(bundle), .. } => Ok(bundle.part().clone()),
            _ => Err(Status::OBJECT_TYPE_MISMATCH),
        }
    }
    fn kmt_make(&self, kind: SharedKind, data: &[u8]) -> Result<Arc<Part>, Status> {
        let shelf = crate::shared::named().ok_or(Status::INSUFFICIENT_RESOURCES)?;
        Part::make(shelf, kind, data).ok_or(Status::INSUFFICIENT_RESOURCES)
    }
    fn kmt_global(&self, handle: u32, kind: SharedKind) -> Result<Arc<Part>, Status> {
        Part::from_global(crate::shared::named().ok_or(BAD)?, handle, kind)
    }

    /// `NtGdiDdDDICreateAllocation(2)(D3DKMT_CREATEALLOCATION *)`：只做标准的「内存已经有了」那一种，Direct3D 就用它。
    /// 设备 0、资源 4、全局句柄 8、附带数据 16、它多长 24、标准分配 32、驱动数据多长 40、几份 44、每份的说明 48、标志 56
    pub(super) fn kmt_create_allocation(&self, a: &Arguments) -> Status {
        // 文档「D3DKMT_CREATEALLOCATIONFLAGS」：一位一位往下数
        const RESOURCE: u32 = 1;
        const SHARED: u32 = 2;
        const EXISTING: u32 = 1 << 5;
        const NT: u32 = 1 << 6;
        const STANDARD: u32 = 1 << 16;
        let create = || {
            let b = self.kmt::<72>(a)?;
            self.kmt_device(half(&b, 0))?;
            let (resource, flags, standard, info) = (half(&b, 4), half(&b, 56), long(&b, 32), long(&b, 48));
            let mut kind = [0; 24];
            let mut first = [0; 16];
            if flags & (STANDARD | EXISTING) != STANDARD | EXISTING
                || half(&b, 40) != 0
                || half(&b, 44) != 1
                || standard == 0
                || !self.memory.read(standard, &mut kind)
                || half(&kind, 0) != 1
                || long(&kind, 8) & 0xfff != 0
                || info == 0
                || !self.memory.read(info, &mut first)
                || long(&first, 8) == 0
            {
                return Err(BAD);
            }
            // 往已有的资源里再加一份没做
            if resource != 0 {
                return Err(if self.kmt_part(resource).is_ok() { BAD } else { Status::INVALID_HANDLE });
            }
            if flags & RESOURCE == 0 {
                if flags & SHARED != 0 {
                    return Err(BAD);
                }
                self.kmt_put(a.get(0) + 8, &0u32.to_le_bytes())?;
                return self.kmt_put(info, &self.kmt_local(Local::Allocation).to_le_bytes());
            }
            let nt = flags & NT != 0;
            let part = match flags & SHARED {
                0 => None,
                _ => Some(self.kmt_make(SharedKind::KmtResource, &self.kmt_data(long(&b, 16), half(&b, 24))?)?),
            };
            let global = part.as_ref().filter(|_| !nt).map_or(0, |part| part.global());
            let allocation = self.kmt_local(Local::Allocation);
            let resource = self.kmt_local(Local::Resource { part, nt, allocation });
            self.kmt_put(info, &allocation.to_le_bytes())?;
            self.kmt_put(a.get(0) + 4, &[resource.to_le_bytes(), global.to_le_bytes()].concat())
        };
        create().err().unwrap_or(Status::SUCCESS)
    }

    /// `NtGdiDdDDIDestroyAllocation(2)`：设备 0、资源 4、一串分配 8、几个 16。给了资源就连它那一份一起放
    pub(super) fn kmt_destroy_allocation(&self, a: &Arguments) -> Status {
        let destroy = || {
            let b = self.kmt::<24>(a)?;
            self.kmt_device(half(&b, 0))?;
            let (resource, list, count) = (half(&b, 4), long(&b, 8), half(&b, 16));
            if count > MOST_DATA || count != 0 && list == 0 {
                return Err(BAD);
            }
            let mut gone = Vec::new();
            for i in 0..u64::from(count) {
                gone.push(self.kmt_word(list + i * 4)?);
            }
            // 丢掉的放开锁以后才丢：最后一份会去锁共用的表
            let mut dropped = Vec::new();
            let mut locals = self.kmt_locals.lock().unwrap();
            if resource != 0 {
                let Some(Local::Resource { allocation, .. }) = locals.get(&resource) else { return Err(BAD) };
                let allocation = *allocation;
                dropped.extend([locals.remove(&resource), locals.remove(&allocation)]);
            }
            for handle in gone {
                if !matches!(locals.get(&handle), Some(Local::Allocation)) {
                    return Err(BAD);
                }
                dropped.push(locals.remove(&handle));
            }
            drop(locals);
            Ok(())
        };
        destroy().err().unwrap_or(Status::SUCCESS)
    }
    fn kmt_word(&self, at: u64) -> Result<u32, Status> {
        let mut b = [0; 4];
        self.memory.read(at, &mut b).then_some(u32::from_le_bytes(b)).ok_or(Status::ACCESS_VIOLATION)
    }

    /// 附带的数据交给程序：资源的长度要正好一样（Wine 的 `server/d3dkmt.c`：only resource objects require exact runtime buffer size match）
    fn kmt_hand_data(&self, part: &Part, at: u64, length: u32) -> Result<(), Status> {
        if length != 0 && length as usize != part.data().len() {
            return Err(BAD);
        }
        if length == 0 {
            return Ok(());
        }
        self.kmt_put(at, part.data())
    }

    /// `NtGdiDdDDIOpenResource(2)(D3DKMT_OPENRESOURCE *)`：设备 0、全局句柄 4、几份 8、每份的说明 16（老的 24 字节、新的 80 字节，
    /// 用到的两格一样）、附带数据 24、它多长 32、资源的驱动数据多长 48、驱动数据一共多长 64、资源写在 68
    pub(super) fn kmt_open_resource(&self, a: &Arguments) -> Status {
        let open = || {
            let b = self.kmt::<72>(a)?;
            self.kmt_device(half(&b, 0))?;
            let info = long(&b, 16);
            if half(&b, 48) != 0 || half(&b, 8) == 0 || info == 0 {
                return Err(BAD);
            }
            let part = self.kmt_global(half(&b, 4), SharedKind::KmtResource)?;
            self.kmt_hand_data(&part, long(&b, 24), half(&b, 32))?;
            let length = part.data().len() as u32;
            let allocation = self.kmt_local(Local::Allocation);
            let resource = self.kmt_local(Local::Resource { part: Some(part), nt: false, allocation });
            self.kmt_put(info, &allocation.to_le_bytes())?;
            self.kmt_put(info + 16, &0u32.to_le_bytes())?;
            self.kmt_put(a.get(0) + 32, &length.to_le_bytes())?;
            self.kmt_put(a.get(0) + 48, &0u32.to_le_bytes())?;
            self.kmt_put(a.get(0) + 64, &[0u32.to_le_bytes(), resource.to_le_bytes()].concat())
        };
        open().err().unwrap_or(Status::SUCCESS)
    }

    /// `NtGdiDdDDIOpenResourceFromNtHandle`：NT 句柄 8、几份 16、每份的说明 24、附带数据多长 32、放在哪 40、资源的驱动数据多长 48、
    /// 驱动数据一共多长 64、放在哪 72、写在 80 的资源、84 的互斥、100 的同步对象（一起包进来的才有，还没做，都是 0）
    pub(super) fn kmt_open_from_nt(&self, a: &Arguments) -> Status {
        let open = || {
            let b = self.kmt::<104>(a)?;
            let info = long(&b, 24);
            if long(&b, 40) == 0 || long(&b, 72) == 0 || info == 0 || half(&b, 16) == 0 {
                return Err(BAD);
            }
            let part = self.kmt_handed(long(&b, 8), false)?;
            self.kmt_hand_data(&part, long(&b, 40), half(&b, 32))?;
            let length = part.data().len() as u32;
            let allocation = self.kmt_local(Local::Allocation);
            let resource = self.kmt_local(Local::Resource { part: Some(part), nt: true, allocation });
            self.kmt_put(info, &allocation.to_le_bytes())?;
            self.kmt_put(info + 16, &0u32.to_le_bytes())?;
            self.kmt_put(a.get(0) + 32, &length.to_le_bytes())?;
            self.kmt_put(a.get(0) + 48, &0u32.to_le_bytes())?;
            self.kmt_put(a.get(0) + 64, &0u32.to_le_bytes())?;
            self.kmt_put(a.get(0) + 80, &[resource.to_le_bytes(), [0; 4]].concat())?;
            self.kmt_put(a.get(0) + 100, &0u32.to_le_bytes())
        };
        open().err().unwrap_or(Status::SUCCESS)
    }

    /// `NtGdiDdDDIQueryResourceInfo`：设备 0、全局句柄 4，写附带数据多长 16、驱动数据两个长度 20、24、几份 28
    pub(super) fn kmt_query_resource(&self, a: &Arguments) -> Status {
        let query = || {
            let b = self.kmt::<32>(a)?;
            self.kmt_device(half(&b, 0))?;
            let part = self.kmt_global(half(&b, 4), SharedKind::KmtResource)?;
            self.kmt_sizes(a.get(0) + 16, &part)
        };
        query().err().unwrap_or(Status::SUCCESS)
    }
    /// `NtGdiDdDDIQueryResourceInfoFromNtHandle`：NT 句柄 8，写的从 24 起，和上面一样
    pub(super) fn kmt_query_from_nt(&self, a: &Arguments) -> Status {
        let query = || {
            let b = self.kmt::<40>(a)?;
            self.kmt_sizes(a.get(0) + 24, &*self.kmt_handed(long(&b, 8), false)?)
        };
        query().err().unwrap_or(Status::SUCCESS)
    }
    fn kmt_sizes(&self, at: u64, part: &Part) -> Result<(), Status> {
        let sizes = [part.data().len() as u32, 0, 0, 1];
        self.kmt_put(at, &sizes.map(u32::to_le_bytes).concat())
    }

    /// `NtGdiDdDDIShareObjects(几个, 本地句柄, OBJECT_ATTRIBUTES *, 权限, 句柄放在哪)`：只做一个资源、一个同步对象单独包的。
    /// 别的（互斥单独包、一个也没有、没说要这样共用的）C000000D，句柄不写（kmtkey/share_*）。资源加互斥加同步对象一起包的还没做
    pub(super) fn kmt_share(&self, a: &Arguments) -> Status {
        let share = || {
            if a.get(0) as u32 != 1 || a.get(1) == 0 {
                return Err(BAD);
            }
            let handle = self.kmt_word(a.get(1))?;
            let part = self.kmt_locals.lock().unwrap().get(&handle).and_then(Local::to_hand).cloned().ok_or(BAD)?;
            let given = match a.get(2) {
                0 => None,
                at => Some(Name::read(&self.memory, at)?),
            };
            let flags =
                given.as_ref().map_or_else(HandleFlags::default, |name| HandleFlags::from_attributes(name.flags));
            // 名字不分大小写（shopen/make in capitals）
            let name = given
                .filter(Self::has_name)
                .map(|name| Name { flags: name.flags | base_nt::names::OBJ_CASE_INSENSITIVE, ..name });
            if !self.memory.can_write(a.get(4), 8) {
                return Err(Status::ACCESS_VIOLATION);
            }
            let security = security::Given::of_attributes(&self.memory, a.get(2))?;
            let bundle = Object::Dxgk(Arc::new(Bundle::new(part))).secure(security);
            let (handle, status) = self.insert_new(name, bundle, a.get(3) as u32, flags)?;
            self.memory.write(a.get(4), &handle.to_ne_bytes());
            Ok(status)
        };
        share().unwrap_or_else(|status| status)
    }

    /// `NtGdiDdDDIOpenNtHandleFromName`：权限 0、OBJECT_ATTRIBUTES 8、句柄写在 16
    pub(super) fn kmt_open_name(&self, a: &Arguments) -> Status {
        self.kmt_open_named(a, 0, Kind::DxgkResource)
    }
    /// `NtGdiDdDDIOpenSyncObjectNtHandleFromName`：和上面一样
    pub(super) fn kmt_open_sync_name(&self, a: &Arguments) -> Status {
        self.kmt_open_named(a, 0, Kind::DxgkSync)
    }
    fn kmt_open_named(&self, a: &Arguments, access: usize, kind: Kind) -> Status {
        let open = || {
            let b = self.kmt::<24>(a)?;
            self.kmt_put(a.get(0) + 16, &0u64.to_le_bytes())?;
            let name = Name::read(&self.memory, long(&b, 8))?;
            let name = Name { flags: name.flags | base_nt::names::OBJ_CASE_INSENSITIVE, ..name };
            let handle = self.names.open(&self.handles, &name, kind, half(&b, access))?;
            self.kmt_put(a.get(0) + 16, &handle.to_ne_bytes())
        };
        open().err().unwrap_or(Status::SUCCESS)
    }

    /// `NtGdiDdDDICreateKeyedMutex2`：一开始的值 0、全局句柄写在 8、本地的 12、附带数据 16、它多长 24、标志 28（第 0 位 NtSecuritySharing）
    pub(super) fn kmt_create_mutex(&self, a: &Arguments) -> Status {
        let create = || {
            let b = self.kmt::<32>(a)?;
            self.kmt_new_mutex(
                a.get(0),
                long(&b, 0),
                &self.kmt_data(long(&b, 16), half(&b, 24))?,
                half(&b, 28) & 1 != 0,
            )
        };
        create().err().unwrap_or(Status::SUCCESS)
    }
    /// 老的 `NtGdiDdDDICreateKeyedMutex`：只有前三格
    pub(super) fn kmt_create_mutex_old(&self, a: &Arguments) -> Status {
        let create = || self.kmt_new_mutex(a.get(0), long(&self.kmt::<16>(a)?, 0), &[], false);
        create().err().unwrap_or(Status::SUCCESS)
    }
    fn kmt_new_mutex(&self, at: u64, start: u64, data: &[u8], nt: bool) -> Result<(), Status> {
        let part = self.kmt_make(SharedKind::KmtMutex, data)?;
        part.start_with(start);
        let global = if nt { 0 } else { part.global() };
        let local = self.kmt_local(Local::Mutex { part, nt });
        self.kmt_put(at + 8, &[global.to_le_bytes(), local.to_le_bytes()].concat())
    }
    /// `NtGdiDdDDIOpenKeyedMutex2`：全局句柄 0、本地的写在 4、附带数据 8、它多长 16。长度要正好一样，是 0 也不行；
    /// 数据不写回来（kmtkey/open*）
    pub(super) fn kmt_open_mutex(&self, a: &Arguments) -> Status {
        let open = || {
            let b = self.kmt::<24>(a)?;
            let part = self.kmt_global(half(&b, 0), SharedKind::KmtMutex)?;
            let length = half(&b, 16) as usize;
            if length == 0 || !part.data().is_empty() && length != part.data().len() {
                return Err(BAD);
            }
            self.kmt_put(a.get(0) + 4, &self.kmt_local(Local::Mutex { part, nt: false }).to_le_bytes())
        };
        open().err().unwrap_or(Status::SUCCESS)
    }
    /// 老的 `NtGdiDdDDIOpenKeyedMutex`：只有两个句柄
    pub(super) fn kmt_open_mutex_old(&self, a: &Arguments) -> Status {
        let open = || {
            let part = self.kmt_global(half(&self.kmt::<8>(a)?, 0), SharedKind::KmtMutex)?;
            self.kmt_put(a.get(0) + 4, &self.kmt_local(Local::Mutex { part, nt: false }).to_le_bytes())
        };
        open().err().unwrap_or(Status::SUCCESS)
    }
    /// `NtGdiDdDDIOpenKeyedMutexFromNtHandle`：互斥还不能和资源一起包进去，句柄不对的照答，别的 C000000D
    pub(super) fn kmt_open_mutex_from_nt(&self, a: &Arguments) -> Status {
        let open = || self.kmt_handed(long(&self.kmt::<32>(a)?, 0), false);
        open().err().unwrap_or(BAD)
    }
    /// `NtGdiDdDDIDestroyKeyedMutex`：本地句柄。还拿着的就是放弃（kmtkey/drop the owner's）
    pub(super) fn kmt_destroy_mutex(&self, a: &Arguments) -> Status {
        let destroy = || {
            let handle = half(&self.kmt::<4>(a)?, 0);
            let part = self.kmt_mutex(handle)?;
            part.leave(handle);
            // 放开锁以后才丢
            let gone = self.kmt_locals.lock().unwrap().remove(&handle);
            drop(gone);
            Ok(())
        };
        destroy().err().unwrap_or(Status::SUCCESS)
    }

    /// `NtGdiDdDDIAcquireKeyedMutex(2)`：本地句柄 0、钥匙 8、超时放在哪 16（空的一直等，负的是从现在起，正的是到哪个时刻）、
    /// 围栏值写在 24。等不到、被放弃了的写 0，句柄不对、自己正拿着的不写（kmtkey）
    pub(super) fn kmt_acquire(&self, a: &Arguments) -> Status {
        let acquire = || {
            let b = self.kmt::<32>(a)?;
            let (handle, key) = (half(&b, 0), long(&b, 8));
            let part = self.kmt_mutex(handle)?;
            let left = match long(&b, 16) {
                0 => None,
                at => Some(self.memory.read_i64(at).ok_or(Status::ACCESS_VIOLATION)?),
            };
            let until = left.map(|value| Instant::now() + wait::left(value, now).unwrap_or_default());
            let took = self.kmt_wait(&part, until, || match part.take(handle, key) {
                Took::NotYet => None,
                took => Some(took),
            });
            let (status, fence) = match took {
                Some(Took::Got(fence)) => (Status::SUCCESS, fence),
                Some(Took::Abandoned) => (Status::ABANDONED, 0),
                Some(_) => return Err(BAD),
                None => (Status::TIMEOUT, 0),
            };
            self.kmt_put(a.get(0) + 24, &fence.to_le_bytes())?;
            Ok(status)
        };
        acquire().unwrap_or_else(|status| status)
    }
    /// 睡到 `check` 有答案，或者过了 `until`（None 是一直等）
    fn kmt_wait<T>(&self, part: &Part, until: Option<Instant>, mut check: impl FnMut() -> Option<T>) -> Option<T> {
        // 已经有的不碰等待的账：不挤的时候拿一次只是几次原子读写
        if let Some(found) = check() {
            return Some(found);
        }
        let _hearing = part.hear();
        let mut waiting = wait::Waiting::default();
        loop {
            let seen = wait::generation();
            if let Some(found) = check() {
                return Some(found);
            }
            if until.is_some_and(|until| Instant::now() >= until) {
                return None;
            }
            // 拿着它的进程被 kill -9 时没人叫，自己隔一阵看一眼它还在不在
            let look = Instant::now() + OWNER_CHECK;
            let until = until.map_or(look, |until| until.min(look));
            let _ = waiting.sleep(seen, Some(until), &[part.key()], wait::Mode::Observe);
        }
    }
    /// `NtGdiDdDDIReleaseKeyedMutex(2)`：本地句柄 0、新的钥匙 8、围栏值 16
    pub(super) fn kmt_release(&self, a: &Arguments) -> Status {
        let release = || {
            let b = self.kmt::<24>(a)?;
            Ok(self.kmt_mutex(half(&b, 0))?.give(half(&b, 0), long(&b, 8), long(&b, 16)))
        };
        release().unwrap_or_else(|status| status)
    }

    /// 进程要退了：放给别的进程的画面等显卡做完再走。真 Windows 上交出去的活不因为进程退了就不做
    /// （shproc/old handle with a key 的子进程放了就退）
    pub(super) fn kmt_leave(&self) {
        let mutexes: Vec<_> = {
            let locals = self.kmt_locals.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            locals
                .values()
                .filter_map(Local::part)
                .filter(|part| part.kind == SharedKind::KmtMutex && part.elsewhere())
                .cloned()
                .collect()
        };
        let until = Instant::now() + Duration::from_secs(1);
        while !mutexes.iter().all(|mutex| surfaces::finished(mutex)) && Instant::now() < until {
            std::thread::sleep(Duration::from_micros(200));
        }
    }

    /// `NtGdiDdDDICreateSynchronizationObject2`：设备 0、说明从 8 起（种类 8、标志 12、全局句柄 80）、本地句柄写在 88。
    /// 只有名分：信号在画图那一层的显卡事件上（[`Calls::kmt_escape`]），从这里发信号、等它还没做
    pub(super) fn kmt_create_sync(&self, a: &Arguments) -> Status {
        let create = || {
            let b = self.kmt::<96>(a)?;
            self.kmt_device(half(&b, 0))?;
            // 文档「D3DDDI_SYNCHRONIZATIONOBJECT_FLAGS」：第 0 位共用，第 1 位用 NT 句柄
            let (kind, flags) = (half(&b, 8), half(&b, 12));
            let (shared, nt) = (flags & 1 != 0, flags & 2 != 0);
            if !(1..=5).contains(&kind) || nt && !shared {
                return Err(BAD);
            }
            let part = if shared { Some(self.kmt_make(SharedKind::KmtSync, &[])?) } else { None };
            if let Some(part) = &part {
                let global = if nt { 0 } else { part.global() };
                self.kmt_put(a.get(0) + 80, &global.to_le_bytes())?;
            }
            self.kmt_put(a.get(0) + 88, &self.kmt_local(Local::Sync { part, nt }).to_le_bytes())
        };
        create().err().unwrap_or(Status::SUCCESS)
    }
    /// `NtGdiDdDDIOpenSyncObjectFromNtHandle2`：NT 句柄 0、设备 8、本地句柄写在 16、围栏的两个地址 24、32（没有，写 0）
    pub(super) fn kmt_open_sync(&self, a: &Arguments) -> Status {
        let open = || {
            let b = self.kmt::<40>(a)?;
            self.kmt_device(half(&b, 8))?;
            let part = self.kmt_handed(long(&b, 0), true)?;
            self.kmt_put(a.get(0) + 24, &[0; 16])?;
            self.kmt_put(a.get(0) + 16, &self.kmt_local(Local::Sync { part: Some(part), nt: true }).to_le_bytes())
        };
        open().err().unwrap_or(Status::SUCCESS)
    }
    /// `NtGdiDdDDIDestroySynchronizationObject`：本地句柄
    pub(super) fn kmt_destroy_sync(&self, a: &Arguments) -> Status {
        let destroy = || {
            let handle = half(&self.kmt::<4>(a)?, 0);
            let mut locals = self.kmt_locals.lock().unwrap();
            if !matches!(locals.get(&handle), Some(Local::Sync { .. })) {
                return Err(BAD);
            }
            let gone = locals.remove(&handle);
            drop(locals);
            drop(gone);
            Ok(())
        };
        destroy().err().unwrap_or(Status::SUCCESS)
    }

    /// `NtGdiDdDDIEscape(const D3DKMT_ESCAPE *)`：种类 8、数据在 16、多长 24。只认画图那一层（DXMT，`patches/dxmt/0019`）说的一种：
    /// 种类 0（文档的 D3DKMT_ESCAPE_DRIVERPRIVATE）、32 个字节、开头是记号。别的照旧没做。
    ///
    /// 1 留着这块 IOSurface（值是它的号）；2 留着这个 Metal 对象，这个进程里已经有了的答原来那个；3 问放着的是什么；
    /// 4 键控互斥放之前的活，显卡做完到这个围栏值；5 等它做完，这个进程自己放的不用等、种类答 1（那边让显卡自己等同一个事件）；
    /// 6 这个资源配着哪个键控互斥（值是它的本地句柄）；7 别的进程开过这个互斥没有，开过的种类答 1
    pub(super) fn kmt_escape(&self, a: &Arguments) -> Status {
        let escape = || {
            let b = self.kmt::<32>(a)?;
            let (at, mut m) = (long(&b, 16), [0; ESCAPE_SIZE]);
            if half(&b, 8) != 0 || half(&b, 24) as usize != ESCAPE_SIZE || !self.memory.read(at, &mut m) {
                return Err(Status::NOT_SUPPORTED);
            }
            if half(&m, 0) != ESCAPE_MARK {
                return Err(Status::NOT_SUPPORTED);
            }
            let (part, value) = (self.kmt_part(half(&m, 8))?, long(&m, 16));
            let say = |kind: u32, value: u64| {
                self.kmt_put(at + 12, &kind.to_le_bytes())?;
                self.kmt_put(at + 16, &value.to_le_bytes())
            };
            let tell = |memory: &surfaces::Memory| match memory {
                surfaces::Memory::Surface(id, _) => say(KIND_SURFACE, u64::from(*id)),
                surfaces::Memory::Here(object) => say(KIND_OBJECT, object.address()),
            };
            match half(&m, 4) {
                1 if part.kind == SharedKind::KmtResource => {
                    let id = u32::try_from(value).map_err(|_| BAD)?;
                    surfaces::publish(&part, id).then_some(()).ok_or(BAD)
                }
                2 if value != 0 => tell(&surfaces::keep_here(&part, value)),
                3 => tell(&*surfaces::bring(&part, None).ok_or(Status::NOT_SUPPORTED)?),
                4 if part.kind == SharedKind::KmtMutex => {
                    part.done(value);
                    Ok(())
                }
                5 if part.kind == SharedKind::KmtMutex => {
                    // 先看做完没有：这个进程放完全关掉、又开的，显卡事件是新的，等不到以前那个值（shproc/turn）。
                    // 旧的事件要等交给显卡的每一批都报过做完才放掉，所以没做完的一定还是同一个事件
                    if part.given_here().is_some() && !part.is_done(value) {
                        return say(1, value);
                    }
                    let until = Instant::now() + Duration::from_millis(long(&m, 24).min(60_000));
                    // 等不到也答不用等：答失败的话，画图那一层会让显卡去等自己进程里不会来的信号，直到显卡超时
                    let _ = self.kmt_wait(&part, Some(until), || part.is_done(value).then_some(()));
                    say(0, value)
                }
                6 if part.kind == SharedKind::KmtResource => {
                    part.with_mutex(&self.kmt_mutex(u32::try_from(value).map_err(|_| BAD)?)?);
                    Ok(())
                }
                7 if part.kind == SharedKind::KmtMutex => say(part.elsewhere().into(), value),
                _ => Err(BAD),
            }
        };
        escape().err().unwrap_or(Status::SUCCESS)
    }
}
