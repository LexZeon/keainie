// SPDX-License-Identifier: LGPL-2.1-or-later
//! 台子的一次 shot。xdraw.c 的跨进程 DC 已经写回窗口主人那里；childview.c 的交换链
//! 却可以在根本没开窗口的另一个进程里。按 HWND 收，按窗口树画，进程答的先后不是 Z 序。
//!
//! 只从台子的 start 进来。各自有一条收图线程，显卡等住也不挡读 in 的线程。用台子自己的
//! 目录交接（flock(2)、rename(2)），不占发窗口消息的通道。登记只留层名，像素只活一轮。

use super::*;
use crate::calls::paint::layered::{lay_over, rows, DESKTOP, FRAME};
use crate::cocoa::offscreen;
use base_nt::desk::Card;
use base_nt::layered::{scaled, LWA_COLORKEY};
use base_nt::paint::{intersect, is_empty, offset};
use base_nt::region::{Region, RGN_AND, RGN_DIFF};
use base_nt::window::{WS_CLIPCHILDREN, WS_EX_TRANSPARENT};
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

// 给唤醒和收尾留 15 毫秒。整轮只设这一次期限，不能每个进程再等 0.3 秒。
const LIMIT: Duration = Duration::from_millis(285);
const GDI: u32 = 0;
const SWAP: u32 = 1;
const BELOW: u32 = 2;
const ABOVE: u32 = 3;
const WEB: u32 = 4;
type Key = (u32, u32);

fn layers() -> Vec<Key> {
    offscreen::stage_layers()
        .into_iter()
        // 从没交过画面的那一层在屏幕上是透的，看得见窗口自己画的（Rainmeter 只借画布的 GetDC 画分层窗口，从不 Present）。不算缺
        .filter(|&(hwnd, _, drawn)| drawn || crate::opengl::front(hwnd).is_some())
        .map(|(hwnd, side, _)| {
            (
                hwnd,
                match side {
                    None => SWAP,
                    Some(false) => BELOW,
                    Some(true) => ABOVE,
                },
            )
        })
        .collect()
}

fn names(keys: &[Key]) -> String {
    keys.iter().map(|(w, k)| format!("{w} {k}\n")).collect()
}

fn read_names(text: &str) -> impl Iterator<Item = Key> + '_ {
    text.lines().filter_map(|line| {
        let (w, k) = line.split_once(' ')?;
        Some((w.parse().ok()?, k.parse().ok()?))
    })
}

/// 锁随进程退出而消失。换清单时先锁好新的才换名字，别的进程不会看见半份。
fn register(folder: &Path, pid: u32, keys: &[Key]) -> io::Result<File> {
    let temp = folder.join(format!(".painter-{pid}.part"));
    let mut file = File::create(&temp)?;
    file.try_lock()?;
    file.write_all(names(keys).as_bytes())?;
    fs::rename(temp, folder.join(format!(".painter-{pid}")))?;
    Ok(file)
}

fn painters(folder: &Path) -> io::Result<HashMap<u32, Vec<Key>>> {
    let mut answer = HashMap::new();
    for entry in fs::read_dir(folder)?.flatten() {
        let name = entry.file_name();
        let Some(pid) = name.to_str().and_then(|s| s.strip_prefix(".painter-")?.parse::<u32>().ok()) else { continue };
        let Ok(file) = File::open(entry.path()) else { continue };
        if matches!(file.try_lock(), Err(fs::TryLockError::WouldBlock)) {
            let mut text = String::new();
            file.take(1 << 20).read_to_string(&mut text)?;
            answer.insert(pid, read_names(&text).collect());
        }
    }
    Ok(answer)
}

