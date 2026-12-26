// SPDX-License-Identifier: LGPL-2.1-or-later
//! 程序坞里显示程序自己的名字和图标（ADR 0320）。
//!
//! Mac 照可执行文件在哪个 .app 里认一个进程叫什么、用什么图标（文档「Bundle Structures」、「Core Foundation Keys」的
//! CFBundleName、CFBundleIconFile），开起来以后没有公开的办法改名字。底座的可执行文件只有几百 KB（做事的都在 dylib 里），
//! 所以给每个有窗口的程序摆一个壳：`<环境>/dock-1/<哪个程序>/<名字>.app`，里面是可执行文件的克隆（APFS 上不另占地方）、
//! 从程序里取的名字和图标，和几个链接。以后开这个程序就从壳里开。
//!
//! 壳说得清自己是谁的，不靠它摆在哪（用户会把它从程序坞拖去「应用程序」）。`Contents/Resources` 里有：
//! - `home`：哪个环境。`program`：哪个程序。
//! - `version`：照哪一版的程序、哪一份可执行文件摆的（[`Wanted::version`]）。
//!
//! 用哪个运行时不写在壳里，整个环境只写一处：`dock-1/runtime` 指着它的 `bin`，壳里的 dylib 也经这里找。
//! 换运行时改这一个链接（[`adopt`]），留在程序坞里的壳都跟着换。
//!
//! 只有 Keainie 的环境（有 `dosdevices`）、要开真窗口时才摆。命令行的程序不摆；它真显示过窗口的（[`shown`]），下一回开就有。
//! 同一个程序一直是同一个壳、同一个包 ID：系统问过一次的授权下回还认；用户点「在程序坞中保留」也一直点得开（[`pinned`]）。
//! 程序、底座换了版本的，照新的摆好再换上去。程序没了的，下回摆别的壳时顺手删掉。
//!
//! 名字是程序自己说的，不能信：见 [`clean`]。壳里的东西 Windows 程序够不着（盘符里没有这个文件夹）。

use std::io;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{symlink, MetadataExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::OnceLock;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// 壳放在环境的哪个文件夹里。摆法变了就换一个数
const FOLDER: &str = "dock-1";
/// 用户管哪个程序叫什么：Keainie 照开始菜单建了图标的，记在环境的这个文件夹里（keainie-wine 的 base.rs），一个程序一个链接，
/// 名字是 [`Wanted::id`]，指着的就是那个名字。程序坞里和图标上写得一样；没有的用程序自己说的（[`name_of`]）
const NAMES: &str = "dock-names";
/// 这个环境用哪个运行时：[`FOLDER`] 里的链接，指着放底座的文件夹
const RUNTIME: &str = "runtime";
const LIBRARY: &str = "libbase_host.dylib";
/// 包 ID 的开头：一律用自己的，冒充不了别人
const IDENTIFIER: &str = "io.github.lexzeon.keainie.windows.";
/// 开不了时给用户看的话（可执行文件自己弹，见 main.rs），跟着壳走：那时候 dylib 可能已经打不开了
const WORDS: [(&str, &str); 2] = [
    ("en.lproj", include_str!("../locales/en.lproj/Localizable.strings")),
    ("zh-Hans.lproj", include_str!("../locales/zh-Hans.lproj/Localizable.strings")),
];
/// 换进壳里的那一回带着自己的进程号（exec 不变）：换过一回就不再换，壳再怎么不对也不会没完没了地重开自己
const MOVED: &str = "KEAINIE_BASE_MOVED";
/// 换下来的留多久才删：别的进程可能正从那里起步，这时删掉，系统就把它当场杀掉（没有底座的小程序也一样，实测）
const KEPT: Duration = Duration::from_secs(600);

/// 正从里面跑着的壳。开门时看一次：以后换了新的，这里还是开门时的
#[derive(Clone)]
struct Shell {
    /// 原来的可执行文件
    base: PathBuf,
    home: PathBuf,
    /// 壳的 `Contents/Resources`
    resources: PathBuf,
}

fn mine() -> Option<&'static Shell> {
    static MINE: OnceLock<Option<Shell>> = OnceLock::new();
    MINE.get_or_init(|| shell_of(&std::env::current_exe().ok()?)).as_ref()
}

fn shell_of(program: &Path) -> Option<Shell> {
    let resources = program.parent()?.parent()?.join("Resources");
    let home = std::fs::read_link(resources.join("home")).ok().filter(|to| to.is_absolute())?;
    let base = runtime(&home.join(FOLDER))?.join(std::fs::read_link(resources.join("base")).ok()?);
    Some(Shell { base, home, resources })
}

/// 这个环境现在用哪个运行时（放底座的文件夹）。还没摆过壳的 None
fn runtime(folder: &Path) -> Option<PathBuf> {
    std::fs::read_link(folder.join(RUNTIME)).ok()
}

/// 底座原来的可执行文件：从壳里开的不是正在跑的这个
pub(crate) fn original() -> io::Result<PathBuf> {
    match mine() {
        Some(shell) => Ok(shell.base.clone()),
        None => std::env::current_exe().map(|me| beside_library(&me).unwrap_or(me)),
    }
}

/// `program` 在一个不全的壳里（说是哪个环境的链接没了，[`shell_of`] 认不出）：照 dylib 那个链接也找得到底座在哪。
/// 当成就在壳里的话，环境用的运行时会被改成指着壳自己（[`point`]）
fn beside_library(program: &Path) -> Option<PathBuf> {
    let library = std::fs::read_link(program.with_file_name(LIBRARY)).ok()?;
    let folder = library.parent()?.parent()?;
    library.ends_with(Path::new(FOLDER).join(RUNTIME).join(LIBRARY)).then_some(())?;
    Some(runtime(folder)?.join("keainie-base"))
}

/// 是用户从程序坞、访达直接点开的（在壳里、没有参数）：答哪个环境，和照旧开这个程序的参数。
/// 环境、程序、运行时有一样不在了就说是哪一样：什么都还没建，不能接着跑（以后认的是默认的家，会建在用户的主文件夹里）
pub(crate) fn pinned() -> Option<Result<(PathBuf, [PathBuf; 2]), String>> {
    mine().map(opened_by_hand)
}

