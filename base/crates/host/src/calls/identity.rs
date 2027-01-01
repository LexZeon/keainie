// SPDX-License-Identifier: LGPL-2.1-or-later
//! 一个进程「是哪一个」：次序号（第 92 类）和一整份来历（第 64 类：起动钥、什么时候起的、谁的、哪个映像、命令行），
//! 系统里装着哪些驱动（查系统的第 11 类）、每个处理器在内核里用掉的周期（第 108 类）。任务管理器一类的软件一开就问。
//! 都没有公开文档，各栏放在哪照真 Windows 的答案对出来（tools/nt-answers/twenty/procmore.c）。

use super::*;
use crate::times;

pub(super) const SEQUENCE: u32 = 92;
pub(super) const IDENTITY: u32 = 64;
/// 来历那一份的头多大；后面依次是用户的 SID、映像的设备路径、包名、包里哪个应用、命令行
const HEAD: usize = 0x60;
/// 这台「电脑」开过几次机。起动钥的高 16 位是它；次序号由时间来、不会重，所以总说 1
const BOOT: u64 = 1;
/// 2020-01-01（FILETIME）
const SINCE: u64 = 132_223_104_000_000_000;

/// 第几个起的：真 Windows 是一个一直往上数的数。这里的进程没有一个地方一起数，照起的时间来：先起的小、不会重、谁来问都一样，
/// 一格 12.8 微秒，48 位里放得下一百多年
pub(crate) fn sequence(created: u64) -> u64 {
    created.saturating_sub(SINCE) >> 7
}

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    pub(super) fn query_process_identity(&self, a: &Arguments) -> Result<(), Status> {
        use base_nt::process::Process as _;
        let (class, buffer, length, need_at) = (a.get(1) as u32, a.get(2), a.get(3) & 0xffff_ffff, a.get(4));
        if class == SEQUENCE && length != 8 {
            return Err(Status::INFO_LENGTH_MISMATCH);
        }
        let other = process::which(&self.handles, a.handle(0), info::QUERY_PROCESS)?;
        let created = match &other {
            Some(other) => other.times().ok_or(Status::NOT_IMPLEMENTED)?.created,
            None => times::process_started(),
        };
        // 桌面、外壳都是开机时开始的，两个不能一样（[`crate::progman::nth`]）
        let nth = match &other {
            Some(other) if other.peb() == 0 && other.exit_code().is_none() => crate::progman::nth(other.id()),
            _ => sequence(created),
        };
        if class == SEQUENCE {
            return self.give(buffer, length, need_at, &info::Answer::bytes(&nth.to_le_bytes()));
        }
        // 命令行、映像的头在它自己的内存里：在跑的别的进程自己答，结束了的只剩名字
        let ended = match &other {
            // 桌面、外壳这两个没有自己的内存（[`crate::progman`]），知道的就这么多
            Some(other) if other.exit_code().is_none() && other.peb() != 0 => return Err(Status::NOT_IMPLEMENTED),
            other => other.as_ref(),
        };
        let (image, command, stamp) = match ended {
            Some(other) => {
                let image: Option<Vec<u16>> = other.image().map(|image| image.encode_utf16().collect());
                let command = image.clone().filter(|_| other.peb() == 0).unwrap_or_default();
                (image, command, [0; 2])
            }
            None => (self.image_path().ok(), self.own_command_line()?, self.own_image_stamp()),
        };
        // csrss.exe 是系统自己的（S-1-5-18）
        let user = match ended {
            Some(other) if other.peb() == 0 && other.token().is_err() => base_nt::token::Sid::new(5, &[18]).bytes(),
            _ => self.token.user().bytes(),
        };
        let id = ended.map_or_else(|| base_nt::process::id_from_mac(std::process::id()), |other| other.id());
        let booted = now().saturating_sub(counter());
        let up = created.saturating_sub(booted);
        let text = |units: &[u16]| -> Vec<u8> { units.iter().chain(&[0]).flat_map(|u| u.to_le_bytes()).collect() };
        let parts =
            [user, text(&image.map_or_else(Vec::new, |i: Vec<u16>| tuning::device_path(&i))), text(&[]), text(&[])];

        let mut all = Vec::with_capacity(0x200);
        for word in [HEAD as u32, id] {
            all.extend(word.to_le_bytes());
        }
        for word in [BOOT << 48 | nth, created, up, up, nth, 10_000_000] {
            all.extend(word.to_le_bytes());
        }
        for word in [base_nt::names::SESSION, BOOT as u32, stamp[0], stamp[1]] {
            all.extend(word.to_le_bytes());
        }
        let mut at = HEAD;
        for part in &parts {
            all.extend((at as u32).to_le_bytes());
            at += part.len();
        }
        all.extend((at as u32).to_le_bytes());
        all.resize(HEAD, 0);
        for part in parts.iter().chain(&[text(&command)]) {
            all.extend(part);
        }

        if need_at != 0 && !self.memory.write(need_at, &(all.len() as u32).to_le_bytes()) {
            return Err(Status::ACCESS_VIOLATION);
        }
        if length < HEAD as u64 {
            return Err(Status::INFO_LENGTH_MISMATCH);
        }
        let room = all.len().min(length as usize);
        if !self.memory.write(buffer, &all[..room]) {
            return Err(Status::ACCESS_VIOLATION);
        }
        if room < all.len() {
            Err(Status::BUFFER_OVERFLOW)
        } else {
            Ok(())
        }
    }

    fn own_command_line(&self) -> Result<Vec<u16>, Status> {
        let parameters = self.memory.read_i64(self.this_process().peb + 0x20).ok_or(Status::ACCESS_VIOLATION)? as u64;
        self.unicode_string(parameters + 0x70)
    }

    /// 主 exe 头里的校验和、时间戳（文档「IMAGE_FILE_HEADER」「IMAGE_OPTIONAL_HEADER64」，两种位数的校验和都在第 64 个字节）
    fn own_image_stamp(&self) -> [u32; 2] {
        let word = |at: u64| {
            let mut bytes = [0; 4];
            self.memory.read(at, &mut bytes).then(|| u32::from_le_bytes(bytes))
        };
        let home = self.memory.read_i64(self.this_process().peb + 0x10).unwrap_or(0) as u64;
        let stamp = || {
            let header = home + u64::from(word(home + 0x3c)?);
            Some([word(header + 0x58)?, word(header + 8)?])
        };
        stamp().unwrap_or([0; 2])
    }
}

