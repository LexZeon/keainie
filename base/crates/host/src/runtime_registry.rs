// SPDX-License-Identifier: LGPL-2.1-or-later
//! 运行时的 dll 自己带的注册脚本（ADR 0262）：底座的注册表一开始是空的，程序要的 COM 类（`HKCR\CLSID\{…}\InprocServer32`）、
//! 时区这些都没有，`CoCreateInstance` 答 80040154（类没登记）。运行时（Wine）的 dll 把登记自己的脚本放在 `WINE_REGISTRY` 类的资源里
//! （[`base_nt::registrar`] 的写法），Wine 建前缀时照「登记」跑一遍。底座照样跑，跑出来的键树摆成种子（[`base_nt::seed`]），
//! 接在注册表的根上，用到哪把键才展开哪把。
//!
//! - `%MODULE%` 是这个文件的 Windows 路径：运行时的 dll 文件夹挂成 `C:\windows\system32`（ADR 0164），所以是
//!   `C:\windows\system32\<文件名>`；`%SystemRoot%` 是 `C:\windows`。和 Wine 建前缀时给的两个变量一样。
//! - 文件按名字排好一个个来（ForceRemove 会删掉前面登记的，次序要固定）；只映射、不整个读（文件夹两百多 MB）。
//! - 跑一遍要一百多毫秒（Rosetta 下量的：找文件 20、解析 23、建树 74），所以每个环境只跑一次，种子存成文件（[`seed`]），
//!   之后的进程只读这个文件。运行时的文件夹换了路径、里面哪个文件换了（名字、大小、修改时间）、用户换了就重跑。
//! - 有的 dll 登记的东西一部分是代码写的，不在脚本里（WIC 的解码器、DirectShow 的滤镜、验签名的几家），只跑脚本就缺：
//!   `IWICImagingFactory::CreateDecoderFromStream` 答 80070002，PNG 都打不开。运行时自己的 `share/wine/wine.inf` 写着要叫哪些 dll 的
//!   DllRegisterServer（[`base_nt::registrar::registers_itself`]），头一回跑时另开一个底座进程，用运行时的 regsvr32 真的叫一遍，它结束时
//!   把整个注册表摆成种子交回来（[`registered_for_real`]，二十几个 dll 一起 0.3 秒左右）。没跑成就只用脚本的。
//! - 32 位的（`Wow6432Node`）还没做。

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use base_nt::registrar;

/// 跑完的数：几个文件带脚本、几段脚本、几段没跑成（写法不认得、写注册表出错）
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Count {
    pub files: usize,
    pub scripts: usize,
    pub failed: usize,
}

/// 只读地映射一个文件，用完解除
pub(crate) struct Mapped {
    at: *mut libc::c_void,
    len: usize,
}

impl Mapped {
    pub(crate) fn new(file: &std::fs::File) -> Option<Mapped> {
        use std::os::fd::AsRawFd;
        let len = usize::try_from(file.metadata().ok()?.len()).ok()?;
        if len == 0 {
            return None;
        }
        // 安全：只读、私有的映射，长度是文件的长度；解除在 drop 里
        let at =
            unsafe { libc::mmap(std::ptr::null_mut(), len, libc::PROT_READ, libc::MAP_PRIVATE, file.as_raw_fd(), 0) };
        (at != libc::MAP_FAILED).then_some(Mapped { at, len })
    }

    pub(crate) fn bytes(&self) -> &[u8] {
        // 安全：映射在 self 活着时一直在，只读
        unsafe { std::slice::from_raw_parts(self.at.cast::<u8>(), self.len) }
    }
}

impl Drop for Mapped {
    fn drop(&mut self) {
        // 安全：new 里映射的那一段
        unsafe { libc::munmap(self.at, self.len) };
    }
}

