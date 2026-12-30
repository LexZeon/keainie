// SPDX-License-Identifier: LGPL-2.1-or-later
//! 别的 dll 的 unix 库（ADR 0235）。
//!
//! Wine 的 dll 有些事要在 Mac 那一侧做，就带着自己的 unix 库（`<处理器>-unix/<名字>.so`）。dll 拿自己映像的开头问
//! `NtQueryVirtualMemory` 的 1000 类（Wine 叫 MemoryWineUnixFuncs），答案是 unix 库里 `__wine_unix_call_funcs` 这张表的地址；
//! 以后带着这个数、一个编号、一个参数块调 `__wine_unix_call_dispatcher`，就是调表里那一项（`NTSTATUS (*)(void *)`，
//! 普通的 C 调用约定）。接口照 Wine 读（CrossOver 26.3.0 的 dlls/ntdll/unix/virtual.c、loader.c 的 get_builtin_unix_funcs、
//! find_builtin_dll，include/wine/unixlib.h，LGPL-2.1-or-later），没有抄实现。
//!
//! 底座的做法：
//! - 映像的文件在 `<处理器>-windows` 文件夹里、旁边的 `<处理器>-unix` 里有同名（扩展名换成 `.so`）的，才算有 unix 库，
//!   和 Wine 装自己的 dll 时找的地方一样；
//! - 运行时里底座顶替了的那几个（[`REPLACED`]：Wine 的内核、窗口、Mac 驱动 unix 那一半）不装也不试：
//!   以前每个开窗口的程序都试一次 `win32u.so`，装到一半缺函数失败，白花 20 毫秒。运行时里别的（声音驱动这些）和别人的一样装（ADR 0263）；
//! - 装以前先看它要装哪些库：只许系统的（`/usr/lib/`、`/System/Library/`）和底座的替身（[`STAND_INS`]）。
//!   Wine 的 unix 库要的别的东西底座还没有，硬装会把 Wine 自己 unix 那一半的库带进来；
//! - 再看它从替身拿哪些函数（符号表里的导入），替身都有才装：一次说出缺的全部，不用装到一半才发现（ADR 0263）；
//! - 替身在第一次有 unix 库点名时装上（build.rs 编的，源码在 `unix/`）：unix 库里写着要的名字，macOS 看到同名的已经在了就用它；
//!   替身 ntdll.so 的系统调用成批过桥：名单在 `unix/ntdll_calls.rs`，替身和这里都 include! 它，编号就是次序；
//! - 表有多长没地方写：从头数到第一项既不是空的、也不指向这个库自己的代码为止，编号超出的不调；
//!   表里空着的（DXMT 的表中间有一项是 NULL）也不调。两种都答 STATUS_NOT_IMPLEMENTED，Wine 照调，会崩。
//!
//! 装上的不再卸下，Wine 也一样。

use base_nt::Status;
use std::collections::HashMap;
use std::ffi::{c_char, c_void, CStr, CString};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, PoisonError, RwLock};

/// 底座的替身，install name 和 Wine 的一样
const STAND_INS: [(&str, &str); 3] =
    [("winemac.so", "@rpath/winemac.so"), ("ntdll.so", "@rpath/ntdll.so"), ("win32u.so", "@rpath/win32u.so")];

/// 运行时里底座顶替了的 unix 库：Wine 的内核、窗口、Mac 驱动在 Mac 那一侧的那一半。装进来就是两套并存
pub const REPLACED: [&str; 3] = ["ntdll.so", "win32u.so", "winemac.so"];

macro_rules! ntdll_calls {
    ($($name:ident($($argument:ident: $kind:ty),*) -> $answer:ty;)*) => {
        /// 替身 ntdll.so 转给底座的函数，次序就是编号（名单在 `unix/ntdll_calls.rs`，替身也照它展开）
        pub const STAND_IN_CALLS: &[&str] = &[$(stringify!($name)),*];
    };
}

include!("../unix/ntdll_calls.rs");

macro_rules! win32u_calls {
    ($($name:ident($($argument:ident: $kind:ty),*) -> $answer:ty;)*) => {
        /// 替身 win32u.so 转给底座的函数，编号接在 [`STAND_IN_CALLS`] 后面（名单在 `unix/win32u_calls.rs`）
        pub const WINDOW_CALLS: &[&str] = &[$(stringify!($name)),*];
    };
}

include!("../unix/win32u_calls.rs");

/// 表里一项：Wine 的 `unixlib_entry_t`
type Entry = extern "C" fn(*mut c_void) -> u32;

/// ws2_32 的 `enum ws_unix_funcs` 里 gethostname 是第几个（Wine 的 dlls/ws2_32/ws2_32_private.h）
const HOST_NAME: u32 = 3;

/// 照 ws2_32 的 `gethostname_params`（放在哪、有多大）写电脑名。放不下答 WSAEFAULT（文档「gethostname」）
///
/// # Safety
/// `args` 指着这样一个参数块
unsafe fn put_host_name(args: u64, name: &str) -> u32 {
    const WSAEFAULT: u32 = 10014;
    #[repr(C)]
    struct Params {
        name: *mut u8,
        size: u32,
    }
    let params = (args as *const Params).read_unaligned();
    if name.len() >= params.size as usize {
        return WSAEFAULT;
    }
    std::ptr::copy_nonoverlapping(name.as_ptr(), params.name, name.len());
    params.name.add(name.len()).write(0);
    0
}