fn opened_by_hand(shell: &Shell) -> Result<(PathBuf, [PathBuf; 2]), String> {
    let gone = |what: &str, path: &Path| Err(format!("{what}不在了：{}", path.display()));
    if !shell.home.join("dosdevices").is_dir() {
        return gone("环境", &shell.home);
    }
    let program = std::fs::read_link(shell.resources.join("program")).unwrap_or_default();
    if !program.is_file() {
        return gone("程序", &program);
    }
    // 运行时里借来的 dll 放在哪（keainie-wine 的 base.rs 的 `ntdll` 照同一个摆法）
    let ntdll = shell.base.parent().and_then(Path::parent).map(|root| root.join("lib/wine/x86_64-windows/ntdll.dll"));
    match ntdll {
        Some(ntdll) if ntdll.is_file() => Ok((shell.home.clone(), [ntdll, program])),
        _ => gone("运行时", &shell.base),
    }
}

/// 可执行文件是 `path` 的进程，从壳里开的话程序坞里叫什么
pub(crate) fn shell_name(path: &Path) -> Option<String> {
    shell_of(path)?;
    // <名字>.app/Contents/MacOS/<名字>
    Some(path.file_name()?.to_string_lossy().into_owned())
}

/// 开 `program`（Mac 上的路径，canonicalize 过的）该用哪个可执行文件：有壳的是壳里的，没有壳的是原来的。
/// 环境这时已经换给别的运行时了（自己还在旧的上跑）：壳里装的是那一个，和手里的 ntdll.dll 对不上，也用原来的
pub(crate) fn executable_for(program: &Path) -> io::Result<PathBuf> {
    let base = original()?;
    let ours = |folder: &PathBuf| runtime(folder).is_none_or(|now| Some(now.as_path()) == base.parent());
    let shell = place().filter(ours).and_then(|folder| Wanted { folder, base: &base, program }.shell(windowed));
    Ok(shell.unwrap_or(base))
}

/// 从头开的程序：该从壳里跑、现在不是的，换过去（exec，进程号不变），参数是 `arguments`。换不成照旧跑，只是程序坞里显示
/// keainie-base。换一回要十几毫秒，所以 Keainie 看到有壳就直接从壳里开（keainie-wine 的 base.rs），这里只看一眼它是不是这一版的
pub(crate) fn move_in<'a>(program: &Path, arguments: impl IntoIterator<Item = &'a String>) {
    use std::os::unix::process::CommandExt;
    let me = std::process::id().to_string();
    if std::env::var(MOVED).is_ok_and(|moved| moved == me) {
        return;
    }
    let (Ok(base), Some(folder)) = (original(), place()) else { return };
    let wanted = Wanted { folder, base: &base, program };
    // 环境从现在起归这个运行时
    if let (true, Some(bin)) = (wanted.folder.is_dir(), base.parent()) {
        if let Err(error) = point(&wanted.folder, bin) {
            return eprintln!("底座：没能把程序坞的壳换到这个运行时：{error}");
        }
    }
    // 就在这一版的壳里（不管用户把它挪到了哪）
    let inside = mine().and_then(|shell| std::fs::read_link(shell.resources.join("version")).ok());
    if inside.is_some_and(|version| wanted.version().is_some_and(|wanted| version == Path::new(&wanted))) {
        return;
    }
    if let Some(shell) = wanted.shell(windowed) {
        let _ = std::process::Command::new(shell).args(arguments).env(MOVED, me).exec();
    }
}

/// `keainie-base --adopt`：这个环境从现在起用这个底座（换了运行时的）。没摆过壳的没有要改的
pub(crate) fn adopt(home: &Path) -> io::Result<()> {
    let (folder, base) = (home.join(FOLDER), original()?);
    match base.parent() {
        Some(bin) if folder.is_dir() => point(&folder, bin),
        _ => Ok(()),
    }
}

/// `keainie-base --shell <程序>…`（Mac 上的路径）：把它们的壳先摆好，各从壳里跑一次什么也不做的。系统头一回从一个地方跑可执行文件
/// 要多花一两百毫秒，认的是路径，拷过去、改名搬过去的都省不掉，只有在那儿跑过一次才省得掉。建好图标就跑，用户头一回点不用等
pub(crate) fn warm(programs: &[String]) -> io::Result<()> {
    let base = original()?;
    let mut running = Vec::new();
    for program in programs {
        let shell = executable_for(&std::fs::canonicalize(program)?)?;
        if shell != base {
            let nothing = std::process::Stdio::null;
            running.push(std::process::Command::new(shell).arg("--list").stdin(nothing()).stdout(nothing()).spawn()?);
        }
    }
    running.iter_mut().try_for_each(|one| one.wait().map(|_| ()))
}

/// `folder` 里的 [`RUNTIME`] 指到 `bin`：任何时候看过去都是完整的一个
fn point(folder: &Path, bin: &Path) -> io::Result<()> {
    if runtime(folder).is_some_and(|now| now == bin) {
        return Ok(());
    }
    let new = folder.join(aside());
    symlink(bin, &new)?;
    std::fs::rename(&new, folder.join(RUNTIME))
}

/// 摆着的、换下来的叫什么：一个点，再是什么时候（秒），过了 [`KEPT`] 的就能删。程序的名字开头没有点（[`clean`]），
/// 可是会有数字（7-Zip），不能认成这样的
fn aside() -> String {
    static ONE: AtomicU32 = AtomicU32::new(0);
    let one = ONE.fetch_add(1, Ordering::Relaxed);
    format!(".{}-{}-{one}", seconds(), std::process::id())
}

fn seconds() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |now| now.as_secs())
}

/// 是 [`aside`] 起的名字、放了够久
fn stale(name: &std::ffi::OsStr) -> bool {
    let when = name.to_str().and_then(|name| name.strip_prefix('.')?.split_once('-')?.0.parse::<u64>().ok());
    when.is_some_and(|when| when.saturating_add(KEPT.as_secs()) < seconds())
}