pub(super) fn start<H, P>(calls: &Arc<Calls<H, P>>, folder: PathBuf)
where
    H: Host<File = crate::files::MacFile>,
    P: ThisProcess,
    Calls<H, P>: Send + Sync + 'static,
{
    offscreen::prepare_stage();
    let weak = Arc::downgrade(calls);
    let pid = std::process::id();
    let mut held = register(&folder, pid, &[]).ok();
    let _ = std::thread::Builder::new().name("keainie-shot".into()).spawn(move || {
        let mut known = Vec::new();
        let mut last = None;
        while weak.strong_count() != 0 {
            std::thread::sleep(Duration::from_millis(40));
            let keys = layers();
            if keys != known || held.is_none() {
                let Ok(file) = register(&folder, pid, &keys) else { continue };
                held = Some(file);
                known.clone_from(&keys);
            }
            let Some(id) = fs::read_to_string(folder.join(".shot"))
                .ok()
                .and_then(|s| s.parse::<u128>().ok())
                .filter(|id| Some(*id) != last)
            else {
                continue;
            };
            last = Some(id);
            let dir = folder.join(format!(".shot-{id}"));
            let Ok(wanted) = fs::read_to_string(dir.join("windows")) else { continue };
            let Some(calls) = weak.upgrade() else { break };
            let _ = calls.answer_shot(&dir, pid, &wanted, &keys);
        }
    });
}

struct Picture {
    width: usize,
    height: usize,
    pixels: Vec<u32>,
}

impl Picture {
    // 和共享桌面一样只在本机传。头和长度都要核对，截断的整张不用。
    fn save(&self, path: &Path) -> io::Result<()> {
        let mut file = File::create_new(path)?;
        file.write_all(&(self.width as u32).to_ne_bytes())?;
        file.write_all(&(self.height as u32).to_ne_bytes())?;
        // 安全：只借这份 u32 的已初始化字节，写完才还。
        file.write_all(unsafe { std::slice::from_raw_parts(self.pixels.as_ptr().cast(), self.pixels.len() * 4) })
    }

    fn load(path: &Path) -> Option<Self> {
        let mut file = File::open(path).ok()?;
        let mut word = [0; 4];
        file.read_exact(&mut word).ok()?;
        let width = u32::from_ne_bytes(word) as usize;
        file.read_exact(&mut word).ok()?;
        let height = u32::from_ne_bytes(word) as usize;
        let count = width.checked_mul(height)?;
        if !(1..=1 << 25).contains(&count) || file.metadata().ok()?.len() != (8 + count * 4) as u64 {
            return None;
        }
        let mut pixels = vec![0u32; count];
        // 安全：u32 没有非法位型；这段内存只有这里在写。
        file.read_exact(unsafe { std::slice::from_raw_parts_mut(pixels.as_mut_ptr().cast(), count * 4) }).ok()?;
        Some(Self { width, height, pixels })
    }
}

