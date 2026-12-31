// SPDX-License-Identifier: LGPL-2.1-or-later
//! ntdll.dll 的 unix 调用（ADR 0162）。
//!
//! Wine 的 ntdll.dll 在 PE 这一侧办不了的事，就调 `__wine_unix_call_dispatcher` 里写着的函数，交给 unix 那一侧：
//! 带一个库的句柄（ntdll 自己的放在 `__wine_unixlib_handle`）、一个编号、一个参数块的地址，按 Windows 的调用约定。
//! 底座把自己的函数和 [`HANDLE`] 填进这两个变量，在这里回答。
//!
//! 编号和参数块照 Wine 的源码读接口（CrossOver 26.3.0 的 `dlls/ntdll/unixlib.h`、`dlls/ntdll/unix/loader.c`，LGPL-2.1-or-later），
//! 没有抄实现。和处理器无关，arm64 上也能测。

use crate::calls::{Arguments, Calls};
use base_nt::window::DESKTOP;
use base_nt::{Host, Memory, Status};
use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering};

/// 填进 `__wine_unixlib_handle` 的数。Wine 放的是 unix 侧函数表的地址；底座只要认得出是 ntdll 的
pub const HANDLE: u64 = u64::from_le_bytes(*b"keainie\x01");

/// 32 位 ntdll.dll 的那一份：编号一样，参数块里的指针是 4 个字节的
pub const NARROW_HANDLE: u64 = u64::from_le_bytes(*b"keainie\x02");

/// Wine 的 `enum ntdll_unix_funcs`，x86_64 上 9 种；最后一种是我们加的（补丁 0979），两种位数一个号
const NAMES: [&str; 10] = [
    "load_so_dll",
    "unwind_builtin_dll",
    "wine_dbg_write",
    "wine_server_call",
    "wine_server_fd_to_handle",
    "wine_server_handle_to_fd",
    "wine_spawnvp",
    "system_time_precise",
    "pe_module_loaded",
    "keainie_dbg_options",
];
const LOAD_SO_DLL: u32 = 0;
const UNWIND_BUILTIN_DLL: u32 = 1;
const DBG_WRITE: u32 = 2;
const SYSTEM_TIME_PRECISE: u32 = 7;
const PE_MODULE_LOADED: u32 = 8;
const DBG_OPTIONS: u32 = 9;

/// 一次调试输出最多写多少：Wine 一行一行地写，不会这么长；程序给的长度不能信
const LONGEST: usize = 0x1_0000;

/// 哪种说过了：最后一格给不认得的句柄
static TOLD: [AtomicBool; NAMES.len() + 2] = [const { AtomicBool::new(false) }; NAMES.len() + 2];

impl<H: Host, P> Calls<H, P> {
    /// 一次 unix 调用，返回状态码。还没做的返回 STATUS_NOT_IMPLEMENTED，每种在终端里说一次（和系统调用一样）。
    pub fn unix_call(&self, handle: u64, code: u32, args: u64) -> u32 {
        // winspool.drv 的打印接口（ADR 0334），只在程序问打印机时才装 CUPS。
        if handle == crate::print::HANDLE {
            return crate::print::call(&self.memory, &self.drives, code, args).unwrap_or(0);
        }
        let narrow = handle == NARROW_HANDLE;
        if handle != HANDLE && !narrow {
            // 别的 dll 的 unix 库（ADR 0235）
            if let Some(status) = self.unix_libraries.call(handle, code, args) {
                return status;
            }
            if !TOLD[NAMES.len() + 1].swap(true, Ordering::Relaxed) {
                diagnostic!("底座不认得这个 unix 库：{handle:#x}（第一次是 {code} 号调用）");
            }
            return Status::NOT_IMPLEMENTED.0;
        }
        let status = match code {
            DBG_WRITE => return self.debug_write(args, narrow),
            DBG_OPTIONS => self.debug_options(args, narrow),
            SYSTEM_TIME_PRECISE => {
                if self.memory.write(args, &crate::calls::now().to_le_bytes()) {
                    Status::SUCCESS
                } else {
                    Status::ACCESS_VIOLATION
                }
            }
            // 文件不是 PE 时 ntdll 来问是不是 Mac 的动态库：底座不装那样的，和真 Windows 一样答「不是有效的映像」（notdll.c）
            LOAD_SO_DLL => return Status::INVALID_IMAGE_FORMAT.0,
            // 展开时碰到没有展开信息、又不在哪个 dll 里的代码（程序自己生成的、跳到了坏地址），ntdll 先问是不是 unix 那一侧的函数。
            // 底座的函数从来不夹在程序的栈帧中间，所以总是「不是」：它就照 x64 的规矩当叶函数，返回地址在栈顶
            // （文档「x64 exception handling」：没有函数表项的是叶函数）
            UNWIND_BUILTIN_DLL => return Status::UNSUCCESSFUL.0,
            // Wine 在这里告诉 Rosetta 这一段是 x86_64 的代码。底座整个进程都是 x86_64 的，不用说
            PE_MODULE_LOADED => Status::SUCCESS,
            _ => Status::NOT_IMPLEMENTED,
        };
        if status == Status::NOT_IMPLEMENTED {
            let which = (code as usize).min(NAMES.len());
            if !TOLD[which].swap(true, Ordering::Relaxed) {
                let name = NAMES.get(code as usize).unwrap_or(&"不认得的编号");
                diagnostic!("底座还没做这个 unix 调用：{name}（{code}）");
            }
        }
        status.0
    }

