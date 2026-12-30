// SPDX-License-Identifier: LGPL-2.1-or-later
//! ADR 0338。苹果 Text Input Source Services、Unicode Utilities、CFNotificationCenter。
//! 只在主线程上借布局数据，交给输入线程的是已翻好的表。从不选中、启用或停用输入源。
use base_nt::layout::Table;
use std::ffi::{c_void, CStr};
use std::ptr::null;
use std::sync::Arc;

type Ref = *const c_void;
type Notify = extern "C" fn(Ref, Ref, Ref, Ref, Ref);
type Translate = unsafe extern "C" fn(Ref, u16, u16, u32, u32, u32, *mut u32, usize, *mut usize, *mut u16) -> i32;

struct Api {
    input: unsafe extern "C" fn() -> Ref,
    kind: Ref,
    plain: Ref,
    equal: unsafe extern "C" fn(Ref, Ref) -> u8,
    current: unsafe extern "C" fn() -> Ref,
    ascii: unsafe extern "C" fn() -> Ref,
    list: unsafe extern "C" fn(Ref, u8) -> Ref,
    get: unsafe extern "C" fn(Ref, Ref) -> Ref,
    release: unsafe extern "C" fn(Ref),
    count: unsafe extern "C" fn(Ref) -> isize,
    at: unsafe extern "C" fn(Ref, isize) -> Ref,
    string: unsafe extern "C" fn(Ref, *mut i8, isize, u32) -> u8,
    bytes: unsafe extern "C" fn(Ref) -> Ref,
    length: unsafe extern "C" fn(Ref) -> isize,
    keyboard: unsafe extern "C" fn() -> u8,
    translate: Translate,
    center: unsafe extern "C" fn() -> Ref,
    observe: unsafe extern "C" fn(Ref, Ref, Notify, Ref, Ref, isize),
    changed: Ref,
    data: Ref,
    id: Ref,
}

impl Api {
    // 和 cocoa/hotkey 一样，库留在进程里，函数原型照上述公开接口。常量导出的是 CFStringRef 的地址。
    unsafe fn load() -> Option<Self> {
        static LIB: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
        let lib = *LIB.get_or_init(|| {
            libc::dlopen(c"/System/Library/Frameworks/Carbon.framework/Carbon".as_ptr(), libc::RTLD_LAZY) as usize
        });
        if lib == 0 {
            return None;
        }
        unsafe fn symbol<T: Copy>(lib: usize, name: &CStr) -> Option<T> {
            let p = libc::dlsym(lib as *mut c_void, name.as_ptr());
            (!p.is_null()).then(|| std::mem::transmute_copy(&p))
        }
        Some(Self {
            input: symbol(lib, c"TISCopyCurrentKeyboardInputSource")?,
            kind: *symbol::<*const Ref>(lib, c"kTISPropertyInputSourceType")?,
            plain: *symbol::<*const Ref>(lib, c"kTISTypeKeyboardLayout")?,
            equal: symbol(lib, c"CFEqual")?,
            current: symbol(lib, c"TISCopyCurrentKeyboardLayoutInputSource")?,
            ascii: symbol(lib, c"TISCopyCurrentASCIICapableKeyboardLayoutInputSource")?,
            list: symbol(lib, c"TISCreateInputSourceList")?,
            get: symbol(lib, c"TISGetInputSourceProperty")?,
            release: symbol(lib, c"CFRelease")?,
            count: symbol(lib, c"CFArrayGetCount")?,
            at: symbol(lib, c"CFArrayGetValueAtIndex")?,
            string: symbol(lib, c"CFStringGetCString")?,
            bytes: symbol(lib, c"CFDataGetBytePtr")?,
            length: symbol(lib, c"CFDataGetLength")?,
            keyboard: symbol(lib, c"LMGetKbdType")?,
            translate: symbol(lib, c"UCKeyTranslate")?,
            center: symbol(lib, c"CFNotificationCenterGetDistributedCenter")?,
            observe: symbol(lib, c"CFNotificationCenterAddObserver")?,
            changed: *symbol::<*const Ref>(lib, c"kTISNotifySelectedKeyboardInputSourceChanged")?,
            data: *symbol::<*const Ref>(lib, c"kTISPropertyUnicodeKeyLayoutData")?,
            id: *symbol::<*const Ref>(lib, c"kTISPropertyInputSourceID")?,
        })
    }
    unsafe fn name(&self, source: Ref) -> Option<String> {
        let id = (self.get)(source, self.id);
        let mut bytes = [0i8; 512];
        if id.is_null() || (self.string)(id, bytes.as_mut_ptr(), 512, 0x08000100) == 0 {
            return None;
        }
        Some(CStr::from_ptr(bytes.as_ptr()).to_str().ok()?.to_owned())
    }
    unsafe fn table(&self, source: Ref, id: u16) -> Option<Table> {
        let data = (self.get)(source, self.data);
        if data.is_null() || (self.length)(data) <= 0 {
            return None;
        }
        let layout = (self.bytes)(data);
        if layout.is_null() {
            return None;
        }
        let keyboard = u32::from((self.keyboard)());
        // 128 个位置。功能键沿用 w_keyboard.h，不能让 AppKit 的功能键私用区变成 WM_CHAR。
        let positions = (0..128).filter_map(|code| {
            let (vk, ..) = crate::mac_input::key(code)?;
            matches!(vk,0x20|0x30..=0x39|0x41..=0x5a|0x60..=0x6f|0xba..=0xc0|0xdb..=0xdf|0xe2).then_some((code, vk))
        });
        Some(Table::build(id, positions, |code, m, mut state| {
            // kUCKeyActionDown；shiftKey、alphaLock、optionKey 的高字节。状态和缓冲区都归本次调用。
            let mut buf = [0; 255];
            // UniCharCount 是平台字长，不能把长度指针指向只有 4 字节的局部变量。
            let mut count = 0usize;
            let status = (self.translate)(
                layout,
                code,
                0,
                u32::from(m) << 1,
                keyboard,
                0,
                &mut state,
                255,
                &mut count,
                buf.as_mut_ptr(),
            );
            if status != 0 {
                return None;
            }
            Some((buf.get(..count)?.to_vec(), state))
        }))
    }
}

