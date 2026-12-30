//! 压缩包（.zip .7z .rar）：用系统自带的 bsdtar（libarchive）解压到旁边的文件夹，找里面的程序（B50c，ADR 0059）。
//!
//! 实测（macOS 27.2.1，libarchive 3.7.4）：
//! - 带 `..` 的条目不解，开头的 `/` 去掉，不会解到文件夹外面；
//! - 有密码的压缩包：没有终端时 tar 自己重试后失败（错误里有 passphrase）；
//! - Windows 上做的 zip 文件名常是本地代码页（简体中文是 GBK）、没有 UTF-8 标记：不加参数时解压失败
//!   （Illegal byte sequence），加 `--options hdrcharset=CP936` 就对了。7z、RAR 的文件名本来就是 Unicode。
//! - tar 不会把压缩包的「从网上下载」标记（com.apple.quarantine）传给解出来的文件（访达的归档实用工具会传）。
//!   不补上的话，压缩包里夹带的 Mac 程序、脚本解出来就没有 Gatekeeper 检查了，所以解压后照样写上（顾问审查 9651f0b）。

use std::fs;
use std::io::{ErrorKind, IsTerminal, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{bail, Context, Result};
use serde::Serialize;

const TAR: &str = "/usr/bin/tar";
/// 解压出来的文件夹里记一下是从哪个压缩包解出来的，再打开同一个压缩包时不再解一遍。
const MARKER: &str = ".keainie-archive.json";

/// 压缩包解压到哪里、运行里面的哪个程序。
#[derive(Debug, Clone, Serialize)]
pub struct Unpacked {
    /// 解压到的文件夹（还没解压时是要解压到的位置）。
    pub dest: PathBuf,
    /// 要运行的程序；没有或者有好几个、定不下来时为空，看 `candidates`。
    pub program: Option<PathBuf>,
    /// 已经解压好（false：只是预览，路径是打算用的）。
    pub extracted: bool,
    /// 里面的 Windows 程序（相对 `dest` 的路径，最多两层）。
    pub candidates: Vec<String>,
    /// zip 文件名用的 Windows 代码页（不是 UTF-8 时才有）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub charset: Option<String>,
    /// 解压出来的总大小（字节，按压缩包里写的；已经解压好的是 0）。
    pub size: u64,
}

/// 解压出来超过这么大时提醒一句。
pub const BIG: u64 = 20 << 30;

/// 准备压缩包：解压过的（文件夹里有记号）直接用；`extract` 为 false 时只看目录不解压。
pub fn unpack(archive: &Path, extract: bool) -> Result<Unpacked> {
    let stem = stem(archive);
    if let Some(dest) = already_unpacked(archive) {
        return found(dest, &stem, None);
    }
    let charset = zip_charset(archive)?;
    let (entries, size) = list(archive, charset.as_deref())?;
    // 压缩炸弹、磁盘快满：按压缩包里写的大小先算一下（预览时就能说）
    let parent = archive.parent().with_context(|| tr!("archive.no_parent"))?;
    if let Some(free) = free_space(parent) {
        if size > free / 10 * 9 {
            bail!(crate::Advice::Space.reason(tr!(
                "archive.not_enough_space",
                archive.display(),
                human(size),
                parent.display(),
                human(free)
            )));
        }
    }
    if !extract {
        let (_, rel) = strip_root(&entries);
        let dest = free_dest(archive)?;
        let candidates = choose(&rel, &stem);
        let program = (candidates.len() == 1).then(|| dest.join(&candidates[0]));
        return Ok(Unpacked { dest, program, extracted: false, candidates: exes(&rel), charset, size });
    }
    let dest = extract_to(archive, charset.as_deref())?;
    Ok(Unpacked { size, ..found(dest, &stem, charset)? })
}

/// 给人看的大小。
pub fn human(bytes: u64) -> String {
    if bytes >= 1 << 30 {
        tr!("cli.size.gb", format!("{:.1}", bytes as f64 / (1u64 << 30) as f64))
    } else {
        tr!("cli.size.mb", bytes.div_ceil(1 << 20))
    }
}

/// 文件夹所在磁盘的剩余空间（`df -Pk`）；读不出来时返回 None，不挡解压。
fn free_space(dir: &Path) -> Option<u64> {
    let out = Command::new("/bin/df").arg("-Pk").arg(dir).stdin(Stdio::null()).output().ok()?;
    df_available(&String::from_utf8_lossy(&out.stdout))
}

/// `df -Pk` 输出里的剩余 KB：「使用率%」那一列前面那个数。设备名、挂载点里可能有空格，不按列号数。
fn df_available(text: &str) -> Option<u64> {
    let line = text.lines().nth(1)?;
    let words: Vec<&str> = line.split_whitespace().collect();
    let pct = words
        .iter()
        .position(|w| w.len() > 1 && w.ends_with('%') && w[..w.len() - 1].bytes().all(|b| b.is_ascii_digit()))?;
    words.get(pct.checked_sub(1)?)?.parse::<u64>().ok().map(|kb| kb * 1024)
}

/// 解压好的文件夹里找程序。
fn found(dest: PathBuf, stem: &str, charset: Option<String>) -> Result<Unpacked> {
    let rel = walk(&dest);
    let picks = choose(&rel, stem);
    let program = match picks.as_slice() {
        [one] => {
            let root = dest.canonicalize()?;
            let p = dest.join(one).canonicalize()?;
            // 符号链接不能指到文件夹外面
            Some(p).filter(|p| p.starts_with(&root))
        }
        _ => None,
    };
    Ok(Unpacked { dest, program, extracted: true, candidates: exes(&rel), charset, size: 0 })
}

fn stem(archive: &Path) -> String {
    archive
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .filter(|s| !matches!(s.as_str(), "" | "." | ".."))
        .unwrap_or_else(|| "解压".into()) // 不是界面文字
}

/// 运行 tar：固定用 UTF-8 的区域设置，文件名按 UTF-8 输出、写盘。
fn tar(charset: Option<&str>) -> Command {
    let mut c = Command::new(TAR);
    c.env("LC_ALL", "en_US.UTF-8").stdin(Stdio::null());
    if let Some(cs) = charset {
        c.args(["--options", &format!("hdrcharset={cs}")]);
    }
    c
}

/// 压缩包里的文件（不含文件夹，按 `/` 分隔）和解压出来的总大小。
fn list(archive: &Path, charset: Option<&str>) -> Result<(Vec<String>, u64)> {
    let out = tar(charset)
        .args(["--numeric-owner", "-tvf"])
        .arg(archive)
        .output()
        .with_context(|| tr!("archive.tar_failed"))?;
    if !out.status.success() {
        bail!("{}", failure(archive, &out.stderr));
    }
    let mut size = 0u64;
    let mut names = Vec::new();
    for line in std::str::from_utf8(&out.stdout).with_context(|| tr!("archive.unreadable_names"))?.lines() {
        let (bytes, name) = parse_tv(line).with_context(|| tr!("archive.unreadable_listing"))?;
        if !line.starts_with(['-', 'd']) {
            bail!(tr!("archive.special_entry"));
        }
        let name = relative_name(&name)?;
        if line.starts_with('-') {
            if name.is_empty() {
                bail!(tr!("archive.empty_name"));
            }
            size = size.saturating_add(bytes);
            names.push(name);
        }
    }
    Ok((names, size))
}

/// 预览和解压接受同样的相对路径。系统 tar 在列目录时也会用反斜杠转义不可打印的字符。
fn relative_name(name: &str) -> Result<String> {
    let parts: Vec<_> = name.split('/').filter(|s| !s.is_empty() && *s != ".").collect();
    let drive = parts.first().is_some_and(|s| {
        let bytes = s.as_bytes();
        bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
    });
    if name.starts_with('/')
        || name.contains('\\')
        || name.chars().any(char::is_control)
        || parts.contains(&"..")
        || drive
    {
        bail!(tr!("archive.invalid_path"));
    }
    Ok(parts.join("/"))
}

/// `tar -tv` 的一行：权限、链接数、属主、属组、大小、月、日、时间（或年份），然后是名字；
/// 符号链接后面有 ` -> 目标`，硬链接有 ` link to 目标`。
fn parse_tv(line: &str) -> Option<(u64, String)> {
    let mut rest = line;
    let mut fields = Vec::with_capacity(8);
    for _ in 0..8 {
        rest = rest.trim_start();
        let end = rest.find(char::is_whitespace)?;
        fields.push(&rest[..end]);
        rest = &rest[end..];
    }
    let mut name = rest.strip_prefix(' ')?;
    match fields[0].chars().next()? {
        'l' => name = name.split_once(" -> ").map_or(name, |(n, _)| n),
        'h' => name = name.split_once(" link to ").map_or(name, |(n, _)| n),
        _ => {}
    }
    Some((fields[4].parse().ok()?, name.to_string()))
}

/// zip 的文件名不是 UTF-8 时用哪个代码页。
fn zip_charset(archive: &Path) -> Result<Option<String>> {
    if !archive.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip")) {
        return Ok(None);
    }
    let out = tar(None).arg("-tf").arg(archive).output().with_context(|| tr!("archive.tar_failed"))?;
    if !out.status.success() {
        bail!("{}", failure(archive, &out.stderr));
    }
    if std::str::from_utf8(&out.stdout).is_ok() {
        return Ok(None);
    }
    let langs = Command::new("/usr/bin/defaults").args(["read", "-g", "AppleLanguages"]).output();
    let langs = langs.map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
    let langs: Vec<&str> = langs.split(['(', ')', ',', '"', '\n', ' ']).filter(|s| !s.is_empty()).collect();
    Ok(Some(codepage_for(&langs).to_string()))
}

