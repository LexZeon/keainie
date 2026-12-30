// SPDX-License-Identifier: LGPL-2.1-or-later
//! B149，接口照 CrossOver 26.3.0 的 include/wine/vulkan_driver.h 和 winevulkan 的调用处。
//! winevulkan.so 有两种叫法。一般的调用它自己把句柄换好，直接调实例、设备里的函数。
//! 下表这 55 项收到的还是客户句柄。能派发的，PE 已经留好位置，第二格指回这里。
//! 其余包过的（内存、表面、交换链、信号量、栅栏）句柄就是包装的地址。
//!
//! 安全约定：和 Vulkan 规范「Fundamentals」「Object Lifetime」一样，调用者交来的结构、
//! 数组和句柄要有效，销毁与使用不能并行。所有回调都是 unix 一侧的 C 调用约定。

mod memory;
mod names;
mod quiet;
mod submit;
mod surface;

use memory::*;
use names::*;
use std::ffi::{c_char, CStr, CString};
use std::mem::transmute;
use std::path::Path;
use std::path::PathBuf;
use std::ptr::null;
#[cfg(target_arch = "x86_64")]
use std::sync::Arc;
use std::sync::OnceLock;
use submit::*;
use surface::*;

const VERSION: u32 = 47;
const INIT: i32 = -3;
const ABSENT: i32 = -7;
const NO_MEMORY: i32 = -1;
type Lookup = unsafe extern "C" fn(usize, *const c_char) -> usize;

struct Runtime {
    path: PathBuf,
    narrow: bool,
    size: Box<dyn Fn(u32) -> Option<[u32; 2]> + Send + Sync>,
    low: Box<dyn Fn(u64, u64) -> Option<u64> + Send + Sync>,
    release: Box<dyn Fn(u64) + Send + Sync>,
}

static RUNTIME: OnceLock<Runtime> = OnceLock::new();

#[cfg(target_arch = "x86_64")]
pub(crate) fn prepare<H, P>(system: &Path, narrow: bool, calls: &Arc<crate::calls::Calls<H, P>>)
where
    H: base_nt::Host<File = crate::files::MacFile> + 'static,
    P: base_nt::process::ThisProcess + 'static,
    crate::calls::Calls<H, P>: Send + Sync,
{
    use base_nt::space::{Place, MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_READWRITE};
    let Some(path) = library(system) else { return };
    let windows = Arc::downgrade(calls);
    let pages = windows.clone();
    let free = windows.clone();
    let _ = RUNTIME.set(Runtime {
        path,
        narrow,
        size: Box::new(move |hwnd| {
            let r = windows.upgrade()?.client_size(hwnd.into())?;
            Some([r.width().max(0) as u32, r.height().max(0) as u32])
        }),
        // VirtualAlloc2 的地址要求：底座已经占着低地址，得在同一份地址簿里划。
        low: Box::new(move |size, align| {
            let place = Place { lowest: 0, highest: 0xffff_ffff, align: align.max(65536) };
            Some(
                pages
                    .upgrade()?
                    .space
                    .allocate_ex(0, size, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE, place)
                    .ok()?
                    .start,
            )
        }),
        release: Box::new(move |at| {
            if let Some(calls) = free.upgrade() {
                let _ = calls.space.free(at, 0, MEM_RELEASE);
            }
        }),
    });
}

#[cfg(any(test, target_arch = "x86_64"))]
fn library(system: &Path) -> Option<PathBuf> {
    Some(system.parent()?.parent()?.join("keainie/libvulkan_kosmickrisp.dylib"))
}

#[repr(C)]
struct Table {
    host: u32,
    client: u32,
    functions: [usize; 55],
}
struct Driver {
    table: Table,
    instance: Lookup,
    device: OnceLock<Lookup>,
}
static ICD: OnceLock<Option<Driver>> = OnceLock::new();

