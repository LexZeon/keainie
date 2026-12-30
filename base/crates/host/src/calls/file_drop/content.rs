// SPDX-License-Identifier: LGPL-2.1-or-later
//! Apple NSPasteboardType、NSFilePromiseReceiver；微软「Standard Clipboard Formats」
//! 「Shell Clipboard Formats」「HTML Clipboard Format」「DROPFILES」。
//! 字节在拖放板有效时取一次。用剪贴板的 ImageIO、DIB、换行和 HTML 转换。
use super::*;
use crate::cocoa::pasteboard;
use crate::files::remains::{DropGuard, DropStamp, Ticket};
use base_nt::clipboard::{convert, CF_DIB, CF_DIBV5, CF_HDROP, CF_UNICODETEXT};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;

#[derive(Default)]
pub(crate) struct Content {
    pub text: Option<String>,
    pub url: Option<String>,
    pub rtf: Option<Vec<u8>>,
    pub html: Option<Vec<u8>>,
    pub image: Option<(bool, Vec<u8>)>,
    pub promise: bool,
    pub(super) received: Option<Arc<Folder>>,
    pub(in crate::calls::file_drop) target: OnceLock<Target>,
    offered: OnceLock<Option<Arc<paths::Plan>>>,
    picture: OnceLock<Option<Image>>,
}

struct Image {
    pixels: convert::Picture,
    png: Vec<u8>,
    folder: Option<PathBuf>,
}

impl Content {
    // Apple NSFilePromiseReceiver、微软 IDropTarget::DragEnter、DROPFILES。
    // 承诺文件已经在 C 盘，第一次回调就能打开。先记原稿，再把名字交给程序，拒收时也按这份记录清理。
    pub(crate) fn with_received(&self, folder: Folder, paths: &[PathBuf]) -> Option<Self> {
        if paths.len() != folder.files.len() || !folder.intact() {
            return None;
        }
        let image = match paths {
            [file] => folder.preview(file).map(|b| (b.starts_with(b"\x89PNG\r\n\x1a\n"), b)),
            _ => None,
        };
        if !folder.intact() {
            return None;
        }
        Some(Self {
            received: Some(Arc::new(folder)),
            image,
            text: self.text.clone(),
            url: self.url.clone(),
            rtf: self.rtf.clone(),
            html: self.html.clone(),
            target: self.target.clone(),
            ..Self::default()
        })
    }

    fn picture(&self) -> Option<&Image> {
        self.picture
            .get_or_init(|| {
                let (png, bytes) = self.image.as_ref()?;
                let (pixels, png) = pasteboard::drag_picture(bytes, *png)?;
                Some(Image { pixels, png, folder: unique() })
            })
            .as_ref()
    }

    pub(super) fn plan(&self, drives: &crate::files::Drives, paths: &[PathBuf]) -> Option<Arc<paths::Plan>> {
        if !paths.is_empty() {
            // Apple NSDraggingInfo.draggingSequenceNumber。incoming 在这一次拖放中复用同一份内容。
            // 每次照旧查盘符和挂载，不能因松手时重算，把同名换入的文件当成一次新的选择。
            // NSFilePromiseReceiver 的副本已经在 C 盘，程序在 DragEnter 就能另存换稿。
            if self.received.is_some() {
                return paths::Plan::received(drives, paths).map(Arc::new);
            }
            let now = paths::Plan::new(drives, paths).map(Arc::new);
            let first = self.offered.get_or_init(|| now.clone());
            return now.filter(|p| Some(p) == first.as_ref());
        }
        let mut plan = paths::Plan::default();
        if let Some(folder) = self.picture().and_then(|p| p.folder.as_ref()) {
            let file = folder.join("Image.png");
            if let Some(name) =
                drives.windows_path(&file).filter(|n| n.starts_with("C:\\") && paths::windows_can_open(n))
            {
                plan.names.push(name);
            }
        }
        (self.picture().is_some()
            || self.text.is_some()
            || self.url.is_some()
            || self.html.is_some()
            || self.rtf.as_ref().is_some_and(|b| !b.is_empty()))
        .then(|| Arc::new(plan))
    }

    // 对于纯图片，悬停只给出将来的文件名。松手后原子占用新目录，再写一份真实的 PNG。
    pub(super) fn save(&self) -> Option<Arc<Folder>> {
        let picture = self.picture()?;
        let folder = Folder::create(picture.folder.clone()?)?;
        folder.write_image(&picture.png)
    }