/// 用户在 Mac 上设置的语言里，第一个有 Windows 本地代码页的（和 Windows 按系统区域定代码页一样）；都没有用 437。
/// iconv 认得这些名字（`iconv -l`）。
fn codepage_for(langs: &[&str]) -> &'static str {
    langs
        .iter()
        .find_map(|l| {
            let l = l.to_ascii_lowercase();
            let is = |p: &str| l == p || l.starts_with(&format!("{p}-"));
            let any = |ps: &[&str]| ps.iter().any(|p| is(p));
            // Windows 按区域用的 OEM 代码页（zip 文件名用它）；英语排在前面的双语用户，跳过英语看下一个语言
            if any(&["zh-hant", "zh-tw", "zh-hk", "zh-mo"]) {
                Some("CP950")
            } else if is("zh") {
                Some("CP936")
            } else if is("ja") {
                Some("CP932")
            } else if is("ko") {
                Some("CP949")
            } else if any(&["ru", "uk", "be", "bg"]) {
                Some("CP866")
            } else if any(&["pl", "cs", "sk", "hu", "sl", "hr", "ro", "bs"]) {
                Some("CP852")
            } else if any(&["de", "fr", "es", "it", "pt", "nl", "ca", "da", "sv", "nb", "no", "nn", "fi", "is"]) {
                Some("CP850")
            } else if is("tr") {
                Some("CP857")
            } else if is("el") {
                Some("CP737")
            } else if is("he") {
                Some("CP862")
            } else {
                None
            }
        })
        .unwrap_or("CP437")
}

