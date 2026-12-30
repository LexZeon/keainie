// SPDX-License-Identifier: LGPL-2.1-or-later
//! 电池还剩多少、插着电没有（给 [`crate::calls`] 的 NtPowerInformation）。用苹果公开的 IOPowerSources
//! （IOKit/ps/IOPowerSources.h、IOPSKeys.h：`IOPSCopyPowerSourcesInfo` 这几个函数、字典里几样的名字），头一回有程序问才装进来。

use std::ffi::{c_void, CStr};
use std::sync::OnceLock;

type Ref = *const c_void;

/// 用到的几个函数，照头文件里的样子
struct Api {
    info: extern "C" fn() -> Ref,
    list: extern "C" fn(Ref) -> Ref,
    describe: extern "C" fn(Ref, Ref) -> Ref,
    count: extern "C" fn(Ref) -> isize,
    item: extern "C" fn(Ref, isize) -> Ref,
    value: extern "C" fn(Ref, Ref) -> Ref,
    string: extern "C" fn(Ref, *const libc::c_char, u32) -> Ref,
    same: extern "C" fn(Ref, Ref) -> u8,
    number: extern "C" fn(Ref, isize, *mut c_void) -> u8,
    truth: extern "C" fn(Ref) -> u8,
    release: extern "C" fn(Ref),
}

/// 现在的样子。没有电池的 `percent` 是 None
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Battery {
    pub plugged: bool,
    pub percent: Option<u32>,
    pub charging: bool,
    /// 还能用几分钟；还没算出来、插着电的 None
    pub minutes: Option<u32>,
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
        // 安全：每个函数照苹果头文件里的样子取
        unsafe {
            Some(Api {
                info: std::mem::transmute::<*mut c_void, extern "C" fn() -> Ref>(find(c"IOPSCopyPowerSourcesInfo")?),
                list: std::mem::transmute::<*mut c_void, extern "C" fn(Ref) -> Ref>(find(c"IOPSCopyPowerSourcesList")?),
                describe: std::mem::transmute::<*mut c_void, extern "C" fn(Ref, Ref) -> Ref>(find(
                    c"IOPSGetPowerSourceDescription",
                )?),
                count: std::mem::transmute::<*mut c_void, extern "C" fn(Ref) -> isize>(find(c"CFArrayGetCount")?),
                item: std::mem::transmute::<*mut c_void, extern "C" fn(Ref, isize) -> Ref>(find(
                    c"CFArrayGetValueAtIndex",
                )?),
                value: std::mem::transmute::<*mut c_void, extern "C" fn(Ref, Ref) -> Ref>(find(
                    c"CFDictionaryGetValue",
                )?),
                string: std::mem::transmute::<*mut c_void, extern "C" fn(Ref, *const libc::c_char, u32) -> Ref>(find(
                    c"CFStringCreateWithCString",
                )?),
                same: std::mem::transmute::<*mut c_void, extern "C" fn(Ref, Ref) -> u8>(find(c"CFEqual")?),
                number: std::mem::transmute::<*mut c_void, extern "C" fn(Ref, isize, *mut c_void) -> u8>(find(
                    c"CFNumberGetValue",
                )?),
                truth: std::mem::transmute::<*mut c_void, extern "C" fn(Ref) -> u8>(find(c"CFBooleanGetValue")?),
                release: std::mem::transmute::<*mut c_void, extern "C" fn(Ref)>(find(c"CFRelease")?),
            })
        }
    })
    .as_ref()
}

/// 问 Mac 现在的样子；问不出来的当插着电、没有电池（台式机就是这样）
pub fn now() -> Battery {
    sample().unwrap_or(Battery { plugged: true, percent: None, charging: false, minutes: None })
}

// IOPSCopyPowerSourcesInfo：拿不到快照时不拿台式机的缺省值当成刚接上电。
pub(crate) fn sample() -> Option<Battery> {
    let api = api()?;
    let info = (api.info)();
    if info.is_null() {
        return None;
    }
    let list = (api.list)(info);
    let mut found = None;
    let count = if list.is_null() { 0 } else { (api.count)(list) };
    for i in 0..count {
        // 字典归 info 管，不用另放
        let source = (api.describe)(info, (api.item)(list, i));
        if source.is_null() {
            continue;
        }
        if let Some(battery) = read(api, source) {
            found = Some(battery);
            break;
        }
    }
    if !list.is_null() {
        (api.release)(list);
    }
    (api.release)(info);
    found
}

/// 一个电源的字典；不是装在机器里的电池（外接的 UPS）答 None
fn read(api: &Api, source: Ref) -> Option<Battery> {
    const UTF8: u32 = 0x0800_0100;
    const INT: isize = 9;
    let text = |text: &CStr| (api.string)(std::ptr::null(), text.as_ptr(), UTF8);
    let with = |name: &CStr, f: &dyn Fn(Ref) -> Option<i32>| {
        let key = text(name);
        if key.is_null() {
            return None;
        }
        let value = (api.value)(source, key);
        (api.release)(key);
        if value.is_null() {
            None
        } else {
            f(value)
        }
    };
    let is = |name: &CStr, what: &CStr| {
        with(name, &|value| {
            let other = text(what);
            let same = !other.is_null() && (api.same)(value, other) != 0;
            if !other.is_null() {
                (api.release)(other);
            }
            Some(same.into())
        }) == Some(1)
    };
    let number = |name: &CStr| {
        with(name, &|value| {
            let mut out = 0i32;
            ((api.number)(value, INT, (&raw mut out).cast()) != 0).then_some(out)
        })
    };
    let truth = |name: &CStr| with(name, &|value| Some((api.truth)(value).into())) == Some(1);
    if !is(c"Type", c"InternalBattery") {
        return None;
    }
    let (left, full) = (number(c"Current Capacity")?.max(0), number(c"Max Capacity")?.max(1));
    let plugged = is(c"Power Source State", c"AC Power");
    // 还没算出来是 -1
    let minutes = number(c"Time to Empty").and_then(|minutes| u32::try_from(minutes).ok()).filter(|_| !plugged);
    let percent = (i64::from(left) * 100 / i64::from(full)).clamp(0, 100) as u32;
    Some(Battery { plugged, percent: Some(percent), charging: truth(c"Is Charging"), minutes })
}

#[cfg(test)]
mod tests {
    /// 台式机没有电池，笔记本有：两种都说得通
    #[test]
    fn the_mac_says_something_sensible() {
        let battery = super::now();
        assert!(battery.percent.is_none_or(|percent| percent <= 100), "{battery:?}");
        assert!(battery.percent.is_some() || battery.plugged && !battery.charging, "{battery:?}");
        assert!(battery.minutes.is_none() || !battery.plugged, "{battery:?}");
    }
}