    fn formats(&self, mut give: impl FnMut(Option<u32>, &[u8]), named: impl Fn(&str) -> Option<u32>) {
        if let Some(image) = self.picture() {
            give(named("PNG"), &image.png);
            give(Some(CF_DIBV5), &convert::to_dib_v5(&image.pixels));
            give(Some(CF_DIB), &convert::to_dib(&image.pixels));
        }
        if let Some(url) = &self.url {
            give(named("UniformResourceLocatorW"), &convert::windows_text(url));
        }
        // Apple NSPasteboardTypeRTF、微软 Rich Edit 的 CF_RTF。与粘贴一样按字节交，
        // 不把 \binN 的内容当成字符串。仍给只认纯文字的目标留一份。
        if let Some(rtf) = &self.rtf {
            give(named(clipboard::RTF_FORMAT), rtf);
        }
        if let Some(text) = self.text.as_ref().or(self.url.as_ref()) {
            give(Some(CF_UNICODETEXT), &convert::windows_text(text));
        }
        if let Some(html) = &self.html {
            give(named("HTML Format"), &convert::windows_html(&String::from_utf8_lossy(html)));
        } else if let Some(url) = &self.url {
            // HTML 规范的字符引用。只有 http(s) 链接才由我们补可点的锚。
            let escaped = url.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;");
            let html = if matches!(url.split_once(':'), Some(("http" | "https", _))) {
                format!(r#"<a href="{escaped}">{escaped}</a>"#)
            } else {
                escaped
            };
            give(named("HTML Format"), &convert::windows_html(&html));
        }
    }
}

// Wine user32/clipboard.c 的 format_entry。最后一项也补齐，后面可以再添一项。
pub(super) fn entries(drop: &[u8], content: Option<&Content>, named: impl Fn(&str) -> Option<u32>) -> Vec<u8> {
    let mut out = Vec::new();
    let mut give = |format: Option<u32>, bytes: &[u8]| {
        let (Some(format), Ok(size)) = (format, u32::try_from(bytes.len())) else { return };
        if size == 0 {
            return;
        }
        out.extend(format.to_le_bytes());
        out.extend(size.to_le_bytes());
        out.extend(bytes);
        out.resize(out.len().next_multiple_of(8), 0);
    };
    give(Some(CF_HDROP), drop);
    if let Some(content) = content {
        content.formats(give, named);
    }
    out
}

// ADR 0215：只在环境本身的 TEMP 建新目录，不把系统的临时目录映射成盘。
fn unique() -> Option<PathBuf> {
    let base = crate::base_folder_from(|k| std::env::var_os(k))?.canonicalize().ok()?;
    let temp = base.join(format!("drive_c/Users/{}/AppData/Local/Temp", base_nt::start::USER));
    if temp.canonicalize().ok()? != temp {
        return None;
    }
    let mut random = [0u8; 16];
    // 安全：arc4random_buf 填自己的这 16 个字节。
    unsafe { libc::arc4random_buf(random.as_mut_ptr().cast(), random.len()) };
    Some(temp.join(format!("Drop-{:032x}", u128::from_ne_bytes(random))))
}

pub(crate) struct Folder {
    path: PathBuf,
    dir: fs::File,
    ticket: Option<Ticket>,
    files: std::collections::BTreeMap<PathBuf, (DropGuard, Option<Ticket>)>,
}

impl Folder {
    pub(crate) fn reserve() -> Option<Self> {
        Self::create(unique()?)
    }
    fn create(path: PathBuf) -> Option<Self> {
        use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
        fs::DirBuilder::new().mode(0o700).create(&path).ok()?;
        let dir =
            fs::File::options().read(true).custom_flags(libc::O_NOFOLLOW_ANY | libc::O_DIRECTORY).open(&path).ok()?;
        let ticket = dir.metadata().ok().and_then(|m| crate::files::remains::track(&path, &m));
        Some(Self { path, dir, ticket, files: Default::default() })
    }

    // 微软 IDropTarget::DragEnter、Apple open(2)、fstat(2)。图片的预定名字已交出去。
    // 建不成就只收空目录，写到一半失败也只登记自己打开的那一份。
    fn write_image(mut self, bytes: &[u8]) -> Option<Arc<Self>> {
        if !self.ours() {
            return None;
        }
        let path = self.path().join("Image.png");
        use std::os::unix::fs::OpenOptionsExt;
        let mut file =
            OpenOptions::new().create_new(true).write(true).custom_flags(libc::O_NOFOLLOW_ANY).open(&path).ok()?;
        let written = file.write_all(bytes);
        if !self.record(path, file.metadata().ok()?) || !self.intact() {
            return None;
        }
        written.ok()?;
        Some(Arc::new(self))
    }

    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    // Apple NSFilePromiseReceiver 每兑现一件就记这一件。IDropTarget::DragEnter 已能取文件名，
    // 等 Drop 才清点会把程序写回的新稿也当成原稿。重复回报不能刷新凭据。
    pub(crate) fn receive(&mut self, path: &Path) -> bool {
        let Some(meta) = self.inspect(path) else { return false };
        self.record(path.to_owned(), meta)
    }

    fn record(&mut self, path: PathBuf, meta: fs::Metadata) -> bool {
        use std::collections::btree_map::Entry;
        let Some(stamp) = DropStamp::of(&meta) else { return false };
        // Apple fstat(2)。原句柄与目录里的名字必须还是同一件，才写退出后要用的凭据。
        if self.inspect(&path).and_then(|m| DropStamp::of(&m)) != Some(stamp) {
            return false;
        }
        let Entry::Vacant(slot) = self.files.entry(path) else { return false };
        let guard = stamp.guard(slot.key());
        let ticket = self.ticket.as_ref().and_then(|_| guard.track(slot.key(), &meta));
        slot.insert((guard, ticket));
        true
    }

