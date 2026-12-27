// SPDX-License-Identifier: LGPL-2.1-or-later
//! 运行时的 dll 自己带的注册脚本（ADR 0262）：底座的注册表一开始是空的，程序要的 COM 类（`HKCR\CLSID\{…}\InprocServer32`）、
//! 时区这些都没有，`CoCreateInstance` 答 80040154（类没登记）。运行时（Wine）的 dll 把登记自己的脚本放在 `WINE_REGISTRY` 类的资源里
//! （[`base_nt::registrar`] 的写法），Wine 建前缀时照「登记」跑一遍。底座照样跑，跑出来的键树摆成种子（[`base_nt::seed`]），
//! 接在注册表的根上，用到哪把键才展开哪把。
//!
//! - `%MODULE%` 是这个文件的 Windows 路径：运行时的 dll 文件夹挂成 `C:\windows\system32`（ADR 0164），所以是
//!   `C:\windows\system32\<文件名>`；`%SystemRoot%` 是 `C:\windows`。和 Wine 建前缀时给的两个变量一样。
//! - 文件按名字排好一个个来（ForceRemove 会删掉前面登记的，次序要固定）；只映射、不整个读（文件夹两百多 MB）。
//! - ADR 0320 的准备可以提前到拼包时（[`packed`]）。有随包的整份登记项，开新环境只补本机的差别。
//! - 没有时跑一遍要一百多毫秒（Rosetta 下量的：找文件 20、解析 23、建树 74），所以每个环境只跑一次，种子存成文件（[`seed`]），
//!   之后的进程只读这个文件。运行时的文件夹换了路径、里面哪个文件换了（名字、大小、修改时间）、用户换了就重跑。
//! - 有的 dll 登记的东西一部分是代码写的，不在脚本里（WIC 的解码器、DirectShow 的滤镜、验签名的几家），只跑脚本就缺：
//!   `IWICImagingFactory::CreateDecoderFromStream` 答 80070002，PNG 都打不开。运行时自己的 `share/wine/wine.inf` 写着要叫哪些 dll 的
//!   DllRegisterServer（[`base_nt::registrar::registers_itself`]），头一回跑时另开一个底座进程，用运行时的 regsvr32 真的叫一遍，它结束时
//!   把整个注册表摆成种子交回来（[`registered_for_real`]，二十几个 dll 一起 0.3 秒左右）。没跑成就先只用脚本的，没登记全的都记着，
//!   以后启动再试（[`worth_another`]）：不然头一回机器忙、卡过一次，这个环境里的 PNG 就一直打不开。
//! - windowscodecs.dll 自己登记的像素格式比真 Windows 少几十种，有它的先照真 Windows 的登记一遍（[`base_nt::wic`]），
//!   叫不成它登记自己的时候图片照样读写得了。
//! - 32 位的 dll（运行时里和 64 位那一批并排的 `i386-windows`，挂成 `C:\windows\syswow64`）也这样来一遍，落在 32 位程序看的那一边
//!   （[`base_nt::registry::view`]）。

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use base_nt::registrar;
use base_nt::registry::tree::Held;

pub(crate) mod packed;

pub(crate) fn packing() -> Option<PathBuf> {
    std::env::var_os(packed::PACK).map(PathBuf::from)
}

/// 运行时里 32 位那一套 dll 的文件夹：和 64 位的并排（`x86_64-windows` 旁边的 `i386-windows`）
pub(crate) fn narrow_folder(system: &Path) -> std::path::PathBuf {
    system.with_file_name("i386-windows")
}

/// 跑完的数：几个文件带脚本、几段脚本、几段没跑成（写法不认得、写注册表出错）
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Count {
    pub files: usize,
    pub scripts: usize,
    pub failed: usize,
    /// 没跑，拿的是运行时带着的（[`ready`]）：真登记时 dll 顺手在 C: 盘里建的文件夹，要照着建（反斜杠分段的）
    pub folders: Vec<String>,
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

// 安全：映射着的内存只读，一直到 Mapped 没了
unsafe impl Send for Mapped {}
unsafe impl Sync for Mapped {}

impl Drop for Mapped {
    fn drop(&mut self) {
        // 安全：new 里映射的那一段
        unsafe { libc::munmap(self.at, self.len) };
    }
}

/// 种子里不从运行时来的：当前用户的 SID 写成的字，和系统自带的登记项（[`base_nt::system_keys`]）
#[derive(Clone)]
pub struct Own<'a> {
    pub user: &'a str,
    /// 登记项是照什么摆的：缓存按它认，一样的不用再摆一遍
    pub print: String,
    pub keys: &'a dyn Fn() -> Vec<registrar::Step>,
    /// 几个环境共用的那一份认的（[`base_nt::system_keys::shared_print`]），和拿它来要换掉的几步
    pub shared: String,
    pub different: &'a dyn Fn() -> Vec<registrar::Step>,
}

/// 盘上那份种子映射着的样子：开门时不读进来，用到哪页读到哪页，几个进程共用同一份内存
struct Placed {
    file: Mapped,
    skip: usize,
}

impl AsRef<[u8]> for Placed {
    fn as_ref(&self) -> &[u8] {
        &self.file.bytes()[self.skip..]
    }
}

impl Own<'_> {
    /// 认缓存用的一行：用户，和登记项是照什么摆的（底座换了版本、电脑名换了就不一样）
    fn print(&self) -> String {
        format!("{} {}", self.user, self.print)
    }

    /// 缓存是谁的：运行时的指纹 `print`、登记项照什么摆的 `own`；底座自己写的那一份（图像组件）换了也要重跑
    fn identity(print: &str, own: &str) -> String {
        format!("{print}\n{own}\n{:016x}", base_nt::wic::FINGERPRINT)
    }

    /// 运行时带着的那一份是谁的
    fn shared_identity(&self, print: &str) -> String {
        Own::identity(print, &format!("{} {}", self.user, self.shared))
    }
}

/// 运行时带着的、备好了的种子放在哪：它自己的 `share/keainie/registry.seed`（[`prepare`] 写的）
fn ready_file(system: &Path) -> Option<std::path::PathBuf> {
    Some(system.ancestors().nth(3)?.join("share").join("keainie").join("registry.seed"))
}

/// 运行时带着备好的一份，就是这个运行时、这台机器、这个用户的：换掉电脑名、机器号，就是这个环境的。
/// 从头登记一遍要一两秒（开两个底座进程、叫几十个 dll），这样十几毫秒
fn ready(system: &Path, print: &str, own: &Own) -> Option<(Vec<u8>, Vec<String>)> {
    let file = ready_file(system)?;
    let kept = Kept::read(&file, &own.shared_identity(print)).filter(|kept| kept.tries == 0)?;
    let mut tree = registrar::Tree::from_seed(own.user, (*kept.seed).as_ref())?;
    tree.register(&(own.different)());
    let folders = std::fs::read_to_string(file.with_extension(FOLDERS)).ok()?.lines().map(str::to_string).collect();
    Some((tree.to_bytes(), folders))
}

/// 和运行时带着的种子放在一起：备的时候 C: 盘里有哪些文件夹，一行一个
const FOLDERS: &str = "folders";

/// `folder` 里的文件夹（不跟符号链接），从它算起、反斜杠分段的，上层在前
fn folders_in(folder: &Path) -> std::io::Result<Vec<String>> {
    let mut all = Vec::new();
    for entry in std::fs::read_dir(folder)? {
        let entry = entry?;
        // Windows 的名字都是 Unicode 的，这里的又都是底座自己建的
        let (true, Ok(name)) = (entry.file_type()?.is_dir(), entry.file_name().into_string()) else { continue };
        let inside = folders_in(&entry.path())?;
        all.push(name.clone());
        all.extend(inside.into_iter().map(|inside| format!("{name}\\{inside}")));
    }
    Ok(all)
}

/// 设了它的底座进程是 [`prepare`] 开的：登记全了，另存一份几个环境共用的到它写的那个文件；没存成的在标准错误里说为什么
const READY: &str = "KEAINIE_BASE_SEED_FOR_ALL";