/// `system` 文件夹（挂成 `C:\windows\system32` 的那个）里每个文件的注册脚本照「登记」跑成种子；
/// `user` 是当前用户的 SID 写成的字。没跑成的那几段数在 `failed` 里（`verbose` 时每段说一句）
pub fn build(system: &Path, user: &str, verbose: bool) -> (Vec<u8>, Count) {
    let mut count = Count::default();
    let mut tree = registrar::Tree::new(user);
    let Ok(entries) = std::fs::read_dir(system) else { return (tree.to_bytes(), count) };
    let mut names: Vec<std::ffi::OsString> = entries
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .map(|e| e.file_name())
        .collect();
    names.sort();
    for name in names {
        let Ok(file) = std::fs::File::open(system.join(&name)) else { continue };
        let Some(map) = Mapped::new(&file) else { continue };
        let Ok(image) = base_pe::Image::parse(map.bytes()) else { continue };
        let Ok(scripts) = image.resources("WINE_REGISTRY") else { continue };
        if scripts.is_empty() {
            continue;
        }
        count.files += 1;
        let module = format!(r"C:\windows\system32\{}", name.to_string_lossy());
        let vars = [("MODULE", module.as_str()), ("SystemRoot", r"C:\windows")];
        for script in scripts {
            count.scripts += 1;
            match registrar::substitute(&String::from_utf8_lossy(script), &vars)
                .and_then(|text| registrar::parse(&text))
            {
                Ok(steps) => tree.register(&steps),
                Err(why) => {
                    count.failed += 1;
                    if verbose {
                        eprintln!("底座：{} 的注册脚本没跑成：{why}", name.to_string_lossy());
                    }
                }
            }
        }
    }
    (tree.to_bytes(), count)
}

/// 设了它的底座进程是 [`registered_for_real`] 开的：种子自己跑脚本，正常结束时把注册表存到它写的那个文件
const SAVE: &str = "KEAINIE_BASE_SAVE_REGISTRY";
/// 登记最多等多久：平常不到一秒
const LONGEST: std::time::Duration = std::time::Duration::from_secs(20);
/// 登记时要上网装东西的（.NET 的 Mono），不叫：没人点就一直等着
const INSTALLS: &[&str] = &["mscoree.dll"];

/// 这个进程是不是专门来登记的
pub fn is_registering() -> bool {
    std::env::var_os(SAVE).is_some()
}

type Saver = Box<dyn Fn() -> Vec<u8> + Send + Sync>;
static SAVER: OnceLock<Saver> = OnceLock::new();

/// 专门来登记的进程：结束时由 `seed` 摆出注册表的样子
pub fn save_when_done(seed: impl Fn() -> Vec<u8> + Send + Sync + 'static) {
    let _ = SAVER.set(Box::new(seed));
}

/// 进程结束时叫：专门来登记的存下注册表；出错没的（退出码是 NTSTATUS 的错）不存
pub fn finish(code: u32) {
    if let (Some(seed), Some(path)) = (SAVER.get(), std::env::var_os(SAVE)) {
        if code < 0x8000_0000 {
            let _ = std::fs::write(path, seed());
        }
    }
}

/// 运行时里 `wine.inf` 点名、真在 `system` 里的那些 dll
fn to_register(system: &Path) -> Vec<String> {
    let inf = system.ancestors().nth(3).map(|root| root.join("share").join("wine").join("wine.inf"));
    let text = inf.and_then(|inf| std::fs::read(inf).ok()).unwrap_or_default();
    let mut names = registrar::registers_itself(&String::from_utf8_lossy(&text));
    names.retain(|name| !INSTALLS.contains(&name.to_ascii_lowercase().as_str()) && system.join(name).is_file());
    names
}