    // Apple stat(2)。接后面几件时前面的可能已改名、被替换，整批交出前再核对。
    pub(crate) fn intact(&self) -> bool {
        !self.files.is_empty()
            && self
                .files
                .iter()
                .all(|(path, (old, _))| self.inspect(path).and_then(|m| DropStamp::of(&m)) == Some(old.stamp))
    }

    // 真机 dragreal 的 DragEnter 就能另存。C 盘副本交出后仍要求是原目录的普通单链接文件，
    // 允许程序改稿或同名换稿。清理凭据始终是交出前的那份。
    pub(super) fn after_enter(&self) -> bool {
        !self.files.is_empty() && self.files.keys().all(|p| self.inspect(p).and_then(|m| DropStamp::of(&m)).is_some())
    }

    // Apple open(2)、fstat(2)。只从收到的原件读图。换成链接、同名新稿或读到一半变长都不交图片。
    pub(crate) fn preview(&self, path: &Path) -> Option<Vec<u8>> {
        use std::io::Read;
        use std::os::unix::fs::OpenOptionsExt;
        let old = self.files.get(path)?.0.stamp;
        if old.len > 128 << 20 {
            return None;
        }
        let file =
            fs::File::options().read(true).custom_flags(libc::O_NOFOLLOW_ANY | libc::O_NONBLOCK).open(path).ok()?;
        let unchanged = || file.metadata().is_ok_and(|m| DropStamp::of(&m) == Some(old));
        if !unchanged() {
            return None;
        }
        let mut bytes = Vec::new();
        bytes.try_reserve_exact(old.len as usize).ok()?;
        (&file).take(old.len).read_to_end(&mut bytes).ok()?;
        (bytes.len() as u64 == old.len && unchanged()).then_some(bytes)
    }

    fn inspect(&self, file: &Path) -> Option<fs::Metadata> {
        if !self.ours() || file.parent()? != self.path() || file.canonicalize().ok()? != file {
            return None;
        }
        file.symlink_metadata().ok()
    }

    // 打开目录留着，名字被挪走或换成另一个目录时不跟着删。
    fn ours(&self) -> bool {
        use std::os::unix::fs::MetadataExt;
        let (Ok(here), Ok(old)) = (self.path.symlink_metadata(), self.dir.metadata()) else { return false };
        here.is_dir()
            && (here.dev(), here.ino()) == (old.dev(), old.ino())
            && self.path.canonicalize().ok().as_ref() == Some(&self.path)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        if !self.ours() {
            return;
        }
        // Apple unlinkat(2)、rmdir(2)。取消、未接齐也只收自己登记过的原稿，目录非空就留着。
        for (path, (old, _)) in &self.files {
            old.discard(&self.dir, path);
        }
        crate::files::remains::remove_empty_drop(&self.path, &self.dir);
    }
}

// DragFinish 只释放 HDROP，不表示程序已读完文件。成功交付的留到收件进程退出。
static KEPT: Mutex<Vec<Arc<Folder>>> = Mutex::new(Vec::new());
pub(super) fn keep(folder: Arc<Folder>) {
    KEPT.lock().unwrap_or_else(PoisonError::into_inner).push(folder);
}
#[cfg(target_arch = "x86_64")]
pub(crate) fn finish() {
    let all = std::mem::take(&mut *KEPT.lock().unwrap_or_else(PoisonError::into_inner));
    drop(all);
}

#[cfg(test)]
mod tests {
    use super::*;

