// SPDX-License-Identifier: LGPL-2.1-or-later
//! 这台 Mac 的显卡（ADR 0296）：显示设备、显示配置、D3DKMT 答的显卡名字和适配器号（LUID）从这里来。
//!
//! 用苹果公开的 Metal：`MTLCreateSystemDefaultDevice`，再问它的 `registryID`（IORegistry 里的号，每台机器、每次开机都不一样）
//! 和 `name`。适配器号照 DXMT 的 dxgi 算（`dxgi_adapter.cpp` 的 `GetAdapterLuid`：registryID 按字节反过来当 LUID，和 MoltenVK 一致），
//! 这样 `D3DKMTOpenAdapterFromLuid`、`QueryDisplayConfig` 答的号和 DXGI 的 `AdapterLuid` 对得上。
//!
//! 第一次要时才 dlopen，问不到（没有 Metal 设备）就当一块叫「Keainie Display Adapter」的显卡，号是固定的。

use std::ffi::{c_char, c_void, CStr};
use std::sync::OnceLock;

/// 显卡
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Gpu {
    pub name: String,
    /// 两半：低 32 位、高 32 位（LUID 的 LowPart、HighPart）
    pub luid: (u32, i32),
    /// 算它有多少字节的显存：Metal 建议最多用的（`recommendedMaxWorkingSetSize`），和处理器共用内存的折半，和 DXMT 的 dxgi 答的
    /// `DedicatedVideoMemory` 一样。问不到是 0
    pub memory: u64,
}

/// 苹果的 PCI 厂商号。Mac 的显卡没有 PCI 设备号，设备号答 0；DXMT 的 dxgi 答的也是这两个
pub const VENDOR: u32 = 0x106B;

/// 问不到时的号：不会和真的 registryID 撞（IORegistry 的号从小往大发）
const FALLBACK_LUID: (u32, i32) = (0x4b45_4149, 0x0000_4e49);

pub fn gpu() -> &'static Gpu {
    static GPU: OnceLock<Gpu> = OnceLock::new();
    GPU.get_or_init(|| {
        ask().unwrap_or_else(|| Gpu { name: "Keainie Display Adapter".into(), luid: FALLBACK_LUID, memory: 0 })
    })
}

/// registryID 按字节反过来，拆成 LUID 的两半
pub fn luid_of(registry_id: u64) -> (u32, i32) {
    let swapped = registry_id.swap_bytes();
    (swapped as u32, (swapped >> 32) as u32 as i32)
}

type Id = *mut c_void;

fn ask() -> Option<Gpu> {
    let metal = c"/System/Library/Frameworks/Metal.framework/Metal";
    // 安全：路径以 0 结尾；装进来的一直不关
    if unsafe { libc::dlopen(metal.as_ptr(), libc::RTLD_LAZY | libc::RTLD_GLOBAL) }.is_null() {
        return None;
    }
    // 安全：名字以 0 结尾
    let find = |name: &CStr| unsafe { libc::dlsym(libc::RTLD_DEFAULT, name.as_ptr()) };
    let (create, selector, send) =
        (find(c"MTLCreateSystemDefaultDevice"), find(c"sel_registerName"), find(c"objc_msgSend"));
    if create.is_null() || selector.is_null() || send.is_null() {
        return None;
    }
    // 安全：都是公开函数，类型照苹果的头文件（Metal 的 MTLDevice.h、objc/message.h）；设备不放（一直用）
    unsafe {
        let create = std::mem::transmute::<*mut c_void, unsafe extern "C" fn() -> Id>(create);
        let selector = std::mem::transmute::<*mut c_void, unsafe extern "C" fn(*const c_char) -> Id>(selector);
        let device = create();
        if device.is_null() {
            return None;
        }
        let registry_id = std::mem::transmute::<*mut c_void, unsafe extern "C" fn(Id, Id) -> u64>(send)(
            device,
            selector(c"registryID".as_ptr()),
        );
        let ask_number = |what: &CStr| {
            std::mem::transmute::<*mut c_void, unsafe extern "C" fn(Id, Id) -> u64>(send)(
                device,
                selector(what.as_ptr()),
            )
        };
        // hasUnifiedMemory 答 BOOL（一个字节），别的位没说是什么
        let shared = ask_number(c"hasUnifiedMemory") as u8 != 0;
        let memory = ask_number(c"recommendedMaxWorkingSetSize") >> u32::from(shared);
        let send_object = std::mem::transmute::<*mut c_void, unsafe extern "C" fn(Id, Id) -> Id>(send);
        let name = send_object(device, selector(c"name".as_ptr()));
        let text = if name.is_null() {
            std::ptr::null()
        } else {
            std::mem::transmute::<*mut c_void, unsafe extern "C" fn(Id, Id) -> *const c_char>(send)(
                name,
                selector(c"UTF8String".as_ptr()),
            )
        };
        let name = if text.is_null() {
            "Keainie Display Adapter".into()
        } else {
            CStr::from_ptr(text).to_string_lossy().into_owned()
        };
        Some(Gpu { name, luid: luid_of(registry_id), memory })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn luid_is_the_registry_id_byte_swapped() {
        // DXMT：std::bit_cast<LUID>(__builtin_bswap64(registryID))，LUID 是低 32 位在前
        assert_eq!(luid_of(0x0000_0001_0000_0a2b), (0x0100_0000, 0x2b0a_0000));
        assert_eq!(luid_of(0x1122_3344_5566_7788), (0x4433_2211, 0x8877_6655u32 as i32));
    }

    #[test]
    fn some_gpu_is_always_answered() {
        let g = gpu();
        assert!(!g.name.is_empty());
        assert!(g.luid != (0, 0));
        // 有 Metal 设备的机器问得到显存，怎么也有几百 MB
        assert!(g.luid == FALLBACK_LUID || g.memory > 256 << 20, "{g:?}");
    }
}
