// SPDX-License-Identifier: LGPL-2.1-or-later
//! ADR 0348、文档 IDWriteFactory::GetSystemFontCollection。建系统集合时才读。
//! 头八字节是来源，跟着补丁 0415 的字体面、换名单、换名单长度、校验。两个位数共用。
//! 不映射可写目录里的文件，免得读到一半被截短。缓存坏了或不能写都走原路。

use std::collections::hash_map::DefaultHasher;
use std::fs::{self, OpenOptions};
use std::hash::{Hash, Hasher};
use std::io::{Read, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock, PoisonError};

use base_nt::Memory;

const LIMIT: usize = 4 << 20;
const FILE: &str = "dwrite.catalog";
type Names = Vec<(String, Vec<String>)>;
static REPLACEMENTS: Mutex<Option<(u64, Names)>> = Mutex::new(None);
static ORIGINAL: OnceLock<Option<u64>> = OnceLock::new();
static CURRENT: AtomicU64 = AtomicU64::new(0);

pub(super) fn remember_source() {
    let _ = ORIGINAL.set(crate::base_folder_from(|n| std::env::var_os(n)).and_then(|home| stamp(&home)));
}

pub(crate) fn generation() -> u64 {
    CURRENT.load(Ordering::Acquire)
}

fn remember(source: u64, names: Names) {
    *REPLACEMENTS.lock().unwrap_or_else(PoisonError::into_inner) = Some((source, names));
}

// GetSystemFontCollection(TRUE) 或另建工厂时，旧的字体面仍可能在用。
// 重新认一份来填系统键，不改 GDI 已经交出去的字体下标。
pub(crate) fn registered() -> Vec<(String, String)> {
    let source = generation();
    if source != 0 && ORIGINAL.get().is_some_and(|old| *old != Some(source)) {
        let all = super::scan_all();
        remember(source, super::replacements_in(&all));
        return super::registered_in(&all);
    }
    super::registered()
}

pub(crate) fn replacements() -> Names {
    let source = generation();
    if let Some((tag, names)) = &*REPLACEMENTS.lock().unwrap_or_else(PoisonError::into_inner) {
        if source == *tag {
            return names.clone();
        }
    }
    super::replacements()
}

fn digest(data: &[u8]) -> u64 {
    let mut hash = DefaultHasher::new();
    hash.write(data);
    hash.finish()
}

fn identify(path: &Path, hash: &mut DefaultHasher) -> Option<()> {
    let m = fs::metadata(path).ok()?;
    path.file_name()?.hash(hash);
    (m.dev(), m.ino(), m.len(), m.mtime(), m.mtime_nsec(), m.ctime(), m.ctime_nsec()).hash(hash);
    Some(())
}

// 微软 CreateFontFileReference 的 lastWriteTime。安装程序可原地改写 Fonts 里的普通文件，
// 目录时间不一定变。底座摆的链接在来源目录里另查，不能跟着任意链接走。
fn identify_fonts(folder: &Path, hash: &mut DefaultHasher) -> Option<()> {
    identify(folder, hash)?;
    let mut files = Vec::new();
    for entry in fs::read_dir(folder).ok()? {
        let entry = entry.ok()?;
        if entry.file_type().ok()?.is_file() && super::is_font_file(&entry.path()) {
            files.push(entry.path());
        }
    }
    files.sort();
    for file in files {
        identify(&file, hash)?;
    }
    Some(())
}