/// 另开一个底座进程，叫 `system` 里那些 dll 的 DllRegisterServer（见文件头），答登记完的种子；没跑成答 None
fn registered_for_real(system: &Path, scratch: &Path) -> Option<Vec<u8>> {
    let names = to_register(system);
    let regsvr32 = system.join("regsvr32.exe");
    if names.is_empty() || !regsvr32.is_file() {
        return None;
    }
    let nothing = std::process::Stdio::null;
    let mut child = std::process::Command::new(std::env::current_exe().ok()?)
        .arg("--ntdll-start")
        .args([system.join("ntdll.dll"), regsvr32])
        .arg("/s")
        .args(names)
        .env(SAVE, scratch)
        .env("KEAINIE_BASE_HEADLESS", "1")
        .env_remove("KEAINIE_BASE_STAGE")
        .stdin(nothing())
        .stdout(nothing())
        .stderr(nothing())
        .spawn()
        .ok()?;
    let start = std::time::Instant::now();
    while matches!(child.try_wait(), Ok(None)) {
        if start.elapsed() > LONGEST {
            let _ = child.kill();
            let _ = child.wait();
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let bytes = std::fs::read(scratch).ok();
    let _ = std::fs::remove_file(scratch);
    bytes.filter(|bytes| base_nt::seed::read(bytes, 0).is_some_and(|root| !root.children.is_empty()))
}

/// 种子文件开头：认得的格式，后面跟「是哪个运行时、哪个用户的」那段字的长度和字
const MAGIC: &[u8; 8] = b"KNSEED03";

/// 一份种子是谁的：运行时 dll 文件夹的完整路径、里面每个文件的指纹（这个函数答的这两行），再加一行用户（[`seed_known`]）。
/// 指纹是每个文件的名字、大小、修改时间（按名字排好）算出的 FNV-1a 64 位数：原地覆盖一个 dll（文件夹的修改时间不变）、
/// 加、删文件都对不上，种子重跑（顾问 2026-12-15：运行时换版本、补丁加了 dll 以后旧种子里的类和路径就不对了）。winsxs（[`crate::side_by_side`]）也按它认缓存，
/// 起动时只查一次（Rosetta 下七百多个文件约 2 毫秒），交给两边（[`seed_known`]）
pub(crate) fn fingerprint(system: &Path) -> Option<String> {
    let folder = std::fs::canonicalize(system).ok()?;
    let files = files_of(&folder)?;
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let mut eat = |bytes: &[u8]| {
        for &b in bytes {
            hash = (hash ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3);
        }
    };
    for (name, size, modified) in &files {
        eat(name);
        eat(&[0]);
        eat(&size.to_le_bytes());
        eat(&modified.to_le_bytes());
    }
    Some(format!("{}\n{} 个文件 {hash:016x}", folder.display(), files.len()))
}

/// 一个文件的（名字、大小、修改时间，从 1970 年起的纳秒）
type FileStamp = (Vec<u8>, u64, u128);

/// 文件夹里每个普通文件（不跟符号链接，和 [`build`] 挑的一样）的戳，按名字排好
fn files_of(folder: &Path) -> Option<Vec<FileStamp>> {
    let mut files = bulk(folder).or_else(|| one_by_one(folder))?;
    files.sort();
    Some(files)
}

/// 一个个查：每个文件问一次系统（Rosetta 下七百多个文件 2 毫秒）
fn one_by_one(folder: &Path) -> Option<Vec<FileStamp>> {
    std::fs::read_dir(folder)
        .ok()?
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let metadata = entry.metadata().ok()?;
            let modified = metadata.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_nanos();
            metadata.is_file().then(|| (entry.file_name().as_encoded_bytes().to_vec(), metadata.len(), modified))
        })
        .collect::<Vec<_>>()
        .into()
}

