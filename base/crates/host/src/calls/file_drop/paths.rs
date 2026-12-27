// SPDX-License-Identifier: LGPL-2.1-or-later
//! ADR 0075、0107、0320：和 open --with 一样只给文件所在的目录，Y: 往回到 G:。
//! 拖过时只选名字，松手才真正给盘符。不回收断链，不能用时整批不交。

use crate::files::Drives;
use std::os::unix::fs::{symlink, MetadataExt};
use std::path::{Path, PathBuf};

#[derive(PartialEq)]
pub(super) struct Plan {
    pub names: Vec<String>,
    paths: Vec<PathBuf>,
    add: Vec<(PathBuf, PathBuf)>,
}

// share::shareable_with 的界线。按文件号认，免得大小写、别名让主目录或管理目录漏过。
fn contains(folder: &Path, path: &Path) -> Option<bool> {
    let root = folder.metadata().ok()?;
    for p in path.ancestors() {
        let m = p.metadata().ok()?;
        if (m.dev(), m.ino()) == (root.dev(), root.ino()) {
            return Some(true);
        }
    }
    Some(false)
}

fn shareable(folder: &Path) -> Option<()> {
    let user = PathBuf::from(std::env::var_os("HOME")?).canonicalize().ok()?;
    if folder.parent().is_none() || contains(folder, &user)? {
        return None;
    }
    let default = user.join(".keainie");
    let managed = std::env::var_os("KEAINIE_HOME").map(PathBuf::from).unwrap_or_else(|| default.clone());
    for root in [managed, default, crate::base_folder_from(|k| std::env::var_os(k))?] {
        if root.try_exists().ok()? {
            let root = root.canonicalize().ok()?;
            if contains(folder, &root)? || contains(&root, folder)? {
                return None;
            }
        }
    }
    Some(())
}

// 文档「Naming Files, Paths, and Namespaces」：不要让 Win32 把文件名截短或当成设备。
fn valid(part: &str) -> bool {
    if part.ends_with([' ', '.']) || part.chars().any(|c| c < ' ' || r#"<>:"/\|?*"#.contains(c)) {
        return false;
    }
    let stem = part.split('.').next().unwrap_or_default().trim_end_matches(' ').to_ascii_uppercase();
    !matches!(stem.as_str(), "CON" | "NUL" | "PRN" | "AUX" | "CONIN$" | "CONOUT$")
        && !stem
            .strip_prefix("COM")
            .or_else(|| stem.strip_prefix("LPT"))
            .is_some_and(|n| matches!(n, "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"))
}

impl Plan {
    pub fn new(drives: &Drives, files: &[PathBuf]) -> Option<Self> {
        if files.is_empty() {
            return None;
        }
        let mut plan = Self { names: vec![], paths: vec![], add: vec![] };
        // 断了的链接也占着盘符。
        let mut free = (b'G'..=b'Y').rev();
        for file in files {
            if !file.is_absolute() {
                return None;
            }
            let path = file.canonicalize().ok()?;
            if !path.is_dir() && !path.is_file() {
                return None;
            }
            base_nt::start::windows_path(path.to_str()?)?;
            let name = if let Some(name) = drives.windows_path(&path) {
                name
            } else {
                let folder = if path.is_dir() { path.as_path() } else { path.parent()? };
                let links = crate::base_folder_from(|k| std::env::var_os(k))
                    .and_then(|p| crate::dosdevices::folder_in(&p))
                    .filter(|_| drives.are_given())?;
                let drive = if let Some((link, _)) = plan.add.iter().find(|(_, dir)| dir == folder) {
                    link.file_name()?.to_str()?.to_ascii_uppercase()
                } else {
                    if shareable(folder).is_none() {
                        eprintln!("底座：不能把这个文件夹共享给程序，没接收拖放");
                        return None;
                    }
                    let used = crate::dosdevices::read(&links);
                    let Some(letter) = free.find(|letter| !used.contains_key(letter)) else {
                        eprintln!("底座：没有空盘符，没接收拖放");
                        return None;
                    };
                    plan.add.push((links.join(format!("{}:", char::from(letter.to_ascii_lowercase()))), folder.into()));
                    format!("{}:", char::from(letter))
                };
                format!("{drive}\\{}", path.strip_prefix(folder).ok()?.to_str()?)
            };
            if !name.get(3..)?.split('\\').all(valid) || !super::super::clipboard::windows_can_open(&name) {
                return None;
            }
            plan.names.push(name);
            plan.paths.push(path);
        }
        Some(plan)
    }

    pub fn commit(&self, drives: &Drives) -> bool {
        if !self.paths.iter().all(|p| p.canonicalize().as_ref().ok() == Some(p)) {
            return false;
        }
        for (link, folder) in &self.add {
            if shareable(folder).is_none() || folder.canonicalize().ok().as_ref() != Some(folder) {
                return false;
            }
            if let Err(e) = symlink(folder, link) {
                eprintln!("底座：给拖入文件分配盘符失败：{e}");
                return false;
            }
            eprintln!(
                "底座：把 {} 映射成 {} 盘",
                folder.display(),
                link.file_name().unwrap_or_default().to_string_lossy()
            );
        }
        self.paths.iter().zip(&self.names).all(|(path, name)| drives.windows_path(path).as_ref() == Some(name))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names_have_to_survive_win32() {
        for bad in ["a.", "b ", "c:d", r"a", "NUL.txt", "COM¹", "lpt3 .png"] {
            assert!(!valid(bad));
        }
        assert!(valid("三 3.txt"));
    }
}
