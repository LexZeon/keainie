//! `keainie runtime install`：从钉死的发布页下载 Wine，核对大小和 sha256，解压，写 manifest。
//! Keainie 自建的 Wine 还要从 Gcenx 构建复制依赖库（见 `Pin::deps_from`）。
//!
//! 可以重复运行：已经装好的直接返回；下载过、校验通过的压缩包会复用。
//! 先解压到隐藏的临时目录，全部成功后才改名成正式目录，中途失败不会留下半个运行时。
//! 用系统自带的 curl、shasum、tar，不引入额外依赖。

use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

use anyhow::{bail, Context, Result};
use keainie_core::runlog::fill;
use keainie_core::runtime::MANIFEST_FILE;
use keainie_core::{Home, RuntimeKind, RuntimeManifest};

use crate::pins::{self, Pin};
use crate::Words;

/// 退出码：被信号停掉的没有码，打它退出的样子
pub(crate) fn code(status: &std::process::ExitStatus) -> String {
    status.code().map_or_else(|| status.to_string(), |c| c.to_string())
}

#[derive(Debug)]
pub enum Outcome {
    AlreadyInstalled(PathBuf),
    Installed(PathBuf),
}

/// 安装、清缓存和移除运行时会动到同一批文件。锁住根目录，进程退出时系统会自动放锁。
pub(crate) fn install_lock(home: &Home, w: &Words) -> Result<std::fs::File> {
    install_lock_after(home, || (), w)
}

/// 别人正拿着的，先叫一声 `waits` 再等：别的运行时可能正在下，一等好几分钟
pub(crate) fn install_lock_after(home: &Home, waits: impl FnOnce(), w: &Words) -> Result<std::fs::File> {
    let lock = std::fs::File::open(home.root())?;
    match lock.try_lock() {
        Ok(()) => return Ok(lock),
        Err(std::fs::TryLockError::WouldBlock) => waits(),
        Err(std::fs::TryLockError::Error(_)) => {}
    }
    lock.lock().with_context(|| fill(&w.lock_failed, &[]))?;
    Ok(lock)
}

/// 持有安装锁时使用。同名遗留预备目录属于上一轮中断的安装，普通失败会在返回时清理。
pub(crate) struct Staging<'a>(&'a Path);

impl<'a> Staging<'a> {
    pub(crate) fn create(dir: &'a Path, w: &Words) -> Result<Self> {
        match std::fs::symlink_metadata(dir) {
            Ok(m) if m.is_dir() => std::fs::remove_dir_all(dir)?,
            Ok(_) => bail!(fill(&w.not_staging, &[&dir.display().to_string()])),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
        std::fs::create_dir(dir)?;
        Ok(Self(dir))
    }
}

impl Drop for Staging<'_> {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(self.0);
    }
}

/// `quiet` 为 true 时不显示 curl 的进度条（给 `--json` 用）。
///
/// 已经装好的运行时如果还是 Mac 应用包（以前的版本装的），顺便改成普通目录（见 [`unbundle`]）；
/// 它有程序在运行时报错，请用户等程序结束再运行一次。
pub fn install(home: &Home, pin: &Pin, quiet: bool) -> Result<Outcome> {
    install_with(home, pin, quiet, &Words::default())
}

/// 同 [`install`]，出错的话照 `words` 说（命令行照用户的语言取好交进来，ADR 0213 第二十九轮）
pub fn install_with(home: &Home, pin: &Pin, quiet: bool, words: &Words) -> Result<Outcome> {
    home.ensure()?;
    let _lock = install_lock(home, words)?;
    install_impl(home, pin, quiet, true, words)
}

fn install_impl(home: &Home, pin: &Pin, quiet: bool, direct: bool, w: &Words) -> Result<Outcome> {
    let dest = home.runtimes().join(pin.id);
    keainie_core::paths::check_managed_path(home.root(), &dest.join(MANIFEST_FILE))?;
    if dest.join(MANIFEST_FILE).exists() {
        let m = RuntimeManifest::load_with(&dest, &w.manifest_read, &w.manifest_format)?;
        if m.sha256 == pin.sha256 && dest.join(&m.entry).is_file() {
            // 作为别的运行时的依赖时，改名失败不影响安装（doctor 会继续提示）。
            match unbundle_installed(&dest, m, w) {
                Err(e) if direct => return Err(e),
                _ => {}
            }
            return Ok(Outcome::AlreadyInstalled(dest));
        }
        bail!(fill(&w.exists_mismatch, &[&dest.display().to_string()]));
    }

    // 依赖库、Mono 和 Gecko 来自 Gcenx 构建：先确保它装好了（已装好时这一步只是核对）。
    let deps = match pin.deps_from {
        None => None,
        Some(dep_id) => {
            let dep = pins::find(dep_id).with_context(|| fill(&w.dep_unpinned, &[pin.id, dep_id]))?;
            let dir = match install_impl(home, dep, quiet, false, w)? {
                Outcome::AlreadyInstalled(d) | Outcome::Installed(d) => d,
            };
            let m = RuntimeManifest::load_with(&dir, &w.manifest_read, &w.manifest_format)?;
            Some((lib_dir(&dir, &m.entry), share_dir(&dir, &m.entry)))
        }
    };

    let archive = fetch(home, pin, quiet, w)?;

    let staging = home.runtimes().join(format!(".{}.staging", pin.id));
    keainie_core::paths::check_managed_path(home.root(), &staging)?;
    let _cleanup = Staging::create(&staging, w)?;
    let status = Command::new("/usr/bin/tar")
        .arg("-xJf")
        .arg(&archive)
        .arg("-C")
        .arg(&staging)
        .status()
        .with_context(|| fill(&w.run_failed, &["tar"]))?;
    if !status.success() {
        bail!(fill(&w.untar_failed, &[&archive.display().to_string(), &code(&status)]));
    }

    let (kind, entry) = match find_base_entry(&staging) {
        Some(entry) => (RuntimeKind::Base, entry),
        None => {
            let entry = find_wine_entry(&staging);
            let entry = entry.with_context(|| fill(&w.no_entry, &[&staging.display().to_string()]))?;
            (RuntimeKind::Wine, unbundle(&staging, &entry, w)?)
        }
    };
    if let Some((from_lib, from_share)) = &deps {
        let n = copy_dylibs(from_lib, &lib_dir(&staging, &entry), w)?;
        if n == 0 {
            bail!(fill(&w.no_libs, &[&from_lib.display().to_string()]));
        }
        // 版本对不上时 Wine 不会用它们，Keainie 也会照旧禁用（见 features::probe），所以照搬不会出问题。
        copy_addons(from_share, &share_dir(&staging, &entry), w)?;
    }
    let manifest = RuntimeManifest {
        id: pin.id.to_string(),
        kind,
        version: pin.version.to_string(),
        source: pin.url.to_string(),
        sha256: pin.sha256.to_string(),
        entry,
    };
    let mut text = serde_json::to_string_pretty(&manifest)?;
    text.push('\n');
    std::fs::write(staging.join(MANIFEST_FILE), text)?;
    std::fs::rename(&staging, &dest)
        .with_context(|| fill(&w.rename_failed, &[&staging.display().to_string(), &dest.display().to_string()]))?;
    // 装好以后不再需要下载包（依赖库也是从装好的目录复制，不读包），删掉省空间；要重装时再下载。
    let _ = std::fs::remove_file(&archive);
    Ok(Outcome::Installed(dest))
}

