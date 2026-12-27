// SPDX-License-Identifier: LGPL-2.1-or-later
//! Carbon Event Manager「RegisterEventHotKey」「InstallEventHandler」「GetEventParameter」。
//! AppKit 的循环在登记的进程里转。主线程只管系统给的引用，不进 Windows 的队列锁。
use super::*;
use base_nt::hotkey::Hotkey;
use std::cell::{Cell, RefCell};
use std::ptr::null_mut;

#[repr(C)]
#[derive(Clone, Copy)]
struct Pair(u32, u32);
const SIGNATURE: u32 = u32::from_be_bytes(*b"KeHK");
const KEYBOARD: u32 = u32::from_be_bytes(*b"keyb");
const PRESSED: u32 = 5;
const RELEASED: u32 = 6;

type Handler = extern "C" fn(Id, Id, Id) -> i32;
struct Carbon {
    target: unsafe extern "C" fn() -> Id,
    install: unsafe extern "C" fn(Id, Handler, u32, *const Pair, Id, *mut Id) -> i32,
    register: unsafe extern "C" fn(u32, u32, Pair, Id, u32, *mut Id) -> i32,
    remove: unsafe extern "C" fn(Id) -> i32,
    parameter: unsafe extern "C" fn(Id, u32, u32, *mut u32, u32, *mut u32, *mut Pair) -> i32,
    kind: unsafe extern "C" fn(Id) -> u32,
}

// 和 AppKit 一样，用到才装。库一直开着，函数签名照 CarbonEvents.h。
fn carbon() -> Option<&'static Carbon> {
    static API: OnceLock<Option<Carbon>> = OnceLock::new();
    API.get_or_init(|| unsafe {
        let lib = libc::dlopen(c"/System/Library/Frameworks/Carbon.framework/Carbon".as_ptr(), libc::RTLD_NOW);
        if lib.is_null() {
            return None;
        }
        unsafe fn symbol<T: Copy>(lib: Id, name: &CStr) -> Option<T> {
            let p = libc::dlsym(lib, name.as_ptr());
            (!p.is_null()).then(|| std::mem::transmute_copy(&p))
        }
        Some(Carbon {
            target: symbol(lib, c"GetApplicationEventTarget")?,
            install: symbol(lib, c"InstallEventHandler")?,
            register: symbol(lib, c"RegisterEventHotKey")?,
            remove: symbol(lib, c"UnregisterEventHotKey")?,
            parameter: symbol(lib, c"GetEventParameter")?,
            kind: symbol(lib, c"GetEventKind")?,
        })
    })
    .as_ref()
}

struct Entry {
    token: u32,
    code: u16,
    modifiers: u32,
    reference: Id,
    down: bool,
}
thread_local! {
    static KEYS:RefCell<Vec<Entry>>=const {RefCell::new(Vec::new())};
    static REVISION:Cell<u64>=const {Cell::new(0)};
    static INSTALLED:Cell<bool>=const {Cell::new(false)};
}

extern "C" fn receive(_: Id, event: Id, _: Id) -> i32 {
    const OTHER: i32 = -9874; // eventNotHandledErr
    let Some(api) = carbon() else { return OTHER };
    let mut id = Pair(0, 0);
    // 安全：直接参数是 EventHotKeyID，两个 UInt32。只接自己的签名。
    let result = unsafe {
        (api.parameter)(
            event,
            u32::from_be_bytes(*b"----"),
            u32::from_be_bytes(*b"hkid"),
            null_mut(),
            8,
            null_mut(),
            &mut id,
        )
    };
    if result != 0 || id.0 != SIGNATURE {
        return OTHER;
    }
    let down = unsafe { (api.kind)(event) } == PRESSED;
    let held = KEYS.with_borrow_mut(|keys| {
        let k = keys.iter_mut().find(|k| k.token == id.1)?;
        Some(std::mem::replace(&mut k.down, down))
    });
    if let Some(held) = held.filter(|_| down) {
        crate::mac_input::deliver(crate::mac_input::MacInput::Hotkey { token: id.1, held });
    }
    0
}

