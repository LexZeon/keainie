// SPDX-License-Identifier: LGPL-2.1-or-later
//! 窗口类（ADR 0228，照 ADR 0227 真 Windows 2022、2025 的答案 `Window/class_*`）：注册、查、注销、拿原子要名字。
//! 参数怎么摆是 Wine 的 win32u（`base_host::wine` 的对接表）：借来的 user32 把类名放进 UNICODE_STRING，MAKEINTATOM 先拿 NtUserGetAtomName 换成名字；
//! WNDCLASSEXW 照文档「WNDCLASSEXW」。失败时的错误码写进 TEB 的 LastErrorValue（user32 不再设）。
#![cfg(target_os = "macos")]

mod waits;

use std::sync::Arc;

use base_host::calls::Arguments;
use base_host::wine;
use base_nt::thread::Thread;
use waits::*;

const ALREADY_EXISTS: u32 = 1410;
const DOES_NOT_EXIST: u32 = 1411;
const INVALID_PARAMETER: u32 = 87;
const INVALID_NAME: u32 = 123;
const CS_GLOBALCLASS: u32 = 0x4000;
const SELF: u64 = 0x1_4000_0000;
const OTHER: u64 = 0x7ff8_0000_0000;

/// 按名字问一次，答原样的 32 位
fn ask(calls: &Arc<TestCalls>, name: &str, arguments: &[u64]) -> u32 {
    const NUMBER: u32 = 0x1400;
    let answer = calls.clone().by_number([(NUMBER, name.to_string())].into());
    let mut padded = arguments.to_vec();
    padded.resize(8, 0);
    // 安全：参数在这次调用里一直在
    answer(NUMBER, unsafe { Arguments::new(padded.as_ptr()) })
}

/// 一个测试：核过的 win32u、一个 Windows 线程（TEB 是一块自己的内存，看错误码写没写）
struct Probe {
    calls: Arc<TestCalls>,
    teb: Box<[u64; 0x200]>,
    _thread: Arc<Thread>,
}

impl Probe {
    fn new() -> Probe {
        let calls = calls();
        calls.set_wine_checked(true);
        let teb = Box::new([0u64; 0x200]);
        let thread = Arc::new(Thread::new(0));
        thread.set_teb(teb.as_ptr() as u64);
        Probe { calls, teb, _thread: thread }
    }

    fn last_error(&self) -> u32 {
        // 安全：TEB 是自己的一块内存
        unsafe { std::ptr::read((self.teb.as_ptr() as *const u8).add(wine::TEB_LAST_ERROR as usize).cast::<u32>()) }
    }

    fn clear_error(&mut self) {
        // 安全：同上
        unsafe {
            std::ptr::write((self.teb.as_mut_ptr() as *mut u8).add(wine::TEB_LAST_ERROR as usize).cast::<u32>(), 0)
        }
    }

    /// 在这个线程上问：答什么、错误码
    fn ask(&mut self, name: &str, arguments: &[u64]) -> (u32, u32) {
        self.clear_error();
        let _in = self._thread.enter();
        let answer = ask(&self.calls, name, arguments);
        (answer, self.last_error())
    }
}

/// 一个 UNICODE_STRING 和它的字：长度、最大长度（照借来的 user32，放名字的地方是 256 个字）、指针
struct Text {
    _chars: Vec<u16>,
    head: Box<[u64; 2]>,
}

fn text(name: &str) -> Text {
    let mut chars: Vec<u16> = name.encode_utf16().collect();
    let length = chars.len() * 2;
    chars.resize(257, 0);
    let head = Box::new([(length as u64) | 512 << 16, chars.as_ptr() as u64]);
    Text { _chars: chars, head }
}

impl Text {
    fn at(&self) -> u64 {
        self.head.as_ptr() as u64
    }
}

/// 文档「WNDCLASSEXW」（64 位 80 个字节）
#[derive(Clone)]
struct Class {
    size: u32,
    style: u32,
    proc_: u64,
    class_extra: i32,
    window_extra: i32,
    instance: u64,
    icon: u64,
    cursor: u64,
    brush: u64,
    menu: u64,
    name: u64,
    small_icon: u64,
}

fn class(instance: u64) -> Class {
    Class {
        size: 80,
        style: 0xB,
        proc_: 0x1_4000_1000,
        class_extra: 8,
        window_extra: 16,
        instance,
        icon: 0,
        cursor: 0x10003,
        brush: 6,
        menu: 0,
        name: 0,
        small_icon: 0,
    }
}