/// 这个进程装上的 unix 库。
#[derive(Default)]
pub struct Libraries {
    /// 按 `.so` 的路径记：问过的不再装，答案一样
    /// 和要哪张表（32 位的 dll 用收 32 位参数块的那张）
    asked: Mutex<HashMap<(PathBuf, bool), Result<u64, Status>>>,
    /// 给出去的表和它有几项。unix 调用每次都要查，先查这里
    tables: RwLock<Vec<(u64, usize)>>,
    /// 这个环境的电脑名（[`Libraries::set_host_name`]），和运行时的 ws2_32 那张表
    host_name: OnceLock<String>,
    sockets: OnceLock<u64>,
    /// 同上，收 32 位参数块的那张
    narrow_sockets: OnceLock<u64>,
    /// 运行时自己的 unix 库在哪个文件夹：不装
    runtime: OnceLock<PathBuf>,
}

impl Libraries {
    /// 运行时放 PE dll 的文件夹：旁边的 unix 库不装。只记第一次给的。
    /// 映像的路径是 F_GETPATH 问出来的真路径（符号链接都解开了），这里也解开再比。解开的是要比的 unix 文件夹：
    /// 放 dll 的那个这时可能还没有，解不开，以前就照原样记，路径里有符号链接时就认不出（CI 上 unix_libraries 一直没过）
    pub fn set_runtime_folder(&self, system: &Path) {
        if let Some(unix) = beside(&system.join("x")).and_then(|so| so.parent().map(real)) {
            let _ = self.runtime.set(unix);
        }
    }

    /// `gethostname` 答什么：运行时的 ws2_32.so 问的是 Mac 的名字，程序看到的电脑名（环境变量、登记项）是每个环境自己的，
    /// 两边不一样，而且 Mac 的名字里常有用户的名字，不给程序看。只记第一次给的
    pub fn set_host_name(&self, name: &str) {
        let _ = self.host_name.set(name.to_string());
    }

    /// 1000、1001 类：映像的文件在 Mac 上的 `image`，答它的 unix 库的表在哪。`narrow`：32 位的 dll 要的，
    /// 是同一个 `.so` 里另一张表 `__wine_unix_call_wow64_funcs`（include/wine/unixlib.h）
    pub fn functions_of(&self, image: &Path, narrow: bool) -> Result<u64, Status> {
        let so = beside(image).ok_or(Status::DLL_NOT_FOUND)?;
        let replaced = so.file_name().is_some_and(|name| REPLACED.iter().any(|r| name == *r));
        if replaced && self.runtime.get().is_some_and(|runtime| so.parent() == Some(runtime.as_path())) {
            return Err(Status::DLL_NOT_FOUND);
        }
        self.lookup(so, narrow, |path| self.load(path, narrow))
    }

    fn lookup(
        &self,
        so: PathBuf,
        narrow: bool,
        load: impl FnOnce(&Path) -> Result<u64, Status>,
    ) -> Result<u64, Status> {
        let asked = || self.asked.lock().unwrap_or_else(PoisonError::into_inner);
        let key = (so, narrow);
        if let Some(answer) = asked().get(&key) {
            return *answer;
        }
        // Apple dlopen(3)、ADR 0373。装库会跑初始化，也可能等主线程。两处都能再来查库。
        // 不拿查询锁等它们。并发问同一份时，先交回来的答案为准。
        let answer = load(&key.0);
        *asked().entry(key).or_insert(answer)
    }

    fn load(&self, so: &Path, narrow: bool) -> Result<u64, Status> {
        // 和 Wine 一样：打不开就是没有
        if !so.is_file() {
            return Err(Status::DLL_NOT_FOUND);
        }
        let refuse = |why: String| {
            diagnostic!("底座：不装 unix 库 {}：{why}", so.display());
            Status::DLL_NOT_FOUND
        };
        let needs = needs(so).map_err(refuse)?;
        if let Some(other) = needs.libraries.iter().find(|name| !allowed(name)) {
            return Err(refuse(format!("它要 {other}，底座还没有")));
        }
        let stand_ins = stand_ins(&needs).map_err(refuse)?;
        let missing = missing(&needs, &stand_ins);
        if !missing.is_empty() {
            return Err(refuse(format!("它要替身里还没有的 {}", missing.join("、"))));
        }
        let path = CString::new(so.as_os_str().as_bytes()).map_err(|_| Status::DLL_NOT_FOUND)?;
        // 安全：路径以 0 结尾；装的库的初始化代码在这里跑
        let library = unsafe { libc::dlopen(path.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL) };
        if library.is_null() {
            return Err(refuse(last_error()));
        }
        // 用 GCD 主队列的（`<dispatch/queue.h>` 的 dispatch_get_main_queue 是个宏，编出来就是导入 `_dispatch_main_q`）：排进去的
        // 只有主线程的 run loop 会做，它平常到头一回有事才转起来。先交一件空的，不然库里 dispatch_sync 到主队列的一直等下去
        if needs.imports.iter().any(|(_, name)| name == "_dispatch_main_q") {
            crate::main_thread::on_main(|| ());
        }
        // 对过布局的 DXMT 才给它窗口表（ADR 0238）
        let file_name = so.file_name().map(|name| name.to_string_lossy()).unwrap_or_default();
        // 安全：名字以 0 结尾，库开着；这个名字的导出是一个 32 位的数
        let mark = unsafe { libc::dlsym(library, crate::macdrv::MARK.as_ptr()).cast::<u32>().as_ref() }.copied();
        crate::macdrv::library_loaded(&file_name, mark, needs.uuid);
        let name = if narrow { c"__wine_unix_call_wow64_funcs" } else { c"__wine_unix_call_funcs" };
        // 安全：名字以 0 结尾，库开着
        let table = unsafe { libc::dlsym(library, name.as_ptr()) };
        if table.is_null() {
            return Err(Status::ENTRYPOINT_NOT_FOUND);
        }
        let table = table as u64;
        let of_runtime = self.runtime.get().is_some_and(|runtime| so.parent() == Some(runtime.as_path()));
        if of_runtime && file_name == "ws2_32.so" {
            let _ = if narrow { &self.narrow_sockets } else { &self.sockets }.set(table);
        }
        // dladdr 也要问装载器。先量好长度，持锁时只登记一次。
        let size = length(table);
        let mut tables = self.tables.write().unwrap_or_else(PoisonError::into_inner);
        if !tables.iter().any(|&(at, _)| at == table) {
            tables.push((table, size));
        }
        Ok(table)
    }

