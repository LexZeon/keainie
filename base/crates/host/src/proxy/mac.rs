// SPDX-License-Identifier: LGPL-2.1-or-later
//! Apple「SCDynamicStoreCopyProxies」「Proxies Entity Keys」。只按键取值，不枚举字典。
use super::{mpsc, Dictionary, OnceLock};
use std::ffi::{c_void, CStr, CString};
use std::ptr::null;

type Ref = *const c_void;
const UTF8: u32 = 0x08000100;

struct Api {
    library: usize,
    copy: extern "C" fn(Ref) -> Ref,
    release: extern "C" fn(Ref),
    kind: extern "C" fn(Ref) -> usize,
    string_id: extern "C" fn() -> usize,
    number_id: extern "C" fn() -> usize,
    array_id: extern "C" fn() -> usize,
    string: extern "C" fn(Ref, *const libc::c_char, u32) -> Ref,
    text: extern "C" fn(Ref, *mut libc::c_char, isize, u32) -> u8,
    length: extern "C" fn(Ref) -> isize,
    number: extern "C" fn(Ref, isize, *mut i64) -> u8,
    value: extern "C" fn(Ref, Ref) -> Ref,
    count: extern "C" fn(Ref) -> isize,
    item: extern "C" fn(Ref, isize) -> Ref,
}

// 同 late! 延迟找符号。通知接口可缺，不能因此连直接读取也失效。
macro_rules! symbol {
    ($lib:expr, $name:expr, $ty:ty) => {{
        let f = libc::dlsym($lib, $name.as_ptr());
        if f.is_null() {
            return None;
        }
        std::mem::transmute::<*mut c_void, $ty>(f)
    }};
}

fn load() -> Option<Api> {
    // 安全：只打开系统框架，保留到退出。函数签名照 SystemConfiguration 和 Core Foundation 的公开文档。
    unsafe {
        let lib = libc::dlopen(
            c"/System/Library/Frameworks/SystemConfiguration.framework/SystemConfiguration".as_ptr(),
            libc::RTLD_LOCAL | libc::RTLD_LAZY,
        );
        if lib.is_null() {
            return None;
        }
        Some(Api {
            library: lib as usize,
            copy: symbol!(lib, c"SCDynamicStoreCopyProxies", extern "C" fn(Ref) -> Ref),
            release: symbol!(lib, c"CFRelease", extern "C" fn(Ref)),
            kind: symbol!(lib, c"CFGetTypeID", extern "C" fn(Ref) -> usize),
            string_id: symbol!(lib, c"CFStringGetTypeID", extern "C" fn() -> usize),
            number_id: symbol!(lib, c"CFNumberGetTypeID", extern "C" fn() -> usize),
            array_id: symbol!(lib, c"CFArrayGetTypeID", extern "C" fn() -> usize),
            string: symbol!(lib, c"CFStringCreateWithCString", extern "C" fn(Ref, *const libc::c_char, u32) -> Ref),
            text: symbol!(lib, c"CFStringGetCString", extern "C" fn(Ref, *mut libc::c_char, isize, u32) -> u8),
            length: symbol!(lib, c"CFStringGetLength", extern "C" fn(Ref) -> isize),
            number: symbol!(lib, c"CFNumberGetValue", extern "C" fn(Ref, isize, *mut i64) -> u8),
            value: symbol!(lib, c"CFDictionaryGetValue", extern "C" fn(Ref, Ref) -> Ref),
            count: symbol!(lib, c"CFArrayGetCount", extern "C" fn(Ref) -> isize),
            item: symbol!(lib, c"CFArrayGetValueAtIndex", extern "C" fn(Ref, isize) -> Ref),
        })
    }
}

impl Api {
    fn get(&self, dict: Ref, key: &str) -> Option<Ref> {
        let name = CString::new(key).ok()?;
        let k = (self.string)(null(), name.as_ptr(), UTF8);
        if k.is_null() {
            return None;
        }
        let value = (self.value)(dict, k);
        (self.release)(k);
        (!value.is_null()).then_some(value)
    }

    fn read_string(&self, v: Ref) -> Option<String> {
        if v.is_null() || (self.kind)(v) != (self.string_id)() {
            return None;
        }
        let mut bytes = [0u8; 8192];
        if (self.text)(v, bytes.as_mut_ptr().cast(), bytes.len() as isize, UTF8) == 0 {
            return None;
        }
        let s = CStr::from_bytes_until_nul(&bytes).ok()?.to_str().ok()?;
        (s.encode_utf16().count() == (self.length)(v) as usize).then(|| s.into())
    }

    fn read_number(&self, v: Ref) -> Option<String> {
        let mut n = 0;
        // CFNumberType 的 kCFNumberSInt64Type。
        ((self.kind)(v) == (self.number_id)() && (self.number)(v, 4, &mut n) != 0).then(|| n.to_string())
    }
}

