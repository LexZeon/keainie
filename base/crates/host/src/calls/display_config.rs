// SPDX-License-Identifier: LGPL-2.1-or-later
//! 显示设备、显示配置、D3DKMT 开显卡（ADR 0296）：规矩都在 [`base_nt::display`]，这里只读写程序的内存。
//! 参数的摆法照借来的 user32、gdi32、win32u（Wine 的 `include/ntuser.h`：`NtUserEnumDisplayDevices`、
//! `NtUserGetDisplayConfigBufferSizes`、`NtUserQueryDisplayConfig`、`NtUserDisplayConfigGetDeviceInfo`，
//! gdi32 把 `D3DKMTOpenAdapterFromLuid`、`D3DKMTCloseAdapter` 直接转给 `NtGdiDdDDI*`，
//! `D3DKMTOpenAdapterFromGdiDisplayName` 走 `NtUserCallOneParam` 第 13 号）。

use super::*;
use base_nt::display::{self, Machine};

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// 这台机器现在的样子：显卡（[`crate::gpu`]）、显示器、刷新率。显示器每次重新问（会插拔）
    fn display_machine(&self) -> Machine {
        let gpu = crate::gpu::gpu();
        Machine {
            gpu_name: gpu.name.clone(),
            luid: gpu.luid,
            monitors: crate::display::monitors().into_iter().map(|m| m.area).collect(),
            hertz: crate::display::refresh_rates(),
        }
    }

    fn read_u32_at(&self, at: u64) -> Option<u32> {
        let mut b = [0u8; 4];
        self.memory.read(at, &mut b).then(|| u32::from_le_bytes(b))
    }

    /// `NtUserEnumDisplayDevices(UNICODE_STRING *名字, 第几个, DISPLAY_DEVICEW *, 标志)`：答 NTSTATUS，user32 只看成没成，
    /// 不设错误码（`Window/dd_*` 的 error 一直是 dead）。名字的 Buffer 是 NULL 的（程序给 NULL）列显卡；空串是另一回事，答没有
    pub(super) fn enum_display_devices(&self, a: &Arguments) -> Status {
        let (name_at, index, info, flags) = (a.get(0), a.get(1) as u32, a.get(2), a.get(3) as u32);
        let mut head = [0u8; 16];
        if name_at != 0 && !self.memory.read(name_at, &mut head) {
            return Status::ACCESS_VIOLATION;
        }
        let buffer = u64::from_le_bytes(head[8..].try_into().unwrap());
        let name = if name_at == 0 || buffer == 0 {
            None
        } else {
            match self.unicode_string(name_at) {
                Ok(units) => Some(String::from_utf16_lossy(&units)),
                Err(status) => return status,
            }
        };
        let Some(cb) = self.read_u32_at(info) else { return Status::ACCESS_VIOLATION };
        let device = display::enum_device(&self.display_machine(), name.as_deref(), index, flags);
        for (at, bytes) in display::fill(cb, device.as_ref()) {
            if !self.memory.write(info + at as u64, &bytes) {
                return Status::ACCESS_VIOLATION;
            }
        }
        if device.is_some() {
            Status::SUCCESS
        } else {
            Status(display::STATUS_UNSUCCESSFUL)
        }
    }

    /// `NtUserGetDisplayConfigBufferSizes(标志, 路径数放在哪, 模式数放在哪)`：答 Win32 错误码（文档「GetDisplayConfigBufferSizes」）。
    /// 两个放的地方有一个是空的答 87；标志不对答 87、路径数写 0（`Window/dd_sizes_*`）
    pub(super) fn display_config_sizes(&self, a: &Arguments) -> Status {
        let (flags, paths_at, modes_at) = (a.get(0) as u32, a.get(1), a.get(2));
        if paths_at == 0 || modes_at == 0 {
            return Status(display::ERROR_INVALID_PARAMETER);
        }
        match display::buffer_sizes(&self.display_machine(), flags) {
            Ok((paths, modes)) => {
                if !self.memory.write(paths_at, &paths.to_le_bytes())
                    || !self.memory.write(modes_at, &modes.to_le_bytes())
                {
                    return Status(display::ERROR_INVALID_PARAMETER);
                }
                Status(display::ERROR_SUCCESS)
            }
            Err(error) => {
                self.memory.write(paths_at, &0u32.to_le_bytes());
                Status(error)
            }
        }
    }

    /// `NtUserQueryDisplayConfig(标志, 路径数在哪, 路径放在哪, 模式数在哪, 模式放在哪, 拓扑放在哪)`：答 Win32 错误码
    /// （文档「QueryDisplayConfig」）。成了把两个数改成真写了几个（`Window/dd_query_more`）。个数指针给空的真 Windows 自己崩，
    /// 底座答 87
    pub(super) fn query_display_config(&self, a: &Arguments) -> Status {
        let (flags, np_at, paths_at, nm_at, modes_at, topology_at) =
            (a.get(0) as u32, a.get(1), a.get(2), a.get(3), a.get(4), a.get(5));
        let (Some(np), Some(nm)) = (self.read_u32_at(np_at), self.read_u32_at(nm_at)) else {
            return Status(display::ERROR_INVALID_PARAMETER);
        };
        let machine = self.display_machine();
        if let Err(error) =
            display::query_check(&machine, flags, np, paths_at == 0, nm, modes_at == 0, topology_at != 0)
        {
            return Status(error);
        }
        let config = display::query(&machine);
        let paths: Vec<u8> = config.paths.concat();
        let modes: Vec<u8> = config.modes.concat();
        let written = self.memory.write(paths_at, &paths)
            && self.memory.write(modes_at, &modes)
            && self.memory.write(np_at, &(config.paths.len() as u32).to_le_bytes())
            && self.memory.write(nm_at, &(config.modes.len() as u32).to_le_bytes());
        if flags & display::QDC_DATABASE_CURRENT != 0 && written {
            // 拓扑：DISPLAYCONFIG_TOPOLOGY_INTERNAL（只有一台）或 EXTEND（几台扩展）
            let topology: u32 = if config.paths.len() > 1 { 4 } else { 1 };
            self.memory.write(topology_at, &topology.to_le_bytes());
        }
        Status(if written { display::ERROR_SUCCESS } else { display::ERROR_INVALID_PARAMETER })
    }

    /// `NtUserDisplayConfigGetDeviceInfo(DISPLAYCONFIG_DEVICE_INFO_HEADER *)`：答 NTSTATUS，user32 换成 Win32 错误码
    /// （文档「DisplayConfigGetDeviceInfo」，`Window/dd_info_*`）
    pub(super) fn display_config_device_info(&self, a: &Arguments) -> Status {
        let at = a.get(0);
        let mut head = [0u8; 20];
        if at == 0 || !self.memory.read(at, &mut head) {
            return Status::ACCESS_VIOLATION;
        }
        let word = |i: usize| u32::from_le_bytes(head[i..i + 4].try_into().unwrap());
        let luid = (word(8), word(12) as i32);
        match display::device_info(&self.display_machine(), word(0), word(4), luid, word(16)) {
            Ok(bytes) => {
                if self.memory.write(at + 20, &bytes) {
                    Status::SUCCESS
                } else {
                    Status::ACCESS_VIOLATION
                }
            }
            Err(status) => Status(status),
        }
    }

    /// `NtGdiDdDDIOpenAdapterFromLuid(D3DKMT_OPENADAPTERFROMLUID *)`：适配器号（8 字节）、句柄放在第 8 字节（`Window/dd_kmt_*`）。
    /// DXMT 的 dxgi 建适配器时拿 Metal 设备的号来开（[`crate::gpu`] 照它算）
    pub(super) fn open_adapter_from_luid(&self, a: &Arguments) -> Status {
        let at = a.get(0);
        let mut b = [0u8; 8];
        if at == 0 || !self.memory.read(at, &mut b) {
            return Status::ACCESS_VIOLATION;
        }
        let luid = (u32::from_le_bytes(b[..4].try_into().unwrap()), i32::from_le_bytes(b[4..].try_into().unwrap()));
        let opened = self.kmt_adapters.lock().unwrap().open_luid(&self.display_machine(), luid);
        match opened {
            Ok(handle) if self.memory.write(at + 8, &handle.to_le_bytes()) => Status::SUCCESS,
            Ok(handle) => {
                self.kmt_adapters.lock().unwrap().close(handle);
                Status::ACCESS_VIOLATION
            }
            Err(status) => Status(status),
        }
    }

    /// `NtGdiDdDDICloseAdapter(D3DKMT_CLOSEADAPTER *)`：句柄在第 0 字节
    pub(super) fn close_adapter(&self, a: &Arguments) -> Status {
        match self.read_u32_at(a.get(0)) {
            Some(handle) => Status(self.kmt_adapters.lock().unwrap().close(handle)),
            None => Status::ACCESS_VIOLATION,
        }
    }

    /// `NtGdiDdDDICreateDevice(D3DKMT_CREATEDEVICE *)`（文档「D3DKMT_CREATEDEVICE」）：适配器在第 0 字节、标志第 8、设备写在第 12。
    /// 命令缓冲那几格是给真的显卡驱动的，没有就不写
    pub(super) fn create_kmt_device(&self, a: &Arguments) -> Status {
        let Some(adapter) = self.read_u32_at(a.get(0)) else { return Status::INVALID_PARAMETER };
        let made = self.kmt_adapters.lock().unwrap().create_device(adapter);
        match made {
            Ok(device) if self.memory.write(a.get(0) + 12, &device.to_le_bytes()) => Status::SUCCESS,
            Ok(device) => {
                self.kmt_adapters.lock().unwrap().destroy_device(device);
                Status::ACCESS_VIOLATION
            }
            Err(status) => Status(status),
        }
    }

    /// `NtGdiDdDDIDestroyDevice(D3DKMT_DESTROYDEVICE *)`：设备在第 0 字节
    pub(super) fn destroy_kmt_device(&self, a: &Arguments) -> Status {
        match self.read_u32_at(a.get(0)) {
            Some(device) => Status(self.kmt_adapters.lock().unwrap().destroy_device(device)),
            None => Status::INVALID_PARAMETER,
        }
    }

    /// `NtGdiDdDDISetVidPnSourceOwner(D3DKMT_SETVIDPNSOURCEOWNER *)`（文档同名）：设备、怎么占的数组、源的数组、几个。
    /// 只在这个进程里记账：底座没有要把整块屏幕让给谁的
    pub(super) fn own_display_sources(&self, a: &Arguments) -> Status {
        /// 一台机器最多接几个显示器（文档「VIDPN source」没有上限；多过这个的是坏参数）
        const MOST: u32 = 64;
        let mut b = [0u8; 32];
        if a.get(0) == 0 || !self.memory.read(a.get(0), &mut b) {
            return Status::INVALID_PARAMETER;
        }
        let long = |at: usize| u64::from_le_bytes(b[at..at + 8].try_into().unwrap());
        let (device, kinds, ids, count) = (long(0) as u32, long(8), long(16), long(24) as u32);
        if count > MOST || (count > 0 && (kinds == 0 || ids == 0)) {
            return Status::INVALID_PARAMETER;
        }
        let mut wanted = Vec::with_capacity(count as usize);
        for i in 0..u64::from(count) {
            let (Some(kind), Some(id)) = (self.read_u32_at(kinds + i * 4), self.read_u32_at(ids + i * 4)) else {
                return Status::ACCESS_VIOLATION;
            };
            wanted.push((kind, id));
        }
        let sources = self.display_machine().monitors.len().max(1);
        Status(self.kmt_adapters.lock().unwrap().own(sources, device, &wanted))
    }

    /// D3DKMTOpenAdapterFromGdiDisplayName（`NtUserCallOneParam` 第 13 号，参数是结构的地址）：名字 32 个字，
    /// 句柄写在第 64 字节、适配器号第 68、源号第 76（文档「D3DKMT_OPENADAPTERFROMGDIDISPLAYNAME」）
    pub(super) fn open_adapter_from_gdi_name(&self, at: u64) -> Status {
        let mut b = [0u8; 64];
        if at == 0 || !self.memory.read(at, &mut b) {
            return Status::ACCESS_VIOLATION;
        }
        let units: Vec<u16> =
            b.as_chunks::<2>().0.iter().map(|&p| u16::from_le_bytes(p)).take_while(|&u| u != 0).collect();
        let opened =
            self.kmt_adapters.lock().unwrap().open_gdi(&self.display_machine(), &String::from_utf16_lossy(&units));
        match opened {
            Ok((handle, luid, source)) => {
                let mut out = Vec::with_capacity(16);
                out.extend(handle.to_le_bytes());
                out.extend(luid.0.to_le_bytes());
                out.extend(luid.1.to_le_bytes());
                out.extend(source.to_le_bytes());
                if self.memory.write(at + 64, &out) {
                    Status::SUCCESS
                } else {
                    Status::ACCESS_VIOLATION
                }
            }
            Err(status) => Status(status),
        }
    }
}
