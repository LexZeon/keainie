// SPDX-License-Identifier: LGPL-2.1-or-later
//! ADR 0349，补丁 0420～0423。照 0079 同步取出自己的参数。消息本身不证明文件可信。
use super::*;
use crate::files::workspace::{self, Action};

pub(super) const MESSAGE: u32 = 0x4b4f_504e;

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    pub(super) fn workspace_request(&self, at: u64, size: u64) -> Option<()> {
        let mut header = [0; 24];
        if size != 24 || !self.memory.read(at, &mut header) || header[20..] != [0; 4] {
            return None;
        }
        let count = u32::from_le_bytes(header[..4].try_into().ok()?) as usize;
        let ptr = u64::from_le_bytes(header[8..16].try_into().ok()?);
        let action = match u32::from_le_bytes(header[16..20].try_into().ok()?) {
            1 => Action::Document,
            2 => Action::Folder,
            3 => Action::Select,
            4 => Action::Choose,
            _ => return None,
        };
        let reply = at.checked_add(4)?;
        if !(4..=128 * 260).contains(&count) || !self.memory.write(reply, &[0; 4]) {
            return None;
        }
        let bytes = self.program_bytes(ptr, count * 2)?;
        let names: Vec<_> = bytes.as_chunks::<2>().0.iter().map(|v| u16::from_le_bytes(*v)).collect();
        let mut items = Vec::new();
        for name in names.strip_suffix(&[0])?.split(|v| *v == 0) {
            // 微软「Naming Files, Paths, and Namespaces」。只收盘符绝对路径，不收设备、流和网络名。
            // 微软 SHGetPathFromIDListW：每项含结尾零最多 MAX_PATH，不能借多选的总长度。
            if name.len() >= 260 || items.len() >= 128 || (!items.is_empty() && action != Action::Select) {
                return None;
            }
            let text = String::from_utf16(name).ok()?;
            if !file_drop::windows_can_open(&text) {
                return None;
            }
            let path = clipboard::dos_path(name.iter().copied())?;
            items.push(workspace::checked(&self.drives, &path, action)?);
        }
        let result = workspace::send(action, items)?;
        self.memory.write(reply, &result.to_le_bytes()).then_some(())
    }
}

// 微软 SHGetPathFromIDListW、补丁 0421：每项连结尾零最多 MAX_PATH，整批都通过才能送。
#[test]
fn workspace_batch() -> std::io::Result<()> {
    use super::objects::tests::{Alone, TestHost};
    let calls = Calls::<TestHost, Alone>::new(Alone, crate::pages::MacPages::without_low());
    let root = std::env::temp_dir().join(format!("open-batch-{}", std::process::id()));
    let part = "a".repeat(130);
    let file = format!("{}.pdf", "b".repeat(125));
    std::fs::create_dir_all(root.join(&part))?;
    std::fs::write(root.join(&part).join(&file), b"%PDF-")?;
    std::fs::write(root.join("one.pdf"), b"%PDF-")?;
    std::fs::write(root.join("two.pdf"), b"%PDF-")?;
    std::fs::write(root.join("fake.pdf"), b"MZ")?;
    std::os::unix::fs::symlink("one.pdf", root.join("link.pdf"))?;
    calls.drives.set(b'S', root.clone());
    let request = |action, paths: &str| {
        let names: Vec<_> = paths.encode_utf16().chain([0]).collect();
        let mut header = [names.len() as u64, names.as_ptr() as u64, action];
        calls.workspace_request(header.as_mut_ptr() as u64, 24)
    };
    if std::env::var_os("KEAINIE_BASE_OPEN_TEST").is_some_and(|s| s == "1") {
        assert_eq!(request(3, "S:\\one.pdf\0S:\\two.pdf"), Some(()));
    }
    assert_eq!(request(3, "S:\\one.pdf\0S:\\link.pdf"), None);
    assert_eq!(request(1, r"S:\fake.pdf"), None);
    assert_eq!(request(1, &format!(r"S:\{part}\{file}")), None);
    std::fs::remove_dir_all(root)
}