    /// 一次 unix 调用。`handle` 不是给出去过的表是 None；编号超出表的、那一项空着的答 STATUS_NOT_IMPLEMENTED。
    pub fn call(&self, handle: u64, code: u32, args: u64) -> Option<u32> {
        let tables = self.tables.read().unwrap_or_else(PoisonError::into_inner);
        let length = tables.iter().find(|(table, _)| *table == handle)?.1;
        drop(tables);
        if code as usize >= length {
            return Some(Status::NOT_IMPLEMENTED.0);
        }
        if code == HOST_NAME && self.narrow_sockets.get() == Some(&handle) {
            if let Some(name) = self.host_name.get() {
                // 安全：同下，32 位的参数块：地址、大小各 4 个字节
                return Some(unsafe {
                    let [at, size] = (args as *const [u32; 2]).read_unaligned();
                    let wide = [u64::from(at), u64::from(size)];
                    put_host_name((&raw const wide) as u64, name)
                });
            }
        }
        if code == HOST_NAME && self.sockets.get() == Some(&handle) {
            if let Some(name) = self.host_name.get() {
                // 安全：ws2_32 自己的参数块，照它的 ws2_32_private.h：放在哪、有多大
                return Some(unsafe { put_host_name(args, name) });
            }
        }
        // 安全：表在库的数据段里，这一项数过，是空的或者指向库自己的代码。`Option` 包着的函数指针空的就是 0
        let entry: Option<Entry> = unsafe { (handle as *const Option<Entry>).add(code as usize).read() };
        Some(entry.map_or(Status::NOT_IMPLEMENTED.0, |entry| entry(args as *mut c_void)))
    }
}

/// 解开符号链接的真路径。还没有的，解开上一层再接上名字；都不行就照原样
fn real(path: &Path) -> PathBuf {
    if let Ok(found) = std::fs::canonicalize(path) {
        return found;
    }
    match (path.parent().map(std::fs::canonicalize), path.file_name()) {
        (Some(Ok(parent)), Some(name)) => parent.join(name),
        _ => path.to_path_buf(),
    }
}

/// 运行时里 `ntdll` 那一份的 unix 库，从小到大：小的几乎每个程序都要，先轮到
#[cfg(target_arch = "x86_64")]
fn libraries_beside(ntdll: &Path) -> Vec<PathBuf> {
    let folder = beside(ntdll).and_then(|so| so.parent().map(Path::to_path_buf));
    let all = folder.and_then(|folder| std::fs::read_dir(folder).ok()).into_iter().flatten().flatten();
    let mut all: Vec<_> = all
        .filter(|one| Path::new(&one.file_name()).extension().is_some_and(|e| e == "so"))
        .filter_map(|one| Some((one.metadata().ok()?.len(), one.path())))
        .collect();
    all.sort();
    all.into_iter().map(|(_, path)| path).collect()
}

/// 把运行时的 unix 库都载入一遍（`keainie-base --translate`），答试了几个。x86_64 的库头一回从一个地方载入时，Rosetta 要整个翻译一遍、
/// 留在系统的缓存里：小的一个 0.2 秒，显卡那个（28 MB）9.5 秒，以后都不到 40 毫秒；挪了地方重来。不先做，就是用户头一回开用显卡的程序时
/// 对着没有窗口的屏幕等。载得成载不成都算翻过（少了替身的载不成，翻译在那以前）。
/// 要在单独一个什么也不干的进程里叫：库自己的初始化会跑
#[cfg(target_arch = "x86_64")]
pub(crate) fn translate(ntdll: &Path) -> usize {
    let all = libraries_beside(ntdll);
    for path in &all {
        if let Ok(path) = CString::new(path.as_os_str().as_bytes()) {
            // 安全：路径以 0 结尾；载入运行时自己的库，和平常用到它时一样（[`Libraries::functions_of`]）。这个进程马上就结束
            unsafe { libc::dlopen(path.as_ptr(), libc::RTLD_LAZY | libc::RTLD_LOCAL) };
        }
    }
    all.len()
}

