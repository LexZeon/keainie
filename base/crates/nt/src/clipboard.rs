// SPDX-License-Identifier: MIT
//! 剪贴板的规矩（文档「Clipboard Operations」「Clipboard Formats」「OpenClipboard」「EmptyClipboard」「SetClipboardData」
//! 「GetClipboardData」「EnumClipboardFormats」「SetClipboardViewer」「AddClipboardFormatListener」）：谁打开着、主人是谁、有哪几种格式、
//! 哪些是自动有的、序号什么时候走。答案照真 Windows 2025 的 `Window/clip_*`（tools/nt-answers/w_clipboard.h）。
//!
//! 只记账：发消息、叫 user32 换格式、和 Mac 的剪贴板来往都在宿主（`calls/clipboard.rs`）。换成 Mac 的字、图、文件在 [`convert`]。

pub mod convert;

use std::sync::Arc;

/// 预先定义的格式（文档「Standard Clipboard Formats」）
pub const CF_TEXT: u32 = 1;
pub const CF_BITMAP: u32 = 2;
pub const CF_METAFILEPICT: u32 = 3;
pub const CF_OEMTEXT: u32 = 7;
pub const CF_DIB: u32 = 8;
pub const CF_UNICODETEXT: u32 = 13;
pub const CF_ENHMETAFILE: u32 = 14;
pub const CF_HDROP: u32 = 15;
pub const CF_LOCALE: u32 = 16;
pub const CF_DIBV5: u32 = 17;

/// 发给窗口的消息（文档「Clipboard Messages」「Clipboard Notifications」）
pub const WM_RENDERFORMAT: u32 = 0x0305;
pub const WM_RENDERALLFORMATS: u32 = 0x0306;
pub const WM_DESTROYCLIPBOARD: u32 = 0x0307;
pub const WM_DRAWCLIPBOARD: u32 = 0x0308;
pub const WM_CHANGECBCHAIN: u32 = 0x030D;
pub const WM_CLIPBOARDUPDATE: u32 = 0x031D;

/// 错误码
pub const ERROR_ACCESS_DENIED: u32 = 5;
pub const ERROR_INVALID_HANDLE: u32 = 6;
pub const ERROR_INVALID_PARAMETER: u32 = 87;
pub const ERROR_NOT_FOUND: u32 = 1168;
pub const ERROR_CLIPBOARD_NOT_OPEN: u32 = 1418;

/// 自动有的格式（文档「Synthesized Clipboard Formats」）：一家里有一种，关的时候别的照这个次序补在后面，从哪几种换（先有的先用）。
/// 字、图元文件、图的次序和每一家里的次序是 `Window/clip_automatic` 问的（dib_and_enhanced、enhanced_and_text）；
/// 从哪种换照文档的表，一家里放了两种时用哪一种没问过
const FAMILIES: [&[(u32, &[u32])]; 3] = [
    &[
        (CF_TEXT, &[CF_UNICODETEXT, CF_OEMTEXT]),
        (CF_OEMTEXT, &[CF_UNICODETEXT, CF_TEXT]),
        (CF_UNICODETEXT, &[CF_TEXT, CF_OEMTEXT]),
    ],
    &[(CF_METAFILEPICT, &[CF_ENHMETAFILE]), (CF_ENHMETAFILE, &[CF_METAFILEPICT])],
    &[(CF_BITMAP, &[CF_DIB, CF_DIBV5]), (CF_DIB, &[CF_DIBV5, CF_BITMAP]), (CF_DIBV5, &[CF_DIB, CF_BITMAP])],
];

fn is_text(format: u32) -> bool {
    matches!(format, CF_TEXT | CF_OEMTEXT | CF_UNICODETEXT)
}

/// 一种格式从哪来
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// 程序放的
    Program,
    /// 程序说好要了才给的（SetClipboardData 给 NULL），主人的窗口收 WM_RENDERFORMAT 才放
    Late,
    /// Mac 的剪贴板上的，程序要了才去读
    Mac,
    /// 自动有的，从这一种换：程序要了才换。那一种没了的还列着、拿不到（`clip_owing`）
    Made(u32),
    /// 字自动带的语言（CF_LOCALE）
    Locale,
}

/// 剪贴板上的一种格式
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub format: u32,
    pub source: Source,
    /// 内容；还没给、还没读、还没换的是 None
    pub data: Option<Arc<[u8]>>,
    /// 程序这边的句柄（程序放的那个，或者 user32 照内容建的），0 是还没有
    pub handle: u64,
    /// 这一份内容的号：user32 建好句柄来登记时照它对，中间换过的不收
    pub serial: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Open {
    window: u32,
    thread: u64,
    /// 正等原主人处理 WM_DESTROYCLIPBOARD，窗口可能就在这时被它销毁。
    emptying: Option<u64>,
}

/// 要一种格式时，下一步是什么
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// 有了
    Ready(Entry),
    /// 给主人发 WM_RENDERFORMAT
    Ask { owner: u32 },
    /// 从 `from` 换
    Make { from: u32 },
    /// 到 Mac 的剪贴板上读
    Fetch { serial: u32 },
}

/// 不要了的句柄：格式、句柄。user32 知道每种怎么放
pub type Stale = (u32, u64);

