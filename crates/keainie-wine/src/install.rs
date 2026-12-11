//! `keainie runtime install`：从钉死的官方地址下载 Wine，核对大小和 sha256，解压，写 manifest。
//! Keainie 自建的 Wine 还要从官方运行时复制依赖库（见 `Pin::deps_from`）。
//!
//! 可以重复运行：已经装好的直接返回；下载过、校验通过的压缩包会复用。
//! 先解压到隐藏的临时目录，全部成功后才改名成正式目录，中途失败不会留下半个运行时。
//! 用系统自带的 curl、shasum、tar，不引入额外依赖。

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{bail, Context, Result};
use keainie_core::runtime::MANIFEST_FILE;
use keainie_core::{Home, RuntimeKind, RuntimeManifest};

use crate::pins::{self, Pin};

#[derive(Debug)]
pub enum Outcome {
    AlreadyInstalled(PathBuf),
    Installed(PathBuf),
}

/// `quiet` 为 true 时不显示 curl 的进度条（给 `--json` 用）。
pub fn install(home: &Home, pin: &Pin, quiet: bool) -> Result<Outcome> {
    home.ensure()?;
    let dest = home.runtimes().join(pin.id);
    if dest.join(MANIFEST_FILE).exists() {
        let m = RuntimeManifest::load(&dest)?;
        if m.sha256 == pin.sha256 && dest.join(&m.entry).is_file() {
            return Ok(Outcome::AlreadyInstalled(dest));
        }
        bail!("{} 已存在，但和钉死的版本对不上；确认不需要后删掉这个目录再装", dest.display());
    }

    // 依赖库、Mono 和 Gecko 来自官方运行时：先确保它装好了（已装好时这一步只是核对）。
    let deps = match pin.deps_from {
        None => None,
        Some(dep_id) => {
            let dep = pins::find(dep_id).with_context(|| format!("{} 依赖的运行时 {dep_id} 没有钉死版本", pin.id))?;
            let dir = match install(home, dep, quiet)? {
                Outcome::AlreadyInstalled(d) | Outcome::Installed(d) => d,
            };
            let m = RuntimeManifest::load(&dir)?;
            Some((lib_dir(&dir, &m.entry), share_dir(&dir, &m.entry)))
        }
    };

    let archive = fetch(home, pin, quiet)?;

    let staging = home.runtimes().join(format!(".{}.staging", pin.id));
    if staging.exists() {
        std::fs::remove_dir_all(&staging).with_context(|| format!("清理 {} 失败", staging.display()))?;
    }
    std::fs::create_dir_all(&staging)?;
    let status = Command::new("/usr/bin/tar")
        .arg("-xJf")
        .arg(&archive)
        .arg("-C")
        .arg(&staging)
        .status()
        .context("运行 tar 失败")?;
    if !status.success() {
        bail!("解压 {} 失败（tar 退出码 {status}）", archive.display());
    }

    let entry = find_wine_entry(&staging)
        .with_context(|| format!("在解压出的文件里没找到 wine 程序（{}）", staging.display()))?;
    if let Some((from_lib, from_share)) = &deps {
        let n = copy_dylibs(from_lib, &lib_dir(&staging, &entry))?;
        if n == 0 {
            bail!("在 {} 里没找到依赖库", from_lib.display());
        }
        // 版本对不上时 Wine 不会用它们，Keainie 也会照旧禁用（见 features::probe），所以照搬不会出问题。
        copy_addons(from_share, &share_dir(&staging, &entry))?;
    }
    let manifest = RuntimeManifest {
        id: pin.id.to_string(),
        kind: RuntimeKind::Wine,
        version: pin.version.to_string(),
        source: pin.url.to_string(),
        sha256: pin.sha256.to_string(),
        entry,
    };
    let mut text = serde_json::to_string_pretty(&manifest)?;
    text.push('\n');
    std::fs::write(staging.join(MANIFEST_FILE), text)?;
    std::fs::rename(&staging, &dest)
        .with_context(|| format!("把 {} 改名为 {} 失败", staging.display(), dest.display()))?;
    // 装好以后不再需要下载包（依赖库也是从装好的目录复制，不读包），删掉省空间；要重装时再下载。
    let _ = std::fs::remove_file(&archive);
    Ok(Outcome::Installed(dest))
}

