// SPDX-License-Identifier: LGPL-2.1-or-later
//! 带参数表的内存调用：`NtAllocateVirtualMemoryEx`、`NtCreateSectionEx`、`NtMapViewOfSectionEx`、`NtUnmapViewOfSectionEx`
//! （文档「VirtualAlloc2」「CreateFileMapping2」「MapViewOfFile3」「UnmapViewOfFile2」「MEM_EXTENDED_PARAMETER」）。
//! 规矩在 [`Space::allocate_ex`]、[`Space::map_view_ex`]、[`Space::unmap_view_ex`]，真 Windows 的回答在
//! tools/nt-answers/chromium/ph.c（占位题）和 q_vmx.h、q_vmx2.h。

use super::{Arguments, Calls};
use base_nt::process::{self, ThisProcess, PROCESS_VM_OPERATION};
use base_nt::section::{self, Rights};
use base_nt::space::{self, MapView, MapViewMore, Place};
use base_nt::{Host, Memory, Status};

/// 文档「MEM_EXTENDED_PARAMETER_TYPE」：地址要求、哪个 NUMA 节点、属性、映像是哪种机器的
const ADDRESS_REQUIREMENTS: u64 = 1;
const NUMA_NODE: u64 = 2;
const ATTRIBUTE_FLAGS: u64 = 5;
const IMAGE_MACHINE: u64 = 6;
/// 文档「MEM_EXTENDED_PARAMETER」：不许换到盘上的那种属性，要特权
const EXTENDED_PARAMETER_NONPAGED: u64 = 1;
/// 一项多大（64 位）：开头 8 位是哪一种（别的位要是 0，/reserved_bits），后 8 个字节是值或者指针
const PARAMETER: usize = 16;
/// 最多几项：种类一共没几种，每种只能有一次（ext_twice）
const MOST: u32 = 8;

/// 哪个调用在读参数表：各认的种类不一样
#[derive(Clone, Copy, PartialEq, Eq)]
enum For {
    Allocate,
    Map,
    Section,
}