/// 一个进程看到的剪贴板
#[derive(Debug, Default)]
pub struct Clipboard {
    open: Option<Open>,
    next_empty: u64,
    owner: u32,
    entries: Vec<Entry>,
    viewer: u32,
    listeners: Vec<u32>,
    sequence: u32,
    serial: u32,
    /// 这次打开以后清空过、放过
    changed: bool,
    /// 是别的底座程序清空了再放的，这个程序至多往上加（[`Clipboard::replace`]）
    theirs: bool,
    /// 正在问主人要的几种：主人没打开剪贴板也能放（文档「WM_RENDERFORMAT」：不要打开）。
    /// 程序自己来要、Mac 的程序来要可能碰在一起，所以能有几个
    asked: Vec<u32>,
    /// user32 正在换的那一种：它来放不算程序改了剪贴板
    making: Option<u32>,
    stale: Vec<Stale>,
}

impl Clipboard {
    /// 打开（文档「OpenClipboard」）。已经开着的：同一个窗口再开（包括都是 NULL 的）成，归这条线程（`Window/clip_open` 的 again、
    /// `clip_open_none` 的 thread）；别的窗口开着的是错误码 5
    pub fn open(&mut self, window: u32, thread: u64) -> Result<(), u32> {
        match &mut self.open {
            Some(open) if open.window != window => return Err(ERROR_ACCESS_DENIED),
            Some(open) => {
                if open.thread != thread {
                    open.emptying = None;
                    open.thread = thread;
                }
            }
            None => {
                // ADR 0372、真机 Drives/win_removed_inside。访达的文件列表按当前盘符生成，
                // 剪贴板没变也可能要换名字。只在重新打开时作废旧换算和迟到的句柄，
                // 不改剪贴板序号。别的底座程序给的原始 DROPFILES 不用换。
                if !self.theirs {
                    if let Some(files) =
                        self.entries.iter_mut().find(|e| e.format == CF_HDROP && e.source == Source::Mac)
                    {
                        self.serial = self.serial.wrapping_add(1);
                        files.serial = self.serial;
                        files.data = None;
                        // 和 close 一样交还给 user32。关上到重开之间才登记的也算上。
                        if files.handle != 0 {
                            self.stale.push((CF_HDROP, std::mem::take(&mut files.handle)));
                        }
                    }
                }
                self.open = Some(Open { window, thread, emptying: None });
                self.changed = false;
            }
        }
        Ok(())
    }

    /// 谁都没打开
    pub fn is_closed(&self) -> bool {
        self.open.is_none()
    }

    /// 打开着它的窗口（GetOpenClipboardWindow）；没人开着、开的时候没给窗口是 0
    pub fn open_window(&self) -> u32 {
        self.open.map_or(0, |open| open.window)
    }

    /// 是 `thread` 开着的才能清空、放、拿、一种种看、关；不是的错误码 1418（`clip_closed`、`clip_open` 的 thread）
    pub fn check_open(&self, thread: u64) -> Result<(), u32> {
        match self.open {
            Some(open) if open.thread == thread => Ok(()),
            _ => Err(ERROR_CLIPBOARD_NOT_OPEN),
        }
    }

    /// 关上（文档「CloseClipboard」）。改过的答 true：自动有的几种这时补上，每补一种序号走一步（`clip_unicode` 的 closed_seq）。
    /// 给自动换出来的、别的程序的那几种建的句柄不留到下次打开（`clip_again` 的 made、`clip_child_text` 的 again）；
    /// 程序自己放的留着（`clip_again` 的 set）。`lcid` 是字自动带的语言
    pub fn close(&mut self, thread: u64, lcid: u32) -> Result<bool, u32> {
        self.check_open(thread)?;
        self.open = None;
        for entry in &mut self.entries {
            if matches!(entry.source, Source::Program | Source::Late) {
                continue;
            }
            if entry.handle != 0 {
                self.stale.push((entry.format, std::mem::take(&mut entry.handle)));
            }
            if matches!(entry.source, Source::Made(_)) {
                entry.data = None;
            }
        }
        let changed = std::mem::take(&mut self.changed);
        if changed {
            self.complete(lcid);
        }
        Ok(changed)
    }

    /// 补上自动有的
    fn complete(&mut self, lcid: u32) {
        for family in FAMILIES {
            if !family.iter().any(|(format, _)| self.has(*format)) {
                continue;
            }
            if family.iter().any(|(format, _)| is_text(*format)) && !self.has(CF_LOCALE) {
                self.push(CF_LOCALE, Source::Locale, Some(lcid.to_le_bytes().into()), 0);
            }
            // 从真有的换，不从刚补上的换：主人走了剩下的（`clip_owing` 的 2、17）互相换，就没完没了
            let real = self.entries.iter().filter(|e| !matches!(e.source, Source::Made(_)));
            let real: Vec<u32> = real.map(|e| e.format).collect();
            for (format, sources) in family {
                if let Some(from) = sources.iter().find(|from| real.contains(from)).filter(|_| !self.has(*format)) {
                    self.push(*format, Source::Made(*from), None, 0);
                }
            }
        }
    }

    fn push(&mut self, format: u32, source: Source, data: Option<Arc<[u8]>>, handle: u64) {
        self.sequence = self.sequence.wrapping_add(1);
        self.serial = self.serial.wrapping_add(1);
        self.entries.push(Entry { format, source, data, handle, serial: self.serial });
    }

