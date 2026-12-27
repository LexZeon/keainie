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
            ReadAs::Made(_) => None,
            ReadAs::Text => Some(convert::windows_text(self.text.as_deref()?)),
            ReadAs::Html => Some(convert::windows_html(&String::from_utf8_lossy(data()?))),
            ReadAs::Dib(_) => Some(convert::to_dib(&pasteboard::picture(data()?)?)),
            ReadAs::DibV5(_) => Some(convert::to_dib_v5(&pasteboard::picture(data()?)?)),
            ReadAs::Files => {
                // 文档「DROPFILES」：不要少交一项，也不因后台索取格式而共享文件所在的目录。
                let names: Vec<_> = self
                    .files
                    .iter()
                    .map(|path| drives.windows_path(path).filter(|p| windows_can_open(p)))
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