pub(crate) fn driver(version: u32) -> usize {
    if version != VERSION {
        return 0;
    }
    if ICD.get().is_none() {
        let Some(runtime) = RUNTIME.get() else { return 0 };
        // LoaderDriverInterface.md 的两个入口。和 late! 一样按需装，
        // 库、依赖或入口可能缺席，不能用 late::find 的断言。
        // 调 ICD 时不占初始化锁，公布的表终身不换。
        let loaded = unsafe { load(&runtime.path) };
        let missing = loaded.is_none();
        if ICD.set(loaded).is_ok() && missing {
            diagnostic!("底座的 Vulkan：用不了 {}，不给驱动表", runtime.path.display());
        }
    }
    ICD.get().and_then(Option::as_ref).map_or(0, |d| (&raw const d.table) as usize)
}

unsafe fn load(path: &Path) -> Option<Driver> {
    let path = CString::new(path.as_os_str().as_encoded_bytes()).ok()?;
    let lib = libc::dlopen(path.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL | libc::RTLD_FIRST);
    if lib.is_null() {
        return None;
    }
    let negotiate = libc::dlsym(lib, c"vk_icdNegotiateLoaderICDInterfaceVersion".as_ptr());
    let get = libc::dlsym(lib, c"vk_icdGetInstanceProcAddr".as_ptr());
    if negotiate.is_null() || get.is_null() {
        return None;
    }
    let mut version = 7;
    if transmute::<*mut libc::c_void, unsafe extern "C" fn(*mut u32) -> i32>(negotiate)(&mut version) != 0
        || !(2..=7).contains(&version)
    {
        return None;
    }
    let instance = transmute::<*mut libc::c_void, Lookup>(get);
    let list = instance(0, c"vkEnumerateInstanceExtensionProperties".as_ptr());
    if list == 0 || instance(0, c"vkCreateInstance".as_ptr()) == 0 {
        return None;
    }
    let list = transmute::<usize, unsafe extern "C" fn(usize, *mut u32, *mut Extension) -> i32>(list);
    let extensions = enumerate(|n, p| list(0, n, p)).ok()?;
    let (host, client) = instance_bits(&extensions);
    Some(Driver { instance, device: OnceLock::new(), table: Table { host, client, functions: functions() } })
}

// 第 47 版 vulkan_funcs 的顺序。Win32 共享的 6 项即使被直接叫也报 VK_ERROR_EXTENSION_NOT_PRESENT。
fn functions() -> [usize; 55] {
    macro_rules! slots { ($($f:ident),*) => {[$($f as *const () as usize),*]} }
    slots!(
        acquire2,
        acquire,
        allocate,
        create_buffer,
        create_device,
        create_fence,
        create_image,
        create_instance,
        create_semaphore,
        create_swapchain,
        create_surface,
        destroy_device,
        destroy_fence,
        destroy_instance,
        destroy_semaphore,
        destroy_surface,
        destroy_swapchain,
        free_memory,
        buffer_requirements,
        buffer_requirements_khr,
        image_requirements,
        device_proc,
        get_queue,
        get_queue2,
        external,
        instance_proc,
        external,
        external_properties,
        no_external,
        no_external,
        no_external,
        no_external,
        no_external,
        no_external,
        image_properties,
        image_properties_khr,
        rectangles,
        properties,
        properties_khr,
        capabilities2,
        capabilities,
        formats2,
        formats,
        presentation,
        external,
        import,
        import,
        map,
        map2,
        present,
        submit,
        submit2,
        submit2_khr,
        unmap,
        unmap2
    )
}
extern "C" fn external(_: usize, _: usize, _: usize) -> i32 {
    ABSENT
}
extern "C" fn external_properties(_: usize, _: u32, _: usize, _: usize) -> i32 {
    ABSENT
}
extern "C" fn import(_: usize, _: usize) -> i32 {
    ABSENT
}
// VkExternal{Buffer,Fence,Semaphore}Properties 在 sType/pNext 后面都是三个 32 位的掩码。
unsafe extern "C" fn no_external(_: usize, _: usize, out: *mut Header) {
    out.add(1).cast::<u32>().write_bytes(0, 3)
}