    /// 文档 EmptyClipboard、WM_DESTROYCLIPBOARD。先记下要通知的主人和这次清空的编号，
    /// 宿主放锁再通知。编号跟这次打开一起失效，迟到的答复不能清掉重开后放的新内容。
    pub fn begin_empty(&mut self, thread: u64) -> Result<(u32, u64), u32> {
        let open = self.open.as_mut().filter(|o| o.thread == thread).ok_or(ERROR_CLIPBOARD_NOT_OPEN)?;
        self.next_empty = self.next_empty.wrapping_add(1);
        open.emptying = Some(self.next_empty);
        Ok((self.owner, self.next_empty))
    }

    /// 只完成原来那次打开里的清空。回调中销毁窗口的由 window_gone 收尾。
    pub fn finish_empty(&mut self, thread: u64, id: u64) -> Result<(), u32> {
        if self.open.and_then(|o| o.emptying) != Some(id) {
            return Err(ERROR_CLIPBOARD_NOT_OPEN);
        }
        self.empty(thread)
    }

    /// 清空（文档「EmptyClipboard」）：主人换成打开它的那个窗口，没给窗口的没有主人（`clip_owner`）；序号走一步。
    /// 原来的主人在这以前要收到 WM_DESTROYCLIPBOARD，自己清空自己的也收（`clip_named_messages`）
    pub fn empty(&mut self, thread: u64) -> Result<(), u32> {
        let open = self.open.as_mut().filter(|o| o.thread == thread).ok_or(ERROR_CLIPBOARD_NOT_OPEN)?;
        open.emptying = None;
        let owner = open.window;
        self.clear_for(owner);
        Ok(())
    }

    fn clear_for(&mut self, owner: u32) {
        self.owner = owner;
        self.clear();
        self.sequence = self.sequence.wrapping_add(1);
        (self.changed, self.theirs) = (true, false);
    }

    /// 底下是别的底座程序放的，这个程序没清空：放上去以后主人还是那边的（`clip_no_empty`、`clip_leave_add` 的 owner）
    pub fn is_theirs(&self) -> bool {
        self.theirs
    }

    fn clear(&mut self) {
        let handles = self.entries.drain(..).filter(|e| e.handle != 0).map(|e| (e.format, e.handle));
        self.stale.extend(handles);
    }

    /// 正打开着、清空过或者放过了
    pub fn is_changed(&self) -> bool {
        self.changed
    }

    pub fn owner(&self) -> u32 {
        self.owner
    }

    /// 放一种（文档「SetClipboardData」）：`data` 是 None 的要了才给。原来有的换掉、位置不动（`clip_named`）。
    /// 程序放一次序号走一步；主人答 WM_RENDERFORMAT 的、user32 自动换的不走（`clip_later`）。
    /// 谁也没打开、格式是 0 的错误码 1418，注册的格式那一段里没注册过的（`known` 说）是 6（`clip_odd`）。
    /// 开着就行，不看是哪条线程开的：别的线程放得进去、拿不出来（`clip_open` 的 thread 那几格）
    pub fn set(
        &mut self,
        format: u32,
        data: Option<Arc<[u8]>>,
        handle: u64,
        known: impl Fn(u32) -> bool,
    ) -> Result<(), u32> {
        let at = self.entries.iter().position(|e| e.format == format);
        let answering = self.asked.contains(&format)
            && data.is_some()
            && at.is_some_and(|i| self.entries[i].source == Source::Late);
        if format == 0 || (self.is_closed() && !answering) {
            return Err(ERROR_CLIPBOARD_NOT_OPEN);
        }
        if (0xC000..0x10000).contains(&format) && !known(format) {
            return Err(ERROR_INVALID_HANDLE);
        }
        let making = self.making == Some(format) && data.is_some();
        if let (true, Some(at)) = (making, at) {
            let entry = &mut self.entries[at];
            if matches!(entry.source, Source::Made(_)) {
                (entry.data, entry.handle) = (data, handle);
                return Ok(());
            }
        }
        let source = if data.is_some() { Source::Program } else { Source::Late };
        match at {
            Some(at) => {
                let old = self.entries[at].handle;
                if old != 0 && old != handle {
                    self.stale.push((format, old));
                }
                self.serial = self.serial.wrapping_add(1);
                self.entries[at] = Entry { format, source, data, handle, serial: self.serial };
                if !answering {
                    self.sequence = self.sequence.wrapping_add(1);
                }
            }
            None => self.push(format, source, data, handle),
        }
        self.changed |= !answering;
        Ok(())
    }

    /// 要一种（文档「GetClipboardData」），答下一步做什么。没打开的 1418，没有这种的 1168（`clip_unicode` 的 absent）
    pub fn get(&self, thread: u64, format: u32) -> Result<Step, u32> {
        self.check_open(thread)?;
        self.look(format)
    }

    /// 同 [`Clipboard::get`]，不管谁打开着（Mac 的程序来要的时候）
    pub fn look(&self, format: u32) -> Result<Step, u32> {
        let entry = self.entries.iter().find(|e| e.format == format).ok_or(ERROR_NOT_FOUND)?;
        Ok(match entry.source {
            _ if entry.data.is_some() => Step::Ready(entry.clone()),
            Source::Late => Step::Ask { owner: self.owner },
            Source::Made(from) => Step::Make { from },
            _ => Step::Fetch { serial: entry.serial },
        })
    }