/// 备的时候用的家：这个加进程号
const PREPARING: &str = "keainie-base-prepare-";

/// 备到一半被停掉的留下的（`folder` 里叫 `<before><进程号><after>` 的）收掉；那个进程还在的不动
fn sweep(folder: &Path, before: &str, after: &str) {
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let number = || name.to_str()?.strip_prefix(before)?.strip_suffix(after)?.parse::<libc::pid_t>().ok();
        // 安全：信号 0 只问在不在。别的用户的答 EPERM，也是在
        let gone = |pid: &libc::pid_t| *pid > 0 && unsafe { libc::kill(*pid, 0) } != 0 && errno() == Some(libc::ESRCH);
        if number().filter(gone).is_some() {
            let _ = std::fs::remove_dir_all(entry.path()).or_else(|_| std::fs::remove_file(entry.path()));
        }
    }
}

fn errno() -> Option<i32> {
    std::io::Error::last_os_error().raw_os_error()
}

/// `from` 放到 `to`：先抄到旁边、写到盘上再换名字，读的人只看得到原来的或者整份的，断电也是。写不下的什么都不留
fn put(from: &Path, to: &Path) -> std::io::Result<()> {
    let beside = to.with_extension(format!("{}.tmp", std::process::id()));
    let whole = std::fs::copy(from, &beside).and_then(|_| std::fs::File::open(&beside)?.sync_all());
    let moved = whole.and_then(|()| std::fs::rename(&beside, to));
    moved.inspect_err(|_| drop(std::fs::remove_file(&beside)))
}

/// 装好运行时、选用它的时候叫一次（`keainie-base --prepare`）：在用完就删的家里开一次最小的程序。登记项备一份随运行时放着；
/// 底座自己的库这一趟也由 Rosetta 翻好、留在系统的缓存里。不做也开得了，只是头一回打开软件、每次建环境要多等这一趟。
/// 半路被停掉、盘满了都一样当没备过，不留半份。没备成的答为什么（给人看的一句，开的那个进程说的也带上）
pub fn prepare(ntdll: &Path) -> Result<(), Box<dyn std::error::Error>> {
    prepare_in(ntdll, false)
}

/// 拼包也走真登记，另存一份不带这台机器信息的文件。不在拼包的机器上预热其他库。
pub(crate) fn prepare_in(ntdll: &Path, pack: bool) -> Result<(), Box<dyn std::error::Error>> {
    let to = ntdll.parent().and_then(ready_file).ok_or("ntdll.dll 不在运行时的文件夹里")?;
    let to = if pack { to.with_file_name("firstopen.bin") } else { to };
    if pack {
        let system = ntdll.parent().ok_or("找不到系统目录")?;
        for dir in [system.to_owned(), narrow_folder(system)] {
            if !dir.join("regsvr32.exe").is_file() || to_register(&dir).is_empty() {
                return Err(format!("没有登记程序或没有要登记的 dll：{}", dir.display()).into());
            }
        }
    }
    let beside = to.file_stem().map(|name| format!("{}.", name.to_string_lossy())).unwrap_or_default();
    to.parent().into_iter().for_each(|folder| sweep(folder, &beside, ".tmp"));
    sweep(&std::env::temp_dir(), PREPARING, "");
    let home = std::env::temp_dir().join(format!("{PREPARING}{}", std::process::id()));
    let made = home.join("seed");
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(&home)?;
    let mut command = std::process::Command::new(crate::shells::original()?);
    command.env_remove(packed::PACK).env_remove(READY);
    if pack {
        command.env(packed::PACK, &home);
    } else {
        command.env(READY, &made);
    }
    let ran = command
        .arg("--ntdll-start")
        .arg(ntdll)
        .args(["cmd", "/c", "exit"])
        .env("KEAINIE_BASE_HOME", &home)
        .env("KEAINIE_BASE_HEADLESS", "1")
        .env_remove("KEAINIE_BASE_STAGE")
        .env_remove("KEAINIE_BASE_FAKE_INPUT")
        .current_dir(&home)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .output();
    let placed = ran.map_err(Into::into).and_then(|ran| {
        let said = String::from_utf8_lossy(&ran.stderr);
        if !ran.status.success() {
            return Err(format!("试着开一次最小的程序没成（{}）：{}", ran.status, said.trim()).into());
        }
        if !made.is_file() {
            return Err(format!("登记项没备下来：{}", said.trim()).into());
        }
        to.parent().map_or(Ok(()), std::fs::create_dir_all)?;
        if pack {
            put(&made, &to)?;
            return Ok(());
        }
        let folders = home.join(FOLDERS);
        std::fs::write(&folders, folders_in(&home.join("drive_c"))?.join("\n"))?;
        // 种子最后放：有它就都有了
        put(&folders, &to.with_extension(FOLDERS))?;
        put(&made, &to)?;
        Ok(())
    });
    let _ = std::fs::remove_dir_all(&home);
    if placed.is_ok() && !pack {
        translate_later(ntdll);
    }
    placed
}

/// 运行时别的库在后台翻（十几秒，叫的人不等，自己先结束了也照样翻完）。没开成不要紧，用到时再翻
fn translate_later(ntdll: &Path) {
    use std::os::unix::process::CommandExt;
    use std::process::Stdio;
    let Ok(base) = crate::shells::original() else { return };
    let mut command = std::process::Command::new(base);
    command.arg("--translate").arg(ntdll).process_group(0);
    let _ = command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
}

/// `system` 文件夹（挂成 `C:\windows\system32` 的那个）里每个文件的注册脚本照「登记」跑成种子，
/// 先摆系统自带的（`own`）。没跑成的那几段数在 `failed` 里（`verbose` 时每段说一句）
pub fn build(system: &Path, own: &Own, verbose: bool) -> (Vec<u8>, Count) {
    let mut count = Count::default();
    let mut tree = registrar::Tree::new(own.user);
    tree.register(&(own.keys)());
    // 先 32 位的、后 64 位的：两边共用的键（文件类型的打开命令、ProgID）里最后写的留下，得是 `system32` 里的那份
    let both = [(narrow_folder(system), true), (system.to_path_buf(), false)];
    for (folder, low) in &both {
        run_scripts(&mut tree, folder, *low, &mut count, verbose);
    }
    for (folder, low) in both {
        if !folder.join("windowscodecs.dll").exists() {
            continue;
        }
        match base_nt::wic::steps() {
            Some(steps) if low => tree.register_low(&steps),
            Some(steps) => tree.register(&steps),
            None => count.failed += 1,
        }
    }
    (tree.to_bytes(), count)
}