    // Apple link(2)、stat(2)，ADR 0353。给两批一样的文件，一批正常放开，
    // 另一批在独立进程里留着凭据退出，等原主走了再收。两条路应当留下同样的名字。
    #[test]
    fn drop_cleanup_agrees_after_exit() -> Result<(), Box<dyn std::error::Error>> {
        const CHILD: &str = "KEAINIE_TEST_DROP_CLEANUP";
        let temp = std::env::temp_dir().canonicalize()?;
        let child = std::env::var_os(CHILD);
        let home =
            child.as_ref().map(PathBuf::from).unwrap_or_else(|| temp.join(format!("drop-pair-{}", std::process::id())));
        let parent = home.join(format!("drive_c/Users/{}/AppData/Local/Temp", base_nt::start::USER));
        let dirs = [1, 2].map(|i| parent.join(format!("Drop-{i:032x}")));
        let clean = parent.join(format!("Drop-{:032x}", 3));
        if child.is_some() {
            for (i, root) in dirs.iter().enumerate() {
                let mut dir = Folder::create(root.clone()).ok_or("没建成临时目录")?;
                let files = ["原件", "已有别名", "后来加名", "改写", "换入"].map(|s| root.join(s));
                for file in &files {
                    fs::write(file, b"ours")?;
                }
                fs::hard_link(&files[1], root.join("甲"))?;
                let mut received = Vec::new();
                for (index, file) in files.iter().enumerate() {
                    let accepted = dir.receive(file);
                    assert_eq!(accepted, index != 1);
                    if accepted {
                        received.push(file.clone());
                    }
                }
                let item = Content::default().with_received(dir, &received).ok_or("没收到原件")?;
                fs::hard_link(&files[2], root.join("乙"))?;
                fs::write(&files[3], b"edited")?;
                fs::write(root.join("新稿"), b"mine")?;
                fs::rename(root.join("新稿"), &files[4])?;
                if i == 1 {
                    std::mem::forget(item);
                }
            }
            // 另留一批完全没动的。原主还在时不动，退出后文件和空目录都要收走。
            let mut dir = Folder::create(clean.clone()).ok_or("没建成临时目录")?;
            let file = clean.join("原件");
            fs::write(&file, b"ours")?;
            assert!(dir.receive(&file));
            std::mem::forget(dir);
            crate::files::remains::sweep(&home);
            return Ok(());
        }
        fs::create_dir(&home)?;
        fs::create_dir_all(&parent)?;
        let status = std::process::Command::new(std::env::current_exe()?)
            .args(["--exact", "calls::file_drop::content::tests::drop_cleanup_agrees_after_exit"])
            .env(CHILD, &home)
            .env("KEAINIE_BASE_HOME", &home)
            .status()?;
        assert!(status.success());
        assert!(!dirs[0].join("原件").try_exists()?);
        assert!(dirs[1].join("原件").is_file() && clean.join("原件").is_file());
        crate::files::remains::sweep(&home);
        assert!(!clean.try_exists()?);
        assert!(fs::read_dir(home.join("pending-1"))?.next().is_none());
        crate::files::remains::sweep(&home);
        let kept = dirs.each_ref().map(|dir| dir.join("已有别名").is_file());
        for dir in &dirs {
            assert!(!dir.join("原件").try_exists()?);
            for name in ["甲", "乙", "后来加名"] {
                assert_eq!(fs::read(dir.join(name))?, b"ours");
            }
            assert_eq!(fs::read(dir.join("改写"))?, b"edited");
            assert_eq!(fs::read(dir.join("换入"))?, b"mine");
        }
        fs::remove_dir_all(home)?;
        assert_eq!(kept, [true, true]);
        Ok(())
    }

    // 真机 dragreal 的 thread/ole 和 thread/refuse：DragEnter 就能取两项，
    // 即使后来拒收。按这个次序在回调里保存，另一个文件不碰。
    fn save_during_enter(accept: bool) -> Result<(), Box<dyn std::error::Error>> {
        let temp = std::env::temp_dir().canonicalize()?;
        let root = temp.join(format!("enter-{}-{accept}", std::process::id()));
        let mut dir = Folder::create(root.clone()).ok_or("没建成临时目录")?;
        let files = [root.join("图.png"), root.join("second.txt")];
        for path in &files {
            fs::write(path, b"original")?;
        }
        let drives = crate::files::Drives::default();
        drives.set(b'C', temp);
        let waiting = Content { promise: true, ..Default::default() };
        assert!(files.iter().all(|file| dir.receive(file)));
        let item = waiting.with_received(dir, &files).ok_or("没收到原件")?;
        let plan = item.plan(&drives, &files).ok_or("没生成文件表")?;
        assert_eq!(plan.names.len(), 2);
        let added = root.join("另存.txt");
        fs::write(&files[0], b"edited")?;
        fs::write(&added, b"new")?;
        let held = if accept {
            assert!(plan.commit(&drives));
            item.received.clone()
        } else {
            None
        };
        drop(item);
        if accept {
            assert_eq!(fs::read(&files[1])?, b"original");
        }
        drop(held);
        let kept = (fs::read(&files[0]).ok(), fs::read(&added).ok(), files[1].exists());
        if root.exists() {
            fs::remove_dir_all(root)?;
        }
        assert_eq!(kept, (Some(b"edited".to_vec()), Some(b"new".to_vec()), false));
        Ok(())
    }

    // 微软 IDropTarget::DragEnter、DROPFILES。收到文件表就能保存，不必等到 Drop。
    // 用已经映射的盘模拟回调期间的改写、另存和同名换稿。
    fn early_save(accept: bool) -> Result<(), Box<dyn std::error::Error>> {
        let root = std::env::temp_dir().canonicalize()?.join(format!("early-{accept}-{}", std::process::id()));
        let mut folder = Folder::create(root.clone()).ok_or("建临时夹失败")?;
        let batch = [root.join("原稿.txt"), root.join("换稿.txt"), root.join("未动.txt")];
        for file in &batch {
            fs::write(file, b"ours")?;
            assert!(folder.receive(file));
        }
        let side = root.join("旁边.txt");
        fs::write(&side, b"side")?;
        let waiting = Content { promise: true, ..Content::default() };
        let received = waiting.with_received(folder, &batch).ok_or("未收到文件")?;
        let drives = crate::files::Drives::default();
        drives.set(b'C', root.clone());
        let plan = received.plan(&drives, &batch).ok_or("没有文件表")?;
        let copy = root.join("另存.txt");
        fs::write(&batch[0], b"edited")?;
        fs::write(&copy, b"copy")?;
        fs::write(root.join("tmp"), b"new")?;
        fs::rename(root.join("tmp"), &batch[1])?;
        if accept {
            assert!(plan.commit(&drives));
            assert!(received.received.as_ref().is_some_and(|f| !f.intact() && f.after_enter()));
        }
        drop(received);
        let kept = [&batch[0], &batch[1], &copy, &side, &batch[2]].map(|p| fs::read(p).ok());
        if root.exists() {
            fs::remove_dir_all(root)?;
        }
        assert_eq!(
            kept.each_ref().map(|v| v.as_deref()),
            [Some(&b"edited"[..]), Some(b"new"), Some(b"copy"), Some(b"side"), None]
        );
        Ok(())
    }