/// Wine 放 dll 的地方旁边放 unix 库的地方：`…/x86_64-windows/a.dll` 对 `…/x86_64-unix/a.so`
fn beside(image: &Path) -> Option<PathBuf> {
    let arch = std::env::consts::ARCH;
    let folder = image.parent()?;
    let of = folder.file_name()?;
    // 32 位的 dll 用的也是 64 位的 unix 库：Mac 那一侧没有 32 位的
    if of != format!("{arch}-windows").as_str() && of != "i386-windows" {
        return None;
    }
    let mut name = image.file_stem()?.to_os_string();
    name.push(".so");
    Some(folder.parent()?.join(format!("{arch}-unix")).join(name))
}

/// 能跟着 unix 库一起装的：系统的，和底座的替身
fn allowed(name: &str) -> bool {
    name.starts_with("/usr/lib/") || name.starts_with("/System/Library/") || STAND_INS.iter().any(|(_, id)| *id == name)
}

/// 这台 Mac 的处理器在 Mach-O 里的编号（`<mach/machine.h>` 的 CPU_TYPE_X86_64、CPU_TYPE_ARM64）
const CPU: u32 = if cfg!(target_arch = "x86_64") { 0x0100_0007 } else { 0x0100_000c };

/// 从 `.so` 的加载命令里读出来的
#[derive(Debug)]
pub struct Needs {
    /// 要跟着装的库
    pub libraries: Vec<String>,
    /// 这一次编出来的 UUID（LC_UUID）：认 DXMT 是哪一版用（ADR 0238）
    pub uuid: Option<[u8; 16]>,
    /// 从哪个库（`libraries` 里第几个）拿哪个函数，名字去掉了开头的下划线。弱导入（没有也能装）不算
    pub imports: Vec<(usize, String)>,
    /// 没按库分开找，或者有在整个进程里找的导入。照旧备齐全部替身。
    flat: bool,
}