/// 这个环境的壳只由一个进程摆：拿着返回的文件时就是自己。等两秒还轮不到（别的卡住了）当拿不到，这一回不用壳
fn alone(folder: &Path) -> io::Result<std::fs::File> {
    use std::os::fd::AsRawFd;
    std::fs::create_dir_all(folder)?;
    let file = std::fs::File::open(folder)?;
    let until = Instant::now() + Duration::from_secs(2);
    // 安全：fd 是刚打开的
    while unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
        let error = io::Error::last_os_error();
        if error.kind() != io::ErrorKind::WouldBlock || Instant::now() > until {
            return Err(error);
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    Ok(file)
}

/// 这个进程跑的是哪个程序
static RUNNING: OnceLock<PathBuf> = OnceLock::new();

pub(crate) fn running(program: &Path) {
    // 在壳里的话趁现在记下来：换了新的以后就看不到了
    let _ = mine();
    let _ = RUNNING.set(program.to_path_buf());
}

/// 这个进程显示了头一个窗口。不在壳里的（命令行的程序也能开窗口）另开一条线程摆好一个，下回开就有自己的名字和图标
pub(crate) fn shown() {
    if mine().is_some() || place().is_none() {
        return;
    }
    std::thread::spawn(|| {
        if let (Ok(base), Some(folder), Some(program)) = (original(), place(), RUNNING.get()) {
            Wanted { folder, base: &base, program }.shell(|_| true);
        }
    });
}

/// 这个环境的壳放在哪；不该摆的（不开窗口的、单独用底座的）答 None
fn place() -> Option<PathBuf> {
    if std::env::var_os("KEAINIE_BASE_HEADLESS").is_some() {
        return None;
    }
    let home = crate::base_folder_from(|name| std::env::var_os(name))?;
    home.join("dosdevices").is_dir().then(|| home.join(FOLDER))
}

/// 是有窗口的程序（PE 头里的 Subsystem 是 IMAGE_SUBSYSTEM_WINDOWS_GUI）
fn windowed(image: &base_pe::Image) -> bool {
    image.subsystem == 2
}

struct Wanted<'a> {
    folder: PathBuf,
    base: &'a Path,
    program: &'a Path,
}

impl Wanted<'_> {
    fn id(&self) -> String {
        format!("{:016x}", fnv1a([self.program.as_os_str().as_bytes()]))
    }

    /// 是哪个程序的哪一版、哪一份可执行文件的克隆、叫什么。dylib 不算：壳里只有一个指过去的链接。没有这个文件的 None
    fn version(&self) -> Option<String> {
        let file = |path: &Path| {
            let file = std::fs::metadata(path).ok()?;
            let facts = [file.dev(), file.ino(), file.size(), file.mtime() as u64, file.mtime_nsec() as u64];
            Some(facts.map(u64::to_le_bytes))
        };
        let versions = [file(self.program)?, file(self.base)?].concat().concat();
        let called = self.called().unwrap_or_default();
        Some(format!("{:016x}", fnv1a([&versions[..], self.program.as_os_str().as_bytes(), called.as_bytes()])))
    }

    fn called(&self) -> Option<String> {
        let name = std::fs::read_link(self.folder.with_file_name(NAMES).join(self.id())).ok()?;
        Some(name.to_str()?.into())
    }

    /// 壳里的可执行文件。摆过的看一眼就有；没有的，`wanted` 说要才摆
    fn shell(&self, wanted: impl Fn(&base_pe::Image) -> bool) -> Option<PathBuf> {
        let own = self.folder.join(self.id());
        let version = self.version()?;
        // 名字是版本的链接指着壳里的可执行文件：不用先知道壳叫什么。它只是线索，壳还是不是它要看一眼
        let ready = own.join(&version);
        let found = || {
            let shell = own.join(std::fs::read_link(&ready).ok()?);
            self.is_whole(&shell, &version).then_some(shell)
        };
        if let Some(shell) = found() {
            return Some(shell);
        }
        let file = std::fs::File::open(self.program).ok()?;
        let file = crate::runtime_registry::Mapped::new(&file)?;
        let image = base_pe::Image::parse(file.bytes()).ok().filter(|image| wanted(image))?;
        // 等到的时候别人可能已经摆好了
        let made =
            alone(&self.folder).and_then(|_only| found().map_or_else(|| self.make(&own, &ready, &version, &image), Ok));
        made.inspect_err(|error| eprintln!("底座：没能给 {} 摆程序坞的壳：{error}", self.program.display())).ok()
    }

    /// 真是照 `version` 摆全了的：壳会被用户拖走，换新的换到一半被杀的话链接和壳对不上（交出去就在壳里没完没了地重开自己），
    /// 里面的东西也会坏。不是的重摆一个
    fn is_whole(&self, shell: &Path, version: &str) -> bool {
        let (Ok(file), Ok(base)) = (std::fs::metadata(shell), std::fs::metadata(self.base)) else { return false };
        file.is_file()
            && file.size() == base.size()
            && file.mode() & 0o111 != 0
            && shell_of(shell).is_some_and(|inside| {
                let made = std::fs::read_link(inside.resources.join("version"));
                Some(inside.home.as_path()) == self.folder.parent() && made.is_ok_and(|made| made == Path::new(version))
            })
    }

    /// 只在 [`alone`] 拿着时叫
    fn make(&self, own: &Path, ready: &Path, version: &str, image: &base_pe::Image) -> io::Result<PathBuf> {
        let (Some(home), Some(bin), Some(base)) = (self.folder.parent(), self.base.parent(), self.base.file_name())
        else {
            return Err(io::ErrorKind::InvalidInput.into());
        };
        point(&self.folder, bin)?;
        std::fs::create_dir_all(own)?;
        let name = name_of(self.called(), image, self.program);
        let bundle = own.join(format!("{name}.app"));
        // 先在旁边摆好。半路出错的（盘满了）不留
        let new = own.join(aside());
        let build = || {
            let (programs, resources) = (new.join("Contents/MacOS"), new.join("Contents/Resources"));
            std::fs::create_dir_all(&programs)?;
            std::fs::create_dir_all(&resources)?;
            std::fs::copy(self.base, programs.join(&name))?;
            symlink(self.folder.join(RUNTIME).join(LIBRARY), programs.join(LIBRARY))?;
            for (link, to) in
                [("home", home), ("program", self.program), ("base", Path::new(base)), ("version", Path::new(version))]
            {
                symlink(to, resources.join(link))?;
            }
            for (language, words) in WORDS {
                std::fs::create_dir(resources.join(language))?;
                std::fs::write(resources.join(language).join("Localizable.strings"), words)?;
            }
            let icon = icon_of(image);
            if let Some(icon) = &icon {
                std::fs::write(resources.join("program.icns"), icon)?;
            }
            std::fs::write(new.join("Contents/Info.plist"), info(&name, &self.id(), icon.is_some()))?;
            put(&new, &bundle)
        };
        build().inspect_err(|_| {
            let _ = std::fs::remove_dir_all(&new);
        })?;
        self.tidy(own, &bundle)?;
        // 链接指的是相对的位置：和壳一起在 `own` 里
        let shell: PathBuf = [&format!("{name}.app"), "Contents/MacOS", &name].iter().collect();
        symlink(&shell, ready)?;
        Ok(own.join(shell))
    }

    /// 刚换上了 `bundle`：旧版本的链接、旧名字的壳不要了，放了够久的旧壳、摆到一半的删掉；程序没了的（安装包开在临时文件夹里的、
    /// 卸掉了的），壳整个不要
    fn tidy(&self, own: &Path, bundle: &Path) -> io::Result<()> {
        let file = |path: &Path| std::fs::symlink_metadata(path).map(|m| (m.dev(), m.ino()));
        let kept = file(bundle)?;
        for entry in std::fs::read_dir(own)?.flatten() {
            let path = entry.path();
            if entry.file_type()?.is_symlink() {
                std::fs::remove_file(path)?;
            } else if file(&path)? == kept {
                // 磁盘不分大小写：换了内容，名字还可能是旧的写法
                std::fs::rename(path, bundle)?;
            } else if path.extension().is_some_and(|kind| kind == "app") {
                std::fs::rename(path, own.join(aside()))?;
            }
        }
        let drives = self.folder.with_file_name("dosdevices");
        for entry in std::fs::read_dir(&self.folder)?.flatten() {
            if !entry.file_type()?.is_dir() {
                if stale(&entry.file_name()) {
                    let _ = std::fs::remove_file(entry.path());
                }
                continue;
            }
            for inside in std::fs::read_dir(entry.path())?.flatten() {
                let (path, name) = (inside.path(), inside.file_name());
                let program = || std::fs::read_link(path.join("Contents/Resources/program"));
                if stale(&name) {
                    let _ = std::fs::remove_dir_all(path);
                } else if name.to_string_lossy().ends_with(".app")
                    && program().is_ok_and(|to| gone_for_good(&drives, &to))
                {
                    let _ = std::fs::remove_dir_all(entry.path());
                }
            }
        }
        Ok(())
    }
}

