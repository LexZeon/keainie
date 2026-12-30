//! 下载：一份包在缓存里从头到尾——没下完的 `.part`、下好验过的整份、装完删掉。
//!
//! 谁拿着一份，锁就在那个文件自己身上：进程怎么没的，系统都会放开，盘上不另外留锁文件。两份不同的各下各的，互不相等；
//! 同一份只有一个在下，后来的等它（[`turn`]）。安装锁只在往运行时、组件里摆的那一小段拿。次序是先拿包、再拿安装锁，
//! 不许反过来：反过来两个进程会互相等死。
//!
//! 等锁一律隔一会儿试一回，不睡在锁上：睡在锁上的进程给 Ctrl-Z 停住，照样会拿到锁，别人就一直等它。

use std::fs::{File, TryLockError};
use std::io::{ErrorKind, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

use anyhow::{bail, Context, Result};
use keainie_core::runlog::fill;
use keainie_core::Home;

use crate::install::code;
use crate::pins::Pin;
use crate::Words;

/// 隔多久再试一回锁
const AGAIN: Duration = Duration::from_millis(100);

/// 等到拿着 `file` 的锁为止。别人正拿着的，先叫一声 `waits`
pub(crate) fn wait_for(file: &File, waits: &dyn Fn(), w: &Words) -> Result<()> {
    let mut said = false;
    while !free(file, w)? {
        if !std::mem::replace(&mut said, true) {
            waits();
        }
        std::thread::sleep(AGAIN);
    }
    Ok(())
}

/// 没人拿着就拿过来，有人拿着答 false
fn free(file: &File, w: &Words) -> Result<bool> {
    match file.try_lock() {
        Ok(()) => Ok(true),
        Err(TryLockError::WouldBlock) => Ok(false),
        Err(TryLockError::Error(e)) => Err(e).with_context(|| fill(&w.lock_failed, &[])),
    }
}

/// 一次安装只提醒一次。--json 不输出进度，--events 可以收逐行的提示（ADR 0079）。
pub(crate) struct Wait<'a> {
    notice: &'a dyn Fn(),
    said: std::cell::Cell<bool>,
    quiet: bool,
}

impl<'a> Wait<'a> {
    pub(crate) fn new(quiet: bool, notice: &'a dyn Fn()) -> Self {
        Self { notice, said: std::cell::Cell::new(false), quiet }
    }

    pub(crate) fn say(&self) {
        if !self.said.replace(true) {
            (self.notice)();
        }
    }
}

/// B142⑳。按 Rust 标准库 File::metadata、Metadata::len 取刚试锁的那一份的字节数，
/// 不按名字另开（.part 可能已改名）。只说下载量，验包和安装仍由原来的步骤判定。
#[derive(Default)]
struct Progress {
    last: Option<(Instant, u8)>,
}

impl Progress {
    fn update(&mut self, now: Instant, bytes: u64, total: u64) -> Option<u8> {
        if total == 0 || bytes > total {
            return None;
        }
        let percent = (u128::from(bytes) * 100 / u128::from(total)) as u8;
        // 弃掉坏的半截会退回零。只要和上一条不同就可以说，最多每秒一条。
        if self.last.is_some_and(|(at, old)| old == percent || now.duration_since(at) < Duration::from_secs(1)) {
            return None;
        }
        self.last = Some((now, percent));
        Some(percent)
    }

    fn report(&mut self, file: &File, pin: &Pin, w: &Words) {
        let Ok(info) = file.metadata() else { return };
        if !info.is_file() {
            return;
        }
        if let Some(percent) = self.update(Instant::now(), info.len(), pin.size_bytes) {
            // 和 curl 的进度一样走标准错误。读不到长度或进度窗口已关，都不影响等包。
            let _ = writeln!(std::io::stderr(), "{}", fill(&w.download_progress, &[pin.id, &percent.to_string()]));
        }
    }
}

enum Claim {
    Busy(File),
    Held(Package),
}

/// 缓存里的一份包。拿着它的时候，别的进程不接着下、不拿去装，也不清它
pub(crate) struct Package {
    file: File,
    /// 现在叫什么：没下完的是 `.part`，下好、验过的和 `archive` 一样
    path: PathBuf,
    archive: PathBuf,
}

/// 轮到了没有
pub(crate) enum Turn<T> {
    /// 不用下：要的东西别人已经装好了
    There(T),
    Ours(Package),
}

/// 等到自己拿着这一份包。`there` 看要的东西是不是已经在了：别人正下着的，等它下完、装好就用它的。先来的半路没了，
/// 锁跟着放开，后来的接着它的半截下
pub(crate) fn turn<T>(
    home: &Home,
    pin: &Pin,
    there: impl Fn() -> Result<Option<T>>,
    wait: &Wait<'_>,
    w: &Words,
) -> Result<Turn<T>> {
    let archive = cache_path(home, pin, w)?;
    let mut progress = Progress::default();
    loop {
        std::fs::create_dir_all(home.cache())?;
        let held = Package::take(&archive, w)?;
        // 拿到以后再看：前头那个可能刚装完、删了包放的手
        if let Some(there) = there()? {
            return Ok(Turn::There(there));
        }
        match held {
            Claim::Held(p) if !p.is_whole() || verify(&p.path, pin, w).is_ok() => return Ok(Turn::Ours(p)),
            // 坏的整份不留，从头下
            Claim::Held(p) => p.remove().with_context(|| fill(&w.cleanup_failed, &[&p.path.display().to_string()]))?,
            Claim::Busy(file) => {
                wait.say();
                if !wait.quiet {
                    progress.report(&file, pin, w);
                }
                drop(file);
                std::thread::sleep(AGAIN);
            }
        }
    }
}

pub(crate) fn cache_path(home: &Home, pin: &Pin, w: &Words) -> Result<PathBuf> {
    let file_name = pin.url.rsplit('/').next().filter(|s| !s.is_empty()).with_context(|| fill(&w.no_file_name, &[]))?;
    let path = home.cache().join(file_name);
    for path in [&path, &part_of(&path)] {
        keainie_core::paths::check_managed_path(home.root(), path)?;
    }
    Ok(path)
}

fn part_of(archive: &Path) -> PathBuf {
    archive.with_added_extension("part")
}

/// `path` 现在指的还是不是开着的这个文件
fn is_at(file: &File, path: &Path) -> bool {
    use std::os::unix::fs::MetadataExt as _;
    let same = |a: &std::fs::Metadata, b: &std::fs::Metadata| (a.dev(), a.ino()) == (b.dev(), b.ino());
    matches!((file.metadata(), path.symlink_metadata()), (Ok(a), Ok(b)) if same(&a, &b) && b.is_file() && b.nlink() == 1)
}

// Apple lstat(2)、open(2)、ftruncate(2)。缓存包只有一个名字，不能向链接的另一头续写。
// 先排除管道和链接，打开后还要核对，改名换过的不能拿来接着下。
fn open_cache(path: &Path, append: bool) -> std::io::Result<File> {
    use std::os::unix::fs::MetadataExt;
    let info = path.symlink_metadata()?;
    if info.nlink() == 0 {
        return Err(ErrorKind::NotFound.into());
    }
    if !info.is_file() || info.nlink() != 1 {
        return Err(ErrorKind::InvalidData.into());
    }
    let file = File::options().read(true).append(append).open(path)?;
    if !is_at(&file, path) {
        return Err(ErrorKind::NotFound.into());
    }
    Ok(file)
}

// Apple renamex_np(2)、<stdio.h> 的 RENAME_EXCL。半包锁挡不住别人另建同名整包。
// 目标已在或文件系统不支持独占换名时保留半包，下次还能接着验。
fn publish(part: &Path, archive: &Path) -> std::io::Result<()> {
    use std::ffi::{c_char, c_int, c_uint, CString};
    use std::os::unix::ffi::OsStrExt;
    extern "C" {
        fn renamex_np(from: *const c_char, to: *const c_char, flags: c_uint) -> c_int;
    }
    const RENAME_EXCL: c_uint = 4;
    let from = CString::new(part.as_os_str().as_bytes())?;
    let to = CString::new(archive.as_os_str().as_bytes())?;
    // 安全：两个路径都是以零结尾的字节串，调用期间都在。
    if unsafe { renamex_np(from.as_ptr(), to.as_ptr(), RENAME_EXCL) } == 0 {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error())
    }
}

fn size_of(path: &Path) -> u64 {
    path.metadata().map_or(0, |m| m.len())
}