    #[test]
    fn promise_enter_accept() -> Result<(), Box<dyn std::error::Error>> {
        save_during_enter(true)
    }

    #[test]
    fn promise_enter_refuse() -> Result<(), Box<dyn std::error::Error>> {
        save_during_enter(false)
    }

    // Apple rename(2)、NSFilePromiseReceiver。只交出一件，收件时又有人换了同名文件。
    #[test]
    fn promise_keeps_unlisted_and_replaced_files() -> Result<(), Box<dyn std::error::Error>> {
        let root = std::env::temp_dir().canonicalize()?.join(format!("receipt-{}", std::process::id()));
        let mut dir = Folder::create(root.clone()).ok_or("没建成临时目录")?;
        let path = root.join("图.png");
        let extra = root.join("附注.txt");
        fs::write(&path, b"ours")?;
        fs::write(&extra, b"extra")?;
        let waiting = Content { promise: true, ..Default::default() };
        assert!(dir.receive(&path));
        let item = waiting.with_received(dir, std::slice::from_ref(&path)).ok_or("没收到原件")?;
        let new = root.join("new");
        fs::write(&new, b"mine")?;
        fs::rename(new, &path)?;
        drop(item);
        assert_eq!(fs::read(path)?, b"mine");
        assert_eq!(fs::read(extra)?, b"extra");
        fs::remove_dir_all(root)?;
        Ok(())
    }

    // Apple NSFilePromiseReceiver 按件回报。模拟接齐、没接齐以及 OLE 在 Drop 之前改稿。
    #[test]
    fn promise_cleanup_only_received() -> std::io::Result<()> {
        let root = std::env::temp_dir().canonicalize()?.join(format!("drop-extra-{}", std::process::id()));
        let mut dir = Folder::create(root.clone()).ok_or(std::io::ErrorKind::AlreadyExists)?;
        let file = root.join("收到.png");
        let other = root.join("另存.png");
        fs::write(&file, b"ours")?;
        assert!(dir.receive(&file));
        fs::write(&other, b"mine")?;
        drop(dir);
        let kept = fs::read(other).ok();
        assert!(!file.exists());
        if root.exists() {
            fs::remove_dir_all(root)?;
        }
        assert_eq!(kept.as_deref(), Some(&b"mine"[..]));
        Ok(())
    }

    #[test]
    fn promise_cleanup_partial() -> std::io::Result<()> {
        let root = std::env::temp_dir().canonicalize()?.join(format!("drop-partial-{}", std::process::id()));
        let mut dir = Folder::create(root.clone()).ok_or(std::io::ErrorKind::AlreadyExists)?;
        let file = root.join("收到.png");
        let other = root.join("工程/新稿");
        fs::write(&file, b"ours")?;
        assert!(dir.receive(&file));
        fs::create_dir(root.join("工程"))?;
        fs::write(&other, b"mine")?;
        drop(dir);
        let kept = fs::read(other).ok();
        assert!(!file.exists());
        if root.exists() {
            fs::remove_dir_all(root)?;
        }
        assert_eq!(kept.as_deref(), Some(&b"mine"[..]));
        Ok(())
    }

    #[test]
    fn promise_cleanup_early_edit() -> std::io::Result<()> {
        let root = std::env::temp_dir().canonicalize()?.join(format!("drop-early-{}", std::process::id()));
        let mut dir = Folder::create(root.clone()).ok_or(std::io::ErrorKind::AlreadyExists)?;
        let file = root.join("收到.png");
        fs::write(&file, b"ours")?;
        assert!(dir.receive(&file));
        fs::write(&file, b"edited")?;
        assert!(!dir.intact());
        drop(dir);
        let kept = fs::read(file).ok();
        if root.exists() {
            fs::remove_dir_all(root)?;
        }
        assert_eq!(kept.as_deref(), Some(&b"edited"[..]));
        Ok(())
    }

    // Apple rename(2)、link(2)。换稿、重报、加了硬链接都不能更新清理凭据。
    #[test]
    fn promise_cleanup_replaced_and_linked() -> std::io::Result<()> {
        let root = std::env::temp_dir().canonicalize()?.join(format!("drop-replace-{}", std::process::id()));
        let mut dir = Folder::create(root.clone()).ok_or(std::io::ErrorKind::AlreadyExists)?;
        let first = root.join("一.png");
        let second = root.join("二.png");
        fs::write(&first, b"one")?;
        fs::write(&second, b"two")?;
        assert!(dir.receive(&first) && dir.receive(&second));
        assert!(dir.intact());
        assert_eq!(dir.preview(&first).as_deref(), Some(&b"one"[..]));
        fs::rename(&first, root.join("原件"))?;
        fs::write(&first, b"new")?;
        assert!(!dir.receive(&first));
        assert!(!dir.intact() && dir.preview(&first).is_none());
        fs::hard_link(&second, root.join("副本"))?;
        assert!(!dir.receive(&root.join("副本")));
        assert!(dir.preview(&second).is_none());
        drop(dir);
        assert_eq!(fs::read(first)?, b"new");
        assert_eq!(fs::read(second)?, b"two");
        assert_eq!(fs::read(root.join("原件"))?, b"one");
        fs::remove_dir_all(root)
    }