/// 一批批查（文档 getattrlistbulk(2)）：一次拿回一批目录项的名字、类型、修改时间、大小。
/// 每项照要的次序摆、每样按 4 字节对齐：总长 u32 | 实际给了哪些（attribute_set_t，5 个 u32）| 名字（attrreference_t：
/// 相对它自己的偏移 i32、带结尾 0 的长度 u32）| 类型 u32（1 是普通文件）| 修改时间 timespec | 大小 off_t。
/// 量过：带 FSOPT_PACK_INVAL_ATTRS 时公共那几样位置固定，但文件夹没有大小那一样（整项短 8 个字节），
/// 所以先看「实际给了哪些」里有没有大小。出错答 None，改成一个个查
#[cfg(target_os = "macos")]
fn bulk(folder: &Path) -> Option<Vec<FileStamp>> {
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
    use std::os::unix::ffi::OsStrExt;
    const REGULAR_FILE: u32 = 1;
    let path = std::ffi::CString::new(folder.as_os_str().as_bytes()).ok()?;
    // 安全：路径是带结尾 0 的字
    let fd = unsafe { libc::open(path.as_ptr(), libc::O_RDONLY | libc::O_DIRECTORY | libc::O_CLOEXEC) };
    if fd < 0 {
        return None;
    }
    // 安全：刚打开的、只有这里有
    let fd = unsafe { OwnedFd::from_raw_fd(fd) };
    let mut list = libc::attrlist {
        bitmapcount: libc::ATTR_BIT_MAP_COUNT,
        reserved: 0,
        commonattr: libc::ATTR_CMN_RETURNED_ATTRS
            | libc::ATTR_CMN_NAME
            | libc::ATTR_CMN_OBJTYPE
            | libc::ATTR_CMN_MODTIME,
        volattr: 0,
        dirattr: 0,
        fileattr: libc::ATTR_FILE_DATALENGTH,
        forkattr: 0,
    };
    let mut buffer = vec![0u8; 128 * 1024];
    let mut files = Vec::new();
    let u32_at = |b: &[u8], at: usize| Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?));
    let i64_at = |b: &[u8], at: usize| Some(i64::from_le_bytes(b.get(at..at + 8)?.try_into().ok()?));
    loop {
        // 安全：list、buffer 在调用期间都在，长度给的是 buffer 的长度
        let count = unsafe {
            libc::getattrlistbulk(
                fd.as_raw_fd(),
                (&raw mut list).cast(),
                buffer.as_mut_ptr().cast(),
                buffer.len(),
                u64::from(libc::FSOPT_PACK_INVAL_ATTRS),
            )
        };
        if count < 0 {
            return None;
        }
        if count == 0 {
            return Some(files);
        }
        let mut at = 0usize;
        for _ in 0..count {
            let length = u32_at(&buffer, at)? as usize;
            let entry = buffer.get(at..at.checked_add(length)?)?;
            let name_at =
                24usize.checked_add_signed(i32::from_le_bytes(entry.get(24..28)?.try_into().ok()?) as isize)?;
            let name_length = u32_at(entry, 28)? as usize;
            let name = entry.get(name_at..name_at.checked_add(name_length)?)?;
            let name = name.strip_suffix(&[0]).unwrap_or(name);
            let kind = u32_at(entry, 32)?;
            let (seconds, nanos) = (i64_at(entry, 36)?, i64_at(entry, 44)?);
            // 文件夹这些没有大小那一样（实际给了的文件那一组里没有 DATALENGTH，整项也短 8 个字节）
            let has_size = u32_at(entry, 16)? & libc::ATTR_FILE_DATALENGTH != 0;
            if kind == REGULAR_FILE && has_size {
                let size = i64_at(entry, 52)?;
                let modified = u128::try_from(seconds).ok()? * 1_000_000_000 + u128::try_from(nanos).ok()?;
                files.push((name.to_vec(), u64::try_from(size).ok()?, modified));
            }
            at += length;
        }
    }
}

#[cfg(not(target_os = "macos"))]
fn bulk(_folder: &Path) -> Option<Vec<FileStamp>> {
    None
}

/// 拿种子：`cache` 存的是这个运行时、这个用户的就直接用；不是（或者没有、坏了）就跑一遍（[`build`]）再存。
/// 第二个是跑了的话跑出来的数。存不下只是下次再跑，照样答种子
pub fn seed(system: &Path, user: &str, cache: &Path, verbose: bool) -> (Arc<[u8]>, Option<Count>) {
    seed_known(system, fingerprint(system).as_deref(), user, cache, verbose)
}

