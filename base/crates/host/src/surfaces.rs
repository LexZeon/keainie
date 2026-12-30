// SPDX-License-Identifier: LGPL-2.1-or-later
//! 共用的显卡资源的内存（[`base_nt::dxgk`]）：Mac 上几个进程能共用的贴图内存是 IOSurface（苹果文档「IOSurface」：
//! “Share hardware-accelerated buffer data … across multiple processes”），进程之间递它用的是 `IOSurfaceCreateMachPort`、
//! `IOSurfaceLookupFromMachPort`。这里让它跟着内核对象活：哪个进程还拿着资源或者它的 NT 句柄，那块内存就在，
//! 贴图自己放掉了也一样（tools/nt-answers/shopen.cpp 的 `only a handle left`）。
//!
//! 一个进程头一次有这样的内存时登记一个服务（`<servers/bootstrap.h>` 的 bootstrap_check_in，名字里是进程号），开一条线程答：
//! 别的进程说第几号、对得上暗号，就把端口递过去。暗号随机，记在共用表里（只有这个用户读得到的文件），不知道它的进程要不到画面。
//! 端口是这个进程自己的，进程没了，系统自己收掉名字，那块内存不会留在别处。
//!
//! 不能做成 IOSurface 的（有几层 mip 的、几张一组的、多重采样的、深度的）只在这个进程里共用：放的是 Metal 对象，替它加一次引用。

use base_nt::dxgk::{Part, MEMORY, SECRET};
use std::any::Any;
use std::ffi::{c_char, c_void};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, OnceLock, PoisonError, Weak};

type Port = u32;

crate::late::late! { c"/System/Library/Frameworks/IOSurface.framework/IOSurface";
    fn IOSurfaceLookup(id: u32) -> *mut c_void;
    fn IOSurfaceCreateMachPort(surface: *mut c_void) -> Port;
    fn IOSurfaceLookupFromMachPort(port: Port) -> *mut c_void;
}
crate::late::late! { c"/System/Library/Frameworks/CoreFoundation.framework/CoreFoundation";
    fn CFRetain(object: *mut c_void) -> *mut c_void;
    fn CFRelease(object: *mut c_void);
}

crate::late::late! { c"/usr/lib/libobjc.A.dylib";
    fn sel_registerName(name: *const c_char) -> *mut c_void;
    fn objc_msgSend(to: *mut c_void, what: *mut c_void) -> u64;
}

unsafe extern "C" {
    static bootstrap_port: Port;
    static mach_task_self_: Port;
    fn bootstrap_check_in(bootstrap: Port, name: *const c_char, port: *mut Port) -> i32;
    fn bootstrap_look_up(bootstrap: Port, name: *const c_char, port: *mut Port) -> i32;
    fn mach_msg(message: *mut u32, option: i32, send: u32, receive: u32, port: Port, timeout: u32, notify: Port)
        -> i32;
    fn mach_msg_destroy(message: *mut u32);
    fn mach_port_allocate(task: Port, right: u32, port: *mut Port) -> i32;
    fn mach_port_deallocate(task: Port, port: Port) -> i32;
    fn mach_port_mod_refs(task: Port, port: Port, right: u32, change: i32) -> i32;
}

/// 这个进程拿着的一份内存，丢掉时还回去
#[derive(Debug)]
pub enum Memory {
    /// 几个进程共用得了的：号（整台机器上不重）、对象
    Surface(u32, Object),
    /// 只在这个进程里的 Metal 对象（贴图、显卡事件）
    Here(Object),
}

/// 加过一次引用的 CoreFoundation、Objective-C 对象
#[derive(Debug)]
pub struct Object(*mut c_void);

// 安全：引用计数在哪条线程上改都行（苹果文档「CFRetain」），这里只加、只减、只交地址
unsafe impl Send for Object {}
unsafe impl Sync for Object {}

impl Object {
    pub fn address(&self) -> u64 {
        self.0 as u64
    }
}
impl Drop for Object {
    fn drop(&mut self) {
        // 安全：放的时候加过一次引用（[`keep_here`]），或者是 Lookup 给的那一次
        unsafe { CFRelease(self.0) }
    }
}

/// 有内存在这个进程里的那几样：别的进程来要时照号找
static HELD: Mutex<Vec<Weak<Part>>> = Mutex::new(Vec::new());