/// 参数表里说的
#[derive(Default)]
struct More {
    place: Place,
    /// 映像要是哪种机器的（IMAGE_FILE_HEADER 的 Machine），0 是没说
    machine: u64,
}

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// 读参数表。有项没给表、给了表没有项（ext_null_one、ext_pointer_zero）、同一种两次、不认识的种类都是参数错；
    /// 这台机器只有 0 号节点（ext_numa_77）；属性只有 0 行（ext_attributes_ec，`NtMapViewOfSectionEx/flags_1`），申请时要不换到盘上的
    /// 答 C00000BB（`NtAllocateVirtualMemoryEx/flags_1`）；建共享内存只认节点（`NtCreateSectionEx/type_*`）。
    fn memory_parameters(&self, at: u64, count: u32, whose: For) -> Result<More, Status> {
        if (at == 0) != (count == 0) || count > MOST {
            return Err(Status::INVALID_PARAMETER);
        }
        let mut more = More::default();
        let mut seen = 0u64;
        for i in 0..u64::from(count) {
            let mut one = [0u8; PARAMETER];
            if !self.memory.read(at + i * PARAMETER as u64, &mut one) {
                return Err(Status::ACCESS_VIOLATION);
            }
            let word = |b: &[u8], from: usize| u64::from_le_bytes(b[from..from + 8].try_into().unwrap_or_default());
            let (kind, value) = (word(&one, 0), word(&one, 8));
            if kind >= 64 || seen & 1 << kind != 0 {
                return Err(Status::INVALID_PARAMETER);
            }
            seen |= 1 << kind;
            match kind {
                ADDRESS_REQUIREMENTS if whose != For::Section => {
                    let mut b = [0u8; 24];
                    if !self.memory.read(value, &mut b) {
                        return Err(Status::ACCESS_VIOLATION);
                    }
                    more.place = Place { lowest: word(&b, 0), highest: word(&b, 8), align: word(&b, 16) };
                }
                NUMA_NODE if value == 0 => {}
                ATTRIBUTE_FLAGS if whose != For::Section && value == 0 => {}
                ATTRIBUTE_FLAGS if whose == For::Allocate && value == EXTENDED_PARAMETER_NONPAGED => {
                    return Err(Status::NOT_SUPPORTED)
                }
                IMAGE_MACHINE if whose == For::Map => more.machine = value,
                _ => return Err(Status::INVALID_PARAMETER),
            }
        }
        Ok(more)
    }

    /// 别的进程替这个进程要内存、映射，没说上限（`asked` 是 0）：这个进程是 32 位的，就放在它的程序够得着的地方，
    /// 64 位的进程来要也一样（tools/nt-answers/limit.c 的 `other_alloc_*`、`other_map*`）。答 ZeroBits。
    /// 进程自己要的不管：那是 64 位那边，32 位那边的由 wow64.dll 带着上限来
    pub(super) fn reach_for_another(asked: u64) -> u64 {
        if asked == 0 && super::abroad::is_for_another() {
            base_nt::wow::zero_bits()
        } else {
            asked
        }
    }

    /// 同 [`Self::reach_for_another`]，上限写在「放在哪的要求」里的（`other_allocex_*`、`other_mapex_*`）。指定了地址的不看要求
    fn place_for_another(base: u64, place: Place) -> Place {
        let Some(most) = base_nt::wow::highest().filter(|_| base == 0 && super::abroad::is_for_another()) else {
            return place;
        };
        Place { highest: if place.highest == 0 { most } else { place.highest.min(most) }, ..place }
    }

    /// 7 个参数：进程、地址放在哪、大小放在哪、做什么、保护、参数表、几项
    pub(super) fn allocate_memory_ex(&self, a: &Arguments) -> Status {
        let place = match self.memory_parameters(a.get(5), a.get(6) as u32, For::Allocate) {
            Ok(more) => more.place,
            Err(status) => return status,
        };
        let what = |base, size| {
            let place = Self::place_for_another(base, place);
            self.space.allocate_ex(base, size, a.get(3) as u32, a.get(4) as u32, place)
        };
        self.change_memory(a, 1, 2, what).err().unwrap_or(Status::SUCCESS)
    }

    /// NtCreateSection 的 7 个参数，再加参数表、几项
    pub(super) fn create_section_ex(&self, a: &Arguments) -> Status {
        match self.memory_parameters(a.get(7), a.get(8) as u32, For::Section) {
            Ok(_) => self.create_section(a),
            Err(status) => status,
        }
    }

    /// 9 个参数：section、进程、地址放在哪、从哪里起放在哪（可以不要）、大小放在哪、种类、保护、参数表、几项
    pub(super) fn map_view_ex(&self, a: &Arguments) -> Status {
        let [base_at, offset_at, size_at] = [2, 3, 4].map(|which| a.get(which));
        let (kind, protect) = (a.get(5) as u32, a.get(6) as u32);
        let map = || {
            let More { place, machine } = self.memory_parameters(a.get(7), a.get(8) as u32, For::Map)?;
            let read = |at| self.memory.read_i64(at).filter(|_| self.memory.can_write(at, 8)).map(|v| v as u64);
            let (Some(base), Some(size)) = (read(base_at), read(size_at)) else { return Err(Status::ACCESS_VIOLATION) };
            let offset = if offset_at == 0 { 0 } else { read(offset_at).ok_or(Status::ACCESS_VIOLATION)? };
            // 两样不能一起，MEM_RESERVE、MEM_LARGE_PAGES 对平常的共享内存也不行（`NtMapViewOfSectionEx/replace_top_down`、`/kind_reserve`、`/kind_large`）
            if ![0, space::MEM_TOP_DOWN, space::MEM_REPLACE_PLACEHOLDER].contains(&kind) {
                return Err(Status::INVALID_PARAMETER);
            }
            process::check_is_this(&self.handles, a.handle(1), PROCESS_VM_OPERATION)?;
            space::check_view_protect(protect)?;
            let section = section::find(&self.handles, a.handle(0), Rights::handle_access(protect))?;
            check_machine(&section, machine)?;
            let top_down = kind == space::MEM_TOP_DOWN;
            let call = MapView { base, zero_bits: 0, commit_size: 0, offset, size, top_down, protect };
            let place = Self::place_for_another(base, place);
            let more = MapViewMore { replace: kind == space::MEM_REPLACE_PLACEHOLDER, place };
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

/// 说了要哪种机器的：映像要正好是那种，不是的 C00000BB（`NtMapViewOfSectionEx/image_machine_*`）；不是映像的不能说（`/machine_x64`）
fn check_machine<S>(section: &section::Section<S>, machine: u64) -> Result<(), Status> {
    const X86: u64 = 0x14c;
    const X64: u64 = 0x8664;
    match section.image() {
        _ if machine == 0 => Ok(()),
        Some(image) if machine == if image.is_64() { X64 } else { X86 } => Ok(()),
        Some(_) => Err(Status::NOT_SUPPORTED),
        None => Err(Status::INVALID_PARAMETER),
    }
}
