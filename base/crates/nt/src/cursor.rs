// SPDX-License-Identifier: LGPL-2.1-or-later
//! 光标和图标（ADR 0287）：句柄表、共享的（LR_SHARED）按模块和资源找、动画光标的每一步、删。
//!
//! 和借来的 user32 的分工（接口照 Wine 的 `include/ntuser.h`，只当线索）：user32 自己读资源、挑大小、建好位图，
//! 再 `NtUserCreateCursorIcon` 要一个句柄、`NtUserSetCursorIconData` 把一帧帧（宽、高、彩色、预乘 alpha 的、掩码三张位图、热点）
//! 交过来，位图从此归底座，删光标时一起删；`LoadImage(LR_SHARED)` 先 `NtUserFindExistingCursorIcon` 按模块全名和资源找。
//! 行为照真 Windows 的 `tools/nt-answers/w_cursor.h`。
//!
//! 句柄和窗口在同一个空间里，但低 16 位是奇数（窗口是偶数，[`crate::window`]），不会撞。
//! 菜单、快捷键表（[`crate::menu`]，ADR 0310）也在这张表里拿句柄（格子的 `other`），和光标不会撞。

use std::sync::{Mutex, PoisonError};

use crate::metrics::Rect;

/// 文档「LoadImageW」的 LR_SHARED
pub const LR_SHARED: u32 = 0x8000;

/// 一帧：多大、热点、三张位图（GDI 句柄；彩色、预乘了 alpha 的、掩码。没有彩色的掩码有两倍高，下面一半是 XOR）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub color: u64,
    pub alpha: u64,
    pub mask: u64,
    pub hotspot: (i32, i32),
}

impl Frame {
    /// 这一帧的位图（删的时候一起删）
    pub fn bitmaps(&self) -> impl Iterator<Item = u64> {
        [self.color, self.alpha, self.mask].into_iter().filter(|&b| b != 0)
    }
}

/// 从哪个资源来的（LoadImage 给的资源名）：自己建的是 None
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Resource {
    #[default]
    None,
    Id(u16),
    Name(Vec<u16>),
}

