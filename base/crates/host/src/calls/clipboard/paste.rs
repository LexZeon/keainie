// SPDX-License-Identifier: LGPL-2.1-or-later
//! Apple NSPasteboard.changeCount、NSPasteboard.AccessBehavior。只在用户按粘贴时
//! 留住这一回有用的格式；轮询只问编号和类型。图等程序选定 Windows 格式才解码。
use super::*;

#[derive(Default)]
pub(super) struct Paste {
    pub(super) text: Option<String>,
    pub(super) data: Vec<(String, Vec<u8>)>,
    pub(super) files: Vec<PathBuf>,
}

static LAST: Mutex<Option<(i64, Arc<Paste>)>> = Mutex::new(None);

pub(crate) fn forget() {
    *LAST.lock().unwrap_or_else(PoisonError::into_inner) = None;
}

// NSPasteboard.changeCount 随所有权变更递增。落后的一次轮询不能清掉刚按粘贴留下的新内容。
pub(super) fn discard_older_than(count: i64) {
    let mut last = LAST.lock().unwrap_or_else(PoisonError::into_inner);
    if last.as_ref().is_some_and(|(n, _)| *n < count) {
        *last = None;
    }
}

pub(super) fn at(count: i64) -> Option<Arc<Paste>> {
    let last = LAST.lock().unwrap_or_else(PoisonError::into_inner);
    last.as_ref().filter(|(n, _)| *n == count).map(|(_, p)| Arc::clone(p))
}

impl ReadAs {
    fn kind(&self) -> Option<&str> {
        match self {
            Self::Raw(k) | Self::Dib(k) | Self::DibV5(k) => Some(k),
            Self::Html => Some(pasteboard::HTML),
            Self::Rtf => Some(pasteboard::RTF),
            Self::Png => Some(pasteboard::PNG),
            Self::TiffAsPng => Some(pasteboard::TIFF),
            _ => None,
        }
    }
}

impl Paste {
    fn add(&mut self, from: &ReadAs) {
        match from {
            ReadAs::Files => self.files = pasteboard::files(),
            ReadAs::Text => self.text = pasteboard::text(),
            _ => {
                let Some(kind) = from.kind() else { return };
                if self.data.iter().any(|(k, _)| k == kind) {
                    return;
                }
                if let Some(bytes) = pasteboard::data(kind).filter(|b| !b.is_empty()) {
                    self.data.push((kind.into(), bytes));
                }
            }
        }
    }

    pub(super) fn one(from: &ReadAs) -> Self {
        let mut paste = Self::default();
        paste.add(from);
        paste
    }

    pub(super) fn windows(&self, from: &ReadAs, drives: &crate::files::Drives) -> Option<Vec<u8>> {
        let data = || {
            let kind = from.kind()?;
            self.data.iter().find(|(k, _)| k == kind).map(|(_, v)| v.as_slice())
        };
        match from {
            ReadAs::Raw(_) | ReadAs::Rtf | ReadAs::Png => Some(data()?.to_vec()),
            ReadAs::TiffAsPng => pasteboard::as_png(data()?),
            ReadAs::Made(_) => None,
            ReadAs::Text => Some(convert::windows_text(self.text.as_deref()?)),
            ReadAs::Html => Some(convert::windows_html(&String::from_utf8_lossy(data()?))),
            ReadAs::Dib(_) => Some(convert::to_dib(&pasteboard::picture(data()?)?)),
            ReadAs::DibV5(_) => Some(convert::to_dib_v5(&pasteboard::picture(data()?)?)),
            ReadAs::Files => {
                // 真机 Drives/added_type、win_removed_inside。访达复制后盘符可能已经改了。
                // 反查和顺查能同时命中上一秒的旧盘，整批换名字前先查一次盘符表。
                drives.refresh_drives();
                // 文档「DROPFILES」：不要少交一项，也不因后台索取格式而共享文件所在的目录。
                let names: Vec<_> = self
                    .files
                    .iter()
                    .map(|path| {
                        // 微软「Naming Files, Paths, and Namespaces」：反斜杠是分隔符。
                        // Mac 文件名里的反斜杠在换盘符前拦下，免得指到另一个文件。不能无损转成字的也不交。
                        if path.to_str()?.contains('\\') {
                            return None;
                        }
                        let name = drives.windows_path(path).filter(|p| windows_can_open(p))?;
                        // ADR 0353。同名挂载可能挡住访达选的目录。只核对已有盘符，不给粘贴建盘。
                        // 用文件系统认得的路径核对，给程序的名字保留原来的 Unicode 拼法。
                        crate::calls::file_drop::paths::reaches(drives, &name, &path.canonicalize().ok()?)?;
                        Some(name)
                    })
                    .collect::<Option<_>>()?;
                (!names.is_empty()).then(|| convert::to_drop(&names))
            }
        }
    }
}