/// tar 失败时给人看的原因。
fn failure(archive: &Path, stderr: &[u8]) -> String {
    let err = String::from_utf8_lossy(stderr);
    if err.to_ascii_lowercase().contains("passphrase") {
        return tr!("archive.password_required", archive.display());
    }
    let first: Vec<&str> = err.lines().filter(|l| !l.trim().is_empty()).take(3).collect();
    tr!("archive.extract_failed", archive.display(), first.join(&tr!("archive.error_separator")))
}

/// 解压到压缩包旁边：先解到一个临时文件夹，只有一个顶层文件夹时把它拿出来（和访达的归档实用工具一样），
/// 再改成压缩包的名字；重名时加 2、3。
fn extract_to(archive: &Path, charset: Option<&str>) -> Result<PathBuf> {
    let parent = archive.parent().with_context(|| tr!("archive.no_parent"))?;
    // 只清理由这次调用独占创建的目录，其他解压任务和上次中断的目录都不能动。
    let staging = create_staging(parent)?;
    let result = extract_owned(archive, charset, &staging);
    let cleanup = fs::remove_dir_all(&staging);
    match result {
        Ok(dest) => {
            cleanup?;
            Ok(dest)
        }
        Err(err) => Err(err),
    }
}

fn create_staging(parent: &Path) -> Result<PathBuf> {
    for n in 0..1000 {
        let path = parent.join(format!(".keainie-unpacking-{}-{n}", std::process::id()));
        match fs::DirBuilder::new().mode(0o700).create(&path) {
            Ok(()) => return Ok(path),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e).with_context(|| tr!("archive.temp_folder_failed", parent.display())),
        }
    }
    bail!(tr!("archive.temp_names_taken"))
}

