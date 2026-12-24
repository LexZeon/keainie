// SPDX-License-Identifier: LGPL-2.1-or-later
//! 带参数表的内存调用：`NtAllocateVirtualMemoryEx`、`NtMapViewOfSectionEx`、`NtUnmapViewOfSectionEx`
//! （文档「VirtualAlloc2」「MapViewOfFile3」「UnmapViewOfFile2」「MEM_EXTENDED_PARAMETER」）。
//! 规矩在 [`Space::allocate_ex`]、[`Space::map_view_ex`]、[`Space::unmap_view_ex`]，真 Windows 的回答在 tools/nt-answers/chromium/ph.c。

use super::{Arguments, Calls};
use base_nt::process::{self, ThisProcess, PROCESS_VM_OPERATION};
use base_nt::section::{self, Rights};
use base_nt::space::{self, MapView, MapViewMore, Place};
use base_nt::{Host, Memory, Status};

/// 文档「MEM_EXTENDED_PARAMETER_TYPE」：地址要求、哪个 NUMA 节点、属性
const ADDRESS_REQUIREMENTS: u8 = 1;
const NUMA_NODE: u8 = 2;
const ATTRIBUTE_FLAGS: u8 = 5;
/// 一项多大（64 位）：开头 8 位是哪一种，后 8 个字节是值或者指针
const PARAMETER: usize = 16;
/// 最多几项：种类一共没几种，每种只能有一次（ext_twice）
const MOST: u32 = 8;

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// 读参数表。有项没给表、给了表没有项（ext_null_one、ext_pointer_zero）、同一种两次、不认识的种类都是参数错；
    /// 这台机器只有 0 号节点（ext_numa_77）；属性只有 0 行（ext_attributes_ec）。
    fn memory_parameters(&self, at: u64, count: u32) -> Result<Place, Status> {
        if (at == 0) != (count == 0) || count > MOST {
            return Err(Status::INVALID_PARAMETER);
        }
        let mut place = Place::default();
        let mut seen = 0u64;
        for i in 0..u64::from(count) {
            let mut one = [0u8; PARAMETER];
            if !self.memory.read(at + i * PARAMETER as u64, &mut one) {
                return Err(Status::ACCESS_VIOLATION);
            }
            let word = |b: &[u8], from: usize| u64::from_le_bytes(b[from..from + 8].try_into().unwrap_or_default());
            let (kind, value) = (one[0], word(&one, 8));
            if kind >= 64 || seen & 1 << kind != 0 {
                return Err(Status::INVALID_PARAMETER);
            }
            seen |= 1 << kind;
            match kind {
                ADDRESS_REQUIREMENTS => {
                    let mut b = [0u8; 24];
                    if !self.memory.read(value, &mut b) {
                        return Err(Status::ACCESS_VIOLATION);
                    }
                    place = Place { lowest: word(&b, 0), highest: word(&b, 8), align: word(&b, 16) };
                }
                NUMA_NODE | ATTRIBUTE_FLAGS if value == 0 => {}
                _ => return Err(Status::INVALID_PARAMETER),
            }
        }
        Ok(place)
    }

    /// 7 个参数：进程、地址放在哪、大小放在哪、做什么、保护、参数表、几项
    pub(super) fn allocate_memory_ex(&self, a: &Arguments) -> Status {
        let place = match self.memory_parameters(a.get(5), a.get(6) as u32) {
            Ok(place) => place,
            Err(status) => return status,
        };
        let what = |base, size| self.space.allocate_ex(base, size, a.get(3) as u32, a.get(4) as u32, place);
        self.change_memory(a, 1, 2, what).err().unwrap_or(Status::SUCCESS)
    }

    /// 9 个参数：section、进程、地址放在哪、从哪里起放在哪（可以不要）、大小放在哪、种类、保护、参数表、几项
    pub(super) fn map_view_ex(&self, a: &Arguments) -> Status {
        let [base_at, offset_at, size_at] = [2, 3, 4].map(|which| a.get(which));
        let (kind, protect) = (a.get(5) as u32, a.get(6) as u32);
        let map = || {
            let place = self.memory_parameters(a.get(7), a.get(8) as u32)?;
            let read = |at| self.memory.read_i64(at).filter(|_| self.memory.can_write(at, 8)).map(|v| v as u64);
            let (Some(base), Some(size)) = (read(base_at), read(size_at)) else { return Err(Status::ACCESS_VIOLATION) };
            let offset = if offset_at == 0 { 0 } else { read(offset_at).ok_or(Status::ACCESS_VIOLATION)? };
            if kind & !(space::MEM_TOP_DOWN | space::MEM_REPLACE_PLACEHOLDER) != 0 {
                return Err(Status::INVALID_PARAMETER);
            }
            process::check_is_this(&self.handles, a.handle(1), PROCESS_VM_OPERATION)?;
            space::check_protect(protect)?;
            let section = section::find(&self.handles, a.handle(0), Rights::handle_access(protect))?;
            let top_down = kind & space::MEM_TOP_DOWN != 0;
            let call = MapView { base, zero_bits: 0, commit_size: 0, offset, size, top_down, protect };
            let more = MapViewMore { replace: kind & space::MEM_REPLACE_PLACEHOLDER != 0, place };
            let (range, status) = self.space.map_view_ex(&section, call, more)?;
            self.memory.write(base_at, &range.start.to_ne_bytes());
            self.memory.write(size_at, &(range.end - range.start).to_ne_bytes());
            Ok(status)
        };
        map().unwrap_or_else(|status| status)
    }

    /// 3 个参数：进程、地址、标志。文档「UnmapViewOfFile2」的两个标志：MEM_UNMAP_WITH_TRANSIENT_BOOST 只是提示，
    /// MEM_PRESERVE_PLACEHOLDER 是留着占位；别的位是第 3 个参数错（unmap_bad_flags）
    pub(super) fn unmap_view_ex(&self, a: &Arguments) -> Status {
        const TRANSIENT_BOOST: u32 = 1;
        let flags = a.get(2) as u32;
        if flags & !(TRANSIENT_BOOST | space::MEM_PRESERVE_PLACEHOLDER) != 0 {
            return Status::INVALID_PARAMETER_3;
        }
        let checked = process::check_is_this(&self.handles, a.handle(0), PROCESS_VM_OPERATION);
        let preserve = flags & space::MEM_PRESERVE_PLACEHOLDER != 0;
        checked.and_then(|()| self.space.unmap_view_ex(a.get(1), preserve)).err().unwrap_or(Status::SUCCESS)
    }
}