// 苹果「Signed system volume」：系统卷只读。其余安装位置连原地改写也要认出来。
// 只存摘要，不存主目录名。运行时自带的、自己摆的链接、图标字体随环境一起认。
fn stamp(home: &Path) -> Option<u64> {
    let mut hash = DefaultHasher::new();
    // 线上的格式号和补丁 0415 里调用的末字节一起升。运行时或宿主换版也重新做。
    hash.write(b"Keainie/DWrite/1");
    env!("CARGO_PKG_VERSION").hash(&mut hash);
    if let Some(runtime) = super::BROUGHT_FROM.get().and_then(|p| p.ancestors().nth(3)) {
        for arch in ["x86_64-windows", "i386-windows"] {
            let dll = runtime.join("lib/wine").join(arch).join("dwrite.dll");
            if dll.try_exists().ok()? {
                identify(&dll, &mut hash)?;
            }
        }
    }
    for folder in super::folders() {
        if !folder.try_exists().ok()? {
            hash.write_u8(0);
            continue;
        }
        identify(&folder, &mut hash)?;
        if !folder.starts_with("/System") {
            let mut files =
                fs::read_dir(&folder).ok()?.map(|e| e.map(|e| e.path())).collect::<Result<Vec<_>, _>>().ok()?;
            files.sort();
            for file in files.iter().filter(|p| super::allowed(p)) {
                identify(file, &mut hash)?;
            }
        }
    }
    for file in super::brought() {
        identify(&file, &mut hash)?;
    }
    identify(&home.join(super::ICONS_FILE), &mut hash)?;
    identify_fonts(&home.join("drive_c/windows/Fonts"), &mut hash)?;
    Some(hash.finish())
}

fn encode(data: &[u8], names: &Names) -> Option<Vec<u8>> {
    let mut out = data.to_vec();
    for (key, list) in names {
        for text in std::iter::once(key).chain(list) {
            let len = u16::try_from(text.len()).ok()?;
            if len == 0 {
                return None;
            }
            out.extend(len.to_le_bytes());
            out.extend(text.as_bytes());
        }
        out.extend([0, 0]);
    }
    out.extend(u32::try_from(out.len() - data.len()).ok()?.to_le_bytes());
    out.extend(digest(&out).to_le_bytes());
    (out.len() <= LIMIT).then_some(out)
}

fn decode(bytes: &[u8], source: u64) -> Option<(&[u8], Names)> {
    if bytes.len() > LIMIT || bytes.get(..8)? != source.to_le_bytes() {
        return None;
    }
    let (body, end) = bytes.split_at_checked(bytes.len().checked_sub(12)?)?;
    let (size, check) = end.split_at_checked(4)?;
    if check != digest(bytes.get(..bytes.len() - 8)?).to_le_bytes() {
        return None;
    }
    let size = u32::from_le_bytes(size.try_into().ok()?) as usize;
    let (data, mut rest) = body.split_at_checked(body.len().checked_sub(size)?)?;
    if data.len() <= 8 || size > 256 * 1024 {
        return None;
    }
    let mut names = Names::new();
    while !rest.is_empty() {
        let mut one = Vec::new();
        loop {
            let (len, after) = rest.split_at_checked(2)?;
            let n = u16::from_le_bytes(len.try_into().ok()?) as usize;
            let (text, after) = after.split_at_checked(n)?;
            rest = after;
            if n == 0 {
                break;
            }
            if text.contains(&0) || one.len() >= 256 {
                return None;
            }
            one.push(std::str::from_utf8(text).ok()?.to_owned());
        }
        if one.len() < 2 || names.len() >= 512 {
            return None;
        }
        names.push((one.remove(0), one));
    }
    Some((data, names))
}

fn load(path: &Path, source: u64) -> Option<(Vec<u8>, Names)> {
    let file = OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(path).ok()?;
    let meta = file.metadata().ok()?;
    if !meta.is_file() || meta.len() > LIMIT as u64 {
        return None;
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize + 1);
    file.take(LIMIT as u64 + 1).read_to_end(&mut bytes).ok()?;
    let (data, names) = decode(&bytes, source)?;
    bytes.truncate(data.len());
    Some((bytes, names))
}