/// 和 [`seed`] 一样，指纹（[`fingerprint`]）已经查过了
pub fn seed_known(
    system: &Path,
    print: Option<&str>,
    user: &str,
    cache: &Path,
    verbose: bool,
) -> (Arc<[u8]>, Option<Count>) {
    let identity = print.map(|print| format!("{print}\n{user}"));
    let kept = if is_registering() { None } else { std::fs::read(cache).ok() };
    if let (Some(identity), Some(file)) = (&identity, kept) {
        let key = identity.as_bytes();
        let header = MAGIC.len() + 4 + key.len();
        let fits = file.len() > header
            && &file[..MAGIC.len()] == MAGIC
            && file[MAGIC.len()..MAGIC.len() + 4] == (key.len() as u32).to_le_bytes()
            && &file[MAGIC.len() + 4..header] == key;
        if fits {
            return (Arc::from(&file[header..]), None);
        }
    }
    let (mut bytes, count) = build(system, user, verbose);
    if is_registering() {
        return (Arc::from(bytes), Some(count));
    }
    let scratch: PathBuf = cache.with_extension(format!("{}.registered", std::process::id()));
    match registered_for_real(system, &scratch) {
        Some(registered) => bytes = registered,
        None if verbose => eprintln!("底座：没能真的叫运行时的 dll 登记自己，只有脚本里的"),
        None => {}
    }
    if let Some(identity) = identity {
        let mut file = MAGIC.to_vec();
        file.extend_from_slice(&(identity.len() as u32).to_le_bytes());
        file.extend_from_slice(identity.as_bytes());
        file.extend_from_slice(&bytes);
        // 先写到旁边再换名字：几个进程一起写也不会读到写了一半的
        let temporary = cache.with_extension(format!("{}.tmp", std::process::id()));
        let saved = std::fs::write(&temporary, &file).and_then(|()| std::fs::rename(&temporary, cache));
        if let Err(e) = saved {
            let _ = std::fs::remove_file(&temporary);
            if verbose {
                eprintln!("底座：注册表的种子没存下（{}）：{e}", cache.display());
            }
        }
    }
    (Arc::from(bytes), Some(count))
}

#[cfg(test)]
mod tests {
    use super::*;
    use base_nt::registry::Registry;

