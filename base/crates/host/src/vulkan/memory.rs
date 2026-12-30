// SPDX-License-Identifier: LGPL-2.1-or-later
//! VK_EXT_map_memory_placed 和 VK_KHR_map_memory2。32 位程序拿不到高地址。
//! 按整个分配映射，不要求 memoryMapRangePlaced；解除时保留地址直到还给底座。

use super::*;

#[repr(C)]
pub(super) struct PlacedFeatures {
    pub(super) header: Header,
    placed: u32,
    range: u32,
    reserve: u32,
}
impl PlacedFeatures {
    pub(super) fn enabled(next: *const Header) -> Self {
        Self { header: Header { kind: 1000272000, next }, placed: 1, range: 0, reserve: 1 }
    }
}
#[repr(C)]
struct Alignment {
    header: Header,
    align: u64,
}

// VkPhysicalDeviceFeatures2 和 VkPhysicalDeviceProperties2 的开头都是 sType、pNext。
// 两次各给足 1024 字节（VkPhysicalDeviceFeatures 220，VkPhysicalDeviceProperties 824）。
#[repr(C)]
struct Query {
    kind: u32,
    next: *mut Header,
    values: [u64; 128],
}

pub(super) unsafe fn placed_alignment(f: &InstanceFns, gpu: usize, exts: &[Extension]) -> u32 {
    if !RUNTIME.get().is_some_and(|r| r.narrow) {
        return 0;
    }
    let has = |name: &[u8]| exts.iter().any(|e| e.name() == name);
    if !has(b"VK_EXT_map_memory_placed") || !has(b"VK_KHR_map_memory2") {
        diagnostic!("底座的 Vulkan：32 位缺 VK_EXT_map_memory_placed 或 VK_KHR_map_memory2，只能用驱动给的低地址");
        return 0;
    }
    let mut features =
        PlacedFeatures { header: Header { kind: 1000272000, next: null() }, placed: 0, range: 0, reserve: 0 };
    let mut query = Query { kind: 1000059000, next: &raw mut features.header, values: [0; 128] };
    proc_at!(f.vkGetPhysicalDeviceFeatures2, (usize, &mut Query) -> (), 0)(gpu, &mut query);
    if features.placed == 0 || features.reserve == 0 {
        return 0;
    }
    let mut props = Alignment { header: Header { kind: 1000272001, next: null() }, align: 0 };
    query.kind = 1000059001;
    query.next = &raw mut props.header;
    proc_at!(f.vkGetPhysicalDeviceProperties2, (usize, &mut Query) -> (), 0)(gpu, &mut query);
    if !props.align.is_power_of_two() {
        return 0;
    }
    u32::try_from(props.align).unwrap_or(0)
}