/// `folder` 里每个文件的脚本跑进 `tree`；`low` 是 32 位的那一批
fn run_scripts(tree: &mut registrar::Tree, folder: &Path, low: bool, count: &mut Count, verbose: bool) {
    let Ok(entries) = std::fs::read_dir(folder) else { return };
    let mut names: Vec<std::ffi::OsString> = entries
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .map(|e| e.file_name())
        .collect();
    names.sort();
    for name in names {
        let Ok(file) = std::fs::File::open(folder.join(&name)) else { continue };
        let Some(map) = Mapped::new(&file) else { continue };
        let Ok(image) = base_pe::Image::parse(map.bytes()) else { continue };
        let Ok(scripts) = image.resources("WINE_REGISTRY") else { continue };
        if scripts.is_empty() {
            continue;
        }
        count.files += 1;
        let module = windows_path(&name.to_string_lossy(), low);
        let vars = [("MODULE", module.as_str()), ("SystemRoot", r"C:\windows")];
        for script in scripts {
            count.scripts += 1;
            match registrar::substitute(&String::from_utf8_lossy(script), &vars)
                .and_then(|text| registrar::parse(&text))
            {
                Ok(steps) if low => tree.register_low(&steps),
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
}

/// 设了它的底座进程是 [`registered_for_real`] 开的：种子自己跑脚本，正常结束时把注册表存到它写的那个文件
const SAVE: &str = "KEAINIE_BASE_SAVE_REGISTRY";
/// 它从这个文件里的种子接着登记（32 位的在 64 位的后面）；没有的自己跑脚本
const FROM: &str = "KEAINIE_BASE_REGISTER_FROM";
/// 登记最多等多久：平常不到一秒
const LONGEST: std::time::Duration = std::time::Duration::from_secs(20);
/// 没登记全的，头几回启动都再试；还不全就隔一阵才试一回：真卡死的 dll 一回要等 [`LONGEST`] 那么久
const TRIES: u32 = 3;
const AGAIN: std::time::Duration = std::time::Duration::from_secs(24 * 60 * 60);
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

/// 要叫的一个 dll：哪个文件夹里的、叫什么
#[derive(Debug, Clone, PartialEq, Eq)]
struct Dll {
    low: bool,
    name: String,
}

impl std::fmt::Display for Dll {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}{}", self.name, if self.low { "（32 位）" } else { "" })
    }
}

fn said_together(dlls: &[Dll]) -> String {
    dlls.iter().map(Dll::to_string).collect::<Vec<_>>().join("、")
}

/// 真的叫 dll 登记自己的结果。没有要叫的，三样都是空的
#[derive(Debug, Default, PartialEq, Eq)]
struct Registered {
    /// 登记完的种子。子进程没有自己正常结束的（被杀了、卡住了、崩了）没有
    seed: Option<Vec<u8>>,
    /// 没登记上、下回再叫也许就行的：装不进来、没轮到、子进程没正常结束
    missing: Vec<Dll>,
    /// 叫过了、自己答登记不成的，再叫也一样（现在的 winevulkan.dll 每次都是）
    refused: Vec<Dll>,
}

/// 交给 regsvr32 的名字：完整的 Windows 路径。只给文件名的话，它从自己所在的文件夹（Mac 上运行时的路径，在 Z: 上）装 dll，
/// dll 就把那个路径写进注册表；真 Windows 上都是 `C:\Windows\System32\…`
fn windows_path(name: &str, low: bool) -> String {
    format!(r"C:\windows\{}\{name}", if low { "syswow64" } else { "system32" })
}

/// 照 regsvr32 说的（`/s` 时每个 dll 在标准错误里说一行，固定是英文）分出没登记上的、自己答不成的。
/// 装不进来的（Failed to load）它当场就退出，后面的都没轮到
fn sort_out(dlls: Vec<Dll>, said: &str) -> (Vec<Dll>, Vec<Dll>) {
    let (mut missing, mut refused) = (Vec::new(), Vec::new());
    for dll in dlls {
        let quoted = format!("'{}'", windows_path(&dll.name, dll.low));
        let line = said.lines().find(|line| line.starts_with("regsvr32: ") && line.contains(&quoted));
        match line {
            Some(line) if line.starts_with("regsvr32: Successfully registered") => {}
            Some(line) if !line.starts_with("regsvr32: Failed to load") => refused.push(dll),
            _ => missing.push(dll),
        }
    }
    (missing, refused)
}

/// 两批 dll 都真的登记一遍（见文件头）：先 32 位的，64 位的接着它登记完的（共用的键里留下 64 位的，见 [`build`]）。
/// 都从 `from` 接着登记，哪一批没跑成，它那边就还是 `from` 里的样子。`only` 是上回没登记上的那些，只补它们
fn registered_for_real(system: &Path, scratch: &Path, from: &[u8], only: Option<&[Dll]>) -> Registered {
    let only = only.map(with_twins);
    crate::calls::stage::stamp("开始登记32位");
    let mut done = register_folder(system, true, from, only.as_deref(), scratch);
    crate::calls::stage::stamp("开始登记64位");
    let high = register_folder(system, false, done.seed.as_deref().unwrap_or(from), only.as_deref(), scratch);
    crate::calls::stage::stamp("登记完毕");
    done.seed = high.seed.or(done.seed);
    done.missing.extend(high.missing);
    done.refused.extend(high.refused);
    done
}

/// 补登记 32 位的一个，同名的 64 位的也跟着再来一遍：不然共用的键又成了 32 位的
fn with_twins(only: &[Dll]) -> Vec<Dll> {
    let mut all = only.to_vec();
    for dll in only.iter().filter(|dll| dll.low) {
        let twin = Dll { low: false, name: dll.name.clone() };
        if !all.contains(&twin) {
            all.push(twin);
        }
    }
    all
}

/// 这一批里要叫的：头一回都叫，补的时候只叫上回没登记上的（`only`，两批的混在一起）
fn to_call(names: Vec<String>, low: bool, only: Option<&[Dll]>) -> Vec<Dll> {
    let dlls = names.into_iter().map(|name| Dll { low, name });
    dlls.filter(|dll| only.is_none_or(|only| only.contains(dll))).collect()
}

/// 另开一个底座进程，叫 64 位或者 32 位（`low`）那个文件夹里那些 dll 的 DllRegisterServer
fn register_folder(system: &Path, low: bool, from: &[u8], only: Option<&[Dll]>, scratch: &Path) -> Registered {
    let folder = if low { narrow_folder(system) } else { system.to_path_buf() };
    let names = to_call(to_register(&folder), low, only);
    let regsvr32 = folder.join("regsvr32.exe");
    if names.is_empty() || !regsvr32.is_file() {
        return Registered::default();
    }
    let (log, start) = (scratch.with_extension("said"), scratch.with_extension("from"));
    // 以前同一个进程号留下的不能当成这回的
    for file in [scratch, &log, &start] {
        let _ = std::fs::remove_file(file);
    }
    if std::fs::write(&start, from).is_err() {
        return Registered { seed: None, missing: names, refused: Vec::new() };
    }
    let paths: Vec<String> = names.iter().map(|dll| windows_path(&dll.name, low)).collect();
    let seed = register_apart(&system.join("ntdll.dll"), &regsvr32, &paths, &start, scratch, &log);
    let seed = seed.inspect_err(|why| eprintln!("底座：登记运行时的 dll 没成：{why}")).ok();
    let said = std::fs::read(&log).unwrap_or_default();
    // 登记进程不用台子收键鼠，只把它自己的计数交回去。
    if std::env::var_os("KEAINIE_BASE_FIRSTOPEN").is_some() {
        for line in String::from_utf8_lossy(&said).lines().filter(|line| line.starts_with("开门计数 ")) {
            eprintln!("{line}");
        }
    }
    for file in [scratch, &log, &start] {
        let _ = std::fs::remove_file(file);
    }
    if seed.is_none() {
        return Registered { seed, missing: names, refused: Vec::new() };
    }
    let (missing, refused) = sort_out(names, &String::from_utf8_lossy(&said));
    Registered { seed, missing, refused }
}

/// [`registered_for_real`] 的子进程：种子从 `scratch` 交回来，说的话写进 `log`。没有自己正常结束的答为什么
fn register_apart(
    ntdll: &Path,
    regsvr32: &Path,
    paths: &[String],
    from: &Path,
    scratch: &Path,
    log: &Path,
) -> Result<Vec<u8>, String> {
    let nothing = std::process::Stdio::null;
    let said = |error: std::io::Error| error.to_string();
    let mut child = std::process::Command::new(crate::shells::original().map_err(said)?)
        .arg("--ntdll-start")
        .args([ntdll, regsvr32])
        .arg("/s")
        .args(paths)
        .env_remove(packed::PACK)
        .env(SAVE, scratch)
        .env(FROM, from)
        .env("KEAINIE_BASE_HEADLESS", "1")
        .env_remove("KEAINIE_BASE_STAGE")
        .env_remove("KEAINIE_BASE_VERBOSE")
        .stdin(nothing())
        .stdout(nothing())
        .stderr(std::fs::File::create(log).map_err(said)?)
        .spawn()
        .map_err(said)?;
    let start = std::time::Instant::now();
    let ended = loop {
        match child.try_wait() {
            Ok(None) if start.elapsed() <= LONGEST => std::thread::sleep(std::time::Duration::from_millis(5)),
            Ok(Some(status)) => break status,
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("{} 秒还没完，停掉了", LONGEST.as_secs()));
            }
        }
    };
    if ended.code().is_none() {
        return Err(ended.to_string());
    }
    let bytes = std::fs::read(scratch).map_err(|error| format!("{ended}，没有交回登记项（{error}）"))?;
    let whole = base_nt::seed::read(&bytes, 0).is_some_and(|root| !root.children.is_empty());
    whole.then_some(bytes).ok_or_else(|| format!("{ended}，交回来的登记项是空的"))
}