fn extract_owned(archive: &Path, charset: Option<&str>, staging: &Path) -> Result<PathBuf> {
    let tree = staging.join("files");
    fs::create_dir(&tree)?;
    if std::io::stderr().is_terminal() {
        eprintln!("{}", tr!("archive.extracting", archive.display()));
    }
    let out = tar(charset)
        .args([
            "--no-same-owner",
            "--no-same-permissions",
            "--no-mac-metadata",
            "--no-xattrs",
            "--no-acls",
            "--no-fflags",
            "-xf",
        ])
        .arg(archive)
        .arg("-C")
        .arg(&tree)
        .output()
        .with_context(|| tr!("archive.tar_failed"))?;
    if !out.status.success() {
        bail!("{}", failure(archive, &out.stderr));
    }
    check_extracted_types(&tree)?;
    let children: Vec<_> = fs::read_dir(&tree)?.collect::<std::io::Result<_>>()?;
    let root = match children.as_slice() {
        [one] if one.file_type()?.is_dir() => one.path(),
        _ => tree,
    };
    // 在发布前独占创建记号。交给文件系统判断同名，兼容大小写和 Unicode 等价的卷。
    let meta = fs::metadata(archive)?;
    let marker = serde_json::json!({ "archive": archive, "size": meta.len(), "modified": mtime(&meta) });
    fs::File::create_new(root.join(MARKER))
        .with_context(|| tr!("archive.marker_failed"))?
        .write_all(marker.to_string().as_bytes())?;
    copy_quarantine(archive, &root)?;
    for dest in destinations(archive)? {
        match fs::create_dir(&dest) {
            Ok(()) => {
                if let Err(err) = fs::rename(&root, &dest) {
                    let _ = fs::remove_dir(&dest);
                    return Err(err.into());
                }
                return Ok(dest);
            }
            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.into()),
        }
    }
    bail!(tr!("archive.dest_names_taken", archive.display()))
}

/// 解压后的真实条目也要检查，不能只依赖 tar 面向人的目录输出。
fn check_extracted_types(root: &Path) -> Result<()> {
    let mut dirs = vec![root.to_owned()];
    while let Some(dir) = dirs.pop() {
        if !fs::symlink_metadata(&dir)?.is_dir() {
            bail!(tr!("archive.folder_expected"));
        }
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let meta = fs::symlink_metadata(entry.path())?;
            if meta.is_dir() {
                dirs.push(entry.path());
            } else if !meta.is_file() || meta.nlink() != 1 {
                bail!(tr!("archive.special_file_extracted"));
            }
        }
    }
    Ok(())
}

const QUARANTINE: &str = "com.apple.quarantine";

/// 把压缩包的 quarantine 值写到 `dest` 和里面的所有东西上；压缩包没有就不写。写不上时报错（解出来的会删掉）。
fn copy_quarantine(archive: &Path, dest: &Path) -> Result<()> {
    let Some(value) = quarantine(archive) else { return Ok(()) };
    let out = Command::new("/usr/bin/xattr")
        .args(["-w", "-r", "-s", QUARANTINE, &value])
        .arg(dest)
        .stdin(Stdio::null())
        .output()
        .with_context(|| tr!("archive.xattr_failed"))?;
    if !out.status.success() {
        bail!(tr!("archive.quarantine_failed", String::from_utf8_lossy(&out.stderr).trim()));
    }
    Ok(())
}