/// `program` 是真的没了，不是它的盘没插着：包含它的盘符（`drives` 里的链接）指着的文件夹都还在；在 /Volumes 里的，那个盘也在
/// （盘符可能已经收回了。和 Keainie 收回盘符是一个规矩，keainie-core 的 `winpath.rs`）
fn gone_for_good(drives: &Path, program: &Path) -> bool {
    let drives = std::fs::read_dir(drives).into_iter().flatten().flatten();
    let mut folders = drives.filter_map(|drive| std::fs::read_link(drive.path()).ok());
    let inside = program.strip_prefix("/Volumes").ok().and_then(|inside| inside.components().next());
    !program.exists()
        && folders.all(|folder| !program.starts_with(&folder) || folder.exists())
        && inside.is_none_or(|volume| Path::new("/Volumes").join(volume).exists())
}

/// `new` 换到 `at` 上：那里有旧的就对调，旧的留在 `new`（什么时候删见 [`KEPT`]）。任何时候看过去都是完整的一个
fn put(new: &Path, at: &Path) -> io::Result<()> {
    if std::fs::rename(new, at).is_ok() {
        return Ok(());
    }
    let path = |path: &Path| std::ffi::CString::new(path.as_os_str().as_bytes()).map_err(io::Error::from);
    let (from, to) = (path(new)?, path(at)?);
    // 安全：两个路径都以 0 结尾（man renamex_np）
    match unsafe { libc::renamex_np(from.as_ptr(), to.as_ptr(), libc::RENAME_SWAP) } {
        0 => Ok(()),
        _ => Err(io::Error::last_os_error()),
    }
}

fn info(name: &str, id: &str, icon: bool) -> String {
    let escape = |text: &str| text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let name = escape(name);
    let mut keys = vec![
        ("CFBundleName", name.clone()),
        ("CFBundleDisplayName", name.clone()),
        ("CFBundleExecutable", name),
        ("CFBundleIdentifier", format!("{IDENTIFIER}{id}")),
        ("CFBundlePackageType", "APPL".into()),
        ("CFBundleShortVersionString", "1".into()),
        ("CFBundleVersion", "1".into()),
    ];
    if icon {
        keys.push(("CFBundleIconFile", "program".into()));
    }
    let keys: String = keys.iter().map(|(key, value)| format!("<key>{key}</key><string>{value}</string>\n")).collect();
    // LSUIElement：用到 AppKit 可是一直没有窗口的（浏览器的好些子进程）不在程序坞里占位置，显示头一个窗口时才变成平常的程序。
    // CFBundleAllowMixedLocalizations：系统的「打开」「存储」这些面板照用户的语言
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
         <plist version=\"1.0\"><dict>\n{keys}\
         <key>LSUIElement</key><true/>\n\
         <key>CFBundleAllowMixedLocalizations</key><true/>\n\
         <key>NSHighResolutionCapable</key><true/>\n</dict></plist>\n"
    )
}

fn icon_of(image: &base_pe::Image) -> Option<Vec<u8>> {
    // 资源的类型：RT_ICON、RT_GROUP_ICON。头一组就是资源管理器里显示的
    const ICON: u16 = 3;
    const GROUP: u16 = 14;
    let group = *image.numbered_resources(GROUP).ok()?.first()?;
    base_nt::icns::from_group(group, |id| image.numbered_resource(ICON, id).ok().flatten())
}

/// 图标上的名字（`called`）；没有图标的，版本资源里的 FileDescription（任务管理器、「打开方式」里显示的也是它）；
/// 都没有、洗完不剩什么的用文件名
fn name_of(called: Option<String>, image: &base_pe::Image, program: &Path) -> String {
    const RT_VERSION: u16 = 16;
    let versions = image.numbered_resources(RT_VERSION).unwrap_or_default();
    let said = versions.first().map(|version| base_nt::installer::field(version, "FileDescription"));
    let file = program.file_stem().unwrap_or_default().to_string_lossy();
    let names = [called, said, Some(file.to_string())];
    let name = names.iter().flatten().find_map(|name| clean(name)).unwrap_or_else(|| "Windows".into());
    if !belongs_to_mac(&name) {
        return name;
    }
    // 和 Mac 自带的程序同名：带上文件名，看得出不是那个
    clean(&format!("{name} ({file}.exe)")).filter(|name| !belongs_to_mac(name)).unwrap_or_else(|| "Windows".into())
}