// 微软 Keyboard Identifiers and Input Method Editors。只收标准 KLID，别名仍按实际数据打字。
fn identifier(name: &str) -> Option<u16> {
    Some(match name.strip_prefix("com.apple.keylayout.")? {
        "US" | "ABC" => 0x409,
        "German" | "German-DIN-2137" => 0x407,
        "French" | "French-PC" => 0x40c,
        "Spanish" | "Spanish-ISO" => 0x40a,
        "Russian" | "RussianWin" => 0x419,
        "Japanese" | "Japanese-Roman" | "JIS" => 0x411,
        "Swedish" | "Swedish-Pro" => 0x41d,
        "Finnish" => 0x40b,
        "Danish" => 0x406,
        "Norwegian" => 0x414,
        "British" | "British-PC" => 0x809,
        "Italian" | "Italian-Pro" => 0x410,
        "Portuguese" => 0x816,
        _ => return None,
    })
}

/// GetKeyboardLayoutList / Preload：只列已启用的键盘布局。输入法本身不冒充键盘布局，
/// 两个输入源共用一个 KLID 时保留当前那张。
pub(crate) fn enabled(known: Vec<u16>) -> Vec<Arc<Table>> {
    if crate::cocoa::headless() || !crate::main_thread::can_use_cocoa() {
        return Vec::new();
    }
    crate::main_thread::on_main(move || unsafe {
        let mut result = Vec::new();
        if !crate::main_thread::is_main() {
            return result;
        }
        let Some(api) = Api::load() else { return result };
        let list = (api.list)(null(), 0);
        if list.is_null() {
            return result;
        }
        let mut known = known;
        for i in 0..(api.count)(list) {
            let source = (api.at)(list, i);
            let Some(id) = api.name(source).as_deref().and_then(identifier) else { continue };
            if !known.contains(&id) {
                if let Some(t) = api.table(source, id) {
                    known.push(id);
                    result.push(Arc::new(t));
                }
            }
        }
        (api.release)(list);
        result
    })
}

