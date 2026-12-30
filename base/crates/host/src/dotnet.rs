// SPDX-License-Identifier: LGPL-2.1-or-later
//! `C:\Windows\Microsoft.NET\Framework{,64}`：运行时带着 Mono 时，在 C: 盘里真的摆上（[`base_nt::dotnet`]）。安装包、编译的脚本
//! 照完整路径到这里找 csc.exe、InstallUtil.exe、ngen.exe 和 System.dll 这些；.NET 程序自己用的是 Mono 文件夹里的，不经过这里。
//!
//! - 小工具、machine.config 是 wine-mono 自己备好的（它的 `support/winemono-support.cab`，装它的安装包也是解这一份），用系统的 tar 解开。
//! - 它的清单（`support/dotnetfakedlls.inf`）说要从运行时拿的那几个（ngen.exe、regasm.exe……）照它说的摆。
//! - `v4.0.30319` 里的程序集是 Mono 的（`lib/mono/4.5`，WPF 的在 `lib/mono/gac`）。
//!
//! 安装包往这里放自己的文件、改 machine.config，真 Windows 上都行；只有系统自己的 dll、exe 改不了，答拒绝访问（Server 2025）。所以：
//! - 是真的文件夹，不是只读挂上的。从运行时拿的都是克隆（`man 2 clonefile`，不在同一个盘上的是拷贝），改了也动不到运行时。
//! - 底座文件夹里的 `dotnet.list` 记着摆了哪些、摆的时候什么样（inode、大小、改动时间）。那里本来就有的同名文件不盖。
//! - 换了运行时、摆法变了，只换单子上还是原样的；程序改过、换过的（machine.config）留着。运行时不带 Mono 了，原样的收走。
//! - 单子上的 dll、exe 不给改、不给删（[`is_placed`]）。
//! - 整个环境给人拷了一份、从备份里恢复的，文件都换了 inode：单子的头一行还记着 `Microsoft.NET` 自己的，对不上就按大小、时间重新认，
//!   连时间也没带过来的比内容（[`adopt`]）。
//!
//! 先在旁边摆齐、记好，再挪过去：半路停了，下一回接着做，分得清哪些是自己摆的。几个进程一起开，锁着单子一个一个来。

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::{self, BufRead, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use base_nt::dotnet;

/// 摆法变了就加一：以前摆的要换
const LAYOUT: &str = "2";
/// 从 C: 盘的根算起
const PLACE: &str = "windows/Microsoft.NET";
/// 单子的头一行写着这个：正在摆，还没摆完
const UNFINISHED: &str = "-";

/// 要摆的几样从哪来
#[derive(Clone, Copy)]
pub struct From<'a> {
    /// 运行时里的 `share/wine/mono/wine-mono-<版本>`
    pub mono: &'a Path,
    /// 挂成 system32、syswow64 的两个文件夹
    pub wide: &'a Path,
    pub narrow: &'a Path,
    /// 运行时 dll 的指纹（[`crate::runtime_registry::fingerprint`]）
    pub print: &'a str,
}

/// 摆上去的一个文件那时什么样：inode、大小、改动时间
type Stamp = (u64, u64, i64, i64);
/// 从 `Microsoft.NET` 往下的名字，各有哪几个样子是自己摆的（换到一半时，旧的、新的都是）
type List = BTreeMap<String, Vec<Stamp>>;

/// 单子在哪、单子上的在哪，[`is_placed`] 用
static LIST: OnceLock<(PathBuf, PathBuf)> = OnceLock::new();