/// 官方的 macOS 构建解出来是一个 Mac 应用包（`Wine Stable.app`）。留着 `.app` 后缀，系统会把它登记成 exe 的
/// 打开程序：双击 exe 就用它和 `~/.wine` 运行，绕过 Keainie（ADR 0052）。所以把入口路径上的 `X.app` 改名成 `X`，
/// 变成普通目录；Wine 按自己所在的位置找库，改名不影响运行。返回改名后的入口路径（入口不在应用包里时原样返回）。
fn unbundle(root: &Path, entry: &Path, w: &Words) -> Result<PathBuf> {
    let mut prefix = PathBuf::new();
    for c in entry.components() {
        let name = c.as_os_str().to_string_lossy();
        if let Some(stem) = name.strip_suffix(".app").filter(|s| !s.is_empty()) {
            let (from, renamed) = (root.join(&prefix).join(c), prefix.join(stem));
            let to = root.join(&renamed);
            let (from_text, to_text) = (from.display().to_string(), to.display().to_string());
            if to.symlink_metadata().is_ok() {
                bail!(fill(&w.rename_taken, &[&from_text, &to_text]));
            }
            std::fs::rename(&from, &to).with_context(|| fill(&w.rename_failed, &[&from_text, &to_text]))?;
            let rest = entry.strip_prefix(prefix.join(c)).unwrap_or(entry);
            return Ok(renamed.join(rest));
        }
        prefix.push(c);
    }
    Ok(entry.to_path_buf())
}

/// 入口路径上有没有 `.app` 应用包（以前的版本装的运行时）。
pub fn is_bundled(entry: &Path) -> bool {
    entry.components().any(|c| c.as_os_str().to_string_lossy().ends_with(".app"))
}

const LSREGISTER: &str =
    "/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister";

/// 已经装好的运行时还是应用包的话：先在系统里取消它的登记，再改名，最后改 manifest 里的入口。
fn unbundle_installed(dir: &Path, m: RuntimeManifest, w: &Words) -> Result<()> {
    unbundle_if_idle(
        dir,
        m,
        w,
        |dir| !crate::procs::running_from(dir).is_empty(),
        |app| {
            let _ = Command::new(LSREGISTER).arg("-u").arg(app).stdout(Stdio::null()).stderr(Stdio::null()).status();
        },
    )
}

fn unbundle_if_idle(
    dir: &Path,
    mut m: RuntimeManifest,
    w: &Words,
    busy: impl FnOnce(&Path) -> bool,
    unregister: impl FnOnce(&Path),
) -> Result<()> {
    if !is_bundled(&m.entry) {
        return Ok(());
    }
    if busy(dir) {
        bail!(fill(&w.runtime_busy, &[&m.id]));
    }
    let bundle = m.entry.components().position(|c| c.as_os_str().to_string_lossy().ends_with(".app"));
    if let Some(n) = bundle {
        let app: PathBuf = m.entry.components().take(n + 1).collect();
        // 取消登记失败（比如系统里本来就没登记）不影响后面
        unregister(&dir.join(app));
    }
    m.entry = unbundle(dir, &m.entry, w)?;
    let mut text = serde_json::to_string_pretty(&m)?;
    text.push('\n');
    std::fs::write(dir.join(MANIFEST_FILE), text)
        .with_context(|| fill(&w.manifest_rewrite_failed, &[&dir.display().to_string()]))
}

pub(crate) fn is_staging(path: &Path) -> bool {
    path.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with('.') && n.ends_with(".staging"))
}

/// 还是应用包的已装运行时（id），给 doctor 用。
pub fn bundled_runtimes(home: &Home) -> Vec<String> {
    let Ok(rd) = std::fs::read_dir(home.runtimes()) else { return Vec::new() };
    let mut ids: Vec<String> = rd
        .flatten()
        .filter(|e| !is_staging(&e.path()))
        .filter_map(|e| RuntimeManifest::load(&e.path()).ok())
        .filter(|m| is_bundled(&m.entry))
        .map(|m| m.id)
        .collect();
    ids.sort();
    ids
}

/// 清掉下载缓存（`~/.keainie/cache` 里的下载包和没下完的 `.part`）。都能重新下载，所以直接删。
/// 返回删掉的文件名和总字节数；缓存目录不存在也算成功。
pub fn clean_cache(home: &Home) -> Result<(Vec<String>, u64)> {
    clean_cache_with(home, &Words::default())
}