// Events.h 的 optionKey、controlKey、shiftKey、cmdKey；只有明确登记 MOD_WIN 才用 Command，而且只在前台（ADR 0328）。
fn modifiers(bits: u32) -> u32 {
    (bits & 1) << 11 | (bits & 2) << 11 | (bits & 4) << 7 | (bits & 8) << 5
}

pub(super) fn registered(code: u16, flags: u64, repeated: bool) -> bool {
    // NSEventModifierFlags：Option、Control、Shift、Command。
    let bits = ((flags >> 19) & 1 | (flags >> 17) & 2 | (flags >> 15) & 4 | (flags >> 17) & 8) as u32;
    let found = KEYS.with_borrow(|keys| {
        keys.iter().find(|k| k.code == code && k.modifiers == modifiers(bits)).map(|k| (k.token, k.reference.is_null()))
    });
    // Command 平时不给程序。Carbon 没登上，但 AppKit 确实给了这一下时也能用。
    if let Some((token, true)) = found {
        crate::mac_input::deliver(crate::mac_input::MacInput::Hotkey { token, held: repeated });
    }
    found.is_some()
}

pub(crate) fn update(revision: u64, entries: Vec<(u32, Hotkey)>) {
    if headless() {
        return;
    }
    // 安全：只在主线程上登记和撤销，系统引用不出主线程。
    on_main(move |runtime| unsafe {
        if revision <= REVISION.get() {
            return;
        }
        REVISION.set(revision);
        launch(runtime, false);
        let api = carbon().filter(|api| {
            if !INSTALLED.get() {
                let kinds = [Pair(KEYBOARD, PRESSED), Pair(KEYBOARD, RELEASED)];
                INSTALLED.set((api.install)((api.target)(), receive, 2, kinds.as_ptr(), null_mut(), null_mut()) == 0);
            }
            INSTALLED.get()
        });
        let mut keys = KEYS.take();
        keys.retain(|k| {
            if entries.iter().any(|(token, _)| *token == k.token) {
                return true;
            }
            if let Some(api) = api.filter(|_| !k.reference.is_null()) {
                (api.remove)(k.reference);
            }
            false
        });
        for (token, h) in entries {
            if keys.iter().any(|k| k.token == token) {
                continue;
            }
            let code = (0..128).find(|&c| crate::mac_input::key(c).is_some_and(|(vk, ..)| u32::from(vk) == h.vk));
            let wide = h.wanted_everywhere();
            if let (Some(api), Some(code), true) = (api, code, wide) {
                let mut reference = null_mut();
                let modifiers = modifiers(h.modifiers);
                if (api.register)(code.into(), modifiers, Pair(SIGNATURE, token), (api.target)(), 0, &mut reference)
                    == 0
                {
                    keys.push(Entry { token, code, modifiers, reference, down: false });
                    continue;
                }
            }
            if let Some(code) = code.filter(|_| h.modifiers & base_nt::hotkey::MOD_WIN != 0) {
                keys.push(Entry { token, code, modifiers: modifiers(h.modifiers), reference: null_mut(), down: false });
            }
            if wide && crate::verbose() {
                eprintln!("底座：Mac 登不上快捷键 {:x}+{:x}，只在前台处理", h.modifiers, h.vk);
            }
        }
        KEYS.set(keys);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modifiers_match_carbon_and_only_registered_keys_are_eaten() {
        // Events.h 和 NSEventModifierFlags：Option、Control、Shift、Command。
        for (bits, flag, carbon) in [(1, 19, 11), (2, 18, 12), (4, 17, 9), (8, 20, 8)] {
            assert_eq!(modifiers(bits | 0x4000), 1 << carbon);
            KEYS.set(vec![Entry {
                token: 1,
                code: 3,
                modifiers: 1 << carbon,
                reference: std::ptr::dangling_mut(),
                down: false,
            }]);
            assert!(registered(3, 1 << flag, false));
            assert!(!registered(3, 0, false));
            assert!(!registered(0, 1 << flag, false));
            KEYS.take();
        }
    }
}