/// TISCreateInputSourceList 的第二个参数为真：包括没有启用的布局。也给只读对照题用。
pub fn named(id: u16) -> Option<(String, Table)> {
    if !crate::main_thread::is_main() {
        return None;
    }
    // 安全：数组持有输入源，翻完才还。
    unsafe {
        let api = Api::load()?;
        let list = (api.list)(null(), 1);
        if list.is_null() {
            return None;
        }
        let mut result = None;
        for i in 0..(api.count)(list) {
            let item = (api.at)(list, i);
            let Some(name) = api.name(item) else { continue };
            if identifier(&name) != Some(id) {
                continue;
            }
            if let Some(table) = api.table(item, id) {
                let preferred = matches!(
                    name.as_str(),
                    "com.apple.keylayout.US"
                        | "com.apple.keylayout.German"
                        | "com.apple.keylayout.French"
                        | "com.apple.keylayout.Spanish-ISO"
                        | "com.apple.keylayout.Russian"
                        | "com.apple.keylayout.Japanese"
                );
                result = Some((name, table));
                if preferred {
                    break;
                }
            }
        }
        (api.release)(list);
        result
    }
}

// 让控制台的 NSTextInputContext 只接输入法。普通键（包括非 ASCII）保留原扫描码。
pub(crate) static PLAIN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

extern "C" fn changed(_: Ref, _: Ref, _: Ref, _: Ref, _: Ref) {
    crate::mac_input::deliver(crate::mac_input::MacInput::Layout);
}

/// 正在用输入法时，问它下边的键盘布局。没有 Unicode 数据再问可打 ASCII 的那份。
pub(crate) fn current() -> Option<(String, Arc<Table>)> {
    // 台子按 KLID 只读枚举，和 examples/layouts 一样，不改 Mac 输入源。
    if crate::cocoa::headless() && std::env::var_os("KEAINIE_BASE_STAGE").is_some() {
        let id = u16::from_str_radix(&std::env::var("KEAINIE_BASE_STAGE_LAYOUT").ok()?, 16).ok()?;
        return crate::main_thread::on_main(move || named(id)).map(|(name, t)| (name, Arc::new(t)));
    }
    if crate::cocoa::headless() || !crate::main_thread::can_use_cocoa() {
        return None;
    }
    crate::main_thread::on_main(|| unsafe {
        if !crate::main_thread::is_main() {
            return None;
        }
        let api = Api::load()?;
        static WATCH: std::sync::Once = std::sync::Once::new();
        WATCH.call_once(|| {
            let center = (api.center)();
            if !center.is_null() {
                // CFNotificationSuspensionBehaviorDeliverImmediately。观察者有进程寿命。
                (api.observe)(center, std::ptr::addr_of!(WATCH).cast(), changed, api.changed, null(), 4);
            }
        });
        let input = (api.input)();
        if !input.is_null() {
            let kind = (api.get)(input, api.kind);
            PLAIN.store(!kind.is_null() && (api.equal)(kind, api.plain) != 0, std::sync::atomic::Ordering::Release);
            (api.release)(input);
        }
        for copy in [api.current, api.ascii] {
            let source = copy();
            if source.is_null() {
                continue;
            }
            let name = api.name(source).unwrap_or_default();
            let table = api.table(source, identifier(&name).unwrap_or(0x409));
            (api.release)(source);
            if let Some(t) = table {
                return Some((name, Arc::new(t)));
            }
        }
        None
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    // ADR 0338、Keyboard Identifiers and Input Method Editors。只验布局号和替身键面的传递，
    // 不把这里指定的字符当成各国实物键盘的答案，不调用 TIS。
    #[test]
    fn nordic_iso_fixtures() {
        for (name, id) in [("Danish", 0x406), ("Finnish", 0x40b), ("Norwegian", 0x414), ("Swedish", 0x41d)] {
            assert_eq!(identifier(&format!("com.apple.keylayout.{name}")), Some(id));
            let table = Table::build(id, [(0x0a, 0xe2), (0x21, 0xdb)], |code, m, _| {
                let c = match (code, m) {
                    (0x0a, 0) => '<',
                    (0x0a, 1) => '>',
                    (0x0a, 4) => '¦',
                    (0x21, 0) => 'å',
                    (0x21, 1) => 'Å',
                    _ => return None,
                };
                Some((vec![c as u16], 0))
            });
            assert_eq!(table.map(0x56, 3), 0xe2);
            assert_eq!(table.map(0xe2, 4), 0x56);
            assert_eq!(table.name(0x560000, 2), (1, vec![60, 0]));
            assert_eq!(table.scan('¦' as u16), 0x06e2);
            assert_eq!(table.scan('Å' as u16), 0x01db);
        }
    }
}