/// 名字能不能放心当文件名、放在程序坞里：
/// - 斜杠、冒号（访达里显示成斜杠）换成全角的，换行、控制字符当空格：写不到壳的文件夹外面；
/// - 开头的点去掉：不会变成看不见的文件；
/// - 改变显示次序的、看不见的字去掉（Unicode 的 Bidi_Control，和零宽的那几个）：看到的就是真的名字；
/// - 最长 60 个字、180 个字节（一个文件名最长 255 个字节）。
///
/// 什么都不剩的答 None
fn clean(name: &str) -> Option<String> {
    let kept = name.chars().filter_map(|c| match c {
        '/' => Some('／'),
        '\\' => Some('＼'),
        ':' => Some('：'),
        '\u{061c}' | '\u{200b}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' => None,
        '\u{00ad}' | '\u{034f}' | '\u{115f}' | '\u{1160}' | '\u{3164}' | '\u{feff}' | '\u{ffa0}' => None,
        '\u{fff0}'..='\u{ffff}' | '\u{e0000}'..='\u{e0fff}' => None,
        c if c.is_control() || c.is_whitespace() => Some(' '),
        c => Some(c),
    });
    let kept: String = kept.collect();
    let words = kept.split(' ').filter(|word| !word.is_empty()).collect::<Vec<_>>().join(" ");
    let mut out = String::new();
    for (i, c) in words.trim_start_matches(['.', ' ']).chars().enumerate() {
        if i == 60 || out.len() + c.len_utf8() > 180 {
            break;
        }
        out.push(c);
    }
    let out = out.trim_end().to_string();
    (!out.is_empty() && out != LIBRARY).then_some(out)
}

/// Mac 自带的程序里有没有叫这个的（文件名，不分大小写）
fn belongs_to_mac(name: &str) -> bool {
    ["/System/Applications", "/System/Applications/Utilities", "/System/Library/CoreServices"]
        .iter()
        .any(|folder| Path::new(folder).join(format!("{name}.app")).exists())
}