impl Package {
    /// 没人拿着就拿过来：先找整份的，再找半截，都没有就新开一个空的。有人拿着就留给进度显示用
    fn take(archive: &Path, w: &Words) -> Result<Claim> {
        let part = part_of(archive);
        loop {
            let (file, path) = match open_cache(archive, false) {
                Ok(file) => (file, archive),
                Err(e) if e.kind() == ErrorKind::NotFound => {
                    let file = match open_cache(&part, true) {
                        Err(e) if e.kind() == ErrorKind::NotFound => {
                            match File::options().read(true).append(true).create_new(true).open(&part) {
                                Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
                                other => other,
                            }
                        }
                        other => other,
                    };
                    (file.with_context(|| fill(&w.write_failed, &[&part.display().to_string()]))?, &*part)
                }
                Err(e) => return Err(e).with_context(|| fill(&w.read_failed, &[&archive.display().to_string()])),
            };
            if !free(&file, w)? {
                return Ok(Claim::Busy(file));
            }
            let held = Self { file, path: path.into(), archive: archive.into() };
            // 打开和拿到锁之间，名字可能换了主：别人下好改了名、装完删了、清掉了。先看整份的在不在，再看这个名字还是不是这个文件：
            // 半截只有拿着它的人才改得成整份，两样都对，往后就没人动得了
            if (held.is_whole() || !archive.exists()) && is_at(&held.file, &held.path) {
                return Ok(Claim::Held(held));
            }
        }
    }

    fn is_whole(&self) -> bool {
        self.path == self.archive
    }

    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    /// 给解包的程序当标准输入：它也就拿着同一把锁。我们给强行结束了、它还在往预备文件夹里解的，后来的等它完
    pub(crate) fn hold(&self) -> Result<Stdio> {
        Ok(self.file.try_clone()?.into())
    }

    /// 解到 `to`
    pub(crate) fn untar(&self, to: &Path, w: &Words) -> Result<()> {
        let mut tar = Command::new("/usr/bin/tar");
        tar.arg("-xf").arg(&self.path).arg("-C").arg(to).stdin(self.hold()?);
        let status = tar.status().with_context(|| fill(&w.run_failed, &["tar"]))?;
        if !status.success() {
            bail!(fill(&w.untar_failed, &[&self.path.display().to_string(), &code(&status)]));
        }
        Ok(())
    }

    // Apple stat(2)、unlink(2)。包锁跟着文件走，清空、改名、收尾前重新核对名字。
    fn check(&self) -> std::io::Result<()> {
        if !is_at(&self.file, &self.path) {
            return Err(ErrorKind::InvalidData.into());
        }
        Ok(())
    }

    fn remove(&self) -> std::io::Result<()> {
        self.check()?;
        std::fs::remove_file(&self.path)
    }

    /// 用完了，删掉省地方
    pub(crate) fn done(self) {
        let _ = self.remove();
    }

    /// 下完、验过、换成正式的名字。没下成的半截留着，下回接着下；`get` 从半截的末尾往后接。
    /// 摘要不对的整份丢掉，不留给下回；里头有上回的半截，就从头再来一遍：坏的多半是它
    pub(crate) fn fetch(&mut self, pin: &Pin, get: &dyn Fn(&Path, &Pin) -> Result<()>, w: &Words) -> Result<()> {
        if self.is_whole() {
            return Ok(());
        }
        self.check()?;
        sweep(&self.path);
        if size_of(&self.path) > pin.size_bytes {
            self.empty()?;
        }
        let mut old = size_of(&self.path) > 0;
        loop {
            if size_of(&self.path) != pin.size_bytes {
                if let Err(e) = get(&self.path, pin) {
                    // 盘满了的不留：别的程序也等着地方用
                    if e.chain().filter_map(|e| e.downcast_ref::<std::io::Error>()).any(is_full) {
                        let _ = self.empty();
                    }
                    return Err(e);
                }
            }
            self.check()?;
            let Err(e) = verify(&self.path, pin, w) else { break };
            self.empty()?;
            if !std::mem::take(&mut old) {
                return Err(e.context(Failure::Verification(fill(&w.verify_failed, &[]))));
            }
        }
        self.check()?;
        publish(&self.path, &self.archive).with_context(|| fill(&w.publish_failed, &[]))?;
        self.path = self.archive.clone();
        Ok(())
    }

    /// 清空，不删：锁在这个文件身上，换一个文件别人就插得进来
    fn empty(&self) -> Result<()> {
        self.check()?;
        Ok(self.file.set_len(0)?)
    }
}

impl Drop for Package {
    /// 一点也没下到的，不留一个空文件
    fn drop(&mut self) {
        if self.file.metadata().is_ok_and(|m| m.is_file() && m.len() == 0) && is_at(&self.file, &self.path) {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

fn is_full(e: &std::io::Error) -> bool {
    matches!(e.kind(), ErrorKind::StorageFull | ErrorKind::QuotaExceeded)
}

/// ADR 0395：和写盘、验包失败分开，让上层给出重连提示。原来的下载地址和进度仍留在本机。
#[derive(Debug)]
pub enum Failure {
    Interrupted(String),
    Verification(String),
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Interrupted(s) | Self::Verification(s) => f.write_str(s),
        }
    }
}

/// 用 curl 接着 `part` 的末尾下。停住一分钟的（每秒不到 1 KB）当断了：对面不再送、连接也不断的，curl 自己会一直等下去，
/// 等着它的都卡住。再短不行：有的代理先收完、查过毒才放行，半分钟才给头一个字节。
///
/// curl 不自己写文件，由我们写：我们一没，它写不出去也就停了。让它自己写的话，它会在后头接着写，这时拿到锁的下一个也在写，
/// 两个人的字节混在一起
pub(crate) fn download(part: &Path, pin: &Pin, quiet: bool, w: &Words) -> Result<()> {
    // 单元测试的小服务器不带加密，歇的工夫也缩短
    let (proto, rest) = if cfg!(test) { ("=http", 20) } else { ("=https", 1) };
    let status = go_on(
        part,
        |pause| std::thread::sleep(pause / rest),
        || {
            let mut curl = Command::new("/usr/bin/curl");
            curl.args(["--fail", "--location", "--no-buffer", "--proto", proto, "--tlsv1.2"])
                .args(["--connect-timeout", "20", "--speed-limit", "1000", "--speed-time", "60"])
                .args(["--continue-at", &size_of(part).to_string()])
                // 用户自己的 .curlrc 照用（代理、证书写在里面），只是往标准输出写字、改写到哪的几样不能算数：包从那儿来
                .args(["--output", "-", "--write-out", "", "--dump-header", "/dev/null"])
                .arg(pin.url)
                .arg(if quiet { "--silent" } else { "--progress-bar" })
                .stdout(Stdio::piped());
            if quiet {
                curl.stderr(Stdio::null());
            }
            let began = Instant::now();
            let mut file = open_cache(part, true)?;
            let mut curl = curl.spawn().with_context(|| fill(&w.run_failed, &["curl"]))?;
            let copied = curl.stdout.take().map_or(Ok(0), |mut from| std::io::copy(&mut from, &mut file));
            if copied.is_err() {
                let _ = curl.kill();
            }
            let status = curl.wait()?;
            copied.with_context(|| fill(&w.write_failed, &[&part.display().to_string()]))?;
            Ok((status, began.elapsed()))
        },
    )?;
    if !status.success() {
        let (kept, code) = (size_of(part) >> 20, code(&status));
        bail!(Failure::Interrupted(match kept {
            0 => fill(&w.download_failed, &[pin.url, &code]),
            _ => fill(&w.download_cut, &[pin.url, &code, &kept.to_string()]),
        }));
    }
    Ok(())
}

/// 断了、对面忙，隔 1、2、4… 秒再试，下过的从断的地方接着下。多久没往前走算下不来：这一趟下到过东西的一分钟，网断半分钟又回来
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
    // 上回留下的半截不算这一趟下到的：没网时照样几秒就说
    let (mut most, mut moved) = (size_of(part), false);
    let (mut still, mut pause) = (Duration::ZERO, FIRST);
    loop {
        let before = size_of(part);
        let (status, took) = get()?;
        let now = size_of(part);
        moved |= now > before;
        if now >= most + ENOUGH {
            (still, pause) = (Duration::ZERO, FIRST);
        } else {
            still += took;
        }
        most = most.max(now);
        let patience = match status.code() {
            _ if moved => 60,
            Some(code) if NOBODY.contains(&code) => 2,
            _ => 8,
        };
        if status.success() || still + pause > Duration::from_secs(patience) {
            return Ok(status);
        }
        if status.code() == Some(NO_RANGE) {
            open_cache(part, true)?.set_len(0)?;
            // 清掉的是上回的半截，不拿它当这一趟的尺子
            if !moved {
                most = 0;
            }
        }
        sleep(pause);
        still += pause;
        pause = (pause * 2).min(LONGEST);
    }
}

fn verify(file: &Path, pin: &Pin, w: &Words) -> Result<()> {
    let size = std::fs::metadata(file)?.len();
    if size != pin.size_bytes {
        bail!(fill(&w.size_wrong, &[&pin.size_bytes.to_string(), &size.to_string()]));
    }
    let got = crate::install::sha256_file_with(file, w)?;
    if got != pin.sha256 {
        bail!(fill(&w.sha_wrong, &[pin.sha256, &got]));
    }
    Ok(())
}

