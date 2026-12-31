// SPDX-License-Identifier: LGPL-2.1-or-later
//! 显示设备和显示配置（ADR 0296）：`EnumDisplayDevicesW`、`GetDisplayConfigBufferSizes`、`QueryDisplayConfig`、
//! `DisplayConfigGetDeviceInfo`、`D3DKMTOpenAdapterFromLuid`、`D3DKMTOpenAdapterFromGdiDisplayName`、`D3DKMTCloseAdapter`。
//!
//! 结构照文档（「DISPLAY_DEVICEW」「DISPLAYCONFIG_PATH_INFO」「DISPLAYCONFIG_MODE_INFO」「DISPLAYCONFIG_SOURCE_DEVICE_NAME」
//! 「DISPLAYCONFIG_TARGET_DEVICE_NAME」「DISPLAYCONFIG_ADAPTER_NAME」「D3DKMT_OPENADAPTERFROMLUID」
//! 「D3DKMT_OPENADAPTERFROMGDIDISPLAYNAME」），规矩照真 Windows 的 `Window/dd_*`（`w_display.h` 第五版，Server 2022、2025 各两遍一样）。
//!
//! 一块显卡（Mac 只有一块 Metal 设备），每个显示器一个源（`\\.\DISPLAY` 加从 1 数的号）、一个目标、一条路径。
//! 跟机器走的（显卡名字、适配器号、刷新率）由宿主给；设备号、注册表里的路径照 Windows 的样子用我们定的值。

use crate::metrics::Rect;

/// sizeof(DISPLAY_DEVICEW)
pub const DISPLAY_DEVICE_SIZE: usize = 840;
pub const DISPLAY_DEVICE_ATTACHED_TO_DESKTOP: u32 = 0x1;
pub const DISPLAY_DEVICE_PRIMARY_DEVICE: u32 = 0x4;
pub const DISPLAY_DEVICE_ACTIVE: u32 = 0x1;
pub const DISPLAY_DEVICE_ATTACHED: u32 = 0x2;
/// EnumDisplayDevices 的标志：DeviceID 换成接口名
pub const EDD_GET_DEVICE_INTERFACE_NAME: u32 = 1;

pub const QDC_ALL_PATHS: u32 = 0x1;
pub const QDC_ONLY_ACTIVE_PATHS: u32 = 0x2;
pub const QDC_DATABASE_CURRENT: u32 = 0x4;
pub const QDC_VIRTUAL_MODE_AWARE: u32 = 0x10;

pub const ERROR_SUCCESS: u32 = 0;
pub const ERROR_INVALID_PARAMETER: u32 = 87;
pub const ERROR_INSUFFICIENT_BUFFER: u32 = 122;

pub const STATUS_SUCCESS: u32 = 0;
pub const STATUS_UNSUCCESSFUL: u32 = 0xC000_0001;
pub const STATUS_INVALID_PARAMETER: u32 = 0xC000_000D;

/// sizeof(DISPLAYCONFIG_PATH_INFO)、sizeof(DISPLAYCONFIG_MODE_INFO)
pub const PATH_SIZE: usize = 72;
pub const MODE_SIZE: usize = 64;

/// 设备接口的类（文档「GUID_DEVINTERFACE_MONITOR」「GUID_DISPLAY_DEVICE_ARRIVAL」）、显示器的设备类（文档「System-Defined Device Setup Classes」）
const MONITOR_INTERFACE: &str = "{e6f07b5f-ee97-4a90-b076-33f57bf4eaa7}";
const ADAPTER_INTERFACE: &str = "{5b45201d-f2f2-4f3b-85bb-30ff1f953599}";
const MONITOR_CLASS: &str = "{4d36e96e-e325-11ce-bfc1-08002be10318}";
/// 我们定的：显卡的 PnP 号（106B 是 Apple 的 PCI 厂商号）、显示器的 EDID 号、显卡在注册表 Video 下的 GUID
const ADAPTER_ID: &str = "PCI\\VEN_106B&DEV_0000&SUBSYS_00000000&REV_00";
const ADAPTER_INSTANCE: &str = "PCI#VEN_106B&DEV_0000&SUBSYS_00000000&REV_00#4&0&0&0000";
const MONITOR_EDID: &str = "KEA0000";
const VIDEO_KEY_GUID: &str = "{4B454149-4E49-4500-0000-000000000000}";

/// 机器给的：显卡名字、适配器号（LUID 两半）、每个显示器的位置大小（主显示器在前）、刷新率
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Machine {
    pub gpu_name: String,
    pub luid: (u32, i32),
    pub monitors: Vec<Rect>,
    pub hertz: Vec<u32>,
}

impl Machine {
    fn count(&self) -> usize {
        self.monitors.len()
    }

    fn hertz_of(&self, index: usize) -> u32 {
        self.hertz.get(index).copied().filter(|&h| h > 0).unwrap_or(60)
    }

    /// 第 index 个显示器的目标号（我们定的，一个显示器一个，不会是 0）
    fn target_id(index: usize) -> u32 {
        0x0001_0100 + index as u32
    }