fn path(dir: &Path, pid: u32, (w, k): Key) -> PathBuf {
    dir.join(format!("{pid}-{w}-{k}"))
}

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    fn answer_shot(&self, dir: &Path, pid: u32, wanted: &str, keys: &[Key]) -> io::Result<()> {
        let windows: HashMap<_, _> = read_names(wanted).collect();
        let mut reply = String::new();
        let mut web = HashMap::new();
        let until = Instant::now() + Duration::from_millis(210);
        for (&hwnd, &owner) in &windows {
            if owner != pid {
                continue;
            }
            let Some((parent, mut canvas, look, shape, clear)) = self.windows.with(hwnd.into(), |w| {
                (w.parent, w.canvas(), w.look(), w.shape.clone(), w.parent != 0 && w.unpainted())
            }) else {
                continue;
            };
            // ADR 0351：先放掉窗口锁再往主线程交 takeSnapshot，各窗口同时开始。
            if let Some(client) = self.windows.with(hwnd.into(), |w| w.client) {
                let (w, h) = (client.width().max(0) as usize, client.height().max(0) as usize);
                if let Some(rx) = crate::cocoa::webview::shot(hwnd, w, h) {
                    web.insert(hwnd, (w, h, rx));
                }
            }
            let alpha = if parent == 0 { look.whole_alpha() } else { look.layer.content_alpha() };
            let key = look
                .layer
                .attributes()
                .ok()
                .filter(|a| a.flags & LWA_COLORKEY != 0)
                .map_or(u32::MAX, |a| base_nt::dib::swap(a.key) & 0xffffff);
            // 1 是有自己的画面，2 是看得透的子窗口（barewin.cpp）：自己画的不算，底下的不让开
            let mut painted = if clear { 2 } else { 0 };
            if let Some((w, h, mut pixels)) = (!clear
                && (parent == 0 || !self.windows.has_block(parent.into()) || look.layer.is_updated()))
            .then(|| self.stage_canvas(hwnd))
            .flatten()
            {
                // Window/layered_*、Glass：预乘像素和玻璃在源分辨率处理，整窗透明度等子树叠好再乘。
                if look.changes_pixels() && w > 0 {
                    for (i, p) in pixels.iter_mut().enumerate() {
                        *p = look.cut(*p, (i as i32 % w, i as i32 / w), (w, h));
                    }
                } else if !look.layer.is_updated() {
                    for p in &mut pixels {
                        *p |= 0xff00_0000;
                    }
                }
                if w > 0 && h > 0 {
                    // 画布还没跟窗口一起改大时，只取原来有的像素，不拉伸旧画面。
                    canvas.right = canvas.left.saturating_add(w);
                    canvas.bottom = canvas.top.saturating_add(h);
                    Picture { width: w as usize, height: h as usize, pixels }.save(&path(dir, pid, (hwnd, GDI)))?;
                    painted = 1;
                }
            }
            reply.push_str(&format!(
                "{hwnd} {alpha} {key} {painted} {} {} {} {}",
                canvas.left, canvas.top, canvas.right, canvas.bottom
            ));
            if let Some(shape) = shape {
                reply.push_str(" shape");
                for r in shape.rects() {
                    reply.push_str(&format!(" {} {} {} {}", r.left, r.top, r.right, r.bottom));
                }
            }
            reply.push('\n');
        }
        // 先给出这次有哪些图层。读显卡卡住，带头的也能准确标出缺哪块。
        let mut keys: Vec<_> = keys.iter().copied().filter(|(hwnd, _)| windows.contains_key(hwnd)).collect();
        keys.extend(web.keys().map(|&hwnd| (hwnd, WEB)));
        publish(dir, &format!("{pid}.layers"), &names(&keys))?;
        publish(dir, &format!("{pid}.windows"), &reply)?;
        for &(hwnd, kind) in &keys {
            let side = (kind != SWAP).then_some(kind == ABOVE);
            // OpenGL 的交换在工作线程上，直接取 SwapBuffers 留的前缓冲。
            let gl = (kind == SWAP).then(|| crate::opengl::front(hwnd)).flatten();
            let frame = if let Some((w, h, rx)) = (kind == WEB).then(|| web.remove(&hwnd)).flatten() {
                rx.recv_timeout(until.saturating_duration_since(Instant::now()))
                    .ok()
                    .filter(|v| v.len() == w * h)
                    .map(|v| (w, h, v))
            } else {
                match gl {
                    Some(front) => {
                        let clear = crate::opengl::keeps_alpha(hwnd)
                            && self.windows.with(hwnd.into(), |w| w.look().sees_through()).unwrap_or(false);
                        if clear { front.read_clear() } else { front.read() }
                            .map(|pixels| (front.width as usize, front.height as usize, pixels))
                    }
                    // 正赶上程序交下一张、换贴图，读不到的过一会儿再读
                    None => (0..3).find_map(|nth| {
                        std::thread::sleep(Duration::from_millis(40 * nth));
                        offscreen::stage_picture(hwnd, side)
                    }),
                }
            };
            if let Some((width, height, pixels)) = frame {
                let temp = dir.join(format!("{pid}.frame"));
                Picture { width, height, pixels }.save(&temp)?;
                fs::rename(temp, path(dir, pid, (hwnd, kind)))?;
            }
        }
        publish(dir, &format!("{pid}.done"), "")
    }
}