unsafe extern "C" fn instance_proc(instance: usize, name: *const c_char) -> usize {
    quiet::known(name)
        .or_else(|| ICD.get().and_then(Option::as_ref).map(|icd| (icd.instance)(instance, name)))
        .unwrap_or_default()
}
unsafe extern "C" fn device_proc(device: usize, name: *const c_char) -> usize {
    quiet::known(name).or_else(|| Some(ICD.get()?.as_ref()?.device.get()?(device, name))).unwrap_or_default()
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Header {
    kind: u32,
    next: *const Header,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Extension {
    name: [u8; 256],
    version: u32,
}
impl Default for Extension {
    fn default() -> Self {
        Self { name: [0; 256], version: 0 }
    }
}
impl Extension {
    fn name(&self) -> &[u8] {
        self.name.split(|&c| c == 0).next().unwrap_or_default()
    }
}

// Vulkan 的两次枚举。中途变多了（VK_INCOMPLETE），重新问数目。
fn enumerate<T: Default + Copy>(mut ask: impl FnMut(*mut u32, *mut T) -> i32) -> Result<Vec<T>, i32> {
    for _ in 0..4 {
        let mut count = 0;
        let status = ask(&mut count, std::ptr::null_mut());
        if status != 0 {
            return Err(status);
        }
        let mut all = Vec::new();
        if count == 0 {
            return Ok(all);
        }
        let room = count;
        all.try_reserve_exact(room as usize).map_err(|_| NO_MEMORY)?;
        all.resize(room as usize, T::default());
        let status = ask(&mut count, all.as_mut_ptr());
        if status == 5 {
            continue;
        }
        if status != 0 {
            return Err(status);
        }
        if count > room {
            return Err(INIT);
        }
        all.truncate(count as usize);
        return Ok(all);
    }
    Err(INIT)
}

fn bits<const N: usize>(names: &[&[u8]], exts: &[Extension]) -> [u32; N] {
    let mut mask = [0; N];
    for e in exts {
        if let Some(i) = names.iter().position(|&name| name == e.name()) {
            if let Some(word) = mask.get_mut(i / 32) {
                *word |= 1 << (i % 32);
            }
        }
    }
    mask
}
fn instance_bits(exts: &[Extension]) -> (u32, u32) {
    let [host] = bits(INSTANCE_EXTS, exts);
    // loader.c 会另加 win32_surface。两个调试扩展（头两位）在 Windows 上由装载器自己带着，
    // 驱动没有也总在（Khronos「LoaderInterfaceArchitecture」），程序不查就叫；这边由 [`quiet`] 答。
    const WIN32: u32 = 1 << 16;
    const METAL: u32 = 1 << 18;
    let mut client = host & ((1 << INSTANCE_CLIENT) - 1) & !WIN32 | 3;
    if host & METAL != 0 {
        client |= WIN32;
    }
    (host, client)
}
type DeviceBits = [u32; 12];
fn device_bits(exts: &[Extension]) -> DeviceBits {
    let mut mask = bits::<12>(&DEVICE_EXTS[..DEVICE_CLIENT], exts);
    for (i, name) in DEVICE_EXTS.iter().enumerate() {
        if name.ends_with(b"_win32") || name.ends_with(b"_win32_keyed_mutex") {
            mask[i / 32] &= !(1 << (i % 32))
        }
    }
    mask
}

// vulkan_client_object 和 vulkan_object。rb_entry 留四格，调试扩展没开，不维护反查树。
#[repr(C)]
struct Client {
    magic: u64,
    unix: usize,
}
#[repr(C)]
struct Object {
    host: usize,
    client: usize,
    entry: [usize; 4],
}
impl Object {
    fn new(host: usize, client: usize) -> Self {
        Self { host, client, entry: [0; 4] }
    }
}
unsafe fn from_client<T>(client: usize) -> *mut T {
    (*(client as *const Client)).unix as *mut T
}
unsafe fn host(handle: usize) -> usize {
    if handle == 0 {
        0
    } else {
        (*(handle as *const Object)).host
    }
}
unsafe fn wrap(host: usize) -> usize {
    let p = Box::into_raw(Box::new(Object::new(host, 0)));
    (*p).client = p as usize;
    p as usize
}
#[repr(C)]
struct ClientInstance {
    obj: Client,
    extensions: u32,
    count: u32,
}
#[repr(C)]
struct ClientPhysical {
    obj: Client,
    extensions: DeviceBits,
}
#[repr(C)]
struct Instance {
    obj: Object,
    extensions: u32,
    f: InstanceFns,
    insert: extern "C" fn(usize, usize),
    remove: extern "C" fn(usize, usize),
    lookup: extern "C" fn(usize, usize) -> usize,
    physical: *mut Physical,
    count: u32,
    owned: Vec<Physical>,
}
extern "C" fn ignore(_: usize, _: usize) {}
extern "C" fn unknown(_: usize, _: usize) -> usize {
    0
}
#[repr(C)]
struct Physical {
    obj: Object,
    instance: *const Instance,
    extensions: DeviceBits,
    // VkPhysicalDeviceMemoryProperties：32 个类型和 16 个堆。
    memory: [u64; 65],
    external_align: u32,
    placed_align: u32,
}
#[repr(C)]
#[derive(Clone, Copy)]
struct InstanceInfo {
    header: Header,
    flags: u32,
    app: usize,
    layers: u32,
    layer_names: usize,
    count: u32,
    names: *const *const c_char,
}

unsafe fn extension_names<'a>(count: u32, names: *const *const c_char) -> &'a [*const c_char] {
    if count == 0 {
        &[]
    } else {
        std::slice::from_raw_parts(names, count as usize)
    }
}
unsafe extern "C" fn create_instance(info: *const InstanceInfo, _: usize, out: *const *mut ClientInstance) -> i32 {
    let Some(icd) = ICD.get().and_then(Option::as_ref) else { return INIT };
    let mut info = *info;
    if info.layers != 0 {
        return -6;
    }
    let names: Vec<_> = extension_names(info.count, info.names)
        .iter()
        .filter(|&&name| !matches!(CStr::from_ptr(name).to_bytes(), b"VK_EXT_debug_utils" | b"VK_EXT_debug_report"))
        .map(
            |&name| {
                if CStr::from_ptr(name) == c"VK_KHR_win32_surface" {
                    c"VK_EXT_metal_surface".as_ptr()
                } else {
                    name
                }
            },
        )
        .collect();
    info.names = names.as_ptr();
    info.count = names.len() as u32;
    // 建实例时就挂上的调试回调也摘掉：那是 winevulkan 自己抄出来的一份，不是程序的。
    let mut link: *mut usize = std::ptr::from_mut(&mut info.header.next).cast();
    while let Some(next) = (*link as *mut Header).as_mut() {
        if matches!(next.kind, 1_000_128_004 | 1_000_011_000) {
            *link = next.next as usize;
        } else {
            link = std::ptr::from_mut(&mut next.next).cast();
        }
    }
    let mut raw = 0;
    let create = (icd.instance)(0, c"vkCreateInstance".as_ptr());
    if create == 0 {
        return INIT;
    }
    let status =
        transmute::<usize, unsafe extern "C" fn(&InstanceInfo, usize, &mut usize) -> i32>(create)(&info, 0, &mut raw);
    if status != 0 {
        return status;
    }
    let client = *out;
    let mut f = InstanceFns::load(raw, icd.instance);
    quiet::instance(&mut f);
    let instance = Box::into_raw(Box::new(Instance {
        obj: Object::new(raw, client as usize),
        extensions: (*client).extensions,
        f,
        insert: ignore,
        remove: ignore,
        lookup: unknown,
        physical: std::ptr::null_mut(),
        count: 0,
        owned: Vec::new(),
    }));
    if let Err(status) = discover(icd, instance, client) {
        let instance = Box::from_raw(instance);
        destroy(raw, instance.f.vkDestroyInstance);
        return status;
    }
    (*client).obj.unix = instance as usize;
    0
}

unsafe fn discover(icd: &Driver, ptr: *mut Instance, client: *mut ClientInstance) -> Result<(), i32> {
    let i = &mut *ptr;
    let raw = i.obj.host;
    let gdpa = (icd.instance)(raw, c"vkGetDeviceProcAddr".as_ptr());
    if gdpa == 0
        || i.f.vkEnumeratePhysicalDevices == 0
        || i.f.vkEnumerateDeviceExtensionProperties == 0
        || i.f.vkGetPhysicalDeviceMemoryProperties == 0
    {
        return Err(INIT);
    }
    let _ = icd.device.set(transmute::<usize, Lookup>(gdpa));
    let list =
        transmute::<usize, unsafe extern "C" fn(usize, *mut u32, *mut usize) -> i32>(i.f.vkEnumeratePhysicalDevices);
    let devices = enumerate(|n, p| list(raw, n, p))?;
    let room = (*client).count;
    (*client).count = devices.len() as u32;
    if (*client).count > room {
        return Err(-1_000_069_000);
    }
    let extensions = transmute::<usize, unsafe extern "C" fn(usize, usize, *mut u32, *mut Extension) -> i32>(
        i.f.vkEnumerateDeviceExtensionProperties,
    );
    let memory = transmute::<usize, unsafe extern "C" fn(usize, *mut u64)>(i.f.vkGetPhysicalDeviceMemoryProperties);
    i.owned.try_reserve_exact(devices.len()).map_err(|_| NO_MEMORY)?;
    for (index, raw) in devices.into_iter().enumerate() {
        let pe = client.add(1).cast::<ClientPhysical>().add(index);
        let exts = enumerate(|n, p| extensions(raw, 0, n, p))?;
        let align = placed_alignment(&i.f, raw, &exts);
        let mut gpu = Physical {
            obj: Object::new(raw, pe as usize),
            instance: ptr,
            extensions: bits(DEVICE_EXTS, &exts),
            memory: [0; 65],
            external_align: 0,
            placed_align: align,
        };
        memory(raw, gpu.memory.as_mut_ptr());
        (*pe).extensions = device_bits(&exts);
        i.owned.push(gpu);
    }
    i.physical = i.owned.as_mut_ptr();
    i.count = i.owned.len() as u32;
    for gpu in &mut i.owned {
        (*(gpu.obj.client as *mut Client)).unix = std::ptr::from_mut(gpu) as usize;
    }
    Ok(())
}

unsafe fn destroy(raw: usize, at: usize) {
    if at != 0 {
        transmute::<usize, unsafe extern "C" fn(usize, usize)>(at)(raw, 0)
    }
}
unsafe extern "C" fn destroy_instance(client: usize, _: usize) {
    if client != 0 {
        let i = Box::from_raw(from_client::<Instance>(client));
        destroy(i.obj.host, i.f.vkDestroyInstance);
    }
}

// 表里的地址只有查到且签名相符才能调。可选扩展没给时不跳空地址。
macro_rules! proc_at {
    ($at:expr, ($($arg:ty),*) -> $result:ty, $fail:expr) => {{
        let at = $at;
        if at == 0 {
            let failure = $fail;
            return failure;
        }
        transmute::<usize, unsafe extern "C" fn($($arg),*) -> $result>(at)
    }};
}
use proc_at;

#[repr(C)]
#[derive(Clone, Copy)]
struct DeviceInfo {
    header: Header,
    flags: u32,
    count: u32,
    queues: *const QueueCreate,
    layers: u32,
    layer_names: usize,
    extension_count: u32,
    names: *const *const c_char,
    features: usize,
}
#[repr(C)]
struct QueueCreate {
    header: Header,
    flags: u32,
    family: u32,
    count: u32,
    priorities: usize,
}
#[repr(C)]
struct QueueInfo {
    header: Header,
    flags: u32,
    family: u32,
    index: u32,
}
#[repr(C)]
struct Queue {
    obj: Object,
    device: *const Device,
    info: QueueInfo,
}
#[repr(C)]
struct Device {
    obj: Object,
    physical: *const Physical,
    extensions: DeviceBits,
    f: DeviceFns,
    count: usize,
    // Wine 的柔性数组，在同一块内存的末尾。
    queues: [Queue; 0],
}

unsafe extern "C" fn create_device(
    gpu: usize,
    info: *const DeviceInfo,
    _: usize,
    out: *const *mut ClientPhysical,
) -> i32 {
    let gpu = &*from_client::<Physical>(gpu);
    let Some(get) = ICD.get().and_then(Option::as_ref).and_then(|d| d.device.get()) else { return INIT };
    let mut info = *info;
    info.layers = 0;
    info.layer_names = 0;
    let mut names = extension_names(info.extension_count, info.names).to_vec();
    let placed = PlacedFeatures::enabled(info.header.next);
    if gpu.placed_align != 0 {
        for name in [c"VK_EXT_map_memory_placed", c"VK_KHR_map_memory2"] {
            if !names.iter().any(|&p| CStr::from_ptr(p) == name) {
                names.push(name.as_ptr())
            }
        }
        info.header.next = &placed.header;
    }
    info.names = names.as_ptr();
    info.extension_count = names.len() as u32;
    let mut total = 0usize;
    for n in 0..info.count as usize {
        total = total.saturating_add((*info.queues.add(n)).count as usize)
    }
    let Some(bytes) = total.checked_mul(size_of::<Queue>()).and_then(|n| n.checked_add(size_of::<Device>())) else {
        return NO_MEMORY;
    };
    let create = proc_at!((*gpu.instance).f.vkCreateDevice, (usize, &DeviceInfo, usize, &mut usize) -> i32, ABSENT);
    let mut raw = 0;
    let result = create(gpu.obj.host, &info, 0, &mut raw);
    if result != 0 {
        return result;
    }
    let mut f = DeviceFns::load(raw, *get);
    quiet::device(&mut f);
    let client = *out;
    let device = libc::calloc(1, bytes).cast::<Device>();
    if device.is_null() {
        destroy(raw, f.vkDestroyDevice);
        return NO_MEMORY;
    }
    device.write(Device {
        obj: Object::new(raw, client as usize),
        physical: gpu,
        extensions: (*client).extensions,
        f,
        count: total,
        queues: [],
    });
    if let Err(e) = init_queues(device, &info, client.add(1).cast()) {
        destroy(raw, (*device).f.vkDestroyDevice);
        libc::free(device.cast());
        return e;
    }
    (*client).obj.unix = device as usize;
    0
}

unsafe fn init_queues(ptr: *mut Device, info: &DeviceInfo, clients: *mut Client) -> Result<(), i32> {
    let mut pos = 0;
    let queues = ptr.add(1).cast::<Queue>();
    let device = &*ptr;
    for n in 0..info.count as usize {
        let group = &*info.queues.add(n);
        for index in 0..group.count {
            let desc = QueueInfo {
                header: Header { kind: 1000145003, next: null() },
                flags: group.flags,
                family: group.family,
                index,
            };
            let mut raw = 0;
            if group.flags == 0 {
                proc_at!(device.f.vkGetDeviceQueue, (usize, u32, u32, &mut usize) -> (), Err(INIT))(
                    device.obj.host,
                    group.family,
                    index,
                    &mut raw,
                )
            } else {
                proc_at!(device.f.vkGetDeviceQueue2, (usize, &QueueInfo, &mut usize) -> (), Err(INIT))(
                    device.obj.host,
                    &desc,
                    &mut raw,
                )
            }
            let client = clients.add(pos);
            let queue = queues.add(pos);
            queue.write(Queue { obj: Object::new(raw, client as usize), device, info: desc });
            (*client).unix = queue as usize;
            pos += 1;
        }
    }
    Ok(())
}

unsafe extern "C" fn destroy_device(client: usize, _: usize) {
    if client != 0 {
        let d = from_client::<Device>(client);
        destroy((*d).obj.host, (*d).f.vkDestroyDevice);
        libc::free(d.cast());
    }
}

unsafe extern "C" fn get_queue(client: usize, family: u32, index: u32, out: *mut usize) {
    get_queue2(client, &QueueInfo { header: Header { kind: 1000145003, next: null() }, flags: 0, family, index }, out)
}
unsafe extern "C" fn get_queue2(client: usize, info: &QueueInfo, out: *mut usize) {
    let d = from_client::<Device>(client);
    let queues = std::slice::from_raw_parts(d.add(1).cast::<Queue>(), (*d).count);
    let found = queues
        .iter()
        .find(|q| q.info.flags == info.flags && q.info.family == info.family && q.info.index == info.index);
    out.write_unaligned(found.map_or(0, |q| q.obj.client));
}

// VkBuffer、VkImage 直接给程序；信号量和栅栏还得让 winevulkan 的其他调用能从第一格读到宿主句柄。
macro_rules! create {
    ($name:ident, $function:ident, $wrapped:expr) => {
        unsafe extern "C" fn $name(client: usize, info: usize, _: usize, out: *mut usize) -> i32 {
            let d = &*from_client::<Device>(client);
            let mut raw = 0;
            let status = proc_at!(d.f.$function, (usize, usize, usize, &mut usize) -> i32, ABSENT)(d.obj.host, info, 0, &mut raw);
            if status == 0 { out.write_unaligned(if $wrapped { wrap(raw) } else { raw }) }
            status
        }
    }
}
create!(create_buffer, vkCreateBuffer, false);
create!(create_image, vkCreateImage, false);
create!(create_fence, vkCreateFence, true);
create!(create_semaphore, vkCreateSemaphore, true);

macro_rules! remove {
    ($name:ident, $function:ident) => {
        unsafe extern "C" fn $name(client: usize, handle: usize, _: usize) {
            if handle == 0 { return }
            let d = &*from_client::<Device>(client);
            let obj = Box::from_raw(handle as *mut Object);
            proc_at!(d.f.$function, (usize, usize, usize) -> (), ())(d.obj.host, obj.host, 0)
        }
    }
}
remove!(destroy_swapchain, vkDestroySwapchainKHR);
remove!(destroy_fence, vkDestroyFence);
remove!(destroy_semaphore, vkDestroySemaphore);

macro_rules! requirements {
    ($name:ident, $function:ident) => {
        unsafe extern "C" fn $name(client: usize, info: usize, out: usize) {
            let d = &*from_client::<Device>(client);
            proc_at!(d.f.$function, (usize, usize, usize) -> (), ())(d.obj.host, info, out)
        }
    }
}
requirements!(buffer_requirements, vkGetDeviceBufferMemoryRequirements);
requirements!(buffer_requirements_khr, vkGetDeviceBufferMemoryRequirementsKHR);
requirements!(image_requirements, vkGetDeviceImageMemoryRequirements);

macro_rules! query {
    ($name:ident, $function:ident, $answer:ty, $fail:expr, $($arg:ident),*) => {
        unsafe extern "C" fn $name(client: usize, $($arg: usize),*) -> $answer {
            let p = &*from_client::<Physical>(client);
            let at = (*p.instance).f.$function;
            proc_at!(at, (usize, $(query!(@ty $arg)),*) -> $answer, $fail)(p.obj.host, $($arg),*)
        }
    };
    (@ty $arg:ident) => { usize };
}
query!(image_properties, vkGetPhysicalDeviceImageFormatProperties2, i32, ABSENT, info, out);
query!(image_properties_khr, vkGetPhysicalDeviceImageFormatProperties2KHR, i32, ABSENT, info, out);
query!(properties, vkGetPhysicalDeviceProperties2, (), (), out);
query!(properties_khr, vkGetPhysicalDeviceProperties2KHR, (), (), out);

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::offset_of;

    #[test]
    fn only_the_runtime_driver_and_version_47() {
        let system = Path::new("rt/lib/wine/x86_64-windows");
        assert_eq!(library(system).as_deref(), Some(Path::new("rt/lib/keainie/libvulkan_kosmickrisp.dylib")));
        assert_eq!(driver(VERSION + 1), 0);
        assert!(unsafe { load(Path::new("absent-b149/no-icd.dylib")) }.is_none());
    }

    #[test]
    fn wine_reads_these_slots() {
        assert_eq!((size_of::<Table>(), offset_of!(Table, functions)), (448, 8));
        assert_eq!((size_of::<ClientInstance>(), size_of::<ClientPhysical>()), (24, 64));
        assert_eq!((size_of::<InstanceFns>(), size_of::<DeviceFns>()), (78 * 8, 606 * 8));
        assert_eq!((offset_of!(Instance, f), offset_of!(Instance, physical)), (56, 704));
        assert_eq!((offset_of!(Device, f), offset_of!(Device, queues)), (104, 4960));
        assert_eq!((size_of::<Physical>(), size_of::<Queue>()), (632, 88));
        let table = functions();
        assert!(table.iter().all(|&at| at != 0));
        assert_eq!(table[25], instance_proc as *const () as usize);
        assert_eq!(table[50], submit as *const () as usize);
    }

    fn ext(name: &[u8]) -> Extension {
        let mut e = Extension { name: [0; 256], version: 1 };
        e.name[..name.len()].copy_from_slice(name);
        e
    }

    #[test]
    fn metal_is_only_on_the_host_and_shared_handles_are_not_offered() {
        let (host, client) = instance_bits(&[ext(b"VK_EXT_metal_surface"), ext(b"VK_KHR_surface")]);
        assert_eq!((host, client), ((1 << 18) | (1 << 14), (1 << 16) | (1 << 14) | 3));
        assert_eq!(instance_bits(&[ext(b"VK_KHR_surface")]).1, 1 << 14 | 3);
        let flags = device_bits(&[
            ext(b"VK_KHR_external_memory_win32"),
            ext(b"VK_KHR_external_fence_win32"),
            ext(b"VK_KHR_external_semaphore_win32"),
            ext(b"VK_KHR_win32_keyed_mutex"),
            ext(b"VK_EXT_map_memory_placed"),
            ext(b"VK_KHR_swapchain"),
        ]);
        assert_eq!(flags.iter().map(|w| w.count_ones()).sum::<u32>(), 1);
        assert_eq!(flags, device_bits(&[ext(b"VK_KHR_swapchain")]));
        assert_eq!((external(0, 0, 0), import(0, 0), external_properties(0, 0, 0, 0)), (-7, -7, -7));
    }

    #[test]
    fn changing_count_retries_without_publishing_a_partial_list() {
        let mut tries = 0;
        let result = enumerate(|n, p: *mut usize| {
            if p.is_null() {
                unsafe { *n = 1 };
                return 0;
            }
            tries += 1;
            if tries == 1 {
                return 5;
            }
            unsafe { p.write(42) }
            0
        });
        assert_eq!(result, Ok(vec![42]));
        assert_eq!(tries, 2);
    }
}
