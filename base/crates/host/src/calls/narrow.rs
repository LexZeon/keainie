// SPDX-License-Identifier: LGPL-2.1-or-later
//! 32 位程序发的、lParam 指着一个结构的消息（WM_DRAWITEM、WM_WINDOWPOSCHANGED 这些）。
//!
//! 结构里有句柄、指针的，32 位和 64 位摆法不一样。借来的 wow64win.dll 收到 SendMessage 时，把 32 位的结构换成 64 位的摆在自己的
//! 栈上，再拿那个地址来问底座（照 Wine 的 dlls/wow64win/user.c，LGPL，只看了接口）。所以：
//! - 不能照平常的快路把窗口过程和参数交回去让 user32.dll 自己调：那个地址 32 位代码够不着，回去以后那块也没了；
//! - 要底座调窗口过程，结构的内容接在参数块后面带去（和系统自己发的消息一样），wow64win.dll 路上换回 32 位的样子。
//!
//! 认法不看是谁发的：32 位程序自己的地址都在 4 GB 以下，超过的就是这种临时的。

use super::*;
use base_nt::letter::{Answer, How, Letter};
use base_nt::window::{WM_CREATE, WM_NCCALCSIZE, WM_NCCREATE, WM_WINDOWPOSCHANGED, WM_WINDOWPOSCHANGING};

const WM_DRAWITEM: u32 = 0x2b;
const WM_MEASUREITEM: u32 = 0x2c;
const WM_DELETEITEM: u32 = 0x2d;
const WM_COMPAREITEM: u32 = 0x39;
const WM_COPYDATA: u32 = 0x4a;
const WM_HELP: u32 = 0x53;
const WM_GETDLGCODE: u32 = 0x87;
const CB_GETCOMBOBOXINFO: u32 = 0x164;
const WM_NEXTMENU: u32 = 0x213;
const WM_MDICREATE: u32 = 0x220;

/// NCCALCSIZE_PARAMS（三个矩形、一个指针）和它指着的 WINDOWPOS，64 位的大小
const NCCALCSIZE: usize = 56;
const WINDOWPOS: usize = 40;
/// 数据不超过这么多的 WM_COPYDATA 接在后面，再多的 user32.dll 照原来的指针读（照 Wine 的 user32 的 `unpack_message`）
const COPIED: u64 = 2048;
/// 字符串最多读多少
const LONGEST: usize = 0x1_0000;

/// 这种消息的 `lparam` 指着的一块要留在高处、换过再交给 32 位代码；不是的两边摆法一样
pub(super) fn is_known(message: u32, wparam: u64) -> bool {
    size_of(message, wparam) != 0
}

pub(super) fn is_temporary(lparam: u64) -> bool {
    lparam > u64::from(u32::MAX) && base_nt::wow::is_on()
}