fn publish(dir: &Path, name: &str, text: &str) -> io::Result<()> {
    let temp = dir.join(format!("{name}.part"));
    fs::write(&temp, text)?;
    fs::rename(temp, dir.join(name))
}

struct Round(PathBuf);
impl Drop for Round {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

impl Round {
    fn ask(folder: &Path, windows: &[(u32, u32)]) -> io::Result<Self> {
        let id = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos();
        let dir = folder.join(format!(".shot-{id}"));
        fs::create_dir(&dir)?;
        let this = Round(dir);
        fs::write(this.0.join("windows"), names(windows))?;
        publish(folder, ".shot", &id.to_string())?;
        Ok(this)
    }

    fn seal(&mut self) -> io::Result<()> {
        // rename(2)：收口以后才交回来的文件没法再进入这一轮。
        let closed = self.0.with_extension("closed");
        fs::rename(&self.0, &closed)?;
        self.0 = closed;
        Ok(())
    }

    fn wait(&self, pids: impl Iterator<Item = u32>, end: Instant) -> HashSet<u32> {
        let mut pending: HashSet<_> = pids.collect();
        while !pending.is_empty() && Instant::now() < end {
            pending.retain(|pid| !self.0.join(format!("{pid}.done")).is_file());
            if !pending.is_empty() {
                std::thread::sleep(end.saturating_duration_since(Instant::now()).min(Duration::from_millis(3)));
            }
        }
        pending
    }
}

struct Window {
    alpha: u8,
    key: u32,
    shape: Option<Region>,
    canvas: Rect,
    painted: bool,
    /// 看得透的子窗口：底下的不让开
    clear: bool,
}

fn rect(words: &mut std::str::SplitWhitespace<'_>) -> Option<Rect> {
    let mut next = || words.next()?.parse().ok();
    Some(Rect { left: next()?, top: next()?, right: next()?, bottom: next()? })
}

fn window(line: &str) -> Option<(u32, Window)> {
    let mut words = line.split_whitespace();
    let hwnd = words.next()?.parse().ok()?;
    let alpha = words.next()?.parse().ok()?;
    let key = words.next()?.parse().ok()?;
    let (painted, clear) = match words.next()? {
        "1" => (true, false),
        kind => (false, kind == "2"),
    };
    let canvas = rect(&mut words)?;
    let shape = if words.next() == Some("shape") {
        let mut pieces = Vec::new();
        while words.clone().next().is_some() {
            pieces.push(rect(&mut words)?);
        }
        Some(Region::from_rects(&pieces))
    } else {
        None
    };
    Some((hwnd, Window { alpha, key, shape, canvas, painted, clear }))
}

#[derive(Default)]
struct Scene {
    children: HashMap<u32, Vec<Card>>,
    windows: HashMap<u32, Window>,
    frames: HashMap<Key, Picture>,
    missing: HashMap<Key, u32>,
    notes: String,
}

impl Scene {
    fn collect(folder: &Path, cards: &[Card], owners: &[(u32, u32)]) -> io::Result<Self> {
        let end = Instant::now() + LIMIT;
        let mut scene = Self::default();
        let mut all = painters(folder)?;
        for &(_, pid) in owners {
            all.entry(pid).or_default();
        }
        for &card in cards {
            scene.children.entry(card.parent).or_default().push(card);
        }
        let mut round = Round::ask(folder, owners)?;
        let pending = round.wait(all.keys().copied(), end);
        round.seal()?;
        let dir = &round.0;
        for (pid, known) in all {
            let late = pending.contains(&pid);
            let keys = fs::read_to_string(dir.join(format!("{pid}.layers")))
                .ok()
                .map(|text| read_names(&text).collect())
                .unwrap_or(known);
            if late && keys.is_empty() && !owners.iter().any(|&(_, owner)| owner == pid) {
                scene.notes.push_str(&format!("missing {pid} unknown\n"));
            }
            for key in keys {
                // 两个进程同时认领同一扇窗口的同一种链，不能按回话先后猜哪张新。
                // 先交好的层即使同进程另一层卡住也保留，未改名的半份不收。
                if (SWAP..=WEB).contains(&key.1) && !scene.frames.contains_key(&key) {
                    if let Some(picture) = Picture::load(&path(dir, pid, key)) {
                        scene.frames.insert(key, picture);
                        continue;
                    }
                }
                scene.missing.insert(key, pid);
            }
            let data = fs::read_to_string(dir.join(format!("{pid}.windows"))).unwrap_or_default();
            for (hwnd, info) in data.lines().filter_map(window) {
                if !owners.contains(&(hwnd, pid)) {
                    continue;
                }
                if info.painted {
                    let key = (hwnd, GDI);
                    if let Some(picture) = Picture::load(&path(dir, pid, key)) {
                        scene.frames.insert(key, picture);
                    } else {
                        scene.missing.insert(key, pid);
                    }
                }
                scene.windows.insert(hwnd, info);
            }
        }
        for &(hwnd, pid) in owners {
            if !scene.windows.contains_key(&hwnd) {
                scene.missing.insert((hwnd, GDI), pid);
            }
        }
        Ok(scene)
    }
}

struct Image {
    area: Rect,
    pixels: Vec<u32>,
}

impl Image {
    fn new(area: Rect, fill: u32) -> Self {
        Self { area, pixels: vec![fill; area.width() as usize * area.height() as usize] }
    }