/// 在 C: 盘的根 `c` 下面摆好；已经照这个运行时摆过的只看单子的头一行。`from` 是 None：运行时不带 Mono，以前摆的收走。
/// 摆不成的说一声：.NET 程序照样开得了，只是照完整路径找小工具的找不到
pub fn place(from: Option<&From>, base: &Path, c: &Path, verbose: bool) {
    let (list, into) = (base.join("dotnet.list"), c.join(PLACE));
    let _ = LIST.set((list.clone(), into.clone()));
    let print = match from {
        Some(from) => {
            let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
            let mono = from.mono.as_os_str().as_encoded_bytes();
            for &b in LAYOUT.as_bytes().iter().chain(from.print.as_bytes()).chain(mono) {
                hash = (hash ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3);
            }
            format!("{hash:016x}")
        }
        // 没摆过，也没有要收的
        None if !list.exists() => return,
        None => "none".to_string(),
    };
    if head(&list).as_ref() == Some(&(print.clone(), number(&into))) {
        return;
    }
    match place_all(from, base, &into, &list, &print) {
        Ok(count) if verbose => eprintln!("底座：摆好了 Microsoft.NET（{count} 个文件）"),
        Ok(_) => {}
        Err(e) => diagnostic!("底座：C:\\Windows\\Microsoft.NET 没摆成（{e}）：装软件时要找 .NET 小工具的会找不到"),
    }
}

/// 程序要改、要删的这个文件是不是自己摆在这里的 dll、exe。先看名字的结尾：别的文件不用读单子
pub(crate) fn is_placed(path: &Path, dev: u64, ino: u64) -> bool {
    static PLACED: OnceLock<HashSet<(u64, u64)>> = OnceLock::new();
    let read = || LIST.get().map(|(list, place)| programs(list, place)).unwrap_or_default();
    is_program(path) && PLACED.get_or_init(read).contains(&(dev, ino))
}

/// 单子上的 dll、exe 各是哪个文件（设备号、inode），`place` 是它们在的地方
fn programs(list: &Path, place: &Path) -> HashSet<(u64, u64)> {
    let Ok(dev) = std::fs::metadata(place).map(|place| place.dev()) else { return HashSet::new() };
    let all = read_list(list).into_iter().filter(|(name, _)| is_program(Path::new(name)));
    all.flat_map(|(_, stamps)| stamps).map(|stamp| (dev, stamp.0)).collect()
}

fn is_program(path: &Path) -> bool {
    path.extension().is_some_and(|tail| tail.eq_ignore_ascii_case("dll") || tail.eq_ignore_ascii_case("exe"))
}

/// 单子的头一行：给谁摆的，摆的时候 `Microsoft.NET` 的 inode（没写的 0）
fn head(list: &Path) -> Option<(String, u64)> {
    let line = io::BufReader::with_capacity(64, std::fs::File::open(list).ok()?).lines().next()?.ok()?;
    let (print, folder) = line.split_once(' ').unwrap_or((&line, ""));
    Some((print.to_string(), folder.parse().unwrap_or(0)))
}

/// `Microsoft.NET` 的 inode，没有的 0
fn number(into: &Path) -> u64 {
    std::fs::symlink_metadata(into).map_or(0, |folder| folder.ino())
}

/// 单子：头一行见 [`head`]，后面一行一个文件：inode、大小、改动时间（秒、纳秒）、名字，空格隔开
fn read_list(list: &Path) -> List {
    let mut all = List::new();
    for line in std::fs::read_to_string(list).unwrap_or_default().lines().skip(1) {
        let mut parts = line.splitn(5, ' ');
        let mut number = || parts.next()?.parse::<i64>().ok();
        let (Some(ino), Some(size), Some(at), Some(nanos)) = (number(), number(), number(), number()) else { continue };
        if let Some(name) = parts.next() {
            all.entry(name.to_string()).or_default().push((ino as u64, size as u64, at, nanos));
        }
    }
    all
}

fn write_list(list: &Path, print: &str, into: &Path, all: &List) -> io::Result<()> {
    let beside = list.with_extension("list.tmp");
    let mut text = Vec::new();
    writeln!(text, "{print} {}", number(into))?;
    for (name, stamps) in all {
        for (ino, size, at, nanos) in stamps {
            writeln!(text, "{ino} {size} {at} {nanos} {name}")?;
        }
    }
    std::fs::write(&beside, text)?;
    std::fs::rename(&beside, list)
}

fn stamp(path: &Path) -> io::Result<Stamp> {
    let own = std::fs::symlink_metadata(path)?;
    Ok((own.ino(), own.size(), own.mtime(), own.mtime_nsec()))
}

/// 拷过来的 `there` 和 `was` 只差 inode
fn is_copy(was: &Stamp, there: &Stamp) -> bool {
    (was.1, was.2, was.3) == (there.1, there.2, there.3)
}