    fn luid_bytes(&self) -> [u8; 8] {
        let mut b = [0u8; 8];
        b[..4].copy_from_slice(&self.luid.0.to_le_bytes());
        b[4..].copy_from_slice(&self.luid.1.to_le_bytes());
        b
    }

    fn same_luid(&self, low: u32, high: i32) -> bool {
        (low, high) == self.luid
    }

    /// `\\.\DISPLAYn`（大小写不管）是第几个显示器
    pub fn source_of(&self, name: &str) -> Option<usize> {
        (1..=self.count()).find(|n| name.eq_ignore_ascii_case(&format!("\\\\.\\DISPLAY{n}"))).map(|n| n - 1)
    }
}

/// 一个显示设备（显卡或者显示器）要填的
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Device {
    pub name: String,
    pub string: String,
    pub flags: u32,
    pub id: String,
    pub key: String,
}

/// EnumDisplayDevicesW：`device` 是 None（程序给 NULL）的列显卡（一个显示器一个源，`\\.\DISPLAYn`），给了名字的列那个源上的显示器。
/// 空串、不带 `\\.\` 的、显示器的名字、号不对的都答没有（`Window/dd_monitor_*`）；标志不看（0x80000000 照样答，`dd_adapter_badflags`）
pub fn enum_device(machine: &Machine, device: Option<&str>, index: u32, flags: u32) -> Option<Device> {
    let interface = flags & EDD_GET_DEVICE_INTERFACE_NAME != 0;
    let index = index as usize;
    match device {
        None => {
            if index >= machine.count() {
                return None;
            }
            let primary = if index == 0 { DISPLAY_DEVICE_PRIMARY_DEVICE } else { 0 };
            Some(Device {
                name: format!("\\\\.\\DISPLAY{}", index + 1),
                string: machine.gpu_name.clone(),
                flags: DISPLAY_DEVICE_ATTACHED_TO_DESKTOP | primary,
                // 显卡这一层要接口名的，DeviceID 答空（`Window/dd_adapter_iface`：id_same=0、id_iface=0，别的一样）
                id: if interface { String::new() } else { ADAPTER_ID.into() },
                key: format!(
                    "\\Registry\\Machine\\System\\CurrentControlSet\\Control\\Video\\{VIDEO_KEY_GUID}\\{index:04}"
                ),
            })
        }
        Some(name) => {
            let source = machine.source_of(name)?;
            if index != 0 {
                return None;
            }
            Some(Device {
                name: format!("\\\\.\\DISPLAY{}\\Monitor0", source + 1),
                string: "Generic PnP Monitor".into(),
                flags: DISPLAY_DEVICE_ACTIVE | DISPLAY_DEVICE_ATTACHED,
                id: if interface {
                    monitor_path(source)
                } else {
                    format!("MONITOR\\{MONITOR_EDID}\\{MONITOR_CLASS}\\{source:04}")
                },
                key: format!(
                    "\\Registry\\Machine\\System\\CurrentControlSet\\Control\\Class\\{MONITOR_CLASS}\\{source:04}"
                ),
            })
        }
    }
}

/// 显示器的接口名（EnumDisplayDevices 要接口名时的 DeviceID，也是 DisplayConfigGetDeviceInfo 目标名字里的 monitorDevicePath）
fn monitor_path(source: usize) -> String {
    format!("\\\\?\\DISPLAY#{MONITOR_EDID}#5&0&0&UID{}#{MONITOR_INTERFACE}", Machine::target_id(source))
}

fn utf16(s: &str, size: usize) -> Vec<u8> {
    let mut bytes = vec![0u8; size];
    for (slot, unit) in bytes.as_chunks_mut::<2>().0.iter_mut().zip(s.encode_utf16().take(size / 2 - 1)) {
        slot.copy_from_slice(&unit.to_le_bytes());
    }
    bytes
}

/// cb 比结构大时，结构后面最多再写多少（真 Windows 照 cb 从它自己那份结构往外拷，`Window/dd_adapter_cb_1024` 840 以后都动过，
/// cb 0x10000 它自己就崩了）。底座写 0，不写过 4 KB
const MOST_PAST_THE_END: usize = 4096 - DISPLAY_DEVICE_SIZE;

/// 要写进程序那块 DISPLAY_DEVICEW 的：从第几个字节起、写什么（cb 不动）。
/// cb 盖得到哪个字段的开头就写哪个字段（`Window/dd_adapter_cb*`：cb 0、4 什么都不写照样答成功，328 写到 StateFlags，839 五个都写）；
/// `device` 是 None 的（越界，答失败）各字段写 0（`dd_adapter_far`、`dd_monitor_1`）
pub fn fill(cb: u32, device: Option<&Device>) -> Vec<(usize, Vec<u8>)> {
    let empty = Device::default();
    let d = device.unwrap_or(&empty);
    let mut out: Vec<(usize, Vec<u8>)> = [
        (4, utf16(&d.name, 64)),
        (68, utf16(&d.string, 256)),
        (324, d.flags.to_le_bytes().to_vec()),
        (328, utf16(&d.id, 256)),
        (584, utf16(&d.key, 256)),
    ]
    .into_iter()
    .filter(|(at, _)| (cb as usize) > *at)
    .collect();
    let past = (cb as usize).saturating_sub(DISPLAY_DEVICE_SIZE).min(MOST_PAST_THE_END);
    if past > 0 {
        out.push((DISPLAY_DEVICE_SIZE, vec![0; past]));
    }
    out
}