    /// 参数块是 `{ struct __wine_debug_channel *options; unsigned int count; }`：Windows 那一侧的 dll 头一回要打日志时来问开关。
    /// 照名字排好，每条 16 个字节（开关、名字），最后一条没有名字，是没点名的都用的。放不下的不放。
    fn debug_options(&self, args: u64, narrow: bool) -> Status {
        let pointer = if narrow { 4 } else { 8 };
        let mut block = [0u8; 16];
        if !self.memory.read(args, &mut block[..pointer * 2]) {
            return Status::ACCESS_VIOLATION;
        }
        let mut at = [0u8; 8];
        at[..pointer].copy_from_slice(&block[..pointer]);
        let room = u32::from_le_bytes(block[pointer..pointer + 4].try_into().expect("4 个字节")) as usize;
        if self.memory.write(u64::from_le_bytes(at), &options_table(debug::settings(), room)) {
            Status::SUCCESS
        } else {
            Status::ACCESS_VIOLATION
        }
    }

    /// 参数块是 `{ const char *str; unsigned int len; }`，写到终端的错误输出（Wine 也写到 2 号）。
    /// 和 Wine 一样返回写了几个字节。
    fn debug_write(&self, args: u64, narrow: bool) -> u32 {
        let pointer = if narrow { 4 } else { 8 };
        let mut block = [0u8; 16];
        if !self.memory.read(args, &mut block[..pointer * 2]) {
            return Status::ACCESS_VIOLATION.0;
        }
        let mut at = [0u8; 8];
        at[..pointer].copy_from_slice(&block[..pointer]);
        let at = u64::from_le_bytes(at);
        let len = u32::from_le_bytes(block[pointer..pointer + 4].try_into().expect("4 个字节"));
        let len = (len as usize).min(LONGEST);
        let mut text = vec![0u8; len];
        if !self.memory.read(at, &mut text) {
            return Status::ACCESS_VIOLATION.0;
        }
        // 终端关了就算了：调试输出丢了不影响程序
        let _ = std::io::stderr().lock().write_all(&text);
        len as u32
    }
}

mod debug {
    use std::sync::OnceLock;
    include!("../unix/debug_settings.rs");

    impl Settings {
        /// 点了名的频道，照名字排好、不重复
        pub fn names(&self) -> std::collections::BTreeSet<&str> {
            self.named.iter().map(|(name, _, _)| name.as_str()).collect()
        }
        pub fn of(&self, name: &str) -> u8 {
            self.flags(name)
        }
    }
    #[cfg(test)]
    pub fn parsed(text: &str, all: u8) -> Settings {
        parse(text, all)
    }
}