    /// 正在问主人要 `format`；问完了叫 [`Clipboard::asked`]
    pub fn ask(&mut self, format: u32) {
        self.asked.push(format);
    }

    /// 问完了 `format`，给没给都算
    pub fn asked(&mut self, format: u32) {
        if let Some(at) = self.asked.iter().position(|&f| f == format) {
            self.asked.remove(at);
        }
    }

    /// user32 正在换 `format`（None 是换完了）
    pub fn make(&mut self, format: Option<u32>) {
        self.making = format;
    }

    /// user32 正在换的是不是 `format`
    pub fn is_making(&self, format: u32) -> bool {
        self.making == Some(format)
    }

    /// 不留这个句柄，下次放掉
    pub fn discard(&mut self, format: u32, handle: u64) {
        self.stale.push((format, handle));
    }

    /// 别的程序清空了剪贴板：不再有主人。答原来的，没有是 0
    pub fn lose_owner(&mut self) -> u32 {
        std::mem::take(&mut self.owner)
    }

    /// 从 Mac 读来的：内容还是那一份（`serial`）才收
    pub fn fetched(&mut self, format: u32, serial: u32, data: Arc<[u8]>) {
        if let Some(entry) = self.entries.iter_mut().find(|e| e.format == format && e.serial == serial) {
            entry.data = Some(data);
        }
    }

    /// user32 照内容建好了句柄来登记。内容换过了、已经有句柄了答 false：user32 把它建的放掉、重来
    pub fn keep_handle(&mut self, format: u32, serial: u32, handle: u64) -> bool {
        let found = self.entries.iter_mut().find(|e| e.format == format && e.serial == serial && e.handle == 0);
        match found {
            Some(entry) => {
                entry.handle = handle;
                true
            }
            None => false,
        }
    }

    /// 不要了的句柄，拿走去放
    pub fn take_stale(&mut self) -> Vec<Stale> {
        std::mem::take(&mut self.stale)
    }