/// 查显示配置的标志：三种里正好一种（`Window/dd_sizes_*`：0、两种、只有虚拟模式的答 87；不认得的别的位不管）
fn kind_ok(flags: u32) -> bool {
    // 低三位里正好是一种（按位或成的模式就是这三个常数之一）
    matches!(flags & 7, QDC_ALL_PATHS | QDC_ONLY_ACTIVE_PATHS | QDC_DATABASE_CURRENT)
}

/// GetDisplayConfigBufferSizes：路径几条、模式几个。一个显示器一条路径、源和目标两个模式，要虚拟模式的多算桌面那一个
/// （`dd_sizes_active_virtual` 每条 3 个）。标志不对答 87，路径数写 0、模式数不动（`dd_sizes_zero`）
pub fn buffer_sizes(machine: &Machine, flags: u32) -> Result<(u32, u32), u32> {
    if !kind_ok(flags) {
        return Err(ERROR_INVALID_PARAMETER);
    }
    let per_path = if flags & QDC_VIRTUAL_MODE_AWARE != 0 { 3 } else { 2 };
    let paths = machine.count() as u32;
    Ok((paths, paths * per_path))
}

/// QueryDisplayConfig 答的：路径、模式，和写回去的两个数
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Config {
    pub paths: Vec<[u8; PATH_SIZE]>,
    pub modes: Vec<[u8; MODE_SIZE]>,
}

/// QueryDisplayConfig 的检查（`Window/dd_query_*`）：标志不对 87；只要接着的、全部的不收拓扑（给了 87），数据库的要拓扑；
/// 路径的地方是空的、路径数是 0 答 87；路径数不够、模式数不够、模式的地方是空的答 122
pub fn query_check(
    machine: &Machine,
    flags: u32,
    paths: u32,
    paths_null: bool,
    modes: u32,
    modes_null: bool,
    topology: bool,
) -> Result<(), u32> {
    let (need_paths, _) = buffer_sizes(machine, flags)?;
    let need_modes = need_paths * 2;
    let database = flags & QDC_DATABASE_CURRENT != 0;
    if topology != database || paths_null || paths == 0 {
        return Err(ERROR_INVALID_PARAMETER);
    }
    if paths < need_paths || modes < need_modes || modes_null {
        return Err(ERROR_INSUFFICIENT_BUFFER);
    }
    Ok(())
}

/// QueryDisplayConfig 的内容：第 i 条路径的目标模式在 2i、源模式在 2i+1（要虚拟模式的 `dd_query_virtual` 打出的种类是 2、1）；
/// 要虚拟模式时也只写这两个（GetDisplayConfigBufferSizes 说 3 个，真 Windows 写回 2）
pub fn query(machine: &Machine) -> Config {
    let luid = machine.luid_bytes();
    let mut paths = Vec::new();
    let mut modes = Vec::new();
    for (i, area) in machine.monitors.iter().enumerate() {
        let hertz = machine.hertz_of(i);
        let target = Machine::target_id(i);
        let (target_mode, source_mode) = (2 * i as u32, 2 * i as u32 + 1);
        let mut p = [0u8; PATH_SIZE];
        let put = |b: &mut [u8], at: usize, v: u32| b[at..at + 4].copy_from_slice(&v.to_le_bytes());
        // sourceInfo：适配器号、源号、模式在哪、状态（DISPLAYCONFIG_SOURCE_IN_USE）
        p[0..8].copy_from_slice(&luid);
        put(&mut p, 8, i as u32);
        put(&mut p, 12, source_mode);
        put(&mut p, 16, 1);
        // targetInfo：适配器号、目标号、模式在哪、接口种类（OTHER）、不转（IDENTITY）、不缩放（IDENTITY）、刷新率、逐行、接着、状态（IN_USE）
        p[20..28].copy_from_slice(&luid);
        put(&mut p, 28, target);
        put(&mut p, 32, target_mode);
        put(&mut p, 36, 0xFFFF_FFFF);
        put(&mut p, 40, 1);
        put(&mut p, 44, 1);
        put(&mut p, 48, hertz);
        put(&mut p, 52, 1);
        put(&mut p, 56, 1);
        put(&mut p, 60, 1);
        put(&mut p, 64, 1);
        // flags：DISPLAYCONFIG_PATH_ACTIVE
        put(&mut p, 68, 1);
        paths.push(p);

        let (w, h) = (area.width() as u32, area.height() as u32);
        let mut t = [0u8; MODE_SIZE];
        put(&mut t, 0, 2);
        put(&mut t, 4, target);
        t[8..16].copy_from_slice(&luid);
        // targetVideoSignalInfo：像素率、行频、场频、显示的大小、总大小、制式（OTHER）、逐行
        t[16..24].copy_from_slice(&(u64::from(w) * u64::from(h) * u64::from(hertz)).to_le_bytes());
        put(&mut t, 24, h * hertz);
        put(&mut t, 28, 1);
        put(&mut t, 32, hertz);
        put(&mut t, 36, 1);
        put(&mut t, 40, w);
        put(&mut t, 44, h);
        put(&mut t, 48, w);
        put(&mut t, 52, h);
        put(&mut t, 56, 255);
        put(&mut t, 60, 1);
        let mut s = [0u8; MODE_SIZE];
        put(&mut s, 0, 1);
        put(&mut s, 4, i as u32);
        s[8..16].copy_from_slice(&luid);
        // sourceMode：宽、高、32 位（DISPLAYCONFIG_PIXELFORMAT_32BPP）、在虚拟屏幕上的位置
        put(&mut s, 16, w);
        put(&mut s, 20, h);
        put(&mut s, 24, 4);
        put(&mut s, 28, area.left as u32);
        put(&mut s, 32, area.top as u32);
        modes.push(t);
        modes.push(s);
    }
    Config { paths, modes }
}

