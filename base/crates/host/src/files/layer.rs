// SPDX-License-Identifier: LGPL-2.1-or-later
//! `C:\windows\system32`、`syswow64`：真的、能写的文件夹，运行时带的文件看着就在里面（ADR 0406）。
//!
//! 真 Windows Server 2025（tools/nt-answers/twenty/sys32w.c）：管理员能在里面建文件、建文件夹，老程序的控件、运行库、
//! 配置都放在这里；系统自己的文件改不了、删不了，答「拒绝访问」。所以：
//!
//! 1. **系统文件只读**：运行时里有的名字，找到的是运行时那份，`Guard::Everything`。程序那边有同名的（Wine 环境里旧的）不看。
//! 2. **别的都是程序的**：运行时里没有的，照平常的路找，落在 C: 盘真的文件夹里。
//! 3. **许盖的**（[`COVERABLE`]：真机上没有，或者管理员改得了的，VC 运行库、d3dx9 这些）：
//!    程序放了自己的，就用程序的（[`covers`]）；要在这个名字上放新文件的，当它不在（[`Drives::make_room`]）；
//!    要改、要删运行时那份的，先在程序那边放一份一样的，动的是那份（[`Drives::uncover`]）。运行时自己的绝不动。
//!    程序删掉自己的那份以后，运行时的又看得见。

use super::{Drives, Found, Guard, Last, Place, Start, Status};
use std::ffi::{CStr, CString};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

pub(super) struct Layer {
    pub(super) drive: u8,
    pub(super) parts: Vec<Vec<u16>>,
    /// 程序的：C: 盘里真的文件夹
    pub(super) own: PathBuf,
    /// 运行时的，真正的位置
    pub(super) ours: PathBuf,
    /// 运行时里有哪些名字，小写的。见 [`Layer::lacks`]
    names: std::sync::OnceLock<std::collections::HashSet<String>>,
    misses: std::sync::atomic::AtomicU32,
}

impl Layer {
    /// 说得准运行时里没有 `name`。头几回没有的照旧去问 Mac，再多才把整个文件夹列一遍记下来：
    /// 列一遍 0.3 毫秒，空程序用不着；一遍遍找没有的库的，每回少问一次（约 9 微秒）。运行时在跑的时候不会变
    fn lacks(&self, name: &str) -> bool {
        const FEW: u32 = 8;
        if !name.is_ascii()
            || self.names.get().is_none() && self.misses.load(std::sync::atomic::Ordering::Relaxed) < FEW
        {
            return false;
        }
        let names = self.names.get_or_init(|| {
            let all = std::fs::read_dir(&self.ours).into_iter().flatten().flatten();
            all.filter_map(|one| Some(one.file_name().to_str()?.to_lowercase())).collect()
        });
        // 一个都没列出来的，是列不了
        !names.is_empty() && !names.contains(&name.to_ascii_lowercase())
    }
}

/// 小写，按字节排好的
static COVERABLE: &str = include_str!("coverable.txt");

fn may_cover(name: &str) -> bool {
    static NAMES: std::sync::OnceLock<Vec<&str>> = std::sync::OnceLock::new();
    let names = NAMES.get_or_init(|| COVERABLE.lines().collect());
    names.binary_search(&&*name.to_ascii_lowercase()).is_ok()
}

/// 从运行时抄过来、给程序改的：内容可能还和运行时的一样，照样算程序的
const MARK: &CStr = c"io.github.lexzeon.keainie.covers";

fn c_path(path: &Path) -> Option<CString> {
    CString::new(path.as_os_str().as_bytes()).ok()
}

/// `path` 是不是程序自己放的。Wine 环境里现成的那些（文件头后面写着是 Wine 自带的）不算：它们跟着别的版本走，会旧
fn covers(path: &Path) -> bool {
    use std::io::Read;
    let Ok(own) = std::fs::symlink_metadata(path) else { return false };
    if !own.is_file() {
        return true;
    }
    let marked = c_path(path).is_some_and(|path| unsafe {
        // 安全：两个字符串都以 0 结尾，长度给 0 只问有没有
        libc::getxattr(path.as_ptr(), MARK.as_ptr(), std::ptr::null_mut(), 0, 0, libc::XATTR_NOFOLLOW) >= 0
    });
    let mut head = [0; 0x60];
    let mut read = || std::fs::File::open(path)?.read_exact(&mut head);
    // 短的、读不了的都不是 Wine 自带的。Wine 的 `dlls/ntdll/unix/loader.c`：记号在 0x40
    marked
        || read().is_err()
        || ![&b"Wine builtin DLL"[..], b"Wine placeholder DLL"].iter().any(|s| head[0x40..].starts_with(s))
}

impl Start {
    /// `parts` 走到了 [`Layer`] 里面、说的可能是运行时那份的，从哪里开始找
    pub(super) fn ours(&self, parts: &[Vec<u16>]) -> Option<Start> {
        let layer = self.layer.as_ref()?;
        let skip = layer.parts.len();
        let name = super::plain_part(parts.get(skip)?)?;
        if layer.lacks(&name) || may_cover(&name) && covers(&layer.own.join(&name)) {
            return None;
        }
        let guard = Guard::Everything;
        Some(Start { folder: layer.ours.clone(), skip, guard, fenced: self.fenced, layer: None })
    }