/// 文件的 quarantine 值（不顺着符号链接）。
fn quarantine(path: &Path) -> Option<String> {
    let out =
        Command::new("/usr/bin/xattr").args(["-s", "-p", QUARANTINE]).arg(path).stdin(Stdio::null()).output().ok()?;
    let v = String::from_utf8(out.stdout).ok()?.trim_end_matches('\n').to_string();
    (out.status.success() && !v.is_empty()).then_some(v)
}

fn mtime(meta: &std::fs::Metadata) -> u64 {
    meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or(0)
}

/// 压缩包旁边还没被占用的文件夹名：`<名字>`、`<名字> 2`……
fn free_dest(archive: &Path) -> Result<PathBuf> {
    destinations(archive)?
        .find(|p| fs::symlink_metadata(p).is_err_and(|e| e.kind() == ErrorKind::NotFound))
        .with_context(|| tr!("archive.dest_names_taken", archive.display()))
}

fn destinations(archive: &Path) -> Result<impl Iterator<Item = PathBuf> + '_> {
    let parent = archive.parent().with_context(|| tr!("archive.no_parent"))?;
    let stem = stem(archive);
    Ok((1..100).map(move |k| parent.join(if k == 1 { stem.clone() } else { format!("{stem} {k}") })))
}

/// 以前从同一个压缩包（路径、大小、修改时间都一样）解出来的文件夹。
fn already_unpacked(archive: &Path) -> Option<PathBuf> {
    let meta = fs::metadata(archive).ok()?;
    destinations(archive).ok()?.find(|d| {
        let marker = d.join(MARKER);
        if !fs::symlink_metadata(d).is_ok_and(|m| m.is_dir())
            || !fs::symlink_metadata(&marker).is_ok_and(|m| m.is_file() && m.nlink() == 1)
        {
            return false;
        }
        let Ok(text) = fs::read_to_string(marker) else { return false };
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) else { return false };
        v["archive"].as_str().map(Path::new) == Some(archive)
            && v["size"].as_u64() == Some(meta.len())
            && v["modified"].as_u64() == Some(mtime(&meta))
    })
}

/// 文件夹里的文件（最多两层，不跟随符号链接），相对路径。
fn walk(dir: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let Ok(top) = std::fs::read_dir(dir) else { return out };
    for e in top.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        match e.file_type() {
            Ok(t) if t.is_file() => out.push(name),
            Ok(t) if t.is_dir() => {
                for f in std::fs::read_dir(e.path()).into_iter().flatten().flatten() {
                    if f.file_type().is_ok_and(|t| t.is_file()) {
                        out.push(format!("{name}/{}", f.file_name().to_string_lossy()));
                    }
                }
            }
            _ => {}
        }
    }
    out.sort();
    out
}

/// 所有文件都在同一个顶层文件夹里时，去掉它（解压时也会把它拿出来）。
fn strip_root(entries: &[String]) -> (Option<String>, Vec<String>) {
    let first = |e: &str| e.split_once('/').map(|(a, _)| a.to_string());
    let root = entries.first().and_then(|e| first(e));
    match root {
        Some(r) if entries.iter().all(|e| first(e).as_deref() == Some(&r)) => {
            let rel = entries.iter().map(|e| e[r.len() + 1..].to_string()).collect();
            (Some(r), rel)
        }
        _ => (None, entries.to_vec()),
    }
}

fn depth(p: &str) -> usize {
    p.matches('/').count()
}

fn file_stem(p: &str) -> String {
    let name = p.rsplit('/').next().unwrap_or(p);
    name.rsplit_once('.').map(|(s, _)| s).unwrap_or(name).to_ascii_lowercase()
}