    fn each(&mut self, region: &Region, mut visit: impl FnMut(&mut [u32], i32, i32)) {
        for &r in region.rects() {
            rows(&mut self.pixels, self.area, r, &mut visit);
        }
    }

    fn paste(&mut self, src: &Picture, dest: Rect, mask: &Region) {
        if is_empty(&dest) {
            return;
        }
        let w = i64::from(dest.right) - i64::from(dest.left);
        let h = i64::from(dest.bottom) - i64::from(dest.top);
        for piece in mask.rects() {
            rows(&mut self.pixels, self.area, intersect(piece, &dest), |line, x, y| {
                let sy = ((i64::from(y) - i64::from(dest.top)) * src.height as i64 / h) as usize;
                for (to, at) in line.iter_mut().zip(x..) {
                    let sx = ((i64::from(at) - i64::from(dest.left)) * src.width as i64 / w) as usize;
                    let p = src.pixels[sy * src.width + sx];
                    if p >> 24 == 255 {
                        *to = p;
                    } else if p != 0 {
                        *to = lay_over(p, *to);
                    }
                }
            });
        }
    }

    fn merge(&mut self, group: &Self, alpha: u8, key: u32) {
        rows(&mut self.pixels, self.area, group.area, |line, x, y| {
            let at = ((y - group.area.top) * group.area.width() + x - group.area.left) as usize;
            for (to, &p) in line.iter_mut().zip(&group.pixels[at..]) {
                if p & 0xffffff == key || p == 0 {
                    continue;
                }
                if alpha == 255 && p >> 24 == 255 {
                    *to = p;
                } else {
                    *to = lay_over(scaled(p, alpha), *to);
                }
            }
        });
    }
}

/// 混合屏逐屏切开。ADR 0331、0339：先按整块客户区取样，再裁到本屏；不能拿露出的部分当整张图。
struct View<'a> {
    scene: &'a Scene,
    scale: i32,
    origin: (i32, i32),
    notes: &'a mut String,
}

fn cut(a: &Region, b: &Region, mode: u32) -> Region {
    a.combine(b, mode).unwrap_or_else(Region::empty)
}