/// 同 [`clean_cache`]，出错的话照 `w` 说
pub fn clean_cache_with(home: &Home, w: &Words) -> Result<(Vec<String>, u64)> {
    let dir = home.cache();
    keainie_core::paths::check_managed_path(home.root(), &dir)?;
    if !dir.try_exists()? {
        return Ok((Vec::new(), 0));
    }
    let _lock = install_lock(home, w)?;
    let mut removed = Vec::new();
    let mut freed = 0;
    let entries = match std::fs::read_dir(&dir) {
        Ok(e) => e,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok((removed, 0)),
        Err(e) => return Err(e).with_context(|| fill(&w.read_failed, &[&dir.display().to_string()])),
    };
    for entry in entries {
        let entry = entry?;
        let meta = entry.metadata()?;
        // 只删文件，不进子目录，也不跟着符号链接走。
        if !meta.is_file() {
            continue;
        }
        std::fs::remove_file(entry.path())
            .with_context(|| fill(&w.delete_failed, &[&entry.path().display().to_string()]))?;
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
pub(crate) fn share_dir(root: &Path, entry: &Path) -> PathBuf {
    lib_dir(root, entry).with_file_name("share").join("wine")
}

/// 把 `from` 下的 `mono/`、`gecko/` 整个复制到 `to`（APFS 上 `std::fs::copy` 是克隆，不多占空间）。
/// 目标已经有的子目录不动。返回复制了几个子目录。
fn copy_addons(from: &Path, to: &Path, w: &Words) -> Result<usize> {
    let wanted: Vec<_> =
        ["mono", "gecko"].iter().filter(|s| from.join(s).is_dir() && to.join(s).symlink_metadata().is_err()).collect();
    if wanted.is_empty() {
        return Ok(0);
    }
    // 锁过的 share/wine（ADR 0075 补充）先解锁，写完锁回去
    let locked = to.is_dir() && !crate::data_writable(to);
    if locked {
        crate::unlock_data(to)?;
    }
    let copied = wanted.iter().try_for_each(|sub| {
        let (src, dst) = (from.join(sub), to.join(sub));
        copy_tree(&src, &dst).with_context(|| fill(&w.copy_failed, &[&src.display().to_string()]))
    });
    if locked {
        crate::lock_data(to)?;
    }
    copied.map(|()| wanted.len())
}

/// 删掉一个装好的运行时（`keainie runtime remove`）：还有环境在用就不删；先把锁过的 share/wine 解锁，
/// 不然清倒废纸篓、`rm -rf` 时会报没权限（顾问审查 938a38e）；再移到废纸篓（和 `env delete` 一样，能放回原处）。
/// 默认运行时（新环境都用它）要加 `force` 才删。测试里直接删，不碰真的废纸篓。返回删掉的目录。
pub fn remove(home: &Home, id: &str, force: bool) -> Result<PathBuf> {
    remove_with(home, id, force, &Words::default())
}

/// 同 [`remove`]，出错的话照 `w` 说
pub fn remove_with(home: &Home, id: &str, force: bool, w: &Words) -> Result<PathBuf> {
    // 自定义运行时的名字可以包含空格；只接受单个普通文件名。
    if Path::new(id).file_name() != Some(std::ffi::OsStr::new(id)) {
        bail!(fill(&w.bad_runtime_name, &[]));
    }
    let _lock = install_lock(home, w)?;
    let dir = home.runtimes().join(id);
    let manifest = dir.join(MANIFEST_FILE);
    keainie_core::paths::check_managed_path(home.root(), &manifest)?;
    if !manifest.is_file() {
        bail!(fill(&w.runtime_not_installed, &[id]));
    }
    let (envs, problems) = keainie_core::env::list(home);
    // 读不了的环境配置不知道用的哪个运行时，当成可能在用（顾问审查 52941c8）
    if !problems.is_empty() && !force {
        bail!(fill(&w.envs_unreadable, &[id, &problems.join(&w.install_separator)]));
    }
    if id == crate::pins::DEFAULT && !force {
        bail!(fill(&w.default_runtime, &[id]));
    }
    let users: Vec<String> = envs.into_iter().filter(|e| e.runtime == id).map(|e| e.name).collect();
    if !users.is_empty() {
        bail!(fill(&w.runtime_in_use, &[&users.join(&w.install_list_separator), id]));
    }
    crate::unlock_data(&dir)?;
    if cfg!(test) {
        std::fs::remove_dir_all(&dir)?;
    } else {
        let status = Command::new("/usr/bin/trash")
            .arg(&dir)
            .stdin(std::process::Stdio::null())
            .status()
            .with_context(|| fill(&w.run_failed, &["/usr/bin/trash"]))?;
        if !status.success() || dir.exists() {
            bail!(fill(&w.trash_failed, &[&dir.display().to_string(), &code(&status)]));
        }
    }
    Ok(dir)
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
fn copy_dylibs(from: &Path, to: &Path, w: &Words) -> Result<usize> {
    std::fs::create_dir_all(to)?;
    let mut n = 0;
    let rd = std::fs::read_dir(from).with_context(|| fill(&w.read_failed, &[&from.display().to_string()]))?;
    for e in rd.flatten() {
        let name = e.file_name();
        if !name.to_string_lossy().ends_with(".dylib") {
            continue;
        }
        let src = e.path();
        let dst = to.join(&name);
        if dst.symlink_metadata().is_ok() {
            std::fs::remove_file(&dst).with_context(|| fill(&w.delete_failed, &[&dst.display().to_string()]))?;
        }
        let meta = src.symlink_metadata()?;
        if meta.file_type().is_symlink() {
            std::os::unix::fs::symlink(std::fs::read_link(&src)?, &dst)
        } else {
            std::fs::copy(&src, &dst).map(|_| ())
        }
        .with_context(|| fill(&w.copy_failed, &[&src.display().to_string()]))?;
        n += 1;
    }
    Ok(n)
}

/// 下载到 `cache/`，核对大小和 sha256。已有且校验通过的文件直接复用。
pub(crate) fn fetch(home: &Home, pin: &Pin, quiet: bool, w: &Words) -> Result<PathBuf> {
    fetch_with(home, pin, w, |part| download(part, pin, quiet, w))
}

/// 停住一分钟的（每秒不到 1 KB）当断了：对面不再送、连接也不断的，curl 自己会一直等下去，等着它的都卡住。再短不行：有的
/// 代理先收完、查过毒才放行，半分钟才给头一个字节
fn download(part: &Path, pin: &Pin, quiet: bool, w: &Words) -> Result<()> {
    let status = go_on(part, std::thread::sleep, || {
        let mut curl = Command::new("/usr/bin/curl");
        curl.args(["--fail", "--location", "--proto", "=https", "--tlsv1.2", "--connect-timeout", "20"])
            .args(["--speed-limit", "1000", "--speed-time", "60", "--continue-at", "-", "--output"])
            .arg(part)
            .arg(pin.url);
        curl.arg(if quiet { "--silent" } else { "--progress-bar" });
        if quiet {
            curl.stderr(Stdio::null());
        }
        let began = Instant::now();
        let status = curl.status().with_context(|| fill(&w.run_failed, &["curl"]))?;
        Ok((status, began.elapsed()))
    })?;
    if !status.success() {
        bail!(fill(&w.download_failed, &[pin.url, &code(&status)]));
    }
    Ok(())
}

/// 断了、对面忙，隔 1、2、4… 秒再试，下过的从断的地方接着下。多久没往前走算下不来：下到过东西的一分钟，网断半分钟又回来
/// 的接得上；一点也没下到的 8 秒，忙几秒就好的（503、429）等得到；连对面都找不着的（没网）2 秒，几秒就说。
/// `get` 答退出码和这一回用了多久
fn go_on(
    part: &Path,
    sleep: impl Fn(Duration),
    mut get: impl FnMut() -> Result<(ExitStatus, Duration)>,
) -> Result<ExitStatus> {
    /// 一回多下来这么多才算往前走了：一点点挤出来的不能没完没了
    const ENOUGH: u64 = 1 << 18;
    /// curl 的退出码：找不到代理、找不到对面、连不上
    const NOBODY: std::ops::RangeInclusive<i32> = 5..=7;
    /// 对面不会从半截接着给
    const NO_RANGE: i32 = 33;
    const FIRST: Duration = Duration::from_secs(1);
    const LONGEST: Duration = Duration::from_secs(16);
    let (mut most, mut still, mut pause) = (0, Duration::ZERO, FIRST);
    loop {
        let (status, took) = get()?;
        let now = part.metadata().map_or(0, |m| m.len());
        if now >= most + ENOUGH {
            (still, pause) = (Duration::ZERO, FIRST);
        } else {
            still += took;
        }
        most = most.max(now);
        let patience = match status.code() {
            _ if most > 0 => 60,
            Some(code) if NOBODY.contains(&code) => 2,
            _ => 8,
        };
        if status.success() || still + pause > Duration::from_secs(patience) {
            return Ok(status);
        }
        if status.code() == Some(NO_RANGE) {
            let _ = std::fs::remove_file(part);
        }
        sleep(pause);
        still += pause;
        pause = (pause * 2).min(LONGEST);
    }
}

pub(crate) fn cache_path(home: &Home, pin: &Pin, w: &Words) -> Result<PathBuf> {
    let file_name = pin.url.rsplit('/').next().filter(|s| !s.is_empty()).with_context(|| fill(&w.no_file_name, &[]))?;
    let path = home.cache().join(file_name);
    keainie_core::paths::check_managed_path(home.root(), &path)?;
    Ok(path)
}

/// 校验成功以前，下载结果只存在于 .part。失败后保留已有缓存，下次仍须重新校验。
fn fetch_with(home: &Home, pin: &Pin, w: &Words, download: impl FnOnce(&Path) -> Result<()>) -> Result<PathBuf> {
    let archive = cache_path(home, pin, w)?;
    if archive.exists() && verify(&archive, pin, w).is_ok() {
        return Ok(archive);
    }
    let part = archive.with_added_extension("part");
    keainie_core::paths::check_managed_path(home.root(), &part)?;
    match std::fs::remove_file(&part) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e).with_context(|| fill(&w.cleanup_failed, &[&part.display().to_string()])),
    }
    let result = download(&part)
        .and_then(|()| verify(&part, pin, w).with_context(|| fill(&w.verify_failed, &[])))
        .and_then(|()| std::fs::rename(&part, &archive).with_context(|| fill(&w.publish_failed, &[])));
    if result.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    result.map(|()| archive)
}

fn verify(file: &Path, pin: &Pin, w: &Words) -> Result<()> {
    let size = std::fs::metadata(file)?.len();
    if size != pin.size_bytes {
        bail!(fill(&w.size_wrong, &[&pin.size_bytes.to_string(), &size.to_string()]));
    }
    let got = sha256_file_with(file, w)?;
    if got != pin.sha256 {
        bail!(fill(&w.sha_wrong, &[pin.sha256, &got]));
    }
    Ok(())
}

pub fn sha256_file(file: &Path) -> Result<String> {
    sha256_file_with(file, &Words::default())
}

fn sha256_file_with(file: &Path, w: &Words) -> Result<String> {
    let out = Command::new("/usr/bin/shasum")
        .args(["-a", "256"])
        .arg(file)
        .output()
        .with_context(|| fill(&w.run_failed, &["shasum"]))?;
    if !out.status.success() {
        bail!(fill(&w.shasum_failed, &[&file.display().to_string()]));
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let hash = text.split_whitespace().next().unwrap_or_default().to_ascii_lowercase();
    if hash.len() != 64 {
        bail!(fill(&w.shasum_unreadable, &[text.trim_end()]));
    }
    Ok(hash)
}

/// 找 Wine 的入口程序，返回相对于 `root` 的路径。认两种结构：官方 macOS 构建的应用包
/// `…/Contents/Resources/wine/bin/wine`，以及 Keainie 自建运行时的 `…/bin/wine`（旁边要有 `lib/wine`）。
pub fn find_wine_entry(root: &Path) -> Option<PathBuf> {
    find_entry(root, |dir| {
        let bundle = dir.join("Contents/Resources/wine/bin/wine");
        let plain = dir.join("bin/wine");
        if bundle.is_file() {
            Some(bundle)
        } else {
            (plain.is_file() && dir.join("lib/wine").is_dir()).then_some(plain)
        }
    })
}

/// 找底座的入口程序（`base/pack.sh` 拼的包，ADR 0320）：`…/bin/keainie-base`，从它找得到借来的 ntdll.dll 才算
fn find_base_entry(root: &Path) -> Option<PathBuf> {
    find_entry(root, |dir| {
        let entry = dir.join("bin/keainie-base");
        (entry.is_file() && crate::base::ntdll(&entry)?.is_file()).then_some(entry)
    })
}

/// 一层层往下，头一个 `here` 认得的文件夹里的入口，返回相对于 `root` 的路径。只往下找 6 层，避免在大目录里乱逛。
fn find_entry(root: &Path, here: impl Fn(&Path) -> Option<PathBuf>) -> Option<PathBuf> {
    let mut frontier = vec![root.to_path_buf()];
    for _ in 0..6 {
        let mut next = Vec::new();
        for dir in frontier {
            if let Some(entry) = here(&dir) {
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

    const TEST_PIN: Pin = Pin {
        id: "test-runtime",
        version: "1",
        url: "https://example.invalid/fixture.tar.xz",
        sha256: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
        size_bytes: 3,
        deps_from: None,
        note: "",
    };

    /// 假的 curl：每一回往后接这么多字节，照给的退出码退，说用了这么多秒。答最后的退出码、问了几回、下了多少、中间歇了几秒
    fn downloading(name: &str, turns: &[(usize, i32, u64)]) -> (Option<i32>, usize, u64, u64) {
        use std::io::Write as _;
        use std::os::unix::process::ExitStatusExt as _;
        let part = std::env::temp_dir().join(format!("keainie-go-on-{name}-{}", std::process::id()));
        let _ = std::fs::remove_file(&part);
        let (mut asked, rested) = (0, std::cell::Cell::new(Duration::ZERO));
        let rest = |pause| rested.set(rested.get() + pause);
        let status = go_on(&part, rest, || {
            let (more, code, took) = turns[asked];
            asked += 1;
            std::fs::File::options().append(true).create(true).open(&part)?.write_all(&vec![0; more])?;
            Ok((ExitStatus::from_raw(code << 8), Duration::from_secs(took)))
        });
        let size = part.metadata().map_or(0, |m| m.len());
        let _ = std::fs::remove_file(&part);
        (status.unwrap().code(), asked, size, rested.get().as_secs())
    }

    /// 停住了、断了的从断的地方接着下；再也不往前走的不许一直等：等着它的程序都开不了
    #[test]
    fn a_download_goes_on_while_it_moves_and_gives_up_when_it_does_not() {
        const MB: usize = 1 << 20;
        const M: u64 = MB as u64;
        assert_eq!(downloading("once", &[(10, 0, 1)]), (Some(0), 1, 10, 0));
        let on = downloading("on", &[(2 * MB, 28, 90), (0, 28, 30), (3 * MB, 56, 9), (0, 6, 0), (5, 0, 1)]);
        assert_eq!(on, (Some(0), 5, 5 * M + 5, 1 + 2 + 1 + 2));
        // 没网：几秒就说。对面忙几秒就好的等得到，一直忙的也不久等
        assert_eq!(downloading("off", &[(0, 6, 0); 9]), (Some(6), 2, 0, 1));
        assert_eq!(downloading("busy", &[(0, 22, 0), (0, 22, 0), (0, 22, 0), (7, 0, 1)]), (Some(0), 4, 7, 7));
        assert_eq!(downloading("full", &[(0, 22, 0); 9]), (Some(22), 4, 0, 7));
        // 下到一半网断了半分钟又回来
        let back = [(2 * MB, 56, 9), (0, 7, 0), (0, 7, 0), (0, 7, 0), (0, 7, 0), (0, 7, 0), (MB, 0, 5)];
        assert_eq!(downloading("back", &back), (Some(0), 7, 3 * M, 1 + 2 + 4 + 8 + 16 + 16));
        // 停住不回来的、一点点挤出来的，不许没完没了
        assert_eq!(downloading("silent", &[(0, 28, 60); 9]), (Some(28), 1, 0, 0));
        assert_eq!(downloading("stalled", &[(2 * MB, 28, 90), (0, 28, 60), (0, 28, 60)]), (Some(28), 2, 2 * M, 1));
        assert_eq!(downloading("drip", &[(9, 28, 60); 9]), (Some(28), 1, 9, 0));
        // 不会从半截给的，从头再来
        let whole = [(2 * MB, 56, 9), (0, 33, 0), (2 * MB, 56, 40), (0, 33, 0), (2 * MB, 56, 40)];
        assert_eq!(downloading("whole", &whole), (Some(56), 5, 2 * M, 1 + 2 + 4 + 8));
        assert_eq!(downloading("again", &[(2 * MB, 56, 9), (0, 33, 0), (4 * MB, 0, 9)]), (Some(0), 3, 4 * M, 3));
    }

    #[test]
    fn interrupted_install_cleans_failed_unpack() {
        let root = tmp("incomplete-unpack");
        let home = Home::at(&root);
        home.ensure().unwrap();
        // 大小和校验都对，内容不是归档。会复用本地缓存，只验证解包失败的处理。
        std::fs::write(home.cache().join("fixture.tar.xz"), b"abc").unwrap();
        assert!(install(&home, &TEST_PIN, true).is_err());
        assert!(!home.runtimes().join(TEST_PIN.id).exists());
        assert!(!home.runtimes().join(".test-runtime.staging").exists());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn cleanup_refuses_redirected_directories() {
        let root = tmp("clean-boundary");
        let home = Home::at(&root);
        std::fs::create_dir_all(home.runtimes()).unwrap();
        // 两个链接都没有目标，整个测试没有可清理的缓存或运行时。
        std::os::unix::fs::symlink(root.join("missing"), home.cache()).unwrap();
        std::os::unix::fs::symlink(root.join("missing"), home.runtimes().join("rt")).unwrap();
        assert!(clean_cache(&home).is_err());
        assert!(remove(&home, "rt", true).unwrap_err().to_string().contains("符号链接"));
        for id in ["", ".", "..", "sub/rt", "/missing"] {
            assert!(remove(&home, id, true).unwrap_err().to_string().contains("单个文件名"));
        }
        assert!(remove(&home, "my runtime", false).unwrap_err().to_string().contains("没有装"));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn errors_follow_the_words() {
        // 装运行时、下载出错的话照交进来的字说（ADR 0213 第二十九轮）：命令行按用户的语言取好交进来，默认是中文原文
        let root = tmp("words");
        let home = Home::at(&root);
        home.ensure().unwrap();
        let w = crate::Words {
            bad_runtime_name: "bad name".into(),
            runtime_not_installed: "no runtime %@".into(),
            size_wrong: "size %1$@ / %2$@".into(),
            verify_failed: "not verified".into(),
            ..Default::default()
        };
        assert_eq!(remove_with(&home, "a/b", false, &w).unwrap_err().to_string(), "bad name");
        assert_eq!(remove_with(&home, "x", false, &w).unwrap_err().to_string(), "no runtime x");
        let f = root.join("f");
        std::fs::write(&f, b"abcd").unwrap();
        assert_eq!(verify(&f, &TEST_PIN, &w).unwrap_err().to_string(), "size 3 / 4");
        let err = fetch_with(&home, &TEST_PIN, &w, |path| Ok(std::fs::write(path, b"abcd")?)).unwrap_err();
        assert_eq!(format!("{err:#}"), "not verified: size 3 / 4");
        // 默认的中文和以前一字不差
        assert_eq!(
            remove(&home, "x", false).unwrap_err().to_string(),
            "没有装叫 x 的运行时（keainie runtime list 查看）"
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn interrupted_fetch_retries_only_with_verified_bytes() {
        let root = tmp("partial-fetch");
        let home = Home::at(&root);
        home.ensure().unwrap();
        let archive = cache_path(&home, &TEST_PIN, &crate::Words::default()).unwrap();
        let part = archive.with_added_extension("part");
        std::fs::write(&part, b"old partial").unwrap();
        let error = fetch_with(&home, &TEST_PIN, &crate::Words::default(), |path| {
            assert!(!path.exists());
            std::fs::write(path, b"a")?;
            Err(std::io::Error::from(std::io::ErrorKind::StorageFull).into())
        })
        .unwrap_err();
        assert!(error.downcast_ref::<std::io::Error>().is_some_and(|e| e.kind() == std::io::ErrorKind::StorageFull));
        assert!(!part.exists() && !archive.exists());
        for (data, expected) in [(b"ab".as_slice(), "大小"), (b"abd", "sha256")] {
            let result = fetch_with(&home, &TEST_PIN, &crate::Words::default(), |path| Ok(std::fs::write(path, data)?));
            assert!(format!("{:#}", result.unwrap_err()).contains(expected));
            assert!(!part.exists() && !archive.exists());
        }
        // 正式缓存也要验证。新文件写到一半时仍能读到旧内容，只有校验成功才改名。
        std::fs::write(&archive, b"bad").unwrap();
        let done = fetch_with(&home, &TEST_PIN, &crate::Words::default(), |path| {
            std::fs::write(path, b"abc")?;
            assert_eq!(std::fs::read(&archive)?, b"bad");
            Ok(())
        })
        .unwrap();
        assert_eq!(std::fs::read(done).unwrap(), b"abc");
        assert_eq!(
            fetch_with(&home, &TEST_PIN, &crate::Words::default(), |_| panic!("应当复用缓存")).unwrap(),
            archive
        );
        assert!(!part.exists());
        std::fs::remove_file(&archive).unwrap();
        std::fs::create_dir(&archive).unwrap();
        assert!(
            fetch_with(&home, &TEST_PIN, &crate::Words::default(), |path| Ok(std::fs::write(path, b"abc")?)).is_err()
        );
        assert!(!part.exists() && archive.is_dir());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn interrupted_install_resumes_staging_and_serializes_writers() {
        let root = tmp("stage-retry");
        let home = Home::at(&root);
        home.ensure().unwrap();
        let lock = install_lock(&home, &crate::Words::default()).unwrap();
        let other = std::fs::File::open(home.root()).unwrap();
        assert!(matches!(other.try_lock(), Err(std::fs::TryLockError::WouldBlock)));
        drop(lock);
        // 放开锁以后另一个描述符能不能拿到。同一进程里别的测试正在起子进程（tar、curl 这些）时，起的那一瞬间子进程
        // 也有这把锁的一份描述符，exec 时才关掉，锁要等它关了才真正放开（并发跑 40 次有 6 次失败，单线程 0 次）。
        // 所以给几秒：几秒内拿得到就是放开了，一直拿不到才算失败
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            match other.try_lock() {
                Ok(()) => break,
                Err(std::fs::TryLockError::WouldBlock) if std::time::Instant::now() < deadline => {
                    std::thread::sleep(std::time::Duration::from_millis(10))
                }
                Err(e) => panic!("放开锁以后拿不到：{e:?}"),
            }
        }
        drop(other);

        let staging = home.runtimes().join(".test-runtime.staging");
        std::fs::create_dir(&staging).unwrap();
        std::fs::write(staging.join(MANIFEST_FILE), b"half").unwrap();
        assert!(crate::load_installed(&staging, &crate::Words::default()).unwrap().is_none());
        let src = root.join("source");
        std::fs::create_dir_all(src.join("bin")).unwrap();
        std::fs::create_dir_all(src.join("lib/wine")).unwrap();
        std::fs::write(src.join("bin/wine"), b"fixture; never executed").unwrap();
        let archive = cache_path(&home, &TEST_PIN, &crate::Words::default()).unwrap();
        let status = Command::new("/usr/bin/tar")
            .arg("-cJf")
            .arg(&archive)
            .arg("-C")
            .arg(&src)
            .args(["bin", "lib"])
            .status()
            .unwrap();
        assert!(status.success());
        // Pin 保存静态字符串。这个样本是现场打包的，只在本次测试进程里留一份摘要。
        let pin = Pin {
            size_bytes: std::fs::metadata(&archive).unwrap().len(),
            sha256: Box::leak(sha256_file(&archive).unwrap().into_boxed_str()),
            ..TEST_PIN
        };
        let dest = home.runtimes().join(pin.id);
        assert!(matches!(install(&home, &pin, true).unwrap(), Outcome::Installed(ref d) if d == &dest));
        assert_eq!(RuntimeManifest::load(&dest).unwrap().entry, Path::new("bin/wine"));
        assert!(!staging.exists() && !archive.exists());
        assert!(matches!(install(&home, &pin, true).unwrap(), Outcome::AlreadyInstalled(_)));
        std::fs::remove_dir_all(root).unwrap();
    }

    /// 底座的包（`base/pack.sh` 拼的）：一层文件夹，里面 `bin/keainie-base` 和借来的 `lib/wine`，没有 wine 程序。
    /// 装下来要记成底座，入口指到它，开程序才会走底座那条路
    #[test]
    fn a_package_with_our_own_base_is_installed_as_one() {
        let root = tmp("base-package");
        let home = Home::at(&root);
        home.ensure().unwrap();
        let top = root.join("source/keainie-base-9.9.9");
        std::fs::create_dir_all(top.join("bin")).unwrap();
        std::fs::create_dir_all(top.join("lib/wine/x86_64-windows")).unwrap();
        std::fs::write(top.join("bin/keainie-base"), b"fixture; never executed").unwrap();
        std::fs::write(top.join("lib/wine/x86_64-windows/ntdll.dll"), b"fixture").unwrap();
        // 包里自己带的说明写着「本机拼的」，装下来要照钉住的那条写
        std::fs::write(
            top.join(MANIFEST_FILE),
            br#"{"id":"x","kind":"base","version":"0","source":"local","sha256":"0","entry":"bin/keainie-base"}"#,
        )
        .unwrap();
        let archive = cache_path(&home, &TEST_PIN, &crate::Words::default()).unwrap();
        let tar =
            Command::new("/usr/bin/tar").arg("-cJf").arg(&archive).arg("-C").arg(root.join("source")).arg(".").status();
        assert!(tar.unwrap().success());
        let pin = Pin {
            size_bytes: std::fs::metadata(&archive).unwrap().len(),
            sha256: Box::leak(sha256_file(&archive).unwrap().into_boxed_str()),
            ..TEST_PIN
        };
        let dest = home.runtimes().join(pin.id);
        assert!(matches!(install(&home, &pin, true).unwrap(), Outcome::Installed(ref d) if d == &dest));
        let m = RuntimeManifest::load(&dest).unwrap();
        assert_eq!((m.id.as_str(), m.kind, m.source.as_str()), (pin.id, RuntimeKind::Base, pin.url));
        assert!(crate::base::ntdll(&dest.join(&m.entry)).unwrap().is_file(), "从入口找得到借来的 ntdll.dll");
        let found = crate::load_installed(&dest, &crate::Words::default()).unwrap().unwrap();
        assert_eq!((found.kind, found.id.as_str()), (RuntimeKind::Base, pin.id));
        assert!(matches!(install(&home, &pin, true).unwrap(), Outcome::AlreadyInstalled(_)));
        std::fs::remove_dir_all(root).unwrap();
    }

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
    fn app_bundles_become_plain_folders() {
        let root = tmp("unbundle");
        let bin = root.join("Wine Stable.app/Contents/Resources/wine/bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(bin.join("wine"), b"x").unwrap();
        let entry = find_wine_entry(&root).unwrap();
        assert!(is_bundled(&entry));
        let new = unbundle(&root, &entry, &crate::Words::default()).unwrap();
        assert_eq!(new, PathBuf::from("Wine Stable/Contents/Resources/wine/bin/wine"));
        assert!(!is_bundled(&new));
        assert!(root.join(&new).is_file());
        assert!(!root.join("Wine Stable.app").exists());
        // 找入口的规则不变，改名后照样找得到；不在应用包里的入口原样返回
        assert_eq!(find_wine_entry(&root), Some(new.clone()));
        assert_eq!(unbundle(&root, &new, &crate::Words::default()).unwrap(), new);
        // 目标已经存在时不覆盖
        std::fs::create_dir_all(root.join("B.app/bin")).unwrap();
        std::fs::create_dir_all(root.join("B")).unwrap();
        assert!(unbundle(&root, Path::new("B.app/bin/wine"), &crate::Words::default()).is_err());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn addons_copy_into_and_from_locked_folders() {
        // 顾问审查 938a38e：share/wine 锁上以后，往里复制 Mono、Gecko 要先解锁、写完锁回去；从锁上的文件夹复制也要行
        let root = tmp("locked-addons");
        let (from, to) = (root.join("dep/share/wine"), root.join("rt/share/wine"));
        for sub in ["mono/wine-mono-1", "gecko/wine-gecko-1"] {
            std::fs::create_dir_all(from.join(sub)).unwrap();
            std::fs::write(from.join(sub).join("a.dll"), b"x").unwrap();
        }
        std::fs::create_dir_all(to.join("fonts")).unwrap();
        assert!(crate::lock_data(&from).unwrap());
        assert!(crate::lock_data(&to).unwrap());
        assert_eq!(copy_addons(&from, &to, &crate::Words::default()).unwrap(), 2);
        assert_eq!(std::fs::read(to.join("gecko/wine-gecko-1/a.dll")).unwrap(), b"x");
        assert!(!crate::data_writable(&to), "写完锁回去");
        // 再跑一次：已经有了就不复制
        assert_eq!(copy_addons(&from, &to, &crate::Words::default()).unwrap(), 0);
        crate::unlock_data(&root).unwrap();
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn removing_a_runtime_unlocks_it_first() {
        let root = tmp("remove");
        let home = Home::at(root.clone());
        let dir = home.runtimes().join("rt");
        std::fs::create_dir_all(dir.join("share/wine/gecko")).unwrap();
        std::fs::write(dir.join("share/wine/gecko/xul.dll"), b"x").unwrap();
        std::fs::write(dir.join(MANIFEST_FILE), b"{}").unwrap();
        assert!(crate::lock_data(&dir.join("share/wine")).unwrap());
        // 还有环境在用就不删
        let cfg = keainie_core::EnvConfig::new("game", "rt").unwrap();
        cfg.save(&home.env_dir("game").unwrap()).unwrap();
        let err = remove(&home, "rt", false).unwrap_err().to_string();
        assert!(err.contains("game"), "{err}");
        assert!(dir.join("share/wine/gecko/xul.dll").exists());
        std::fs::remove_dir_all(home.envs()).unwrap();
        // 没装的报错
        assert!(remove(&home, "nope", false).is_err());
        // 默认运行时不加 force 不删
        let default = home.runtimes().join(crate::pins::DEFAULT);
        std::fs::create_dir_all(&default).unwrap();
        std::fs::write(default.join(MANIFEST_FILE), b"{}").unwrap();
        let err = remove(&home, crate::pins::DEFAULT, false).unwrap_err().to_string();
        assert!(err.contains("--force") && default.exists(), "{err}");
        // 顾问审查 52941c8：环境配置里没写 runtime（读不出来）时不知道它用不用这个运行时，不加 force 不删，
        // 哪怕删的不是默认运行时
        std::fs::create_dir_all(dir.parent().unwrap().join("other")).unwrap();
        std::fs::write(home.runtimes().join("other").join(MANIFEST_FILE), b"{}").unwrap();
        let odd = home.env_dir("odd").unwrap();
        std::fs::create_dir_all(&odd).unwrap();
        std::fs::write(odd.join(keainie_core::env::CONFIG_FILE), b"{\"name\": \"odd\"}").unwrap();
        for id in [crate::pins::DEFAULT, "other"] {
            let err = remove(&home, id, false).unwrap_err().to_string();
            assert!(err.contains("读不了") && home.runtimes().join(id).exists(), "{err}");
        }
        remove(&home, crate::pins::DEFAULT, true).unwrap();
        assert!(!default.exists());
        std::fs::remove_dir_all(home.envs()).unwrap();
        // 删掉（测试里直接删，不碰真的废纸篓）：锁过的文件夹也删得干净
        remove(&home, "rt", false).unwrap();
        assert!(!dir.exists());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn only_idle_bundles_are_migrated_once() {
        let root = tmp("installed");
        let home = Home::at(root.clone());
        let dir = home.runtimes().join("rt");
        let bin = dir.join("W.app/Contents/Resources/wine/bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(bin.join("wine"), b"x").unwrap();
        let m = RuntimeManifest {
            id: "rt".into(),
            kind: RuntimeKind::Wine,
            version: "1".into(),
            source: "https://x".into(),
            sha256: "00".into(),
            entry: PathBuf::from("W.app/Contents/Resources/wine/bin/wine"),
        };
        std::fs::write(dir.join(MANIFEST_FILE), serde_json::to_string(&m).unwrap()).unwrap();
        assert_eq!(bundled_runtimes(&home), vec!["rt".to_string()]);
        assert!(unbundle_if_idle(
            &dir,
            m.clone(),
            &crate::Words::default(),
            |_| true,
            |_| panic!("运行时在用时不要取消登记")
        )
        .is_err());
        unbundle_if_idle(
            &dir,
            m,
            &crate::Words::default(),
            |path| {
                assert_eq!(path, dir);
                false
            },
            |app| {
                assert_eq!(app, dir.join("W.app"));
            },
        )
        .unwrap();
        let m = RuntimeManifest::load(&dir).unwrap();
        assert_eq!(m.entry, PathBuf::from("W/Contents/Resources/wine/bin/wine"));
        assert!(dir.join(&m.entry).is_file());
        assert!(bundled_runtimes(&home).is_empty());
        // 再来一次什么都不做
        unbundle_if_idle(&dir, m, &crate::Words::default(), |_| panic!("已经迁移过"), |_| panic!("不应重复取消登记"))
            .unwrap();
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
            assert_eq!(copy_dylibs(&from, &to, &crate::Words::default()).unwrap(), 2);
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

        assert_eq!(copy_addons(&from, &to, &crate::Words::default()).unwrap(), 2);
        let copied = to.join("mono/wine-mono-10.4.1/lib");
        assert_eq!(std::fs::read(copied.join("mscorlib.dll")).unwrap(), b"m");
        assert_eq!(std::fs::read_link(copied.join("link.dll")).unwrap(), PathBuf::from("mscorlib.dll"));
        assert!(to.join("gecko/wine-gecko-2.47.4-x86_64").is_dir());
        assert!(!to.join("fonts").exists());
        // 已经有了就不再复制，可以重复运行。
        assert_eq!(copy_addons(&from, &to, &crate::Words::default()).unwrap(), 0);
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
        assert!(verify(&f, &pin, &crate::Words::default()).unwrap_err().to_string().contains("sha256"));
        std::fs::remove_dir_all(&root).unwrap();
    }
}