impl Class {
    fn bytes(&self) -> Box<[u8; 80]> {
        let mut b = Box::new([0u8; 80]);
        b[0..4].copy_from_slice(&self.size.to_le_bytes());
        b[4..8].copy_from_slice(&self.style.to_le_bytes());
        b[8..16].copy_from_slice(&self.proc_.to_le_bytes());
        b[16..20].copy_from_slice(&self.class_extra.to_le_bytes());
        b[20..24].copy_from_slice(&self.window_extra.to_le_bytes());
        for (at, value) in [
            (24, self.instance),
            (32, self.icon),
            (40, self.cursor),
            (48, self.brush),
            (56, self.menu),
            (64, self.name),
            (72, self.small_icon),
        ] {
            b[at..at + 8].copy_from_slice(&value.to_le_bytes());
        }
        b
    }
}

/// 照借来的 user32 的 RegisterClassExW：结构、名字、版本（空的）、菜单名（24 个字节，user32 准备好的）、fnid 0、flags 0（宽字）
fn register(probe: &mut Probe, wc: &Class, name: &str) -> (u32, u32) {
    let bytes = wc.bytes();
    let name = text(name);
    let version = Box::new([0u64; 2]);
    let menu = Box::new([0x1111u64, 0x2222, 0x3333]);
    probe.ask(
        "NtUserRegisterClassExWOW",
        &[bytes.as_ptr() as u64, name.at(), version.as_ptr() as u64, menu.as_ptr() as u64, 0, 0, 0],
    )
}

/// 照借来的 user32 的 GetClassInfoExW：答原子、错误码、读回来的结构
fn info(probe: &mut Probe, instance: u64, name: &str) -> (u32, u32, Box<[u8; 80]>) {
    let name = text(name);
    let mut out = Box::new([0u8; 80]);
    out[0..4].copy_from_slice(&80u32.to_le_bytes());
    let (atom, error) = probe.ask("NtUserGetClassInfoEx", &[instance, name.at(), out.as_mut_ptr() as u64, 0, 0]);
    (atom, error, out)
}

/// 照借来的 user32 的 UnregisterClassW：答什么、错误码、写回来的菜单名
fn unregister(probe: &mut Probe, name: &str, instance: u64) -> (u32, u32, [u64; 3]) {
    let name = text(name);
    let mut menu = Box::new([0u64; 3]);
    let (ok, error) = probe.ask("NtUserUnregisterClass", &[name.at(), instance, menu.as_mut_ptr() as u64]);
    (ok, error, *menu)
}

fn field(bytes: &[u8; 80], at: usize) -> u64 {
    u64::from_le_bytes(bytes[at..at + 8].try_into().unwrap())
}

/// class_first、class_again、class_other_case：原子在 0xC000 以上；同一个实例重名（不分大小写）答 0、1410
#[test]
fn a_class_gets_a_string_atom_once() {
    let mut probe = Probe::new();
    let (atom, error) = register(&mut probe, &class(SELF), "KeainieClassA");
    assert!((0xC000..=0xFFFF).contains(&atom), "{atom:#x}");
    assert_eq!(error, 0);
    assert_eq!(register(&mut probe, &class(SELF), "KeainieClassA"), (0, ALREADY_EXISTS));
    assert_eq!(register(&mut probe, &class(SELF), "keainieclassa"), (0, ALREADY_EXISTS));
}

/// class_info、class_info_case：答的就是这个原子；读回来的字段都是注册时给的，图标、小图标空的，cbSize 不动；
/// 菜单名答 user32 注册时留着的那份 W 版（user32 不再改它，菜单名是空的时 user32 留的也是空的）
#[test]
fn info_reads_back_what_was_registered() {
    let mut probe = Probe::new();
    let wc = class(SELF);
    let (atom, _) = register(&mut probe, &wc, "KeainieClassA");
    for name in ["KeainieClassA", "KEAINIECLASSA"] {
        let (got, error, out) = info(&mut probe, SELF, name);
        assert_eq!((got, error), (atom, 0), "{name}");
        assert_eq!(u32::from_le_bytes(out[0..4].try_into().unwrap()), 80);
        assert_eq!(u32::from_le_bytes(out[4..8].try_into().unwrap()), wc.style);
        assert_eq!(field(&out, 8), wc.proc_);
        assert_eq!(i32::from_le_bytes(out[16..20].try_into().unwrap()), 8);
        assert_eq!(i32::from_le_bytes(out[20..24].try_into().unwrap()), 16);
        assert_eq!(field(&out, 24), SELF);
        assert_eq!(field(&out, 32), 0, "图标");
        assert_eq!(field(&out, 40), wc.cursor);
        assert_eq!(field(&out, 48), wc.brush);
        assert_eq!(field(&out, 56), 0x2222, "菜单名");
        assert_eq!(field(&out, 64), 0, "类名 user32 自己填");
        assert_eq!(field(&out, 72), 0, "小图标");
    }
}