/// 整个环境是拷来的：时间也带过来了的，照着重新记一遍就行，答有几个；程序改过的从此不算。
/// 有大小一样、时间不一样的（`cp -R` 不带 `-p`），说不准改没改过，答 None：重摆一遍，比着内容认
fn adopt(into: &Path, list: &Path, print: &str) -> io::Result<Option<usize>> {
    let mut ours = List::new();
    for (name, stamps) in read_list(list) {
        let Ok(there) = stamp(&into.join(&name)) else { continue };
        if stamps.iter().any(|was| is_copy(was, &there)) {
            ours.insert(name, vec![there]);
        } else if stamps.iter().any(|was| was.1 == there.1) {
            return Ok(None);
        }
    }
    write_list(list, print, into, &ours)?;
    Ok(Some(ours.len()))
}

/// 摆进 `into`，答摆了几个
fn place_all(from: Option<&From>, base: &Path, into: &Path, list: &Path, print: &str) -> io::Result<usize> {
    let lock = std::fs::File::create(base.join("dotnet.lock"))?;
    // 安全：只锁自己打开的文件；进程没了 Mac 放开
    while unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX) } != 0 {
        let error = io::Error::last_os_error();
        if error.kind() != io::ErrorKind::Interrupted {
            return Err(error);
        }
    }
    // 等锁的时候别的进程摆好了
    let (was, folder) = head(list).unwrap_or_default();
    let now = number(into);
    if was == print && folder == now {
        return Ok(0);
    }
    let copied = folder != 0 && now != 0 && folder != now;
    if copied && was == print {
        if let Some(count) = adopt(into, list, print)? {
            return Ok(count);
        }
    }
    let building = base.join("dotnet.tmp");
    let _ = std::fs::remove_dir_all(&building);
    let placed = (|| {
        if let Some(from) = from {
            build(from, &building)?;
        }
        move_in(&building, into, list, print, copied)
    })();
    let _ = std::fs::remove_dir_all(&building);
    placed
}

/// 摆齐了的 `building` 挪进 `into`：没有的、还是自己以前摆的样子的才放；以前摆了、现在没有的，还是原样的收走。
/// `copied`：`into` 整个是拷来的，以前摆的都换了 inode
fn move_in(building: &Path, into: &Path, list: &Path, print: &str, copied: bool) -> io::Result<usize> {
    let mut new = Vec::new();
    if building.is_dir() {
        walk(building, "", &mut new)?;
    }
    let mut ours = read_list(list);
    let placed =
        |stamps: &[Stamp], there: &Stamp| stamps.iter().any(|was| was == there || copied && is_copy(was, there));
    for (name, stamp) in &new {
        ours.entry(name.clone()).or_default().push(*stamp);
    }
    write_list(list, UNFINISHED, into, &ours)?;
    let mut left = List::new();
    // 头一回：整个文件夹一起挪过去
    let mut whole = HashSet::new();
    if !new.is_empty() {
        std::fs::create_dir_all(into)?;
    }
    for top in new.iter().filter_map(|(name, _)| name.split('/').next()).collect::<std::collections::BTreeSet<_>>() {
        // 那里有空的同名文件夹时也挪得成（`man 2 rename`）；有东西的答 ENOTEMPTY，一个个来
        if std::fs::rename(building.join(top), into.join(top)).is_ok() {
            whole.insert(top);
        }
    }
    let mut folders = BTreeMap::new();
    for (name, now) in &new {
        let (to, mut now) = (into.join(name), *now);
        let folder = to.parent().unwrap_or(into);
        if !name.split('/').next().is_some_and(|top| whole.contains(top)) {
            let inside = folders.entry(folder.to_path_buf()).or_insert_with(|| make_folders(into, folder));
            let mine = match stamp(&to) {
                Ok(there) => ours.get(name).is_some_and(|stamps| {
                    let same = || there.1 == now.1 && same_content(&building.join(name), &to);
                    placed(stamps, &there) || copied && same()
                }),
                Err(error) => error.kind() == io::ErrorKind::NotFound,
            };
            if !*inside || !mine {
                continue;
            }
            if std::fs::rename(building.join(name), &to).is_err() {
                // C: 盘的文件夹在另一个盘上
                std::fs::copy(building.join(name), &to)?;
                now = stamp(&to)?;
            }
        }
        left.insert(name.clone(), vec![now]);
    }
    let kept: HashSet<&String> = new.iter().map(|(name, _)| name).collect();
    for (name, stamps) in ours.iter().filter(|(name, _)| !kept.contains(name)) {
        let there = into.join(name);
        if stamp(&there).is_ok_and(|there| placed(stamps, &there)) && std::fs::remove_file(&there).is_ok() {
            // 空了的文件夹一起收，到 `Microsoft.NET` 自己为止
            let _ = there.ancestors().skip(1).take_while(|at| *at != into).try_for_each(std::fs::remove_dir);
        }
    }
    write_list(list, print, into, &left)?;
    Ok(left.len())
}