/// 清一回缓存的结果
#[derive(Debug, Default, PartialEq)]
pub struct Cleaned {
    /// 删掉的文件名
    pub removed: Vec<String>,
    /// 腾出多少字节
    pub freed: u64,
    /// 别的进程正在下、正在装的，没动
    pub in_use: Vec<String>,
}

/// 清掉下载缓存（`~/.keainie/cache` 里的下载包和没下完的 `.part`）：要腾地方才来清的，半截也清，都能重新下载。
/// 别的进程手里的不动，也不等它。缓存目录不存在也算成功
pub fn clean_cache(home: &Home) -> Result<Cleaned> {
    clean_cache_with(home, &Words::default())
}

/// 同 [`clean_cache`]，出错的话照 `w` 说
pub fn clean_cache_with(home: &Home, w: &Words) -> Result<Cleaned> {
    let dir = home.cache();
    keainie_core::paths::check_managed_path(home.root(), &dir)?;
    let mut cleaned = Cleaned::default();
    let entries = match std::fs::read_dir(&dir) {
        Ok(e) => e,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(cleaned),
        Err(e) => return Err(e).with_context(|| fill(&w.read_failed, &[&dir.display().to_string()])),
    };
    for entry in entries {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        match remove_idle(&entry.path())
            .with_context(|| fill(&w.delete_failed, &[&entry.path().display().to_string()]))?
        {
            Idle::Removed(size) => {
                cleaned.freed += size;
                cleaned.removed.push(name);
            }
            Idle::InUse => cleaned.in_use.push(name),
            Idle::Other => {}
        }
    }
    cleaned.removed.sort();
    cleaned.in_use.sort();
    Ok(cleaned)
}

enum Idle {
    Removed(u64),
    InUse,
    /// 不是普通文件，或者刚好没了
    Other,
}

/// 没人拿着才删。只删文件，不进子目录，也不跟着符号链接走
fn remove_idle(path: &Path) -> std::io::Result<Idle> {
    let gone = |e: std::io::Error| if e.kind() == ErrorKind::NotFound { Ok(Idle::Other) } else { Err(e) };
    match path.symlink_metadata() {
        Ok(m) if m.is_file() => {}
        Ok(_) => return Ok(Idle::Other),
        Err(e) => return gone(e),
    }
    let file = match File::open(path) {
        Ok(file) => file,
        Err(e) => return gone(e),
    };
    match file.try_lock() {
        Ok(()) if is_at(&file, path) => {}
        Ok(()) => return Ok(Idle::Other),
        Err(TryLockError::WouldBlock) => return Ok(Idle::InUse),
        Err(TryLockError::Error(e)) => return Err(e),
    }
    let size = file.metadata()?.len();
    std::fs::remove_file(path).map(|()| Idle::Removed(size)).or_else(gone)
}

/// 下新的以前，把放了七天的半截删掉：几天里没人接着下的多半是换了版本，名字对不上，再也没人接了。删不掉不要紧
fn sweep(ours: &Path) {
    const STALE: Duration = Duration::from_secs(7 * 24 * 3600);
    let Some(entries) = ours.parent().and_then(|dir| dir.read_dir().ok()) else { return };
    for path in entries.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "part")) {
        let age = path.symlink_metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok());
        if age.is_some_and(|age| age > STALE) {
            let _ = remove_idle(&path);
        }
    }
}

#[cfg(test)]
mod tests {
    //! 真起 curl，从本机的小服务器下假包：几个进程、几条线程一起要、半路给杀掉、半截坏了，最后都得是全的或者接得下去的。

    use super::*;
    use crate::addons::Addon;
    use crate::install::{install_from, install_lock, sha256_file, Outcome};
    use keainie_core::runtime::MANIFEST_FILE;
    use std::collections::{HashMap, HashSet};
    use std::io::Read as _;
    use std::net::{TcpListener, TcpStream};
    use std::process::Child;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
    use std::sync::{Arc, Mutex};