impl View<'_> {
    fn extent(&self, w: Card) -> Region {
        let bounds = Region::rect(w.viewed(self.scale).window);
        let Some(shape) = self.scene.windows.get(&w.hwnd).and_then(|info| info.shape.as_ref()) else { return bounds };
        let shape = shape.offset(w.window.left, w.window.top).in_scale(w.scale.clamp(1, 2), self.scale);
        cut(&bounds, &shape, RGN_AND)
    }

    fn draw(&mut self, out: &mut Image, key: Key, dest: Rect, mask: &Region) {
        if let Some(pid) = self.scene.missing.get(&key) {
            // 不能露出底下旧的 GDI 内容。台子用紫黑格明确表示缺图，另报物理屏幕坐标。
            for piece in mask.rects() {
                let r = offset(piece, self.origin.0, self.origin.1);
                self.notes.push_str(&format!(
                    "missing {pid} {:x} {} {} {} {} {}\n",
                    key.0, key.1, r.left, r.top, r.right, r.bottom
                ));
            }
            out.each(mask, |line, x, y| {
                for (p, x) in line.iter_mut().zip(x..) {
                    *p = if (x ^ y) & 8 == 0 { 0xffff00ff } else { 0xff000000 };
                }
            });
        } else if let Some(src) = self.scene.frames.get(&key) {
            out.paste(src, dest, mask);
        }
    }

    // childview.c、Window/thr_uncover_clip、SetWindowRgn：兄弟从下往上，挨层裁到父客户区和形状。
    // CreateTargetForHwnd 的 topmost 只相对子窗口，因此上层在本树末尾画，不能盖住上面的兄弟。
    fn tree(&mut self, out: &mut Image, card: Card, clip: Region, depth: usize) {
        if clip.is_empty() || depth >= 64 {
            return;
        }
        let hwnd = card.hwnd;
        let Some(info) = self.scene.windows.get(&hwnd) else {
            self.draw(out, (hwnd, GDI), card.window, &clip);
            return;
        };
        if info.alpha == 0 {
            return;
        }
        let group = depth == 0 || info.alpha != 255 || info.key != u32::MAX;
        let mut temp = group.then(|| Image::new(clip.bounds(), 0));
        let dst = temp.as_mut().unwrap_or(out);
        let canvas = info.canvas.in_scale(card.scale.clamp(1, 2), self.scale);
        if depth == 0 {
            let frame = clip.without(&[canvas]);
            dst.each(&frame, |line, _, _| line.fill(0xff000000 | FRAME));
        }
        self.draw(dst, (hwnd, GDI), canvas, &clip);
        let client = card.viewed(self.scale).client;
        let seen = cut(&clip, &Region::rect(client), RGN_AND);
        let mut bare = seen.clone();
        let mut children = Vec::new();
        if let Some(kids) = self.scene.children.get(&hwnd) {
            for &kid in kids.iter().rev() {
                let extent = self.extent(kid);
                let part = cut(&bare, &extent, RGN_AND);
                if part.is_empty() {
                    continue;
                }
                children.push((kid, part));
                if kid.ex_style & WS_EX_TRANSPARENT == 0
                    && self
                        .scene
                        .windows
                        .get(&kid.hwnd)
                        .is_none_or(|w| w.alpha == 255 && w.key == u32::MAX && !w.painted && !w.clear)
                {
                    bare = cut(&bare, &extent, RGN_DIFF);
                }
            }
        }
        let below = if card.style & WS_CLIPCHILDREN != 0 { &bare } else { &seen };
        self.draw(dst, (hwnd, SWAP), client, below);
        self.draw(dst, (hwnd, BELOW), client, below);
        self.draw(dst, (hwnd, WEB), client, below);
        for (kid, part) in children.into_iter().rev() {
            self.tree(dst, kid, part, depth + 1);
        }
        self.draw(dst, (hwnd, ABOVE), client, &seen);
        if let Some(group) = temp {
            out.merge(&group, info.alpha, info.key);
        }
    }
}

impl Scene {
    fn render(&self, area: Rect, scale: i32, origin: (i32, i32), notes: &mut String) -> Image {
        let mut out = Image::new(area, 0xff000000 | DESKTOP);
        let mut view = View { scene: self, scale, origin, notes };
        if let Some(tops) = self.children.get(&0) {
            for &card in tops {
                let clip = cut(&view.extent(card), &Region::rect(area), RGN_AND);
                view.tree(&mut out, card, clip, 0);
            }
        }
        out
    }