fn same_content(a: &Path, b: &Path) -> bool {
    std::fs::read(a).ok().zip(std::fs::read(b).ok()).is_some_and(|(a, b)| a == b)
}

/// 从 `into` 往下建到 `folder`；路上有给程序换成了链接的不跟过去，答 false
fn make_folders(into: &Path, folder: &Path) -> bool {
    let mut at = into.to_path_buf();
    folder.strip_prefix(into).is_ok_and(|below| {
        below.iter().all(|part| {
            at.push(part);
            let there = std::fs::symlink_metadata(&at);
            there.map_or_else(|_| std::fs::create_dir(&at).is_ok(), |there| there.is_dir())
        })
    })
}

/// `at` 下面的文件，名字从它往下写
fn walk(at: &Path, above: &str, all: &mut Vec<(String, Stamp)>) -> io::Result<()> {
    for entry in std::fs::read_dir(at)? {
        let entry = entry?;
        let Some(name) = entry.file_name().to_str().map(|name| format!("{above}{name}")) else { continue };
        if entry.file_type()?.is_dir() {
            walk(&entry.path(), &format!("{name}/"), all)?;
        } else {
            all.push((name, stamp(&entry.path())?));
        }
    }
    Ok(())
}

fn build(from: &From, into: &Path) -> io::Result<()> {
    std::fs::create_dir_all(into)?;
    let support = from.mono.join("support");
    unpack(&support.join("winemono-support.cab"), into)?;
    // 包里从 Windows 文件夹往下写起；1.1 的不要：真 Windows 10 上没有它，登记项里也不说有
    let unpacked = into.join("Microsoft.NET");
    // 两边都要的（程序集），第二份照第一份拷：运行时在另一个盘上时，真占地方的只有一份
    let mut first = HashMap::new();
    for (name, system, section) in [("Framework64", from.wide, "FakeDlls64"), ("Framework", from.narrow, "FakeDlls")] {
        let framework = into.join(name);
        std::fs::rename(unpacked.join(name), &framework)?;
        let _ = std::fs::remove_dir_all(framework.join("v1.1.4322"));
        let list = std::fs::read_to_string(support.join("dotnetfakedlls.inf")).unwrap_or_default();
        for (folder, file) in dotnet::stand_ins(&list, section) {
            let source = system.join(&file);
            if folder.contains("v1.1.4322") || !source.is_file() {
                continue;
            }
            let folder = folder.split('\\').fold(into.to_path_buf(), |at, part| at.join(part));
            put(&source, &folder, &file, &mut first)?;
        }
        let four = framework.join("v4.0.30319");
        for source in assemblies(&from.mono.join("lib").join("mono")) {
            let Some(file) = source.file_name().and_then(|name| name.to_str()) else { continue };
            let Some(folder) = dotnet::assembly_folder(file) else { continue };
            put(&source, &four.join(folder), file, &mut first)?;
        }
    }
    std::fs::remove_dir_all(&unpacked)
}