/// 清掉下载缓存（`~/.keainie/cache` 里的下载包和没下完的 `.part`）。都能重新下载，所以直接删。
/// 返回删掉的文件名和总字节数；缓存目录不存在也算成功。
pub fn clean_cache(home: &Home) -> Result<(Vec<String>, u64)> {
    let dir = home.cache();
    let mut removed = Vec::new();
    let mut freed = 0;
    let entries = match std::fs::read_dir(&dir) {
        Ok(e) => e,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok((removed, 0)),
        Err(e) => return Err(e).with_context(|| format!("读取 {} 失败", dir.display())),
    };
    for entry in entries {
        let entry = entry?;
        let meta = entry.metadata()?;
        // 只删文件，不进子目录，也不跟着符号链接走。
        if !meta.is_file() {
            continue;
        }
        std::fs::remove_file(entry.path()).with_context(|| format!("删除 {} 失败", entry.path().display()))?;
        freed += meta.len();
        removed.push(entry.file_name().to_string_lossy().into_owned());
    }
    removed.sort();
    Ok((removed, freed))
}

/// 运行时的 `lib` 目录：入口 `…/bin/wine` 往上两层再进 `lib`。
fn lib_dir(root: &Path, entry: &Path) -> PathBuf {
    let bin = root.join(entry);
    bin.parent().and_then(Path::parent).map(|p| p.join("lib")).unwrap_or_else(|| root.join("lib"))
}

/// 运行时的 `share/wine` 目录：Mono 和 Gecko 放在它下面。
fn share_dir(root: &Path, entry: &Path) -> PathBuf {
    lib_dir(root, entry).with_file_name("share").join("wine")
}

/// 把 `from` 下的 `mono/`、`gecko/` 整个复制到 `to`（APFS 上 `std::fs::copy` 是克隆，不多占空间）。
/// 目标已经有的子目录不动。返回复制了几个子目录。
fn copy_addons(from: &Path, to: &Path) -> Result<usize> {
    let mut n = 0;
    for sub in ["mono", "gecko"] {
        let (src, dst) = (from.join(sub), to.join(sub));
        if src.is_dir() && dst.symlink_metadata().is_err() {
            copy_tree(&src, &dst).with_context(|| format!("复制 {} 失败", src.display()))?;
            n += 1;
        }
    }
    Ok(n)
}

/// 递归复制目录，符号链接原样保留。
fn copy_tree(from: &Path, to: &Path) -> Result<()> {
    std::fs::create_dir_all(to)?;
    for e in std::fs::read_dir(from)?.flatten() {
        let (src, dst) = (e.path(), to.join(e.file_name()));
        let ft = src.symlink_metadata()?.file_type();
        if ft.is_symlink() {
            std::os::unix::fs::symlink(std::fs::read_link(&src)?, &dst)?;
        } else if ft.is_dir() {
            copy_tree(&src, &dst)?;
        } else {
            std::fs::copy(&src, &dst)?;
        }
    }
    Ok(())
}

/// 把 `from` 目录里的 `*.dylib`（普通文件和符号链接，原样保留链接）复制到 `to`，返回复制了几个。
/// 已经存在的同名文件先删掉再复制，所以可以重复运行。
fn copy_dylibs(from: &Path, to: &Path) -> Result<usize> {
    std::fs::create_dir_all(to)?;
    let mut n = 0;
    let rd = std::fs::read_dir(from).with_context(|| format!("读取 {} 失败", from.display()))?;
    for e in rd.flatten() {
        let name = e.file_name();
        if !name.to_string_lossy().ends_with(".dylib") {
            continue;
        }
        let src = e.path();
        let dst = to.join(&name);
        if dst.symlink_metadata().is_ok() {
            std::fs::remove_file(&dst).with_context(|| format!("删除 {} 失败", dst.display()))?;
        }
        let meta = src.symlink_metadata()?;
        if meta.file_type().is_symlink() {
            std::os::unix::fs::symlink(std::fs::read_link(&src)?, &dst)
        } else {
            std::fs::copy(&src, &dst).map(|_| ())
        }
        .with_context(|| format!("复制 {} 失败", src.display()))?;
        n += 1;
    }
    Ok(n)
}