pub const DEVICE_INFO_GET_SOURCE_NAME: u32 = 1;
pub const DEVICE_INFO_GET_TARGET_NAME: u32 = 2;
pub const DEVICE_INFO_GET_ADAPTER_NAME: u32 = 4;
/// 三种的大小（头 20 字节加各自的字段）
pub const SOURCE_NAME_SIZE: u32 = 84;
pub const TARGET_NAME_SIZE: u32 = 420;
pub const ADAPTER_NAME_SIZE: u32 = 276;

/// DisplayConfigGetDeviceInfo：头里的种类、大小、适配器号、号。答状态码和从头后面（第 20 字节）起要写的。
/// 种类不认得、大小不对答 STATUS_INVALID_PARAMETER（Win32 那层 87）；适配器号、号不对 STATUS_UNSUCCESSFUL（31，`dd_info_source_bad_*`）
pub fn device_info(machine: &Machine, kind: u32, size: u32, luid: (u32, i32), id: u32) -> Result<Vec<u8>, u32> {
    let want = match kind {
        DEVICE_INFO_GET_SOURCE_NAME => SOURCE_NAME_SIZE,
        DEVICE_INFO_GET_TARGET_NAME => TARGET_NAME_SIZE,
        DEVICE_INFO_GET_ADAPTER_NAME => ADAPTER_NAME_SIZE,
        _ => return Err(STATUS_INVALID_PARAMETER),
    };
    if size != want {
        return Err(STATUS_INVALID_PARAMETER);
    }
    if !machine.same_luid(luid.0, luid.1) {
        return Err(STATUS_UNSUCCESSFUL);
    }
    match kind {
        DEVICE_INFO_GET_SOURCE_NAME => {
            let source = id as usize;
            if source >= machine.count() {
                return Err(STATUS_UNSUCCESSFUL);
            }
            Ok(utf16(&format!("\\\\.\\DISPLAY{}", source + 1), 64))
        }
        DEVICE_INFO_GET_TARGET_NAME => {
            let source = (0..machine.count()).find(|&i| Machine::target_id(i) == id).ok_or(STATUS_UNSUCCESSFUL)?;
            let mut b = Vec::with_capacity(400);
            // flags（没有 EDID：0）、接口种类（和路径里一样，OTHER）、EDID 的两个号、第几个接口
            b.extend_from_slice(&0u32.to_le_bytes());
            b.extend_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
            b.extend_from_slice(&[0u8; 4]);
            b.extend_from_slice(&0u32.to_le_bytes());
            b.extend(utf16("Generic PnP Monitor", 128));
            b.extend(utf16(&monitor_path(source), 256));
            Ok(b)
        }
        _ => Ok(utf16(&format!("\\\\?\\{ADAPTER_INSTANCE}#{ADAPTER_INTERFACE}"), 256)),
    }
}

/// D3DKMT 开的适配器：句柄每开一次发一个新的（`dd_kmt_open_luid`：开两次句柄不一样），关一次就没了
#[derive(Debug, Default)]
pub struct Adapters {
    open: Vec<u32>,
    next: u32,
    /// D3DKMTCreateDevice 建的设备：不跟着适配器的句柄走，那边关了照样用（`kmt/shared_b_adapter_closed`）
    devices: Vec<u32>,
    /// 显示源被谁占着：（源，设备，怎么占）
    owners: Vec<(u32, u32, u32)>,
}

/// `D3DKMT_VIDPNSOURCEOWNER_TYPE`（文档「D3DKMT_VIDPNSOURCEOWNER_TYPE」）：放掉、和别人共用、独占
pub const OWNER_NONE: u32 = 0;
pub const OWNER_SHARED: u32 = 1;
pub const OWNER_EXCLUSIVE: u32 = 2;
/// 文档「D3DKMTSetVidPnSourceOwner」：别人占着
pub const STATUS_GRAPHICS_VIDPN_SOURCE_IN_USE: u32 = 0xC01E_0342;

impl Adapters {
    /// D3DKMTOpenAdapterFromLuid：号不对答 STATUS_INVALID_PARAMETER，不写句柄（`dd_kmt_open_bad_luid`）
    pub fn open_luid(&mut self, machine: &Machine, luid: (u32, i32)) -> Result<u32, u32> {
        if !machine.same_luid(luid.0, luid.1) {
            return Err(STATUS_INVALID_PARAMETER);
        }
        Ok(self.new_handle())
    }