/// Mono 4.x 的程序集：`gac/<名字>/<版本>/<名字>.dll`（同一个名字几个版本的，取最新的），和 `4.5` 里直接放着的。
/// 两处都有的用前面的：`4.5` 里多半是只有声明、给编译器看的那种
fn assemblies(mono: &Path) -> Vec<PathBuf> {
    let list = |folder: PathBuf| {
        let entries = std::fs::read_dir(folder).into_iter().flatten().filter_map(Result::ok);
        let mut all: Vec<PathBuf> = entries.map(|entry| entry.path()).collect();
        all.sort();
        all
    };
    let mut found = Vec::new();
    for name in list(mono.join("gac")) {
        let file = format!("{}.dll", name.file_name().unwrap_or_default().to_string_lossy());
        found.extend(list(name).into_iter().rev().map(|version| version.join(&file)).find(|path| path.is_file()));
    }
    found.extend(list(mono.join("4.5")).into_iter().filter(|path| path.is_file()));
    found
}

/// 摆一个文件，已经有的不动。拷贝在同一个盘上就是克隆，不多占地方；`first` 记着每个原件头一份摆在哪
fn put(source: &Path, folder: &Path, file: &str, first: &mut HashMap<PathBuf, PathBuf>) -> io::Result<()> {
    let to = folder.join(file);
    if to.exists() {
        return Ok(());
    }
    std::fs::create_dir_all(folder)?;
    std::fs::copy(first.get(source).map_or(source, |first| first.as_path()), &to)?;
    first.entry(source.to_path_buf()).or_insert(to);
    Ok(())
}