/// 种子文件开头：认得的格式。后面跟试过几次还没登记全（全了是 0，[`worth_another`]）、
/// 「是哪个运行时、哪个用户的」那段字、还没登记上的 dll（一行一个，32 位的前面有个 `*`），两段都是长度在前，再后面是种子
const MAGIC: &[u8; 8] = b"KNSEED07";

/// 盘上存着的、就是 `identity` 的那一份
struct Kept {
    tries: u32,
    missing: Vec<Dll>,
    seed: Held,
}

impl Kept {
    fn read(cache: &Path, identity: &str) -> Option<Kept> {
        // 换新的是换名字（[`seed_known`]），映射着的这个文件不会再变
        let file = Mapped::new(&std::fs::File::open(cache).ok()?)?;
        let (tries, rest) = file.bytes().strip_prefix(MAGIC)?.split_first_chunk::<4>()?;
        let rest = rest.strip_prefix(&(identity.len() as u32).to_le_bytes())?.strip_prefix(identity.as_bytes())?;
        let (length, rest) = rest.split_first_chunk::<4>()?;
        let (missing, seed) = rest.split_at_checked(u32::from_le_bytes(*length) as usize)?;
        let missing = std::str::from_utf8(missing).ok()?.lines().map(|line| match line.strip_prefix('*') {
            Some(name) => Dll { low: true, name: name.into() },
            None => Dll { low: false, name: line.into() },
        });
        let missing = missing.collect();
        let (tries, skip) = (u32::from_le_bytes(*tries), file.bytes().len() - seed.len());
        // 种子的头四个字节就是整棵树的长度，半份文件不能当成已经摆齐。
        if u32::from_le_bytes(*seed.first_chunk()?) as usize != seed.len() {
            return None;
        }
        Some(Kept { tries, missing, seed: Arc::new(Placed { file, skip }) })
    }
    fn file(tries: u32, identity: &str, missing: &[Dll], seed: &[u8]) -> Vec<u8> {
        let missing: String = missing.iter().map(|d| format!("{}{}\n", if d.low { "*" } else { "" }, d.name)).collect();
        let length = |text: &str| (text.len() as u32).to_le_bytes();
        let (one, two) = (length(identity), length(&missing));
        [MAGIC, &tries.to_le_bytes()[..], &one, identity.as_bytes(), &two, missing.as_bytes(), seed].concat()
    }
}

/// 存着的种子没登记全、试过 `tries` 次（不是 0），是 `age` 以前存的：这回启动再试不试
fn worth_another(tries: u32, age: std::time::Duration) -> bool {
    tries < TRIES || age >= AGAIN
}

/// 一份种子是谁的：运行时 dll 文件夹的完整路径、里面每个文件的指纹（这个函数答的这两行），再加一行用户（[`seed_known`]）。
/// 指纹是每个文件的名字、大小、修改时间（按名字排好）算出的 FNV-1a 64 位数：原地覆盖一个 dll（文件夹的修改时间不变）、
/// 加、删文件都对不上，种子重跑（顾问 2026-12-15：运行时换版本、补丁加了 dll 以后旧种子里的类和路径就不对了）。winsxs（[`crate::side_by_side`]）也按它认缓存，
/// 起动时只查一次（Rosetta 下七百多个文件约 2 毫秒），交给两边（[`seed_known`]）
pub(crate) fn fingerprint(system: &Path) -> Option<String> {
    let folder = std::fs::canonicalize(system).ok()?;
    let narrow = narrow_folder(&folder);
    // 两个文件夹一起查：每次开门都要等它
    let (files, low) = std::thread::scope(|scope| {
        let low = scope.spawn(|| files_of(&narrow));
        (files_of(&folder), low.join())
    });
    let files = files?;
    // ADR 0319。两批顺着读，不另申请地方把两张表拼成一张。
    let low = low.ok().flatten().unwrap_or_default();
    let wide = files.len();
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let mut eat = |bytes: &[u8]| {
        for &b in bytes {
            hash = (hash ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3);
        }
    };
    // ADR 0319。文件移到另一种位数、点名登记的 wine.inf 换了，也要重来。
    eat(&wide.to_le_bytes());
    if let Some(root) = folder.ancestors().nth(3) {
        if let Ok(meta) = std::fs::metadata(root.join("share/wine/wine.inf")) {
            eat(&meta.len().to_le_bytes());
            eat(&meta.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_nanos().to_le_bytes());
        }
    }
    for (name, size, modified) in files.iter().chain(&low) {
        eat(name);
        eat(&[0]);
        eat(&size.to_le_bytes());
        eat(&modified.to_le_bytes());
    }
    Some(format!("{}\n{} 个文件 {hash:016x}", folder.display(), wide + low.len()))
}

/// 一个文件的（名字、大小、修改时间，从 1970 年起的纳秒）
type FileStamp = (Vec<u8>, u64, u128);