/// `part` 在这个进程里的内存
pub fn held(part: &Part) -> Option<Arc<Memory>> {
    part.memory().clone()?.downcast().ok()
}

/// 建它的进程放上内存：号是 `id` 的 IOSurface，要在这个进程里找得到
pub fn publish(part: &Arc<Part>, id: u32) -> bool {
    // 安全：没有这个号的答空的
    let surface = unsafe { IOSurfaceLookup(id) };
    if surface.is_null() {
        return false;
    }
    part.numbers[SECRET].store(secret(), Ordering::Release);
    put(part, id, surface);
    // 最后放：别的进程看到它就能来要了
    part.numbers[MEMORY].store(id.into(), Ordering::Release);
    true
}

/// 这个进程里头一个来的放一个 Metal 对象，后来的都用它。答现在放着的那个
pub fn keep_here(part: &Part, object: u64) -> Arc<Memory> {
    let mut place = part.memory();
    if let Some(there) = place.clone().and_then(|there| there.downcast().ok()) {
        return there;
    }
    // 安全：`object` 是 DXMT 刚建好、还拿着的 Metal 对象（[`crate::calls`] 的 dxgk 对过记号）
    let memory = Arc::new(Memory::Here(Object(unsafe { CFRetain(object as *mut c_void) })));
    *place = Some(memory.clone());
    memory
}

/// 这个进程放互斥之前交给显卡的活做完没有（苹果文档「MTLSharedEvent」的 signaledValue）。没有这样的答做完了
pub fn finished(mutex: &Part) -> bool {
    let Some(fence) = mutex.given_here().filter(|&fence| !mutex.is_done(fence)) else { return true };
    match held(mutex).as_deref() {
        // 安全：memory 拿着这个事件（DXMT 的 KeyedMutex 放的），答的是一个整数
        Some(Memory::Here(event)) => unsafe {
            objc_msgSend(event.0, sel_registerName(c"signaledValue".as_ptr())) >= fence
        },
        _ => true,
    }
}

/// 把 `part` 的内存弄到这个进程里来：已经有的就是它，没有的挨个问还拿着它的进程，先问 `from`，刚交过来的那个。
/// 没有内存、是只在别的进程里的那种、人都没了的答 None
pub fn bring(part: &Arc<Part>, from: Option<u32>) -> Option<Arc<Memory>> {
    if let Some(there) = held(part) {
        return Some(there);
    }
    let id = part.numbers[MEMORY].load(Ordering::Acquire) as u32;
    if id == 0 {
        return None;
    }
    let surface = from.into_iter().chain(part.holders()).find_map(|mac| {
        let surface = ask(mac, part.serial(), part.numbers[SECRET].load(Ordering::Acquire))?;
        Some(surface).filter(|surface| !surface.is_null())
    })?;
    Some(put(part, id, surface))
}

/// 放在 `part` 上，别的进程来要时答得出。两条线程同时要到的，用先放的那份
fn put(part: &Arc<Part>, id: u32, surface: *mut c_void) -> Arc<Memory> {
    let new: Arc<dyn Any + Send + Sync> = Arc::new(Memory::Surface(id, Object(surface)));
    let there = part.memory().get_or_insert(new).clone();
    {
        let mut all = HELD.lock().unwrap_or_else(PoisonError::into_inner);
        all.retain(|part| part.strong_count() > 0);
        all.push(Arc::downgrade(part));
    }
    static SERVING: OnceLock<bool> = OnceLock::new();
    if !SERVING.get_or_init(serve) {
        diagnostic!("底座：共用贴图的服务登记不上，别的进程打不开这个进程的贴图");
    }
    there.downcast().unwrap_or_else(|_| unreachable!("资源上只放内存"))
}

fn secret() -> u64 {
    let mut bytes = [0u8; 8];
    // 安全：bytes 是自己的 8 个字节
    unsafe { libc::arc4random_buf(bytes.as_mut_ptr().cast(), bytes.len()) };
    u64::from_le_bytes(bytes)
}

fn name(mac: u32) -> std::ffi::CString {
    std::ffi::CString::new(format!("org.keainie.surface.{mac}")).expect("名字里没有 0")
}