/// 解开一个 cab：macOS 自带的 tar 认得（man bsdtar）
fn unpack(cab: &Path, into: &Path) -> io::Result<()> {
    let mut tar = std::process::Command::new("/usr/bin/tar");
    tar.arg("-xf").arg(cab).arg("-C").arg(into).env_clear().stdin(std::process::Stdio::null());
    let output = tar.output()?;
    if std::env::var_os("KEAINIE_BASE_FIRSTOPEN").is_some() {
        eprintln!("开门解包");
    }
    if output.status.success() {
        return Ok(());
    }
    let why = String::from_utf8_lossy(&output.stderr).trim().to_string();
    Err(io::Error::other(format!("解不开 {}：{why}", cab.display())))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(path: PathBuf, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    /// 一份假的运行时：支持包用 tar 做（tar 自己认格式）
    fn runtime(root: &Path) -> (PathBuf, PathBuf, PathBuf) {
        let mono = root.join("wine-mono-1.0");
        for name in ["Framework", "Framework64"] {
            write(root.join(format!("cab/Microsoft.NET/{name}/v4.0.30319/csc.exe")), name);
            write(root.join(format!("cab/Microsoft.NET/{name}/v4.0.30319/CONFIG/machine.config")), "config");
            write(root.join(format!("cab/Microsoft.NET/{name}/v4.0.30319/mscorlib.dll")), "from the package");
            write(root.join(format!("cab/Microsoft.NET/{name}/v1.1.4322/mscorlib.dll")), "old");
        }
        std::fs::create_dir_all(mono.join("support")).unwrap();
        let mut tar = std::process::Command::new("/usr/bin/tar");
        tar.arg("-cf").arg(mono.join("support/winemono-support.cab")).arg("-C").arg(root.join("cab"));
        assert!(tar.arg("Microsoft.NET").status().unwrap().success());
        let list = "[FakeDlls]\n10,Microsoft.NET\\Framework\\v4.0.30319,ngen.exe\n10,Microsoft.NET\\Framework\\v2.0.50727,no.exe\n\
                    [FakeDlls64]\n10,Microsoft.NET\\Framework64\\v3.0\\wpf,ngen.exe\n10,Microsoft.NET\\Framework64\\v1.1.4322,ngen.exe\n";
        write(mono.join("support/dotnetfakedlls.inf"), list);
        write(mono.join("lib/mono/4.5/mscorlib.dll"), "from mono");
        write(mono.join("lib/mono/4.5/System.dll"), "system");
        write(mono.join("lib/mono/4.5/System.Xml.dll"), "only names");
        write(mono.join("lib/mono/gac/System.Xml/4.0.0.0__1/System.Xml.dll"), "whole");
        write(mono.join("lib/mono/4.5/Mono.Cairo.dll"), "not theirs");
        write(mono.join("lib/mono/gac/PresentationCore/3.0/PresentationCore.dll"), "three");
        write(mono.join("lib/mono/gac/PresentationCore/4.0/PresentationCore.dll"), "four");
        write(root.join("wide/ngen.exe"), "wide");
        write(root.join("narrow/ngen.exe"), "narrow");
        (mono, root.join("wide"), root.join("narrow"))
    }

    fn scratch(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("keainie-dotnet-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("base")).unwrap();
        root
    }

    /// 支持包里的小工具、清单说的、Mono 的程序集各在各处；摆过的不再摆；改了摆上去的，运行时里的原件不动
    #[test]
    fn the_framework_folders_are_put_together_once() {
        let root = scratch("once");
        let (mono, wide, narrow) = runtime(&root);
        let from = From { mono: &mono, wide: &wide, narrow: &narrow, print: "one" };
        let (base, c) = (root.join("base"), root.join("base/drive_c"));
        place(Some(&from), &base, &c, false);
        let there = c.join(PLACE);
        let read = |path: &str| std::fs::read_to_string(there.join(path)).ok();
        for (path, want) in [
            ("Framework64/v4.0.30319/csc.exe", Some("Framework64")),
            ("Framework/v4.0.30319/csc.exe", Some("Framework")),
            ("Framework/v4.0.30319/ngen.exe", Some("narrow")),
            ("Framework64/v3.0/wpf/ngen.exe", Some("wide")),
            ("Framework/v2.0.50727/no.exe", None),
            ("Framework64/v1.1.4322/ngen.exe", None),
            ("Framework/v1.1.4322/mscorlib.dll", None),
            ("Framework64/v4.0.30319/mscorlib.dll", Some("from the package")),
            ("Framework64/v4.0.30319/System.dll", Some("system")),
            ("Framework64/v4.0.30319/System.Xml.dll", Some("whole")),
            ("Framework64/v4.0.30319/Mono.Cairo.dll", None),
            ("Framework/v4.0.30319/WPF/PresentationCore.dll", Some("four")),
        ] {
            assert_eq!(read(path).as_deref(), want, "{path}");
        }
        std::fs::write(there.join("Framework64/v4.0.30319/System.dll"), "changed").unwrap();
        assert_eq!(std::fs::read_to_string(mono.join("lib/mono/4.5/System.dll")).unwrap(), "system");
        std::fs::remove_file(there.join("Framework64/v4.0.30319/csc.exe")).unwrap();
        place(Some(&from), &base, &c, false);
        assert_eq!(read("Framework64/v4.0.30319/csc.exe"), None, "摆过的不再摆");
        // 单子上的 dll、exe 认得出来，machine.config 不在里面
        let programs = programs(&base.join("dotnet.list"), &there);
        let own = |path: &str| std::fs::metadata(there.join(path)).map(|own| (own.dev(), own.ino())).unwrap();
        assert!(programs.contains(&own("Framework/v4.0.30319/csc.exe")));
        assert!(!programs.contains(&own("Framework/v4.0.30319/CONFIG/machine.config")));
        assert!(!base.join("dotnet.tmp").exists());
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 整个环境拷一份再开：以前摆的照样认得，程序改过的不算；时间没带过来的比内容
    #[test]
    fn a_copied_environment_still_knows_its_own() {
        let root = scratch("copied");
        let (mono, wide, narrow) = runtime(&root);
        let from = From { mono: &mono, wide: &wide, narrow: &narrow, print: "one" };
        let base = root.join("base");
        place(Some(&from), &base, &base.join("drive_c"), false);
        write(base.join("drive_c").join(PLACE).join("Framework/v4.0.30319/CONFIG/machine.config"), "their driver");
        for how in ["-Rp", "-R", "-cR"] {
            let copy = root.join(format!("copy{how}"));
            // 时间对不上的才看得出 `-R` 走的是另一条
            std::thread::sleep(std::time::Duration::from_millis(20));
            let mut cp = std::process::Command::new("/bin/cp");
            assert!(cp.arg(how).arg(&base).arg(&copy).status().unwrap().success());
            place(Some(&from), &copy, &copy.join("drive_c"), false);
            let (list, there) = (copy.join("dotnet.list"), copy.join("drive_c").join(PLACE));
            let programs = programs(&list, &there);
            for program in ["Framework/v4.0.30319/csc.exe", "Framework64/v4.0.30319/System.dll"] {
                let own = std::fs::metadata(there.join(program)).unwrap();
                assert!(programs.contains(&(own.dev(), own.ino())), "{how}：{program}");
            }
            let config = "Framework/v4.0.30319/CONFIG/machine.config";
            assert_eq!(std::fs::read_to_string(there.join(config)).unwrap(), "their driver", "{how}");
            assert!(!read_list(&list).contains_key(config), "{how}：程序改过的不算自己的");
            assert_eq!(head(&list).unwrap().1, number(&there), "{how}：下一回不用再认");
        }
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 换运行时：原样的换新的，程序放的、改过的、本来就有的留着；新的里没有的收走；半路停过的接着做；没有 Mono 了只收自己摆的
    #[test]
    fn a_new_runtime_replaces_only_what_nobody_touched() {
        let root = scratch("again");
        let (mono, wide, narrow) = runtime(&root);
        let from = From { mono: &mono, wide: &wide, narrow: &narrow, print: "one" };
        let (base, c) = (root.join("base"), root.join("base/drive_c"));
        let there = c.join(PLACE);
        let read = |path: &str| std::fs::read_to_string(there.join(path)).ok();
        // 环境里本来就有的
        write(there.join("Framework/v4.0.30319/csc.exe"), "mine");
        write(there.join("Framework/v4.0.30319/two.dll"), "two");
        std::fs::create_dir_all(root.join("away")).unwrap();
        std::fs::create_dir_all(there.join("Framework64")).unwrap();
        std::os::unix::fs::symlink(root.join("away"), there.join("Framework64/v3.0")).unwrap();
        place(Some(&from), &base, &c, false);
        assert_eq!(read("Framework/v4.0.30319/csc.exe").as_deref(), Some("mine"));
        assert_eq!(read("Framework/v4.0.30319/System.dll").as_deref(), Some("system"));
        assert_eq!(std::fs::read_dir(root.join("away")).unwrap().count(), 0, "给换成链接的文件夹不跟过去");

        write(there.join("Framework/v4.0.30319/CONFIG/machine.config"), "their driver");
        write(mono.join("lib/mono/4.5/System.dll"), "system 2");
        std::fs::remove_dir_all(mono.join("lib/mono/gac/PresentationCore")).unwrap();
        // 停在半路：头一行没写成，有一个已经换过去了
        let list = base.join("dotnet.list");
        let text = std::fs::read_to_string(&list).unwrap();
        std::fs::write(&list, text.replacen(text.lines().next().unwrap(), UNFINISHED, 1)).unwrap();
        place(Some(&From { print: "two", ..from }), &base, &c, false);
        for (path, want) in [
            ("Framework/v4.0.30319/System.dll", Some("system 2")),
            ("Framework/v4.0.30319/CONFIG/machine.config", Some("their driver")),
            ("Framework64/v4.0.30319/CONFIG/machine.config", Some("config")),
            ("Framework/v4.0.30319/csc.exe", Some("mine")),
            ("Framework/v4.0.30319/two.dll", Some("two")),
            ("Framework/v4.0.30319/WPF/PresentationCore.dll", None),
        ] {
            assert_eq!(read(path).as_deref(), want, "{path}");
        }
        assert!(!there.join("Framework/v4.0.30319/WPF").exists());
        // 支持包坏了：说一句，原来的不动
        let cab = mono.join("support/winemono-support.cab");
        let good = std::fs::read(&cab).unwrap();
        std::fs::write(&cab, "broken").unwrap();
        place(Some(&From { print: "three", ..from }), &base, &c, false);
        assert_eq!(read("Framework/v4.0.30319/System.dll").as_deref(), Some("system 2"));
        std::fs::write(&cab, good).unwrap();

        place(None, &base, &c, false);
        assert_eq!(read("Framework/v4.0.30319/System.dll"), None);
        assert_eq!(read("Framework/v4.0.30319/two.dll").as_deref(), Some("two"));
        assert_eq!(read("Framework/v4.0.30319/CONFIG/machine.config").as_deref(), Some("their driver"));
        std::fs::remove_dir_all(&root).unwrap();
    }
}
