// SPDX-License-Identifier: LGPL-2.1-or-later
//! Mac 的盘从开机起读写了多少（给 [`base_nt::control::whole`] 的 IOCTL_DISK_PERFORMANCE，性能计数器也从那里拿）。用苹果公开的 IOKit
//! （IOKitLib.h、storage/IOBlockStorageDriver.h：`Statistics` 那个字典里几样的名字），头一回有程序问才装进来。

use base_nt::control::whole::Counts;
use std::ffi::{c_void, CStr};
use std::sync::OnceLock;

type Ref = *const c_void;
type Port = u32;

/// 用到的几个函数，照头文件里的样子
struct Api {
    matching: extern "C" fn(*const libc::c_char) -> Ref,
    services: extern "C" fn(Port, Ref, *mut Port) -> i32,
    next: extern "C" fn(Port) -> Port,
    property: extern "C" fn(Port, Ref, Ref, u32) -> Ref,
    close: extern "C" fn(Port) -> i32,
    value: extern "C" fn(Ref, Ref) -> Ref,
    string: extern "C" fn(Ref, *const libc::c_char, u32) -> Ref,
    number: extern "C" fn(Ref, isize, *mut c_void) -> u8,
    release: extern "C" fn(Ref),
}

fn api() -> Option<&'static Api> {
    static API: OnceLock<Option<Api>> = OnceLock::new();
    API.get_or_init(|| {
        let framework = c"/System/Library/Frameworks/IOKit.framework/IOKit";
        // 安全：路径以 0 结尾；装进来的一直不关（IOKit 带着 CoreFoundation）
        if unsafe { libc::dlopen(framework.as_ptr(), libc::RTLD_NOW | libc::RTLD_GLOBAL) }.is_null() {
            return None;
        }
        // 安全：名字以 0 结尾
        let find = |name: &CStr| {
            let f = unsafe { libc::dlsym(libc::RTLD_DEFAULT, name.as_ptr()) };
            (!f.is_null()).then_some(f)
        };
        type F = *mut c_void;
        // 安全：每个函数照苹果头文件里的样子取
        unsafe {
            Some(Api {
                matching: std::mem::transmute::<F, extern "C" fn(*const libc::c_char) -> Ref>(find(
                    c"IOServiceMatching",
                )?),
                services: std::mem::transmute::<F, extern "C" fn(Port, Ref, *mut Port) -> i32>(find(
                    c"IOServiceGetMatchingServices",
                )?),
                next: std::mem::transmute::<F, extern "C" fn(Port) -> Port>(find(c"IOIteratorNext")?),
                property: std::mem::transmute::<F, extern "C" fn(Port, Ref, Ref, u32) -> Ref>(find(
                    c"IORegistryEntryCreateCFProperty",
                )?),
                close: std::mem::transmute::<F, extern "C" fn(Port) -> i32>(find(c"IOObjectRelease")?),
                value: std::mem::transmute::<F, extern "C" fn(Ref, Ref) -> Ref>(find(c"CFDictionaryGetValue")?),
                string: std::mem::transmute::<F, extern "C" fn(Ref, *const libc::c_char, u32) -> Ref>(find(
                    c"CFStringCreateWithCString",
                )?),
                number: std::mem::transmute::<F, extern "C" fn(Ref, isize, *mut c_void) -> u8>(find(
                    c"CFNumberGetValue",
                )?),
                release: std::mem::transmute::<F, extern "C" fn(Ref)>(find(c"CFRelease")?),
            })
        }
    })
    .as_ref()
}

/// 所有的盘加在一起；问不出来的全是 0。`idle`、`now` 由叫的人填
pub fn now() -> Counts {
    sample().unwrap_or_default()
}

fn sample() -> Option<Counts> {
    const UTF8: u32 = 0x0800_0100;
    const LONG_LONG: isize = 11;
    let api = api()?;
    let matching = (api.matching)(c"IOBlockStorageDriver".as_ptr());
    if matching.is_null() {
        return None;
    }
    let mut found = 0;
    // 字典交出去了，不用放
    if (api.services)(0, matching, &raw mut found) != 0 {
        return None;
    }
    let with = |name: &CStr, f: &dyn Fn(Ref) -> Ref| {
        let key = (api.string)(std::ptr::null(), name.as_ptr(), UTF8);
        if key.is_null() {
            return key;
        }
        let value = f(key);
        (api.release)(key);
        value
    };
    let mut all = Counts::default();
    loop {
        let driver = (api.next)(found);
        if driver == 0 {
            break;
        }
        let table = with(c"Statistics", &|key| (api.property)(driver, key, std::ptr::null(), 0));
        (api.close)(driver);
        if table.is_null() {
            continue;
        }
        let number = |name: &CStr| {
            let value = with(name, &|key| (api.value)(table, key));
            let mut out = 0i64;
            let told = !value.is_null() && (api.number)(value, LONG_LONG, (&raw mut out).cast()) != 0;
            if told {
                u64::try_from(out).unwrap_or(0)
            } else {
                0
            }
        };
        all.read += number(c"Bytes (Read)");
        all.written += number(c"Bytes (Write)");
        // 苹果给的是纳秒
        all.reading += number(c"Total Time (Read)") / 100;
        all.writing += number(c"Total Time (Write)") / 100;
        all.reads = all.reads.wrapping_add(number(c"Operations (Read)") as u32);
        all.writes = all.writes.wrapping_add(number(c"Operations (Write)") as u32);
        (api.release)(table);
    }
    (api.close)(found);
    Some(all)
}

#[cfg(test)]
mod tests {
    /// 开着的机器总读过盘
    #[test]
    fn the_mac_has_read_its_disk() {
        let (first, then) = (super::now(), super::now());
        assert!(first.read > 0 && first.reads > 0, "{first:?}");
        assert!(then.read >= first.read && then.written >= first.written, "{first:?} {then:?}");
    }
}