/// 替身里没有的导入，按 `替身名:函数` 写
fn missing(needs: &Needs, stand_ins: &[(&'static str, usize)]) -> Vec<String> {
    let mut missing = Vec::new();
    for (library, name) in &needs.imports {
        let Some(&(id, handle)) = needs.libraries.get(*library).and_then(|l| stand_ins.iter().find(|(id, _)| id == l))
        else {
            continue;
        };
        let Ok(symbol) = CString::new(name.as_str()) else { continue };
        // 安全：替身开着，名字以 0 结尾
        if unsafe { libc::dlsym(handle as *mut c_void, symbol.as_ptr()) }.is_null() {
            missing.push(format!("{}:{name}", id.trim_start_matches("@rpath/")));
        }
    }
    missing
}

/// 照苹果公开的 `<mach-o/loader.h>` 读 `.so` 要装哪些库、它的 UUID。只认 64 位、这台 Mac 的处理器的（Wine 也只装这种）。
pub fn needs(so: &Path) -> Result<Needs, String> {
    const MH_MAGIC_64: u32 = 0xfeed_facf;
    const LC_UUID: u32 = 0x1b;
    const LC_SYMTAB: u32 = 0x2;
    // LC_LOAD_DYLIB、LC_LOAD_WEAK_DYLIB、LC_REEXPORT_DYLIB、LC_LAZY_LOAD_DYLIB、LC_LOAD_UPWARD_DYLIB
    const LOADS: [u32; 5] = [0xc, 0x8000_0018, 0x8000_001f, 0x20, 0x8000_0023];
    let file = std::fs::File::open(so).map_err(|e| e.to_string())?;
    let mut head = [0u8; 32];
    file.read_exact_at(&mut head, 0).map_err(|e| e.to_string())?;
    let word =
        |bytes: &[u8], at: usize| bytes.get(at..at + 4).map(|w| u32::from_le_bytes(w.try_into().expect("4 个字节")));
    if word(&head, 0) != Some(MH_MAGIC_64) {
        return Err("不是 64 位的 Mach-O".into());
    }
    if word(&head, 4) != Some(CPU) {
        return Err("不是给这种处理器的".into());
    }
    let (count, size) = (word(&head, 16).unwrap_or(0), word(&head, 20).unwrap_or(0));
    // MH_TWOLEVEL：导入记着从哪个库拿，才分得出哪些找替身要
    let two_level = word(&head, 24).unwrap_or(0) & 0x80 != 0;
    if size > 1 << 20 {
        return Err("加载命令太长".into());
    }
    let mut commands = vec![0u8; size as usize];
    file.read_exact_at(&mut commands, 32).map_err(|e| e.to_string())?;
    let mut names = Vec::new();
    let mut uuid = None;
    let mut symbols = None;
    let mut at = 0usize;
    for _ in 0..count {
        let (Some(kind), Some(length)) = (word(&commands, at), word(&commands, at + 4)) else {
            return Err("加载命令不完整".into());
        };
        let command = commands.get(at..at + length as usize).filter(|_| length >= 8).ok_or("加载命令不完整")?;
        if LOADS.contains(&kind) {
            let name = word(command, 8).and_then(|offset| command.get(offset as usize..)).ok_or("库名不完整")?;
            let name = CStr::from_bytes_until_nul(name).map_err(|_| "库名不完整")?;
            names.push(name.to_string_lossy().into_owned());
        } else if kind == LC_UUID {
            uuid = command.get(8..24).map(|bytes| bytes.try_into().expect("16 个字节"));
        } else if kind == LC_SYMTAB {
            symbols = Some((word(command, 8), word(command, 12), word(command, 16), word(command, 20)));
        }
        at += length as usize;
    }
    let mut flat = !two_level;
    let imports = match symbols {
        Some((Some(table), Some(count), Some(strings), Some(size))) if two_level => {
            imports(&file, table, count, strings, size, &mut flat)?
        }
        _ => {
            flat = true;
            Vec::new()
        }
    };
    Ok(Needs { libraries: names, uuid, imports, flat })
}

/// 照 `<mach-o/nlist.h>` 读符号表里的导入：没定义、对外的，`n_desc` 高 8 位是从第几个库拿（从 1 数），N_WEAK_REF 的不算。
/// 0（自己）、0xfe（整个进程里找）、0xff（主程序）这些特殊的编号也不算
fn imports(
    file: &std::fs::File,
    table: u32,
    count: u32,
    strings: u32,
    size: u32,
    flat: &mut bool,
) -> Result<Vec<(usize, String)>, String> {
    const N_STAB: u8 = 0xe0;
    const N_TYPE: u8 = 0x0e;
    const N_EXT: u8 = 0x01;
    const N_WEAK_REF: u16 = 0x40;
    if count > 1 << 20 || size > 64 << 20 {
        return Err("符号表太大".into());
    }
    let mut entries = vec![0u8; count as usize * 16];
    file.read_exact_at(&mut entries, u64::from(table)).map_err(|e| format!("符号表读不了：{e}"))?;
    let mut names = vec![0u8; size as usize];
    file.read_exact_at(&mut names, u64::from(strings)).map_err(|e| format!("符号名读不了：{e}"))?;
    let mut found = Vec::new();
    for entry in entries.as_chunks::<16>().0 {
        let (kind, desc) = (entry[4], u16::from_le_bytes([entry[6], entry[7]]));
        if kind & N_STAB != 0 || kind & N_TYPE != 0 || kind & N_EXT == 0 {
            continue;
        }
        let library = usize::from(desc >> 8);
        // <mach-o/nlist.h> 的 DYNAMIC_LOOKUP_ORDINAL。弱导入也可能找替身。
        *flat |= library == 0xfe;
        if desc & N_WEAK_REF != 0 || library == 0 || library >= 0xfe {
            continue;
        }
        let at = u32::from_le_bytes(entry[0..4].try_into().expect("4 个字节")) as usize;
        let name = names.get(at..).and_then(|rest| CStr::from_bytes_until_nul(rest).ok()).ok_or("符号名不完整")?;
        let name = name.to_string_lossy();
        found.push((library - 1, name.strip_prefix('_').unwrap_or(&name).to_owned()));
    }
    Ok(found)
}

/// 苹果 <mach-o/loader.h>、ADR 0235。按加载命令挑，不靠导入函数数目：有的替身只要名字。
/// 每一份各装一次，入口填好才能交给请求它的库。平面名字空间仍备齐三份。
fn stand_ins(needs: &Needs) -> Result<Vec<(&'static str, usize)>, String> {
    static DONE: [OnceLock<Result<usize, String>>; STAND_INS.len()] = [const { OnceLock::new() }; STAND_INS.len()];
    let mut opened = Vec::new();
    for ((file, id), slot) in STAND_INS.into_iter().zip(&DONE) {
        if needs.flat || needs.libraries.iter().any(|name| name == id) {
            let handle = slot.get_or_init(|| open_stand_in(file, id)).as_ref().map_err(Clone::clone)?;
            opened.push((id, *handle));
        }
    }
    Ok(opened)
}

fn open_stand_in(file: &str, id: &str) -> Result<usize, String> {
    let beside = crate::shells::original().ok().and_then(|me| me.parent().map(Path::to_path_buf));
    let path = stand_in_path(file, beside.as_deref());
    let path = CString::new(path.as_os_str().as_bytes()).map_err(|e| e.to_string())?;
    // 安全：路径以 0 结尾。RTLD_GLOBAL：以后装的库按 install name 找得到它
    let library = unsafe { libc::dlopen(path.as_ptr(), libc::RTLD_NOW | libc::RTLD_GLOBAL) };
    if library.is_null() {
        return Err(format!("替身 {file} 装不上：{}", last_error()));
    }
    let entry = match id {
        "@rpath/ntdll.so" => call_from_mac as *mut (),
        "@rpath/win32u.so" => window_call as *mut (),
        _ => return Ok(library as usize),
    };
    // 安全：名字以 0 结尾，替身开着
    let slot = unsafe { libc::dlsym(library, c"KEAINIE_BASE_CALL".as_ptr()) };
    if slot.is_null() {
        return Err(format!("替身 {id} 里没有 KEAINIE_BASE_CALL"));
    }
    // 安全：替身里这个就是一个 AtomicPtr<()>
    let slot = unsafe { &*slot.cast::<std::sync::atomic::AtomicPtr<()>>() };
    slot.store(entry, std::sync::atomic::Ordering::Release);
    Ok(library as usize)
}

/// 替身在哪（ADR 0266）：底座程序旁边有就用旁边的（整个文件夹搬走也找得到，换一版替身也只换旁边的），
/// 没有就用编底座时编出来的那一份
fn stand_in_path(file: &str, beside: Option<&Path>) -> PathBuf {
    beside
        .map(|folder| folder.join(file))
        .filter(|path| path.is_file())
        .unwrap_or_else(|| Path::new(env!("OUT_DIR")).join(file))
}

/// 替身调回来时找谁：[`serve`] 装上的。参数是 [`STAND_IN_CALLS`] 接着 [`WINDOW_CALLS`] 里的编号、排成一列的参数
pub type MacSide = dyn Fn(usize, *const u64) -> u64 + Send + Sync;
static MAC_SIDE: RwLock<Option<Arc<MacSide>>> = RwLock::new(None);

/// 装上替身调回底座时找的那一个。一个进程只有一份替身，所以放在全局。
pub fn serve(side: Box<MacSide>) {
    let old = MAC_SIDE.write().unwrap_or_else(PoisonError::into_inner).replace(side.into());
    drop(old);
}

/// 替身 ntdll.so 的函数都调到这里：可能在任何一条 Mac 线程上（DXMT 从 Metal 的线程上、声音驱动从 CoreAudio 的线程上）
extern "C" fn call_from_mac(index: u32, arguments: *const u64) -> u64 {
    // 拿 Vulkan 表时会装库、调驱动。先放锁，让回调也能进来。
    let side = MAC_SIDE.read().unwrap_or_else(PoisonError::into_inner).clone();
    side.as_ref().map_or(u64::from(Status::NOT_IMPLEMENTED.0), |side| side(index as usize, arguments))
}

/// 替身 win32u.so 的函数都调到这里
extern "C" fn window_call(index: u32, arguments: *const u64) -> u64 {
    call_from_mac(STAND_IN_CALLS.len() as u32 + index, arguments)
}

/// `dlerror` 说的
fn last_error() -> String {
    // 安全：dlerror 返回以 0 结尾的字符串或者空的
    let text = unsafe { libc::dlerror() };
    if text.is_null() {
        return "原因不明".into();
    }
    // 安全：同上
    unsafe { CStr::from_ptr(text) }.to_string_lossy().into_owned()
}

// `<mach-o/getsect.h>`：库里一个段装在哪、多长（已经算上装的时候挪的距离）
extern "C" {
    fn getsegmentdata(header: *const c_void, name: *const c_char, size: *mut std::ffi::c_ulong) -> *mut u8;
}

/// 表有几项：从头数到第一项不在这个库的数据段里、或者既不是空的也不指向这个库的代码（`__TEXT`）为止。
fn length(table: u64) -> usize {
    let mut info: libc::Dl_info = unsafe { std::mem::zeroed() };
    // 安全：info 是给 dladdr 写的
    if unsafe { libc::dladdr(table as *const c_void, &mut info) } == 0 || info.dli_fbase.is_null() {
        return 0;
    }
    let segment = |name: &CStr| {
        let mut size = 0;
        // 安全：dli_fbase 是这个库的 mach header，名字以 0 结尾
        let start = unsafe { getsegmentdata(info.dli_fbase, name.as_ptr(), &mut size) } as u64;
        (start != 0).then(|| start..start + size)
    };
    let Some(code) = segment(c"__TEXT") else { return 0 };
    let Some(data) = [c"__DATA_CONST", c"__DATA"].into_iter().filter_map(segment).find(|data| data.contains(&table))
    else {
        return 0;
    };
    let mut count = 0;
    while table + (count as u64 + 1) * 8 <= data.end && count < 1 << 16 {
        // 安全：这一项还在库的数据段里
        let entry = unsafe { (table as *const u64).add(count).read() };
        if entry != 0 && !code.contains(&entry) {
            break;
        }
        count += 1;
    }
    count
}

/// 替身里的字符串小函数（ADR 0266），替身和这里的测试用同一份
#[cfg(test)]
mod strings {
    include!("../unix/strings.rs");

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().collect()
    }

    #[test]
    fn utf8_becomes_utf16_and_bad_bytes_become_replacements() {
        let mut out = [0u16; 16];
        let n = utf8_to_utf16("a表😀".as_bytes(), &mut out);
        assert_eq!(&out[..n], wide("a表😀").as_slice());
        // 坏的：落单的续字节、少一个字节的三字节字、编码的代理项（ED A0 80），各换成 U+FFFD
        let n = utf8_to_utf16(b"x\x80y\xe8\xa1z\xed\xa0\x80", &mut out);
        assert_eq!(&out[..n], wide("x\u{fffd}y\u{fffd}z\u{fffd}\u{fffd}\u{fffd}").as_slice());
        // 放不下：截断，代理对不拆开
        let mut small = [0u16; 2];
        assert_eq!(utf8_to_utf16("a😀".as_bytes(), &mut small), 1);
        assert_eq!(utf8_to_utf16("ab😀".as_bytes(), &mut small), 2);
        assert_eq!(utf8_to_utf16(b"", &mut small), 0);
    }

    #[test]
    fn utf16_becomes_utf8_and_says_when_something_was_replaced() {
        let mut out = [0u8; 16];
        let (n, all) = utf16_to_utf8(&wide("a表😀"), &mut out);
        assert_eq!((&out[..n], all), ("a表😀".as_bytes(), true));
        // 落单的高代理项换成 EF BF BD，说不是都换得了（ntdll_wcstoumbs 带 strict 时答 -1）
        let (n, all) = utf16_to_utf8(&[0x41, 0xd800, 0x42], &mut out);
        assert_eq!((&out[..n], all), (&b"A\xef\xbf\xbdB"[..], false));
        // 放不下：一个字不拆开
        let mut small = [0u8; 3];
        assert_eq!(utf16_to_utf8(&wide("a表"), &mut small).0, 1);
        assert_eq!(utf16_to_utf8(&wide("表a"), &mut small).0, 3);
    }

    #[test]
    fn comparing_ignores_case_and_stops_at_the_end() {
        let at = |text: &'static str| {
            let units = wide(text);
            move |i: usize| units.get(i).copied().unwrap_or(0)
        };
        assert_eq!(compare_ignoring_case(at("Hello"), at("hELLO"), None), 0);
        assert!(compare_ignoring_case(at("Straße"), at("STRASSE"), None) != 0, "ß 大写是两个字，不算一样");
        assert_eq!(compare_ignoring_case(at("ÄbC"), at("äBc"), None), 0);
        assert!(compare_ignoring_case(at("abc"), at("abd"), None) < 0);
        assert!(compare_ignoring_case(at("abcd"), at("abc"), None) > 0);
        // 只比前几个
        assert_eq!(compare_ignoring_case(at("abcX"), at("ABCy"), Some(3)), 0);
        assert!(compare_ignoring_case(at("abcX"), at("ABCy"), Some(4)) < 0);
        assert_eq!(compare_ignoring_case(at("a"), at("b"), Some(0)), 0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Apple dlopen(3)：初始化在返回前执行，期间可再问库。先试锁，出错也不会卡住测试。
    #[test]
    fn review_loader_callback() {
        let libs = Libraries::default();
        let answer = libs.lookup("first.so".into(), false, |_| {
            assert!(libs.asked.try_lock().is_ok(), "装库还拿着查询锁");
            libs.lookup("second.so".into(), false, |_| Ok(42))
        });
        assert_eq!(answer, Ok(42));
        for path in ["first.so", "second.so"] {
            assert_eq!(libs.lookup(path.into(), false, |_| Err(Status::DLL_NOT_FOUND)), answer);
        }
    }

    #[test]
    fn the_host_name_is_the_environments_own() {
        let mut room = [0xffu8; 12];
        let mut params = (room.as_mut_ptr(), 12u32);
        let ask = |params: &mut (*mut u8, u32), name| unsafe { put_host_name(params as *mut _ as u64, name) };
        assert_eq!(ask(&mut params, "DESKTOP-ABC"), 0);
        assert_eq!(&room, b"DESKTOP-ABC\0");
        assert_eq!(ask(&mut params, "DESKTOP-ABCD"), 10014, "放不下结尾的 0");
    }

    #[test]
    fn unix_libraries_are_beside_the_dll_folder() {
        let arch = std::env::consts::ARCH;
        let dll = PathBuf::from(format!("/a/b/{arch}-windows/winemetal.dll"));
        assert_eq!(beside(&dll), Some(PathBuf::from(format!("/a/b/{arch}-unix/winemetal.so"))));
        // winemac.drv 这种也是换掉扩展名
        let drv = PathBuf::from(format!("/a/{arch}-windows/winemac.drv"));
        assert_eq!(beside(&drv), Some(PathBuf::from(format!("/a/{arch}-unix/winemac.so"))));
        assert_eq!(beside(Path::new("/a/b/system32/winemetal.dll")), None);
    }

    /// 只要 `.so`，小的在前；坏的、空的载不成，接着下一个；没有文件夹的一个也没有
    #[cfg(target_arch = "x86_64")]
    #[test]
    fn every_library_of_the_runtime_is_loaded_once_small_ones_first() {
        let root = std::env::temp_dir().join(format!("keainie-translate-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let arch = std::env::consts::ARCH;
        let (windows, unix) = (root.join(format!("{arch}-windows")), root.join(format!("{arch}-unix")));
        let ntdll = windows.join("ntdll.dll");
        assert_eq!(translate(&ntdll), 0);
        std::fs::create_dir_all(&unix).unwrap();
        for (name, size) in [("big.so", 3000), ("small.so", 5), ("empty.so", 0), ("notes.txt", 1), ("so", 1)] {
            std::fs::write(unix.join(name), vec![b'x'; size]).unwrap();
        }
        let names: Vec<_> = libraries_beside(&ntdll).iter().map(|p| p.file_name().unwrap().to_owned()).collect();
        assert_eq!(names, ["empty.so", "small.so", "big.so"]);
        assert_eq!(translate(&ntdll), 3);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn only_system_libraries_and_stand_ins_come_along() {
        for name in ["/usr/lib/libSystem.B.dylib", "/System/Library/Frameworks/Metal.framework/Versions/A/Metal"] {
            assert!(allowed(name), "{name}");
        }
        assert!(["@rpath/ntdll.so", "@rpath/winemac.so", "@rpath/win32u.so"].iter().all(|n| allowed(n)));
        for name in ["@rpath/winevulkan.so", "@loader_path/other.so", "/opt/homebrew/lib/libz.dylib", "/usr/libexec/x"]
        {
            assert!(!allowed(name), "{name}");
        }
        // build.rs 编的测试用 unix 库：要系统库和替身 ntdll.so
        let needs = needs(Path::new(concat!(env!("OUT_DIR"), "/fixture.so"))).unwrap();
        assert!(needs.libraries.iter().any(|n| n == "@rpath/ntdll.so"), "{needs:?}");
        assert!(needs.libraries.iter().all(|n| allowed(n)), "{needs:?}");
        // 链接器给每个编出来的库一个 UUID（ADR 0238 认 DXMT 的版本用）
        assert!(needs.uuid.is_some_and(|uuid| uuid != [0; 16]), "{needs:?}");
        // 从替身 ntdll.so 拿的函数（fixture_so.rs 里 extern 的那些），记着是从哪个库拿
        let ntdll = needs.libraries.iter().position(|n| n == "@rpath/ntdll.so").unwrap();
        for name in ["NtSetEvent", "NtCreateKey", "NtCurrentTeb", "__wine_dbg_header", "__wine_dbg_strdup"] {
            assert!(needs.imports.contains(&(ntdll, name.to_owned())), "{name}：{:?}", needs.imports);
        }
        // 系统库的也有（memcpy 这些），不是从替身拿的
        assert!(needs.imports.iter().any(|(library, _)| *library != ntdll), "{:?}", needs.imports);
        // 替身里都有；名单外的、没写过的名字没有
        let stand_ins = stand_ins(&needs).unwrap();
        assert_eq!(stand_ins.len(), 1);
        assert_eq!(stand_ins[0].0, "@rpath/ntdll.so");
        assert_eq!(missing(&needs, &stand_ins), Vec::<String>::new());
        let mut more = needs;
        more.imports.push((ntdll, "NtNotThere".into()));
        more.imports.push((ntdll, "KEAINIE_NOT_EITHER".into()));
        assert_eq!(missing(&more, &stand_ins), ["ntdll.so:NtNotThere", "ntdll.so:KEAINIE_NOT_EITHER"]);
        // 不取函数也得备着。老的平面名字空间没有逐个库的导入信息。
        more.libraries = vec!["@rpath/winemac.so".into()];
        more.imports.clear();
        let bare = super::stand_ins(&more).unwrap();
        assert_eq!(bare.len(), 1);
        assert_eq!(bare[0].0, "@rpath/winemac.so");
        more.flat = true;
        let all = super::stand_ins(&more).unwrap();
        assert_eq!(all.len(), STAND_INS.len());
        assert!(all.contains(&stand_ins[0]) && all.contains(&bare[0]));
        // 不是 Mach-O 的
        assert!(super::needs(Path::new(env!("CARGO_MANIFEST_DIR")).join("build.rs").as_path()).is_err());
    }

    #[test]
    fn stand_ins_beside_the_base_come_first() {
        let folder = std::env::temp_dir().join(format!("keainie-stand-in-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let built = Path::new(env!("OUT_DIR")).join("ntdll.so");
        // 旁边没有、不给旁边：编出来的那一份
        assert_eq!(stand_in_path("ntdll.so", Some(&folder)), built);
        assert_eq!(stand_in_path("ntdll.so", None), built);
        // 旁边有：用旁边的；旁边同名的是文件夹不算
        std::fs::write(folder.join("ntdll.so"), b"").unwrap();
        assert_eq!(stand_in_path("ntdll.so", Some(&folder)), folder.join("ntdll.so"));
        std::fs::create_dir(folder.join("winemac.so")).unwrap();
        assert_eq!(stand_in_path("winemac.so", Some(&folder)), Path::new(env!("OUT_DIR")).join("winemac.so"));
        std::fs::remove_dir_all(&folder).unwrap();
    }

    /// 钉死的运行时里自己的 unix 库还缺替身的什么（ADR 0263、0266）：字符串小函数做在替身里以后，DNS、打印、安全、
    /// 手柄、声音的不缺了；换路径的 `ntdll_get_unix_file_name` 过桥以后（ADR 0270）挂载管理、打印池也不缺了；
    /// 网络状态要 wineserver 的 `wine_server_call`
    #[test]
    #[cfg(target_arch = "x86_64")]
    #[ignore = "要本机装了钉死的运行时，scripts/check-base.sh 会带上"]
    fn what_the_runtimes_own_libraries_still_lack() {
        let ntdll = std::env::var_os("KEAINIE_BASE_NTDLL").expect("KEAINIE_BASE_NTDLL");
        let unix = Path::new(&ntdll).parent().and_then(Path::parent).unwrap().join("x86_64-unix");
        let lack = |name: &str| {
            let wants = needs(&unix.join(name)).unwrap();
            missing(&wants, &stand_ins(&wants).unwrap())
        };
        let whole =
            ["dnsapi.so", "localspl.so", "secur32.so", "winebus.so", "winecoreaudio.so", "mountmgr.so", "winspool.so"];
        for name in whole {
            assert_eq!(lack(name), Vec::<String>::new(), "{name}");
        }
        assert_eq!(lack("nsiproxy.so"), ["ntdll.so:wine_server_call"]);
    }
}