    /// 用完就删的家。里头的 `made` 放做包的原料
    struct Temporary(Home);
    impl std::ops::Deref for Temporary {
        type Target = Home;
        fn deref(&self) -> &Home {
            &self.0
        }
    }
    impl Drop for Temporary {
        fn drop(&mut self) {
            let _ = crate::unlock_data(self.0.root());
            let _ = std::fs::remove_dir_all(self.0.root());
        }
    }
    fn home(tag: &str) -> Temporary {
        let root = std::env::temp_dir().join(format!("keainie-download-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let home = Home::at(&root);
        home.ensure().unwrap();
        Temporary(home)
    }

    // Apple link(2)、ftruncate(2)、unlink(2)。同一个文件的另一个名字也会跟着变短。
    #[test]
    fn review_package_names() -> Result<()> {
        let home = home("package-names");
        let archive = home.cache().join("p");
        let part = part_of(&archive);
        let saved = home.root().join("原件");
        std::fs::write(&saved, b"keep")?;
        std::fs::hard_link(&saved, &part)?;
        let w = Words::default();
        if let Ok(Claim::Held(p)) = Package::take(&archive, &w) {
            let _ = p.empty();
        }
        let original = std::fs::read(&saved)? == b"keep";
        if part.try_exists()? {
            std::fs::remove_file(&part)?;
        }
        std::fs::write(&archive, b"package")?;
        let Claim::Held(p) = Package::take(&archive, &w)? else { bail!("不该有人拿着") };
        std::fs::rename(&archive, home.cache().join("other"))?;
        std::fs::write(&archive, b"new")?;
        p.done();
        let replacement = std::fs::read(&archive).is_ok_and(|b| b == b"new");
        assert_eq!([original, replacement], [true; 2]);
        std::fs::remove_file(&archive)?;
        std::os::unix::fs::symlink(&saved, &part)?;
        let locked = File::open(&saved)?;
        locked.lock()?;
        assert!(Package::take(&archive, &w).is_err());
        std::fs::remove_file(&part)?;
        let Claim::Held(p) = Package::take(&archive, &w)? else { bail!("不该有人拿着") };
        std::fs::write(&part, b"keep")?;
        std::fs::hard_link(&part, home.root().join("别名"))?;
        assert!(p.empty().is_err());
        assert_eq!(std::fs::read(&part)?, b"keep");
        Ok(())
    }

    // ADR 0395：同一个入口分别模拟断网、写不下和验包不通过。只看本地文件，不启动服务器。
    #[test]
    fn recovery_keeps_network_disk_and_verification_distinct() -> Result<()> {
        let home = home("recovery");
        let path = home.cache().join("p");
        let w = Words::default();
        let Claim::Held(mut package) = Package::take(&path, &w)? else { bail!("不该有人拿着") };
        let pin = Pin { id: "p", version: "1", url: "p", sha256: "0", size_bytes: 10, note: "", deps_from: None };
        let cut = package
            .fetch(
                &pin,
                &|part, _| {
                    std::fs::write(part, b"half")?;
                    bail!(Failure::Interrupted("offline".into()))
                },
                &w,
            )
            .unwrap_err();
        assert!(matches!(cut.downcast_ref::<Failure>(), Some(Failure::Interrupted(_))));
        assert_eq!(size_of(&part_of(&path)), 4);
        for kind in [ErrorKind::StorageFull, ErrorKind::QuotaExceeded] {
            let full = package
                .fetch(
                    &pin,
                    &|part, _| {
                        std::fs::write(part, b"abc")?;
                        Err(std::io::Error::from(kind)).context("write")
                    },
                    &w,
                )
                .unwrap_err();
            assert_eq!(full.downcast_ref::<std::io::Error>().map(|e| e.kind()), Some(kind));
            assert_eq!(size_of(&part_of(&path)), 0);
        }
        let bad = package.fetch(&pin, &|part, _| Ok(std::fs::write(part, b"cut")?), &w).unwrap_err();
        assert!(matches!(bad.downcast_ref::<Failure>(), Some(Failure::Verification(_))));
        assert!(!path.exists());
        assert_eq!(size_of(&part_of(&path)), 0);
        Ok(())
    }

    // Apple renamex_np(2)。先拿半包锁，等下载结束前在整包的名字上放入另一份原件。
    #[test]
    fn review_package_publish() -> Result<()> {
        let home = home("late-package");
        let archive = home.cache().join("p");
        let part = part_of(&archive);
        let w = Words::default();
        let Claim::Held(mut package) = Package::take(&archive, &w)? else { bail!("不该有人拿着") };
        let pin = Pin {
            id: "p",
            version: "1",
            url: "p",
            sha256: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
            size_bytes: 3,
            note: "",
            deps_from: None,
        };
        let result = package.fetch(
            &pin,
            &|path, _| {
                std::fs::write(path, b"abc")?;
                std::fs::write(&archive, b"keep")?;
                Ok(())
            },
            &w,
        );
        assert_eq!(std::fs::read(&archive)?, b"keep");
        assert!(result.is_err());
        assert_eq!(std::fs::read(&part)?, b"abc");
        std::fs::remove_file(&archive)?;
        package.fetch(&pin, &|_, _| bail!("整包已到齐"), &w)?;
        assert_eq!(std::fs::read(&archive)?, b"abc");
        assert!(!part.try_exists()?);
        package.done();
        Ok(())
    }

    #[test]
    fn progress_follows_the_latest_size_even_after_a_restart() {
        let mut progress = Progress::default();
        let start = Instant::now();
        let mut sample = |ms, size, total| progress.update(start + Duration::from_millis(ms), size, total);
        assert_eq!(sample(0, 0, 0), None);
        assert_eq!(sample(0, 11, 10), None);
        assert_eq!(sample(0, 1, 3), Some(33));
        assert_eq!(sample(999, 2, 3), None);
        assert_eq!(sample(1000, 2, 3), Some(66));
        assert_eq!(sample(2000, 669, 1000), None);
        assert_eq!(sample(2001, 0, 1000), Some(0));
        assert_eq!(sample(3001, u64::MAX - 1, u64::MAX), Some(99));
        assert_eq!(sample(4001, u64::MAX, u64::MAX), Some(100));
        assert_eq!(sample(5001, 3, 3), None);
    }

    #[test]
    fn progress_keeps_the_file_that_was_busy() -> Result<()> {
        let home = home("progress");
        let archive = home.cache().join("p");
        let part = part_of(&archive);
        let held = File::create(&part)?;
        held.lock()?;
        held.set_len(25)?;
        let Claim::Busy(file) = Package::take(&archive, &Words::default())? else { bail!("不该拿到锁") };
        std::fs::rename(&part, &archive)?;
        std::fs::write(&part, b"new")?;
        held.set_len(100)?;
        assert_eq!(file.metadata()?.len(), 100);
        assert_eq!(size_of(&part), 3);
        Ok(())
    }

    /// 压不小的字节，同一个种子每回一样
    fn noise(seed: u64, size: usize) -> Vec<u8> {
        let mut random = Random(seed | 1);
        std::iter::repeat_with(|| random.next() as u8).take(size).collect()
    }

    struct Random(u64);
    impl Random {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0 >> 11
        }
        fn below(&mut self, n: u64) -> u64 {
            self.next() % n
        }
    }

    /// 一回请求怎么答
    #[derive(Clone, Copy, Debug)]
    enum How {
        Whole,
        /// 一共发到第几个字节就断开
        Cut(u64),
        /// 一共发到第几个字节就停住，等放行了再发完
        Stall(u64),
        Busy,
        /// 不认从半截给
        NoRange,
    }

    /// 本机的小下载服务器
    struct Server {
        port: u16,
        /// 来过的请求：要哪个文件、从第几个字节起
        seen: Arc<Mutex<Vec<(String, u64)>>>,
        /// 停住的都放行
        go: Arc<AtomicBool>,
        files: Arc<Mutex<HashMap<String, Arc<Vec<u8>>>>>,
    }

    impl Server {
        /// `how` 看文件名、从哪起、一共多长，答这一回怎么坏
        fn start(how: impl Fn(&str, u64, u64) -> How + Send + Sync + 'static) -> Self {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let server = Self {
                port: listener.local_addr().unwrap().port(),
                seen: Arc::default(),
                go: Arc::default(),
                files: Arc::default(),
            };
            let (seen, go, files, how) = (server.seen.clone(), server.go.clone(), server.files.clone(), Arc::new(how));
            std::thread::spawn(move || {
                for stream in listener.incoming().flatten() {
                    let (seen, go, files, how) = (seen.clone(), go.clone(), files.clone(), how.clone());
                    std::thread::spawn(move || answer(stream, &seen, &go, &files, &*how));
                }
            });
            server
        }

        fn requests(&self) -> Vec<(String, u64)> {
            self.seen.lock().unwrap().clone()
        }

        /// 把 `made/<name>` 里的东西打成包放上去，答钉住它的那一条
        fn pin(&self, home: &Home, id: &str, name: &str) -> Pin {
            let archive = home.root().join("made").join(format!("{name}.tar.xz"));
            let from = home.root().join("made").join(name);
            let made = Command::new("/usr/bin/tar").arg("-cJf").arg(&archive).arg("-C").arg(from).arg(".").status();
            assert!(made.unwrap().success());
            let bytes = std::fs::read(&archive).unwrap();
            let pin = self.pinned(id, name, &sha256_file(&archive).unwrap(), bytes.len() as u64);
            self.files.lock().unwrap().insert(format!("{name}.tar.xz"), Arc::new(bytes));
            pin
        }

        fn pinned(&self, id: &str, name: &str, sha256: &str, size_bytes: u64) -> Pin {
            let leak = |s: &str| &*Box::leak(s.to_string().into_boxed_str());
            Pin {
                id: leak(id),
                version: "1",
                url: leak(&format!("http://127.0.0.1:{}/{name}.tar.xz", self.port)),
                sha256: leak(sha256),
                size_bytes,
                deps_from: None,
                note: "",
            }
        }
    }

