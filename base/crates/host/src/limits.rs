// SPDX-License-Identifier: LGPL-2.1-or-later
//! Mac 进程的上限（ADR 0268「后来」）。
//!
//! 打开的文件：从访达、启动器开的 Mac 进程软上限只有 256（launchd 给的），底座每条线程还有一个 kqueue（ADR 0267、0268）。
//! 游戏开几十条线程、几百个资源文件、着色器缓存、网络连接，很快就答 EMFILE，Windows 程序看到的是随机的「打不开文件」。
//! 启动时把软上限抬到能抬的最高：硬上限和每个进程最多能开的（`sysctl kern.maxfilesperproc`）里小的那个；
//! 不行再照 `man setrlimit` 说的用 min(OPEN_MAX, 硬上限)。Wine 也在启动时抬（只当线索）。

use std::io;

/// `<sys/syslimits.h>` 的 OPEN_MAX（libc 这个 crate 里没有）
const OPEN_MAX: u64 = 10240;

/// 把能同时打开的文件数抬到最高，答抬到了多少（本来就够高的不动，答原来的）
pub fn more_open_files() -> io::Result<u64> {
    let mut limit = libc::rlimit { rlim_cur: 0, rlim_max: 0 };
    // 安全：往自己栈上的一个 rlimit 里写
    if unsafe { libc::getrlimit(libc::RLIMIT_NOFILE, &mut limit) } != 0 {
        return Err(io::Error::last_os_error());
    }
    let most = limit.rlim_max.min(files_per_process().unwrap_or(OPEN_MAX));
    let mut failed = io::Error::other("没抬");
    for wanted in [most, most.min(OPEN_MAX)] {
        if wanted <= limit.rlim_cur {
            return Ok(limit.rlim_cur);
        }
        let raised = libc::rlimit { rlim_cur: wanted, rlim_max: limit.rlim_max };
        // 安全：交一个 rlimit，只改软上限
        if unsafe { libc::setrlimit(libc::RLIMIT_NOFILE, &raised) } == 0 {
            return Ok(wanted);
        }
        failed = io::Error::last_os_error();
    }
    Err(failed)
}

/// 一个进程最多能开几个文件（`sysctl kern.maxfilesperproc`）
fn files_per_process() -> Option<u64> {
    let mut value: libc::c_int = 0;
    let mut size = std::mem::size_of::<libc::c_int>();
    // 安全：名字以 0 结尾，往一个 int 里写，size 是它的大小
    let read = unsafe {
        libc::sysctlbyname(
            c"kern.maxfilesperproc".as_ptr(),
            (&mut value as *mut libc::c_int).cast(),
            &mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    (read == 0 && value > 0).then_some(value as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_most_files_a_process_may_open_is_readable() {
        assert!(files_per_process().is_some_and(|most| most >= OPEN_MAX.min(256)));
    }
}
