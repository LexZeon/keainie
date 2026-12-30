// SPDX-License-Identifier: LGPL-2.1-or-later
//! 微软「DoDragDrop」「Shell Clipboard Formats」「FILEDESCRIPTORW」「IDataObject::GetData」。
//! 底座补丁 0078 在源 STA 上取数据。只接复制，文件名和内容分开，程序拿不到访达的目的路径。
use super::*;
use crate::cocoa::{
    outgoing::{self, Notice, Offer},
    pasteboard,
};
use base_nt::clipboard::{CF_DIB, CF_DIBV5, CF_HDROP, CF_UNICODETEXT};
use std::io::Write;

// 只供底座的 ole32 与宿主对接。消息号在 RegisterWindowMessage 的范围以外。
pub(in crate::calls) const MESSAGE: u32 = 0x4b44_5247;
const WAIT: u32 = 1;
const CANCEL: u32 = 2;
const COPIED: u32 = 3;
const FAILED: u32 = 4;
const FETCH: u32 = 256;

fn descriptors(bytes: &[u8]) -> Option<Vec<(String, Option<u64>)>> {
    // FILEGROUPDESCRIPTORW.cItems 后紧接 FILEDESCRIPTORW。cFileName 是最后 260 个 WCHAR。
    let n = u32::from_le_bytes(bytes.get(..4)?.try_into().ok()?) as usize;
    if !(1..=1024).contains(&n) {
        return None;
    }
    let mut names = Vec::with_capacity(n);
    for file in bytes.get(4..4 + n * 592)?.as_chunks::<592>().0 {
        let flags = u32::from_le_bytes(file[..4].try_into().ok()?);
        if flags & 4 != 0 && file[36] & 16 != 0 {
            return None;
        }
        let wide: Vec<u16> = file[72..].as_chunks::<2>().0.iter().map(|v| u16::from_le_bytes([v[0], v[1]])).collect();
        let name = String::from_utf16(&wide[..wide.iter().position(|&c| c == 0)?]).ok()?;
        if name.is_empty() || !paths::valid(&name) {
            return None;
        }
        // FILEDESCRIPTORW.FD_FILESIZE：HGLOBAL 末尾可能有分配器补的字节。
        let high = u32::from_le_bytes(file[64..68].try_into().ok()?);
        let low = u32::from_le_bytes(file[68..72].try_into().ok()?);
        let size = (flags & 0x40 != 0).then_some(u64::from(high) << 32 | u64::from(low));
        names.push((name, size));
    }
    Some(names)
}

#[derive(Default)]
struct Drag {
    offer: Offer,
    running: Option<Running>,
}

struct Running {
    notices: mpsc::Receiver<Notice>,
    current: Option<outgoing::Writer>,
    sizes: Vec<Option<u64>>,
    written: std::collections::BTreeSet<usize>,
    failed: bool,
    ended: Option<Instant>,
}

impl Running {
    fn poll(&mut self) -> u32 {
        while let Ok(msg) = self.notices.try_recv() {
            match msg {
                Notice::Finished(false) => return CANCEL,
                Notice::Finished(true) => self.ended = Some(Instant::now()),
                Notice::Write(writer)
                    if self.current.is_none()
                        && writer.index < self.sizes.len()
                        && !self.written.contains(&writer.index) =>
                {
                    let index = writer.index;
                    self.current = Some(writer);
                    return FETCH + index as u32;
                }
                Notice::Write(_) => self.failed = true,
            }
        }
        match self.ended {
            None => WAIT,
            Some(_) if self.failed => FAILED,
            Some(_) if self.written.len() == self.sizes.len() => COPIED,
            // NSDraggingSession 结束和 NSFilePromiseProvider 的写请求可以先后到。
            // 限的是等请求的空档，不限已开始的解压时间。
            Some(when) if when.elapsed() > Duration::from_secs(15) => FAILED,
            _ => WAIT,
        }
    }
    fn chunk(&mut self, bytes: &[u8]) -> bool {
        let Some(writer) = &mut self.current else { return false };
        let size = &mut self.sizes[writer.index];
        let n = size.map_or(bytes.len(), |left| left.min(bytes.len() as u64) as usize);
        if writer.file.write_all(&bytes[..n]).is_err() {
            return false;
        }
        if let Some(left) = size {
            *left -= n as u64;
        }
        true
    }
    fn complete(&mut self, ok: bool) -> bool {
        let Some(writer) = self.current.take() else { return false };
        let ok = ok && self.sizes[writer.index].unwrap_or(0) == 0;
        self.failed |= !ok;
        if ok {
            if let Some(time) = &mut self.ended {
                *time = Instant::now();
            }
            self.written.insert(writer.index);
        }
        drop(writer.file);
        let _ = writer.answer.send(ok);
        true
    }
}