    // Apple rename(2)。已移动的整个临时目录和后来同名的新目录都留着。
    #[test]
    fn promise_cleanup_moved_directory() -> std::io::Result<()> {
        let root = std::env::temp_dir().canonicalize()?.join(format!("drop-move-{}", std::process::id()));
        let path = root.join("原处");
        fs::create_dir(&root)?;
        let mut dir = Folder::create(path.clone()).ok_or(std::io::ErrorKind::AlreadyExists)?;
        let file = path.join("一");
        fs::write(&file, b"ours")?;
        assert!(dir.receive(&file));
        fs::rename(&path, root.join("已移走"))?;
        fs::create_dir(&path)?;
        fs::write(&file, b"mine")?;
        assert!(!dir.intact());
        drop(dir);
        assert_eq!(fs::read(root.join("已移走/一"))?, b"ours");
        assert_eq!(fs::read(file)?, b"mine");
        fs::remove_dir_all(root)
    }

    #[test]
    fn promise_edit_before_drop() -> Result<(), Box<dyn std::error::Error>> {
        early_save(true)
    }

    #[test]
    fn promise_edit_before_refusal() -> Result<(), Box<dyn std::error::Error>> {
        early_save(false)
    }

    // 微软 SetFileTime。存盘后把末次写入时间设回去，不能当作从没改过。
    #[test]
    fn first_hour_save_with_original_time() -> std::io::Result<()> {
        let root = std::env::temp_dir().canonicalize()?.join(format!("drop-time-{}", std::process::id()));
        let mut dir = Folder::create(root.clone()).ok_or(std::io::ErrorKind::AlreadyExists)?;
        let file = root.join("图.png");
        fs::write(&file, b"ours")?;
        let old = file.metadata()?.modified()?;
        assert!(dir.receive(&file));
        std::thread::sleep(std::time::Duration::from_millis(10));
        fs::write(&file, b"mine")?;
        fs::File::options().write(true).open(&file)?.set_modified(old)?;
        assert!(!dir.intact());
        assert!(dir.preview(&file).is_none());
        drop(dir);
        let kept = fs::read(&file)?;
        fs::remove_dir_all(root)?;
        assert_eq!(kept, b"mine");
        Ok(())
    }

    // Apple NSPasteboardTypeRTF、微软 IDataObject::GetData。只拖富文本时没有文件名和盘符。
    #[test]
    fn rtf_drag_in() -> Result<(), &'static str> {
        let rtf = br"{\rtf1\ansi{\b \u23383?}}";
        let item = Content { rtf: Some(rtf.to_vec()), ..Default::default() };
        let plan = item.plan(&crate::files::Drives::default(), &[]).ok_or("不收单独的 RTF")?;
        assert!(plan.names.is_empty());
        let bytes = entries(&[], Some(&item), |name| (name == "Rich Text Format").then_some(50123));
        assert_eq!(bytes.get(..4), Some(50123u32.to_le_bytes().as_slice()));
        assert_eq!(bytes.get(4..8), Some((rtf.len() as u32).to_le_bytes().as_slice()));
        assert_eq!(bytes.get(8..8 + rtf.len()), Some(rtf.as_slice()));
        assert_eq!(bytes.len(), (8 + rtf.len()).next_multiple_of(8));
        assert!(bytes[8 + rtf.len()..].iter().all(|&b| b == 0));
        assert!(entries(&[], Some(&item), |_| None).is_empty());
        let empty = Content { rtf: Some(Vec::new()), ..Default::default() };
        assert!(empty.plan(&crate::files::Drives::default(), &[]).is_none());
        assert!(entries(&[], Some(&empty), |_| Some(50123)).is_empty());
        Ok(())
    }