/// 光标里装着什么
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Body {
    /// 刚 `NtUserCreateCursorIcon`，还没交数据
    #[default]
    Empty,
    Still(Frame),
    /// 动画光标：每一步是哪一帧（帧也是光标句柄，几步可以是同一帧）、一共几帧
    Animated {
        // 「DrawIconEx」按步取图。借来的 user32 把 ANI 的 rate 按步交过来，同一张图可以有不同时长。
        steps: Vec<(u32, u32)>,
        frames: u32,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Icon {
    pub is_icon: bool,
    /// LoadImage 带 LR_SHARED 建的（系统光标都是）：DestroyCursor 删不掉
    pub shared: bool,
    /// 模块的全名（共享的按它找）、资源名、资源（user32 给的 HRSRC，共享的按它找）
    pub module: Vec<u16>,
    pub resource: Resource,
    pub rsrc: u64,
    /// 这一步停多久（1/60 秒）
    pub delay: u32,
    pub body: Body,
    /// 是动画光标里的一帧（跟着整个光标删）
    pub part: bool,
}

/// `NtUserSetCursorIconData` 交来的：标志（LR_*）、几步几帧、每一步的帧号和停多久（没给是按次序、都是 `delay`）
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Data {
    pub flags: u32,
    pub delay: u32,
    pub frames: Vec<Frame>,
    /// 动画的：每一步（帧号、停多久）；静的是空的
    pub steps: Vec<(u32, u32)>,
    pub rsrc: u64,
}

/// ADR 0287：静图只留第一帧，动画只给步序里出现的帧分子句柄。
/// 同一张位图也可能给别的帧用。按宿主 GDI 表的格号（低 16 位）认，短句柄和完整句柄算一次。
fn unused_bitmaps(frames: &[Frame], made: &[Option<u32>]) -> Vec<u64> {
    if frames.len() == 1 || (!made.is_empty() && made.iter().all(Option::is_some)) {
        return Vec::new();
    }
    let kept = |i: usize| made.get(i).map_or(i == 0, Option::is_some);
    let mut seen = std::collections::HashSet::new();
    for (i, frame) in frames.iter().enumerate() {
        if kept(i) {
            seen.extend(frame.bitmaps().map(|h| h as u16));
        }
    }
    let mut unused = Vec::new();
    for (i, frame) in frames.iter().enumerate() {
        if !kept(i) {
            unused.extend(frame.bitmaps().filter(|&h| seen.insert(h as u16)));
        }
    }
    unused
}

/// 删的结果
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Destroyed {
    /// 没有这个光标
    Missing,
    /// 共享的，不删
    Shared,
    /// 删了：这些位图也要删
    Freed(Vec<u64>),
}

pub(crate) struct Slot {
    pub(crate) uses: u16,
    pub(crate) icon: Option<Icon>,
    /// 不是光标的：菜单、快捷键表（[`crate::menu::Other`]）
    pub(crate) other: Option<crate::menu::Other>,
}

impl Slot {
    fn empty(&self) -> bool {
        self.icon.is_none() && self.other.is_none()
    }
}

/// 最多几格：低 16 位从 0x21 起、隔 2
const MOST: usize = (0x1_0000 - 0x21) / 2;

pub(crate) fn handle_of(index: usize, uses: u16) -> u32 {
    u32::from(uses) << 16 | (0x21 + 2 * index) as u32
}

pub(crate) fn index_of(handle: u64) -> Option<usize> {
    let low = (handle & 0xffff) as usize;
    (low >= 0x21 && low % 2 == 1).then(|| (low - 0x21) / 2)
}

/// 光标表（菜单、快捷键表也在这儿拿句柄）
#[derive(Default)]
pub struct Icons {
    pub(crate) objects: crate::gui::UserObjects,
    slots: Mutex<Vec<Slot>>,
}

impl Icons {
    pub fn counted(objects: crate::gui::UserObjects) -> Self {
        Self { objects, ..Self::default() }
    }

    pub fn new() -> Icons {
        Icons::default()
    }

    /// LoadImage 的 LR_SHARED 和 ADR 0287。菜单、快捷键表和非共享图标要回收。
    /// 静态共享图的位图交给无头题另查，放开这里的锁才查 GDI 表。
    #[cfg(feature = "ui-audit")]
    pub fn audit(&self) -> (usize, Vec<u32>) {
        let slots = self.slots();
        let mut owned = 0;
        let mut images = Vec::new();
        for slot in slots.iter().filter(|s| !s.empty()) {
            if let Some(Icon { shared: true, body: Body::Still(frame), .. }) = &slot.icon {
                images.extend(frame.bitmaps().map(|h| h as u32));
            } else {
                owned += 1;
            }
        }
        (owned, images)
    }

    pub(crate) fn slots(&self) -> std::sync::MutexGuard<'_, Vec<Slot>> {
        self.slots.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn put(&self, slots: &mut Vec<Slot>, icon: Icon) -> Option<u32> {
        self.put_slot(slots, Some(icon), None)
    }

    /// 占一个空格子，放光标或者别的（菜单、快捷键表）。满了答 None
    pub(crate) fn put_slot(
        &self,
        slots: &mut Vec<Slot>,
        icon: Option<Icon>,
        other: Option<crate::menu::Other>,
    ) -> Option<u32> {
        if let Some(index) = slots.iter().position(Slot::empty) {
            let slot = &mut slots[index];
            slot.uses = slot.uses.wrapping_add(1).max(1);
            slot.icon = icon;
            slot.other = other;
            self.objects.add();
            return Some(handle_of(index, slot.uses));
        }
        if slots.len() >= MOST {
            return None;
        }
        slots.push(Slot { uses: 1, icon, other });
        self.objects.add();
        Some(handle_of(slots.len() - 1, 1))
    }

    fn find(slots: &[Slot], handle: u64) -> Option<usize> {
        let index = index_of(handle)?;
        let slot = slots.get(index)?;
        (slot.icon.is_some() && handle as u32 == handle_of(index, slot.uses)).then_some(index)
    }

    /// `NtUserCreateCursorIcon`：要一个空的句柄。满了答 None
    pub fn create(&self, is_icon: bool) -> Option<u32> {
        self.put(&mut self.slots(), Icon { is_icon, ..Icon::default() })
    }

    /// 有没有这个光标
    pub fn exists(&self, handle: u64) -> bool {
        Self::find(&self.slots(), handle).is_some()
    }

    /// 对这个光标做 `f`；不在答 None
    pub fn with<R>(&self, handle: u64, f: impl FnOnce(&Icon) -> R) -> Option<R> {
        let slots = self.slots();
        let index = Self::find(&slots, handle)?;
        slots[index].icon.as_ref().map(f)
    }

    /// `NtUserSetCursorIconData`：交数据。已经交过、没有这个光标答 None（真 Windows 的错误码 ERROR_INVALID_CURSOR_HANDLE）。
    /// 动画的每一帧建成自己的句柄（几步用同一帧时是同一个句柄）；帧号超了用最后一帧
    /// 微软「DestroyCursor」、ADR 0287：成功后整批位图归底座。返回没用上的位图，交宿主放锁后收回。
    /// 失败时全部仍归 user32，不能提前删。
    pub fn set_data(&self, handle: u64, module: Vec<u16>, resource: Resource, data: Data) -> Option<Vec<u64>> {
        let mut slots = self.slots();
        let index = Self::find(&slots, handle)?;
        let is_icon = {
            let icon = slots[index].icon.as_ref()?;
            if icon.body != Body::Empty || data.frames.is_empty() {
                return None;
            }
            icon.is_icon
        };
        let mut made: Vec<Option<u32>> = Vec::new();
        let body = if data.steps.is_empty() {
            Body::Still(data.frames[0])
        } else {
            let last = data.frames.len() - 1;
            made.resize(data.frames.len(), None);
            let mut steps = Vec::with_capacity(data.steps.len());
            for &(frame, delay) in &data.steps {
                let frame = (frame as usize).min(last);
                let step = match made[frame] {
                    Some(h) => h,
                    None => {
                        let part = Icon {
                            is_icon,
                            delay,
                            body: Body::Still(data.frames[frame]),
                            part: true,
                            ..Icon::default()
                        };
                        let Some(h) = self.put(&mut slots, part) else {
                            // 交不进来时位图仍由 user32 收回，撤销已分的帧句柄。
                            for part in made.into_iter().flatten() {
                                if let Some(slot) = Self::find(&slots, part.into()) {
                                    slots[slot].icon = None;
                                    self.objects.remove();
                                }
                            }
                            return None;
                        };
                        made[frame] = Some(h);
                        h
                    }
                };
                steps.push((step, delay));
            }
            Body::Animated { steps, frames: data.frames.len() as u32 }
        };
        let shared = data.flags & LR_SHARED != 0;
        let icon = slots[index].icon.as_mut()?;
        icon.delay = data.delay;
        icon.body = body;
        icon.shared = shared;
        icon.rsrc = if shared && !module.is_empty() { data.rsrc } else { 0 };
        icon.module = module;
        icon.resource = resource;
        drop(slots);
        Some(unused_bitmaps(&data.frames, &made))
    }

    /// `NtUserFindExistingCursorIcon`：共享的里面模块全名和资源都对得上的（不分大小写比模块名）；新建的先找到
    pub fn find_shared(&self, module: &[u16], rsrc: u64) -> Option<u32> {
        let slots = self.slots();
        let fold = |c: &u16| if (u16::from(b'A')..=u16::from(b'Z')).contains(c) { c + 32 } else { *c };
        slots
            .iter()
            .enumerate()
            .rev()
            .find(|(_, s)| {
                s.icon.as_ref().is_some_and(|i| {
                    i.shared
                        && i.rsrc == rsrc
                        && rsrc != 0
                        && i.module.len() == module.len()
                        && i.module.iter().map(fold).eq(module.iter().map(fold))
                })
            })
            .map(|(index, s)| handle_of(index, s.uses))
    }

    /// 第 `step` 步的那一帧（静的光标不管第几步都是它那一帧）；没有、还没交数据、步数超了答 None
    pub fn frame(&self, handle: u64, step: u32) -> Option<Frame> {
        let slots = self.slots();
        let index = Self::find(&slots, handle)?;
        match &slots[index].icon.as_ref()?.body {
            Body::Empty => None,
            Body::Still(frame) => Some(*frame),
            Body::Animated { steps, .. } => {
                let part = Self::find(&slots, u64::from(steps.get(step as usize)?.0))?;
                match &slots[part].icon.as_ref()?.body {
                    Body::Still(frame) => Some(*frame),
                    _ => None,
                }
            }
        }
    }

    /// `NtUserGetCursorFrameInfo`：第 `step` 步是哪个句柄、停多久、一共几步（只有一帧的答 0 和 1；
    /// 一步的动画答 ~0，照 Wine 的 user32 读法）
    pub fn frame_info(&self, handle: u64, step: u32) -> Option<(u32, u32, u32)> {
        let slots = self.slots();
        let index = Self::find(&slots, handle)?;
        let icon = slots[index].icon.as_ref()?;
        match &icon.body {
            Body::Animated { steps, frames } if *frames > 1 => {
                let &(part, delay) = steps.get(step as usize)?;
                let count = if steps.len() == 1 { u32::MAX } else { steps.len() as u32 };
                Some((part, delay, count))
            }
            _ => Some((handle as u32, 0, 1)),
        }
    }

    /// 删：共享的不删（答 [`Destroyed::Shared`]）；动画的连每一帧一起删。答要删的位图
    pub fn destroy(&self, handle: u64) -> Destroyed {
        let mut slots = self.slots();
        let Some(index) = Self::find(&slots, handle) else { return Destroyed::Missing };
        if slots[index].icon.as_ref().is_some_and(|i| i.shared) {
            return Destroyed::Shared;
        }
        let Some(icon) = slots[index].icon.take() else { return Destroyed::Missing };
        self.objects.remove();
        let mut bitmaps = Vec::new();
        match icon.body {
            Body::Empty => {}
            Body::Still(frame) => bitmaps.extend(frame.bitmaps()),
            Body::Animated { steps, .. } => {
                for (part, _) in steps {
                    if let Some(i) = Self::find(&slots, u64::from(part)) {
                        if let Some(part) = slots[i].icon.take() {
                            self.objects.remove();
                            if let Body::Still(frame) = part.body {
                                bitmaps.extend(frame.bitmaps());
                            }
                        }
                    }
                }
            }
        }
        Destroyed::Freed(bitmaps)
    }
}

/// 一条线程的光标（文档「SetCursor」「ShowCursor」：每条线程自己的，真 Windows 的 `Window/cursor_show_thread`、
/// `cursor_set_thread`）：换成了哪个（`None` 是还没换过）、显示计数
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Shown {
    pub cursor: Option<u64>,
    pub count: i32,
}

#[derive(Default)]
struct PointerState {
    threads: std::collections::HashMap<u64, Shown>,
    clip: Option<(Rect, u64)>,
    /// 装过的系统光标：号 → 句柄（共享的，不会删）
    system: std::collections::HashMap<u32, u64>,
}

/// 光标：每条线程的 [`Shown`]、关在哪一块（[`clip_for`]）和是哪个进程关的
#[derive(Default)]
pub struct Pointer {
    state: Mutex<PointerState>,
}

impl Pointer {
    pub fn new() -> Pointer {
        Pointer::default()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, PointerState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// `thread` 的光标和计数
    pub fn of(&self, thread: u64) -> Shown {
        self.lock().threads.get(&thread).copied().unwrap_or_default()
    }

    /// `thread` 换光标，答原来的（还没换过答 `None`）
    pub fn set_cursor(&self, thread: u64, cursor: u64) -> Option<u64> {
        self.lock().threads.entry(thread).or_default().cursor.replace(cursor)
    }

    /// 文档「ShowCursor」：`thread` 的计数加一或减一，答新的
    pub fn show(&self, thread: u64, show: bool) -> i32 {
        let mut state = self.lock();
        let shown = state.threads.entry(thread).or_default();
        shown.count = shown.count.saturating_add(if show { 1 } else { -1 });
        shown.count
    }

    /// 装过的系统光标（IDC_* 号）的句柄
    pub fn system_cursor(&self, id: u32) -> Option<u64> {
        self.lock().system.get(&id).copied()
    }

    /// 句柄 `handle` 是哪个系统光标（IDC_* 号）
    pub fn system_id(&self, handle: u64) -> Option<u32> {
        self.lock().system.iter().find(|(_, &h)| h == handle).map(|(&id, _)| id)
    }

    /// 记下系统光标 `id` 的句柄
    pub fn remember_system(&self, id: u32, handle: u64) {
        self.lock().system.insert(id, handle);
    }

    /// 线程走了：它的光标和计数不留（真 Windows 的 `Window/cursor_show_thread`：走的时候没还的计数不影响别的线程）
    pub fn forget_thread(&self, thread: u64) {
        self.lock().threads.remove(&thread);
    }

    /// 关在哪（屏幕坐标），没关是 `None`
    pub fn clip(&self) -> Option<Rect> {
        self.lock().clip.map(|(r, _)| r)
    }

    /// 文档「ClipCursor」：进程 `process` 把光标关在 `rect` 里（`None` 是放开），屏幕是 `screen`（[`clip_for`]）。
    /// 关住了答 Some(那一块)
    pub fn set_clip(&self, rect: Option<Rect>, screen: Rect, process: u64) -> Option<Rect> {
        let clip = clip_for(rect, screen);
        self.lock().clip = clip.map(|r| (r, process));
        clip
    }

    /// 前台换到别的进程、关的进程走了：放开（真 Windows 2022、2025 的 `Window/cursor_clip_child_take`、`cursor_clip_child_exit`；
    /// 同一个进程里换前台不放开，2022 的 `cursor_clip_foreground`）。放开了答 true
    pub fn release_unless(&self, process: u64) -> bool {
        let mut state = self.lock();
        if state.clip.is_some_and(|(_, owner)| owner != process) {
            state.clip = None;
            return true;
        }
        false
    }

    /// 光标要到 `p`，夹到关住的那块里
    pub fn clamp(&self, p: (i32, i32)) -> (i32, i32) {
        self.clip().map_or(p, |r| clamp(p, &r))
    }
}

/// ClipCursor 给的矩形真关在哪（真 Windows 2022 的 `Window/cursor_clip_edges`）：没给的放开；左大于右、上大于下的放开；
/// 先裁到屏幕里（出了屏幕的那几边换成屏幕的边），裁完左大于右、上大于下（整块在屏幕外）的放开；一样大的（空的）照关
pub fn clip_for(rect: Option<Rect>, screen: Rect) -> Option<Rect> {
    let r = rect?;
    if r.left > r.right || r.top > r.bottom {
        return None;
    }
    let r = Rect {
        left: r.left.max(screen.left),
        top: r.top.max(screen.top),
        right: r.right.min(screen.right),
        bottom: r.bottom.min(screen.bottom),
    };
    (r.left <= r.right && r.top <= r.bottom).then_some(r)
}

/// `p` 夹到 `r` 里：右边、下边不含（真 Windows 2022 的 `Window/cursor_clip`：关在 (10,20)-(110,220) 时 500,500 到 109,219），
/// 空的那块夹到左上角
pub fn clamp(p: (i32, i32), r: &Rect) -> (i32, i32) {
    let x = p.0.min(r.right.saturating_sub(1)).max(r.left);
    let y = p.1.min(r.bottom.saturating_sub(1)).max(r.top);
    (x, y)
}

/// 文档「DrawIconEx」的标志
pub const DI_MASK: u32 = 0x1;
pub const DI_IMAGE: u32 = 0x2;
pub const DI_NORMAL: u32 = 0x3;
pub const DI_DEFAULTSIZE: u32 = 0x8;

/// DrawIconEx 要画的一帧的像素（底座的像素，一行行从上往下）：掩码（黑 0、白 0x00FFFFFF；没有彩色的有两倍高，下面一半是 XOR）、
/// 彩色、预乘了 alpha 的（最高字节是 alpha）
pub struct Pixels<'a> {
    pub width: i32,
    pub height: i32,
    pub mask: &'a [u32],
    pub color: Option<&'a [u32]>,
    pub alpha: Option<&'a [u32]>,
}

/// 文档「DrawIconEx」怎么合一点，照真 Windows 2022、2025 的 `Window/draw_*`：
/// - DI_NORMAL 又有预乘 alpha 的：按 alpha 合（目标 × (255 − alpha) / 255 四舍五入加上来源，最高字节一样算；`draw_alpha`）；
/// - 不然 DI_MASK：掩码，有 DI_IMAGE 时 SRCAND、没有时 SRCCOPY；DI_IMAGE：彩色（没有彩色的用掩码下面一半），
///   有 DI_MASK 时 SRCINVERT、没有时 SRCCOPY（最高字节原样拷，`draw_alpha_image`）。
///
/// `dst` 是目标 `r` 那一块（一行行），图标整个摆在 `place`（同一个坐标里，宽高是拉成多大），只画两块重叠的地方；拉大缩小取最近的一点
/// （和 StretchBlt 一样挑，[`crate::stretch::Axis::pick`]：`draw_stretch`、`draw_icon_default`，4 点画成 6 点、3 点、2 点的
/// `Window/sc_draw_wide`、`sc_draw_half` 的 icon、icon8）
pub fn draw_icon(icon: &Pixels, flags: u32, place: &Rect, r: &Rect, dst: &mut [u32]) {
    let (w, h) = (place.right - place.left, place.bottom - place.top);
    if w <= 0 || h <= 0 || icon.width <= 0 || icon.height <= 0 {
        return;
    }
    let row_width = (r.right - r.left).max(0) as usize;
    let inside = crate::paint::intersect(r, place);
    let axis = |from: i32, to: i32| crate::stretch::Axis { from, to, flip: false, middle: false };
    let (across, down) = (axis(icon.width, w), axis(icon.height, h));
    for y in inside.top..inside.bottom {
        let v = down.pick(y - place.top);
        for x in inside.left..inside.right {
            let u = across.pick(x - place.left);
            let Some(d) = dst.get_mut((y - r.top) as usize * row_width + (x - r.left) as usize) else { continue };
            *d = icon.over(flags, (u, v), *d);
        }
    }
}

/// 坐标转过、斜过的 DC 上画图标：`corners` 是图标左上、右上、左下角在哪（28.4 定点），[`crate::blend::skewed`] 找每个点是图标的哪一点
/// （`Window/sc_draw_turned` 的 icon、icon8 一点不差），外面的不动。`r`、`dst` 同 [`draw_icon`]
pub fn draw_icon_skewed(icon: &Pixels, flags: u32, corners: &[(i32, i32); 3], r: &Rect, dst: &mut [u32]) {
    let row_width = (r.right - r.left).max(1) as usize;
    for (y, row) in (r.top..r.bottom).zip(dst.chunks_exact_mut(row_width)) {
        for (x, d) in (r.left..r.right).zip(row) {
            let at = (x.saturating_mul(16), y.saturating_mul(16));
            if let Some(found) = crate::blend::skewed(corners, (icon.width, icon.height), at.0, at.1) {
                *d = icon.over(flags, found, *d);
            }
        }
    }
}

impl Pixels<'_> {
    /// 图标的 (`u`, `v`) 那一点画在 `d` 上（怎么合见 [`draw_icon`]）
    fn over(&self, flags: u32, (u, v): (i32, i32), d: u32) -> u32 {
        use crate::paint::ternary;
        let at = |pixels: &[u32], x: i32, y: i32| {
            pixels.get(y as usize * self.width as usize + x as usize).copied().unwrap_or(0)
        };
        if let Some(alpha) = self.alpha.filter(|_| flags & DI_NORMAL == DI_NORMAL) {
            let s = at(alpha, u, v);
            let keep = 255 - (s >> 24);
            let channel = |shift: u32| {
                let mixed = (s >> shift & 0xff) + ((d >> shift & 0xff) * keep + 127) / 255;
                mixed.min(255) << shift
            };
            return channel(24) | channel(16) | channel(8) | channel(0);
        }
        let mut d = d;
        if flags & DI_MASK != 0 {
            let mask = at(self.mask, u, v);
            d = if flags & DI_IMAGE != 0 { ternary(0x88, 0, mask, d) } else { mask };
        }
        if flags & DI_IMAGE != 0 {
            let image = match self.color {
                Some(color) => at(color, u, v),
                None => at(self.mask, u, v + self.height),
            };
            d = if flags & DI_MASK != 0 { ternary(0x66, 0, image, d) } else { image };
        }
        d
    }
}

/// 光标换成 Mac 能显示的图（ADR 0287）：预乘了 alpha 的 0xAARRGGBB，一行行。带 alpha 的照用；不然看掩码：
/// 掩码 0 是彩色（没有彩色的看下面一半：0 黑、1 白），掩码 1 是透明，掩码 1 又有颜色的（Windows 是把底下反色）
/// Mac 做不了，画成黑的
pub fn to_rgba(icon: &Pixels) -> Vec<u32> {
    let count = (icon.width.max(0) * icon.height.max(0)) as usize;
    if let Some(alpha) = icon.alpha {
        return alpha.iter().copied().chain(std::iter::repeat(0)).take(count).collect();
    }
    (0..count)
        .map(|i| {
            let and = icon.mask.get(i).is_some_and(|&m| m & 0x00ff_ffff != 0);
            let image = match icon.color {
                Some(color) => color.get(i).copied().unwrap_or(0),
                None => icon.mask.get(i + count).copied().unwrap_or(0),
            } & 0x00ff_ffff;
            match (and, image) {
                (false, image) => 0xff00_0000 | image,
                (true, 0) => 0,
                (true, _) => 0xff00_0000,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(n: u64) -> Frame {
        Frame { width: 32, height: 32, color: n, alpha: 0, mask: n + 1, hotspot: (1, 2) }
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    fn rect(left: i32, top: i32, right: i32, bottom: i32) -> Rect {
        Rect { left, top, right, bottom }
    }

    /// 真 Windows 2025 的 `Window/sc_draw_turned` 的 icon、icon8：转过的 DC 上画，斜着的边上每个点都一样。
    /// 4×4 的图标：四角的掩码是 1（和底下的异或），颜色是黑的，对角线那几个红、一个蓝；画在 (2, 2)，4×4 和 8×6
    #[test]
    fn turned_icons_follow_windows() {
        const RED: u32 = 0xff_0000;
        const BLUE: u32 = 0xff;
        const PAPER: u32 = 0xff_ffff;
        let color: Vec<u32> = (0..16).map(|k| if k % 5 == 0 { RED } else { u32::from(k == 7) * BLUE }).collect();
        let mask: Vec<u32> = (0..16).map(|k| if [0, 3, 12, 15].contains(&k) { PAPER } else { 0 }).collect();
        let icon = Pixels { width: 4, height: 4, mask: &mask, color: Some(&color), alpha: None };
        let turn = crate::xform::Xform { m11: 0.8, m12: 0.6, m21: -0.6, m22: 0.8, dx: 9.0, dy: 0.0 };
        let draw = |wide: i32, high: i32| -> Vec<String> {
            let r = rect(0, 0, 22, 14);
            let mut pixels = vec![PAPER; 22 * 14];
            let corners = [(2, 2), (2 + wide, 2), (2, 2 + high)].map(|(x, y)| {
                let (x, y) = turn.apply((f64::from(x), f64::from(y)));
                (crate::xform::fixed(x) as i32, crate::xform::fixed(y) as i32)
            });
            draw_icon_skewed(&icon, DI_NORMAL, &corners, &r, &mut pixels);
            let one = |p: &u32| match *p {
                PAPER => '.',
                RED => 'r',
                BLUE => 'b',
                0 => '#',
                _ => '?',
            };
            pixels.chunks(22).skip(4).take(9).map(|row| row[8..17].iter().map(one).collect()).collect()
        };
        assert_eq!(draw(4, 4)[..5], [".##......", "#rr#.....", ".#rbb....", ".###.....", "..?......"]);
        let twice = draw(8, 6);
        let want = [
            ".??......",
            "##?##....",
            "##rr##...",
            "##rr##...",
            ".##r##...",
            "###rrbb..",
            ".#####b..",
            "...??#...",
            "....?....",
        ];
        assert_eq!(twice, want);
        // 压扁成一条线的什么也不画
        let mut pixels = [PAPER; 4];
        draw_icon_skewed(&icon, DI_NORMAL, &[(0, 0), (64, 0), (64, 0)], &rect(0, 0, 2, 2), &mut pixels);
        assert_eq!(pixels, [PAPER; 4]);
    }

    /// 真 Windows 2022 的 `Window/cursor_clip`、`cursor_clip_edges`（屏幕当 1024×768）
    #[test]
    fn clipping_follows_windows() {
        let screen = rect(0, 0, 1024, 768);
        let clip = clip_for(Some(rect(10, 20, 110, 220)), screen).unwrap();
        assert_eq!(clip, rect(10, 20, 110, 220));
        let at = |p| clamp(p, &clip);
        assert_eq!(
            [at((0, 0)), at((500, 500)), at((50, 60)), at((110, 220)), at((109, 219))],
            [(10, 20), (109, 219), (50, 60), (109, 219), (109, 219)]
        );
        assert_eq!(clip_for(Some(rect(-100, -100, 50, 60)), screen), Some(rect(0, 0, 50, 60)), "offscreen");
        let empty = clip_for(Some(rect(100, 100, 100, 100)), screen).unwrap();
        assert_eq!(clamp((0, 0), &empty), (100, 100), "empty 照关，夹到左上角");
        assert_eq!(clip_for(Some(rect(200, 200, 100, 100)), screen), None, "reversed 放开");
        assert_eq!(clip_for(Some(rect(5000, 5000, 6000, 6000)), screen), None, "outside 放开");
        assert_eq!(clip_for(None, screen), None);
        let corner = rect(i32::MIN, i32::MIN, i32::MIN, i32::MIN);
        assert_eq!(clamp((0, 0), &corner), (i32::MIN, i32::MIN));
    }

    /// 真 Windows 的 `Window/cursor_show`、`cursor_show_thread`、`cursor_clip_child_take`
    #[test]
    fn counts_are_per_thread_and_clips_follow_the_process() {
        let p = Pointer::new();
        let counts: Vec<i32> = [false, false, true, true, true, false, false, true].map(|show| p.show(1, show)).into();
        assert_eq!(counts, [-1, -2, -1, 0, 1, 0, -1, 0]);
        assert_eq!(p.show(2, false), -1, "另一条线程从 0 起");
        p.forget_thread(2);
        assert_eq!(p.show(1, true), 1, "另一条线程没还的不算");
        assert_eq!(p.set_cursor(1, 7), None);
        assert_eq!(p.set_cursor(1, 0), Some(7));
        assert_eq!(p.of(1).cursor, Some(0));
        let screen = rect(0, 0, 1024, 768);
        p.set_clip(Some(rect(30, 40, 130, 140)), screen, 100);
        assert_eq!(p.clamp((0, 0)), (30, 40));
        assert!(!p.release_unless(100), "同一个进程换前台不放开");
        assert!(p.release_unless(200), "前台换到别的进程放开");
        assert_eq!(p.clip(), None);
    }

    const BACK: u32 = 0x0033_6699;
    const W: u32 = 0x00ff_ffff;

    fn drawn(icon: &Pixels, flags: u32, fill: u32) -> Vec<u32> {
        let mut dst = vec![fill; 24];
        draw_icon(icon, flags, &rect(1, 1, 5, 3), &rect(0, 0, 6, 4), &mut dst);
        dst[6..18].to_vec()
    }

    /// 真 Windows 2022、2025 一字不差的 `Window/draw_*`（只看图标盖住的两行）
    #[test]
    fn icons_draw_like_windows() {
        let mask = [0, 0, W, W, 0, W, 0, W];
        let color = [0xff_0000, 0, 0, 0x00_ff00, 0x00_00ff, W, 0x12_3456, 0x80_8080];
        let icon = Pixels { width: 4, height: 2, mask: &mask, color: Some(&color), alpha: None };
        let row = |a: [u32; 4], b: [u32; 4]| {
            [BACK, a[0], a[1], a[2], a[3], BACK, BACK, b[0], b[1], b[2], b[3], BACK].to_vec()
        };
        assert_eq!(
            drawn(&icon, DI_NORMAL, BACK),
            row([0xff_0000, 0, BACK, 0x33_9999], [0xff, 0xcc_9966, 0x12_3456, 0xb3_e619]),
            "draw_normal"
        );
        assert_eq!(drawn(&icon, DI_MASK, BACK), row([0, 0, W, W], [0, W, 0, W]), "draw_mask");
        assert_eq!(
            drawn(&icon, DI_IMAGE, BACK),
            row([0xff_0000, 0, 0, 0xff00], [0xff, W, 0x12_3456, 0x80_8080]),
            "draw_image"
        );
        // 给了画刷：先涂画刷（白）再画
        let mut white = [W; 24];
        draw_icon(&icon, DI_NORMAL, &rect(1, 1, 5, 3), &rect(1, 1, 5, 3), &mut white[..8]);
        assert_eq!(white[..8], [0xff_0000, 0, W, 0xff_00ff, 0xff, 0, 0x12_3456, 0x7f_7f7f], "draw_brush");
        // 拉成 8×4
        let mut big = vec![BACK; 32];
        draw_icon(&icon, DI_NORMAL, &rect(0, 0, 8, 4), &rect(0, 0, 8, 4), &mut big);
        assert_eq!(big[..8], [0xff_0000, 0xff_0000, 0, 0, BACK, BACK, 0x33_9999, 0x33_9999], "draw_stretch");
        assert_eq!(big[16..24], [0xff, 0xff, 0xcc_9966, 0xcc_9966, 0x12_3456, 0x12_3456, 0xb3_e619, 0xb3_e619]);
        // 摆在 (-1,-1)，只画得到的那块
        let mut clipped = vec![BACK; 8];
        draw_icon(&icon, DI_NORMAL, &rect(-1, -1, 3, 1), &rect(0, 0, 4, 2), &mut clipped);
        assert_eq!(clipped, [0xcc_9966, 0x12_3456, 0xb3_e619, BACK, BACK, BACK, BACK, BACK], "draw_clipped");
        // 带 alpha 的：user32 交来的是预乘了的
        let alpha = [0x8080_0000, 0xff00_ff00, 0, 0x4000_0040, 0xffff_ffff, 0x0100_0000, 0x8040_4040, 0];
        let raw = [0x80ff_0000, 0xff00_ff00, 0, 0x4000_00ff, 0xffff_ffff, 0x0100_0000, 0x8080_8080, 0x00ff_ffff];
        let zero = [0; 8];
        let icon = Pixels { width: 4, height: 2, mask: &zero, color: Some(&raw), alpha: Some(&alpha) };
        assert_eq!(
            drawn(&icon, DI_NORMAL, BACK),
            row([0x8099_334c, 0xff00_ff00, BACK, 0x4026_4cb3], [0xffff_ffff, 0x0133_6698, 0x8059_738c, BACK]),
            "draw_alpha"
        );
        assert_eq!(
            drawn(&icon, DI_IMAGE, BACK),
            row(raw[..4].try_into().unwrap(), raw[4..].try_into().unwrap()),
            "draw_alpha_image"
        );
        assert_eq!(drawn(&icon, DI_MASK, BACK), row([0; 4], [0; 4]), "draw_alpha_mask");
        // 只有掩码的：上面一半 AND、下面一半 XOR
        let mono = [0, 0, W, W, 0, W, 0, W, W, 0, W, 0, W, W, W, W];
        let icon = Pixels { width: 4, height: 2, mask: &mono, color: None, alpha: None };
        assert_eq!(
            drawn(&icon, DI_NORMAL, BACK),
            row([W, 0, 0xcc_9966, BACK], [W, 0xcc_9966, W, 0xcc_9966]),
            "draw_mono"
        );
    }

    #[test]
    fn mac_pictures_keep_shape() {
        let mask = [0, 0, W, W, 0, W, 0, W];
        let color = [0xff_0000, 0, 0, 0x00_ff00, 0x00_00ff, W, 0x12_3456, 0x80_8080];
        let icon = Pixels { width: 4, height: 2, mask: &mask, color: Some(&color), alpha: None };
        assert_eq!(
            to_rgba(&icon),
            [0xffff_0000, 0xff00_0000, 0, 0xff00_0000, 0xff00_00ff, 0xff00_0000, 0xff12_3456, 0xff00_0000]
        );
        let mono = [0, 0, W, W, 0, W, 0, W, W, 0, W, 0, W, W, W, W];
        let icon = Pixels { width: 4, height: 2, mask: &mono, color: None, alpha: None };
        assert_eq!(
            to_rgba(&icon),
            [0xffff_ffff, 0xff00_0000, 0xff00_0000, 0, 0xffff_ffff, 0xff00_0000, 0xffff_ffff, 0xff00_0000]
        );
        let alpha = [0x8080_0000; 8];
        let icon = Pixels { width: 4, height: 2, mask: &mono, color: None, alpha: Some(&alpha) };
        assert_eq!(to_rgba(&icon), alpha, "带 alpha 的照用");
    }

    /// 真 Windows 的 `Window/draw_icon_default`：DrawIcon 拉成 32×32，看对角线
    #[test]
    fn default_size_stretches_by_nearest() {
        let mask = [0, 0, W, W, 0, W, 0, W];
        let color = [0xff_0000, 0, 0, 0x00_ff00, 0x00_00ff, W, 0x12_3456, 0x80_8080];
        let icon = Pixels { width: 4, height: 2, mask: &mask, color: Some(&color), alpha: None };
        let mut dst = vec![BACK; 40 * 40];
        draw_icon(&icon, DI_NORMAL, &rect(2, 2, 34, 34), &rect(0, 0, 40, 40), &mut dst);
        let diagonal: Vec<u32> = (0..13).map(|i| dst[(2 + i * 3) * 40 + 2 + i * 3]).collect();
        assert_eq!(
            diagonal,
            [
                0xff_0000, 0xff_0000, 0xff_0000, 0, 0, 0, 0x12_3456, 0x12_3456, 0xb3_e619, 0xb3_e619, 0xb3_e619, BACK,
                BACK
            ]
        );
        assert_eq!((dst[3 * 40 + 34], dst[34 * 40 + 3]), (BACK, BACK));
    }

    #[test]
    fn handles_are_odd_and_data_is_set_once() {
        let icons = Icons::new();
        let a = icons.create(false).unwrap();
        let b = icons.create(true).unwrap();
        assert_eq!(a & 0xffff, 0x21);
        assert_eq!(b & 0xffff, 0x23);
        assert_eq!(icons.frame(a.into(), 0), None);
        let data = Data { frames: vec![frame(10)], ..Data::default() };
        assert_eq!(icons.set_data(a.into(), Vec::new(), Resource::None, data.clone()), Some(vec![]));
        assert_eq!(icons.set_data(a.into(), Vec::new(), Resource::None, data), None);
        assert_eq!(icons.frame(a.into(), 0), Some(frame(10)));
        assert_eq!(icons.frame(a.into(), 7), Some(frame(10)));
        assert_eq!(icons.frame_info(a.into(), 0), Some((a, 0, 1)));
        assert_eq!(icons.destroy(a.into()), Destroyed::Freed(vec![10, 11]));
        assert_eq!(icons.destroy(a.into()), Destroyed::Missing);
        // 同一格再用，句柄的高 16 位变了，旧句柄找不到
        let c = icons.create(false).unwrap();
        assert_eq!(c & 0xffff, 0x21);
        assert_ne!(c, a);
        assert!(!icons.exists(a.into()));
    }

    #[test]
    fn shared_ones_are_found_and_kept() {
        let icons = Icons::new();
        let module = wide("C:\\windows\\system32\\user32.dll");
        let a = icons.create(false).unwrap();
        let data = Data { flags: LR_SHARED, frames: vec![frame(10)], rsrc: 0x5000, ..Data::default() };
        assert_eq!(icons.set_data(a.into(), module.clone(), Resource::Id(32512), data), Some(vec![]));
        assert_eq!(icons.find_shared(&module, 0x5000), Some(a));
        assert_eq!(icons.find_shared(&wide("c:\\WINDOWS\\system32\\USER32.DLL"), 0x5000), Some(a));
        assert_eq!(icons.find_shared(&module, 0x5010), None);
        assert_eq!(icons.destroy(a.into()), Destroyed::Shared);
        assert!(icons.exists(a.into()));
        // 不带 LR_SHARED 的同一个资源找不到
        let b = icons.create(false).unwrap();
        let data = Data { frames: vec![frame(20)], rsrc: 0x5010, ..Data::default() };
        assert_eq!(icons.set_data(b.into(), module.clone(), Resource::Id(32513), data), Some(vec![]));
        assert_eq!(icons.find_shared(&module, 0x5010), None);
    }

    /// ADR 0287：即使共享光标不销毁，没用的帧也不必常驻。保留步序所需的掩码。
    #[test]
    fn skipped_frames_give_back_only_unused_bitmaps() {
        let icons = Icons::new();
        let a = icons.create(false).unwrap();
        let data = Data {
            flags: LR_SHARED,
            frames: vec![frame(10), Frame { mask: 0x1_000b, ..frame(20) }, frame(30)],
            steps: vec![(1, 6), (1, 12)],
            ..Data::default()
        };
        assert_eq!(icons.set_data(a.into(), Vec::new(), Resource::None, data), Some(vec![10, 30, 31]));
        assert_eq!(icons.destroy(a.into()), Destroyed::Shared);
        assert_eq!(icons.frame(a.into(), 1).map(|f| f.mask), Some(0x1_000b));

        let b = icons.create(false).unwrap();
        let data = Data { frames: vec![frame(40), frame(50)], ..Data::default() };
        assert_eq!(icons.set_data(b.into(), Vec::new(), Resource::None, data), Some(vec![50, 51]));
        assert_eq!(icons.destroy(b.into()), Destroyed::Freed(vec![40, 41]));
    }

    /// ADR 0287：只够分第一帧时撤销它，既不接管任何位图，也不占住句柄。
    #[test]
    fn failed_animation_returns_the_frame_slot() {
        let icons = Icons::new();
        let a = icons.create(false).unwrap();
        icons.slots().resize_with(MOST - 1, || Slot { uses: 1, icon: Some(Icon::default()), other: None });
        let data =
            Data { frames: vec![frame(10), frame(20), frame(30)], steps: vec![(0, 6), (2, 12)], ..Data::default() };
        assert_eq!(icons.set_data(a.into(), Vec::new(), Resource::None, data), None);
        assert_eq!(icons.frame(a.into(), 0), None);
        assert_eq!(icons.objects.count(false), 1, "回滚不留下第一帧的计数");
        assert!(icons.create(false).is_some());
        assert_eq!(icons.destroy(a.into()), Destroyed::Freed(vec![]));
    }

    #[test]
    fn animated_steps_share_frames() {
        let icons = Icons::new();
        let a = icons.create(false).unwrap();
        let data = Data {
            delay: 6,
            frames: vec![frame(10), frame(20)],
            steps: vec![(0, 5), (1, 7), (0, 11), (9, 3)],
            ..Data::default()
        };
        assert_eq!(icons.set_data(a.into(), Vec::new(), Resource::None, data), Some(vec![]));
        assert_eq!(icons.frame(a.into(), 0), Some(frame(10)));
        assert_eq!(icons.frame(a.into(), 1), Some(frame(20)));
        assert_eq!(icons.frame(a.into(), 3), Some(frame(20)));
        assert_eq!(icons.frame(a.into(), 4), None);
        let (step0, delay0, count) = icons.frame_info(a.into(), 0).unwrap();
        let (step2, delay2, _) = icons.frame_info(a.into(), 2).unwrap();
        assert_eq!((delay0, count), (5, 4));
        assert_eq!(step0, step2);
        assert_eq!(delay2, 11, "同一帧第二次出现，用这一步的时长");
        assert_eq!(icons.destroy(a.into()), Destroyed::Freed(vec![10, 11, 20, 21]));
        assert!(!icons.exists(step0.into()));
        assert_eq!(icons.objects.count(false), 0);
        assert_eq!(icons.objects.count(true), 3, "一份动画和两个不同的帧句柄");
    }
}
