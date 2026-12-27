// SPDX-License-Identifier: LGPL-2.1-or-later
//! VkSubmitInfo、VkSubmitInfo2、VkPresentInfoKHR。winevulkan 的 thunk 已经复制了
//! 提交的参数和命令缓冲、信号量数组（win32u/vulkan.c 的调用约定），只在副本上换。

use super::*;

#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct Present {
    header: Header,
    wait_count: u32,
    wait: *mut usize,
    count: u32,
    swaps: *mut usize,
    indices: usize,
    results: usize,
}
#[repr(C)]
pub(super) struct Submit {
    header: Header,
    wait_count: u32,
    wait: *mut usize,
    stages: usize,
    count: u32,
    commands: *mut usize,
    signal_count: u32,
    signal: *mut usize,
}
#[repr(C)]
pub(super) struct Submit2 {
    header: Header,
    flags: u32,
    wait_count: u32,
    wait: *mut SemaphoreInfo,
    count: u32,
    commands: *mut CommandInfo,
    signal_count: u32,
    signal: *mut SemaphoreInfo,
}
#[repr(C)]
struct SemaphoreInfo {
    header: Header,
    semaphore: usize,
    value: u64,
    stages: u64,
    index: u32,
}
#[repr(C)]
struct CommandInfo {
    header: Header,
    command: usize,
    mask: u32,
}

unsafe fn handles(first: *mut usize, count: u32) {
    for n in 0..count as usize {
        let at = first.add(n);
        *at = host(*at);
    }
}
unsafe fn command(buffer: usize) -> usize {
    (*from_client::<Object>(buffer)).host
}

pub(super) unsafe extern "C" fn present(client: usize, info: &Present) -> i32 {
    let q = &*from_client::<Queue>(client);
    let call = proc_at!((*q.device).f.vkQueuePresentKHR, (usize, &Present) -> i32, ABSENT);
    handles(info.wait, info.wait_count);
    // pSwapchains 也可能指向程序自己的数组。通常只有一条，不用分配。
    let mut one;
    let mut many = Vec::new();
    let swaps = if info.count == 1 {
        one = host(*info.swaps);
        &raw mut one
    } else {
        if many.try_reserve_exact(info.count as usize).is_err() {
            return NO_MEMORY;
        }
        for n in 0..info.count as usize {
            many.push(host(*info.swaps.add(n)));
        }
        many.as_mut_ptr()
    };
    call(q.obj.host, &Present { swaps, ..*info })
}

pub(super) unsafe extern "C" fn submit(client: usize, count: u32, first: *mut Submit, fence: usize) -> i32 {
    let q = &*from_client::<Queue>(client);
    let call = proc_at!((*q.device).f.vkQueueSubmit, (usize, u32, *mut Submit, usize) -> i32, ABSENT);
    for n in 0..count as usize {
        let s = &mut *first.add(n);
        handles(s.wait, s.wait_count);
        handles(s.signal, s.signal_count);
        for n in 0..s.count as usize {
            let at = s.commands.add(n);
            *at = command(*at);
        }
    }
    call(q.obj.host, count, first, host(fence))
}

unsafe fn send(q: &Queue, count: u32, first: *mut Submit2, fence: usize, at: usize) -> i32 {
    let call = proc_at!(at, (usize, u32, *mut Submit2, usize) -> i32, ABSENT);
    for n in 0..count as usize {
        let s = &mut *first.add(n);
        for (start, length) in [(s.wait, s.wait_count), (s.signal, s.signal_count)] {
            for n in 0..length as usize {
                let p = &mut *start.add(n);
                p.semaphore = host(p.semaphore);
            }
        }
        for n in 0..s.count as usize {
            let p = &mut *s.commands.add(n);
            p.command = command(p.command);
        }
    }
    call(q.obj.host, count, first, host(fence))
}

pub(super) unsafe extern "C" fn submit2(client: usize, count: u32, first: *mut Submit2, fence: usize) -> i32 {
    let q = &*from_client::<Queue>(client);
    send(q, count, first, fence, (*q.device).f.vkQueueSubmit2)
}
pub(super) unsafe extern "C" fn submit2_khr(client: usize, count: u32, first: *mut Submit2, fence: usize) -> i32 {
    let q = &*from_client::<Queue>(client);
    send(q, count, first, fence, (*q.device).f.vkQueueSubmit2KHR)
}

#[cfg(test)]
mod tests {
    use super::*;

    unsafe extern "C" fn empty(_: usize, _: *const c_char) -> usize {
        0
    }

    unsafe extern "C" fn check_submit(q: usize, n: u32, s: *mut Submit, fence: usize) -> i32 {
        if q == 12 && n == 1 && fence == 14 && *(*s).commands == 15 && *(*s).signal == 16 {
            0
        } else {
            INIT
        }
    }

    unsafe extern "C" fn check_present(q: usize, p: &Present) -> i32 {
        if q == 12 && *p.wait == 16 && *p.swaps == 17 && *p.swaps.add(1) == 18 {
            0
        } else {
            INIT
        }
    }

    #[test]
    fn dispatchable_and_plain_handles_are_changed_at_different_depths() {
        // 照 winevulkan 创建命令缓冲的办法留两层，交换链、信号量、栅栏只有一层。
        let header = Header { kind: 0, next: null() };
        let mut f = unsafe { DeviceFns::load(0, empty) };
        f.vkQueueSubmit = check_submit as *const () as usize;
        f.vkQueuePresentKHR = check_present as *const () as usize;
        let d = Device { obj: Object::new(11, 0), physical: null(), extensions: [0; 12], f, count: 0, queues: [] };
        let queue =
            Queue { obj: Object::new(12, 0), device: &d, info: QueueInfo { header, flags: 0, family: 0, index: 0 } };
        let pe = Client { magic: 0, unix: (&raw const queue) as usize };
        let client = (&raw const pe) as usize;
        let [fence, buffer, sem, first, second] = [14, 15, 16, 17, 18].map(|n| Object::new(n, 0));
        let cmd = Client { magic: 0, unix: (&raw const buffer) as usize };
        let mut command = (&raw const cmd) as usize;
        let mut signal = (&raw const sem) as usize;
        let mut wait = signal;
        let mut s = Submit {
            header,
            wait_count: 0,
            wait: std::ptr::null_mut(),
            stages: 0,
            count: 1,
            commands: &raw mut command,
            signal_count: 1,
            signal: &raw mut signal,
        };
        let mut swaps = [(&raw const first) as usize, (&raw const second) as usize];
        let original = swaps;
        let p = Present {
            header,
            wait_count: 1,
            wait: &raw mut wait,
            count: 2,
            swaps: swaps.as_mut_ptr(),
            indices: 0,
            results: 0,
        };
        // 安全：以上对象和数组一直留到两个调用都结束。
        unsafe {
            assert_eq!(submit(client, 1, &raw mut s, (&raw const fence) as usize), 0);
            assert_eq!(present(client, &p), 0);
        }
        assert_eq!(swaps, original);
    }
}