/// 下载到 `cache/`，核对大小和 sha256。已有且校验通过的文件直接复用。
pub(crate) fn fetch(home: &Home, pin: &Pin, quiet: bool) -> Result<PathBuf> {
    let file_name = pin.url.rsplit('/').next().context("下载地址里没有文件名")?;
    let archive = home.cache().join(file_name);
    if archive.exists() && verify(&archive, pin).is_ok() {
        return Ok(archive);
    }
    let part = home.cache().join(format!("{file_name}.part"));
    let mut curl = Command::new("/usr/bin/curl");
    curl.args(["--fail", "--location", "--retry", "3", "--proto", "=https", "--tlsv1.2", "--output"])
        .arg(&part)
        .arg(pin.url);
    curl.arg(if quiet { "--silent" } else { "--progress-bar" });
    if quiet {
        curl.stderr(Stdio::null());
    }
    let status = curl.status().context("运行 curl 失败")?;
    if !status.success() {
        bail!("下载 {} 失败（curl 退出码 {status}）", pin.url);
    }
    if let Err(e) = verify(&part, pin) {
        let _ = std::fs::remove_file(&part);
        return Err(e.context("下载的文件没通过校验，已删除"));
    }
    std::fs::rename(&part, &archive)?;
    Ok(archive)
}

fn verify(file: &Path, pin: &Pin) -> Result<()> {
    let size = std::fs::metadata(file)?.len();
    if size != pin.size_bytes {
        bail!("大小不对：应为 {} 字节，实际 {size} 字节", pin.size_bytes);
    }
    let got = sha256_file(file)?;
    if got != pin.sha256 {
        bail!("sha256 不对：应为 {}，实际 {got}", pin.sha256);
    }
    Ok(())
}