    #[test]
    fn all_formats_share_pixels_and_unicode() -> Result<(), String> {
        let img = convert::Picture { width: 2, height: 1, alpha: true, pixels: vec![0xffff0000, 0x8000ff00] };
        let item = Content {
            text: Some("图\n😀".into()),
            rtf: Some(b"{\\rtf1{\\pict\\bin2 \0}}}".to_vec()),
            url: Some("https://example.org/?a&b".into()),
            image: Some((false, convert::to_tiff(&img))),
            ..Content::default()
        };
        let list = convert::to_drop(&[r"C:\图.png".into()]);
        let bytes = entries(&list, Some(&item), |name| match name {
            "PNG" => Some(50000),
            "UniformResourceLocatorW" => Some(50001),
            "HTML Format" => Some(50002),
            "Rich Text Format" => Some(50003),
            _ => None,
        });
        let mut rest = bytes.as_slice();
        for id in [CF_HDROP, 50000, CF_DIBV5, CF_DIB, 50001, 50003, CF_UNICODETEXT, 50002] {
            assert_eq!(rest.get(..4), Some(id.to_le_bytes().as_slice()));
            let len = u32::from_le_bytes(rest[4..8].try_into().map_err(|_| "缺长度")?) as usize;
            let bytes = &rest[8..8 + len];
            match id {
                CF_HDROP => assert_eq!(bytes, list),
                50000 => {
                    assert_eq!(pasteboard::picture(bytes), Some(img.clone()));
                    let (_, copy) = pasteboard::drag_picture(bytes, true).ok_or("缺 PNG")?;
                    assert_eq!(copy, bytes);
                }
                CF_DIBV5 => assert_eq!(bytes, convert::to_dib_v5(&img)),
                CF_DIB => assert_eq!(bytes, convert::to_dib(&img)),
                50003 => assert_eq!(Some(bytes), item.rtf.as_deref()),
                50001 => assert_eq!(convert::mac_text(bytes), "https://example.org/?a&b"),
                CF_UNICODETEXT => assert_eq!(convert::mac_text(bytes), "图\n😀"),
                _ => assert!(convert::mac_html(bytes).contains("?a&amp;b")),
            }
            rest = &rest[(8 + len).next_multiple_of(8)..];
        }
        assert!(rest.is_empty());
        Ok(())
    }

    // Apple NSDraggingInfo.draggingSequenceNumber。同一次拖入，悬停后不能改交同名的新文件。
    #[test]
    fn drop_over_and_release_keep_the_first_selection() -> std::io::Result<()> {
        let root = std::env::temp_dir().canonicalize()?.join(format!("drop-over-{}", std::process::id()));
        fs::create_dir(&root)?;
        let drives = crate::files::Drives::default();
        drives.set(b'S', root.clone());
        let paths = [root.join("一"), root.join("二")];
        for file in &paths {
            fs::write(file, [])?;
        }
        let item = Content::default();
        let ask = || item.plan(&drives, &paths).is_some();
        let enter = ask();
        fs::write(&paths[1], b"edit")?;
        let over = ask();
        fs::rename(&paths[1], root.join("旧"))?;
        fs::write(&paths[1], b"other")?;
        let release = ask();
        let fresh = Content::default().plan(&drives, &paths).is_some();
        fs::remove_dir_all(root)?;
        assert_eq!((enter, over, release, fresh), (true, true, false, true));
        Ok(())
    }

    // Apple fstat(2)、link(2)。模拟纯图片写完、按句柄登记前已有第二个名字。
    #[test]
    fn temporary_image_linked_before_record() -> std::io::Result<()> {
        let root = std::env::temp_dir().canonicalize()?.join(format!("drop-linked-{}", std::process::id()));
        let mut dir = Folder::create(root.clone()).ok_or(std::io::ErrorKind::AlreadyExists)?;
        let path = root.join("Image.png");
        let mut file = fs::File::create_new(&path)?;
        file.write_all(b"ours")?;
        let other = root.join("另存.png");
        fs::hard_link(&path, &other)?;
        assert!(!dir.record(path.clone(), file.metadata()?));
        assert!(!dir.intact() && dir.preview(&path).is_none());
        drop(dir);
        assert_eq!(fs::read(path)?, b"ours");
        assert_eq!(fs::read(other)?, b"ours");
        fs::remove_dir_all(root)
    }

    // Apple open(2) 的 O_EXCL。悬停已经报过这个名字，别人先写进去的不能当作失败的半份收走。
    #[test]
    fn image_name_taken_before_write() -> Result<(), Box<dyn std::error::Error>> {
        let root = std::env::temp_dir().canonicalize()?.join(format!("taken-{}", std::process::id()));
        let folder = Folder::create(root.clone()).ok_or("建临时夹失败")?;
        let path = root.join("Image.png");
        fs::write(&path, b"mine")?;
        assert!(folder.write_image(b"ours").is_none());
        let kept = fs::read(path).ok();
        if root.exists() {
            fs::remove_dir_all(root)?;
        }
        assert_eq!(kept.as_deref(), Some(&b"mine"[..]));
        Ok(())
    }

    #[test]
    fn temporary_image_waits_for_release() -> std::io::Result<()> {
        let root = std::env::temp_dir().canonicalize()?.join(format!("drop-test-{}", std::process::id()));
        let item = Content::default();
        let image = Image {
            pixels: convert::Picture { width: 1, height: 1, alpha: false, pixels: vec![0xffabcdef] },
            png: b"test".to_vec(),
            folder: Some(root.clone()),
        };
        assert!(item.picture.set(Some(image)).is_ok());
        let drives = crate::files::Drives::default();
        drives.set(b'C', root.parent().ok_or(std::io::ErrorKind::NotFound)?.to_owned());
        let plan = item.plan(&drives, &[]).ok_or(std::io::ErrorKind::InvalidData)?;
        assert!(plan.names[0].ends_with(r"\Image.png"));
        assert!(!root.exists());
        let folder = item.save().ok_or(std::io::ErrorKind::NotFound)?;
        assert_eq!(std::fs::read(root.join("Image.png"))?, b"test");
        assert!(item.save().is_none());
        assert!(folder.inspect(&root.join("../else")).is_none());
        assert!(folder.intact());
        drop(folder);
        assert!(!root.exists());
        Ok(())
    }