    /// 运行时那份里真的没有 `parts` 说的，该看程序的。走到运行时的文件夹里面才没有的，就是没有
    pub(super) fn not_ours(&self, parts: &[Vec<u16>]) -> bool {
        let Some(layer) = &self.layer else { return true };
        let name = parts.get(layer.parts.len()).and_then(|part| super::plain_part(part));
        let there = name.is_some_and(|name| super::entry(&layer.ours, &name).is_some());
        if !there {
            self.missed();
        }
        !there
    }

    /// 又一回运行时里没有的（[`Layer::lacks`]）
    pub(super) fn missed(&self) {
        if let Some(layer) = &self.layer {
            layer.misses.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
    }
}

impl Drives {
    /// `C:\` 下面的 `under` 是 `own`，`ours` 里的文件看着也在里面
    pub fn lay(&self, letter: u8, under: &str, own: PathBuf, ours: PathBuf) {
        let parts = under.split('\\').filter(|p| !p.is_empty()).map(|p| p.encode_utf16().collect()).collect();
        let ours = ours.canonicalize().unwrap_or(ours);
        let mut table = self.table();
        let (names, misses) = Default::default();
        table.layers.push(Layer { drive: letter.to_ascii_uppercase(), parts, own, ours, names, misses }.into());
        table.changed();
    }

    /// `found` 是运行时的、许盖的：它在程序那边放在哪，从盘的根写起是什么
    fn cover(&self, found: &Found) -> Option<(PathBuf, base_nt::dos::FilePath)> {
        let name = found.path.file_name()?.to_str().filter(|name| found.read_only && may_cover(name))?;
        let folder = found.path.parent()?;
        let table = self.table();
        let layer = table.layers.iter().find(|layer| layer.ours == folder)?;
        let parts = layer.parts.iter().cloned().chain([name.encode_utf16().collect()]).collect();
        let path = base_nt::dos::FilePath { drive: layer.drive, parts, must_be_folder: false };
        Some((layer.own.join(name), path))
    }

    fn the_programs(&self, path: &base_nt::dos::FilePath, last: Last) -> Result<Place, Status> {
        let start = self.start(path).ok_or(Status::OBJECT_PATH_NOT_FOUND)?;
        super::locate_from(self, path, last, start)
    }

    /// 程序要改、要删 `found`：先放一份一样的，答那一份。不许盖的答 None
    pub(super) fn uncover(&self, found: &Found, last: Last) -> Option<Result<Place, Status>> {
        static COUNT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let (own, path) = self.cover(found)?;
        let count = COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let copy = own.with_file_name(format!(".keainie-{}-{count}.tmp", std::process::id()));
        let lay = || {
            std::fs::copy(&found.path, &copy)?;
            let mut mode = std::fs::metadata(&copy)?.permissions();
            std::os::unix::fs::PermissionsExt::set_mode(&mut mode, 0o644);
            std::fs::set_permissions(&copy, mode)?;
            let at = c_path(&copy).ok_or(std::io::ErrorKind::InvalidInput)?;
            // 安全：两个字符串都以 0 结尾，值是一个字节
            if unsafe { libc::setxattr(at.as_ptr(), MARK.as_ptr(), b"1".as_ptr().cast(), 1, 0, libc::XATTR_NOFOLLOW) }
                != 0
            {
                return Err(std::io::Error::last_os_error());
            }
            // 两条线程同时来：后到的别盖掉先到的已经改了的
            if covers(&own) {
                std::fs::remove_file(&copy)
            } else {
                std::fs::rename(&copy, &own)
            }
        };
        if let Err(error) = lay() {
            let _ = std::fs::remove_file(&copy);
            return Some(Err(super::status_of(&error)));
        }
        Some(self.the_programs(&path, last))
    }

    /// 程序要在 `found` 这个名字上放新文件：当它不在。Wine 环境里旧的那份让开
    pub(super) fn make_room(&self, found: &Found, last: Last) -> Option<Result<Place, Status>> {
        let (own, path) = self.cover(found)?;
        if own.is_file() && !covers(&own) {
            if let Err(error) = std::fs::remove_file(&own) {
                return Some(Err(super::status_of(&error)));
            }
        }
        Some(self.the_programs(&path, last))
    }
}

/// 列 `own` 时把运行时的也列上：同名的列看得见的那一份
pub(super) fn list(ours: &Path, own: &Path, keep: &super::Filter<'_>, entries: &mut Vec<base_nt::listing::Entry>) {
    let there: std::collections::HashMap<String, usize> =
        entries.iter().enumerate().map(|(i, e)| (String::from_utf16_lossy(&e.name).to_lowercase(), i)).collect();
    let mut wide = Vec::new();
    for one in std::fs::read_dir(ours).into_iter().flatten().flatten() {
        let name = one.file_name();
        if !keep.select(name.as_bytes(), &mut wide) {
            continue;
        }
        let Some(entry) = super::hung_entry(&std::mem::take(&mut wide), &one.path()) else { continue };
        let Some(text) = name.to_str() else { continue };
        match there.get(&text.to_lowercase()) {
            Some(at) if !(may_cover(text) && covers(&own.join(text))) => entries[*at] = entry,
            Some(_) => {}
            None => entries.push(entry),
        }
    }
}

#[cfg(test)]
mod tests;