pub fn sha256_file(file: &Path) -> Result<String> {
    let out = Command::new("/usr/bin/shasum").args(["-a", "256"]).arg(file).output().context("运行 shasum 失败")?;
    if !out.status.success() {
        bail!("shasum 计算 {} 失败", file.display());
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let hash = text.split_whitespace().next().unwrap_or_default().to_ascii_lowercase();
    if hash.len() != 64 {
        bail!("shasum 输出看不懂：{text}");
    }
    Ok(hash)
}

/// 找 Wine 的入口程序，返回相对于 `root` 的路径。认两种结构：官方 macOS 构建的应用包
/// `…/Contents/Resources/wine/bin/wine`，以及 Keainie 自建运行时的 `…/bin/wine`（旁边要有 `lib/wine`）。
/// 只往下找 6 层，避免在大目录里乱逛。
pub fn find_wine_entry(root: &Path) -> Option<PathBuf> {
    let mut frontier = vec![root.to_path_buf()];
    for _ in 0..6 {
        let mut next = Vec::new();
        for dir in frontier {
            let bundle = dir.join("Contents/Resources/wine/bin/wine");
            let plain = dir.join("bin/wine");
            let found = if bundle.is_file() {
                Some(bundle)
            } else if plain.is_file() && dir.join("lib/wine").is_dir() {
                Some(plain)
            } else {
                None
            };
            if let Some(entry) = found {
                return entry.strip_prefix(root).ok().map(Path::to_path_buf);
            }
            if let Ok(rd) = std::fs::read_dir(&dir) {
                let mut subdirs: Vec<PathBuf> = rd.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
                subdirs.sort();
                next.extend(subdirs);
            }
        }
        frontier = next;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_cache_removes_files_only() {
        let root = std::env::temp_dir().join(format!("keainie-cache-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let home = Home::at(root.clone());
        // 缓存目录不存在也算成功
        assert_eq!(clean_cache(&home).unwrap(), (vec![], 0));
        std::fs::create_dir_all(home.cache().join("keep-dir")).unwrap();
        std::fs::write(home.cache().join("a.tar.xz"), b"12345").unwrap();
        std::fs::write(home.cache().join("b.pkg.part"), b"123").unwrap();
        let (removed, freed) = clean_cache(&home).unwrap();
        assert_eq!(removed, vec!["a.tar.xz".to_string(), "b.pkg.part".to_string()]);
        assert_eq!(freed, 8);
        assert!(home.cache().join("keep-dir").is_dir());
        assert_eq!(clean_cache(&home).unwrap().1, 0);
        std::fs::remove_dir_all(&root).unwrap();
    }

    fn tmp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("keainie-install-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn finds_entry_in_app_bundle() {
        let root = tmp("entry");
        let bin = root.join("Wine Stable.app/Contents/Resources/wine/bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(bin.join("wine"), b"x").unwrap();
        assert_eq!(find_wine_entry(&root), Some(PathBuf::from("Wine Stable.app/Contents/Resources/wine/bin/wine")));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn finds_entry_in_plain_layout() {
        let root = tmp("plain");
        let top = root.join("keainie-wine-cx26.3.0");
        std::fs::create_dir_all(top.join("bin")).unwrap();
        std::fs::write(top.join("bin/wine"), b"x").unwrap();
        // 没有 lib/wine 的 bin/wine 不算（可能只是同名的别的东西）。
        assert_eq!(find_wine_entry(&root), None);
        std::fs::create_dir_all(top.join("lib/wine")).unwrap();
        assert_eq!(find_wine_entry(&root), Some(PathBuf::from("keainie-wine-cx26.3.0/bin/wine")));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn copies_dylibs_and_keeps_links() {
        let root = tmp("dylibs");
        let from = root.join("official/Contents/Resources/wine/lib");
        std::fs::create_dir_all(from.join("wine")).unwrap();
        std::fs::write(from.join("libz.1.3.1.dylib"), b"z").unwrap();
        std::os::unix::fs::symlink("libz.1.3.1.dylib", from.join("libz.dylib")).unwrap();
        std::fs::write(from.join("README"), b"not a dylib").unwrap();
        let entry = PathBuf::from("keainie-wine/bin/wine");
        let to = lib_dir(&root, &entry);
        assert_eq!(to, root.join("keainie-wine/lib"));
        for _ in 0..2 {
            // 第二次覆盖已有文件，结果一样。
            assert_eq!(copy_dylibs(&from, &to).unwrap(), 2);
        }
        assert_eq!(std::fs::read(to.join("libz.1.3.1.dylib")).unwrap(), b"z");
        assert_eq!(std::fs::read_link(to.join("libz.dylib")).unwrap(), PathBuf::from("libz.1.3.1.dylib"));
        assert!(!to.join("README").exists());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn copies_mono_and_gecko_once() {
        let root = tmp("addons");
        let from = root.join("official/share/wine");
        let mono = from.join("mono/wine-mono-10.4.1/lib");
        std::fs::create_dir_all(&mono).unwrap();
        std::fs::write(mono.join("mscorlib.dll"), b"m").unwrap();
        std::os::unix::fs::symlink("mscorlib.dll", mono.join("link.dll")).unwrap();
        std::fs::create_dir_all(from.join("gecko/wine-gecko-2.47.4-x86_64")).unwrap();
        std::fs::create_dir_all(from.join("fonts")).unwrap();
        let entry = PathBuf::from("keainie-wine/bin/wine");
        let to = share_dir(&root, &entry);
        assert_eq!(to, root.join("keainie-wine/share/wine"));

        assert_eq!(copy_addons(&from, &to).unwrap(), 2);
        let copied = to.join("mono/wine-mono-10.4.1/lib");
        assert_eq!(std::fs::read(copied.join("mscorlib.dll")).unwrap(), b"m");
        assert_eq!(std::fs::read_link(copied.join("link.dll")).unwrap(), PathBuf::from("mscorlib.dll"));
        assert!(to.join("gecko/wine-gecko-2.47.4-x86_64").is_dir());
        assert!(!to.join("fonts").exists());
        // 已经有了就不再复制，可以重复运行。
        assert_eq!(copy_addons(&from, &to).unwrap(), 0);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn no_entry() {
        let root = tmp("none");
        assert_eq!(find_wine_entry(&root), None);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn sha256_known_value() {
        let root = tmp("sha");
        let f = root.join("abc");
        std::fs::write(&f, b"abc").unwrap();
        assert_eq!(sha256_file(&f).unwrap(), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        let pin =
            Pin { id: "t", version: "t", url: "https://x/abc", sha256: "00", size_bytes: 3, note: "", deps_from: None };
        assert!(verify(&f, &pin).unwrap_err().to_string().contains("sha256"));
        std::fs::remove_dir_all(&root).unwrap();
    }
}