    pub fn has(&self, format: u32) -> bool {
        self.entries.iter().any(|e| e.format == format)
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// 挨个看（文档「EnumClipboardFormats」）：0 是头一种，照放的次序；后面没有了、没有这一种都答 0（`clip_odd` 的 next_absent）
    pub fn next(&self, thread: u64, format: u32) -> Result<u32, u32> {
        self.check_open(thread)?;
        let at = match format {
            0 => Some(0),
            _ => self.entries.iter().position(|e| e.format == format).map(|i| i + 1),
        };
        Ok(at.and_then(|i| self.entries.get(i)).map_or(0, |e| e.format))
    }

    /// 文档「GetPriorityClipboardFormat」：单子里头一种有的；剪贴板是空的答 0，一种也没有答 -1
    pub fn first_of(&self, wanted: &[u32]) -> i32 {
        if self.entries.is_empty() {
            return 0;
        }
        wanted.iter().find(|&&format| self.has(format)).map_or(-1, |&format| format as i32)
    }

    /// 序号（GetClipboardSequenceNumber）。文档：0 是没有权限看，所以至少是 1
    pub fn sequence(&self) -> u32 {
        self.sequence.max(1)
    }

    /// 别的程序换了剪贴板：`formats` 是新的，照次序，内容都还在 Mac 的剪贴板上；带着「从哪种换」的是那边已经补好的自动有的。
    /// 没补过的（Mac 的程序放的）在这里补，语言是 `lcid`；别的底座程序放的已经是全部，给 None：主人欠着没给就走了的，
    /// 照剩下的重算会多出来（`clip_child_late`）
    pub fn replace(&mut self, formats: &[(u32, Option<u32>)], lcid: Option<u32>) {
        self.clear();
        self.sequence = self.sequence.wrapping_add(1);
        for &(format, from) in formats {
            if !self.has(format) {
                self.push(format, from.map_or(Source::Mac, Source::Made), None, 0);
            }
        }
        self.theirs = lcid.is_none();
        if let Some(lcid) = lcid {
            self.complete(lcid);
        }
    }

    /// 进程要走了：开着的替它关上，放的都还在（`clip_leave_none`、`clip_leave_window`、`clip_leave_kill`、`clip_leave_add`）；
    /// 欠着没给的没了（`clip_leave_promised`、`clip_child_late`）。答：关上的改过没有，去掉了欠着的没有
    pub fn leave(&mut self, lcid: u32) -> (bool, bool) {
        let changed = self.open.is_some_and(|open| self.close(open.thread, lcid) == Ok(true));
        (changed, self.drop_owed())
    }

    /// 主人没了（窗口销毁了、进程要走了）：欠着没给的不要了，从它们换的字也不要了；自动补的语言、图还列着、拿不到内容
    /// （`clip_owing`、`clip_child_late`），序号走一步。答去掉了没有
    pub fn drop_owed(&mut self) -> bool {
        self.owner = 0;
        let before = self.entries.len();
        self.entries.retain(|e| e.source != Source::Late);
        if self.entries.len() == before {
            return false;
        }
        let left: Vec<u32> = self.entries.iter().map(|e| e.format).collect();
        self.entries.retain(|e| match e.source {
            Source::Made(from) => !is_text(e.format) || left.contains(&from),
            _ => true,
        });
        self.sequence = self.sequence.wrapping_add(1);
        true
    }

    /// 窗口没了：开着的关上（`clip_left_open`）、不再盯着（`clip_all_gone`）。关了就答改过没有。
    pub fn window_gone(&mut self, window: u32, lcid: u32) -> Option<bool> {
        if self.viewer == window {
            self.viewer = 0;
        }
        self.listeners.retain(|&l| l != window);
        let open = self.open.filter(|open| open.window == window)?;
        // 真机 edit/around 的 cut destroy：原主人清空时销毁打开窗口，旧字没有留下。
        // 窗口已经没了，不能再把它记成主人。普通的带着内容关窗仍保留已交的字。
        if open.emptying.is_some() {
            self.clear_for(0);
        }
        self.close(open.thread, lcid).ok()
    }

    /// 线程没了，它开着的（`clip_open_none`：另一条线程开了没关就走，谁也没开着）
    pub fn opened_by(&self, thread: u64) -> bool {
        self.open.is_some_and(|open| open.thread == thread)
    }

    /// 盯着剪贴板的那一串的头一个（GetClipboardViewer）
    pub fn viewer(&self) -> u32 {
        self.viewer
    }

    /// 换头一个，答原来的（SetClipboardViewer）
    pub fn set_viewer(&mut self, window: u32) -> u32 {
        std::mem::replace(&mut self.viewer, window)
    }

    /// 加一个（AddClipboardFormatListener）：加过的错误码 87（`clip_listener`）
    pub fn listen(&mut self, window: u32) -> Result<(), u32> {
        if self.listeners.contains(&window) {
            return Err(ERROR_INVALID_PARAMETER);
        }
        self.listeners.push(window);
        Ok(())
    }

    /// 去掉（RemoveClipboardFormatListener）：没加过的错误码 87
    pub fn stop_listening(&mut self, window: u32) -> Result<(), u32> {
        let at = self.listeners.iter().position(|&l| l == window).ok_or(ERROR_INVALID_PARAMETER)?;
        self.listeners.remove(at);
        Ok(())
    }

    pub fn listeners(&self) -> &[u32] {
        &self.listeners
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ME: u64 = 1;
    const OTHER: u64 = 2;
    const LCID: u32 = 0x409;
    const HTML: u32 = 0xC09D;

    fn bytes(text: &[u8]) -> Option<Arc<[u8]>> {
        Some(text.into())
    }

    fn put(c: &mut Clipboard, format: u32, text: &[u8], handle: u64) -> Result<(), u32> {
        c.set(format, bytes(text), handle, |f| f == HTML)
    }

    fn formats(c: &Clipboard) -> Vec<u32> {
        let mut all = Vec::new();
        let mut at = 0;
        loop {
            at = c.next(ME, at).unwrap();
            match at {
                0 => return all,
                _ => all.push(at),
            }
        }
    }

    /// 放好几种、关上，再打开看有哪些
    fn listed(put_in: &[u32]) -> Vec<u32> {
        let mut c = Clipboard::default();
        c.open(1, ME).unwrap();
        c.empty(ME).unwrap();
        for (i, &format) in put_in.iter().enumerate() {
            put(&mut c, format, b"x", 0x10 + i as u64).unwrap();
        }
        assert_eq!(formats(&c), put_in, "关上以前只有放的");
        assert!(c.close(ME, LCID).unwrap());
        c.open(1, ME).unwrap();
        formats(&c)
    }

    /// Window/clip_closed、clip_open、clip_open_none
    #[test]
    fn who_may_open_and_use_it() {
        let mut c = Clipboard::default();
        assert_eq!(c.empty(ME), Err(1418));
        assert_eq!(c.close(ME, LCID), Err(1418));
        assert_eq!(put(&mut c, CF_TEXT, b"x", 1), Err(1418));
        assert_eq!(c.get(ME, CF_TEXT), Err(1418));
        assert_eq!(c.next(ME, 0), Err(1418));
        c.open(1, ME).unwrap();
        assert_eq!(c.open_window(), 1);
        c.open(1, ME).unwrap();
        assert_eq!(c.open(2, ME), Err(5));
        assert_eq!(c.open(0, ME), Err(5));
        assert_eq!(c.open(0, OTHER), Err(5));
        assert_eq!(c.close(OTHER, LCID), Err(1418));
        put(&mut c, CF_TEXT, b"t", 1).expect("别的线程放得进去");
        assert_eq!(c.get(OTHER, CF_TEXT), Err(1418));
        let before = c.sequence();
        c.empty(ME).unwrap();
        assert_eq!((c.sequence() - before, c.owner(), formats(&c)), (1, 1, vec![]));
        let before = c.sequence();
        c.close(ME, LCID).unwrap();
        assert_eq!((c.sequence() - before, c.owner(), c.open_window()), (0, 1, 0));
        // 没给窗口的
        c.open(0, ME).unwrap();
        assert_eq!(c.open_window(), 0);
        assert_eq!(c.open(1, ME), Err(5));
        c.open(0, OTHER).expect("另一条线程也没给窗口，归它");
        assert_eq!(c.close(ME, LCID), Err(1418));
        assert!(c.opened_by(OTHER) && !c.opened_by(ME));
        assert_eq!(c.close(OTHER, LCID), Ok(false));
        assert!(c.is_closed());
    }

    /// Window/clip_unicode、clip_text、clip_automatic
    #[test]
    fn some_formats_come_by_themselves() {
        assert_eq!(listed(&[13]), [13, 16, 1, 7]);
        assert_eq!(listed(&[1]), [1, 16, 7, 13]);
        assert_eq!(listed(&[7]), [7, 16, 1, 13]);
        assert_eq!(listed(&[1, 13]), [1, 13, 16, 7]);
        assert_eq!(listed(&[16, 1]), [16, 1, 7, 13]);
        assert_eq!(listed(&[17, 1]), [17, 1, 16, 7, 13, 2, 8]);
        assert_eq!(listed(&[14]), [14, 3]);
        assert_eq!(listed(&[3]), [3, 14]);
        assert_eq!(listed(&[14, 8]), [14, 8, 3, 2, 17]);
        assert_eq!(listed(&[14, 1]), [14, 1, 16, 7, 13, 3]);
        assert_eq!(listed(&[2]), [2, 8, 17]);
        assert_eq!(listed(&[HTML, 0x200, 13]), [HTML, 0x200, 13, 16, 1, 7]);
        assert_eq!(listed(&[HTML]), [HTML]);
    }

    /// Window/clip_unicode 的序号、clip_no_empty、clip_add
    #[test]
    fn the_number_goes_up_once_for_each_format() {
        let mut c = Clipboard::default();
        c.open(1, ME).unwrap();
        c.empty(ME).unwrap();
        let start = c.sequence();
        put(&mut c, 13, b"u", 1).unwrap();
        assert_eq!(c.sequence() - start, 1);
        assert!(!c.has(1), "没关以前没有");
        c.close(ME, LCID).unwrap();
        assert_eq!(c.sequence() - start, 4);
        // 开、关，什么都没做
        c.open(2, ME).unwrap();
        assert_eq!(c.close(ME, LCID), Ok(false));
        assert_eq!(c.sequence() - start, 4);
        // 别的窗口没清空就放：主人不变，换掉自动有的那一种，位置不动
        c.open(2, ME).unwrap();
        put(&mut c, 1, b"s", 2).unwrap();
        assert_eq!(c.close(ME, LCID), Ok(true));
        assert_eq!((c.sequence() - start, c.owner()), (5, 1));
        c.open(2, ME).unwrap();
        assert_eq!(formats(&c), [13, 16, 1, 7]);
        assert_eq!(c.get(ME, 7), Ok(Step::Make { from: 13 }));
        assert!(matches!(c.get(ME, 1), Ok(Step::Ready(e)) if e.handle == 2));
    }

    /// Window/clip_odd
    #[test]
    fn odd_formats() {
        let mut c = Clipboard::default();
        c.open(1, ME).unwrap();
        c.empty(ME).unwrap();
        assert_eq!(c.first_of(&[1, 8]), 0);
        assert_eq!(put(&mut c, 0, b"0", 1), Err(1418));
        c.set(0x80, None, 0, |_| false).unwrap();
        assert_eq!(put(&mut c, 0xFFF0, b"1", 1), Err(6));
        put(&mut c, 0x1FF, b"2", 2).unwrap();
        put(&mut c, 0x12345, b"3", 3).unwrap();
        assert_eq!(formats(&c), [0x80, 0x1FF, 0x12345]);
        assert_eq!((c.next(ME, 8), c.next(ME, 0x23456)), (Ok(0), Ok(0)));
        assert!(c.has(0x12345) && !c.has(0x2345));
        assert_eq!((c.first_of(&[1, 8]), c.first_of(&[]), c.first_of(&[1, 0x1FF])), (-1, -1, 0x1FF));
        assert_eq!(c.get(ME, 8), Err(1168));
    }

    /// Window/clip_later
    #[test]
    fn the_owner_is_asked_when_someone_wants_it() {
        let mut c = Clipboard::default();
        c.open(1, ME).unwrap();
        c.empty(ME).unwrap();
        let start = c.sequence();
        c.set(CF_TEXT, None, 0, |_| true).unwrap();
        assert_eq!(c.sequence() - start, 1);
        c.close(ME, LCID).unwrap();
        c.open(2, ME).unwrap();
        let start = c.sequence();
        assert_eq!(c.get(ME, 13), Ok(Step::Make { from: 1 }));
        assert_eq!(c.get(ME, 1), Ok(Step::Ask { owner: 1 }));
        c.ask(1);
        put(&mut c, 1, b"later", 7).unwrap();
        c.asked(1);
        assert!(matches!(c.get(ME, 1), Ok(Step::Ready(e)) if e.handle == 7));
        c.make(Some(13));
        put(&mut c, 13, b"l\0", 8).unwrap();
        c.make(None);
        assert!(matches!(c.get(ME, 13), Ok(Step::Ready(e)) if e.handle == 8));
        assert_eq!(c.sequence(), start, "给了、换了，序号不走");
        assert_eq!(c.close(ME, LCID), Ok(false), "也不算改过");
        assert_eq!(c.take_stale(), [(13, 8)], "换出来的不留");
        assert_eq!(c.look(13), Ok(Step::Make { from: 1 }));
        assert!(matches!(c.look(1), Ok(Step::Ready(e)) if e.handle == 7), "主人给的留着");
        // 没打开也只能答问着的那一种
        c.ask(1);
        assert_eq!(put(&mut c, 1, b"again", 9), Err(1418), "给过了");
        assert_eq!(put(&mut c, 8, b"other", 9), Err(1418));
    }

    /// Window/clip_owing、clip_child_late
    #[test]
    fn what_the_owner_never_gave_is_gone_with_it() {
        let mut c = Clipboard::default();
        c.open(1, ME).unwrap();
        c.empty(ME).unwrap();
        c.set(CF_TEXT, None, 0, |_| true).unwrap();
        c.set(CF_DIB, None, 0, |_| true).unwrap();
        put(&mut c, HTML, b"3", 4).unwrap();
        c.close(ME, LCID).unwrap();
        let start = c.sequence();
        assert!(c.drop_owed());
        assert_eq!((c.sequence() - start, c.owner()), (1, 0));
        c.open(1, ME).unwrap();
        assert_eq!(formats(&c), [HTML, 16, 2, 17]);
        assert_eq!(c.get(ME, 1), Err(1168));
        assert_eq!(c.get(ME, 2), Ok(Step::Make { from: 8 }));
        assert_eq!(c.get(ME, 8), Err(1168));
        assert!(!c.drop_owed());
        assert_eq!(c.sequence() - start, 1);
        // 再往上加一种、关上：剩下的 2、17 都是从没了的 8 换的，不能互相换（那样要一种就没完没了）
        put(&mut c, 0x200, b"more", 5).unwrap();
        c.close(ME, LCID).unwrap();
        c.open(1, ME).unwrap();
        assert_eq!(formats(&c), [HTML, 16, 2, 17, 0x200]);
    }

    /// Window/clip_leave_*：进程走的时候剪贴板还开着
    #[test]
    fn what_was_put_stays_when_the_program_leaves() {
        let mut c = Clipboard::default();
        assert_eq!(c.leave(LCID), (false, false));
        c.open(0, OTHER).unwrap();
        c.empty(OTHER).unwrap();
        put(&mut c, 13, b"u", 1).unwrap();
        put(&mut c, HTML, b"5", 2).unwrap();
        assert_eq!(c.leave(LCID), (true, false));
        assert!(c.is_closed());
        c.open(1, ME).unwrap();
        assert_eq!(formats(&c), [13, HTML, 16, 1, 7]);
        // 只开着看看的：没什么要放
        assert_eq!(c.leave(LCID), (false, false));
        // 还欠着的
        c.open(1, ME).unwrap();
        c.empty(ME).unwrap();
        c.set(CF_TEXT, None, 0, |_| true).unwrap();
        put(&mut c, HTML, b"5", 2).unwrap();
        assert_eq!(c.leave(LCID), (true, true));
        c.open(1, ME).unwrap();
        assert_eq!(formats(&c), [HTML, 16]);
    }

    // 真机 Window/clip_again、clip_child_text 和 Drives/removed_type。访达的文件名按盘符换过，
    // 两次打开之间盘符能变；别的底座程序给的原始 DROPFILES 和本程序自己放的原样保留。
    #[test]
    fn pasted_files_are_converted_again_only_on_reopen() -> Result<(), u32> {
        for native in [true, false] {
            let mut c = Clipboard::default();
            c.replace(&[(CF_HDROP, None)], native.then_some(LCID));
            let seq = c.sequence();
            c.open(1, ME)?;
            let Step::Fetch { serial } = c.get(ME, CF_HDROP)? else { return Err(ERROR_NOT_FOUND) };
            c.fetched(CF_HDROP, serial, (*b"old").into());
            assert!(c.keep_handle(CF_HDROP, serial, 9));
            c.open(1, ME)?;
            assert!(matches!(c.get(ME, CF_HDROP)?, Step::Ready(e) if e.handle == 9));
            assert!(!c.close(ME, LCID)?);
            assert_eq!(c.take_stale(), [(CF_HDROP, 9)]);
            // user32 在上次关闭后才登记的句柄，也不能配给下次读回的内容。
            if native {
                assert!(c.keep_handle(CF_HDROP, serial, 12));
            }
            c.open(1, ME)?;
            assert_eq!(c.sequence(), seq);
            if native {
                assert_eq!(c.take_stale(), [(CF_HDROP, 12)]);
                c.fetched(CF_HDROP, serial, (*b"late").into());
                assert!(!c.keep_handle(CF_HDROP, serial, 10));
                let Step::Fetch { serial: next } = c.get(ME, CF_HDROP)? else { return Err(ERROR_NOT_FOUND) };
                assert_ne!(next, serial);
                c.fetched(CF_HDROP, next, (*b"new").into());
                assert!(matches!(c.get(ME, CF_HDROP)?, Step::Ready(e) if e.handle == 0));
            } else {
                assert!(matches!(c.get(ME, CF_HDROP)?, Step::Ready(e) if e.data.as_deref() == Some(b"old")));
            }
            c.empty(ME)?;
            put(&mut c, CF_HDROP, b"own", 11)?;
            c.close(ME, LCID)?;
            c.open(1, ME)?;
            assert!(matches!(c.get(ME, CF_HDROP)?, Step::Ready(e) if e.handle == 11));
        }
        Ok(())
    }

    /// 别的程序放的：句柄只在这一次打开里留着，文字内容不重读；换过了的不收
    #[test]
    fn what_another_program_put_there() {
        let mut c = Clipboard::default();
        c.open(1, ME).unwrap();
        c.empty(ME).unwrap();
        put(&mut c, 1, b"mine", 5).unwrap();
        c.close(ME, LCID).unwrap();
        c.replace(&[(13, None), (HTML, None), (13, None)], Some(LCID));
        assert_eq!((c.lose_owner(), c.owner(), c.take_stale()), (1, 0, vec![(1, 5)]));
        c.open(1, ME).unwrap();
        assert_eq!(formats(&c), [13, HTML, 16, 1, 7]);
        let Ok(Step::Fetch { serial }) = c.get(ME, 13) else { panic!("还在 Mac 上") };
        c.fetched(13, serial + 1, (*b"old").into());
        assert_eq!(c.get(ME, 13), Ok(Step::Fetch { serial }));
        c.fetched(13, serial, (*b"new").into());
        assert!(matches!(c.get(ME, 13), Ok(Step::Ready(e)) if *e.data.clone().unwrap() == *b"new" && e.handle == 0));
        assert!(!c.keep_handle(13, serial + 1, 9));
        assert!(c.keep_handle(13, serial, 9));
        assert!(!c.keep_handle(13, serial, 10), "已经有了");
        c.close(ME, LCID).unwrap();
        assert_eq!(c.take_stale(), [(13, 9)]);
        assert!(matches!(c.look(13), Ok(Step::Ready(e)) if e.handle == 0));
        // 别的底座程序补过的不再补，从哪种换照它说的（`clip_child_half`）
        c.replace(&[(1, None), (16, None), (13, Some(1)), (2, Some(8))], None);
        c.open(1, ME).unwrap();
        assert_eq!(formats(&c), [1, 16, 13, 2]);
        assert_eq!((c.get(ME, 13), c.get(ME, 2)), (Ok(Step::Make { from: 1 }), Ok(Step::Make { from: 8 })));
        // 往上加一种，主人还是那边的；清空过的、Mac 的程序放的不是
        put(&mut c, HTML, b"+", 6).unwrap();
        assert!(c.is_theirs());
        c.empty(ME).unwrap();
        assert!(!c.is_theirs());
        c.replace(&[(13, None)], Some(LCID));
        assert!(!c.is_theirs());
    }

    /// edit/around 的 cut destroy，Window/clip_left_open、clip_unicode。
    #[test]
    fn emptying_survives_loss_of_the_open_window() -> Result<(), u32> {
        let mut c = Clipboard::default();
        c.open(2, ME)?;
        c.empty(ME)?;
        put(&mut c, CF_UNICODETEXT, b"O\0L\0D\0\0\0", 17)?;
        c.close(ME, LCID)?;
        let before = c.sequence();
        c.open(3, ME)?;
        assert_eq!(c.begin_empty(OTHER), Err(ERROR_CLIPBOARD_NOT_OPEN));
        let (owner, id) = c.begin_empty(ME)?;
        assert_eq!(owner, 2);
        assert_eq!(c.window_gone(4, LCID), None);
        assert!(c.has(CF_TEXT));
        assert_eq!(c.window_gone(3, LCID), Some(true));
        assert!(c.is_closed() && c.entries().is_empty());
        assert_eq!((c.owner(), c.sequence()), (0, before + 1));
        assert_eq!(c.take_stale(), [(CF_UNICODETEXT, 17)]);
        assert_eq!(c.finish_empty(ME, id), Err(ERROR_CLIPBOARD_NOT_OPEN));
        assert_eq!(c.window_gone(3, LCID), None);
        Ok(())
    }

    /// 文档 CloseClipboard、OpenClipboard。旧回调不能动重新打开后交进来的数据，
    /// 即使用的是同一线程和窗口。关窗放下正常交过的内容见 Window/clip_all_gone。
    #[test]
    fn late_empty_cannot_clear_a_new_open() -> Result<(), u32> {
        let mut c = Clipboard::default();
        c.open(3, ME)?;
        let (_, old) = c.begin_empty(ME)?;
        c.close(ME, LCID)?;
        c.open(3, ME)?;
        let (_, new) = c.begin_empty(ME)?;
        assert_eq!(c.finish_empty(ME, old), Err(ERROR_CLIPBOARD_NOT_OPEN));
        c.finish_empty(ME, new)?;
        put(&mut c, CF_TEXT, b"new\0", 21)?;
        assert_eq!(c.finish_empty(ME, old), Err(ERROR_CLIPBOARD_NOT_OPEN));
        c.drop_owed();
        assert_eq!(c.window_gone(3, LCID), Some(true));
        assert!(c.has(CF_TEXT) && c.has(CF_UNICODETEXT));
        assert!(c.take_stale().is_empty());
        Ok(())
    }

    /// Window/clip_viewer、clip_listener、clip_left_open、clip_all_gone
    #[test]
    fn watchers_and_windows_that_go_away() {
        let mut c = Clipboard::default();
        assert_eq!((c.set_viewer(2), c.set_viewer(3), c.viewer()), (0, 2, 3));
        c.listen(3).unwrap();
        assert_eq!(c.listen(3), Err(87));
        c.listen(4).unwrap();
        c.stop_listening(4).unwrap();
        assert_eq!(c.stop_listening(4), Err(87));
        assert_eq!(c.listeners(), [3]);
        c.open(3, ME).unwrap();
        assert_eq!(c.window_gone(9, LCID), None);
        assert_eq!(c.window_gone(3, LCID), Some(false));
        assert_eq!((c.viewer(), c.listeners().len()), (0, 0));
    }
}