/// 文件夹里每个普通文件（不跟符号链接，和 [`build`] 挑的一样）的戳，按名字排好
fn files_of(folder: &Path) -> Option<Vec<FileStamp>> {
    let mut files = bulk(folder).or_else(|| one_by_one(folder))?;
    files.sort_unstable();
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
    // getattrlistbulk(2) 允许分批取。常见的八百来项分几批拿，两边都不用留 128 KB。
    let mut buffer = vec![0u8; 16 * 1024];
    let mut files = Vec::with_capacity(896);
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

/// 拿种子：`cache` 存的是这个运行时、这个用户的就直接用；不是（或者没有、坏了、没登记全该再试了）就跑一遍（[`build`]）再存。
/// 第二个是跑了的话跑出来的数。存不下只是下次再跑，照样答种子
pub fn seed(system: &Path, own: &Own, cache: &Path, verbose: bool) -> (Held, Option<Count>) {
    seed_known(system, fingerprint(system).as_deref(), own, cache, verbose)
}

/// 和 [`seed`] 一样，指纹（[`fingerprint`]）已经查过了
pub fn seed_known(system: &Path, print: Option<&str>, own: &Own, cache: &Path, verbose: bool) -> (Held, Option<Count>) {
    let Ok(done) = seed_and_place(system, print, own, cache, verbose, |_| Ok::<_, std::convert::Infallible>(()));
    done
}

/// 和 [`seed`] 一样，已经查过指纹。登记着的文件夹要先建好再发布种子，
/// 否则另一个进程（或半路断电再开）会把还没摆齐的盘当成用过的。
pub(crate) fn seed_and_place<E>(
    system: &Path,
    print: Option<&str>,
    own: &Own,
    cache: &Path,
    verbose: bool,
    place: impl FnOnce(&[String]) -> Result<(), E>,
) -> Result<(Held, Option<Count>), E> {
    let scratch = cache.with_extension(format!("{}.registered", std::process::id()));
    let register = |from: &[u8], only: Option<&[Dll]>| registered_for_real(system, &scratch, from, only);
    let (seed, count, save) = pending(system, print, own, cache, verbose, register);
    if let Some(count) = &count {
        place(&count.folders)?;
    }
    if let Some(bytes) = save {
        keep_at(cache, &bytes, verbose);
    }
    Ok((seed, count))
}

/// 交给登记那个进程的种子。读不到、不是种子的（盘满了只写了一半）答 None，它自己跑脚本，不拿坏的接着登记
fn seed_in(file: &Path) -> Option<Vec<u8>> {
    std::fs::read(file).ok().filter(|bytes| base_nt::seed::read(bytes, 0).is_some())
}

/// [`seed_known`] 的本体：`register` 是真的登记一遍的办法（从哪个种子接着、只补哪些，见 [`registered_for_real`]）
fn pending(
    system: &Path,
    print: Option<&str>,
    own: &Own,
    cache: &Path,
    verbose: bool,
    register: impl FnOnce(&[u8], Option<&[Dll]>) -> Registered,
) -> (Held, Option<Count>, Option<Vec<u8>>) {
    if is_registering() {
        if let Some(from) = std::env::var_os(FROM).and_then(|from| seed_in(Path::new(&from))) {
            return (Arc::new(from), None, None);
        }
        let (bytes, count) = build(system, own, verbose);
        return (Arc::new(bytes), Some(count), None);
    }
    if let (Some(home), Some(print)) = (packing(), print) {
        // 只记登记本身新建的文件夹，别把拼包机装的附件带过去。
        let c = home.join("drive_c");
        let before = folders_in(&c);
        let neutral = Own { keys: &packed::blank, ..own.clone() };
        let (scripts, count) = build(system, &neutral, true);
        let done = register(&scripts, None);
        let bytes = done.seed.unwrap_or(scripts);
        let save = || {
            let before = before?;
            let mut added = folders_in(&c)?;
            added.retain(|name| !before.contains(name));
            packed::save(&home, print, own.user, &added, &bytes)
        };
        if count.failed == 0 && done.missing.is_empty() {
            if let Err(error) = save() {
                eprintln!("底座：拼包的登记项没存下：{error}");
            }
        } else {
            eprintln!("底座：脚本失败 {} 段，没登记上：{}", count.failed, said_together(&done.missing));
        }
        return (Arc::new(bytes), Some(count), None);
    }
    let for_all = std::env::var_os(READY);
    let verbose = verbose || for_all.is_some();
    if verbose && print.is_none() {
        eprintln!("底座：运行时的 dll 文件夹读不全，登记项存不下来：{}", system.display());
    }
    let identity = print.map(|print| Own::identity(print, &own.print()));
    let kept = identity.as_deref().and_then(|identity| Kept::read(cache, identity));
    let age = || std::fs::metadata(cache).and_then(|m| m.modified()).ok()?.elapsed().ok();
    let kept = match kept {
        // 程序自己开的子进程用现成的，不再试：开一次程序只等一回
        Some(kept)
            if kept.tries == 0 || crate::child::is_child() || !worth_another(kept.tries, age().unwrap_or_default()) =>
        {
            return (kept.seed, None, None);
        }
        kept => kept,
    };
    if let (None, Some(print), Some(identity)) = (&kept, print, &identity) {
        if let Some((bytes, folders)) = packed::read(system, print).and_then(|pack| pack.local(own)) {
            if verbose {
                eprintln!("底座：用拼包时登记的种子");
            }
            if let Some(to) = &for_all {
                keep_at(Path::new(to), &Kept::file(0, &own.shared_identity(print), &[], &bytes), verbose);
            }
            let save = Kept::file(0, identity, &[], &bytes);
            return (Arc::new(bytes), Some(Count { folders, ..Count::default() }), Some(save));
        }
        if let Some((bytes, folders)) = ready(system, print, own) {
            // 早就备过了：备的还是那一份
            if let (Some(to), Some(from)) = (&for_all, ready_file(system)) {
                if let Err(error) = put(&from, Path::new(to)) {
                    eprintln!("底座：备好的登记项抄不出来（{}）：{error}", from.display());
                }
            }
            let save = Kept::file(0, identity, &[], &bytes);
            return (Arc::new(bytes), Some(Count { folders, ..Count::default() }), Some(save));
        }
    }
    // 上回没登记全的接着它补：重来一遍的话，这回哪个没登记上，上回登记上了的也没了
    let (before, tried, only, count): (Held, _, _, _) = match kept {
        Some(kept) => (kept.seed, kept.tries, Some(kept.missing), Count::default()),
        None => {
            let (scripts, count) = build(system, own, verbose);
            (Arc::new(scripts), 0, None, count)
        }
    };
    let done = register((*before).as_ref(), only.as_deref());
    let mut tries = 0;
    if !done.missing.is_empty() {
        // 同时开着的别的程序可能登记全了：用它的，不拿没登记全的盖掉
        let whole = identity.as_deref().and_then(|identity| Kept::read(cache, identity)).filter(|kept| kept.tries == 0);
        if let Some(whole) = whole {
            return (whole.seed, Some(count), None);
        }
        tries = tried.saturating_add(1);
        eprintln!(
            "底座：运行时的 {} 个 dll 没登记上，它们的 COM 类（比如解 PNG 的）这回用不了，{}：{}",
            done.missing.len(),
            if tries < TRIES { "下次启动再试" } else { "过一天再试" },
            said_together(&done.missing)
        );
    }
    if verbose && !done.refused.is_empty() {
        eprintln!("底座：这几个 dll 自己答登记不成：{}", said_together(&done.refused));
    }
    let bytes: Held = done.seed.map_or(before, |registered| Arc::new(registered));
    let save = identity.map(|id| Kept::file(tries, &id, &done.missing, (*bytes).as_ref()));
    if let (0, Some(print), Some(to)) = (tries, print, for_all) {
        keep_at(Path::new(&to), &Kept::file(0, &own.shared_identity(print), &[], (*bytes).as_ref()), verbose);
    }
    (bytes, Some(count), save)
}

/// 先写到旁边再换名字：几个进程一起写也不会读到写了一半的
fn keep_at(at: &Path, file: &[u8], verbose: bool) {
    let temporary = at.with_extension(format!("{}.tmp", std::process::id()));
    let saved = std::fs::write(&temporary, file)
        .and_then(|()| std::fs::File::open(&temporary)?.sync_all())
        .and_then(|()| std::fs::rename(&temporary, at));
    if let Err(e) = saved {
        let _ = std::fs::remove_file(&temporary);
        if verbose {
            eprintln!("底座：注册表的种子没存下（{}）：{e}", at.display());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use base_nt::registry::Registry;

    /// 半路没建好目录的那次，不能留下「下回不必建」的种子。
    #[test]
    fn publish_after_folders() -> std::io::Result<()> {
        let root = folder("publish");
        let cache = root.join("seed");
        let system = root.join("system32");
        std::fs::create_dir(&system)?;
        let own = of("S-1-5-21-1");
        let failed = seed_and_place(&system, Some("a"), &own, &cache, false, |_| Err(()));
        assert!(failed.is_err() && !cache.exists());
        seed_and_place(&system, Some("a"), &own, &cache, false, |_| Ok::<_, std::io::Error>(()))?;
        let mut bytes = std::fs::read(&cache)?;
        bytes.pop();
        std::fs::write(&cache, bytes)?;
        let repaired = seed_and_place(&system, Some("a"), &own, &cache, false, |_| Ok::<_, std::io::Error>(()))?;
        assert!(repaired.1.is_some());
        std::fs::remove_dir_all(root)
    }

    fn seed_with(
        system: &Path,
        print: Option<&str>,
        own: &Own,
        cache: &Path,
        verbose: bool,
        register: impl FnOnce(&[u8], Option<&[Dll]>) -> Registered,
    ) -> (Held, Option<Count>) {
        let (seed, count, save) = pending(system, print, own, cache, verbose, register);
        if let Some(bytes) = save {
            keep_at(cache, &bytes, verbose);
        }
        (seed, count)
    }

    /// 假装登记的那一步：从哪份种子接着、只补哪几个
    type Register<'a> = dyn Fn(&[u8], Option<&[Dll]>) -> Registered + 'a;

    fn high(name: &str) -> Dll {
        Dll { low: false, name: name.into() }
    }

    /// 盘上记着还差哪些：32 位的和 64 位的同名也分得开
    #[test]
    fn what_is_missing_is_kept_with_the_seed() {
        let folder = folder("missing");
        let missing = [high("a.dll"), Dll { low: true, name: "a.dll".into() }];
        std::fs::write(folder.join("seed"), Kept::file(2, "这个\n运行时", &missing, HALF)).unwrap();
        let kept = Kept::read(&folder.join("seed"), "这个\n运行时").unwrap();
        assert_eq!((kept.tries, &kept.missing[..], (*kept.seed).as_ref()), (2, &missing[..], HALF));
        assert!(Kept::read(&folder.join("seed"), "别的运行时").is_none());
        assert_eq!(said_together(&missing), "a.dll、a.dll（32 位）");
        std::fs::remove_dir_all(&folder).unwrap();
    }

    /// 补 32 位的一个时，同名的 64 位的跟在后面再来一遍，已经在单子上的不重复
    #[test]
    fn a_32_bit_dll_brings_its_twin() {
        let low = |name: &str| Dll { low: true, name: name.into() };
        let all = with_twins(&[high("a.dll"), low("a.dll"), low("b.dll")]);
        assert_eq!(all, [high("a.dll"), low("a.dll"), low("b.dll"), high("b.dll")]);
    }

    /// 头一回两批都叫；补的时候只叫单子上的，32 位的和 64 位的各看各的
    #[test]
    fn only_what_is_missing_is_called_again() {
        let low = |name: &str| Dll { low: true, name: name.into() };
        let names = || ["a.dll", "b.dll", "c.dll"].map(String::from).to_vec();
        assert_eq!(to_call(names(), false, None), ["a.dll", "b.dll", "c.dll"].map(high));
        assert_eq!(to_call(names(), true, None), ["a.dll", "b.dll", "c.dll"].map(low));
        let only = [low("b.dll"), high("c.dll"), high("gone.dll")];
        assert_eq!(to_call(names(), true, Some(&only)), [low("b.dll")]);
        assert_eq!(to_call(names(), false, Some(&only)), [high("c.dll")]);
        assert_eq!(to_call(names(), false, Some(&[])), []);
    }

    /// 登记的那个进程接着的种子要读得懂：没有的、写了一半的、空文件不算
    #[test]
    fn registration_starts_from_a_seed_that_can_be_read() {
        let folder = folder("from");
        let file = folder.join("seed");
        assert_eq!(seed_in(&file), None);
        let whole = build(&folder, &of("S-1-5-21-1"), false).0;
        std::fs::write(&file, &whole).unwrap();
        assert_eq!(seed_in(&file).as_deref(), Some(&whole[..]));
        for broken in [&b""[..], b"KNSEED07", &whole[..whole.len() / 2]] {
            std::fs::write(&file, broken).unwrap();
            assert_eq!(seed_in(&file), None, "{} 字节", broken.len());
        }
        std::fs::remove_dir_all(&folder).unwrap();
    }

    // ADR 0330。单独量开门里不启动别的进程的三段，不能当整次开门。
    #[cfg(target_arch = "x86_64")]
    #[test]
    #[ignore = "手动给 KEAINIE_BASE_RT，见 docs/research/conwin.md"]
    fn conwin_setup() -> std::io::Result<()> {
        use std::time::Instant;
        let Some(rt) = std::env::var_os("KEAINIE_BASE_RT") else { return Ok(()) };
        let system = Path::new(&rt).join("lib/wine/x86_64-windows");
        let scratch = std::env::temp_dir().join(format!("conwin-setup-{}", std::process::id()));
        std::fs::create_dir(&scratch)?;
        let own = of("S-1-5-21-1");
        for _ in 0..3 {
            let start = Instant::now();
            let print = fingerprint(&system).ok_or(std::io::ErrorKind::NotFound)?;
            let files = start.elapsed();
            let start = Instant::now();
            crate::side_by_side::folder(&system, &print, &scratch, false).ok_or(std::io::ErrorKind::NotFound)?;
            let manifests = start.elapsed();
            let start = Instant::now();
            let (seed, _) = build(&system, &own, false);
            let scripts = start.elapsed();
            eprintln!("指纹 {files:?} 组件清单 {manifests:?} 注册脚本 {scripts:?} 种子 {} B", seed.len());
        }
        eprintln!(
            "待登记 32 位 {} 个，64 位 {} 个",
            to_register(&narrow_folder(&system)).len(),
            to_register(&system).len()
        );
        std::fs::remove_dir_all(scratch)
    }

    fn of(user: &str) -> Own<'_> {
        Own { user, print: String::new(), keys: &Vec::new, shared: String::new(), different: &Vec::new }
    }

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
        let (bytes, count) = build(&folder, &of("S-1-5-21-1"), false);
        assert_eq!(count, Count::default());
        assert!(Registry::new("S-1-5-21-1").attach_seed(std::sync::Arc::new(bytes), 0), "空的种子也能接");
        assert_eq!(build(&folder.join("missing"), &of("S-1-5-21-1"), false).1, Count::default());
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
        assert_eq!(
            registered_for_real(&system, &root.join("scratch"), b"", None),
            Registered::default(),
            "没有 regsvr32"
        );
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 运行时带着备好的一份：不登记，换掉这个环境自己的就用；不是这个用户、这台机器的，没登记全的，不用
    #[test]
    fn a_new_environment_takes_what_the_runtime_brings() {
        let root = folder("ready");
        let system = root.join("lib").join("wine").join("x86_64-windows");
        std::fs::create_dir_all(&system).unwrap();
        let named = |name: &str| registrar::Step::Value {
            root: registrar::Root::LocalMachine,
            path: vec!["SYSTEM".into()],
            name: "ComputerName".into(),
            data: registrar::Data::Text(name.into()),
        };
        let theirs = {
            let mut tree = registrar::Tree::new("S-1-5-21-1");
            tree.register(&[named("THEIRS")]);
            tree.to_bytes()
        };
        let one = || vec![named("OURS")];
        let own = |user, shared: &str| Own { shared: shared.into(), different: &one, ..of(user) };
        let file = ready_file(&system).unwrap();
        assert_eq!(file, root.join("share/keainie/registry.seed"));
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        let put = |tries, missing: &[Dll]| {
            let identity = own("S-1-5-21-1", "这台").shared_identity("运行时");
            std::fs::write(&file, Kept::file(tries, &identity, missing, &theirs)).unwrap();
        };
        let took = |own: &Own, name: &str| {
            let asked = std::cell::Cell::new(false);
            let cache = root.join(name);
            let register = |_: &[u8], _: Option<&[Dll]>| {
                asked.set(true);
                Registered::default()
            };
            let (bytes, built) = seed_with(&system, Some("运行时"), own, &cache, false, register);
            let folders = built.expect("头一回都要说建好了，文件夹才跟着建").folders;
            assert_eq!(folders.is_empty(), asked.get(), "带着的那份连着文件夹");
            let registry = Registry::new(own.user);
            assert!(registry.attach_seed(bytes, 0));
            let wide = |s: &str| s.encode_utf16().collect::<Vec<u16>>();
            let key = registry.open(None, &wide(r"\Registry\Machine\System"), 0).ok();
            // 存下来了：第二回直接读
            assert!(seed_with(&system, Some("运行时"), own, &cache, false, register).1.is_none());
            (asked.get(), key.and_then(|key| key.text(&wide("ComputerName"))))
        };
        put(0, &[]);
        assert_eq!(took(&own("S-1-5-21-1", "这台"), "z"), (true, None), "没有文件夹的单子：没备完");
        for made in ["drive/Users/我/Links", "drive/Windows"] {
            std::fs::create_dir_all(root.join(made)).unwrap();
        }
        std::fs::write(root.join("drive/a.txt"), b"").unwrap();
        let mut folders = folders_in(&root.join("drive")).unwrap();
        std::fs::write(file.with_extension(FOLDERS), folders.join("\n")).unwrap();
        folders.sort();
        assert_eq!(folders, ["Users", r"Users\我", r"Users\我\Links", "Windows"]);
        assert_eq!(took(&own("S-1-5-21-1", "这台"), "a"), (false, Some("OURS".into())));
        assert_eq!(took(&own("S-1-5-21-2", "这台"), "b"), (true, None), "别的用户的");
        assert_eq!(took(&own("S-1-5-21-1", "那台"), "c"), (true, None), "别的机器的");
        put(1, &[high("a.dll")]);
        assert_eq!(took(&own("S-1-5-21-1", "这台"), "d"), (true, None), "没登记全的");
        // 半份的：断在哪儿都认得出，不会拿少了一截的登记项去建环境
        put(0, &[]);
        let whole = std::fs::read(&file).unwrap();
        let ours = own("S-1-5-21-1", "这台");
        assert!(ready(&system, "运行时", &ours).is_some());
        for end in 0..whole.len() {
            std::fs::write(&file, &whole[..end]).unwrap();
            assert!(ready(&system, "运行时", &ours).is_none(), "只有前 {end} 字节");
        }
        std::fs::write(&file, b"KNSEED07broken").unwrap();
        assert_eq!(took(&own("S-1-5-21-1", "这台"), "e"), (true, None), "坏的");
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 备到一半被停掉的留下的，下回收掉；正在备的、不是自己的不动
    #[test]
    fn what_a_stopped_preparation_left_is_removed() {
        let root = folder("sweep");
        let mut other = std::process::Command::new("/bin/sleep").arg("60").spawn().unwrap();
        let mut gone = std::process::Command::new("/usr/bin/true").spawn().unwrap();
        gone.wait().unwrap();
        let [busy, gone] = [other.id(), gone.id()];
        std::fs::create_dir_all(root.join(format!("{PREPARING}{gone}/drive_c"))).unwrap();
        std::fs::create_dir_all(root.join(format!("{PREPARING}{busy}"))).unwrap();
        let files = [
            format!("registry.{gone}.tmp"),
            format!("registry.{busy}.tmp"),
            "registry.seed".into(),
            "registry.a.tmp".into(),
        ];
        files.iter().for_each(|name| std::fs::write(root.join(name), b"").unwrap());
        sweep(&root, PREPARING, "");
        sweep(&root, "registry.", ".tmp");
        let mut left: Vec<_> =
            std::fs::read_dir(&root).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        left.sort();
        let mut kept = [format!("{PREPARING}{busy}"), files[1].clone(), files[2].clone(), files[3].clone()];
        kept.sort();
        assert_eq!(left, kept);
        other.kill().unwrap();
        other.wait().unwrap();
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 放不下的：原来的那份不动，旁边也不留
    #[test]
    fn a_seed_that_cannot_be_placed_leaves_the_old_one() {
        let root = folder("put");
        let (from, to) = (root.join("made"), root.join("registry.seed"));
        std::fs::write(&from, b"new").unwrap();
        std::fs::write(&to, b"old").unwrap();
        assert!(put(&root.join("none"), &to).is_err());
        assert_eq!(std::fs::read(&to).unwrap(), b"old");
        put(&from, &to).unwrap();
        assert_eq!(std::fs::read(&to).unwrap(), b"new");
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), 2);
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 第一次跑、存下；第二次直接读；用户换了、文件坏了重跑
    #[test]
    fn the_seed_is_kept_per_runtime_and_user() {
        let folder = folder("cache");
        let system = folder.join("system32");
        std::fs::create_dir_all(&system).unwrap();
        let cache = folder.join("seed");
        let (first, built) = seed(&system, &of("S-1-5-21-1"), &cache, false);
        assert!(built.is_some(), "第一次要跑");
        let (again, built) = seed(&system, &of("S-1-5-21-1"), &cache, false);
        assert!(built.is_none(), "第二次直接读");
        assert_eq!((*first).as_ref(), (*again).as_ref());
        assert!(seed(&system, &of("S-1-5-21-2"), &cache, false).1.is_some(), "用户换了重跑");
        std::fs::write(&cache, b"KNSEED07broken").unwrap();
        assert!(seed(&system, &of("S-1-5-21-2"), &cache, false).1.is_some(), "坏了重跑");
        assert!(seed(&system, &of("S-1-5-21-2"), &cache, false).1.is_none());
        // 系统自带的登记项变了（底座换了版本、电脑名换了）也重跑，摆进去的读得到
        let key = registrar::Step::Value {
            root: registrar::Root::LocalMachine,
            path: vec!["SYSTEM".into()],
            name: "ComputerName".into(),
            data: registrar::Data::Text("DESKTOP-1".into()),
        };
        let own = Own { print: "DESKTOP-1".into(), keys: &|| vec![key.clone()], ..of("S-1-5-21-2") };
        let (with, built) = seed(&system, &own, &cache, false);
        assert!(built.is_some() && seed(&system, &own, &cache, false).1.is_none());
        let registry = Registry::new("S-1-5-21-2");
        assert!(registry.attach_seed(with, 0));
        let wide = |s: &str| s.encode_utf16().collect::<Vec<u16>>();
        let key = registry.open(None, &wide(r"\Registry\Machine\System"), 0).unwrap();
        assert_eq!(key.text(&wide("computername")).as_deref(), Some("DESKTOP-1"));
        std::fs::remove_dir_all(&folder).unwrap();
    }

    /// 每个 dll 都要有交代：说登记好了的、自己答不成的算；装不进来的、没轮到的不算。头一样是真的 regsvr32 说的
    #[test]
    fn every_dll_has_to_be_accounted_for() {
        let names = || ["shell32.dll", "cryptdlg.dll", "winevulkan.dll", "l3codecx.ax"].map(high).to_vec();
        let said = "regsvr32: Successfully registered DLL 'C:\\windows\\system32\\shell32.dll'\r\n\
                    底座：不装 unix 库 /x/winegstreamer.so\n\
                    regsvr32: Successfully registered DLL 'C:\\windows\\system32\\cryptdlg.dll'\n\
                    regsvr32: Failed to register DLL 'C:\\windows\\system32\\winevulkan.dll'\n\
                    regsvr32: 'DllRegisterServer' not implemented in DLL 'C:\\windows\\system32\\l3codecx.ax'\n";
        let refused = ["winevulkan.dll", "l3codecx.ax"].map(high).to_vec();
        assert_eq!(sort_out(names(), said), (Vec::new(), refused));
        // 装不进 cryptdlg.dll，regsvr32 当场退出
        let said = "regsvr32: Successfully registered DLL 'C:\\windows\\system32\\shell32.dll'\n\
                    regsvr32: Failed to load DLL 'C:\\windows\\system32\\cryptdlg.dll'\n";
        assert_eq!(sort_out(names(), said), (names()[1..].to_vec(), Vec::new()));
        assert_eq!(sort_out(names(), ""), (names(), Vec::new()));
        // 32 位的写在 syswow64 里，说的是它自己那一行；64 位的不算它的
        let low = |name: &str| Dll { low: true, name: name.into() };
        assert_eq!(windows_path("a.dll", true), r"C:\windows\syswow64\a.dll");
        assert_eq!(windows_path("a.dll", false), r"C:\windows\system32\a.dll");
        let said = "regsvr32: Successfully registered DLL 'C:\\windows\\syswow64\\a.dll'\n\
                    regsvr32: Successfully registered DLL 'C:\\windows\\system32\\b.dll'\n";
        let dlls = vec![low("a.dll"), high("a.dll"), low("b.dll"), high("b.dll")];
        assert_eq!(sort_out(dlls, said), (vec![high("a.dll"), low("b.dll")], Vec::new()));
    }

    // 假登记的返回值也要有正确的长度。
    const WHOLE: &[u8] = b"\x09\0\0\0whole";
    const HALF: &[u8] = b"\x08\0\0\0half";

    /// 没登记全的种子这回照用，下次启动再试；以前当成好的一直用下去，那些 COM 类再也没有了
    #[test]
    fn an_incomplete_registration_is_tried_again() {
        let folder = folder("again");
        let system = folder.join("system32");
        std::fs::create_dir_all(&system).unwrap();
        let cache = folder.join("seed");
        let user = "S-1-5-21-1";
        let print = fingerprint(&system);
        let start = |register: &Register<'_>| {
            let (seed, built) = seed_with(&system, print.as_deref(), &of(user), &cache, false, register);
            ((*seed).as_ref().to_vec(), built.is_some())
        };
        let not_again = |_: &[u8], _: Option<&[Dll]>| -> Registered { panic!("不该再登记") };
        let registered = |seed: &[u8], missing: &[&str]| Registered {
            seed: (!seed.is_empty()).then(|| seed.to_vec()),
            missing: missing.iter().map(|name| high(name)).collect(),
            refused: vec![high("winevulkan.dll")],
        };
        let scripts = build(&system, &of(user), false).0;
        // 没跑成（被杀、卡住）：只有脚本的；只跑了一半：用那一半的；又没跑成：还用那一半的
        // 每回都接着上回的，只补上回没登记上的
        let both = [high("a.dll"), high("b.dll")];
        assert_eq!(
            start(&|from, only| {
                assert_eq!((from, only), (&scripts[..], None));
                registered(b"", &["a.dll", "b.dll"])
            }),
            (scripts.clone(), true)
        );
        assert_eq!(
            start(&|from, only| {
                assert_eq!((from, only), (&scripts[..], Some(&both[..])));
                registered(HALF, &["b.dll"])
            }),
            (HALF.to_vec(), true)
        );
        assert_eq!(
            start(&|from, only| {
                assert_eq!((from, only), (HALF, Some(&both[1..])));
                registered(b"", &["b.dll"])
            }),
            (HALF.to_vec(), true)
        );
        // 试够了就先不试，过一天再试一回；还不成，再过一天
        assert_eq!(start(&not_again), (HALF.to_vec(), false));
        let a_day_ago = std::time::SystemTime::now() - AGAIN;
        let age = || std::fs::File::options().append(true).open(&cache).unwrap().set_modified(a_day_ago).unwrap();
        age();
        assert_eq!(start(&|_, _| registered(b"", &["b.dll"])), (HALF.to_vec(), true));
        assert_eq!(start(&not_again), (HALF.to_vec(), false));
        // 全了就一直用，多久都不再跑；自己答不成的不算没登记全
        age();
        assert_eq!(start(&|_, _| registered(WHOLE, &[])), (WHOLE.to_vec(), true));
        age();
        assert_eq!(start(&not_again), (WHOLE.to_vec(), false));
        std::fs::remove_dir_all(&folder).unwrap();
    }

    /// 两个程序一起开、都在登记：没登记全的那个不把登记全了的盖掉
    #[test]
    fn a_failure_does_not_replace_a_whole_seed() {
        let folder = folder("race");
        let (system, cache) = (folder.join("system32"), folder.join("seed"));
        std::fs::create_dir_all(&system).unwrap();
        let print = fingerprint(&system);
        let start = |register: &Register<'_>| {
            let seed = seed_with(&system, print.as_deref(), &of("S-1-5-21-1"), &cache, false, register).0;
            (*seed).as_ref().to_vec()
        };
        let whole = |_: &[u8], _: Option<&[Dll]>| Registered { seed: Some(WHOLE.to_vec()), ..Registered::default() };
        let seed = start(&|_, _| {
            start(&whole);
            Registered { seed: None, missing: vec![high("a.dll")], refused: Vec::new() }
        });
        assert_eq!(seed, WHOLE);
        assert_eq!(start(&|_, _| panic!("不该再登记")), WHOLE);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    /// 有 windowscodecs.dll 的才登记图像组件：PNG 解码器查得到
    #[test]
    fn image_components_come_with_windowscodecs() {
        let folder = folder("wic");
        assert_eq!(build(&folder, &of("S-1-5-21-1"), false).0, registrar::Tree::new("S-1-5-21-1").to_bytes());
        std::fs::write(folder.join("windowscodecs.dll"), b"x").unwrap();
        let (bytes, count) = build(&folder, &of("S-1-5-21-1"), false);
        assert_eq!(count, Count::default());
        let png: Vec<u8> = "{389EA17B-5078-4CDE-B6EF-25C15175C751}".encode_utf16().flat_map(u16::to_le_bytes).collect();
        let text =
            |b: &[u8]| b.windows(png.len()).any(|w| w == png) || String::from_utf8_lossy(b).contains("{389EA17B-");
        assert!(text(&bytes));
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
        assert!(seed(&system, &of(user), &cache, false).1.is_some());
        assert!(seed(&system, &of(user), &cache, false).1.is_none());
        let before = std::fs::metadata(&system).unwrap().modified().unwrap();
        // 原地覆盖：同一个文件写别的内容
        std::fs::write(system.join("a.dll"), b"two, longer").unwrap();
        assert_eq!(std::fs::metadata(&system).unwrap().modified().unwrap(), before, "文件夹的修改时间没变");
        assert!(seed(&system, &of(user), &cache, false).1.is_some(), "原地覆盖要重跑");
        assert!(seed(&system, &of(user), &cache, false).1.is_none());
        std::fs::write(system.join("b.dll"), b"new").unwrap();
        assert!(seed(&system, &of(user), &cache, false).1.is_some(), "加了文件要重跑");
        std::fs::remove_file(system.join("b.dll")).unwrap();
        assert!(seed(&system, &of(user), &cache, false).1.is_some(), "删了文件要重跑");
        // 并排的 32 位那一批也算：加文件夹、原地覆盖
        let low = narrow_folder(&system);
        std::fs::create_dir_all(&low).unwrap();
        std::fs::write(low.join("a.dll"), b"one").unwrap();
        assert!(seed(&system, &of(user), &cache, false).1.is_some(), "有了 32 位的要重跑");
        assert!(seed(&system, &of(user), &cache, false).1.is_none());
        std::fs::write(low.join("a.dll"), b"two, longer").unwrap();
        assert!(seed(&system, &of(user), &cache, false).1.is_some(), "32 位的换了要重跑");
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
        let class = |seed: Held, id: &str| {
            let registry = Registry::new(user);
            assert!(registry.attach_seed(seed, 0));
            let name: Vec<u16> = format!(r"\Registry\Machine\Software\Classes\CLSID\{id}").encode_utf16().collect();
            registry.open(None, &name, 0).is_ok()
        };
        const ENUMERATOR: &str = "{BCDE0395-E52F-467C-8E3D-C4579291692E}";
        const DIRECT_SOUND: &str = "{47D4D946-62E8-11CF-93BC-444553540000}";
        std::fs::copy(runtime.join("mmdevapi.dll"), system.join("mmdevapi.dll")).unwrap();
        let (first, _) = seed(&system, &of(user), &cache, false);
        assert!(class(first.clone(), ENUMERATOR) && !class(first, DIRECT_SOUND));
        std::fs::write(system.join("mmdevapi.dll"), std::fs::read(runtime.join("dsound.dll")).unwrap()).unwrap();
        let (second, built) = seed(&system, &of(user), &cache, false);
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
        let (bytes, count) = build(ntdll.parent().unwrap(), &of("S-1-5-21-1"), true);
        eprintln!("{count:?}，{:?}，种子 {} 字节", started.elapsed(), bytes.len());
        assert!(count.files > 100, "{count:?}");
        assert_eq!(count.failed, 0, "{count:?}");
        let registry = Registry::new("S-1-5-21-1");
        let started = std::time::Instant::now();
        assert!(registry.attach_seed(std::sync::Arc::new(bytes), 0));
        let name: Vec<u16> =
            r"\Registry\Machine\Software\Classes\CLSID\{BCDE0395-E52F-467C-8E3D-C4579291692E}\InprocServer32"
                .encode_utf16()
                .collect();
        assert!(registry.open(None, &name, 0).is_ok());
        // 32 位的也来过一遍：类各是各的，两边共用的键（这里是帮助文件的图标）还是 64 位的那份
        let text = |path: &str| {
            let path: Vec<u16> = format!(r"\Registry\Machine\Software\Classes\{path}").encode_utf16().collect();
            registry.open(None, &path, 0).unwrap().text(&[]).unwrap().to_ascii_lowercase()
        };
        if narrow_folder(ntdll.parent().unwrap()).join("shell32.dll").is_file() {
            assert!(text(r"ITS FILE\DefaultIcon").starts_with(r"c:\windows\system32\"));
            let class = r"CLSID\{BCDE0395-E52F-467C-8E3D-C4579291692E}\InprocServer32";
            assert!(text(class).starts_with(r"c:\windows\system32\"));
            assert!(text(&format!(r"WOW6432Node\{class}")).starts_with(r"c:\windows\syswow64\"));
        }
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