#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct Allocation {
    header: Header,
    size: u64,
    index: u32,
}
#[repr(C)]
struct Memory {
    obj: Object,
    size: u64,
    base: u64,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct Map {
    header: Header,
    flags: u32,
    memory: usize,
    offset: u64,
    size: u64,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct Unmap {
    header: Header,
    flags: u32,
    memory: usize,
}
#[repr(C)]
struct Placed {
    header: Header,
    address: u64,
}

pub(super) unsafe extern "C" fn allocate(client: usize, info: &Allocation, _: usize, out: *mut usize) -> i32 {
    let d = &*from_client::<Device>(client);
    let mut alloc = *info;
    let align = (*d.physical).placed_align as u64;
    if align != 0 {
        let Some(size) = alloc.size.checked_next_multiple_of(align) else { return NO_MEMORY };
        alloc.size = size;
    }
    let mut raw = 0;
    let status = proc_at!(d.f.vkAllocateMemory, (usize, &Allocation, usize, &mut usize) -> i32, ABSENT)(
        d.obj.host, &alloc, 0, &mut raw,
    );
    if status == 0 {
        let p = Box::into_raw(Box::new(Memory { obj: Object::new(raw, 0), size: alloc.size, base: 0 }));
        (*p).obj.client = p as usize;
        out.write_unaligned(p as usize);
    }
    status
}

pub(super) unsafe extern "C" fn free_memory(client: usize, handle: usize, _: usize) {
    if handle == 0 {
        return;
    }
    let d = &*from_client::<Device>(client);
    let memory = Box::from_raw(handle as *mut Memory);
    proc_at!(d.f.vkFreeMemory, (usize, usize, usize) -> (), ())(d.obj.host, memory.obj.host, 0);
    if let Some(r) = RUNTIME.get().filter(|_| memory.base != 0) {
        (r.release)(memory.base)
    }
}

pub(super) unsafe extern "C" fn map(
    client: usize,
    memory: usize,
    offset: u64,
    size: u64,
    flags: u32,
    out: *mut u64,
) -> i32 {
    map2(client, &Map { header: Header { kind: 1000271000, next: null() }, flags, memory, offset, size }, out)
}
pub(super) unsafe extern "C" fn map2(client: usize, info: &Map, out: *mut u64) -> i32 {
    let d = &*from_client::<Device>(client);
    let mem = &mut *(info.memory as *mut Memory);
    let mut arg = Map { memory: mem.obj.host, ..*info };
    let align = (*d.physical).placed_align as u64;
    let Some(r) = RUNTIME.get() else { return INIT };
    let mut address = 0;
    if align != 0 {
        let call = proc_at!(d.f.vkMapMemory2KHR, (usize, &Map, &mut u64) -> i32, ABSENT);
        let Some(base) = (r.low)(mem.size, align) else { return NO_MEMORY };
        let placed = Placed { header: Header { kind: 1000272002, next: arg.header.next }, address: base };
        arg.header.next = &placed.header;
        arg.flags |= 1;
        arg.offset = 0;
        arg.size = u64::MAX;
        let status = call(d.obj.host, &arg, &mut address);
        if status != 0 {
            (r.release)(base);
            return status;
        }
        mem.base = base;
        address = base + info.offset;
    } else {
        let status = if d.f.vkMapMemory2KHR != 0 {
            proc_at!(d.f.vkMapMemory2KHR, (usize, &Map, &mut u64) -> i32, ABSENT)(d.obj.host, &arg, &mut address)
        } else {
            proc_at!(d.f.vkMapMemory, (usize, usize, u64, u64, u32, &mut u64) -> i32, ABSENT)(
                d.obj.host,
                arg.memory,
                arg.offset,
                arg.size,
                arg.flags,
                &mut address,
            )
        };
        if status != 0 {
            return status;
        }
        let len = if arg.size == u64::MAX { mem.size.saturating_sub(arg.offset) } else { arg.size };
        if r.narrow && address.saturating_add(len) > 1 << 32 {
            unmap(client, info.memory);
            diagnostic!("底座的 Vulkan：映射超出低 4 GB，不能交给 32 位程序");
            return -5;
        }
    }
    out.write_unaligned(address);
    0
}
pub(super) unsafe extern "C" fn unmap(client: usize, memory: usize) {
    unmap2(client, &Unmap { header: Header { kind: 1000271001, next: null() }, flags: 0, memory });
}
pub(super) unsafe extern "C" fn unmap2(client: usize, info: &Unmap) -> i32 {
    let d = &*from_client::<Device>(client);
    let mem = &mut *(info.memory as *mut Memory);
    let mut arg = Unmap { memory: mem.obj.host, ..*info };
    if mem.base != 0 {
        arg.flags |= 1
    }
    if d.f.vkUnmapMemory2KHR != 0 {
        let status = proc_at!(d.f.vkUnmapMemory2KHR, (usize, &Unmap) -> i32, ABSENT)(d.obj.host, &arg);
        if status != 0 {
            return status;
        }
    } else {
        proc_at!(d.f.vkUnmapMemory, (usize, usize) -> (), ABSENT)(d.obj.host, arg.memory)
    }
    if let Some(r) = RUNTIME.get().filter(|_| mem.base != 0) {
        (r.release)(std::mem::take(&mut mem.base))
    }
    0
}