    /// D3DKMTOpenAdapterFromGdiDisplayName：答句柄、适配器号、源号；名字不对答 STATUS_UNSUCCESSFUL（`dd_kmt_open_gdi_bad`）
    pub fn open_gdi(&mut self, machine: &Machine, name: &str) -> Result<(u32, (u32, i32), u32), u32> {
        let source = machine.source_of(name).ok_or(STATUS_UNSUCCESSFUL)?;
        Ok((self.new_handle(), machine.luid, source as u32))
    }

    /// D3DKMTEnumAdapters、EnumAdapters2：每列一回都开新的句柄（`twenty/adapterinfo.c`）
    pub fn open_each(&mut self) -> u32 {
        self.new_handle()
    }

    /// D3DKMTQueryAdapterInfo 里答得上来的几类，照真 Windows 2022、2025 的规矩（`twenty/adapterinfo.c`）：
    /// 给的地方大小要正好，大了小了、不认识的类、没开着的显卡都是 STATUS_INVALID_PARAMETER，什么也不写
    pub fn query(&self, adapter: u32, kind: u32, size: u32) -> Result<u32, u32> {
        if !self.open.contains(&adapter) || size != 4 {
            return Err(STATUS_INVALID_PARAMETER);
        }
        match kind {
            // KMTQAITYPE_CHECKDRIVERUPDATESTATUS：驱动没换过
            11 => Ok(0),
            // KMTQAITYPE_DRIVERVERSION：真机上能画图的那块跟着系统版本走，我们报的 19045 是 WDDM 2.7
            // （文档「WDDM 2.7 features」：Windows 10 2004 起）
            13 => Ok(2700),
            // KMTQAITYPE_ADAPTERTYPE（文档「D3DKMT_ADAPTERTYPE」）：能画图、能接显示器
            15 => Ok(1 | 2),
            _ => Err(STATUS_INVALID_PARAMETER),
        }
    }

    /// D3DKMTCloseAdapter：没开着的（0、关过的）答 STATUS_INVALID_PARAMETER
    pub fn close(&mut self, handle: u32) -> u32 {
        match self.open.iter().position(|&h| h == handle) {
            Some(at) => {
                self.open.swap_remove(at);
                STATUS_SUCCESS
            }
            None => STATUS_INVALID_PARAMETER,
        }
    }

    /// D3DKMTCreateDevice：适配器没开着的答 STATUS_INVALID_PARAMETER（`kmt/create_bad`、`create_closed`）
    pub fn create_device(&mut self, adapter: u32) -> Result<u32, u32> {
        if !self.open.contains(&adapter) {
            return Err(STATUS_INVALID_PARAMETER);
        }
        let device = self.number();
        self.devices.push(device);
        Ok(device)
    }

    /// D3DKMTDestroyDevice：它占着的显示源跟着放掉（`kmt/exclusive_b_after_destroy`）
    pub fn destroy_device(&mut self, device: u32) -> u32 {
        let Some(at) = self.devices.iter().position(|&d| d == device) else { return STATUS_INVALID_PARAMETER };
        self.devices.swap_remove(at);
        self.owners.retain(|(_, d, _)| *d != device);
        STATUS_SUCCESS
    }

    /// D3DKMTSetVidPnSourceOwner：`wanted` 是（怎么占，哪个源），空的是全放掉。答什么都照真 Windows 2025 的 `kmt`：
    /// 独占的只能有一个，别的设备要共用、要独占都答占着；别的设备共用着时可以独占；同一个设备换一种占法答参数不对，先放掉再占
    pub fn own(&mut self, sources: usize, device: u32, wanted: &[(u32, u32)]) -> u32 {
        if !self.devices.contains(&device)
            || wanted.iter().any(|(kind, source)| *kind > OWNER_EXCLUSIVE || *source as usize >= sources)
        {
            return STATUS_INVALID_PARAMETER;
        }
        if wanted.is_empty() {
            self.owners.retain(|(_, d, _)| *d != device);
            return STATUS_SUCCESS;
        }
        // 先都看一遍再动：有一个不行的就都不占
        for &(kind, source) in wanted.iter().filter(|(kind, _)| *kind != OWNER_NONE) {
            for &(_, owner, held) in self.owners.iter().filter(|(s, _, _)| *s == source) {
                if owner == device && held != kind {
                    return STATUS_INVALID_PARAMETER;
                }
                if owner != device && held == OWNER_EXCLUSIVE {
                    return STATUS_GRAPHICS_VIDPN_SOURCE_IN_USE;
                }
            }
        }
        for &(kind, source) in wanted {
            self.owners.retain(|(s, d, _)| (*s, *d) != (source, device));
            if kind != OWNER_NONE {
                self.owners.push((source, device, kind));
            }
        }
        STATUS_SUCCESS
    }

    pub fn has_device(&self, device: u32) -> bool {
        self.devices.contains(&device)
    }

    fn new_handle(&mut self) -> u32 {
        let handle = self.number();
        self.open.push(handle);
        handle
    }