// `<mach/message.h>`、`<mach/port.h>` 里的值
const SEND: i32 = 1;
const RECEIVE: i32 = 2;
const SEND_TIMEOUT: i32 = 0x10;
const RECEIVE_TIMEOUT: i32 = 0x100;
const COPY_SEND: u32 = 19;
const MOVE_SEND: u32 = 17;
const MOVE_SEND_ONCE: u32 = 18;
const MAKE_SEND_ONCE: u32 = 21;
const COMPLEX: u32 = 1 << 31;
const RIGHT_RECEIVE: u32 = 1;

/// 消息头 6 个字：位、多长、给谁、回给谁、凭证、种类；问的后面是号和暗号，答的后面是几个描述（1 或者 0）、端口的描述 3 个字
const HEAD: usize = 6;
const ASK: usize = HEAD + 4;
const ANSWER: usize = HEAD + 4;
/// 收的地方留够系统加在后面的尾巴（最长 68 个字节）
const ROOM: usize = 64;
const ASKING: u32 = 0x4B53_0001;

/// 登记服务，开一条线程答
fn serve() -> bool {
    let mut port = 0;
    // 安全：名字以 0 结尾，port 是自己的
    if unsafe { bootstrap_check_in(bootstrap_port, name(std::process::id()).as_ptr(), &mut port) } != 0 {
        return false;
    }
    std::thread::Builder::new()
        .name("keainie-surface".into())
        .spawn(move || loop {
            let mut m = [0u32; ROOM];
            // 安全：m 是自己的，长度照实给；收不下的系统丢掉，答错误
            let got = unsafe { mach_msg(m.as_mut_ptr(), RECEIVE, 0, (ROOM * 4) as u32, port, 0, 0) };
            if got != 0 {
                continue;
            }
            if m[0] & COMPLEX != 0 || m[5] != ASKING || m[1] as usize != ASK * 4 || m[2] == 0 {
                // 安全：刚收到的一条，带来的权利一起还回去
                unsafe { mach_msg_destroy(m.as_mut_ptr()) };
                continue;
            }
            let wide = |at: usize| u64::from(m[at]) | u64::from(m[at + 1]) << 32;
            answer(m[2], find(wide(HEAD), wide(HEAD + 2)));
        })
        .is_ok()
}

/// 第 `serial` 号、暗号对得上的那块内存
fn find(serial: u64, secret: u64) -> Option<Arc<Memory>> {
    let all: Vec<_> = {
        let all = HELD.lock().unwrap_or_else(PoisonError::into_inner);
        all.iter().filter_map(Weak::upgrade).collect()
    };
    let part = all.iter().find(|part| part.serial() == serial)?;
    if part.numbers[SECRET].load(Ordering::Acquire) != secret {
        return None;
    }
    held(part)
}

/// 答一条：找到的带上端口，没有的不带。回信的口子只能用一次，发了就没了
fn answer(to: Port, memory: Option<Arc<Memory>>) {
    let port = match memory.as_deref() {
        // 安全：memory 拿着它
        Some(Memory::Surface(_, surface)) => unsafe { IOSurfaceCreateMachPort(surface.0) },
        _ => 0,
    };
    let mut m = [0u32; ANSWER];
    (m[0], m[1], m[2], m[5]) = (MOVE_SEND_ONCE, (ANSWER * 4) as u32, to, ASKING);
    if port != 0 {
        m[0] |= COMPLEX;
        (m[HEAD], m[HEAD + 1], m[HEAD + 3]) = (1, port, MOVE_SEND << 16);
    }
    // 安全：m 是自己的一条完整的消息；发不出去的（那边没了）权利还在这边，还回去
    unsafe {
        if mach_msg(m.as_mut_ptr(), SEND | SEND_TIMEOUT, m[1], 0, 0, 0, 0) != 0 {
            mach_msg_destroy(m.as_mut_ptr());
        }
    }
}