// POSIX rename：别人只能打开完整的一份。同时来允许算两遍，不等锁，不跟现成的链接。
fn save(path: &Path, data: &[u8]) -> std::io::Result<()> {
    let part = path.with_extension(format!("{}.part", std::process::id()));
    let mut file = OpenOptions::new().write(true).create_new(true).mode(0o600).open(&part)?;
    let result = file.write_all(data).and_then(|_| fs::rename(&part, path));
    if result.is_err() {
        let _ = fs::remove_file(part);
    }
    result
}

/// 补丁 0415。读不到时只还来源，写时再对一次，扫描中换了字体就不发表。
pub(crate) fn exchange(mem: &crate::memory::ProgramMemory, op: u32, count: u64, at: u64) -> bool {
    let mut size = [0; 4];
    if !mem.read(count, &mut size) {
        return false;
    }
    let len = u32::from_le_bytes(size) as usize;
    if !(8..=LIMIT).contains(&len) {
        return false;
    }
    let Some(home) = crate::base_folder_from(|n| std::env::var_os(n)) else { return false };
    if op == 0 {
        super::place_links(&home.join("drive_c/windows/Fonts"), &home.join("fonts.stamp"));
    }
    let Some(source) = stamp(&home) else { return false };
    let path = home.join(FILE);
    match op {
        0 => {
            let bytes = if let Some((bytes, names)) = load(&path, source) {
                remember(source, names);
                bytes
            } else {
                source.to_le_bytes().to_vec()
            };
            CURRENT.store(source, Ordering::Release);
            bytes.len() <= len && mem.write(at, &bytes) && mem.write(count, &(bytes.len() as u32).to_le_bytes())
        }
        1 => {
            let mut bytes = vec![0; len];
            if !mem.read(at, &mut bytes) || bytes.get(..8) != Some(source.to_le_bytes().as_slice()) {
                return false;
            }
            let Some(data) = encode(&bytes, &replacements()) else { return false };
            save(&path, &data).is_ok()
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_font_overwritten() -> std::io::Result<()> {
        let folder = std::env::temp_dir().join(format!("font-stamp-{}", std::process::id()));
        fs::create_dir(&folder)?;
        let font = folder.join("local.ttf");
        let source = || {
            let mut hash = DefaultHasher::new();
            identify_fonts(&folder, &mut hash).map(|()| hash.finish())
        };
        fs::write(&font, b"before")?;
        let before = source();
        fs::write(&font, b"after")?;
        let after = source();
        assert!(before.is_some() && after.is_some() && before != after);
        fs::remove_file(font)?;
        assert_ne!(source(), after);
        fs::remove_dir(folder)
    }

    #[test]
    fn damaged_catalog_is_a_miss() -> Result<(), &'static str> {
        let source = 23u64;
        let mut data = source.to_le_bytes().to_vec();
        data.extend([1, 2, 3, 4]);
        let names = vec![("一".into(), vec!["二".into(), "三".into()])];
        let bytes = encode(&data, &names).ok_or("没写出换名单")?;
        assert_eq!(decode(&bytes, source), Some((data.as_slice(), names)));
        assert!(decode(&bytes, source + 1).is_none());
        for i in 0..bytes.len() {
            assert!(decode(&bytes[..i], source).is_none());
            let mut bad = bytes.clone();
            bad[i] ^= 0x80;
            assert!(decode(&bad, source).is_none());
        }
        // 乱改完重新盖章，长度、UTF-8 和结尾都要自己查，不能靠校验挡住。
        let end = bytes.len() - 8;
        for i in data.len()..end {
            let mut bad = bytes[..end].to_vec();
            bad[i] = 0xff;
            bad.extend(digest(&bad).to_le_bytes());
            assert!(decode(&bad, source).is_none());
        }
        Ok(())
    }

    #[test]
    fn no_writable_directory() {
        // 在普通文件下面不可能新建临时文件，和只读盘一样放弃写，旧文件不受影响。
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml").join(FILE);
        assert!(save(&path, b"").is_err());
        assert!(load(&path, 0).is_none());
    }
}
