// SPDX-License-Identifier: LGPL-2.1-or-later
//! ADR 0338。微软 GetKeyboardLayout(List/Name)、LoadKeyboardLayoutW、ActivateKeyboardLayout。
//! 进程里装过的表共享，当前表和死键归各自的消息队列。拿锁时不进 TIS、不发消息。
use super::*;
use base_nt::layout::Table;
use std::sync::{MutexGuard, PoisonError};

#[derive(Default)]
pub(super) struct Layouts {
    source: String,
    loaded: Vec<Arc<Table>>,
    listed: bool,
    default: Option<Arc<Table>>,
    plain: u128,
    waiting: Option<Waiting>,
}

struct Waiting {
    hwnd: u32,
    thread: u64,
    handle: u64,
    keys: Vec<(u16, bool)>,
}

impl Layouts {
    fn add(&mut self, t: Arc<Table>) {
        if let Some(old) = self.loaded.iter_mut().find(|old| old.id == t.id) {
            *old = t;
        } else {
            self.loaded.push(t);
        }
    }
    fn find(&self, h: u64) -> Option<Arc<Table>> {
        self.loaded.iter().find(|t| t.handle() == h || u64::from(t.id) == h).cloned()
    }
}

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    fn layouts(&self) -> MutexGuard<'_, Layouts> {
        self.layouts.lock().unwrap_or_else(PoisonError::into_inner)
    }

    // 第一次建窗口或问键盘才碰 Carbon。两条线程同时来，只留先放进去的那份。
    pub(super) fn default_layout(&self) -> Arc<Table> {
        if let Some(t) = self.layouts().default.clone() {
            return t;
        }
        let (name, t) = crate::mac_layout::current().unwrap_or_else(|| (String::new(), Arc::new(Table::us())));
        let mut l = self.layouts();
        if let Some(t) = &l.default {
            return t.clone();
        }
        self.remap_keys.store((0..=255u8).any(|v| t.virtual_key(v) != v), Ordering::Release);
        l.source = name;
        l.add(t.clone());
        l.default = Some(t.clone());
        t
    }

    pub(super) fn selected(&self, thread: u64) -> Option<Arc<Table>> {
        self.queues.lock().unwrap_or_else(PoisonError::into_inner).get(&thread).and_then(|q| q.layout.clone())
    }
    fn active_layout(&self) -> Arc<Table> {
        self.selected(Self::thread_id()).unwrap_or_else(|| self.default_layout())
    }
    fn lookup_layout(&self, h: u64) -> Option<Arc<Table>> {
        let t = self.active_layout();
        if h == 0 || h == t.handle() {
            return Some(t);
        }
        self.layouts().loaded.iter().find(|t| t.handle() == h).cloned()
    }

    /// WM_INPUTLANGCHANGEREQUEST 先投给焦点，窗口过程不交给 DefWindowProc 就不换。
    pub(super) fn layout_changed(&self) {
        let Some((name, t)) = crate::mac_layout::current() else { return };
        let (focus, home) = self.key_home();
        {
            let mut l = self.layouts();
            if l.source == name {
                return;
            }
            l.source = name;
            l.add(t.clone());
            if focus == 0 || home.is_some() {
                l.default = Some(t.clone());
                self.abandon(&mut l);
            }
        }
        self.remap_keys.store(true, Ordering::Release);
        if focus != 0 && home.is_none() {
            let Some(thread) = self.windows.with(focus.into(), |w| w.thread) else { return };
            let mut l = self.layouts();
            if l.waiting.as_ref().is_some_and(|w| w.hwnd != focus) {
                self.abandon(&mut l);
            }
            let keys = l.waiting.take().map(|w| w.keys).unwrap_or_default();
            l.waiting = Some(Waiting { hwnd: focus, thread, handle: t.handle(), keys });
            self.layout_pending.store(true, Ordering::Release);
            drop(l);
            self.post(focus.into(), 0x50, 0, t.handle());
            // Queue::due 先取投递的消息。窗口忽略请求也会走到这里，不必等待回调或猜返回值。
            self.push_event(thread, base_nt::queue::Event::LayoutReady(t.handle()));
        } else {
            let mut queues = self.queues.lock().unwrap_or_else(PoisonError::into_inner);
            for q in queues.values_mut() {
                q.layout = Some(t.clone());
                q.dead = Default::default();
                q.other_dead.clear();
            }
            drop(queues);
            self.rebind_hotkeys();
        }
    }

    // Keyboard Input Overview、GetAsyncKeyState：不把旧窗口的按键转给新前台。
    // 已经按下的键仍要记下松开，只改桌面状态，不在布局锁里调用钩子。
    fn abandon(&self, l: &mut Layouts) {
        if let Some(w) = l.waiting.take() {
            self.layout_pending.store(false, Ordering::Release);
            self.release_abandoned(&w.keys);
        }
    }

    fn release_abandoned(&self, keys: &[(u16, bool)]) {
        for &(code, up) in keys {
            if up {
                if let Some(slot) = self.mac_down.get(usize::from(code)) {
                    let vk = slot.swap(0, Ordering::Relaxed);
                    if vk != 0 {
                        let _changing = self.desk().changing_keys();
                        self.desk().hold(vk, false, true);
                    }
                }
            }
        }
    }

    pub(super) fn cancel_layout(&self, hwnd: u32) {
        if self.layout_pending.load(Ordering::Acquire) {
            let mut l = self.layouts();
            if l.waiting.as_ref().is_some_and(|w| w.hwnd == hwnd) {
                self.abandon(&mut l);
            }
        }
    }

    pub(super) fn leave_layout(&self) {
        let mut l = self.layouts();
        self.abandon(&mut l);
        l.plain = 0;
        for slot in &self.mac_down {
            slot.store(0, Ordering::Relaxed);
        }
    }

    // RAWINPUTDEVICE：输入法视图还没撤走就登记了原始输入，按下和松开要走同一条路。
    pub(super) fn plain_key(&self, code: u16, disabled: bool) -> bool {
        let Some(bit) = 1u128.checked_shl(code.into()) else { return false };
        let mut l = self.layouts();
        if disabled {
            l.plain |= bit;
        }
        l.plain & bit != 0
    }

    pub(super) fn release_plain(&self, code: u16) -> bool {
        let Some(bit) = 1u128.checked_shl(code.into()) else { return false };
        let mut l = self.layouts();
        let was = l.plain & bit != 0;
        l.plain &= !bit;
        was
    }

    pub(super) fn mac_key(&self, code: u16, up: bool) {
        if self.layout_pending.load(Ordering::Acquire) {
            // 旧焦点已经离开、线程退出或窗口一直不取投递时，不把键留给后来的窗口。
            let owner = self.key_home();
            let mut l = self.layouts();
            if let Some(waiting) = &mut l.waiting {
                if (waiting.hwnd, None) == owner && waiting.keys.len() < 1024 {
                    waiting.keys.push((code, up));
                    return;
                }
                self.abandon(&mut l);
            }
        }
        self.mac_key_now(code, up);
    }
    fn mac_key_now(&self, code: u16, up: bool) {
        if let Some((pos, scan, extended)) = crate::mac_input::key(code) {
            let vk = self.input_vk(pos, Some((code, up)));
            // layouts.c 的 OEM_102 固定在 56，另一键在 29。
            let scan = match (pos, vk) {
                (0xc0, 0xe2) => 0x56,
                (0xe2, 0xdc | 0xde) => 0x29,
                _ => scan,
            };
            let key = base_nt::input::Key { vk, scan, extended, up, packet: None };
            if !self.keyboard_refuses(key) {
                let _changing = self.desk().changing_keys();
                self.press(key, 0, raw::MAC_KEYBOARD);
            }
        }
    }

    pub(super) fn layout_ready(&self, id: u64) {
        loop {
            let (hwnd, keys) = {
                let mut l = self.layouts();
                let Some(waiting) = &mut l.waiting else { return };
                if waiting.handle != id || waiting.thread != Self::thread_id() {
                    return;
                }
                if waiting.keys.is_empty() {
                    l.waiting = None;
                    self.layout_pending.store(false, Ordering::Release);
                    return;
                }
                (waiting.hwnd, std::mem::take(&mut waiting.keys))
            };
            for (i, &(code, up)) in keys.iter().enumerate() {
                if self.key_home() != (hwnd, None) {
                    self.release_abandoned(&keys[i..]);
                    self.cancel_layout(hwnd);
                    return;
                }
                self.mac_key_now(code, up);
            }
        }
    }

    // Keyboard Input Overview：按键归焦点窗口。共享输入队列时，它和前台窗口可能分属不同线程。
    fn key_thread(&self) -> Option<u64> {
        let (focus, home) = self.key_home();
        if focus == 0 || home.is_some() {
            return None;
        }
        self.windows.with(focus.into(), |w| w.thread)
    }

    // 按着时切换仍要松开原来的虚拟键。
    pub(super) fn input_vk(&self, position: u8, mac: Option<(u16, bool)>) -> u8 {
        // WM_KEYDOWN、WM_KEYUP：美式快路也按物理键记第一次按下的值，不能拿别的键的状态猜。
        let slot = mac.and_then(|(code, up)| self.mac_down.get(usize::from(code)).map(|s| (s, up)));
        if let Some((slot, up)) = slot {
            let held = if up { slot.swap(0, Ordering::Relaxed) } else { slot.load(Ordering::Relaxed) };
            if held != 0 {
                return held;
            }
        }
        let vk = if self.remap_keys.load(Ordering::Acquire) {
            let selected = self.key_thread().and_then(|thread| self.selected(thread));
            selected
                .or_else(|| self.layouts().default.clone())
                .map_or(position, |t| t.virtual_key(if mac.is_some() { t.mac_position(position) } else { position }))
        } else {
            position
        };
        if let Some((slot, false)) = slot {
            slot.store(vk, Ordering::Relaxed);
        }
        vk
    }

    /// GetKeyboardLayout：没有消息队列的别的线程仍答 0（w_keyboard.h）。
    pub(super) fn keyboard_layout(&self, a: &Arguments) -> Status {
        let me = Self::thread_id();
        let thread = u64::from(a.u32(0));
        if thread == 0 || thread == me {
            return Status(self.active_layout().handle() as u32);
        }
        let Some(t) = self.queues.lock().unwrap_or_else(PoisonError::into_inner).get(&thread).map(|q| q.layout.clone())
        else {
            return Status(0);
        };
        Status(t.unwrap_or_else(|| self.default_layout()).handle() as u32)
    }

    fn list_layouts(&self) {
        self.default_layout();
        let known = {
            let l = self.layouts();
            if l.listed {
                return;
            }
            l.loaded.iter().map(|t| t.id).collect()
        };
        let enabled = crate::mac_layout::enabled(known);
        let mut l = self.layouts();
        for t in enabled {
            if l.find(t.handle()).is_none() {
                l.add(t);
            }
        }
        l.listed = true;
    }

    pub(super) fn keyboard_layout_list(&self, a: &Arguments) -> Status {
        self.list_layouts();
        let size = a.u32(0) as i32;
        let list: Vec<_> = self.layouts().loaded.iter().map(|t| t.handle()).collect();
        if size <= 0 {
            return Status(list.len() as u32);
        }
        let bytes: Vec<_> = list.into_iter().take(size as usize).flat_map(u64::to_le_bytes).collect();
        Status(if self.memory.write(a.get(1), &bytes) { bytes.len() as u32 / 8 } else { 0 })
    }

    pub(super) fn keyboard_layout_name(&self, a: &Arguments) -> Status {
        let text: Vec<_> =
            format!("{:08X}", self.active_layout().id).encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
        Status(u32::from(self.memory.write(a.get(0), &text)))
    }

    /// 补丁 0350 约定：标志最高位是装入 KLID。没有 KLF_ACTIVATE 也能拿到表，绝不改 Mac 的选择。
    pub(super) fn activate_keyboard_layout(&self, a: &Arguments) -> Status {
        let flags = a.u32(1);
        let h = a.get(0);
        if flags & 0x80000000 != 0 {
            self.default_layout();
            let Ok(id) = u16::try_from(h) else { return Status(0) };
            if id < 2 {
                return Status(0);
            }
            let known = self.layouts().find(h);
            let t = if let Some(t) = known {
                t
            } else {
                // ADR 0338：桌面优先用实际键帽。无头时六张已问过的表用替身，
                // 其余布局仍按原路只读找表，不能因为还没答卷就丢掉宿主支持的布局。
                let named = || crate::main_thread::on_main(move || crate::mac_layout::named(id)).map(|(_, t)| t);
                let standard = || Table::standard(id);
                let table =
                    if crate::cocoa::headless() { standard().or_else(named) } else { named().or_else(standard) };
                let Some(table) = table else { return Status(0) };
                let t = Arc::new(table);
                self.layouts().add(t.clone());
                t
            };
            if flags & 1 != 0 {
                self.switch_layout(t.handle(), flags, 0);
            }
            return Status(t.handle() as u32);
        }
        Status(self.switch_layout(h, flags, 0))
    }

    /// ActivateKeyboardLayout 答旧表。DefWindowProc 接受请求后才同步发 WM_INPUTLANGCHANGE。
    pub(super) fn switch_layout(&self, h: u64, flags: u32, request: u32) -> u32 {
        let old = self.active_layout();
        let process = flags & 0x100 != 0;
        if h <= 1 {
            self.list_layouts();
        }
        let next = {
            let mut l = self.layouts();
            let Some(pos) = l.loaded.iter().position(|t| t.id == old.id) else { return 0 };
            let n = l.loaded.len();
            let t = match h {
                0 => l.loaded[(pos + n - 1) % n].clone(),
                1 => l.loaded[(pos + 1) % n].clone(),
                _ => match l.find(h) {
                    Some(t) => t,
                    None => return 0,
                },
            };
            if flags & 8 != 0 {
                if let Some(i) = l.loaded.iter().position(|x| x.id == t.id) {
                    l.loaded[..=i].rotate_right(1);
                }
            }
            if process || request != 0 {
                l.default = Some(t.clone());
            }
            t
        };
        let changed = !Arc::ptr_eq(&old, &next);
        if changed || process {
            self.remap_keys.store(true, Ordering::Release);
            let mut queues = self.queues.lock().unwrap_or_else(PoisonError::into_inner);
            self.own_queue(&mut queues);
            for (&thread, q) in &mut *queues {
                if process || thread == Self::thread_id() {
                    q.layout = Some(next.clone());
                    q.dead = Default::default();
                    q.other_dead.clear();
                }
            }
        }
        if changed {
            self.rebind_hotkeys();
            let focus = if request != 0 { request } else { self.input.of(Self::thread_id()).focus };
            let focus = self.windows.root(focus.into()).unwrap_or(focus);
            // WM_INPUTLANGCHANGE 和 LOGFONTW.lfCharSet：俄文、日文，其他已列西欧布局为 ANSI。
            let charset = match next.id {
                0x419 => 204,
                0x411 => 128,
                _ => 0,
            };
            if focus != 0 {
                self.send(focus, 0x51, charset, next.handle());
            }
        }
        old.handle() as u32
    }

    pub(super) fn map_virtual_key(&self, a: &Arguments) -> Status {
        Status(self.lookup_layout(a.get(2)).map_or(0, |t| t.map(a.u32(0), a.u32(1))))
    }

    /// ToUnicodeEx 第 2 位只预览。别的布局的查询不借走当前表的死键。放字的那块先整个清零，写不出字也清；
    /// 大小不是正的清一个字、错误码 87（askpack/pad.c、unipad.c）
    pub(super) fn to_unicode(&self, a: &Arguments) -> Status {
        let mut state = [0; 256];
        let Some(t) = self.lookup_layout(a.get(6)) else { return Status(0) };
        if !self.memory.read(a.get(2), &mut state) {
            return Status(0);
        }
        let size = usize::try_from(a.u32(4) as i32).unwrap_or(0);
        let empty = [0; 512];
        let mut left = size.max(1) * 2;
        let mut at = a.get(3);
        while left > 0 && self.memory.write(at, &empty[..left.min(empty.len())]) {
            at += left.min(empty.len()) as u64;
            left -= left.min(empty.len());
        }
        if size == 0 {
            self.set_last_error(87); // ERROR_INVALID_PARAMETER
            return Status(0);
        }
        let current = self.active_layout();
        let (count, text) = self.with_own_queue(|q| {
            let dead = if Arc::ptr_eq(&t, &current) { &mut q.dead } else { q.other_dead.entry(t.id).or_default() };
            t.unicode(a.u32(0), a.u32(1), &state, size, a.u32(5), dead)
        });
        let bytes: Vec<_> = text.into_iter().flat_map(u16::to_le_bytes).collect();
        if !self.memory.write(a.get(3), &bytes) {
            return Status(0);
        }
        Status(count as u32)
    }
    pub(super) fn key_name_text(&self, a: &Arguments) -> Status {
        let size = usize::try_from(a.u32(2) as i32).unwrap_or(0);
        let (count, text) = self.active_layout().name(a.u32(0), size.min(4096));
        let bytes: Vec<_> = text.into_iter().flat_map(u16::to_le_bytes).collect();
        if !bytes.is_empty() && !self.memory.write(a.get(1), &bytes) {
            return Status(0);
        }
        Status(count as u32)
    }
    pub(super) fn vk_key_scan(&self, a: &Arguments) -> Status {
        Status(self.lookup_layout(a.get(1)).map_or(0xffff, |t| u32::from(t.scan(a.get(0) as u16))))
    }

    // 同字体登记，只填当前进程看到的 Preload，不写系统，也不把用户选过的布局存回种子。
    pub(super) fn preload(&self, key: &Key) {
        if key.is_keyboard_preload() && !crate::runtime_registry::is_registering() {
            self.list_layouts();
            let t = self.default_layout();
            let ids: Vec<_> = self.layouts().loaded.iter().map(|x| x.id).filter(|&id| id != t.id).collect();
            let value = |n: &str, id: u16| {
                (
                    n.encode_utf16().collect(),
                    1,
                    format!("{id:08X}").encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect(),
                )
            };
            key.fill(
                std::iter::once(t.id).chain(ids).enumerate().map(|(i, id)| value(&(i + 1).to_string(), id)).collect(),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calls::objects::tests::{Alone, TestHost};
    use base_nt::layout::US;

    // WM_KEYDOWN 第 30 位、WM_KEYUP：按住跨过布局切换，连发和松开仍是第一次按下的键。
    #[test]
    fn review_repeat_after_us() {
        let c = Calls::<TestHost, Alone>::new(Alone, crate::pages::MacPages::without_low());
        c.default_layout();
        c.mac_key(16, false);
        let de = Arc::new(Table::build(0x407, [(16, b'Y')], |_, _, _| Some((vec![122], 0))));
        let id = de.handle();
        c.layouts().add(de);
        c.switch_layout(id, 0x100, 0);
        c.mac_key(16, false);
        c.mac_key(16, true);
        assert!(!c.desk().held().down(b'Y') && !c.desk().held().down(b'Z'));
    }

    // Keyboard Input Overview：原线程取到布局应答时前台已经走了，不能再向新前台打字。
    #[test]
    fn review_late_layout() {
        let c = Calls::<TestHost, Alone>::new(Alone, crate::pages::MacPages::without_low());
        c.layouts().waiting = Some(Waiting { hwnd: 1, thread: 0, handle: US, keys: vec![(16, false)] });
        c.layout_pending.store(true, Ordering::Release);
        c.layout_ready(US);
        assert!(!c.desk().held().down(b'Y'));
        assert!(!c.layout_pending.load(Ordering::Acquire));
    }

    // GetAsyncKeyState：切换期间已经收到的松开，不能随过期的布局请求丢掉。
    #[test]
    fn review_late_release() {
        let c = Calls::<TestHost, Alone>::new(Alone, crate::pages::MacPages::without_low());
        c.mac_key(0x38, false);
        assert!(c.desk().is_held(0xa0));
        c.layouts().waiting = Some(Waiting { hwnd: 1, thread: 0, handle: US, keys: vec![(0x38, true)] });
        c.layout_pending.store(true, Ordering::Release);
        c.mac_key(16, false);
        assert!(!c.desk().is_held(0xa0));
    }

    // Keyboard Input Overview：后台线程仍记着自己的焦点，不能收前台的字。
    #[test]
    fn review_background_ime() -> Result<(), &'static str> {
        let c = Calls::<TestHost, Alone>::new(Alone, crate::pages::MacPages::without_low());
        let hwnd = c.windows.add(Default::default()).ok_or("没有窗口")?;
        c.input.set_focus(0, hwnd);
        let himc = c.window_context(hwnd.into());
        c.with_own_queue(|_| ());
        c.ime_key(base_nt::imc::Stroke { hwnd, himc, changes: vec![] }, None);
        let all = base_nt::queue::Filter { window: base_nt::queue::Window::Any, first: 0, last: 0, kinds: 0 };
        assert!(c.with_own_queue(|q| q.take(all, true)).is_none());
        Ok(())
    }

    // Window/od_rawkey_nolegacy：登记与 AppKit 刷新之间到的物理键也要有按下和松开。
    #[test]
    fn review_raw_pair() -> Result<(), &'static str> {
        raw_pair(base_nt::raw_input::RIDEV_NOLEGACY)
    }

    // Window/od_rawkey：没有要求去掉老消息的程序也要收到原始按键。
    #[test]
    fn review_shared_raw() -> Result<(), &'static str> {
        raw_pair(0)
    }

    fn raw_pair(flags: u32) -> Result<(), &'static str> {
        use crate::mac_input::MacInput;
        use base_nt::raw_input::Device;
        let c = Arc::new(Calls::<TestHost, Alone>::new(Alone, crate::pages::MacPages::without_low()));
        let hwnd = c.windows.add(Default::default()).ok_or("没有窗口")?;
        c.input.set_foreground(hwnd);
        c.input.set_focus(0, hwnd);
        c.with_own_queue(|_| ());
        let himc = c.ime_context(hwnd).ok_or("没有上下文")?;
        let keyboard = Device { page: 1, usage: 6, flags, target: 0 };
        c.raw_input
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .register(&[keyboard], |_| true)
            .map_err(|_| "登记失败")?;
        let input = base_nt::imc::Stroke { hwnd, himc, changes: vec![] };
        c.mac_input(MacInput::Ime(input, Some((16, false))));
        c.mac_input(MacInput::ImeRelease(16));
        assert_eq!(c.with_own_queue(|q| q.raw_input().count()), 2);
        assert!(!c.desk().held().down(b'Y'));
        Ok(())
    }

    #[test]
    fn loaded_is_not_active_and_switch_resets_dead() {
        let calls = Calls::<TestHost, Alone>::new(Alone, crate::pages::MacPages::without_low());
        let de = Arc::new(Table::build(0x407, [(6, b'Z'), (16, b'Y'), (5, 0xde)], |code, _, state| {
            Some(match (code, state) {
                (6, 0) => (vec![121], 0),
                (16, 0) => (vec![122], 0),
                (5, 0) => (vec![], 1),
                (0x31, 1) => (vec![180], 0),
                _ => (vec![233], 0),
            })
        }));
        let h = de.handle();
        calls.default_layout();
        calls.layouts().add(de);
        assert_eq!(calls.activate_keyboard_layout(&Arguments::over(&[0x407, 0x80000000])), Status(h as u32));
        assert_eq!(calls.active_layout().handle(), US);
        assert_eq!(calls.keyboard_layout_list(&Arguments::over(&[0, 0])), Status(2));
        assert_eq!(calls.switch_layout(1, 0, 0), US as u32);
        assert_eq!(calls.active_layout().map(0x15, 1), 90);
        assert_eq!(calls.lookup_layout(US).map(|t| t.map(0x15, 1)), Some(89));
        let state = [0u8; 256];
        let type_key = |vk, flags| {
            let mut buf = [0u16; 4];
            let a = [vk, 0, state.as_ptr() as u64, buf.as_mut_ptr() as u64, 4, flags, h];
            (calls.to_unicode(&Arguments::over(&a)).0 as i32, buf[0])
        };
        assert_eq!(type_key(0xde, 0), (-1, 180));
        assert_eq!(type_key(90, 4), (1, 233));
        assert_eq!(calls.switch_layout(0, 0, 0), h as u32);
        assert_eq!(calls.active_layout().handle(), US);
        assert_eq!(calls.switch_layout(h, 0, 0), US as u32);
        assert_eq!(type_key(90, 0), (1, 122));
        // 没有前台窗口时模拟进程级切换。Mac 和 SendInput 的扫描码走同一个位置表。
        calls.switch_layout(h, 0x100, 0);
        assert_eq!(calls.input_vk(b'Y', Some((16, false))), b'Z');
        assert_eq!(calls.input_vk(base_nt::input::key_of_scan(0x15, false), None), b'Z');
        calls.switch_layout(US, 0x100, 0);
        assert_eq!(calls.input_vk(b'Y', Some((16, true))), b'Z');
        assert_eq!(calls.input_vk(b'Y', Some((16, false))), b'Y');
    }
}