    /// 出了这一段就把停住的都放行：没过的时候，等着它的线程也收得了场
    struct Release<'a>(&'a Server);
    impl Drop for Release<'_> {
        fn drop(&mut self) {
            self.0.go.store(true, SeqCst);
        }
    }

    fn answer(
        mut stream: TcpStream,
        seen: &Mutex<Vec<(String, u64)>>,
        go: &AtomicBool,
        files: &Mutex<HashMap<String, Arc<Vec<u8>>>>,
        how: &dyn Fn(&str, u64, u64) -> How,
    ) {
        let (mut head, mut byte) = (Vec::new(), [0]);
        while !head.ends_with(b"\r\n\r\n") {
            if stream.read(&mut byte).unwrap_or(0) == 0 {
                return;
            }
            head.push(byte[0]);
        }
        let head = String::from_utf8(head).unwrap();
        let name = head.split(' ').nth(1).unwrap().trim_start_matches('/').to_string();
        let range = head.lines().find_map(|l| l.strip_prefix("Range: bytes=")?.strip_suffix('-')?.parse::<u64>().ok());
        let body = files.lock().unwrap()[&name].clone();
        let (size, mut from) = (body.len() as u64, range.unwrap_or(0));
        let how = how(&name, from, size);
        seen.lock().unwrap().push((name, from));
        let mut about = format!("206 Partial Content\r\nContent-Range: bytes {from}-{}/{size}", size - 1);
        if matches!(how, How::NoRange) || from == 0 {
            (from, about) = (0, "200 OK".into());
        }
        if matches!(how, How::Busy) {
            let _ = stream.write_all(b"HTTP/1.1 503 Busy\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
            return;
        }
        let _ = write!(stream, "HTTP/1.1 {about}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", size - from);
        let mut at = from;
        while at < size {
            match how {
                How::Cut(end) if at >= end => return,
                How::Stall(end) if at >= end && !go.load(SeqCst) => {
                    std::thread::sleep(Duration::from_millis(5));
                    continue;
                }
                _ => {}
            }
            let end = match how {
                How::Cut(end) | How::Stall(end) if at < end => end,
                _ => size,
            };
            let next = end.min(at + (32 << 10));
            if stream.write_all(&body[at as usize..next as usize]).is_err() {
                return;
            }
            at = next;
            std::thread::sleep(Duration::from_millis(3));
        }
    }

    const WHOLE: usize = 700 << 10;

    /// 假的 Wine
    fn made_runtime(home: &Home, name: &str) {
        let top = home.root().join("made").join(name).join("top");
        std::fs::create_dir_all(top.join("bin")).unwrap();
        std::fs::create_dir_all(top.join("lib/wine")).unwrap();
        std::fs::write(top.join("bin/wine"), name).unwrap();
        std::fs::write(top.join("lib/wine/noise"), noise(name.len() as u64 + 40, WHOLE)).unwrap();
        for i in 0..20 {
            std::fs::write(top.join(format!("lib/wine/{i}.dll")), noise(i + 1, 3000)).unwrap();
        }
    }

    /// 假的 DXMT
    fn made_component(home: &Home, name: &str) {
        let top = home.root().join("made").join(name).join("v1");
        std::fs::create_dir_all(top.join("x86_64-windows")).unwrap();
        std::fs::write(top.join("x86_64-windows/d3d11.dll"), noise(77, WHOLE)).unwrap();
    }

    /// 假的底座，附件都缺；和它的两样假附件
    fn made_addons(home: &Home) {
        let own = home.runtimes().join("own");
        std::fs::create_dir_all(own.join("bin")).unwrap();
        std::fs::create_dir_all(own.join("share/wine/nls")).unwrap();
        std::fs::write(own.join("bin/entry"), "").unwrap();
        let about = r#"{"id":"own","kind":"base","version":"1","source":"t","sha256":"0","entry":"bin/entry"}"#;
        std::fs::write(own.join(MANIFEST_FILE), about).unwrap();
        crate::lock_data(&own.join("share/wine")).unwrap();
        for name in ["mono-1", "gecko-1"] {
            let dir = home.root().join("made").join(name).join(name);
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("noise"), noise(name.len() as u64, WHOLE / 2)).unwrap();
        }
    }

    fn runtime(home: &Home, pin: &Pin, waits: &dyn Fn()) -> Result<Outcome> {
        let w = Words::default();
        install_from(home, pin, &|part, pin| download(part, pin, true, &w), Wait::new(true, waits), &w)
    }

    fn component(home: &Home, pin: &Pin) -> Result<Outcome> {
        crate::components::install(home, pin, true, &|| ())
    }

    fn addon(pin: Pin) -> Addon {
        let sub = if pin.id.starts_with("mono") { "mono" } else { "gecko" };
        Addon { sub, name: pin.id, pin }
    }

    fn add(home: &Home, all: &[Addon], sub: Option<&str>) -> Result<Vec<&'static str>> {
        let w = Words::default();
        crate::addons::add_from(
            all,
            home,
            "own",
            sub,
            &|part, pin| download(part, pin, true, &w),
            Wait::new(true, &|| ()),
            &w,
        )
    }

    fn until(what: &str, mut ok: impl FnMut() -> bool) {
        let began = Instant::now();
        while !ok() {
            assert!(began.elapsed() < Duration::from_secs(60), "等不到：{what}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn cached(home: &Home) -> Vec<String> {
        let mut names: Vec<_> =
            home.cache().read_dir().unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        names.sort();
        names
    }

    /// 两个文件夹里的东西一样，除了装的时候写进去的说明文件
    fn same(made: &Path, installed: &Path) -> bool {
        let list = |dir: &Path| {
            let mut names: Vec<_> = dir.read_dir().into_iter().flatten().flatten().map(|e| e.file_name()).collect();
            names.retain(|n| n != MANIFEST_FILE && n != crate::components::MANIFEST_FILE);
            names.sort();
            names
        };
        let names = list(made);
        !names.is_empty()
            && names == list(installed)
            && names.iter().all(|n| {
                let (a, b) = (made.join(n), installed.join(n));
                if a.is_dir() {
                    same(&a, &b)
                } else {
                    std::fs::read(a).unwrap() == std::fs::read(b).unwrap_or_default()
                }
            })
    }

    /// 运行时、组件、附件三样一起下：都在下的时候谁也没等谁，安装锁也没人拿着
    #[test]
    fn different_things_download_together_and_nobody_holds_the_install_lock() {
        let home = home("together");
        let server = Server::start(|_, _, size| How::Stall(size / 2));
        made_runtime(&home, "a");
        made_component(&home, "c");
        made_addons(&home);
        let (a, c) = (server.pin(&home, "a", "a"), server.pin(&home, "c", "c"));
        let addons = [addon(server.pin(&home, "mono-1", "mono-1"))];
        let waited = AtomicUsize::new(0);
        std::thread::scope(|s| {
            let _release = Release(&server);
            let all = [
                s.spawn(|| runtime(&home, &a, &|| _ = waited.fetch_add(1, SeqCst)).map(drop)),
                s.spawn(|| component(&home, &c).map(drop)),
                s.spawn(|| add(&home, &addons, None).map(drop)),
            ];
            until("三样都在下", || server.requests().len() == 3);
            let lock = File::open(home.root()).unwrap();
            until("安装锁空着", || lock.try_lock().is_ok());
            drop(lock);
            assert_eq!(waited.load(SeqCst), 0);
            server.go.store(true, SeqCst);
            for one in all {
                one.join().unwrap().unwrap();
            }
        });
        assert!(same(&home.root().join("made/a"), &home.runtimes().join("a")));
        assert!(same(&home.root().join("made/c/v1"), &home.components().join("c")));
        assert!(same(&home.root().join("made/mono-1"), &home.runtimes().join("own/share/wine/mono")));
        assert!(cached(&home).is_empty());
        assert_eq!(server.requests().len(), 3);
    }

    /// 四个一起要同一份：只下一遍，后来的说一声、等它装完就用
    #[test]
    fn the_same_thing_is_downloaded_once() {
        let home = home("once");
        let server = Server::start(|_, _, size| How::Stall(size / 2));
        made_runtime(&home, "a");
        let pin = server.pin(&home, "a", "a");
        let waited = AtomicUsize::new(0);
        let waits = || _ = waited.fetch_add(1, SeqCst);
        let fresh = std::thread::scope(|s| {
            let _release = Release(&server);
            let all: Vec<_> = (0..4).map(|_| s.spawn(|| runtime(&home, &pin, &waits).unwrap())).collect();
            until("三个在等", || waited.load(SeqCst) == 3);
            server.go.store(true, SeqCst);
            all.into_iter().map(|t| t.join().unwrap()).filter(|o| matches!(o, Outcome::Installed(_))).count()
        });
        assert_eq!((fresh, server.requests()), (1, vec![("a.tar.xz".to_string(), 0)]));
        assert_eq!(waited.into_inner(), 3, "一个只说一声");
        assert!(same(&home.root().join("made/a"), &home.runtimes().join("a")) && cached(&home).is_empty());
    }

    /// 六条线程不停地抢同一份，拿到的随手改名、删、放开：打开和拿到锁只隔几微秒，名字在这当中换了主的要认得出来，
    /// 一份同时只有一个人拿着，拿着半截的时候没有整份
    #[test]
    fn a_package_never_has_two_holders() {
        let home = home("holders");
        let (archive, w) = (home.cache().join("x.pkg"), Words::default());
        let (held, taken) = (AtomicBool::new(false), AtomicUsize::new(0));
        std::thread::scope(|s| {
            for seed in 1..=6 {
                let (archive, w, held, taken) = (&archive, &w, &held, &taken);
                s.spawn(move || {
                    let mut random = Random(seed * 99);
                    for _ in 0..4000 {
                        let Claim::Held(package) = Package::take(archive, w).unwrap() else { continue };
                        assert!(!held.swap(true, SeqCst), "两个人拿着同一份");
                        assert!(is_at(&package.file, &package.path) && (package.is_whole() || !archive.exists()));
                        taken.fetch_add(1, SeqCst);
                        match random.below(3) {
                            0 if !package.is_whole() => std::fs::rename(&package.path, archive).unwrap(),
                            1 => {
                                // 删掉就是不要了：下一个马上可以新开一份
                                held.store(false, SeqCst);
                                std::fs::remove_file(&package.path).unwrap();
                                continue;
                            }
                            _ => {}
                        }
                        held.store(false, SeqCst);
                    }
                });
            }
        });
        assert!(taken.into_inner() > 100);
    }

    /// 起的进程。没过的时候也不留在后面
    struct Running(Child);
    impl std::ops::Deref for Running {
        type Target = Child;
        fn deref(&self) -> &Child {
            &self.0
        }
    }
    impl std::ops::DerefMut for Running {
        fn deref_mut(&mut self) -> &mut Child {
            &mut self.0
        }
    }
    impl Drop for Running {
        fn drop(&mut self) {
            let _ = (self.0.kill(), self.0.wait());
        }
    }
    impl Running {
        fn said(&mut self) -> String {
            let mut said = String::new();
            self.stderr.take().unwrap().read_to_string(&mut said).unwrap();
            said
        }
    }

    /// 另起一个自己做一件事，见 [`child`]
    fn start(home: &Home, job: &str, pins: &str) -> Running {
        let child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "download::tests::child", "--nocapture", "--test-threads=1"])
            .env("KEAINIE_TEST_DOWNLOAD", format!("{}\n{job}\n{pins}", home.root().display()))
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn();
        Running(child.unwrap())
    }

    /// 不是测试：[`start`] 起的进程在这里做事
    #[test]
    fn child() {
        let Ok(told) = std::env::var("KEAINIE_TEST_DOWNLOAD") else { return };
        let mut told = told.lines();
        let home = Home::at(told.next().unwrap());
        let job = told.next().unwrap();
        // 一行一个：id、文件名、摘要、大小、口
        let pins: Vec<Pin> = told
            .map(|line| {
                let f: Vec<_> = line.split(' ').collect();
                let server = Server {
                    port: f[4].parse().unwrap(),
                    seen: Arc::default(),
                    go: Arc::default(),
                    files: Arc::default(),
                };
                server.pinned(f[0], f[1], f[2], f[3].parse().unwrap())
            })
            .collect();
        let find = |id: &str| pins.iter().find(|p| p.id == id).unwrap();
        let addons = || pins.iter().filter(|p| p.id.ends_with("-1")).map(|p| addon(Pin { ..*p })).collect::<Vec<_>>();
        let done = match job {
            "a" | "b" => runtime(&home, find(job), &|| println!("等着")).map(drop),
            "c" => component(&home, find(job)).map(drop),
            "addons" => add(&home, &addons(), None).map(drop),
            "mono" => add(&home, &addons(), Some("mono")).map(drop),
            "clean" => clean_cache(&home).map(drop),
            "lock" => install_lock(&home, &|| println!("等着"), &Words::default()).map(drop),
            _ => crate::install::remove(&home, job.strip_prefix("remove-").unwrap(), true).map(drop),
        };
        if let Err(e) = done {
            eprintln!("没成：{e:#}");
            std::process::exit(3);
        }
    }

    fn told(pin: &Pin, server: &Server) -> String {
        let name = pin.url.rsplit('/').next().unwrap().trim_end_matches(".tar.xz");
        format!("{} {name} {} {} {}\n", pin.id, pin.sha256, pin.size_bytes, server.port)
    }

    /// 先来的下到一半给强行结束了：等着的马上接过去，从它停的那个字节接着下
    #[test]
    fn who_waits_goes_on_from_the_half_the_dead_one_left() {
        let home = home("half");
        let server = Server::start(|_, from, size| if from == 0 { How::Stall(size / 2) } else { How::Whole });
        made_runtime(&home, "a");
        let pin = server.pin(&home, "a", "a");
        let half = pin.size_bytes / 2;
        let mut first = start(&home, "a", &told(&pin, &server));
        let part = home.cache().join("a.tar.xz.part");
        until("先来的下到一半", || size_of(&part) == half);
        let waited = AtomicBool::new(false);
        std::thread::scope(|s| {
            let second = s.spawn(|| runtime(&home, &pin, &|| waited.store(true, SeqCst)));
            until("后来的在等", || waited.load(SeqCst));
            // 别人手里的半截，清缓存不动它
            let cleaned = clean_cache(&home).unwrap();
            assert_eq!(cleaned, Cleaned { in_use: vec!["a.tar.xz.part".into()], ..Default::default() });
            assert_eq!((size_of(&part), server.requests().len()), (half, 1));
            first.kill().unwrap();
            first.wait().unwrap();
            assert!(matches!(second.join().unwrap().unwrap(), Outcome::Installed(_)));
        });
        assert_eq!(server.requests()[1..], [("a.tar.xz".to_string(), half)]);
        assert!(same(&home.root().join("made/a"), &home.runtimes().join("a")) && cached(&home).is_empty());
    }

    /// 我们给强行结束以后，没有别人还在往半截里写：接手的从量好的地方接着写，两边一起写字节就乱了
    #[test]
    fn nobody_writes_on_after_we_are_killed() {
        let home = home("orphan");
        let server = Server::start(|_, _, size| How::Stall(size / 2));
        made_runtime(&home, "a");
        let pin = server.pin(&home, "a", "a");
        let part = home.cache().join("a.tar.xz.part");
        std::fs::write(&part, &server.files.lock().unwrap()["a.tar.xz"][..1000]).unwrap();
        let mut first = start(&home, "a", &told(&pin, &server));
        until("下到一半", || size_of(&part) == pin.size_bytes / 2);
        first.kill().unwrap();
        first.wait().unwrap();
        server.go.store(true, SeqCst);
        std::thread::sleep(Duration::from_millis(500));
        assert_eq!(size_of(&part), pin.size_bytes / 2);
        runtime(&home, &pin, &|| ()).unwrap();
        assert_eq!(server.requests().iter().map(|r| r.1).collect::<Vec<_>>(), [1000, pin.size_bytes / 2]);
    }

    /// 用户的 .curlrc 里叫 curl 多打几个字、照对面的名字存成文件的：包里一个字节不多，运行命令的文件夹里也不多东西
    #[test]
    fn what_the_user_told_curl_stays_out_of_the_package() {
        let home = home("curlrc");
        let server = Server::start(|_, _, _| How::Whole);
        made_runtime(&home, "a");
        let pin = server.pin(&home, "a", "a");
        let (curl, here) = (home.root().join("curl"), home.root().join("here"));
        std::fs::create_dir_all(&curl).unwrap();
        std::fs::create_dir_all(&here).unwrap();
        std::fs::write(curl.join(".curlrc"), "write-out = \"\\n\"\nremote-name-all\ndump-header = -\n").unwrap();
        // 上回留着半截的也一样
        let half = &server.files.lock().unwrap()["a.tar.xz"][..1000].to_vec();
        std::fs::write(home.cache().join("a.tar.xz.part"), half).unwrap();
        let done = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "download::tests::child", "--nocapture"])
            .env("KEAINIE_TEST_DOWNLOAD", format!("{}\na\n{}", home.root().display(), told(&pin, &server)))
            .env("CURL_HOME", &curl)
            .current_dir(&here)
            .output()
            .unwrap();
        assert!(done.status.success(), "{}", String::from_utf8_lossy(&done.stderr));
        assert_eq!(server.requests(), [("a.tar.xz".to_string(), 1000)]);
        assert!(same(&home.root().join("made/a"), &home.runtimes().join("a")) && cached(&home).is_empty());
        assert_eq!(here.read_dir().unwrap().count(), 0);
    }

    /// 没下成的半截留着，下一趟接着下；坏的半截、太长的整份丢掉重来，不会一直接在它后面
    #[test]
    fn halves_are_continued_and_bad_ones_are_thrown_away() {
        let home = home("bad-half");
        // 头一趟断在一半，再也不往下给；`well` 以后都好好给
        let well = Arc::new(AtomicBool::new(false));
        let good = well.clone();
        let server = Server::start(move |_, _, size| if good.load(SeqCst) { How::Whole } else { How::Cut(size / 2) });
        made_runtime(&home, "a");
        let pin = server.pin(&home, "a", "a");
        let (half, part) = (pin.size_bytes / 2, home.cache().join("a.tar.xz.part"));
        assert!(runtime(&home, &pin, &|| ()).is_err());
        assert_eq!(size_of(&part), half);
        well.store(true, SeqCst);
        let before = server.requests().len();
        runtime(&home, &pin, &|| ()).unwrap();
        assert_eq!(server.requests()[before..], [("a.tar.xz".to_string(), half)]);

        let whole = server.files.lock().unwrap()["a.tar.xz"].clone();
        let mut flipped = whole.to_vec();
        flipped[9] ^= 1;
        let long = [&whole[..], b"more"].concat();
        let bad: [(&[u8], &[u64]); 5] = [
            // 坏的半截：接完才看得出不对，丢掉从头来
            (&flipped[..1000], &[1000, 0]),
            // 大小正好、内容不对，还有太长的：不用问对面就看得出
            (&flipped, &[0]),
            (&long, &[0]),
            // 下完了、还没改名就给结束的：不用再下
            (&whole, &[]),
            // 收尾以前正好是空的
            (b"", &[0]),
        ];
        for (bytes, asked) in bad {
            crate::install::remove(&home, "a", true).unwrap();
            std::fs::write(&part, bytes).unwrap();
            let before = server.requests().len();
            runtime(&home, &pin, &|| ()).unwrap();
            let from: Vec<u64> = server.requests()[before..].iter().map(|r| r.1).collect();
            assert_eq!(from, asked);
            assert!(same(&home.root().join("made/a"), &home.runtimes().join("a")) && cached(&home).is_empty());
        }

        // 对面给的就不对：说出来，不留，不没完没了地再下
        crate::install::remove(&home, "a", true).unwrap();
        server.files.lock().unwrap().insert("a.tar.xz".into(), Arc::new(flipped));
        let before = server.requests().len();
        let said = format!("{:#}", runtime(&home, &pin, &|| ()).unwrap_err());
        assert!(said.contains("没通过校验") && said.contains("sha256"), "{said}");
        assert_eq!(server.requests().len(), before + 1);
        assert!(cached(&home).is_empty() && !home.runtimes().join("a").exists());
    }

    /// 盘满了的不留半截；坏的整份不拿去装；放了七天没人接的顺手删，别人手里的、新的不删
    #[test]
    fn what_stays_in_the_cache() {
        let home = home("stays");
        let w = Words::default();
        let server = Server::start(|_, _, _| How::Whole);
        made_runtime(&home, "a");
        let pin = server.pin(&home, "a", "a");
        let half = |code: &'static str, kind: Option<ErrorKind>| {
            let get = move |part: &Path, _: &Pin| {
                std::fs::write(part, b"half")?;
                Err(match kind {
                    Some(kind) => anyhow::Error::from(std::io::Error::from(kind)).context(code),
                    None => anyhow::anyhow!(code),
                })
            };
            let error = install_from(&home, &pin, &get, Wait::new(true, &|| ()), &w).unwrap_err();
            assert_eq!(error.to_string(), code);
        };
        half("disk", Some(ErrorKind::StorageFull));
        assert!(cached(&home).is_empty());
        half("cut", None);
        assert_eq!(cached(&home), ["a.tar.xz.part"]);

        let old = std::time::SystemTime::now() - Duration::from_secs(8 * 24 * 3600);
        let put = |name: &str, time: Option<std::time::SystemTime>| {
            let file = File::create(home.cache().join(name)).unwrap();
            if let Some(time) = time {
                file.set_modified(time).unwrap();
            }
            file
        };
        put("gone.pkg.part", Some(old));
        put("new.pkg.part", None).write_all(b"new").unwrap();
        let held = put("held.pkg.part", Some(old));
        held.lock().unwrap();
        std::fs::write(home.cache().join("a.tar.xz"), b"bad").unwrap();
        runtime(&home, &pin, &|| ()).unwrap();
        assert_eq!(cached(&home), ["held.pkg.part", "new.pkg.part"]);
        assert!(same(&home.root().join("made/a"), &home.runtimes().join("a")));

        // 清缓存：半截也清，别人手里的不动；缓存里的文件夹不是我们放的，也不动
        std::fs::create_dir(home.cache().join("keep-dir")).unwrap();
        std::fs::write(home.cache().join("b.tar.xz"), b"12345").unwrap();
        let cleaned = clean_cache(&home).unwrap();
        assert_eq!(cleaned.removed, ["b.tar.xz", "new.pkg.part"]);
        assert_eq!((cleaned.freed, cleaned.in_use), (8, vec!["held.pkg.part".to_string()]));
        assert_eq!(cached(&home), ["held.pkg.part", "keep-dir"]);
        std::fs::remove_dir_all(home.cache()).unwrap();
        assert_eq!(clean_cache(&home).unwrap(), Cleaned::default());
    }

    /// 下主包的几分钟里，它要的依赖给卸掉了：重新装上再摆，不拿缺了一半的凑合
    #[test]
    fn a_dependency_removed_during_the_download_is_brought_back() {
        let home = home("dep");
        let w = Words::default();
        let server = Server::start(|_, _, _| How::Whole);
        made_runtime(&home, "a");
        let dep = crate::pins::find("wine-stable-11.0_1").unwrap();
        let dir = home.runtimes().join(dep.id);
        let put = || {
            std::fs::create_dir_all(dir.join("bin")).unwrap();
            std::fs::create_dir_all(dir.join("lib")).unwrap();
            std::fs::write(dir.join("bin/wine"), b"").unwrap();
            std::fs::write(dir.join("lib/libz.dylib"), b"z").unwrap();
            let about = format!(
                r#"{{"id":"{}","kind":"wine","version":"1","source":"t","sha256":"{}","entry":"bin/wine"}}"#,
                dep.id, dep.sha256
            );
            std::fs::write(dir.join(MANIFEST_FILE), about).unwrap();
        };
        put();
        let pin = Pin { deps_from: Some(dep.id), ..server.pin(&home, "a", "a") };
        let asked = Mutex::new(Vec::new());
        let get = |part: &Path, one: &Pin| {
            asked.lock().unwrap().push(one.id);
            if one.id == dep.id {
                bail!("没有网");
            }
            crate::install::remove(&home, dep.id, true)?;
            download(part, one, true, &w)
        };
        assert_eq!(install_from(&home, &pin, &get, Wait::new(true, &|| ()), &w).unwrap_err().to_string(), "没有网");
        assert_eq!(*asked.lock().unwrap(), ["a", dep.id]);
        assert!(!home.runtimes().join("a").exists());
        // 主包下好了，留着；依赖回来以后不用再下
        assert_eq!(cached(&home), ["a.tar.xz"]);
        put();
        install_from(&home, &pin, &|_, _| bail!("下过了"), Wait::new(true, &|| ()), &w).unwrap();
        assert_eq!(std::fs::read(home.runtimes().join("a/top/lib/libz.dylib")).unwrap(), b"z");
    }

    /// 我们给强行结束了、解包的程序还在往预备文件夹里写：这一份等它走了才算放开，后来的不会和它写到一起
    #[test]
    fn a_helper_that_outlives_us_keeps_the_package() -> Result<()> {
        let home = home("helper");
        let (archive, w) = (home.cache().join("x.pkg"), Words::default());
        let Claim::Held(package) = Package::take(&archive, &w)? else { bail!("新包不该有人拿着") };
        std::fs::write(&package.path, b"half").unwrap();
        let helper = Command::new("/bin/cat").stdin(Stdio::piped()).stdout(package.hold().unwrap()).spawn().unwrap();
        let mut helper = Running(helper);
        drop(package);
        std::thread::sleep(Duration::from_millis(300));
        assert!(matches!(Package::take(&archive, &w).unwrap(), Claim::Busy(_)));
        drop(helper.stdin.take());
        helper.wait().unwrap();
        until("它走了就放开", || matches!(Package::take(&archive, &w).unwrap(), Claim::Held(_)));
        Ok(())
    }

    /// 等着锁的进程给停住（Ctrl-Z）：锁放开时它不能在停着的时候拿到，别人还装得了
    #[test]
    fn a_stopped_waiter_does_not_get_the_lock() {
        let home = home("stopped");
        let ours = install_lock(&home, &|| (), &Words::default()).unwrap();
        let mut waiter = start(&home, "lock", "");
        let mut out = std::io::BufRead::lines(std::io::BufReader::new(waiter.stdout.take().unwrap()));
        assert!(out.any(|line| line.unwrap().contains("等着")));
        let signal = |name: &str| Command::new("/bin/kill").args([name, &waiter.id().to_string()]).status().unwrap();
        assert!(signal("-STOP").success());
        drop(ours);
        std::thread::sleep(Duration::from_millis(300));
        let next = File::open(home.root()).unwrap();
        // 同一刻别的测试正起子进程的话，它手里也有一份，马上就关
        until("停着的没占着锁", || next.try_lock().is_ok());
        assert!(signal("-CONT").success());
        std::thread::sleep(Duration::from_millis(300));
        assert!(waiter.try_wait().unwrap().is_none(), "锁在我们手里，它该接着等");
        drop(next);
        assert!(waiter.wait().unwrap().success());
    }

    /// 有几个预备文件夹
    fn staged(dir: &Path) -> usize {
        dir.read_dir().unwrap().filter(|e| crate::install::is_staging(&e.as_ref().unwrap().path())).count()
    }

    /// 几个进程随机地下、装、卸、清、给强行结束，半截随机弄坏。每一回以后，装着的都是全的，缓存里的不是整份就是接得下去的半截；
    /// 没给结束的都得做成。平常十几回，`KEAINIE_STORM=<几回>` 多跑
    #[test]
    fn a_storm_of_installs_and_kills_leaves_only_whole_things_and_halves() {
        let number = |name: &str, or: u64| std::env::var(name).ok().and_then(|n| n.parse().ok()).unwrap_or(or);
        let (rounds, seed) = (number("KEAINIE_STORM", 15), number("KEAINIE_STORM_SEED", 20261226));
        let home = home("storm");
        let mut random = Random(seed | 1);
        // 坏法也随机，同一份最多连着坏两回
        let state = Mutex::new((Random(seed.rotate_left(9) | 1), HashMap::<String, u32>::new()));
        let server = Server::start(move |name, from, size| {
            let (random, bad) = &mut *state.lock().unwrap();
            let bad = bad.entry(name.into()).or_default();
            *bad += 1;
            match random.below(8) {
                _ if *bad > 2 => {}
                0 | 1 => return How::Cut(from + random.below(size - from)),
                2 => return How::Busy,
                3 => return How::NoRange,
                _ => {}
            }
            *bad = 0;
            How::Whole
        });
        made_runtime(&home, "a");
        made_runtime(&home, "b");
        made_component(&home, "c");
        made_addons(&home);
        let pins = ["a", "b", "c", "mono-1", "gecko-1"].map(|name| server.pin(&home, name, name));
        let told: String = pins.iter().map(|p| told(p, &server)).collect();
        let made = home.root().join("made");
        let share = home.runtimes().join("own/share/wine");
        let places = [
            (made.join("a"), home.runtimes().join("a")),
            (made.join("b"), home.runtimes().join("b")),
            (made.join("c/v1"), home.components().join("c")),
            (made.join("mono-1/mono-1"), share.join("mono/mono-1")),
            (made.join("gecko-1/gecko-1"), share.join("gecko/gecko-1")),
        ];
        let clear = |i: usize| {
            let _ = crate::unlock_data(&share);
            let _ = std::fs::remove_dir_all(&places[i].1);
            let _ = crate::lock_data(&share);
        };
        // 弄坏过、还没人下完的
        let mut spoiled = HashSet::new();
        let (mut killed, mut done) = (0, 0);
        // 一回完了留下几份半截、整份、解到一半的：看给结束的时候都轮到过哪些步
        let mut left = [0; 3];
        for round in 0..rounds {
            let jobs = ["a", "a", "b", "b", "c", "c", "addons", "addons", "mono", "clean", "remove-a", "remove-b"];
            let mut running: Vec<_> = (0..2 + random.below(3))
                .map(|_| {
                    let job = jobs[random.below(jobs.len() as u64) as usize];
                    let child = start(&home, job, &told);
                    std::thread::sleep(Duration::from_millis(random.below(60)));
                    let kill =
                        (random.below(2) == 0).then(|| Instant::now() + Duration::from_millis(random.below(200)));
                    (job, child, kill)
                })
                .collect();
            let began = Instant::now();
            while !running.is_empty() {
                assert!(
                    began.elapsed() < Duration::from_secs(90),
                    "第 {round} 回（种子 {seed}）卡住了：{:?}",
                    running.iter().map(|r| r.0).collect::<Vec<_>>()
                );
                running.retain_mut(|(job, child, kill)| {
                    if kill.is_some_and(|at| Instant::now() >= at) {
                        child.kill().unwrap();
                    }
                    let Some(status) = child.try_wait().unwrap() else { return true };
                    if status.code().is_none() {
                        killed += 1;
                        return false;
                    }
                    let said = child.said();
                    let absent = job.starts_with("remove") && said.contains("没有装叫");
                    assert!(status.success() || absent, "第 {round} 回（种子 {seed}）{job}：{said}");
                    done += 1;
                    false
                });
                std::thread::sleep(Duration::from_millis(2));
            }
            // 装着的都是全的
            for (made, to) in &places {
                assert!(!to.exists() || same(made, to), "第 {round} 回（种子 {seed}）：{} 不全", to.display());
            }
            left[2] += [home.runtimes(), home.components()].iter().map(|dir| staged(dir)).sum::<usize>();
            // 缓存里的不是整份就是半截，没有别的
            for name in cached(&home) {
                left[usize::from(!name.ends_with(".part"))] += 1;
                let bytes = std::fs::read(home.cache().join(&name)).unwrap();
                let files = server.files.lock().unwrap();
                let ok = match name.strip_suffix(".part") {
                    None => *files[&name] == bytes,
                    Some(whole) => files[whole].starts_with(&bytes) || spoiled.contains(&name),
                };
                assert!(ok, "第 {round} 回（种子 {seed}）：缓存里的 {name} 接不下去了");
            }
            spoiled.retain(|name| home.cache().join(name).exists());
            for (i, pin) in pins.iter().enumerate() {
                if random.below(2) == 0 {
                    clear(i);
                }
                let part = part_of(&cache_path(&home, pin, &Words::default()).unwrap());
                if size_of(&part) > 0 && random.below(4) == 0 {
                    std::fs::write(&part, noise(random.next(), 1 + random.below(pin.size_bytes + 9) as usize)).unwrap();
                    spoiled.insert(part.file_name().unwrap().to_str().unwrap().to_string());
                }
            }
        }
        let resumed = server.requests().iter().filter(|r| r.1 > 0).count();
        println!(
            "{rounds} 回：做完 {done} 件，强行结束 {killed} 个；请求 {} 回，{resumed} 回从半截接；留下过半截 {} 份、整份 {} 份、解到一半的 {} 个",
            server.requests().len(),
            left[0],
            left[1],
            left[2]
        );
        // 最后都装一遍：做得成，谁的死活都不留下锁、不留下解到一半的
        (0..places.len()).for_each(clear);
        let all: Vec<_> = ["a", "b", "c", "addons"].map(|job| (job, start(&home, job, &told))).into();
        for (job, mut child) in all {
            let said = child.said();
            assert!(child.wait().unwrap().success(), "最后装 {job}（种子 {seed}）：{said}");
        }
        assert!(places.iter().all(|(made, to)| same(made, to)));
        assert_eq!(clean_cache(&home).unwrap().in_use, [""; 0]);
        assert!(cached(&home).is_empty());
        assert_eq!((staged(&home.runtimes()), staged(&home.components())), (0, 0));
    }

    /// 假的 curl：上回留下 `old` 字节，每一回往后接这么多，照给的退出码退，说用了这么多秒。
    /// 答最后的退出码、问了几回、下了多少、中间歇了几秒
    fn downloading(name: &str, old: usize, turns: &[(usize, i32, u64)]) -> (Option<i32>, usize, u64, u64) {
        use std::os::unix::process::ExitStatusExt as _;
        let part = std::env::temp_dir().join(format!("keainie-go-on-{name}-{}", std::process::id()));
        std::fs::write(&part, vec![0; old]).unwrap();
        let (mut asked, rested) = (0, std::cell::Cell::new(Duration::ZERO));
        let rest = |pause| rested.set(rested.get() + pause);
        let status = go_on(&part, rest, || {
            let (more, code, took) = turns[asked];
            asked += 1;
            File::options().append(true).open(&part)?.write_all(&vec![0; more])?;
            Ok((ExitStatus::from_raw(code << 8), Duration::from_secs(took)))
        });
        let size = size_of(&part);
        let _ = std::fs::remove_file(&part);
        (status.unwrap().code(), asked, size, rested.get().as_secs())
    }

    /// 停住了、断了的从断的地方接着下；再也不往前走的不许一直等：等着它的程序都开不了
    #[test]
    fn a_download_goes_on_while_it_moves_and_gives_up_when_it_does_not() {
        const MB: usize = 1 << 20;
        const M: u64 = MB as u64;
        assert_eq!(downloading("once", 0, &[(10, 0, 1)]), (Some(0), 1, 10, 0));
        let on = downloading("on", 0, &[(2 * MB, 28, 90), (0, 28, 30), (3 * MB, 56, 9), (0, 6, 0), (5, 0, 1)]);
        assert_eq!(on, (Some(0), 5, 5 * M + 5, 1 + 2 + 1 + 2));
        // 没网：几秒就说。对面忙几秒就好的等得到，一直忙的也不久等。上回留着半截的也一样
        for old in [0, 9 * MB] {
            assert_eq!(downloading("off", old, &[(0, 6, 0); 9]), (Some(6), 2, old as u64, 1));
            assert_eq!(downloading("full", old, &[(0, 22, 0); 9]), (Some(22), 4, old as u64, 7));
        }
        assert_eq!(downloading("busy", 0, &[(0, 22, 0), (0, 22, 0), (0, 22, 0), (7, 0, 1)]), (Some(0), 4, 7, 7));
        // 下到一半网断了半分钟又回来
        let back = [(2 * MB, 56, 9), (0, 7, 0), (0, 7, 0), (0, 7, 0), (0, 7, 0), (0, 7, 0), (MB, 0, 5)];
        assert_eq!(downloading("back", 0, &back), (Some(0), 7, 3 * M, 1 + 2 + 4 + 8 + 16 + 16));
        // 停住不回来的、一点点挤出来的，不许没完没了
        assert_eq!(downloading("silent", 0, &[(0, 28, 60); 9]), (Some(28), 1, 0, 0));
        assert_eq!(downloading("stalled", 0, &[(2 * MB, 28, 90), (0, 28, 60), (0, 28, 60)]), (Some(28), 2, 2 * M, 1));
        assert_eq!(downloading("drip", 0, &[(9, 28, 60); 9]), (Some(28), 1, 9, 0));
        // 不会从半截给的，从头再来
        let whole = [(2 * MB, 56, 9), (0, 33, 0), (2 * MB, 56, 40), (0, 33, 0), (2 * MB, 56, 40)];
        assert_eq!(downloading("whole", 0, &whole), (Some(56), 5, 2 * M, 1 + 2 + 4 + 8));
        assert_eq!(downloading("again", 0, &[(2 * MB, 56, 9), (0, 33, 0), (4 * MB, 0, 9)]), (Some(0), 3, 4 * M, 3));
        // 清掉的是上回的半截：这一趟下得比它短也算往前走了，断了照样接着
        let shorter = [(0, 33, 0), (2 * MB, 56, 90), (3 * MB, 0, 90)];
        assert_eq!(downloading("shorter", 9 * MB, &shorter), (Some(0), 3, 5 * M, 1 + 1));
    }

    /// 每一份包在缓存里靠文件名认，锁也跟着它：两样东西不能同名
    #[test]
    fn every_package_has_a_name_of_its_own() {
        let pins = crate::pins::PINS.iter().chain(crate::components::COMPONENTS);
        let names: Vec<_> =
            pins.chain(crate::addons::ADDONS.iter().map(|a| &a.pin)).map(|p| p.url.rsplit('/').next()).collect();
        assert_eq!(names.iter().collect::<HashSet<_>>().len(), names.len());
    }
}