/// 64 位的结构有多大（文档各消息指着的结构）；0 是没做的
fn size_of(message: u32, wparam: u64) -> usize {
    match message {
        WM_NCCREATE | WM_CREATE => 80,
        WM_NCCALCSIZE if wparam != 0 => NCCALCSIZE,
        WM_WINDOWPOSCHANGING | WM_WINDOWPOSCHANGED => WINDOWPOS,
        WM_DRAWITEM | CB_GETCOMBOBOXINFO => 64,
        WM_MEASUREITEM | WM_DELETEITEM => 32,
        WM_COMPAREITEM | WM_MDICREATE => 56,
        WM_COPYDATA | WM_NEXTMENU => 24,
        WM_HELP => 40,
        WM_GETDLGCODE => 48,
        _ => 0,
    }
}

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// 给别的线程的一封信。结构的内容这时就打包带上：它在发的人的栈上，不等答案的（SendNotifyMessage）、等过了时间的回去就没了。
    /// 窗口过程改了的，等到了答案的人自己写回（[`Calls::written_back`]），没等到的就不写
    #[allow(clippy::too_many_arguments)]
    pub(super) fn letter(
        &self,
        hwnd: u32,
        message: u32,
        wparam: u64,
        lparam: u64,
        ansi: bool,
        how: How,
        me: u64,
    ) -> Letter {
        // wparams.c 的 broadcast_notify_1a、1b：返回后才调用，不能留下发送方或跨进程参数块里的指针。
        let mut packed = Vec::new();
        if how == How::Notify && matches!(message, 0x1a | 0x1b) && lparam != 0 {
            self.append_text(&mut packed, lparam, ansi);
        } else {
            packed = self.narrow_packed(message, wparam, lparam, ansi);
        }
        let there = super::abroad::sent(message, wparam);
        let mut letter = Letter::new(hwnd, message, there, lparam, &packed, ansi, how, me);
        letter.lend(super::abroad::lent());
        letter
    }

    /// [`Calls::letter`] 等到了答案
    pub(super) fn written_back(&self, message: u32, wparam: u64, lparam: u64, (result, data): Answer) -> i64 {
        if is_temporary(lparam) {
            self.narrow_answered(message, wparam, lparam, &data);
        }
        result
    }

    /// 要接在参数块后面的；不是临时换出来的结构答空的
    pub(super) fn narrow_packed(&self, message: u32, wparam: u64, lparam: u64, ansi: bool) -> Vec<u8> {
        if !is_temporary(lparam) {
            return Vec::new();
        }
        let size = size_of(message, wparam);
        if size == 0 {
            self.not_done("NtUserMessageCall", message, Some("32 位程序发的这种消息带的结构还不会换"));
            return Vec::new();
        }
        let mut packed = vec![0u8; size];
        if !self.memory.read(lparam, &mut packed) {
            return Vec::new();
        }
        let word = |packed: &[u8], at: usize| u64::from_le_bytes(packed[at..at + 8].try_into().unwrap_or_default());
        // 指针指着的东西也接上，次序照 user32.dll 拆的时候
        match message {
            WM_NCCALCSIZE => self.append(&mut packed, 48, WINDOWPOS),
            WM_COPYDATA => {
                let (length, data) = (word(&packed, 8) & 0xffff_ffff, word(&packed, 16));
                if data != 0 && length <= COPIED {
                    self.append(&mut packed, 16, length as usize);
                }
            }
            // CREATESTRUCT 先标题后类名，MDICREATESTRUCT 先类名后标题；不到 0x10000 的是原子、资源号
            WM_NCCREATE | WM_CREATE | WM_MDICREATE => {
                let fields = if message == WM_MDICREATE { [0, 8] } else { [56, 64] };
                for text in fields.map(|at| word(&packed, at)).into_iter().filter(|at| *at > 0xffff) {
                    self.append_text(&mut packed, text, ansi);
                }
            }
            _ => {}
        }
        packed
    }

    /// 把 `field` 那一格指着的 `size` 个字节接在后面，读不了的填 0
    fn append(&self, packed: &mut Vec<u8>, field: usize, size: usize) {
        let at = u64::from_le_bytes(packed[field..field + 8].try_into().unwrap_or_default());
        let mut more = vec![0u8; size];
        self.memory.read(at, &mut more);
        packed.extend(more);
    }

    /// 接一个以 0 结尾的字符串，连同结尾的 0
    fn append_text(&self, packed: &mut Vec<u8>, at: u64, ansi: bool) {
        let step = if ansi { 1 } else { 2 };
        let mut letter = [0u8; 2];
        for i in 0..LONGEST {
            if !self.memory.read(at.saturating_add((i * step) as u64), &mut letter[..step])
                || letter[..step] == [0u8; 2][..step]
            {
                break;
            }
            packed.extend(&letter[..step]);
        }
        packed.extend(&[0u8; 2][..step]);
    }

    /// 窗口过程答完了，带回来的（已经换回 64 位的样子）写回那个临时的结构，wow64win.dll 再写回程序的。
    /// 只有这几种程序能改（文档各消息的说明）
    pub(super) fn narrow_answered(&self, message: u32, wparam: u64, lparam: u64, data: &[u8]) {
        let size = size_of(message, wparam);
        match message {
            WM_NCCALCSIZE if data.len() >= NCCALCSIZE + WINDOWPOS => {
                self.memory.write(lparam, &data[..48]);
                if let Some(at) = self.memory.read_i64(lparam + 48) {
                    self.memory.write(at as u64, &data[NCCALCSIZE..NCCALCSIZE + WINDOWPOS]);
                }
            }
            WM_MEASUREITEM | WM_WINDOWPOSCHANGING | WM_WINDOWPOSCHANGED | WM_NEXTMENU | CB_GETCOMBOBOXINFO
                if data.len() >= size =>
            {
                self.memory.write(lparam, &data[..size]);
            }
            _ => {}
        }
    }
}