    fn folder(name: &str) -> std::path::PathBuf {
        let folder = std::env::temp_dir().join(format!("keainie-rt-reg-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    #[test]
    fn files_that_are_not_dlls_are_skipped() {
        let folder = folder("skip");
        std::fs::write(folder.join("a.dll"), b"MZ but not really").unwrap();
        std::fs::write(folder.join("empty.dll"), b"").unwrap();
        let (bytes, count) = build(&folder, "S-1-5-21-1", false);
        assert_eq!(count, Count::default());
        assert!(Registry::new("S-1-5-21-1").attach_seed(bytes.into()), "空的种子也能接");
        assert_eq!(build(&folder.join("missing"), "S-1-5-21-1", false).1, Count::default());
        std::fs::remove_dir_all(&folder).unwrap();
    }

    /// 只叫 wine.inf 点名、文件夹里真有的，要上网装东西的不叫
    #[test]
    fn only_dlls_that_are_there_are_registered() {
        let root = folder("inf");
        let system = root.join("lib").join("wine").join("x86_64-windows");
        std::fs::create_dir_all(&system).unwrap();
        std::fs::create_dir_all(root.join("share").join("wine")).unwrap();
        for name in ["one.dll", "mscoree.dll", "other.dll"] {
            std::fs::write(system.join(name), b"MZ").unwrap();
        }
        assert!(to_register(&system).is_empty(), "没有 wine.inf");
        let inf = "[RegisterDllsSection]\n11,,one.dll,1\n11,,mscoree.dll,1\n11,,missing.dll,1\n";
        std::fs::write(root.join("share").join("wine").join("wine.inf"), inf).unwrap();
        assert_eq!(to_register(&system), ["one.dll"]);
        assert_eq!(registered_for_real(&system, &root.join("scratch")), None, "没有 regsvr32");
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 第一次跑、存下；第二次直接读；用户换了、文件坏了重跑
    #[test]
    fn the_seed_is_kept_per_runtime_and_user() {
        let folder = folder("cache");
        let system = folder.join("system32");
        std::fs::create_dir_all(&system).unwrap();
        let cache = folder.join("seed");
        let (first, built) = seed(&system, "S-1-5-21-1", &cache, false);
        assert!(built.is_some(), "第一次要跑");
        let (again, built) = seed(&system, "S-1-5-21-1", &cache, false);
        assert!(built.is_none(), "第二次直接读");
        assert_eq!(first, again);
        assert!(seed(&system, "S-1-5-21-2", &cache, false).1.is_some(), "用户换了重跑");
        std::fs::write(&cache, b"KNSEED03broken").unwrap();
        assert!(seed(&system, "S-1-5-21-2", &cache, false).1.is_some(), "坏了重跑");
        assert!(seed(&system, "S-1-5-21-2", &cache, false).1.is_none());
        std::fs::remove_dir_all(&folder).unwrap();
    }

    /// 运行时换了文件（顾问 2026-12-15）：原地覆盖一个文件（文件夹的修改时间不变）、加一个文件、删一个文件，都要重跑
    #[test]
    fn the_seed_follows_every_file_of_the_runtime() {
        let folder = folder("files");
        let system = folder.join("system32");
        std::fs::create_dir_all(&system).unwrap();
        std::fs::write(system.join("a.dll"), b"one").unwrap();
        let cache = folder.join("seed");
        let user = "S-1-5-21-1";
        assert!(seed(&system, user, &cache, false).1.is_some());
        assert!(seed(&system, user, &cache, false).1.is_none());
        let before = std::fs::metadata(&system).unwrap().modified().unwrap();
        // 原地覆盖：同一个文件写别的内容
        std::fs::write(system.join("a.dll"), b"two, longer").unwrap();
        assert_eq!(std::fs::metadata(&system).unwrap().modified().unwrap(), before, "文件夹的修改时间没变");
        assert!(seed(&system, user, &cache, false).1.is_some(), "原地覆盖要重跑");
        assert!(seed(&system, user, &cache, false).1.is_none());
        std::fs::write(system.join("b.dll"), b"new").unwrap();
        assert!(seed(&system, user, &cache, false).1.is_some(), "加了文件要重跑");
        std::fs::remove_file(system.join("b.dll")).unwrap();
        assert!(seed(&system, user, &cache, false).1.is_some(), "删了文件要重跑");
        std::fs::remove_dir_all(&folder).unwrap();
    }

    /// 一批批查和一个个查拿到的一样（普通文件；子文件夹、符号链接不算）
    #[test]
    fn both_ways_of_listing_agree() {
        let folder = folder("list");
        std::fs::write(folder.join("b.dll"), b"bb").unwrap();
        std::fs::write(folder.join("a.dll"), b"a").unwrap();
        std::fs::write(folder.join("中文.dll"), b"").unwrap();
        std::fs::create_dir(folder.join("sub")).unwrap();
        std::os::unix::fs::symlink(folder.join("a.dll"), folder.join("link.dll")).unwrap();
        let mut plain = one_by_one(&folder).unwrap();
        plain.sort();
        assert_eq!(
            plain.iter().map(|f| f.0.clone()).collect::<Vec<_>>(),
            [b"a.dll".to_vec(), b"b.dll".to_vec(), "中文.dll".as_bytes().to_vec()]
        );
        assert_eq!(files_of(&folder).unwrap(), plain);
        if cfg!(target_os = "macos") {
            let mut fast = bulk(&folder).unwrap();
            fast.sort();
            assert_eq!(fast, plain);
        }
        std::fs::remove_dir_all(&folder).unwrap();
    }

    /// 真的 dll：一个 dll 的注册脚本换了（原地覆盖成别的 dll 的内容），新的类查得到，旧的没了
    #[test]
    #[ignore = "要本机装了钉死的运行时，scripts/check-base.sh 会带上"]
    fn a_replaced_dll_brings_its_new_classes() {
        let ntdll = std::path::PathBuf::from(std::env::var_os("KEAINIE_BASE_NTDLL").expect("KEAINIE_BASE_NTDLL"));
        let runtime = ntdll.parent().unwrap();
        let folder = folder("replace");
        let system = folder.join("system32");
        std::fs::create_dir_all(&system).unwrap();
        let cache = folder.join("seed");
        let user = "S-1-5-21-1";
        let class = |seed: Arc<[u8]>, id: &str| {
            let registry = Registry::new(user);
            assert!(registry.attach_seed(seed));
            let name: Vec<u16> = format!(r"\Registry\Machine\Software\Classes\CLSID\{id}").encode_utf16().collect();
            registry.open(None, &name, 0).is_ok()
        };
        const ENUMERATOR: &str = "{BCDE0395-E52F-467C-8E3D-C4579291692E}";
        const DIRECT_SOUND: &str = "{47D4D946-62E8-11CF-93BC-444553540000}";
        std::fs::copy(runtime.join("mmdevapi.dll"), system.join("mmdevapi.dll")).unwrap();
        let (first, _) = seed(&system, user, &cache, false);
        assert!(class(first.clone(), ENUMERATOR) && !class(first, DIRECT_SOUND));
        std::fs::write(system.join("mmdevapi.dll"), std::fs::read(runtime.join("dsound.dll")).unwrap()).unwrap();
        let (second, built) = seed(&system, user, &cache, false);
        assert!(built.is_some(), "换了内容要重跑");
        assert!(class(second.clone(), DIRECT_SOUND) && !class(second, ENUMERATOR));
        std::fs::remove_dir_all(&folder).unwrap();
    }

    /// 真的运行时：带脚本的文件两百个上下，全都跑得成；种子接上以后 MMDeviceEnumerator 的类打得开
    #[test]
    #[ignore = "要本机装了钉死的运行时，scripts/check-base.sh 会带上"]
    fn the_runtime_registers_its_classes() {
        let ntdll = std::path::PathBuf::from(std::env::var_os("KEAINIE_BASE_NTDLL").expect("KEAINIE_BASE_NTDLL"));
        let started = std::time::Instant::now();
        let (bytes, count) = build(ntdll.parent().unwrap(), "S-1-5-21-1", true);
        eprintln!("{count:?}，{:?}，种子 {} 字节", started.elapsed(), bytes.len());
        assert!(count.files > 100, "{count:?}");
        assert_eq!(count.failed, 0, "{count:?}");
        let registry = Registry::new("S-1-5-21-1");
        let started = std::time::Instant::now();
        assert!(registry.attach_seed(bytes.into()));
        let name: Vec<u16> =
            r"\Registry\Machine\Software\Classes\CLSID\{BCDE0395-E52F-467C-8E3D-C4579291692E}\InprocServer32"
                .encode_utf16()
                .collect();
        assert!(registry.open(None, &name, 0).is_ok());
        eprintln!("接上、打开一把类的键 {:?}", started.elapsed());
        // 七百多个文件：两条路一样，一批批查快
        let runtime = ntdll.parent().unwrap();
        let started = std::time::Instant::now();
        let mut plain = one_by_one(runtime).unwrap();
        plain.sort();
        let slow = started.elapsed();
        let started = std::time::Instant::now();
        let fast = files_of(runtime).unwrap();
        eprintln!("{} 个文件：一个个查 {slow:?}，一批批查 {:?}", plain.len(), started.elapsed());
        assert_eq!(fast, plain);
    }
}
