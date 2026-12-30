// SPDX-License-Identifier: LGPL-2.1-or-later
//! 补丁 0389、0805。照 0079 走本进程的同步请求，32 和 64 位都是两个 DWORD 加一个 ULONGLONG；
//! 回收时后面还能再跟两个 ULONGLONG：挪到了哪写在哪里、放得下几个字（带结尾的零），问不出、放不下的写空的。
//! count 非零是回收；零时问能不能弹窗，给了缓冲区则只问测试目录的盘符路径。

use super::*;
use crate::files::trash;

pub(super) const MESSAGE: u32 = 0x4b54_5253;

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    pub(super) fn trash_request(&self, at: u64, size: u64) -> Option<()> {
        let mut header = [0; 16];
        let mut place = [0; 16];
        let asks = size == 32 && self.memory.read(at.checked_add(16)?, &mut place);
        if !(size == 16 || asks) || !self.memory.read(at, &mut header) {
            return None;
        }
        let [to, room] = [0, 8].map(|i| u64::from_le_bytes(place[i..i + 8].try_into().unwrap()));
        let count = u32::from_le_bytes(header[..4].try_into().ok()?) as usize;
        let ptr = u64::from_le_bytes(header[8..].try_into().ok()?);
        let result: u32 = if count != 0 {
            if count > 32767 {
                return None;
            }
            let bytes = self.program_bytes(ptr, count * 2)?;
            let path = clipboard::dos_path(bytes.as_chunks::<2>().0.iter().map(|v| u16::from_le_bytes(*v)))?;
            match trash::recycle(&self.drives, &path) {
                Ok(moved) => {
                    let name = self.drives.windows_path(&moved).unwrap_or_default();
                    let mut units: Vec<u16> = name.encode_utf16().chain([0]).collect();
                    if units.len() as u64 > room {
                        units = vec![0];
                    }
                    if room != 0 {
                        self.memory.write(to, &units.iter().flat_map(|unit| unit.to_le_bytes()).collect::<Vec<_>>());
                    }
                    1
                }
                Err(why) => why as u32,
            }
        } else if ptr != 0 {
            let bin = trash::substitute()?;
            if !bin.is_absolute() || !bin.symlink_metadata().ok()?.is_dir() {
                return None;
            }
            let path = self.drives.windows_path(&bin)?;
            let bytes: Vec<_> = path.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
            if bytes.len() > 260 * 2 || !self.memory.write(ptr, &bytes) {
                return None;
            }
            1
        } else if trash::substitute().is_some() && crate::cocoa::headless() {
            3
        } else if crate::cocoa::headless() {
            2
        } else {
            1
        };
        self.memory.write(at.checked_add(4)?, &result.to_le_bytes()).then_some(())
    }
}