pub(crate) fn remember() {
    forget();
    let Some((count, kinds)) = pasteboard::contents() else { return };
    let (formats, by) = formats_of(&kinds);
    // 自己放的原样格式可能是等 WM_RENDERFORMAT 的承诺，不要在主线程先把所有格式都要来。
    if by != By::Mac {
        return;
    }
    let mut paste = Paste::default();
    for (_, from) in formats {
        paste.add(&from);
    }
    if pasteboard::change_count() == Some(count) {
        *LAST.lock().unwrap_or_else(PoisonError::into_inner) = Some((count, Arc::new(paste)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // 真机 Drives/win_removed_inside、ADR 0372。文件还在，盘符却撤了、换了或改了字母。
    // 留住的是访达交的路径。第二项不能交时，第一项也不能单独交。
    #[test]
    fn pasted_files_follow_drive_changes() -> Result<(), Box<dyn std::error::Error>> {
        use std::fs;
        use std::os::unix::fs::symlink;

        let root = std::env::temp_dir().canonicalize()?.join(format!("paste-drives-{}", std::process::id()));
        let links = root.join("dosdevices");
        let fixed = root.join("drive_c");
        let picked = root.join("原件");
        let other = root.join("别处");
        for folder in [&links, &fixed, &picked, &other] {
            fs::create_dir_all(folder)?;
        }
        fs::write(fixed.join("一"), b"first")?;
        fs::write(picked.join("二"), b"picked")?;
        fs::write(other.join("二"), b"other")?;
        let paste = Paste { files: vec![fixed.join("一"), picked.join("二")], ..Default::default() };
        let drives = crate::files::Drives::default();
        let read = || paste.windows(&ReadAs::Files, &drives);
        let expected = |drive| Some(convert::to_drop(&[r"C:\一".into(), format!(r"{drive}:\二")]));
        let s = links.join("s:");
        symlink(&picked, &s)?;
        drives.give(fixed, links.clone());
        assert_eq!(read(), expected('S'));
        // Apple futimens(2)。即使同一目录恢复了原修改时间，撤销、转挂也得马上看到。
        let dir = fs::File::open(&links)?;
        let before = dir.metadata()?.modified()?;
        fs::remove_file(&s)?;
        dir.set_modified(before)?;
        let removed = read();
        symlink(&other, &s)?;
        dir.set_modified(before)?;
        let swapped = read();
        symlink(&picked, links.join("t:"))?;
        dir.set_modified(before)?;
        let moved = read();
        let count = fs::read_dir(&links)?.count();
        fs::remove_dir_all(root)?;
        assert_eq!((removed.is_some(), swapped.is_some(), moved == expected('T'), count), (false, false, true, 2));
        Ok(())
    }

    // ADR 0353、DROPFILES。一次粘贴的所有名字都得回到选择的文件。
    #[test]
    fn fourth_paste_batch() -> Result<(), Box<dyn std::error::Error>> {
        let root = std::env::temp_dir().canonicalize()?.join(format!("paste-batch-{}", std::process::id()));
        let folder = root.join("c/文稿");
        let other = root.join("别处");
        std::fs::create_dir_all(&folder)?;
        std::fs::create_dir(&other)?;
        let first = "第一张😀.png";
        let second = "第二张e\u{301}.png";
        let files = vec![root.join("c").join(first), folder.join(second)];
        for file in &files {
            std::fs::write(file, b"picked")?;
        }
        std::fs::write(other.join(second), b"other")?;
        let drives = crate::files::Drives::default();
        drives.set(b'C', root.join("c"));
        let batch = Paste { files, ..Default::default() };
        let good = batch.windows(&ReadAs::Files, &drives);
        std::fs::remove_file(folder.join(second))?;
        let missing = batch.windows(&ReadAs::Files, &drives);
        std::fs::write(folder.join(second), b"picked")?;
        drives.mount_read_only(b'C', "文稿", other);
        let hidden = batch.windows(&ReadAs::Files, &drives);
        std::fs::remove_dir_all(root)?;
        assert_eq!(good, Some(convert::to_drop(&[format!(r"C:\{first}"), format!(r"C:\文稿\{second}")])));
        assert!(missing.is_none() && hidden.is_none());
        Ok(())
    }

    // Apple NSPasteboardTypeTIFF、ImageIO。只用内存图，不读用户剪贴板。
    #[test]
    fn fourth_tiff_screenshot() -> Result<(), &'static str> {
        let image = convert::Picture { width: 2, height: 1, alpha: true, pixels: vec![0xffff0000, 0x800000ff] };
        let tiff = pasteboard::TIFF.to_string();
        let (formats, _) = formats_of(std::slice::from_ref(&tiff));
        let png = formats.iter().find(|(f, _)| *f == Format::name("PNG")).ok_or("没报 PNG")?;
        let paste = Paste { data: vec![(tiff.clone(), convert::to_tiff(&image))], ..Default::default() };
        let drives = crate::files::Drives::default();
        let bytes = paste.windows(&png.1, &drives).ok_or("取不到 PNG")?;
        assert_eq!(pasteboard::picture(&bytes), Some(image));
        let (both, _) = formats_of(&[tiff, pasteboard::PNG.into()]);
        let sources: Vec<_> = both.iter().filter(|(f, _)| *f == Format::name("PNG")).map(|(_, src)| src).collect();
        assert_eq!(sources, [&ReadAs::Png]);
        Ok(())
    }

    // 微软 DROPFILES、Naming Files, Paths, and Namespaces。只给已经映射的文件造列表，不碰系统剪贴板。
    fn files(names: &[&str]) -> std::io::Result<Option<Vec<u8>>> {
        let root = std::env::temp_dir().canonicalize()?.join(format!(
            "paste-names-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::create_dir(&root)?;
        let drives = crate::files::Drives::default();
        drives.set(b'S', root.clone());
        let paste = Paste { files: names.iter().map(|s| root.join(s)).collect(), ..Default::default() };
        for file in &paste.files {
            std::fs::create_dir_all(file.parent().ok_or_else(|| std::io::Error::other("缺文件夹"))?)?;
            std::fs::write(file, [])?;
        }
        let data = paste.windows(&ReadAs::Files, &drives);
        std::fs::remove_dir_all(root)?;
        Ok(data)
    }

    #[test]
    fn pasted_files_keep_their_names_or_the_whole_list_is_refused() -> std::io::Result<()> {
        assert_eq!(
            files(&["图 1.png", "作品/COM10.txt"])?,
            Some(convert::to_drop(&[r"S:\图 1.png".into(), r"S:\作品\COM10.txt".into()]))
        );
        // 微软「Naming Files, Paths, and Namespaces」：按原字交给 DROPFILES，
        // 不能把半角片假名、全角标点或开头的点当成设备名、分隔符。
        for name in ["资料/图😀.png", "ｶﾀｶﾅ.txt", "全角：？＊＼｜．", ".配置", ".NUL", "ＣＯＭ１"]
        {
            let path = format!("S:\\{}", name.replace('/', r"\"));
            assert_eq!(files(&[name])?, Some(convert::to_drop(&[path])), "{name}");
        }
        for bad in ["NUL.txt", "Lpt².csv", "com9 /a", "草稿.", "图 ", "AUX/图.png"] {
            assert_eq!(files(&["图 1.png", bad])?, None, "{bad}");
        }
        // 访达里带「/」的名字在 Mac 接口里是冒号，给程序换成打得开的写法（ADR 0367）
        assert_eq!(files(&["a:b"])?, Some(convert::to_drop(&["S:\\a\u{f022}b".into()])));
        Ok(())
    }

    #[test]
    fn a_backslash_inside_a_mac_name_is_not_a_folder() -> std::io::Result<()> {
        assert_eq!(files(&[r"作品\图.png"])?, None);
        assert!(files(&["作品/图.png"])?.is_some());
        Ok(())
    }

    #[test]
    #[ignore = "只在比较前后时跑"]
    fn paste_cost() -> std::io::Result<()> {
        let root = std::env::temp_dir().canonicalize()?.join(format!("paste-cost-{}", std::process::id()));
        let files = vec![root.join("作品/图 1.png"), root.join("a/b/notes.txt")];
        for file in &files {
            if let Some(p) = file.parent() {
                std::fs::create_dir_all(p)?;
            }
            std::fs::write(file, [])?;
        }
        let drives = crate::files::Drives::default();
        drives.set(b'S', root.clone());
        let paste = Paste { files, ..Default::default() };
        assert!(paste.windows(&ReadAs::Files, &drives).is_some());
        let mut samples = [0; 9];
        for sample in &mut samples {
            let start = Instant::now();
            for _ in 0..1000 {
                std::hint::black_box(paste.windows(&ReadAs::Files, &drives));
            }
            *sample = start.elapsed().as_nanos() / 1000;
        }
        samples.sort_unstable();
        println!("粘贴两个文件（纳秒）{samples:?}");
        // ADR 0372。用同一份访达路径反复打开、取文件、关闭，含查盘，不含读系统剪贴板。
        let links = root.join("dosdevices");
        std::fs::create_dir(&links)?;
        drives.give(root.clone(), links);
        let mut c = Clipboard::default();
        c.replace(&[(CF_HDROP, None)], Some(0x409));
        let mut reopen = || -> Result<(), u32> {
            c.open(0, 1)?;
            if let Step::Fetch { serial } = c.get(1, CF_HDROP)? {
                let bytes = paste.windows(&ReadAs::Files, &drives).ok_or(ERROR_NOACCESS)?;
                c.fetched(CF_HDROP, serial, bytes.into());
            }
            assert!(matches!(c.get(1, CF_HDROP)?, Step::Ready(_)));
            c.close(1, 0x409)?;
            Ok(())
        };
        let failed = |code| std::io::Error::other(format!("粘贴失败 {code}"));
        reopen().map_err(failed)?;
        for sample in &mut samples {
            let start = Instant::now();
            for _ in 0..1000 {
                reopen().map_err(failed)?;
            }
            *sample = start.elapsed().as_nanos() / 1000;
        }
        samples.sort_unstable();
        std::fs::remove_dir_all(root)?;
        println!("重开粘贴两个文件（纳秒）{samples:?}");
        Ok(())
    }
}