/// `struct __wine_debug_channel` 一条 16 个字节，名字最长 14 个字、后面有 0。最多 `room` 条，最后一条没有名字
fn options_table(settings: &debug::Settings, room: usize) -> Vec<u8> {
    let mut table = Vec::new();
    for name in settings.names().into_iter().filter(|name| (1..15).contains(&name.len())).take(room.saturating_sub(1)) {
        let mut entry = [0u8; 16];
        entry[0] = settings.of(name);
        entry[1..=name.len()].copy_from_slice(name.as_bytes());
        table.extend(entry);
    }
    if room > 0 {
        table.extend([settings.all, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    }
    table
}

impl<H: Host<File = crate::files::MacFile> + 'static, P: base_nt::process::ThisProcess + 'static> Calls<H, P>
where
    Self: Send + Sync,
{
    /// 运行时放 PE dll 的文件夹（挂成 system32 的那个，ADR 0164）。旁边 `<处理器>-unix` 里的是 Wine 自己 unix 那一半，
    /// 底座顶替了它们：这些 dll 来问 1000 类时直接答没有，不去试着装（ADR 0235）。
    pub fn set_runtime_folder(&self, system: &std::path::Path) {
        self.unix_libraries.set_runtime_folder(system);
    }
    /// 这个环境的电脑名，`gethostname` 答它
    pub fn set_host_name(&self, name: &str) {
        self.unix_libraries.set_host_name(name);
    }

    /// unix 库经替身问 Windows 路径在 Mac 上是哪儿（ADR 0270，Wine 的 `ntdll_get_unix_file_name`）：`dos` 是以 0 结尾的 UTF-16，
    /// 给出名字时 malloc 一份以 0 结尾的放进 `unix_name`，调的库用完 free。答什么见 [`crate::files::unix_file_name`]
    fn unix_file_name(&self, dos: u64, unix_name: u64, disposition: u32) -> Status {
        if dos == 0 || unix_name == 0 {
            return Status::ACCESS_VIOLATION;
        }
        // 安全：unix 库在这个进程里给的指针，以 0 结尾；最长照 Windows 路径的上限 32767 个字，读到 0 就停
        let text: Vec<u16> =
            (0..32_767).map(|i| unsafe { *(dos as *const u16).add(i) }).take_while(|unit| *unit != 0).collect();
        let (status, path) = crate::files::unix_file_name(&self.drives, &text, disposition);
        if let Some(path) = path {
            use std::os::unix::ffi::OsStrExt;
            let bytes = path.as_os_str().as_bytes();
            // 安全：要一块够放名字和结尾 0 的；拿到了才写，写完交给调的库
            let copy = unsafe { libc::malloc(bytes.len() + 1) }.cast::<u8>();
            if copy.is_null() {
                return Status::NO_MEMORY;
            }
            unsafe {
                copy.copy_from_nonoverlapping(bytes.as_ptr(), bytes.len());
                *copy.add(bytes.len()) = 0;
                *(unix_name as *mut *mut u8) = copy;
            }
        }
        status
    }

    /// unix 库从 Mac 那一侧调回来时找这个进程（ADR 0235、0263）：替身 ntdll.so 名单里的函数按编号找底座自己的系统调用，
    /// NtCurrentTeb 答这条线程的 TEB（不是底座开的线程，比如 CoreAudio 的，答 0：Wine 的 unix 库在那种线程上也不碰 TEB）。
    /// 启动程序建好以后装上。
    pub fn serve_mac_side(self: &std::sync::Arc<Self>) {
        use std::sync::atomic::{AtomicBool, Ordering};
        let names = [crate::unix_libraries::STAND_IN_CALLS, crate::unix_libraries::WINDOW_CALLS].concat();
        let handlers: Vec<_> = names.iter().map(|name| Self::named(name)).collect();
        let told: Vec<AtomicBool> = names.iter().map(|_| AtomicBool::new(false)).collect();
        let current_teb = names.iter().position(|name| *name == "NtCurrentTeb");
        let unix_file_name = names.iter().position(|name| *name == "ntdll_get_unix_file_name");
        let last_error = names.iter().position(|name| *name == "RtlSetLastWin32Error");
        let opengl = names.iter().position(|name| *name == "__wine_get_opengl_driver");
        let vulkan = names.iter().position(|name| *name == "__wine_get_vulkan_driver");
        let calls = std::sync::Arc::downgrade(self);
        crate::unix_libraries::serve(Box::new(move |index, arguments| {
            if Some(index) == current_teb {
                return base_nt::thread::Thread::current().map_or(0, |thread| thread.teb());
            }
            if Some(index) == opengl {
                // 安全：替身把版本号排在 arguments 里
                return crate::opengl::driver(unsafe { *arguments } as u32) as u64;
            }
            if Some(index) == vulkan {
                // 安全：替身传来的第一个参数是 WINE_VULKAN_DRIVER_VERSION。
                return crate::vulkan::driver(unsafe { *arguments } as u32) as u64;
            }
            let Some(calls) = calls.upgrade() else { return u64::from(Status::INVALID_HANDLE.0) };
            if Some(index) == last_error {
                // 安全：同上
                calls.set_last_error(unsafe { *arguments } as u32);
                return 0;
            }
            if Some(index) == unix_file_name {
                // 安全：替身把这 3 个参数排在 arguments 里
                let [dos, unix_name, disposition] = unsafe { *arguments.cast::<[u64; 3]>() };
                return u64::from(calls.unix_file_name(dos, unix_name, disposition as u32).0);
            }
            let Some(handler) = handlers.get(index).copied().flatten() else {
                return u64::from(Status::NOT_IMPLEMENTED.0);
            };
            // 安全：替身把这个调用的参数都排在 arguments 里，调用结束以前一直在
            let status = handler(&calls, &unsafe { Arguments::new(arguments) });
            if status == Status::NOT_IMPLEMENTED && !told[index].swap(true, Ordering::Relaxed) {
                diagnostic!("底座还没做这个系统调用的这种用法：{}（unix 库经替身调的）", names[index]);
            }
            u64::from(status.0)
        }));
        // DXMT 借窗口记录时找窗口在 Mac 上的那一半（ADR 0238）
        let calls = std::sync::Arc::downgrade(self);
        crate::macdrv::serve(Box::new(move |hwnd| calls.upgrade()?.mac_half(hwnd)));
        let calls = std::sync::Arc::downgrade(self);
        crate::macdrv::serve_composition(Box::new(move |hwnd| Some(calls.upgrade()?.composition_side(hwnd))));
        crate::opengl::serve(Box::new(OpenGl(std::sync::Arc::downgrade(self))));
    }
}

/// 底座的 OpenGL（[`crate::opengl`]）问窗口的事
struct OpenGl<H: Host, P: base_nt::process::ThisProcess>(std::sync::Weak<Calls<H, P>>);

impl<H: Host<File = crate::files::MacFile> + 'static, P: base_nt::process::ThisProcess + 'static> crate::opengl::Windows
    for OpenGl<H, P>
where
    Calls<H, P>: Send + Sync,
{
    fn window_of(&self, hdc: u64) -> Option<Option<u32>> {
        match self.0.upgrade()?.dc_window(hdc)? {
            // 整个屏幕的 DC 当桌面窗口的：opengl32.so 拿窗口问客户区多大，问 0 号它得不到答案、照用没填过的数
            Some(0) => Some(Some(DESKTOP)),
            // 窗口没了，它的 DC 也不能再画（真 Windows 2025，wgl.c 的 gone）
            Some(hwnd) => self.client_size(hwnd).map(|_| Some(hwnd)),
            None => Some(None),
        }
    }
    fn client_size(&self, hwnd: u32) -> Option<(u32, u32)> {
        let calls = self.0.upgrade()?;
        let rect = if hwnd == DESKTOP { crate::display::screen().primary } else { calls.client_size(hwnd.into())? };
        Some((rect.width().max(0) as u32, rect.height().max(0) as u32))
    }
    fn set_last_error(&self, code: u32) {
        if let Some(calls) = self.0.upgrade() {
            calls.set_last_error(code);
        }
    }
    fn keep_picture(&self, hwnd: u32, size: (u32, u32), pixels: &[u32]) {
        if let Some(calls) = self.0.upgrade().filter(|_| hwnd != DESKTOP) {
            calls.keep_picture(hwnd, size, pixels);
        }
    }
}

#[cfg(test)]
mod options_tests {
    use super::*;

    fn entries(text: &str, all: u8, room: usize) -> Vec<(String, u8)> {
        options_table(&debug::parsed(text, all), room)
            .as_chunks::<16>()
            .0
            .iter()
            .map(|e| (String::from_utf8_lossy(&e[1..]).trim_end_matches('\0').to_owned(), e[0]))
            .collect()
    }

    /// 开关照 Wine 的写法：点了名的照名字排好，最后一条没名字的是别的频道；fixme、err、warn、trace 是低到高四位
    #[test]
    fn the_table_is_sorted_and_ends_with_the_default() {
        let entry = |name: &str, bits| (name.to_owned(), bits);
        assert_eq!(entries("", 0b11, 65), [entry("", 0b11)]);
        assert_eq!(entries("+all", 0, 65), [entry("", 0b1111)]);
        assert_eq!(
            entries("warn+dwrite,err+all,-ver,trace+d2d", 0b11, 65),
            [entry("d2d", 0b1011), entry("dwrite", 0b0111), entry("ver", 0), entry("", 0b11)]
        );
    }

    /// 名字放不下（最长 14 个字）的不收；地方不够时少放几条，没名字的那条一定在
    #[test]
    fn long_names_and_small_tables_are_cut() {
        assert_eq!(entries("+abcdefghijklmnop,+abcdefghijklmn", 0, 65).len(), 2);
        let three = entries("+a,+b,+c,+d", 0, 3);
        assert_eq!(three.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>(), ["a", "b", ""]);
        assert_eq!(entries("+a,+b", 0, 1), [(String::new(), 0)]);
    }
}