    /// 下一个本地句柄：适配器、设备、共享资源（[`crate::dxgk`]）一起发，不会重
    pub fn number(&mut self) -> u32 {
        // 照真 Windows 的样子是个不是 0 的小数；我们从 0x40000000 起每次加 0x40，不重用
        self.next = if self.next == 0 { 0x4000_0000 } else { self.next + 0x40 };
        self.next
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn machine(count: usize) -> Machine {
        let monitors = (0..count)
            .map(|i| Rect { left: i as i32 * 1280, top: 0, right: i as i32 * 1280 + 1280, bottom: 720 })
            .collect();
        Machine { gpu_name: "Some GPU".into(), luid: (0x1234, 0x56), monitors, hertz: vec![60; count] }
    }

    fn written(cb: u32) -> Vec<usize> {
        let d = enum_device(&machine(1), None, 0, 0).unwrap();
        fill(cb, Some(&d)).into_iter().map(|(at, _)| at).collect()
    }

    fn text(bytes: &[u8]) -> String {
        let units: Vec<u16> =
            bytes.as_chunks::<2>().0.iter().map(|b| u16::from_le_bytes(*b)).take_while(|&u| u != 0).collect();
        String::from_utf16(&units).unwrap()
    }

    #[test]
    fn cb_decides_which_fields_are_written() {
        // Window/dd_adapter_cb0、cb_small、cb_before_id（328）、cb_before_key（584）、cb_less1（839）、cb_more8（848）、cb_1024
        assert_eq!(written(0), Vec::<usize>::new());
        assert_eq!(written(4), Vec::<usize>::new());
        assert_eq!(written(328), vec![4, 68, 324]);
        assert_eq!(written(584), vec![4, 68, 324, 328]);
        assert_eq!(written(839), vec![4, 68, 324, 328, 584]);
        assert_eq!(written(848), vec![4, 68, 324, 328, 584, 840]);
        let d = enum_device(&machine(1), None, 0, 0).unwrap();
        let f = fill(0x10000, Some(&d));
        assert_eq!(f.last().unwrap().1.len(), 4096 - 840, "cb 再大也只多写到 4 KB");
    }

    #[test]
    fn adapters_one_per_monitor() {
        // Window/dd_adapter_0、dd_adapter_count：\\.\DISPLAY1、状态 5、主的是第一个、名字一个个往上数
        let m = machine(2);
        let a = enum_device(&m, None, 0, 0).unwrap();
        assert_eq!(a.name, "\\\\.\\DISPLAY1");
        assert_eq!(a.flags, 5);
        assert!(a.id.starts_with("PCI\\"));
        assert!(a.key.starts_with("\\Registry\\Machine\\System\\CurrentControlSet\\Control\\Video\\{"));
        assert_eq!(enum_device(&m, None, 1, 0).unwrap().flags, 1);
        assert_eq!(enum_device(&m, None, 1, 0).unwrap().name, "\\\\.\\DISPLAY2");
        assert_eq!(enum_device(&m, None, 2, 0), None);
        // 要接口名：DeviceID 空的，别的一样（dd_adapter_iface）；不认得的标志照样答（dd_adapter_badflags）
        let i = enum_device(&m, None, 0, EDD_GET_DEVICE_INTERFACE_NAME).unwrap();
        assert_eq!(i.id, "");
        assert_eq!(Device { id: a.id.clone(), ..i }, a);
        assert_eq!(enum_device(&m, None, 0, 0x8000_0000), Some(a));
    }

    #[test]
    fn monitors_under_each_adapter() {
        let m = machine(1);
        let d = enum_device(&m, Some("\\\\.\\DISPLAY1"), 0, 0).unwrap();
        assert_eq!(d.name, "\\\\.\\DISPLAY1\\Monitor0");
        assert_eq!(d.flags, 3);
        assert!(d.id.starts_with("MONITOR\\"));
        assert!(d.key.starts_with(
            "\\Registry\\Machine\\System\\CurrentControlSet\\Control\\Class\\{4d36e96e-e325-11ce-bfc1-08002be10318}\\"
        ));
        let i = enum_device(&m, Some("\\\\.\\display1"), 0, EDD_GET_DEVICE_INTERFACE_NAME).unwrap();
        assert!(i.id.starts_with("\\\\?\\DISPLAY#"));
        assert!(i.id.ends_with("#{e6f07b5f-ee97-4a90-b076-33f57bf4eaa7}"));
        // dd_monitor_1、display9、noprefix、empty、of_monitor
        for (name, index) in
            [("\\\\.\\DISPLAY1", 1), ("\\\\.\\DISPLAY9", 0), ("DISPLAY1", 0), ("", 0), ("\\\\.\\DISPLAY1\\Monitor0", 0)]
        {
            assert_eq!(enum_device(&m, Some(name), index, 0), None, "{name} {index}");
        }
    }

    #[test]
    fn out_of_range_clears_the_fields() {
        let f = fill(840, None);
        assert_eq!(f.len(), 5);
        assert!(f.iter().all(|(_, bytes)| bytes.iter().all(|&b| b == 0)));
        assert_eq!(text(&fill(840, Some(&enum_device(&machine(1), None, 0, 0).unwrap()))[0].1), "\\\\.\\DISPLAY1");
    }

    #[test]
    fn buffer_sizes_like_windows() {
        let m = machine(1);
        assert_eq!(buffer_sizes(&m, QDC_ONLY_ACTIVE_PATHS), Ok((1, 2)));
        assert_eq!(buffer_sizes(&m, QDC_ONLY_ACTIVE_PATHS | QDC_VIRTUAL_MODE_AWARE), Ok((1, 3)));
        assert_eq!(buffer_sizes(&m, QDC_ALL_PATHS), Ok((1, 2)));
        assert_eq!(buffer_sizes(&m, QDC_DATABASE_CURRENT), Ok((1, 2)));
        assert_eq!(buffer_sizes(&m, QDC_ONLY_ACTIVE_PATHS | 0x1000), Ok((1, 2)));
        for bad in [0, QDC_ONLY_ACTIVE_PATHS | QDC_ALL_PATHS, QDC_VIRTUAL_MODE_AWARE] {
            assert_eq!(buffer_sizes(&m, bad), Err(87), "{bad:#x}");
        }
        assert_eq!(buffer_sizes(&machine(3), QDC_ONLY_ACTIVE_PATHS), Ok((3, 6)));
    }

    #[test]
    fn query_checks_in_windows_order() {
        let m = machine(1);
        let a = QDC_ONLY_ACTIVE_PATHS;
        assert_eq!(query_check(&m, a, 1, false, 2, false, false), Ok(()));
        assert_eq!(query_check(&m, a, 3, false, 4, false, false), Ok(()));
        assert_eq!(query_check(&m, a, 0, false, 2, false, false), Err(87)); // dd_query_few_paths
        assert_eq!(query_check(&m, a, 1, false, 1, false, false), Err(122)); // few_modes
        assert_eq!(query_check(&m, a, 1, true, 2, false, false), Err(87)); // null_paths
        assert_eq!(query_check(&m, a, 1, false, 2, true, false), Err(122)); // null_modes
        assert_eq!(query_check(&m, a, 1, false, 2, false, true), Err(87)); // active_topology
        assert_eq!(query_check(&m, 0, 1, false, 2, false, false), Err(87)); // zero_flags
        assert_eq!(query_check(&m, a | QDC_VIRTUAL_MODE_AWARE, 1, false, 3, false, false), Ok(()));
    }

    fn u32_at(b: &[u8], at: usize) -> u32 {
        u32::from_le_bytes(b[at..at + 4].try_into().unwrap())
    }

    #[test]
    fn paths_and_modes_point_at_each_other() {
        // dd_query_path0、dd_query_modes
        let m = machine(2);
        let c = query(&m);
        assert_eq!((c.paths.len(), c.modes.len()), (2, 4));
        let p = &c.paths[1];
        assert_eq!(u32_at(p, 68), 1, "flags");
        assert_eq!(u32_at(p, 8), 1, "source id");
        assert_eq!(u32_at(p, 16), 1, "source status");
        assert_eq!(&p[0..8], &p[20..28], "same luid");
        assert_eq!((u32_at(p, 40), u32_at(p, 44), u32_at(p, 52), u32_at(p, 56), u32_at(p, 60)), (1, 1, 1, 1, 1));
        assert_eq!((u32_at(p, 48), u32_at(p, 52)), (60, 1), "refresh 60/1");
        let (s, t) = (&c.modes[u32_at(p, 12) as usize], &c.modes[u32_at(p, 32) as usize]);
        assert_eq!((u32_at(s, 0), u32_at(s, 4)), (1, 1));
        assert_eq!((u32_at(s, 16), u32_at(s, 20), u32_at(s, 24)), (1280, 720, 4));
        assert_eq!((u32_at(s, 28) as i32, u32_at(s, 32) as i32), (1280, 0));
        assert_eq!((u32_at(t, 0), u32_at(t, 4)), (2, u32_at(p, 28)));
        assert_eq!(&s[8..16], &p[0..8]);
        assert_eq!(&t[8..16], &p[0..8]);
        assert!(u32_at(t, 40) <= u32_at(t, 48) && u32_at(t, 44) <= u32_at(t, 52));
        // 要虚拟模式时种类是 2、1（dd_query_virtual：types=21）
        assert_eq!((u32_at(&c.modes[0], 0), u32_at(&c.modes[1], 0)), (2, 1));
    }

    #[test]
    fn device_info_names_and_errors() {
        let m = machine(1);
        let luid = m.luid;
        assert_eq!(text(&device_info(&m, 1, SOURCE_NAME_SIZE, luid, 0).unwrap()), "\\\\.\\DISPLAY1");
        assert_eq!(device_info(&m, 1, SOURCE_NAME_SIZE - 1, luid, 0), Err(STATUS_INVALID_PARAMETER));
        assert_eq!(device_info(&m, 1, SOURCE_NAME_SIZE + 8, luid, 0), Err(STATUS_INVALID_PARAMETER));
        assert_eq!(device_info(&m, 1, SOURCE_NAME_SIZE, (luid.0 ^ 0x5a5a, luid.1), 0), Err(STATUS_UNSUCCESSFUL));
        assert_eq!(device_info(&m, 1, SOURCE_NAME_SIZE, luid, 77), Err(STATUS_UNSUCCESSFUL));
        assert_eq!(device_info(&m, 0, 20, luid, 0), Err(STATUS_INVALID_PARAMETER));
        assert_eq!(device_info(&m, 0x7f, 20, luid, 0), Err(STATUS_INVALID_PARAMETER));
        // 目标的名字：接口种类和路径里一样，monitorDevicePath 和 EnumDisplayDevices 要接口名时一样（dd_info_target）
        let target = u32_at(&query(&m).paths[0], 28);
        let t = device_info(&m, 2, TARGET_NAME_SIZE, luid, target).unwrap();
        assert_eq!(t.len(), (TARGET_NAME_SIZE - 20) as usize);
        assert_eq!(u32_at(&t, 4), u32_at(&query(&m).paths[0], 36));
        let mon = enum_device(&m, Some("\\\\.\\DISPLAY1"), 0, EDD_GET_DEVICE_INTERFACE_NAME).unwrap();
        assert_eq!(text(&t[144..]), mon.id);
        let a = text(&device_info(&m, 4, ADAPTER_NAME_SIZE, luid, 0).unwrap());
        assert!(a.starts_with("\\\\?\\") && a.ends_with("#{5b45201d-f2f2-4f3b-85bb-30ff1f953599}"));
    }

    #[test]
    fn kmt_devices_own_display_sources_the_way_windows_2025_says() {
        const NO: u32 = STATUS_INVALID_PARAMETER;
        const USED: u32 = STATUS_GRAPHICS_VIDPN_SOURCE_IN_USE;
        let mut k = Adapters::default();
        assert_eq!((k.create_device(0), k.create_device(0x1234)), (Err(NO), Err(NO)));
        let adapter = k.open_luid(&machine(1), (0x1234, 0x56)).unwrap();
        let (a, b) = (k.create_device(adapter).unwrap(), k.create_device(adapter).unwrap());
        assert_ne!(a, b);
        let mut own = |device, kind| k.own(1, device, &[(kind, 0)]);
        assert_eq!((own(b, 2), own(a, 2), own(a, 1), own(b, 2), own(b, 1)), (0, USED, USED, 0, NO));
        assert_eq!((k.own(1, b, &[]), k.own(1, b, &[])), (0, 0));
        let mut own = |device, kind| k.own(1, device, &[(kind, 0)]);
        assert_eq!((own(b, 1), own(a, 2), own(a, 1), own(b, 2)), (0, 0, NO, NO));
        assert_eq!((own(a, 0), own(a, 3), own(a, 9), own(0x1234, 1), own(0, 1)), (0, NO, NO, NO, NO));
        assert_eq!((k.own(1, a, &[(1, 99)]), k.own(1, 0, &[])), (NO, NO));
        assert_eq!((k.own(1, a, &[(2, 0)]), k.destroy_device(a), k.destroy_device(a)), (0, 0, NO));
        assert_eq!((k.own(1, b, &[]), k.own(1, b, &[(2, 0)])), (0, 0));
        assert_eq!((k.close(adapter), k.create_device(adapter), k.own(1, b, &[(2, 0)])), (0, Err(NO), 0));
    }

    #[test]
    fn kmt_adapters_open_and_close() {
        // twenty/adapterinfo.c
        {
            let mut a = Adapters::default();
            let h = a.open_each();
            assert_ne!(h, a.open_each());
            assert_eq!((a.query(h, 11, 4), a.query(h, 13, 4), a.query(h, 15, 4)), (Ok(0), Ok(2700), Ok(3)));
            for (handle, kind, size) in [(h, 13, 8), (h, 13, 3), (h, 13, 0), (h, 999, 4), (0, 13, 4), (h + 77, 13, 4)] {
                assert_eq!(a.query(handle, kind, size), Err(STATUS_INVALID_PARAMETER));
            }
            a.close(h);
            assert_eq!(a.query(h, 13, 4), Err(STATUS_INVALID_PARAMETER));
        }
        // dd_kmt_open_luid、open_bad_luid、close_zero、open_gdi、open_gdi_bad
        let m = machine(1);
        let mut a = Adapters::default();
        let h1 = a.open_luid(&m, m.luid).unwrap();
        let h2 = a.open_luid(&m, m.luid).unwrap();
        assert!(h1 != 0 && h2 != h1);
        assert_eq!(a.close(h2), STATUS_SUCCESS);
        assert_eq!(a.close(h1), STATUS_SUCCESS);
        assert_eq!(a.close(h1), STATUS_INVALID_PARAMETER);
        assert_eq!(a.close(0), STATUS_INVALID_PARAMETER);
        assert_eq!(a.open_luid(&m, (0x5a5a_5a5a, 0x5a5a)), Err(STATUS_INVALID_PARAMETER));
        let (h, luid, source) = a.open_gdi(&m, "\\\\.\\DISPLAY1").unwrap();
        assert!(h != 0 && luid == m.luid && source == 0);
        assert_eq!(a.open_gdi(&m, "\\\\.\\DISPLAY9"), Err(STATUS_UNSUCCESSFUL));
    }
}