thread_local! {
    static LOCAL: std::cell::RefCell<Drag> = std::cell::RefCell::new(Drag::default());
}

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    pub(in crate::calls) fn drag_out(&self, a: &Arguments) -> Status {
        if a.get(3) != 24 || crate::cocoa::headless() {
            return Status(0);
        }
        let at = a.get(2);
        let mut header = [0u8; 24];
        if !self.memory.read(at, &mut header) {
            return Status(0);
        }
        let word = |i: usize| u32::from_le_bytes(header[i..i + 4].try_into().unwrap_or_default());
        let (op, arg, len) = (word(0), word(4), word(8) as usize);
        let ptr = u64::from(word(16)) | u64::from(word(20)) << 32;
        let Some(reply) = at.checked_add(12) else { return Status(0) };
        if !self.memory.write(reply, &0u32.to_le_bytes()) {
            return Status(0);
        }
        // 进入 AppKit、回到源之前都不拿着借用。
        let mut drag = LOCAL.take();
        let result = self.drag_out_step(&mut drag, op, arg, ptr, len);
        LOCAL.replace(drag);
        Status(u32::from(self.memory.write(reply, &result.to_le_bytes())))
    }

    fn drag_out_step(&self, drag: &mut Drag, op: u32, arg: u32, ptr: u64, len: usize) -> u32 {
        if let Some(running) = &mut drag.running {
            return match op {
                4 => {
                    let code = running.poll();
                    if matches!(code, CANCEL | COPIED | FAILED) {
                        drag.running = None;
                        outgoing::finish();
                    }
                    code
                }
                5 if len <= 65536 => u32::from(self.program_bytes(ptr, len).is_some_and(|bytes| running.chunk(&bytes))),
                6 => u32::from(running.complete(arg != 0)),
                _ => 0,
            };
        }
        match op {
            1 => {
                drag.offer = Offer::default();
                u32::from(outgoing::outside())
            }
            2 if len <= 128 << 20 && len != 0 => {
                let Some(bytes) = self.program_bytes(ptr, len) else { return 0 };
                u32::from(self.drag_format(&mut drag.offer, arg, &bytes))
            }
            3 => {
                let offer = std::mem::take(&mut drag.offer);
                let sizes = offer.names.iter().map(|(_, size)| *size).collect();
                let Some(notices) = outgoing::begin(offer) else { return 0 };
                drag.running = Some(Running {
                    notices,
                    sizes,
                    current: None,
                    written: Default::default(),
                    failed: false,
                    ended: None,
                });
                1
            }
            _ => 0,
        }
    }

    fn drag_format(&self, offer: &mut Offer, format: u32, bytes: &[u8]) -> bool {
        // 先给真实文件，否则整批虚拟文件；其余为一件物品的不同表示。
        if format == CF_HDROP {
            let paths = self.mac_paths(bytes);
            if paths.is_empty() || paths.len() > 1024 {
                return false;
            }
            offer.paths = paths;
            return true;
        }
        if self.named_format("FileGroupDescriptorW") == Some(format) {
            let Some(names) = descriptors(bytes) else { return false };
            offer.names = names;
            return true;
        }
        let kind = match format {
            CF_UNICODETEXT => pasteboard::TEXT,
            CF_DIB | CF_DIBV5 => pasteboard::TIFF,
            n if self.named_format("PNG") == Some(n) => pasteboard::PNG,
            // 微软 Rich Edit 的 CF_RTF 和 Apple NSPasteboardTypeRTF，沿用粘贴的字节边界。
            n if self.named_format(clipboard::RTF_FORMAT) == Some(n) => pasteboard::RTF,
            n if self.named_format("HTML Format") == Some(n) => pasteboard::HTML,
            _ => return false,
        };
        if offer.data.iter().any(|(k, _)| *k == kind) {
            return false;
        }
        let Some(data) = self.for_mac(kind, format, bytes, &[]) else { return false };
        offer.data.push((kind, data));
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // 微软 RegisterClipboardFormatW 和 IDataObject::GetData。与剪贴板共用注册号，
    // 同一段文字的另一种表示不能挤掉 RTF，也不能重复给。
    #[test]
    fn rtf_drag_out() -> Result<(), &'static str> {
        use crate::calls::objects::tests::{Alone, TestHost};
        let calls = Calls::<TestHost, Alone>::new(Alone, crate::pages::MacPages::without_low());
        let id = calls.named_format("Rich Text Format").ok_or("登记失败")?;
        let mut offer = Offer::default();
        let doc = br"{\rtf1\ansi{\b \u23383?}}";
        let mut data = doc.to_vec();
        data.extend(b"\0extra");
        assert!(!calls.drag_format(&mut offer, id, br"{\rtf1\bin4 x}"));
        assert!(offer.data.is_empty());
        assert!(calls.drag_format(&mut offer, id, &data));
        assert!(!calls.drag_format(&mut offer, id, &data));
        assert!(calls.drag_format(&mut offer, CF_UNICODETEXT, &base_nt::clipboard::convert::windows_text("字")));
        assert_eq!(offer.data, [(pasteboard::RTF, doc.to_vec()), (pasteboard::TEXT, "字".as_bytes().to_vec())]);
        Ok(())
    }

    // 微软「Shell Clipboard Formats」。两种位图都交 Mac 的 TIFF。
    // 前一份截断时仍能交后一份，成功后不重复交。
    #[test]
    fn one_tiff_for_both_dib_formats() {
        use crate::calls::objects::tests::{Alone, TestHost};
        use base_nt::clipboard::convert;

        let calls = Calls::<TestHost, Alone>::new(Alone, crate::pages::MacPages::without_low());
        let image = convert::Picture { width: 2, height: 1, pixels: vec![0x123456, 0xabcdef], alpha: false };
        let mut offer = Offer::default();
        let v5 = convert::to_dib_v5(&image);
        assert!(!calls.drag_format(&mut offer, CF_DIBV5, &v5[..v5.len() - 1]));
        assert!(calls.drag_format(&mut offer, CF_DIB, &convert::to_dib(&image)));
        assert!(!calls.drag_format(&mut offer, CF_DIBV5, &v5));
        assert_eq!(offer.data, [(pasteboard::TIFF, convert::to_tiff(&image))]);
    }

    fn group(names: &[&str]) -> Vec<u8> {
        let mut bytes = (names.len() as u32).to_le_bytes().to_vec();
        for name in names {
            let mut file = [0; 592];
            for (pair, unit) in file[72..].as_chunks_mut::<2>().0.iter_mut().zip(name.encode_utf16()) {
                pair.copy_from_slice(&unit.to_le_bytes());
            }
            bytes.extend(file);
        }
        bytes
    }
    #[test]
    fn names_have_indices_but_never_choose_the_destination() {
        let names = ["文档 1.txt", "二😀.png"];
        let bytes = group(&names);
        assert_eq!(descriptors(&bytes).as_deref(), Some(names.map(|s| (s.to_owned(), None)).as_slice()));
        for bad in ["", "..", "../a", "x:y", r"dir\f", "NUL.txt", &"z".repeat(260)] {
            assert_eq!(descriptors(&group(&["good", bad])), None);
        }
        assert!(descriptors(&bytes[..bytes.len() - 1]).is_none());
        let mut sized = group(&["file"]);
        sized[4] = 0x40;
        sized[68] = 1;
        sized[72] = 3;
        assert_eq!(descriptors(&sized), Some(vec![("file".into(), Some((1u64 << 32) + 3))]));
        let mut dir = group(&["folder"]);
        dir[4] = 4;
        dir[40] = 16;
        assert_eq!(descriptors(&dir), None);
    }

    #[test]
    fn cancel_and_failed_promises_are_not_copies() {
        for (done, failed, result) in [(false, false, CANCEL), (true, true, FAILED)] {
            let (tx, notices) = mpsc::channel();
            let mut r =
                Running { notices, sizes: vec![None], current: None, written: Default::default(), failed, ended: None };
            assert!(tx.send(Notice::Finished(done)).is_ok());
            assert_eq!(r.poll(), result);
        }
    }

    #[test]
    fn short_file_does_not_count_as_complete() -> std::io::Result<()> {
        let path = std::env::temp_dir().join(format!("short-{}", std::process::id()));
        let (tx, notices) = mpsc::channel();
        let mut r = Running {
            notices,
            sizes: vec![Some(5)],
            current: None,
            written: Default::default(),
            failed: false,
            ended: None,
        };
        let (answer, rx) = mpsc::channel();
        let file = std::fs::File::create_new(&path)?;
        assert!(tx.send(Notice::Write(outgoing::Writer { index: 0, file, answer })).is_ok());
        assert_eq!(r.poll(), FETCH);
        assert!(r.chunk(b"four") && r.complete(true));
        assert_eq!(rx.try_recv(), Ok(false));
        assert!(tx.send(Notice::Finished(true)).is_ok());
        assert_eq!(r.poll(), FAILED);
        std::fs::remove_file(path)
    }

    #[test]
    fn write_after_release_on_the_source_thread() -> std::io::Result<()> {
        let path = std::env::temp_dir().join(format!("virtual-{}", std::process::id()));
        let (tx, notices) = mpsc::channel();
        let mut r = Running {
            notices,
            sizes: vec![Some(8), None],
            current: None,
            written: Default::default(),
            failed: false,
            ended: None,
        };
        assert_eq!(r.poll(), WAIT);
        assert!(!r.chunk(b"early"));
        assert!(!path.exists());
        assert!(tx.send(Notice::Finished(true)).is_ok());
        assert_eq!(r.poll(), WAIT);
        for index in [1, 0] {
            let (answer, rx) = mpsc::channel();
            let file = std::fs::File::create_new(&path)?;
            assert!(tx.send(Notice::Write(outgoing::Writer { index, file, answer })).is_ok());
            assert_eq!(r.poll(), FETCH + index as u32);
            assert!(r.chunk(b"first") && r.chunk(b"second"));
            assert!(r.complete(true));
            assert_eq!(rx.try_recv(), Ok(true));
            assert_eq!(std::fs::read(&path)?, if index == 0 { &b"firstsec"[..] } else { &b"firstsecond"[..] });
            std::fs::remove_file(&path)?;
        }
        assert_eq!(r.poll(), COPIED);
        Ok(())
    }
}
