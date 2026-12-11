//! 压缩包（.zip .7z .rar）：用系统自带的 bsdtar（libarchive）解压到旁边的文件夹，找里面的程序（B50c，ADR 0059）。
//!
//! 实测（macOS 27.2.1，libarchive 3.7.4）：
//! - 带 `..` 的条目不解，开头的 `/` 去掉，不会解到文件夹外面；
//! - 有密码的压缩包：没有终端时 tar 自己重试后失败（错误里有 passphrase）；
//! - Windows 上做的 zip 文件名常是本地代码页（简体中文是 GBK）、没有 UTF-8 标记：不加参数时解压失败
//!   （Illegal byte sequence），加 `--options hdrcharset=CP936` 就对了。7z、RAR 的文件名本来就是 Unicode。

use std::io::IsTerminal;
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
}

/// 准备压缩包：解压过的（文件夹里有记号）直接用；`extract` 为 false 时只看目录不解压。
pub fn unpack(archive: &Path, extract: bool) -> Result<Unpacked> {
    let stem = stem(archive);
    if let Some(dest) = already_unpacked(archive) {
        return found(dest, &stem, None);
    }
    let charset = zip_charset(archive)?;
    if !extract {
        let (_, rel) = strip_root(&list(archive, charset.as_deref())?);
        let dest = free_dest(archive)?;
        let candidates = choose(&rel, &stem);
        let program = (candidates.len() == 1).then(|| dest.join(&candidates[0]));
        return Ok(Unpacked { dest, program, extracted: false, candidates: exes(&rel), charset });
    }
    let dest = extract_to(archive, charset.as_deref())?;
    found(dest, &stem, charset)
}

/// 解压好的文件夹里找程序。
fn found(dest: PathBuf, stem: &str, charset: Option<String>) -> Result<Unpacked> {
    let rel = walk(&dest);
    let picks = choose(&rel, stem);
    let program = match picks.as_slice() {
        [one] => {
            let p = dest.join(one).canonicalize()?;
            // 符号链接不能指到文件夹外面
            Some(p).filter(|p| p.starts_with(dest.canonicalize().unwrap_or_default()))
        }
        _ => None,
    };
    Ok(Unpacked { dest, program, extracted: true, candidates: exes(&rel), charset })
}

fn stem(archive: &Path) -> String {
    archive
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "解压".into())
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

/// 压缩包里的文件（不含文件夹），按 `/` 分隔。
fn list(archive: &Path, charset: Option<&str>) -> Result<Vec<String>> {
    let out = tar(charset).arg("-tf").arg(archive).output().context("运行 tar 失败")?;
    if !out.status.success() {
        bail!("{}", failure(archive, &out.stderr));
    }
    Ok(String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter(|l| !l.is_empty() && !l.ends_with('/'))
        .map(str::to_string)
        .collect())
}