static API: OnceLock<Option<Api>> = OnceLock::new();
static SIGNAL: OnceLock<mpsc::SyncSender<()>> = OnceLock::new();

extern "C" fn changed(_: Ref, _: Ref, _: *mut c_void) {
    // SCDynamicStoreCallBack：只合并信号，队列上不碰注册表。
    if let Some(tx) = SIGNAL.get() {
        let _ = tx.try_send(());
    }
}

pub(super) fn subscribe() -> Option<mpsc::Receiver<()>> {
    let (tx, rx) = mpsc::sync_channel(1);
    SIGNAL.set(tx).ok()?;
    API.get_or_init(load).as_ref()?.attach()?;
    Some(rx)
}

impl Api {
    fn attach(&self) -> Option<()> {
        type Callback = extern "C" fn(Ref, Ref, *mut c_void);
        let lib = self.library as *mut c_void;
        // 安全：签名照 Apple SCDynamicStoreCreate、SCDynamicStoreKeyCreateProxies、
        // SCDynamicStoreSetNotificationKeys 和 SCDynamicStoreSetDispatchQueue。无借用的回调上下文。
        let (create, key, array, callbacks, keys, dispatch, queue, release) = unsafe {
            (
                symbol!(lib, c"SCDynamicStoreCreate", extern "C" fn(Ref, Ref, Callback, Ref) -> Ref),
                symbol!(lib, c"SCDynamicStoreKeyCreateProxies", extern "C" fn(Ref) -> Ref),
                symbol!(lib, c"CFArrayCreate", extern "C" fn(Ref, *const Ref, isize, Ref) -> Ref),
                libc::dlsym(lib, c"kCFTypeArrayCallBacks".as_ptr()),
                symbol!(lib, c"SCDynamicStoreSetNotificationKeys", extern "C" fn(Ref, Ref, Ref) -> u8),
                symbol!(lib, c"SCDynamicStoreSetDispatchQueue", extern "C" fn(Ref, Ref) -> u8),
                symbol!(libc::RTLD_DEFAULT, c"dispatch_queue_create", extern "C" fn(*const libc::c_char, Ref) -> Ref),
                symbol!(libc::RTLD_DEFAULT, c"dispatch_release", extern "C" fn(Ref)),
            )
        };
        if callbacks.is_null() {
            return None;
        }
        let label = c"keainie.proxy";
        let name = (self.string)(null(), label.as_ptr(), UTF8);
        if name.is_null() {
            return None;
        }
        let store = create(null(), name, changed, null());
        (self.release)(name);
        if store.is_null() {
            return None;
        }
        let attach = || {
            let k = key(null());
            if k.is_null() {
                return None;
            }
            // CFArrayCreate 使用 kCFTypeArrayCallBacks，数组保留键。
            let list = array(null(), &k, 1, callbacks);
            let ok = !list.is_null() && keys(store, list, null()) != 0;
            if !list.is_null() {
                (self.release)(list);
            }
            (self.release)(k);
            if !ok {
                return None;
            }
            let q = queue(label.as_ptr(), null());
            if q.is_null() {
                return None;
            }
            let ok = dispatch(store, q) != 0;
            release(q);
            ok.then_some(())
        };
        // 成功时会话留到进程退出。派发队列由会话保留。
        let result = attach();
        if result.is_none() {
            (self.release)(store);
        }
        result
    }
}

pub(super) fn read() -> Option<Dictionary> {
    let a = API.get_or_init(load).as_ref()?;
    let dict = (a.copy)(null());
    if dict.is_null() {
        return None;
    }
    let mut d = Dictionary::default();
    for key in [
        "HTTPEnable",
        "HTTPPort",
        "HTTPSEnable",
        "HTTPSPort",
        "SOCKSEnable",
        "SOCKSPort",
        "ProxyAutoConfigEnable",
        "ProxyAutoDiscoveryEnable",
        "ExcludeSimpleHostnames",
    ] {
        if let Some(n) = a.get(dict, key).and_then(|v| a.read_number(v)) {
            d.fields.insert(key, n);
        }
    }
    for key in ["HTTPProxy", "HTTPSProxy", "SOCKSProxy", "ProxyAutoConfigURLString"] {
        if let Some(s) = a.get(dict, key).and_then(|v| a.read_string(v)) {
            d.fields.insert(key, s);
        }
    }
    if let Some(list) = a.get(dict, "ExceptionsList").filter(|v| (a.kind)(*v) == (a.array_id)()) {
        for i in 0..(a.count)(list).min(1024) {
            if let Some(s) = a.read_string((a.item)(list, i)) {
                d.exceptions.push(s);
            }
        }
    }
    (a.release)(dict);
    Some(d)
}
