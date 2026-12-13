// SPDX-License-Identifier: LGPL-2.1-or-later
//! ntdll.dll 的 unix 调用（ADR 0162）。
//!
//! Wine 的 ntdll.dll 在 PE 这一侧办不了的事，就调 `__wine_unix_call_dispatcher` 里写着的函数，交给 unix 那一侧：
//! 带一个库的句柄（ntdll 自己的放在 `__wine_unixlib_handle`）、一个编号、一个参数块的地址，按 Windows 的调用约定。
//! 底座把自己的函数和 [`HANDLE`] 填进这两个变量，在这里回答。
//!
//! 编号和参数块照 Wine 的源码读接口（CrossOver 26.3.0 的 `dlls/ntdll/unixlib.h`、`dlls/ntdll/unix/loader.c`，LGPL-2.1-or-later），
//! 没有抄实现。和处理器无关，arm64 上也能测。

use crate::calls::Calls;
use base_nt::{info, Host, Memory, Status};
use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering};

/// 填进 `__wine_unixlib_handle` 的数。Wine 放的是 unix 侧函数表的地址；底座只要认得出是 ntdll 的
pub const HANDLE: u64 = u64::from_le_bytes(*b"keainie\x01");

/// Wine 的 `enum ntdll_unix_funcs`，x86_64 上 9 种
const NAMES: [&str; 9] = [
    "load_so_dll",
    "unwind_builtin_dll",
    "wine_dbg_write",
    "wine_server_call",
    "wine_server_fd_to_handle",
    "wine_server_handle_to_fd",
    "wine_spawnvp",
    "system_time_precise",
    "pe_module_loaded",
];
const DBG_WRITE: u32 = 2;
const SYSTEM_TIME_PRECISE: u32 = 7;
const PE_MODULE_LOADED: u32 = 8;

/// 一次调试输出最多写多少：Wine 一行一行地写，不会这么长；程序给的长度不能信
const LONGEST: usize = 0x1_0000;

/// 哪种说过了：最后一格给不认得的句柄
static TOLD: [AtomicBool; NAMES.len() + 2] = [const { AtomicBool::new(false) }; NAMES.len() + 2];

impl<H: Host, P> Calls<H, P> {
    /// 一次 unix 调用，返回状态码。还没做的返回 STATUS_NOT_IMPLEMENTED，每种在终端里说一次（和系统调用一样）。
    pub fn unix_call(&self, handle: u64, code: u32, args: u64) -> u32 {
        if handle != HANDLE {
            if !TOLD[NAMES.len() + 1].swap(true, Ordering::Relaxed) {
                eprintln!("底座不认得这个 unix 库：{handle:#x}（第一次是 {code} 号调用）");
            }
            return Status::NOT_IMPLEMENTED.0;
        }
        let status = match code {
            DBG_WRITE => return self.debug_write(args),
            SYSTEM_TIME_PRECISE => {
                let now = info::system_time(std::time::SystemTime::now());
                if self.memory.write(args, &now.to_le_bytes()) {
                    Status::SUCCESS
                } else {
                    Status::ACCESS_VIOLATION
                }
            }
            // Wine 在这里告诉 Rosetta 这一段是 x86_64 的代码。底座整个进程都是 x86_64 的，不用说
            PE_MODULE_LOADED => Status::SUCCESS,
            _ => Status::NOT_IMPLEMENTED,
        };
        if status == Status::NOT_IMPLEMENTED {
            let which = (code as usize).min(NAMES.len());
            if !TOLD[which].swap(true, Ordering::Relaxed) {
                let name = NAMES.get(code as usize).unwrap_or(&"不认得的编号");
                eprintln!("底座还没做这个 unix 调用：{name}（{code}）");
            }
        }
        status.0
    }

    /// 参数块是 `{ const char *str; unsigned int len; }`，写到终端的错误输出（Wine 也写到 2 号）。
    /// 和 Wine 一样返回写了几个字节。
    fn debug_write(&self, args: u64) -> u32 {
        let mut block = [0u8; 16];
        if !self.memory.read(args, &mut block) {
            return Status::ACCESS_VIOLATION.0;
        }
        let at = u64::from_le_bytes(block[..8].try_into().expect("8 个字节"));
        let len = (u32::from_le_bytes(block[8..12].try_into().expect("4 个字节")) as usize).min(LONGEST);
        let mut text = vec![0u8; len];
        if !self.memory.read(at, &mut text) {
            return Status::ACCESS_VIOLATION.0;
        }
        // 终端关了就算了：调试输出丢了不影响程序
        let _ = std::io::stderr().lock().write_all(&text);
        len as u32
    }
}