/// 最多两层里的 exe，去掉卸载程序、运行库安装包、崩溃报告这类不是用户要运行的。
fn exes(rel: &[String]) -> Vec<String> {
    const SKIP_PREFIX: &[&str] = &[
        "unins",
        "uninst",
        "vcredist",
        "vc_redist",
        "dxsetup",
        "dxwebsetup",
        "dotnetfx",
        "ndp4",
        "oalinst",
        "physx",
        "ue4prereq",
        "ueprereq",
        "directx",
    ];
    rel.iter()
        .filter(|p| depth(p) <= 1 && p.to_ascii_lowercase().ends_with(".exe"))
        .filter(|p| {
            let s = file_stem(p);
            !SKIP_PREFIX.iter().any(|x| s.starts_with(x))
                && !["crashhandler", "crashreport", "crashpad"].iter().any(|x| s.contains(x))
        })
        .cloned()
        .collect()
}

/// 挑要运行的程序：根目录的 setup.exe、install.exe；只有一个；名字和压缩包一样的；根目录只有一个的。
/// 定不下来时返回全部候选（多于一个），没有时返回空。
fn choose(rel: &[String], archive_stem: &str) -> Vec<String> {
    let exes = exes(rel);
    let top = |p: &&String| depth(p) == 0;
    for name in ["setup", "install"] {
        if let Some(p) = exes.iter().filter(top).find(|p| file_stem(p) == name) {
            return vec![p.clone()];
        }
    }
    if exes.len() <= 1 {
        return exes;
    }
    let norm = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect::<String>();
    let want = norm(archive_stem);
    let same: Vec<String> = exes.iter().filter(|p| !want.is_empty() && norm(&file_stem(p)) == want).cloned().collect();
    if same.len() == 1 {
        return same;
    }
    let at_top: Vec<String> = exes.iter().filter(top).cloned().collect();
    if at_top.len() == 1 {
        return at_top;
    }
    exes
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn picks_the_program() {
        // 根目录的安装程序优先
        assert_eq!(choose(&v(&["setup.exe", "game.exe", "redist/vcredist_x64.exe"]), "x"), ["setup.exe"]);
        assert_eq!(choose(&v(&["Install.EXE", "bin/tool.exe"]), "x"), ["Install.EXE"]);
        // 卸载程序、运行库、崩溃报告不算
        assert_eq!(
            choose(&v(&["Game.exe", "unins000.exe", "UnityCrashHandler64.exe", "_Redist/dxsetup.exe"]), "x"),
            ["Game.exe"]
        );
        // 名字和压缩包一样的
        assert_eq!(choose(&v(&["Tool.exe", "Hollow Knight.exe", "x/y.exe"]), "Hollow_Knight"), ["Hollow Knight.exe"]);
        // 根目录只有一个
        assert_eq!(choose(&v(&["Launcher.exe", "bin/a.exe", "bin/b.exe"]), "x"), ["Launcher.exe"]);
        // 定不下来：全部返回
        assert_eq!(choose(&v(&["a.exe", "b.exe"]), "x"), ["a.exe", "b.exe"]);
        // 太深的、不是 exe 的不算
        assert!(choose(&v(&["a/b/c.exe", "readme.txt", "setup.msi"]), "x").is_empty());
        // 文件夹名里带 setup 的不算安装程序
        assert_eq!(choose(&v(&["setup/x.exe", "y.exe"]), "z"), ["y.exe"]);
    }

    #[test]
    fn single_root_folder() {
        assert_eq!(
            strip_root(&v(&["My Game/Game.exe", "My Game/Data/x.dat"])),
            (Some("My Game".into()), v(&["Game.exe", "Data/x.dat"]))
        );
        assert_eq!(strip_root(&v(&["Game.exe", "Data/x.dat"])), (None, v(&["Game.exe", "Data/x.dat"])));
        assert_eq!(strip_root(&v(&["A/x", "B/y"])).0, None);
        assert_eq!(strip_root(&[]).0, None);
    }

    #[test]
    fn zip_code_pages() {
        assert_eq!(codepage_for(&["en-US", "zh-Hans-US"]), "CP936");
        assert_eq!(codepage_for(&["zh-Hant-TW"]), "CP950");
        assert_eq!(codepage_for(&["zh-HK", "en"]), "CP950");
        assert_eq!(codepage_for(&["ja-JP"]), "CP932");
        assert_eq!(codepage_for(&["ko-KR", "zh-Hans"]), "CP949");
        assert_eq!(codepage_for(&["en-US", "fr-FR"]), "CP850");
        assert_eq!(codepage_for(&["en-GB", "ru-RU"]), "CP866");
        assert_eq!(codepage_for(&["pl"]), "CP852");
        assert_eq!(codepage_for(&["pt-BR"]), "CP850");
        assert_eq!(codepage_for(&["en-US", "en-GB"]), "CP437");
        // 前缀要完整：jam 不是日语
        assert_eq!(codepage_for(&["jam"]), "CP437");
    }

    /// 用系统的 tar 做 7z 和 zip，预览、解压、再打开时不再解压。
    #[test]
    fn unpacks_real_archives() {
        let dir = std::env::temp_dir().join(format!("keainie-arc-{}", std::process::id()));
        let src = dir.join("src").join("My Game");
        std::fs::create_dir_all(src.join("Data")).unwrap();
        std::fs::write(src.join("Game.exe"), b"MZ").unwrap();
        std::fs::write(src.join("unins000.exe"), b"MZ").unwrap();
        std::fs::write(src.join("Data").join("x.dat"), b"x").unwrap();
        for (name, format) in [("Game Pack.7z", "7zip"), ("Game Pack.zip", "zip")] {
            let archive = dir.join(name);
            let ok = Command::new(TAR)
                .args(["--format", format, "-cf"])
                .arg(&archive)
                .arg("-C")
                .arg(dir.join("src"))
                .arg("My Game")
                .status()
                .unwrap();
            assert!(ok.success());
            // 带上「从网上下载」的标记
            let q = "0083;6760a1b2;Safari;";
            assert!(Command::new("/usr/bin/xattr")
                .args(["-w", QUARANTINE, q])
                .arg(&archive)
                .status()
                .unwrap()
                .success());
            let preview = unpack(&archive, false).unwrap();
            assert!(!preview.extracted && !preview.dest.exists(), "{name}");
            assert_eq!(preview.size, 2 + 2 + 1, "{name}");
            assert_eq!(preview.program, Some(preview.dest.join("Game.exe")), "{name}");
            let done = unpack(&archive, true).unwrap();
            assert!(done.extracted);
            assert_eq!(done.program.as_deref(), Some(done.dest.join("Game.exe").canonicalize().unwrap().as_path()));
            assert!(done.dest.join("Data/x.dat").is_file(), "顶层文件夹被拿出来了");
            for p in
                [done.dest.clone(), done.dest.join("Game.exe"), done.dest.join("Data"), done.dest.join("Data/x.dat")]
            {
                assert_eq!(quarantine(&p).as_deref(), Some(q), "{}", p.display());
            }
            assert_eq!(done.candidates, ["Game.exe"]);
            // 再打开：用同一个文件夹
            let again = unpack(&archive, true).unwrap();
            assert_eq!(again.dest, done.dest);
            std::fs::remove_file(&archive).unwrap();
        }
        // 第二个压缩包同名：解到「Game Pack 2」，不碰第一个解出来的文件夹
        let dests: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name()).collect();
        assert!(dests.iter().any(|n| n == "Game Pack") && dests.iter().any(|n| n == "Game Pack 2"), "{dests:?}");
        assert!(!dests.iter().any(|n| n.to_string_lossy().contains("unpacking")));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn listing_and_space() {
        assert_eq!(
            parse_tv("-rwxr-xr-x  0 501    0      145509 Dec 11 09:07 My Game/Game.exe"),
            Some((145509, "My Game/Game.exe".into()))
        );
        // 名字里的空格原样保留，旧文件显示年份
        assert_eq!(parse_tv("-rw-r--r--  0 0      0           5 Jan  2  2019 a  b.txt"), Some((5, "a  b.txt".into())));
        assert_eq!(parse_tv("drwxr-xr-x  0 0      0           0 Dec 11 09:07 My Game/"), Some((0, "My Game/".into())));
        assert_eq!(
            parse_tv("lrwxr-xr-x  0 0      0           0 Dec 11 09:15 My Game/link.exe -> Game.exe"),
            Some((0, "My Game/link.exe".into()))
        );
        assert_eq!(parse_tv("garbage"), None);
        let df = "Filesystem     1024-blocks      Used Available Capacity  Mounted on\n/dev/disk3s1   482797652 283116372 175086264    62%    /System/Volumes/Data\n";
        assert_eq!(df_available(df), Some(175086264 * 1024));
        // 设备名、挂载点带空格
        let df = "Filesystem 1024-blocks Used Available Capacity Mounted on\nmap auto home 100 50 40 56% /Volumes/My Disk 2\n";
        assert_eq!(df_available(df), Some(40 * 1024));
        assert_eq!(df_available(""), None);
        assert_eq!(human(5), "1 MB");
        assert_eq!(human(25 << 30), "25.0 GB");
    }

    #[test]
    fn expects_relative_names() {
        for invalid in ["..", "/", "D:", "a\\b"] {
            assert!(relative_name(invalid).is_err());
        }
        for name in ["A/游戏.exe", "a/Été.exe", "a/E\u{301}te\u{301}.exe"] {
            assert_eq!(relative_name(name).unwrap(), name);
        }
        assert_eq!(relative_name("./folder/./file").unwrap(), "folder/file");
    }

    #[test]
    fn files_only_in_the_published_tree() {
        let dir = std::env::temp_dir().join(format!("keainie-types-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let regular = dir.join("notes");
        fs::write(&regular, "readme").unwrap();
        assert!(check_extracted_types(&dir).is_ok());
        let alias = dir.join("copy");
        std::os::unix::fs::symlink("notes", &alias).unwrap();
        assert!(check_extracted_types(&dir).is_err());
        fs::remove_file(&alias).unwrap();
        fs::hard_link(&regular, &alias).unwrap();
        assert!(check_extracted_types(&dir).is_err());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn reserves_names_using_the_volume_rules() {
        let dir = std::env::temp_dir().join(format!("keainie-names-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        fs::create_dir(dir.join("Été")).unwrap();
        // 卷可能区分大小写或规范化。按实际能否打开同一目录来判断，而不是猜卷的格式。
        for spelling in ["Été", "été", "E\u{301}te\u{301}"] {
            let expected = if dir.join(spelling).is_dir() { format!("{spelling} 2") } else { spelling.to_owned() };
            assert_eq!(free_dest(&dir.join(format!("{spelling}.zip"))).unwrap(), dir.join(expected));
        }
        fs::remove_dir_all(dir).unwrap();
        assert_eq!(stem(Path::new("...zip")), "解压");
    }

    #[test]
    fn keeps_files_owned_by_someone_else() {
        let dir = std::env::temp_dir().join(format!("keainie-owned-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let archive = dir.join("Example.zip");
        let source = dir.join("source");
        std::fs::create_dir(&source).unwrap();
        std::fs::write(source.join(MARKER), b"readme").unwrap();
        let previous = dir.join(".Example.keainie-unpacking");
        std::fs::create_dir(&previous).unwrap();
        std::fs::write(previous.join("readme.txt"), b"keep").unwrap();
        let status = Command::new(TAR)
            .args(["--format", "zip", "-cf"])
            .arg(&archive)
            .arg("-C")
            .arg(&source)
            .arg(MARKER)
            .status()
            .unwrap();
        assert!(status.success());
        let result = unpack(&archive, true);
        let kept = std::fs::read(previous.join("readme.txt")).ok();
        let published = dir.join("Example").exists();
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(result.is_err(), "压缩包中的普通文件不能被缓存记号覆盖");
        assert_eq!(kept.as_deref(), Some(b"keep".as_slice()));
        assert!(!published, "记号写失败时不应留下部分结果");
    }

    #[test]
    fn readable_failures() {
        assert!(failure(Path::new("/a.zip"), b"x: Too many incorrect passphrases").contains("有密码"));
        let f = failure(Path::new("/a.7z"), b"\ntar: Error opening archive: Unrecognized archive format\n");
        assert!(f.contains("Unrecognized archive format") && f.starts_with("解压不了"));
    }
}