/// 装着的驱动（Wine 的 winternl.h 的 RTL_PROCESS_MODULES）：个数，再一格 296 个字节。借来的那份里真有的几个，地址和大小和 Wine 的
/// 一样编；头一个是内核自己、第二个是 hal.dll，标志、名字从第几个字开始都照真 Windows
pub(super) fn drivers() -> Vec<u8> {
    const NAMES: [&str; 8] = [
        "system32\\ntoskrnl.exe",
        "system32\\hal.dll",
        "System32\\drivers\\fltmgr.sys",
        "System32\\Drivers\\cng.sys",
        "System32\\drivers\\mountmgr.sys",
        "system32\\drivers\\ndis.sys",
        "system32\\drivers\\NETIO.SYS",
        "system32\\drivers\\HTTP.sys",
    ];
    let mut all = (NAMES.len() as u64).to_le_bytes().to_vec();
    for (i, name) in NAMES.iter().enumerate() {
        let name = format!("\\SystemRoot\\{name}");
        let file = name.rfind('\\').map_or(0, |at| at + 1) as u16;
        let flags: u32 = if i == 0 { 0x0880_4000 } else { 0x0800_4000 };
        for word in [0, 0, 0xffff_f800_0000_0000 + 0x20_0000 * i as u64] {
            all.extend(word.to_le_bytes());
        }
        all.extend([0x20_0000, flags].iter().flat_map(|word| word.to_le_bytes()));
        all.extend([i as u16, 0, 1, file].iter().flat_map(|word| word.to_le_bytes()));
        all.extend(name.as_bytes());
        all.resize(all.len() + 256 - name.len(), 0);
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 一直往上、四十八位里放得下；起动钥的高 16 位不会被它盖住
    #[test]
    fn the_order_follows_the_time() {
        let (now, later) = (134_400_000_000_000_000, 134_400_000_000_000_000 + 128);
        assert_eq!(sequence(later), sequence(now) + 1);
        assert!(sequence(now + 100 * 365 * 86_400 * 10_000_000) < 1 << 48);
    }

    #[test]
    fn a_driver_takes_296_bytes() {
        let all = drivers();
        assert_eq!(all.len(), 8 + 8 * 296);
        let name = &all[8 + 40..8 + 40 + 256];
        let start = usize::from(u16::from_le_bytes([all[8 + 38], all[8 + 39]]));
        assert!(name[start..].starts_with(b"ntoskrnl.exe\0"));
    }
}
