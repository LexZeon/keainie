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
//!   之后的进程只读这个文件。运行时的文件夹换了（路径、修改时间）、用户换了就重跑。
//! - 32 位的（`Wow6432Node`）还没做。

use std::path::Path;
use std::sync::Arc;

use base_nt::registrar;

/// 跑完的数：几个文件带脚本、几段脚本、几段没跑成（写法不认得、写注册表出错）
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Count {
    pub files: usize,
    pub scripts: usize,
    pub failed: usize,
}

/// 只读地映射一个文件，用完解除
struct Mapped {
    at: *mut libc::c_void,
    len: usize,
}

impl Mapped {
    fn new(file: &std::fs::File) -> Option<Mapped> {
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

    fn bytes(&self) -> &[u8] {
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

/// 种子文件开头：认得的格式，后面跟「是哪个运行时、哪个用户的」那段字的长度和字
const MAGIC: &[u8; 8] = b"KNSEED01";

/// 这一份种子是谁的：运行时 dll 文件夹的完整路径、它的修改时间、用户
fn identity(system: &Path, user: &str) -> Option<String> {
    let folder = std::fs::canonicalize(system).ok()?;
    let modified = std::fs::metadata(&folder).ok()?.modified().ok()?;
    let nanos = modified.duration_since(std::time::UNIX_EPOCH).ok()?.as_nanos();
    Some(format!("{}\n{nanos}\n{user}", folder.display()))
}

/// 拿种子：`cache` 存的是这个运行时、这个用户的就直接用；不是（或者没有、坏了）就跑一遍（[`build`]）再存。
/// 第二个是跑了的话跑出来的数。存不下只是下次再跑，照样答种子
pub fn seed(system: &Path, user: &str, cache: &Path, verbose: bool) -> (Arc<[u8]>, Option<Count>) {
    let identity = identity(system, user);
    if let (Some(identity), Ok(file)) = (&identity, std::fs::read(cache)) {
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
    let (bytes, count) = build(system, user, verbose);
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
        std::fs::write(&cache, b"KNSEED01broken").unwrap();
        assert!(seed(&system, "S-1-5-21-2", &cache, false).1.is_some(), "坏了重跑");
        assert!(seed(&system, "S-1-5-21-2", &cache, false).1.is_none());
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
    }
}