/// FNV-1a，公开的散列算法：只拿来起名字
fn fnv1a<const N: usize>(parts: [&[u8]; N]) -> u64 {
    let bytes = parts.iter().flat_map(|part| part.iter());
    bytes.fold(0xcbf2_9ce4_8422_2325, |hash, &byte| (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_stay_inside_and_say_what_they_are() {
        for (said, name) in [
            ("7-Zip File Manager", Some("7-Zip File Manager")),
            ("记事本", Some("记事本")),
            ("../../../../Applications/Safari", Some("／..／..／..／Applications／Safari")),
            (r"..\..\x", Some("＼..＼x")),
            ("a:b\r\nc\td", Some("a：b c d")),
            ("...hidden", Some("hidden")),
            (". .x", Some("x")),
            ("\u{202e}gpj.exe\u{202c}", Some("gpj.exe")),
            ("a\u{200b}\u{2066}b\u{2069}\u{feff}\u{3164}", Some("ab")),
            ("", None),
            (" \u{200f}. ", None),
            ("libbase_host.dylib", None),
        ] {
            assert_eq!(clean(said).as_deref(), name, "{said:?}");
        }
        let long = clean(&"长".repeat(500)).unwrap();
        assert!(long.len() <= 180 && long.chars().count() == 60);
        assert!(clean(&"👩‍👩‍👧‍👦".repeat(50)).unwrap().len() <= 180);
        // Keainie 那边照这个找壳（keainie-wine 的 base.rs 有一样的一条）
        assert_eq!(format!("{:016x}", fnv1a([b"/a"])), "07d66707b49cd92d");
        assert!(belongs_to_mac("system settings"));
        assert!(!belongs_to_mac("7-Zip File Manager"));
        let plist = info("a<b>&c", "00", false);
        assert!(plist.contains("<string>a&lt;b&gt;&amp;c</string>") && !plist.contains("CFBundleIconFile"));
    }

    /// 一个 PE：子系统是 `subsystem`，版本资源里的说明是 `description`（空的不写），带一个图标
    fn pe(subsystem: u16, description: &str) -> Vec<u8> {
        let wide = |text: &str| -> Vec<u8> { format!("{text}\0").encode_utf16().flat_map(u16::to_le_bytes).collect() };
        let mut version = wide("FileDescription");
        version.extend(wide(description));
        let mut bitmap: Vec<u8> =
            [40u32, 16, 32, 32 << 16 | 1, 0, 0, 0, 0, 0, 0].iter().flat_map(|n| n.to_le_bytes()).collect();
        bitmap.resize(40 + 16 * 16 * 4 + 64, 0x80);
        let group = [&[0, 0, 1, 0, 1, 0, 16, 16, 0, 0, 1, 0, 32, 0, 0, 0, 0, 0, 7, 0][..]].concat();
        let kinds: Vec<(u32, u32, &[u8])> = vec![(3, 7, &bitmap), (14, 1, &group), (16, 1, &version)];
        let kinds = &kinds[..if description.is_empty() { 2 } else { 3 }];
        // 类型一层；每一样再两层目录（各 24 字节）、一个叶子（16 字节），内容放在最后
        let directory = |entries: &[(u32, u32)]| {
            let mut out = vec![0; 14];
            out.extend((entries.len() as u16).to_le_bytes());
            out.extend(entries.iter().flat_map(|(id, to)| [id.to_le_bytes(), to.to_le_bytes()].concat()));
            out
        };
        const DIRECTORY: u32 = 1 << 31;
        let first = 16 + 8 * kinds.len() as u32;
        let (at, mut content) = (|i: usize| first + 64 * i as u32, first + 64 * kinds.len() as u32);
        let mut resources =
            directory(&kinds.iter().enumerate().map(|(i, k)| (k.0, DIRECTORY | at(i))).collect::<Vec<_>>());
        for (i, (_, id, body)) in kinds.iter().enumerate() {
            resources.extend(directory(&[(*id, DIRECTORY | (at(i) + 24))]));
            resources.extend(directory(&[(1033, at(i) + 48)]));
            resources.extend([0x1000 + content, body.len() as u32, 0, 0].iter().flat_map(|n| n.to_le_bytes()));
            content += (body.len() as u32).next_multiple_of(4);
        }
        for (_, _, body) in kinds {
            resources.extend(*body);
            resources.resize(resources.len().next_multiple_of(4), 0);
        }
        let mut out = vec![0; 0x200];
        let mut put = |at: usize, bytes: &[u8]| out[at..at + bytes.len()].copy_from_slice(bytes);
        put(0, b"MZ");
        put(0x3c, &[0x40]);
        put(0x40, b"PE\0\0");
        put(0x44, &[0x64, 0x86, 1, 0]);
        put(0x54, &[240, 0, 0x22, 0]);
        let optional = 0x58;
        let size = (resources.len() as u32).next_multiple_of(0x200);
        let numbers =
            [(16, 0x1000), (32, 0x1000), (36, 0x200), (56, 0x1000 + size.next_multiple_of(0x1000)), (60, 0x200)];
        for (at, value) in numbers.into_iter().chain([(24, 0x40_0000), (108, 16), (128, 0x1000), (132, size)]) {
            put(optional + at, &u32::to_le_bytes(value));
        }
        put(optional, &[0x0b, 2]);
        put(optional + 40, &[6, 0, 0, 0, 0, 0, 0, 0, 6, 0]);
        put(optional + 68, &subsystem.to_le_bytes());
        let section = optional + 240;
        put(section, b".rsrc");
        for (at, value) in [(8, size), (12, 0x1000), (16, size), (20, 0x200), (36, 0x4000_0040)] {
            put(section + at, &u32::to_le_bytes(value));
        }
        out.extend(resources);
        out.resize(0x200 + size as usize, 0);
        out
    }

    /// 名字照程序自己说的，说的是 Mac 自带的程序时带上文件名；图标是它的
    #[test]
    fn the_shell_says_what_the_program_says() {
        let (root, base, program) = environment("says");
        let folder = root.0.join(FOLDER);
        for (said, name) in
            [("Setup & Go", "Setup & Go"), ("System Settings", "System Settings (Setup.exe)"), ("\u{202e}..", "Setup")]
        {
            std::fs::write(&program, pe(2, said)).unwrap();
            let wanted = Wanted { folder: folder.clone(), base: &base, program: &program };
            let shell = wanted.shell(windowed).unwrap();
            assert_eq!(shell.file_name().unwrap().to_str(), Some(name));
            assert_eq!(bundles(&folder), [format!("{name}.app")], "旧名字的不留");
            let contents = shell.ancestors().nth(2).unwrap();
            assert!(std::fs::read(contents.join("Resources/program.icns")).unwrap().starts_with(b"icns"));
            let read = |key: &str| {
                let plist = contents.join("Info.plist");
                let said =
                    std::process::Command::new("/usr/bin/plutil").args(["-extract", key, "raw"]).arg(plist).output();
                String::from_utf8(said.unwrap().stdout).unwrap().trim_end().to_string()
            };
            assert_eq!(read("CFBundleName"), name);
            assert!(read("CFBundleIdentifier").starts_with(IDENTIFIER));
        }
    }

    struct Folder(PathBuf);

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// 一个环境、一份假的底座、一个 PE
    fn environment(name: &str) -> (Folder, PathBuf, PathBuf) {
        let root = std::env::temp_dir().join(format!("keainie-shells-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("bin")).unwrap();
        let root = std::fs::canonicalize(root).unwrap();
        for file in ["keainie-base", LIBRARY] {
            std::fs::write(root.join("bin").join(file), file).unwrap();
        }
        let runs = std::os::unix::fs::PermissionsExt::from_mode(0o755);
        std::fs::set_permissions(root.join("bin/keainie-base"), runs).unwrap();
        let program = root.join("Setup.exe");
        std::fs::write(&program, pe(2, "")).unwrap();
        let ntdll = root.join("lib/wine/x86_64-windows/ntdll.dll");
        std::fs::create_dir_all(ntdll.parent().unwrap()).unwrap();
        std::fs::write(ntdll, "").unwrap();
        std::fs::create_dir(root.join("dosdevices")).unwrap();
        (Folder(root.clone()), root.join("bin/keainie-base"), program)
    }

    /// 每个程序的文件夹里放着的，除了链接：壳（`.app`），换下来的、摆到一半的
    fn folders(folder: &Path, bundles: bool) -> Vec<String> {
        let owns = std::fs::read_dir(folder).into_iter().flatten().map(|own| own.unwrap());
        let owns = owns.filter(|own| own.file_type().unwrap().is_dir());
        let mut found: Vec<_> = owns
            .flat_map(|own| std::fs::read_dir(own.path()).unwrap())
            .map(|inside| inside.unwrap())
            .filter(|inside| inside.file_type().unwrap().is_dir())
            .map(|inside| inside.file_name().into_string().unwrap())
            .filter(|name| name.ends_with(".app") == bundles)
            .collect();
        found.sort();
        found
    }

    fn bundles(folder: &Path) -> Vec<String> {
        folders(folder, true)
    }

    fn move_to(folder: &Path, old: &str, back: u64) {
        let (_, rest) = old.split_once('-').unwrap();
        std::fs::rename(folder.join(old), folder.join(format!(".{}-{rest}", seconds() - back))).unwrap();
    }

    #[test]
    fn one_program_has_one_shell() {
        let (root, base, program) = environment("one");
        let folder = root.0.join(FOLDER);
        let shell = |program: &Path| Wanted { folder: folder.clone(), base: &base, program }.shell(windowed);
        let first = shell(&program).unwrap();
        assert!(first.ends_with("Setup.app/Contents/MacOS/Setup"), "{}", first.display());
        assert_eq!((shell_name(&first).as_deref(), shell_name(&base)), (Some("Setup"), None));
        assert_eq!(std::fs::read(&first).unwrap(), b"keainie-base");
        assert_eq!(std::fs::read(first.with_file_name(LIBRARY)).unwrap(), LIBRARY.as_bytes());
        let made = std::fs::metadata(&first).unwrap().ino();
        assert_eq!(shell(&program).unwrap(), first);
        assert_eq!(std::fs::metadata(&first).unwrap().ino(), made, "同一个，不重摆");

        let inside = shell_of(&first).unwrap();
        assert_eq!(inside.base, base);
        assert_eq!(std::fs::read_link(inside.resources.join("program")).unwrap(), program);
        assert_eq!(inside.home, root.0);
        assert!(shell_of(&base).is_none());

        // 底座换了版本：还是这个地方，里面是新的
        std::fs::write(base.with_file_name(LIBRARY), "newer").unwrap();
        assert_eq!(shell(&program).unwrap(), first);
        assert_eq!(std::fs::metadata(&first).unwrap().ino(), made, "dylib 只是个链接，不为它重摆");
        assert_eq!(std::fs::read(first.with_file_name(LIBRARY)).unwrap(), b"newer");
        std::fs::write(&base, "newer base").unwrap();
        assert_eq!(shell(&program).unwrap(), first);
        assert_eq!(std::fs::read(&first).unwrap(), b"newer base");
        assert_eq!(bundles(&folder), ["Setup.app"]);
        // 换下来的先留着：别的进程可能正从那里起步
        let own = first.ancestors().nth(4).unwrap();
        let old = folders(&folder, false);
        assert_eq!(std::fs::read(own.join(&old[0]).join("Contents/MacOS/Setup")).unwrap(), b"keainie-base");
        move_to(own, &old[0], 599);
        std::fs::write(&base, "newest base").unwrap();
        shell(&program).unwrap();
        let old = folders(&folder, false);
        assert_eq!(old.len(), 2);
        // 放够了才删
        old.iter().for_each(|old| move_to(own, old, 601));
        std::fs::write(&base, "last base").unwrap();
        shell(&program).unwrap();
        assert_eq!(folders(&folder, false).len(), 1);

        // 别的程序各有一个；没了的程序，壳跟着没
        let other = root.0.join("Other.exe");
        std::fs::copy(&program, &other).unwrap();
        shell(&other).unwrap();
        assert_eq!(bundles(&folder), ["Other.app", "Setup.app"]);
        std::fs::remove_file(&program).unwrap();
        let third = root.0.join("Third.exe");
        std::fs::copy(&other, &third).unwrap();
        shell(&third).unwrap();
        assert_eq!(bundles(&folder), ["Other.app", "Third.app"]);
        // 外接盘拔着的时候程序也不见了，盘插回来，留在程序坞里的还要能点
        let (disk, on_disk) = (root.0.join("disk"), root.0.join("disk/Game.exe"));
        std::fs::create_dir(&disk).unwrap();
        std::fs::copy(&third, &on_disk).unwrap();
        symlink(&disk, root.0.join("dosdevices/d:")).unwrap();
        shell(&on_disk).unwrap();
        let shell_again = |program: &Path| {
            std::fs::write(program, [std::fs::read(program).unwrap(), b"newer".into()].concat()).unwrap();
            shell(program).unwrap();
        };
        std::fs::rename(&disk, root.0.join("unplugged")).unwrap();
        shell_again(&third);
        assert_eq!(bundles(&folder), ["Game.app", "Other.app", "Third.app"]);
        // 插回来了，程序是真的删了
        std::fs::rename(root.0.join("unplugged"), &disk).unwrap();
        std::fs::remove_file(&on_disk).unwrap();
        shell_again(&third);
        assert_eq!(bundles(&folder), ["Other.app", "Third.app"]);
        // 盘符已经收回了的，看那个盘在不在
        assert!(!gone_for_good(&root.0.join("dosdevices"), Path::new("/Volumes/没有插的盘/Game.exe")));
        // 用户那边叫别的名字的（后来才建的图标）：壳跟着叫，照样只有一个
        let called = |name: &str, by: &str| {
            let names = root.0.join(NAMES);
            std::fs::create_dir_all(&names).unwrap();
            let _ = std::fs::remove_file(names.join(by));
            symlink(name, names.join(by)).unwrap();
        };
        let id = Wanted { folder: folder.clone(), base: &base, program: &third }.id();
        called("第三个", &id);
        assert!(shell(&third).unwrap().ends_with("第三个.app/Contents/MacOS/第三个"));
        assert_eq!(bundles(&folder), ["Other.app", "第三个.app"]);
        called("../../外面", &id);
        assert!(shell(&third).unwrap().ends_with("／..／外面.app/Contents/MacOS/／..／外面"));
        std::fs::remove_dir_all(root.0.join(NAMES)).unwrap();
        assert!(shell(&third).unwrap().ends_with("Third.app/Contents/MacOS/Third"));
        // 名字开头是数字的，不当成放旧了的
        let numbered = root.0.join("manager.exe");
        std::fs::write(&numbered, pe(2, "7-Zip File Manager")).unwrap();
        assert!(shell(&numbered).unwrap().is_file());
        std::fs::copy(&other, &program).unwrap();
        shell(&program).unwrap();
        assert!(bundles(&folder).contains(&"7-Zip File Manager.app".to_string()));
    }

    /// 命令行的程序、不是程序的：什么都不摆；显示过窗口的才摆，以后开就有
    #[test]
    fn programs_without_windows_have_none() {
        let (root, base, program) = environment("none");
        let folder = root.0.join(FOLDER);
        let wanted = Wanted { folder: folder.clone(), base: &base, program: &program };
        std::fs::write(&program, pe(3, "")).unwrap();
        assert!(wanted.shell(windowed).is_none());
        assert!(!folder.exists());
        assert!(wanted.shell(|_| true).is_some());
        assert!(wanted.shell(windowed).is_some(), "下一回开");
        std::fs::write(&program, "MZ").unwrap();
        assert!(wanted.shell(|_| true).is_none());
    }

    /// 几个进程一起头一回开同一个程序：都拿到能用的，不剩半截的
    #[test]
    fn several_at_once_agree() {
        let (root, base, program) = environment("many");
        let folder = root.0.join(FOLDER);
        std::thread::scope(|scope| {
            for _ in 0..8 {
                let (folder, base, program) = (folder.clone(), &base, &program);
                scope.spawn(move || {
                    let wanted = Wanted { folder, base, program };
                    let shell = wanted.shell(windowed).unwrap();
                    assert_eq!(std::fs::read(shell).unwrap(), b"keainie-base");
                });
            }
        });
        assert_eq!(bundles(&folder), ["Setup.app"]);
    }

    /// 换新的换到一半被杀的（壳是新的，链接还说是旧的）、里面坏了的：不交出去，重摆一个。壳不全的，里面跑着的照样找得到底座，
    /// 不会把环境的运行时改成指着壳自己
    #[test]
    fn a_shell_that_does_not_fit_is_made_again() {
        use std::os::unix::fs::PermissionsExt;
        let (root, base, program) = environment("broken");
        let folder = root.0.join(FOLDER);
        let shell = || Wanted { folder: folder.clone(), base: &base, program: &program }.shell(windowed).unwrap();
        let first = shell();
        let resources = shell_of(&first).unwrap().resources;
        let version = std::fs::read_link(resources.join("version")).unwrap();
        type Break = fn(&Path, &Path);
        let broken: [(&str, Break); 7] = [
            ("别的版本", |_, resources| {
                std::fs::remove_file(resources.join("version")).unwrap();
                symlink("0123456789abcdef", resources.join("version")).unwrap();
            }),
            ("不说版本", |_, resources| std::fs::remove_file(resources.join("version")).unwrap()),
            ("不说环境", |_, resources| std::fs::remove_file(resources.join("home")).unwrap()),
            // 整个环境拷了一份：里面的壳还说自己是原来那个环境的，那个也好好的
            ("别的环境", |_, resources| {
                let home = std::fs::read_link(resources.join("home")).unwrap();
                let other = home.join("other");
                std::fs::create_dir_all(other.join(FOLDER)).unwrap();
                symlink(runtime(&home.join(FOLDER)).unwrap(), other.join(FOLDER).join(RUNTIME)).unwrap();
                std::fs::remove_file(resources.join("home")).unwrap();
                symlink(other, resources.join("home")).unwrap();
            }),
            ("不说底座", |_, resources| std::fs::remove_file(resources.join("base")).unwrap()),
            ("不让跑", |shell, _| std::fs::set_permissions(shell, PermissionsExt::from_mode(0o644)).unwrap()),
            ("半截", |shell, _| std::fs::write(shell, "keai").unwrap()),
        ];
        for (what, damage) in broken {
            assert_eq!(shell(), first, "{what}");
            let made = std::fs::metadata(&first).unwrap().ino();
            damage(&first, &resources);
            if what == "不说环境" {
                assert!(shell_of(&first).is_none());
                assert_eq!(beside_library(&first).as_ref(), Some(&base));
            }
            assert_eq!(shell(), first, "{what}");
            assert_ne!(std::fs::metadata(&first).unwrap().ino(), made, "{what}：重摆了");
            assert_eq!(std::fs::read_link(resources.join("version")).unwrap(), version, "{what}");
            assert_eq!(std::fs::read(&first).unwrap(), b"keainie-base", "{what}");
        }
        assert_eq!(bundles(&folder), ["Setup.app"]);
        assert_eq!(beside_library(&base), None, "底座自己旁边的 dylib 是真的");
    }

    /// 用户把壳从程序坞拖去别处了：再开就再摆一个；说明只差大小写的新版换上去以后，答的那个真有
    #[test]
    fn a_shell_that_went_away_is_made_again() {
        let (root, base, program) = environment("away");
        let folder = root.0.join(FOLDER);
        let shell = || Wanted { folder: folder.clone(), base: &base, program: &program }.shell(windowed).unwrap();
        std::fs::write(&program, pe(2, "Nice Tool")).unwrap();
        let first = shell();
        std::fs::rename(first.ancestors().nth(3).unwrap(), root.0.join("Nice Tool.app")).unwrap();
        assert!(!first.exists());
        assert_eq!(shell(), first);
        assert!(first.is_file());
        std::fs::write(&program, pe(2, "Nice tool")).unwrap();
        let second = shell();
        assert!(second.is_file() && second.ends_with("Nice tool.app/Contents/MacOS/Nice tool"));
        assert_eq!(bundles(&folder), ["Nice tool.app"]);
        // 摆不成的不留半份
        std::fs::remove_file(&base).unwrap();
        let wanted = Wanted { folder: folder.clone(), base: &base, program: &program };
        let image = std::fs::read(&program).unwrap();
        let (own, ready) = (folder.join("x"), folder.join("x/ready"));
        assert!(wanted.make(&own, &ready, "0", &base_pe::Image::parse(&image).unwrap()).is_err());
        assert_eq!(std::fs::read_dir(own).unwrap().count(), 0);
    }

    /// 壳挪到哪里、换了哪个运行时，点开的都是原来那个环境里的那个程序；少了什么就停下，说得出是什么
    #[test]
    fn a_shell_knows_its_environment() {
        let (root, base, program) = environment("knows");
        let folder = root.0.join(FOLDER);
        let shell = Wanted { folder: folder.clone(), base: &base, program: &program }.shell(windowed).unwrap();
        let away = root.0.join("away/Applications/Keainie");
        std::fs::create_dir_all(&away).unwrap();
        std::fs::rename(shell.ancestors().nth(3).unwrap(), away.join("Setup.app")).unwrap();
        let shell = away.join("Setup.app/Contents/MacOS/Setup");
        let opened = || opened_by_hand(&shell_of(&shell).unwrap());
        let ntdll = |root: &Path| root.join("lib/wine/x86_64-windows/ntdll.dll");
        assert_eq!(opened().unwrap(), (root.0.clone(), [ntdll(&root.0), program.clone()]));

        // 换了运行时，旧的没了
        let newer = root.0.join("newer");
        for name in ["bin", "lib"] {
            std::fs::create_dir_all(&newer).unwrap();
            std::fs::rename(root.0.join(name), newer.join(name)).unwrap();
        }
        assert!(opened().unwrap_err().contains("运行时不在了"));
        point(&folder, &newer.join("bin")).unwrap();
        assert_eq!(opened().unwrap(), (root.0.clone(), [ntdll(&newer), program.clone()]));
        assert_eq!(std::fs::read(shell.with_file_name(LIBRARY)).unwrap(), LIBRARY.as_bytes());

        std::fs::remove_file(&program).unwrap();
        assert!(opened().unwrap_err().contains("程序不在了"));
        std::fs::remove_dir(root.0.join("dosdevices")).unwrap();
        assert!(opened().unwrap_err().contains("环境不在了"));
    }

    /// 摆壳的那个停住了：别的等一会儿就不等了，照旧开
    #[test]
    fn nobody_waits_forever() {
        let (root, base, program) = environment("waits");
        let folder = root.0.join(FOLDER);
        let held = alone(&folder).unwrap();
        let wanted = Wanted { folder: folder.clone(), base: &base, program: &program };
        let start = Instant::now();
        assert!(wanted.shell(windowed).is_none());
        assert!((2.0..4.0).contains(&start.elapsed().as_secs_f64()));
        drop(held);
        assert!(wanted.shell(windowed).is_some());
    }

    #[test]
    fn every_language_says_the_same() {
        let keys = |words: &str| -> Vec<String> {
            let lines = words.lines().filter(|line| line.starts_with('"'));
            lines.map(|line| line.split('"').nth(1).unwrap().to_string()).collect()
        };
        for (language, words) in WORDS {
            assert_eq!(keys(words), ["shell.open_again", "shell.program_gone"], "{language}");
        }
    }
}