    /// 拖进老软件、改完按「保存」，存回的就是这个临时夹：程序退出时改过的、新添的都得留着。
    #[test]
    fn what_the_program_saved_here_is_kept() -> std::io::Result<()> {
        let root = std::env::temp_dir().canonicalize()?.join(format!("kept-{}", std::process::id()));
        let there = |name: &str| root.join(name);
        for (touched, left) in [(None, 0), (Some("Image.png"), 1), (Some("Mine.png"), 1)] {
            let mut dir = Folder::create(root.clone()).ok_or(std::io::ErrorKind::AlreadyExists)?;
            fs::write(there("Image.png"), b"ours")?;
            assert!(dir.receive(&there("Image.png")));
            if let Some(name) = touched {
                fs::write(there(name), b"edited")?;
            }
            drop(dir);
            assert_eq!(fs::read_dir(&root).map_or(0, Iterator::count), left);
            if let Some(name) = touched {
                assert_eq!(fs::read(there(name))?, b"edited");
                fs::remove_dir_all(&root)?;
            }
            assert!(!root.exists());
        }
        Ok(())
    }

    // Apple rename(2)。登记后换同名文件，或把整个收件目录移走，既不能读错预览，也不能删到新目录。
    #[test]
    fn promise_replaced_before_preview_or_cleanup() -> Result<(), Box<dyn std::error::Error>> {
        let root = std::env::temp_dir().canonicalize()?.join(format!("moved-drop-{}", std::process::id()));
        fs::create_dir(&root)?;
        let path = root.join("in");
        let mut folder = Folder::create(path.clone()).ok_or("建临时夹失败")?;
        let file = path.join("a");
        fs::write(&file, b"ours")?;
        assert!(folder.receive(&file));
        fs::rename(&file, path.join("old"))?;
        fs::write(&file, b"mine")?;
        assert!(folder.preview(&file).is_none());
        assert!(!folder.receive(&file));
        assert!(Content::default().with_received(folder, std::slice::from_ref(&file)).is_none());
        assert_eq!(fs::read(&file)?, b"mine");
        let path = root.join("second");
        let mut other = Folder::create(path.clone()).ok_or("建临时夹失败")?;
        let next = path.join("a");
        fs::write(&next, b"ours")?;
        assert!(other.receive(&next));
        let content = Content::default().with_received(other, std::slice::from_ref(&next)).ok_or("登记失败")?;
        let file = next;
        fs::rename(&path, root.join("moved"))?;
        fs::create_dir(&path)?;
        fs::write(&file, b"new")?;
        drop(content);
        assert_eq!(fs::read(&file)?, b"new");
        assert_eq!(fs::read(root.join("moved/a"))?, b"ours");
        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn promise_requires_a_complete_file_in_its_own_directory() -> std::io::Result<()> {
        let root = std::env::temp_dir().canonicalize()?.join(format!("promise-{}", std::process::id()));
        let mut dir = Folder::create(root.clone()).ok_or(std::io::ErrorKind::NotFound)?;
        let path = root.join("一.tiff");
        let link = root.join("link");
        let image = convert::Picture { width: 1, height: 1, pixels: vec![0x8000ff00], alpha: true };
        let bytes = convert::to_tiff(&image);
        fs::write(&path, &bytes)?;
        std::os::unix::fs::symlink(&path, &link)?;
        assert!(dir.receive(&path));
        assert!(!dir.receive(&link));
        assert!(!dir.receive(&root));
        assert!(!dir.receive(&root.join("missing")));
        let waiting = Content {
            promise: true,
            rtf: Some(br"{\rtf1 link}".to_vec()),
            url: Some("https://example.org/".into()),
            ..Default::default()
        };
        let delivered =
            waiting.with_received(dir, std::slice::from_ref(&path)).ok_or(std::io::ErrorKind::InvalidData)?;
        let drives = crate::files::Drives::default();
        drives.set(b'C', root.parent().ok_or(std::io::ErrorKind::NotFound)?.to_owned());
        let plan = delivered.plan(&drives, std::slice::from_ref(&path)).ok_or(std::io::ErrorKind::InvalidData)?;
        assert!(plan.names[0].ends_with(r"\一.tiff"));
        assert_eq!(delivered.picture().map(|i| &i.pixels), Some(&image));
        assert_eq!(delivered.url, waiting.url);
        assert_eq!(delivered.rtf, waiting.rtf);
        drop(delivered);
        assert!(!path.exists() && link.is_symlink());
        fs::remove_file(link)?;
        fs::remove_dir(root)?;
        Ok(())
    }

    #[test]
    fn bare_url_and_plain_text_do_not_make_files() {
        let drives = crate::files::Drives::default();
        for item in [
            Content { url: Some("https://example.org".into()), ..Content::default() },
            Content { text: Some("段落".into()), ..Content::default() },
        ] {
            assert!(item.plan(&drives, &[]).is_some_and(|p| p.names.is_empty()));
            let mut names = vec![];
            item.formats(|id, _| names.push(id), |_| None);
            assert!(names.contains(&Some(CF_UNICODETEXT)));
        }
        assert!(Content::default().plan(&drives, &[]).is_none());
    }
}