    fn screen(&self, scale: i32, notes: &mut String) -> Image {
        if !crate::display::dynamic() {
            let area = crate::display::monitors_at(scale)
                .first()
                .map_or(Rect { left: 0, top: 0, right: 1920, bottom: 1080 }, |m| m.area);
            return self.render(area, scale, (0, 0), notes);
        }
        let map = crate::display::layout();
        let mut out = Image::new(map.screen(0).all, DESKTOP);
        for (n, m) in map.physical.iter().enumerate() {
            let s = map.scales[n];
            let inside = map.inside(m.area, n, s);
            let shift = (m.area.left - inside.left, m.area.top - inside.top);
            let part = self.render(inside, s, shift, notes);
            rows(&mut out.pixels, out.area, m.area, |line, x, y| {
                let at = ((y - m.area.top) * inside.width() + x - m.area.left) as usize;
                line.copy_from_slice(&part.pixels[at..at + line.len()]);
            });
        }
        out
    }
}

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    pub(super) fn stage_shot(&self, folder: &Path, name: &str) -> String {
        let path = name.replace("%p", &base_nt::process::this_id().to_string());
        let cards = self.windows.stage_cards(self.desktop_id());
        let owners: Vec<_> =
            cards.iter().map(|w| (w.hwnd, self.home_of(w.hwnd).unwrap_or_else(std::process::id))).collect();
        let scale = cards
            .iter()
            .filter(|c| c.parent == 0)
            .map(|c| c.scale.clamp(1, 2))
            .max()
            .unwrap_or_else(|| self.stage_scale());
        let scene = match Scene::collect(folder, &cards, &owners) {
            Ok(scene) => scene,
            Err(e) => return format!("没收到 {path}：{e}\n"),
        };
        let mut notes = scene.notes.clone();
        let image = scene.screen(scale, &mut notes);
        let bytes = crate::cocoa::bmp(image.area.width() as usize, image.area.height() as usize, &image.pixels);
        let half = format!("{path}.part");
        match fs::write(&half, bytes).and_then(|()| fs::rename(&half, &path)) {
            Ok(()) => format!("shot {path}\n{notes}"),
            Err(e) => format!("没写成 {path}：{e}\n{notes}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: u32 = 0xffff0000;
    const GREEN: u32 = 0xff00ff00;
    const BLUE: u32 = 0xff0000ff;

    fn area(left: i32, right: i32) -> Rect {
        Rect { left, top: 0, right, bottom: 1 }
    }

    impl Scene {
        fn add(&mut self, hwnd: u32, parent: u32, r: Rect) {
            self.children.entry(parent).or_default().push(Card {
                hwnd,
                parent,
                window: r,
                client: r,
                scale: 1,
                style: WS_CLIPCHILDREN,
                ..Card::default()
            });
            self.windows.insert(
                hwnd,
                Window { alpha: 255, key: u32::MAX, canvas: r, painted: false, clear: false, shape: None },
            );
        }

        fn fill(&mut self, hwnd: u32, kind: u32, pixels: &[u32]) {
            self.frames.insert((hwnd, kind), Picture { width: pixels.len(), height: 1, pixels: pixels.to_vec() });
        }

        fn line(&self, r: Rect, s: i32) -> Vec<u32> {
            self.render(r, s, (0, 0), &mut String::new()).pixels
        }
    }

    #[test]
    fn shaped_sibling_clips_the_whole_tree() {
        // childview.c：深一层的也不能越过叔伯窗口的形状。客户区左边在屏幕外。
        let mut scene = Scene::default();
        scene.add(1, 0, area(0, 6));
        scene.add(2, 1, area(-1, 4));
        scene.add(3, 2, area(1, 5));
        scene.add(4, 1, area(2, 6));
        scene.windows.get_mut(&4).unwrap().shape = Some(Region::rect(area(0, 1)));
        scene.fill(1, GDI, &[RED, RED, BLUE, RED, RED, RED]);
        scene.fill(2, SWAP, &[BLUE, GREEN, BLUE, BLUE, BLUE]);
        scene.fill(3, SWAP, &[GREEN]);
        scene.fill(2, ABOVE, &[0x80800000]);
        assert_eq!(scene.line(area(0, 6), 1), [0xff807f00, 0xff807f00, BLUE, 0xff807f00, RED, RED]);
        assert_eq!(scene.line(area(1, 7), 2), [0xff807f00, 0xff807f00, 0xff807f00, BLUE, BLUE, 0xff807f00]);
    }

    #[test]
    fn web_layer_uses_client_clip_and_preserves_uncovered_pixels() {
        let mut scene = Scene::default();
        scene.add(1, 0, area(0, 4));
        scene.add(2, 1, area(1, 4));
        scene.add(3, 2, area(3, 4));
        scene.fill(1, GDI, &[RED]);
        scene.fill(2, WEB, &[0, GREEN, GREEN]);
        scene.fill(3, GDI, &[BLUE]);
        assert_eq!(scene.line(area(0, 4), 1), [RED, RED, GREEN, BLUE]);
    }

    #[test]
    fn upper_target_and_window_opacity_are_applied_once() {
        // CreateTargetForHwnd、Window/layered_*：上层最后画，整窗只乘一次。
        let mut scene = Scene::default();
        scene.add(1, 0, area(0, 4));
        scene.add(2, 0, area(0, 4));
        scene.add(3, 2, area(1, 3));
        scene.windows.get_mut(&2).unwrap().alpha = 128;
        scene.fill(1, GDI, &[BLUE]);
        scene.fill(2, GDI, &[RED]);
        scene.fill(2, BELOW, &[GREEN]);
        scene.fill(3, SWAP, &[RED]);
        scene.fill(2, ABOVE, &[0, 0x80000080, 0, 0]);
        assert_eq!(scene.line(area(0, 4), 1), [0xff00807f, 0xff4000bf, 0xff80007f, 0xff00807f]);
        scene.windows.get_mut(&2).unwrap().key = RED & 0xffffff;
        assert_eq!(scene.line(area(2, 3), 1), [BLUE]);
    }

    #[test]
    fn one_deadline_and_no_previous_picture() -> io::Result<()> {
        let folder = std::env::temp_dir().join(format!("b170-{}", std::process::id()));
        fs::create_dir(&folder)?;
        let cleanup = Round(folder);
        let folder = &cleanup.0;
        let pid = std::process::id();
        let held = register(folder, pid, &[(2, SWAP)])?;
        assert_eq!(painters(folder)?.get(&pid), Some(&vec![(2, SWAP)]));
        let old = Round::ask(folder, &[])?;
        let picture = Picture { width: 1, height: 1, pixels: vec![GREEN] };
        picture.save(&path(&old.0, pid, (2, SWAP)))?;
        publish(&old.0, &format!("{pid}.done"), "")?;
        let start = Instant::now();
        let scene = Scene::collect(folder, &[], &[(1, pid + 1), (3, pid + 2)])?;
        let elapsed = start.elapsed();
        println!("三处不答，共等 {elapsed:?}");
        // 三处共用一个期限。各等各的至少要三倍，忙的机器上醒得晚也到不了
        assert!(elapsed >= LIMIT && elapsed < 3 * LIMIT, "{elapsed:?}");
        assert!(scene.frames.is_empty());
        assert_eq!(scene.missing.get(&(2, SWAP)), Some(&pid));
        assert_eq!(scene.missing.len(), 3);
        drop(held);
        // 别的测试正好在开子进程时，那边换成新程序以前还带着这把锁
        let start = Instant::now();
        while !painters(folder)?.is_empty() {
            assert!(start.elapsed() < Duration::from_secs(10), "锁没放");
            std::thread::sleep(Duration::from_millis(5));
        }
        Ok(())
    }
}