/// zip 的文件名不是 UTF-8 时用哪个代码页。
fn zip_charset(archive: &Path) -> Result<Option<String>> {
    if !archive.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip")) {
        return Ok(None);
    }
    let out = tar(None).arg("-tf").arg(archive).output().context("运行 tar 失败")?;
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
fn codepage_for(langs: &[&str]) -> &'static str {
    langs
        .iter()
        .find_map(|l| {
            let l = l.to_ascii_lowercase();
            let is = |p: &str| l == p || l.starts_with(&format!("{p}-"));
            if is("zh-hant") || is("zh-tw") || is("zh-hk") || is("zh-mo") {
                Some("CP950")
            } else if is("zh") {
                Some("CP936")
            } else if is("ja") {
                Some("CP932")
            } else if is("ko") {
                Some("CP949")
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
        return format!(
            "{} 有密码：Keainie 不处理密码，请用能输入密码的解压软件解开，再打开里面的程序",
            archive.display()
        );
    }
    let first: Vec<&str> = err.lines().filter(|l| !l.trim().is_empty()).take(3).collect();
    format!("解压不了 {}：{}", archive.display(), first.join("；"))
}

/// 解压到压缩包旁边：先解到一个临时文件夹，只有一个顶层文件夹时把它拿出来（和访达的归档实用工具一样），
/// 再改成压缩包的名字；重名时加 2、3。
fn extract_to(archive: &Path, charset: Option<&str>) -> Result<PathBuf> {
    let parent = archive.parent().context("压缩包没有上级目录")?;
    let staging = parent.join(format!(".{}.keainie-unpacking", stem(archive)));
    if staging.exists() {
        // 上次解到一半被打断留下的
        std::fs::remove_dir_all(&staging).with_context(|| format!("删不掉 {}", staging.display()))?;
    }
    std::fs::create_dir(&staging).with_context(|| format!("在 {} 里建不了文件夹（只读的位置？）", parent.display()))?;
    if std::io::stderr().is_terminal() {
        eprintln!("解压 {} ……", archive.display());
    }
    let out = tar(charset).arg("-xf").arg(archive).arg("-C").arg(&staging).output().context("运行 tar 失败")?;
    if !out.status.success() {
        let _ = std::fs::remove_dir_all(&staging);
        bail!("{}", failure(archive, &out.stderr));
    }
    let children: Vec<_> = std::fs::read_dir(&staging)?.flatten().collect();
    let single_dir = match children.as_slice() {
        [one] if one.file_type().is_ok_and(|t| t.is_dir()) => Some(one.path()),
        _ => None,
    };
    let dest = free_dest(archive)?;
    match single_dir {
        Some(d) => {
            std::fs::rename(&d, &dest)?;
            std::fs::remove_dir(&staging)?;
        }
        None => std::fs::rename(&staging, &dest)?,
    }
    let meta = std::fs::metadata(archive)?;
    let marker = serde_json::json!({ "archive": archive, "size": meta.len(), "modified": mtime(&meta) });
    std::fs::write(dest.join(MARKER), marker.to_string())?;
    Ok(dest)
}

fn mtime(meta: &std::fs::Metadata) -> u64 {
    meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or(0)
}

/// 压缩包旁边还没被占用的文件夹名：`<名字>`、`<名字> 2`……
fn free_dest(archive: &Path) -> Result<PathBuf> {
    let parent = archive.parent().context("压缩包没有上级目录")?;
    let stem = stem(archive);
    (1..100)
        .map(|k| parent.join(if k == 1 { stem.clone() } else { format!("{stem} {k}") }))
        .find(|p| !p.exists())
        .with_context(|| format!("{} 旁边同名的文件夹太多了", archive.display()))
}

/// 以前从同一个压缩包（路径、大小、修改时间都一样）解出来的文件夹。
fn already_unpacked(archive: &Path) -> Option<PathBuf> {
    let parent = archive.parent()?;
    let stem = stem(archive);
    let meta = std::fs::metadata(archive).ok()?;
    (1..100).map(|k| parent.join(if k == 1 { stem.clone() } else { format!("{stem} {k}") })).find(|d| {
        let Ok(text) = std::fs::read_to_string(d.join(MARKER)) else { return false };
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
        assert_eq!(codepage_for(&["en-US", "fr-FR"]), "CP437");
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
            let preview = unpack(&archive, false).unwrap();
            assert!(!preview.extracted && !preview.dest.exists(), "{name}");
            assert_eq!(preview.program, Some(preview.dest.join("Game.exe")), "{name}");
            let done = unpack(&archive, true).unwrap();
            assert!(done.extracted);
            assert_eq!(done.program.as_deref(), Some(done.dest.join("Game.exe").canonicalize().unwrap().as_path()));
            assert!(done.dest.join("Data/x.dat").is_file(), "顶层文件夹被拿出来了");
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
    fn readable_failures() {
        assert!(failure(Path::new("/a.zip"), b"x: Too many incorrect passphrases").contains("有密码"));
        let f = failure(Path::new("/a.7z"), b"\ntar: Error opening archive: Unrecognized archive format\n");
        assert!(f.contains("Unrecognized archive format") && f.starts_with("解压不了"));
    }
}