/// class_info_missing、class_info_other_instance：没有的、别的实例的查不到，答 0（错误码 1411 是 user32 自己设的）
#[test]
fn info_finds_only_the_same_instance() {
    let mut probe = Probe::new();
    register(&mut probe, &class(SELF), "KeainieClassA");
    assert_eq!(info(&mut probe, SELF, "KeainieNoSuchClass").0, 0);
    assert_eq!(info(&mut probe, OTHER, "KeainieClassA").0, 0);
}

/// class_other_instance、class_drop_other_instance：别的实例可以注册同名的，原子一样；各注销各的
#[test]
fn another_instance_shares_the_atom() {
    let mut probe = Probe::new();
    let (atom, _) = register(&mut probe, &class(SELF), "KeainieClassA");
    assert_eq!(register(&mut probe, &class(OTHER), "KeainieClassA"), (atom, 0));
    assert_eq!(unregister(&mut probe, "KeainieClassA", OTHER).0, 1);
    assert_eq!(info(&mut probe, SELF, "KeainieClassA").0, atom, "自己的还在");
    assert_eq!(info(&mut probe, OTHER, "KeainieClassA").0, 0);
}

/// class_global、class_global_other_instance、class_global_info_null_instance：全局类别的实例再注册答 1410，拿别的实例也查得到
#[test]
fn a_global_class_is_seen_from_every_instance() {
    let mut probe = Probe::new();
    let mut wc = class(SELF);
    wc.style = CS_GLOBALCLASS;
    let (atom, _) = register(&mut probe, &wc, "KeainieGlobal");
    assert!(atom >= 0xC000);
    wc.instance = OTHER;
    assert_eq!(register(&mut probe, &wc, "KeainieGlobal"), (0, ALREADY_EXISTS));
    assert_eq!(info(&mut probe, OTHER, "KeainieGlobal").0, atom);
    assert_eq!(unregister(&mut probe, "KeainieGlobal", SELF).0, 1);
}

/// class_name_255、class_name_256、class_name_empty：255 个字可以，256 个字答 87，空名字答 123
#[test]
fn names_follow_the_atom_rules() {
    let mut probe = Probe::new();
    let long: String = (0..256).map(|i| char::from(b'a' + (i % 26) as u8)).collect();
    let (atom, _) = register(&mut probe, &class(SELF), &long[..255]);
    assert!(atom >= 0xC000);
    assert_eq!(unregister(&mut probe, &long[..255], SELF).0, 1);
    assert_eq!(register(&mut probe, &class(SELF), &long), (0, INVALID_PARAMETER));
    assert_eq!(register(&mut probe, &class(SELF), ""), (0, INVALID_NAME));
}

/// class_bad_size、class_bad_extra、class_no_proc：cbSize 不对、额外字节为负答 87；没有窗口过程照样成功
#[test]
fn a_bad_structure_is_refused() {
    let mut probe = Probe::new();
    let mut wc = class(SELF);
    wc.size = 0;
    assert_eq!(register(&mut probe, &wc, "KeainieBad"), (0, INVALID_PARAMETER));
    wc.size = 80;
    wc.class_extra = -1;
    assert_eq!(register(&mut probe, &wc, "KeainieBad"), (0, INVALID_PARAMETER));
    wc.class_extra = 0;
    wc.window_extra = -1;
    assert_eq!(register(&mut probe, &wc, "KeainieBad"), (0, INVALID_PARAMETER));
    wc.window_extra = 0;
    wc.proc_ = 0;
    assert!(register(&mut probe, &wc, "KeainieBad").0 >= 0xC000);
    // 结构读不了：答 0（没问过）
    let name = text("KeainieUnreadable");
    assert_eq!(probe.ask("NtUserRegisterClassExWOW", &[1, name.at(), 0, 0, 0, 0, 0]).0, 0);
}