/// 问 `mac` 那个进程要一块内存
fn ask(mac: u32, serial: u64, secret: u64) -> Option<*mut c_void> {
    /// 那边只查一张小表，答得慢多半是整台机器都忙
    const PATIENCE: u32 = 3000;
    let (mut to, mut back) = (0, 0);
    // 安全：都是自己的变量；端口用完各自还掉
    unsafe {
        if bootstrap_look_up(bootstrap_port, name(mac).as_ptr(), &mut to) != 0 {
            return None;
        }
        if mach_port_allocate(mach_task_self_, RIGHT_RECEIVE, &mut back) != 0 {
            mach_port_deallocate(mach_task_self_, to);
            return None;
        }
        let mut m = [0u32; ROOM];
        (m[0], m[1], m[2], m[3], m[5]) = (COPY_SEND | MAKE_SEND_ONCE << 8, (ASK * 4) as u32, to, back, ASKING);
        m[HEAD..HEAD + 4].copy_from_slice(&[
            serial as u32,
            (serial >> 32) as u32,
            secret as u32,
            (secret >> 32) as u32,
        ]);
        let how = SEND | SEND_TIMEOUT | RECEIVE | RECEIVE_TIMEOUT;
        let done = mach_msg(m.as_mut_ptr(), how, (ASK * 4) as u32, (ROOM * 4) as u32, back, PATIENCE, 0);
        mach_port_deallocate(mach_task_self_, to);
        let found = (done == 0 && m[0] & COMPLEX != 0 && m[HEAD] == 1).then(|| {
            let port = m[HEAD + 1];
            let surface = IOSurfaceLookupFromMachPort(port);
            mach_port_deallocate(mach_task_self_, port);
            surface
        });
        mach_port_mod_refs(mach_task_self_, back, RIGHT_RECEIVE, -1);
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::named::tests::shelf_at;
    use base_nt::shared::SharedKind;

    crate::late::late! { c"/System/Library/Frameworks/IOSurface.framework/IOSurface";
        fn IOSurfaceCreate(properties: *mut c_void) -> *mut c_void;
        fn IOSurfaceGetID(surface: *mut c_void) -> u32;
    }
    crate::late::late! { c"/System/Library/Frameworks/CoreFoundation.framework/CoreFoundation";
        fn CFPropertyListCreateWithData(allocator: *mut c_void, data: *mut c_void, options: u64, format: *mut i64, error: *mut *mut c_void) -> *mut c_void;
        fn CFDataCreate(allocator: *mut c_void, bytes: *const u8, length: i64) -> *mut c_void;
    }

    fn surface() -> Object {
        let list =
            br#"<plist version="1.0"><dict><key>IOSurfaceWidth</key><integer>16</integer><key>IOSurfaceHeight</key>
            <integer>16</integer><key>IOSurfaceBytesPerElement</key><integer>4</integer></dict></plist>"#;
        // 安全：list 是一份好的属性列表，建出来的几样用完各自放掉
        unsafe {
            let null = std::ptr::null_mut();
            let data = Object(CFDataCreate(null, list.as_ptr(), list.len() as i64));
            let list = CFPropertyListCreateWithData(null, data.0, 0, std::ptr::null_mut(), std::ptr::null_mut());
            let list = Object(list);
            Object(IOSurfaceCreate(list.0))
        }
    }

    /// 问自己走的是和问别的进程一样的路：号和暗号都对的才给，换过人的、没有的不给
    #[test]
    fn memory_goes_to_who_knows_the_secret() {
        let (path, a) = shelf_at("surfaces");
        let part = Part::make(a, SharedKind::KmtResource, b"").unwrap();
        let surface = surface();
        // 安全：surface 拿着它
        let id = unsafe { IOSurfaceGetID(surface.0) };
        assert!(!publish(&part, 0xffff_fff0), "没有这块内存");
        assert!(bring(&part, None).is_none());
        assert!(publish(&part, id));
        assert!(matches!(bring(&part, None).as_deref(), Some(Memory::Surface(found, _)) if *found == id));
        let (me, secret) = (std::process::id(), part.numbers[SECRET].load(Ordering::Acquire));
        let given = ask(me, part.serial(), secret).filter(|given| !given.is_null()).expect("自己答得出");
        // 安全：刚要到的，放在 Object 里一起还
        assert_eq!(unsafe { IOSurfaceGetID(Object(given).0) }, id);
        assert!(ask(me, part.serial(), secret ^ 1).is_none());
        assert!(ask(me, part.serial() + 1, secret).is_none());
        let serial = part.serial();
        drop(part);
        assert!(ask(me, serial, secret).is_none(), "资源没了，内存也不给了");
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }
}