/// class_drop、class_drop_again、class_info_after_drop、class_after_drop_atom：注销答 1，把注册时的菜单名写回去（user32 拿去放掉）；
/// 再注销答 0、1411；注销后查不到；再注册还是那个原子
#[test]
fn unregistering_gives_the_menu_name_back() {
    let mut probe = Probe::new();
    let (atom, _) = register(&mut probe, &class(SELF), "KeainieClassA");
    assert_eq!(unregister(&mut probe, "KeainieClassA", SELF), (1, 0, [0x1111, 0x2222, 0x3333]));
    let (ok, error, _) = unregister(&mut probe, "KeainieClassA", SELF);
    assert_eq!((ok, error), (0, DOES_NOT_EXIST));
    assert_eq!(info(&mut probe, SELF, "KeainieClassA").0, 0);
    assert_eq!(register(&mut probe, &class(SELF), "KeainieClassA").0, atom);
}

/// class_info_atom、class_drop_by_atom：借来的 user32 拿 MAKEINTATOM 查、注销时先用 NtUserGetAtomName 换成名字。
/// 答几个字、名字后面放 0；放不全就截短；原子 0 答 0、87；整数原子是 "#十进制"
#[test]
fn an_atom_gives_its_name() {
    let mut probe = Probe::new();
    let (atom, _) = register(&mut probe, &class(SELF), "KeainieClassA");
    let get = |probe: &mut Probe, atom: u64, room: u16| {
        let mut chars = vec![0xFFFFu16; 300];
        let head = Box::new([u64::from(room) << 16, chars.as_mut_ptr() as u64]);
        let (count, error) = probe.ask("NtUserGetAtomName", &[atom, head.as_ptr() as u64]);
        let end = chars.iter().position(|&c| c == 0).unwrap_or(chars.len());
        (count, error, String::from_utf16(&chars[..end]).unwrap())
    };
    assert_eq!(get(&mut probe, u64::from(atom), 512), (13, 0, "KeainieClassA".to_string()));
    assert_eq!(get(&mut probe, u64::from(atom), 10), (4, 0, "Keai".to_string()));
    assert_eq!(get(&mut probe, 0x123, 512), (4, 0, "#291".to_string()));
    let (count, error, _) = get(&mut probe, 0, 512);
    assert_eq!((count, error), (0, INVALID_PARAMETER));
}

/// class_atom_*（ADR 0228，顾问提醒）：类的原子在窗口系统自己那张表里——全局原子表找不到（NtFindAtom 答 C0000034）；
/// 同名的 RegisterWindowMessageW、RegisterClipboardFormatW（借来的 user32 都走 NtUserRegisterWindowMessage）答同一个号；
/// GetClipboardFormatNameW 拿类的原子也答类的名字；先在全局原子表加的名字，类的原子不在全局那张表里
#[test]
fn classes_share_the_window_system_atoms() {
    let mut probe = Probe::new();
    let (atom, _) = register(&mut probe, &class(SELF), "KeainieAtomX");
    let wide: Vec<u16> = "KeainieAtomX".encode_utf16().collect();
    let mut found = 0u16;
    let (status, _) =
        probe.ask("NtFindAtom", &[wide.as_ptr() as u64, (wide.len() * 2) as u64, &mut found as *mut u16 as u64]);
    assert_eq!((status, found), (0xC000_0034, 0), "全局原子表里没有");
    let name = text("KeainieAtomX");
    assert_eq!(probe.ask("NtUserRegisterWindowMessage", &[name.at()]), (atom, 0));
    let mut buffer = vec![0u16; 64];
    let (count, _) = probe.ask("NtUserGetClipboardFormatName", &[u64::from(atom), buffer.as_mut_ptr() as u64, 64]);
    assert_eq!(String::from_utf16(&buffer[..count as usize]).unwrap(), "KeainieAtomX");
    assert_eq!(
        probe.ask("NtUserGetClipboardFormatName", &[1, buffer.as_mut_ptr() as u64, 64]).0,
        0,
        "预先定义的格式没有名字"
    );
    assert_eq!(probe.ask("NtUserRegisterWindowMessage", &[0]), (0, INVALID_PARAMETER));
    // 空名字答 0、错误码不动（`Window/clip_named` 的 empty_name）
    assert_eq!(probe.ask("NtUserRegisterWindowMessage", &[text("").at()]), (0, 0));
}

/// 借来的 win32u.dll 没核过：参数怎么摆是 Wine 的，不知道，照旧答还没做（ADR 0226）
#[test]
fn unchecked_win32u_has_no_classes() {
    let calls = calls();
    let wc = class(SELF).bytes();
    let name = text("KeainieClassA");
    let atom = ask(&calls, "NtUserRegisterClassExWOW", &[wc.as_ptr() as u64, name.at(), 0, 0, 0, 0, 0]);
    assert_eq!(atom, 0xC000_0002);
}
