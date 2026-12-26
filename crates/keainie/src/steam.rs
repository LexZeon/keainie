//! Windows 版 Steam 装好的游戏，在 Mac 上各建一个启动器（B50e，ADR 0069）。
//!
//! 读环境里 Steam 的 `steamapps/libraryfolders.vdf` 和各个库的 `appmanifest_<appid>.acf`（文本文件，只读），
//! 每个装好的游戏建一个 `~/Applications/Keainie/<游戏名>.app`：运行 Windows 版 Steam 的
//! `steam.exe steam://rungameid/<appid>`，所以正版验证、成就、云存档照常；图标取游戏主程序的。
//! 下载、更新还是在 Windows 版 Steam 里做。带反作弊的游戏 Wine 里不能玩，不建。
//! 卸载了的游戏，它的启动器移到废纸篓。用户自己删掉的启动器，自动同步时不再建回来（记在环境目录的 steam-launchers.txt）。

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use anyhow::{bail, Context, Result};
use keainie_core::{vdf, winpath, EnvConfig, Home};
use serde::Serialize;

use crate::launcher::{self, Target};

/// 不是游戏的「应用」：Steamworks Common Redistributables（VC++、DirectX 这些运行库的安装包）。
const NOT_GAMES: &[u32] = &[228980];
/// StateFlags 里的「已完整安装」。更新、下载时这一位会清掉（比如 1026 = 1024 更新已开始 + 2 要更新），
/// 那时游戏还在，不能当成卸载（顾问审查 d90031b）。
const FULLY_INSTALLED: u32 = 4;
/// 「未安装」「卸载中」：只有带这两位、或者 manifest 文件没了，才算卸载。
const UNINSTALLED: u32 = 1;
const UNINSTALLING: u32 = 2048;
/// 环境目录里记录自动建过哪些游戏的启动器。
const RECORD: &str = "steam-launchers.txt";
/// 同一个环境的同步一次只做一个（环境目录里，flock）。
const LOCK: &str = "steam-launchers.lock";

#[derive(Debug, Clone, Serialize)]
pub struct Game {
    pub appid: u32,
    pub name: String,
    /// 游戏的安装目录（Mac 路径）。
    pub dir: PathBuf,
    /// 猜出来的主程序（取图标、查反作弊用）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exe: Option<PathBuf>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub anti_cheat: Vec<&'static str>,
    /// 只提醒的反作弊（HoYoKProtect，ADR 0082）：照样建启动器，同步时专门提醒一句。
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub anti_cheat_remind: Vec<&'static str>,
}

#[derive(Debug, Serialize)]
pub struct Item {
    pub appid: u32,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub app: Option<PathBuf>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

#[derive(Debug, Default, Serialize)]
pub struct Report {
    pub env: String,
    /// steam.exe 的 Windows 路径。
    pub steam: String,
    pub dry_run: bool,
    pub created: Vec<Item>,
    pub kept: Vec<Item>,
    /// 卸载了的游戏：启动器移到了废纸篓。
    pub removed: Vec<Item>,
    /// 没建的：带反作弊、名字被占用、用户删过……
    pub skipped: Vec<Item>,
    /// 要让用户知道的，比如某个库没接上、这一轮不删启动器。
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
}

/// 扫描各个库的结果。
#[derive(Debug, Default)]
pub struct Scan {
    /// 装好了的游戏（按名字排序）。
    pub games: Vec<Game>,
    /// 还在但正在更新、下载、校验的：已有的启动器留着，不新建。
    pub busy: BTreeSet<u32>,
    /// 未读全的库或索引。显示给用户的标签只保留盘符。
    pub missing_libraries: Vec<String>,
}

/// 读不全的库的内部标识：排序、去重、算签名都用它，显示时才换成用户的语言（[`library_labels`]）
const UNMAPPED_LIBRARY: &str = "unmapped library";
const MAIN_LIBRARY: &str = "main library";
const UNLISTABLE_LIBRARY: &str = "unlistable library";
const INCOMPLETE_LIBRARY: &str = "incomplete library";

/// 没读全的库给人看的样子：内部标识换成用户的语言，盘符和 libraryfolders.vdf 照原样，重复的只说一次
fn library_labels(missing: &[String]) -> String {
    let mut labels: Vec<String> = vec![];
    for m in missing {
        let label = match m.as_str() {
            UNMAPPED_LIBRARY => tr!("steam.unmapped_library"),
            MAIN_LIBRARY => tr!("steam.main_library"),
            UNLISTABLE_LIBRARY => tr!("steam.cannot_list_library"),
            INCOMPLETE_LIBRARY => tr!("steam.incomplete_library"),
            other => other.to_string(),
        };
        if !labels.contains(&label) {
            labels.push(label);
        }
    }
    labels.join(&tr!("steam.list_separator"))
}

/// 环境里的 steam.exe（Mac 路径）。
pub fn steam_exe(prefix: &Path) -> Option<PathBuf> {
    ["drive_c/Program Files (x86)/Steam/steam.exe", "drive_c/Program Files/Steam/steam.exe"]
        .iter()
        .map(|p| prefix.join(p))
        .find(|p| p.is_file())
}

/// Steam 的各个库的 steamapps 目录：Steam 自己的，加上 libraryfolders.vdf 里列出的（换算成 Mac 路径，去重）。
/// 第二个返回值列出未读全的库或索引；此时不能据此次扫描移除启动器。
fn libraries(prefix: &Path, steam_dir: &Path) -> (Vec<PathBuf>, Vec<String>) {
    let mut out = vec![steam_dir.join("steamapps")];
    let mut missing = Vec::new();
    let index =
        std::fs::read_to_string(steam_dir.join("steamapps/libraryfolders.vdf")).ok().and_then(|text| vdf::parse(&text));
    let mut has_library = false;
    let mut incomplete = false;
    if let Some(vdf::Value::Obj(folders)) = index.as_ref().and_then(|v| v.get("libraryfolders")) {
        for (key, folder) in folders {
            if key.parse::<u32>().is_err() {
                continue; // 老版索引还有时间戳等其他属性。
            }
            let path = match folder {
                vdf::Value::Str(path) => Some(path.as_str()),
                vdf::Value::Obj(_) => folder.str("path"),
            };
            let Some(path) = path.filter(|p| !p.is_empty()) else {
                incomplete = true;
                continue;
            };
            has_library = true;
            match winpath::to_mac(prefix, path).map(|m| m.join("steamapps")).filter(|m| m.is_dir()) {
                Some(dir) => out.push(dir),
                None => {
                    // 库目录名里可能有 Steam 账号或个人文件夹名，对外只写盘符。
                    let drive = path.as_bytes();
                    missing.push(
                        if drive.first().is_some_and(u8::is_ascii_alphabetic) && drive.get(1) == Some(&b':') {
                            format!("{}:\\", char::from(drive[0]).to_ascii_uppercase())
                        } else {
                            UNMAPPED_LIBRARY.into()
                        },
                    );
                }
            }
        }
    }
    if !has_library || incomplete {
        missing.push("libraryfolders.vdf".into());
    }
    if !out[0].is_dir() {
        missing.push(MAIN_LIBRARY.into());
    }
    missing.sort();
    missing.dedup();
    let mut seen = BTreeSet::new();
    out.retain(|p| p.is_dir() && seen.insert(p.canonicalize().unwrap_or_else(|_| p.clone())));
    (out, missing)
}

/// 装好了的游戏（按名字排序）。
#[cfg(test)]
fn installed(prefix: &Path) -> Vec<Game> {
    scan(prefix).games
}

/// 扫描各个库里的 appmanifest。
pub fn scan(prefix: &Path) -> Scan {
    let mut s = Scan::default();
    let Some(steam) = steam_exe(prefix) else { return s };
    let (libs, missing) = libraries(prefix, steam.parent().unwrap_or(prefix));
    s.missing_libraries = missing;
    for lib in libs {
        let Ok(rd) = std::fs::read_dir(&lib) else {
            s.missing_libraries.push(UNLISTABLE_LIBRARY.into());
            continue;
        };
        for entry in rd {
            let Ok(e) = entry else {
                s.missing_libraries.push(INCOMPLETE_LIBRARY.into());
                continue;
            };
            let name = e.file_name().to_string_lossy().into_owned();
            if !(name.starts_with("appmanifest_") && name.ends_with(".acf")) {
                continue;
            }
            match read_manifest(&lib, &e.path()) {
                Some(Manifest::Installed(g)) => s.games.push(g),
                Some(Manifest::Busy(id)) => {
                    s.busy.insert(id);
                }
                Some(Manifest::Gone) => {}
                // 读不了、解析不了（Steam 正在重写，读到一半）：按文件名的 appid 当成「在忙」，只留不删、不建
                None => {
                    let id = name.strip_prefix("appmanifest_").and_then(|n| n.strip_suffix(".acf"));
                    if let Some(id) = id.and_then(|n| n.parse::<u32>().ok()) {
                        s.busy.insert(id);
                    }
                }
            }
        }
    }
    // 移库时两个库可能同时有同一游戏。保留主库优先的扫描顺序和两份清单的提示。
    s.games.sort_by_key(|g| g.appid);
    s.games.dedup_by(|later, first| {
        if later.appid != first.appid {
            return false;
        }
        for (kept, extra) in
            [(&mut first.anti_cheat, &later.anti_cheat), (&mut first.anti_cheat_remind, &later.anti_cheat_remind)]
        {
            for note in extra {
                if !kept.contains(note) {
                    kept.push(note);
                }
            }
        }
        true
    });
    s.games.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then(a.appid.cmp(&b.appid)));
    let installed: BTreeSet<u32> = s.games.iter().map(|g| g.appid).collect();
    s.busy.retain(|id| !installed.contains(id));
    s
}

enum Manifest {
    Installed(Game),
    /// 在，但没装完（更新、下载、校验……）
    Busy(u32),
    /// 标着「未安装」「卸载中」
    Gone,
}

fn read_manifest(lib: &Path, acf: &Path) -> Option<Manifest> {
    let text = std::fs::read_to_string(acf).ok()?;
    let v = vdf::parse(&text)?;
    let app = v.get("AppState")?;
    let appid: u32 = app.str("appid")?.trim().parse().ok()?;
    let flags: u32 = app.str("StateFlags").and_then(|f| f.trim().parse().ok()).unwrap_or(0);
    let installdir = app.str("installdir")?;
    // installdir 只能是一层或几层普通的文件夹名：绝对路径会让 join 换掉前面的路径，.. 会跑到库外面
    let plain = !installdir.is_empty()
        && Path::new(installdir).components().all(|c| matches!(c, std::path::Component::Normal(_)));
    if NOT_GAMES.contains(&appid) || !plain {
        return None;
    }
    if flags & (UNINSTALLED | UNINSTALLING) != 0 {
        return Some(Manifest::Gone);
    }
    let dir = lib.join("common").join(installdir);
    if flags & FULLY_INSTALLED == 0 || !dir.is_dir() {
        return Some(Manifest::Busy(appid));
    }
    let name = app.str("name").filter(|n| !n.trim().is_empty()).unwrap_or(installdir).trim().to_string();
    let exe = main_exe(&dir, &[&name, installdir]);
    // 只看文件夹里有没有反作弊的文件，不要求 exe 能解析；没找到主程序时看安装目录本身
    let anti_cheat = keainie_core::pe::anti_cheat(&exe.clone().unwrap_or_else(|| dir.join("_.exe")));
    let anti_cheat_remind = keainie_core::pe::anti_cheat_remind(&dir);
    Some(Manifest::Installed(Game { appid, name, dir, exe, anti_cheat, anti_cheat_remind }))
}

/// 只提醒的反作弊的提示（ADR 0082、0085）：说实测结果，不提任何绕过的办法（docs/LEGAL.md）。
pub fn remind_note(game: &str, found: &[&str]) -> String {
    tr!("steam.anti_cheat_reminder", game, found.join(&tr!("steam.list_separator")))
}

/// 只留字母和数字的小写，比较名字用。
fn norm(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// 猜游戏的主程序：安装目录往下 3 层里的 exe，跳过安装程序、运行库、崩溃报告这类；
/// 名字和游戏名（或者安装目录名）一样的最优先，其次浅的，再其次大的。
fn main_exe(dir: &Path, names: &[&str]) -> Option<PathBuf> {
    const SKIP_FILES: &[&str] = &[
        "unins",
        "setup",
        "install",
        "redist",
        "vcredist",
        "dxsetup",
        "dotnet",
        "crash",
        "report",
        "helper",
        "cefprocess",
        "webhelper",
        "easyanticheat",
        "beservice",
        "battleye",
        "start_protected_game",
        "update",
        "patch",
    ];
    const SKIP_DIRS: &[&str] = &[
        "_commonredist",
        "commonredist",
        "redist",
        "redistributables",
        "directx",
        "vcredist",
        "dotnet",
        "support",
        "__installer",
    ];
    let wanted: Vec<String> = names.iter().map(|n| norm(n)).filter(|n| !n.is_empty()).collect();
    // （和名字像不像，深度，大小倒过来）越小越好
    type Rank = (u8, usize, std::cmp::Reverse<u64>);
    let mut best: Option<(Rank, PathBuf)> = None;
    let mut stack = vec![(dir.to_path_buf(), 0usize)];
    let mut budget = 5000;
    while let Some((d, depth)) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            budget -= 1;
            if budget == 0 {
                return best.map(|(_, p)| p);
            }
            let name = e.file_name().to_string_lossy().to_lowercase();
            let Ok(ft) = e.file_type() else { continue };
            if ft.is_dir() {
                if depth < 3 && !SKIP_DIRS.contains(&name.as_str()) {
                    stack.push((e.path(), depth + 1));
                }
                continue;
            }
            let Some(stem) = name.strip_suffix(".exe") else { continue };
            if !ft.is_file() || SKIP_FILES.iter().any(|s| stem.contains(s)) {
                continue;
            }
            let n = norm(stem);
            let rank = if wanted.contains(&n) {
                0
            } else if wanted.iter().any(|w| w.contains(&n) || n.contains(w.as_str())) {
                1
            } else {
                2
            };
            let size = e.metadata().map(|m| m.len()).unwrap_or(0);
            let key = (rank, depth, std::cmp::Reverse(size));
            if best.as_ref().is_none_or(|(k, _)| key < *k) {
                best = Some((key, e.path()));
            }
        }
    }
    best.map(|(_, p)| p)
}

fn record_path(home: &Home, env: &str) -> Result<PathBuf> {
    Ok(home.env_dir(env)?.join(RECORD))
}

/// 还没有记录（第一次同步）是空的。读不了、内容不对就报错，不当成空的：
/// 当成空的话，用户删掉的启动器会被自动同步建回来，记录也会被覆盖。报错里不带文件内容。
fn read_record(home: &Home, env: &str) -> Result<BTreeSet<u32>> {
    let path = record_path(home, env)?;
    let fix = || tr!("steam.record_fix");
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(BTreeSet::new()),
        Err(e) => bail!(tr!("steam.record_unreadable", path.display(), e, fix())),
    };
    let mut ids = BTreeSet::new();
    for (n, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let Ok(id) = line.parse() else {
            bail!(tr!("steam.record_invalid_appid", path.display(), n + 1, fix()));
        };
        ids.insert(id);
    }
    Ok(ids)
}

fn write_record(home: &Home, env: &str, ids: &BTreeSet<u32>) -> Result<()> {
    let text: String = ids.iter().map(|id| format!("{id}\n")).collect();
    // 先写临时文件再改名：写到一半出错或者被打断，原来的记录还在
    let path = record_path(home, env)?;
    let tmp = path.with_extension("txt.tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, &path)?;
    Ok(())
}

/// 按装好的游戏建、删启动器。`auto`：自动同步（运行 Steam 时），用户删掉过的启动器不再建回来；
/// 手动的 `keainie steam sync` 会重建。
pub fn sync(home: &Home, env: &str, folder: &Path, keainie: &Path, dry_run: bool, auto: bool) -> Result<Report> {
    let env_dir = home.env_dir(env)?;
    EnvConfig::load_with(&env_dir, &crate::texts::env_words()).with_context(|| tr!("steam.no_env", env))?;
    // 后台线程、Steam 退出时、手动 steam sync 可能同时跑：排队，一次一个（锁在函数返回时放开）
    let lock = std::fs::OpenOptions::new().create(true).write(true).truncate(false).open(env_dir.join(LOCK))?;
    lock.lock().with_context(|| tr!("steam.lock_failed"))?;
    let prefix = EnvConfig::prefix_dir(&env_dir);
    let Some(steam) = steam_exe(&prefix) else {
        bail!(tr!("steam.not_installed", env));
    };
    // 盘符按真实路径比较（/var 这类路径是符号链接）
    let steam = steam.canonicalize().unwrap_or(steam);
    let steam_win = winpath::to_windows(&prefix, &steam).with_context(|| tr!("steam.no_windows_path"))?;
    let mut report = Report { env: env.into(), steam: steam_win.clone(), dry_run, ..Default::default() };
    let scan = scan(&prefix);
    let games = &scan.games;
    let ours: Vec<launcher::Launcher> =
        launcher::list(folder).into_iter().filter(|l| l.env == env && l.steam_app.is_some()).collect();
    let mut record = read_record(home, env)?;
    let mut wanted = BTreeSet::new();

    for g in games {
        let item =
            |app: Option<PathBuf>, reason: Option<String>| Item { appid: g.appid, name: g.name.clone(), app, reason };
        if !g.anti_cheat.is_empty() {
            report.skipped.push(item(
                None,
                Some(tr!("steam.anti_cheat_blocked", g.anti_cheat.join(&tr!("steam.list_separator")))),
            ));
            continue;
        }
        wanted.insert(g.appid);
        if let Some(l) = ours.iter().find(|l| l.steam_app == Some(g.appid)) {
            report.kept.push(item(Some(l.app.clone()), None));
            record.insert(g.appid);
            continue;
        }
        if auto && record.contains(&g.appid) {
            report.skipped.push(item(None, Some(tr!("steam.launcher_deleted", env))));
            continue;
        }
        let base = launcher::safe_name(&g.name);
        let free = |n: &str| !folder.join(format!("{n}.app")).exists();
        let Some(name) = [base.clone(), format!("{base}（Steam）")].into_iter().find(|n| free(n)) else {
            report.skipped.push(item(None, Some(tr!("steam.name_taken", base))));
            continue;
        };
        let app = folder.join(format!("{name}.app"));
        if !g.anti_cheat_remind.is_empty() {
            report.notes.push(remind_note(&g.name, &g.anti_cheat_remind));
        }
        if dry_run {
            report.created.push(item(Some(app), None));
            continue;
        }
        let args = vec![format!("steam://rungameid/{}", g.appid)];
        let t = Target {
            env,
            program: &steam_win,
            args: &args,
            icon_from: g.exe.as_deref(),
            steam_app: Some(g.appid),
            ..Target::program(env, &steam_win)
        };
        match launcher::create(home, folder, &t, Some(&name), keainie) {
            Ok(l) => {
                record.insert(g.appid);
                report.created.push(item(Some(l.app), None));
            }
            Err(e) => report.skipped.push(item(None, Some(tr!("steam.create_failed", crate::texts::error_text(&e))))),
        }
    }
    // EasyAntiCheat、BattlEye 这类认得出来的不建；Steam 自己的 VAC 没有单独的文件，认不出来，照常建。
    // 只提醒，不做任何绕过（docs/LEGAL.md）；只在这一轮建了新启动器时说一次，自动同步不会反复提醒
    if !report.created.is_empty() {
        report.notes.push(tr!("steam.vac_warning"));
    }
    // 有库访问不了时，那里的游戏看不到，不能当成卸载：这一轮只建不删
    let can_remove = scan.missing_libraries.is_empty();
    if !can_remove {
        report.notes.push(tr!("steam.libraries_incomplete", library_labels(&scan.missing_libraries)));
    }
    for l in ours.iter().filter(|l| l.steam_app.is_some_and(|id| !wanted.contains(&id))) {
        let id = l.steam_app.unwrap_or_default();
        let gone = Item { appid: id, name: l.name.clone(), app: Some(l.app.clone()), reason: None };
        // 正在更新、下载的：游戏还在，启动器留着
        if scan.busy.contains(&id) || !can_remove {
            record.insert(id);
            report.kept.push(gone);
            continue;
        }
        if !dry_run {
            if let Err(e) = launcher::delete(folder, &l.name) {
                report
                    .skipped
                    .push(Item { reason: Some(tr!("steam.remove_failed", crate::texts::error_text(&e))), ..gone });
                continue;
            }
            record.remove(&id);
        }
        report.removed.push(gone);
    }
    if !dry_run {
        write_record(home, env, &record)?;
    }
    Ok(report)
}

/// 各个库里 appmanifest 的修改时间和大小：变了才需要重新同步。
pub fn signature(prefix: &Path) -> Vec<(PathBuf, Option<SystemTime>, u64)> {
    let Some(steam) = steam_exe(prefix) else { return Vec::new() };
    let mut out = Vec::new();
    let (libs, missing) = libraries(prefix, steam.parent().unwrap_or(prefix));
    // 库接上、拔掉也算变化
    out.extend(missing.into_iter().map(|m| (PathBuf::from(m), None, 0)));
    for lib in libs {
        let Ok(rd) = std::fs::read_dir(&lib) else { continue };
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if name.ends_with(".acf") || name == "libraryfolders.vdf" {
                let m = e.metadata().ok();
                out.push((e.path(), m.as_ref().and_then(|m| m.modified().ok()), m.map(|m| m.len()).unwrap_or(0)));
            }
        }
    }
    out.sort();
    out
}

/// 给人看的结果（自动同步时只说有变化的）。
pub fn print(r: &Report, quiet_when_unchanged: bool) {
    for i in &r.created {
        let app = i.app.as_deref().unwrap_or(Path::new("")).display();
        let line = if r.dry_run { tr!("steam.will_create", i.name, app) } else { tr!("steam.created", i.name, app) };
        println!("{line}");
    }
    for i in &r.removed {
        println!("{}", if r.dry_run { tr!("steam.will_remove", i.name) } else { tr!("steam.removed", i.name) });
    }
    // 自动同步只在库有变化时才跑，库没接上的提示不会反复出现
    for n in &r.notes {
        println!("{n}");
    }
    if quiet_when_unchanged && r.created.is_empty() && r.removed.is_empty() {
        return;
    }
    for i in &r.skipped {
        println!("{}", tr!("steam.skipped", i.name, i.reason.as_deref().unwrap_or("")));
    }
    if !quiet_when_unchanged {
        if !r.kept.is_empty() {
            println!("{}", tr!("steam.kept_count", r.kept.len()));
        }
        if r.created.is_empty() && r.kept.is_empty() && r.skipped.is_empty() {
            println!("{}", tr!("steam.no_games", r.env));
        }
    }
    if !r.created.is_empty() {
        println!("{}", tr!("steam.launcher_info"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 读不全的库：内部标识显示时换成用户的语言，盘符照原样，重复的只说一次
    #[test]
    fn library_labels_translate_only_for_display() {
        let missing: Vec<String> =
            ["D:\\", UNMAPPED_LIBRARY, INCOMPLETE_LIBRARY, "libraryfolders.vdf", INCOMPLETE_LIBRARY, MAIN_LIBRARY]
                .map(String::from)
                .into();
        assert_eq!(library_labels(&missing), "D:\\、未映射的库、未读全的库、libraryfolders.vdf、Steam 主库");
    }

    fn acf(appid: u32, name: &str, dir: &str, flags: u32) -> String {
        format!(
            "\"AppState\"\n{{\n\t\"appid\"\t\t\"{appid}\"\n\t\"name\"\t\t\"{name}\"\n\t\"StateFlags\"\t\t\"{flags}\"\n\
             \t\"installdir\"\t\t\"{dir}\"\n}}\n"
        )
    }

    /// 一个假的环境：Steam 在 C:，第二个库在 D:（dosdevices 里的 d: 指向 Mac 上的一个文件夹）。
    fn fake(root: &Path) -> (Home, PathBuf) {
        let home = Home::at(root.join("home"));
        let env_dir = home.env_dir("st").unwrap();
        std::fs::create_dir_all(&env_dir).unwrap();
        EnvConfig::new("st", "rt").unwrap().save(&env_dir).unwrap();
        let prefix = EnvConfig::prefix_dir(&env_dir);
        let steam = prefix.join("drive_c/Program Files (x86)/Steam");
        let apps = steam.join("steamapps");
        std::fs::create_dir_all(apps.join("common")).unwrap();
        std::fs::create_dir_all(prefix.join("dosdevices")).unwrap();
        std::os::unix::fs::symlink("../drive_c", prefix.join("dosdevices/c:")).unwrap();
        let lib2 = root.join("lib2");
        std::fs::create_dir_all(lib2.join("steamapps/common")).unwrap();
        std::os::unix::fs::symlink(&lib2, prefix.join("dosdevices/d:")).unwrap();
        std::fs::write(steam.join("steam.exe"), b"MZ").unwrap();
        std::fs::write(
            apps.join("libraryfolders.vdf"),
            "\"libraryfolders\"\n{\n\t\"0\" { \"path\" \"C:\\\\Program Files (x86)\\\\Steam\" }\n\t\"1\" { \"path\" \"D:\\\\\" }\n}\n",
        )
        .unwrap();
        let game = |lib: &Path, appid: u32, name: &str, dir: &str, flags: u32, exes: &[&str]| {
            std::fs::write(lib.join(format!("appmanifest_{appid}.acf")), acf(appid, name, dir, flags)).unwrap();
            for e in exes {
                let p = lib.join("common").join(dir).join(e);
                std::fs::create_dir_all(p.parent().unwrap()).unwrap();
                std::fs::write(p, b"MZ").unwrap();
            }
        };
        game(
            &apps,
            70,
            "Half-Life: Source",
            "Half-Life",
            4,
            &["hl2.exe", "unins000.exe", "_CommonRedist/vcredist_x86.exe"],
        );
        game(&apps, 228980, "Steamworks Common Redistributables", "Steamworks Shared", 4, &["x.exe"]);
        game(&apps, 440, "Downloading", "Down", 1026, &["d.exe"]);
        game(&lib2.join("steamapps"), 620, "Portal 2", "Portal 2", 4, &["portal2.exe", "bin/crashhandler.exe"]);
        game(
            &lib2.join("steamapps"),
            999,
            "Shooter",
            "Shooter",
            4,
            &["Shooter.exe", "EasyAntiCheat/EasyAntiCheat_Setup.exe"],
        );
        (home, prefix)
    }

    #[test]
    fn moved_game_with_a_second_display_name_has_one_launcher() {
        let root = std::env::temp_dir().join(format!("keainie-steam-move-{}", std::process::id()));
        let (home, prefix) = fake(&root);
        let secondary = root.join("lib2/steamapps");
        std::fs::create_dir_all(secondary.join("common/Moved Game")).unwrap();
        std::fs::write(secondary.join("appmanifest_70.acf"), acf(70, "Z Example", "Moved Game", 4)).unwrap();
        let games = installed(&prefix);
        let entries: Vec<_> = games.iter().filter(|game| game.appid == 70).collect();
        let folder = root.join("apps");
        let preview = sync(&home, "st", &folder, Path::new("/test/keainie"), true, false).unwrap();
        std::fs::remove_dir_all(root).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].name, "Half-Life: Source");
        assert_eq!(preview.created.iter().filter(|item| item.appid == 70).count(), 1);
    }

    #[test]
    fn finds_installed_games() {
        let root = std::env::temp_dir().join(format!("keainie-steam-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (_, prefix) = fake(&root);
        let games = installed(&prefix);
        let ids: Vec<u32> = games.iter().map(|g| g.appid).collect();
        // 没装完的（StateFlags 没有 4）、运行库不算；第二个库里的也找得到
        assert_eq!(ids, [70, 620, 999]);
        let exe = |i: usize| games[i].exe.as_ref().unwrap().file_name().unwrap().to_string_lossy().into_owned();
        assert_eq!((exe(0), exe(1), exe(2)), ("hl2.exe".into(), "portal2.exe".into(), "Shooter.exe".into()));
        assert_eq!(games[2].anti_cheat, ["EasyAntiCheat"]);
        assert!(games[0].anti_cheat.is_empty());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn remind_only_anti_cheat_still_gets_a_launcher_and_a_warning() {
        let root = std::env::temp_dir().join(format!("keainie-steam-remind-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (home, prefix) = fake(&root);
        // 绝区零的 Steam 版：HoYoPlay 启动器在安装目录，游戏和 HoYoKProtect 驱动在 games/ 下面
        let apps = prefix.join("drive_c/Program Files (x86)/Steam/steamapps");
        std::fs::write(apps.join("appmanifest_4162040.acf"), acf(4162040, "Zenless Zone Zero", "ZZZ", 4)).unwrap();
        let dir = apps.join("common/ZZZ");
        std::fs::create_dir_all(dir.join("games/ZenlessZoneZero Game")).unwrap();
        for f in
            ["HYP.exe", "games/ZenlessZoneZero Game/ZenlessZoneZero.exe", "games/ZenlessZoneZero Game/HoYoKProtect.sys"]
        {
            std::fs::write(dir.join(f), b"MZ").unwrap();
        }
        let zzz = installed(&prefix).into_iter().find(|g| g.appid == 4162040).unwrap();
        assert!(zzz.anti_cheat.is_empty());
        assert_eq!(zzz.anti_cheat_remind, ["HoYoKProtect"]);
        let folder = root.join("Applications/Keainie");
        let r = sync(&home, "st", &folder, Path::new("/opt/keainie"), true, false).unwrap();
        assert!(r.created.iter().any(|i| i.appid == 4162040), "只提醒，照样建启动器");
        let note = r.notes.iter().find(|n| n.contains("HoYoKProtect")).expect("要有专门的提醒");
        // 实测结果（ADR 0085）：驱动加载失败、闪退，直接说现在玩不了，免得用户白等
        assert!(
            note.contains("Zenless Zone Zero") && note.contains("玩不了") && note.contains("不做任何绕过"),
            "{note}"
        );
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn sync_creates_keeps_and_removes() {
        let root = std::env::temp_dir().join(format!("keainie-steam-sync-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (home, _) = fake(&root);
        let folder = root.join("Applications/Keainie");
        let k = Path::new("/opt/keainie");
        let names = |items: &[Item]| items.iter().map(|i| i.name.clone()).collect::<Vec<_>>();

        let dry = sync(&home, "st", &folder, k, true, false).unwrap();
        assert_eq!(names(&dry.created), ["Half-Life: Source", "Portal 2"]);
        assert!(!folder.exists(), "dry run 不建");
        assert_eq!(dry.steam, r"C:\Program Files (x86)\Steam\steam.exe");

        let r = sync(&home, "st", &folder, k, false, true).unwrap();
        assert_eq!(names(&r.created), ["Half-Life: Source", "Portal 2"]);
        // 建了新启动器时提醒一次：VAC 这类没有单独文件的反作弊认不出来（顾问审查 19c7628）
        assert!(dry.notes.iter().chain(&r.notes).filter(|n| n.contains("VAC")).count() == 2, "{:?}", r.notes);
        let again = sync(&home, "st", &folder, k, false, true).unwrap();
        assert!(again.created.is_empty() && again.notes.iter().all(|n| !n.contains("VAC")), "{:?}", again.notes);
        assert_eq!(names(&r.skipped), ["Shooter"]);
        assert!(r.skipped[0].reason.as_deref().unwrap().contains("EasyAntiCheat"));
        let hl = folder.join("Half-Life - Source.app");
        let script = std::fs::read_to_string(hl.join("Contents/MacOS/launch")).unwrap();
        assert!(script.contains(r"'C:\Program Files (x86)\Steam\steam.exe' -- 'steam://rungameid/70'"), "{script}");

        // 再同步一次：都已经有了
        let r = sync(&home, "st", &folder, k, false, true).unwrap();
        assert_eq!((r.created.len(), r.kept.len()), (0, 2));

        // 用户删掉 Portal 2 的启动器：自动同步不建回来，手动同步重建
        std::fs::remove_dir_all(folder.join("Portal 2.app")).unwrap();
        let r = sync(&home, "st", &folder, k, false, true).unwrap();
        assert_eq!((names(&r.created), r.skipped.len()), (vec![], 2));
        let r = sync(&home, "st", &folder, k, false, false).unwrap();
        assert_eq!(names(&r.created), ["Portal 2"]);

        // 卸载：先只看会怎样，再真的移走（移到废纸篓）
        std::fs::remove_file(root.join("lib2/steamapps/appmanifest_620.acf")).unwrap();
        let dry = sync(&home, "st", &folder, k, true, false).unwrap();
        assert_eq!(names(&dry.removed), ["Portal 2"]);
        assert!(folder.join("Portal 2.app").exists());
        let r = sync(&home, "st", &folder, k, false, false).unwrap();
        assert_eq!(names(&r.removed), ["Portal 2"]);
        assert!(!folder.join("Portal 2.app").exists());
        assert_eq!(read_record(&home, "st").unwrap(), BTreeSet::from([70]));

        // 名字被别的 App 占了：加「（Steam）」
        std::fs::create_dir_all(folder.join("Other.app/Contents")).unwrap();
        std::fs::write(root.join("lib2/steamapps/appmanifest_620.acf"), acf(620, "Other", "Portal 2", 4)).unwrap();
        let r = sync(&home, "st", &folder, k, true, false).unwrap();
        assert_eq!(r.created.len(), 1);
        assert!(r.created[0].app.as_ref().unwrap().ends_with("Other（Steam）.app"));
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 顾问审查 d90031b：更新时 StateFlags 没有「已完整安装」位，不能当成卸载；库没接上时不删；installdir 不能是绝对路径。
    #[test]
    fn updating_and_unreachable_libraries() {
        let root = std::env::temp_dir().join(format!("keainie-steam-upd-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (home, prefix) = fake(&root);
        let folder = root.join("Applications/Keainie");
        let k = Path::new("/opt/keainie");
        let apps = prefix.join("drive_c/Program Files (x86)/Steam/steamapps");
        let names = |items: &[Item]| items.iter().map(|i| i.name.clone()).collect::<Vec<_>>();
        sync(&home, "st", &folder, k, false, true).unwrap();
        assert!(folder.join("Half-Life - Source.app").exists() && folder.join("Portal 2.app").exists());

        // 更新中（1026 = 1024 + 2，没有 4）：启动器留着，不算卸载
        std::fs::write(apps.join("appmanifest_70.acf"), acf(70, "Half-Life: Source", "Half-Life", 1026)).unwrap();
        let r = sync(&home, "st", &folder, k, false, true).unwrap();
        assert!(r.removed.is_empty(), "{:?}", names(&r.removed));
        assert!(folder.join("Half-Life - Source.app").exists());
        assert!(names(&r.kept).contains(&"Half-Life - Source".to_string()));
        assert!(read_record(&home, "st").unwrap().contains(&70));
        // 第一次下载中（没有启动器）：不建
        std::fs::write(apps.join("appmanifest_50.acf"), acf(50, "New", "New", 1026)).unwrap();
        std::fs::create_dir_all(apps.join("common/New")).unwrap();
        let r = sync(&home, "st", &folder, k, true, true).unwrap();
        assert!(r.created.is_empty());

        // 第二个库（D:）没接上：那里的游戏找不到，但不删启动器，说明原因
        std::fs::remove_file(prefix.join("dosdevices/d:")).unwrap();
        let r = sync(&home, "st", &folder, k, false, true).unwrap();
        assert!(r.removed.is_empty(), "{:?}", names(&r.removed));
        assert!(folder.join("Portal 2.app").exists());
        assert!(r.notes.iter().any(|n| n.contains(r"D:\") && n.contains("不删")), "{:?}", r.notes);
        std::os::unix::fs::symlink(root.join("lib2"), prefix.join("dosdevices/d:")).unwrap();

        // Steam 正在重写 manifest，读到一半（解析不了）：从文件名取 appid，只留不删、不建（顾问审查 da7ecfa）
        let full = acf(70, "Half-Life: Source", "Half-Life", 4);
        std::fs::write(apps.join("appmanifest_70.acf"), &full[..full.len() / 2]).unwrap();
        std::fs::write(apps.join("appmanifest_51.acf"), "\"AppState\"\n{\n\t\"appid\"\t\"51\"").unwrap();
        std::fs::write(apps.join("appmanifest_52.acf"), [0xff, 0xfe, 0x00]).unwrap();
        let r = sync(&home, "st", &folder, k, false, true).unwrap();
        assert!(r.removed.is_empty(), "{:?}", names(&r.removed));
        assert!(r.created.is_empty(), "{:?}", names(&r.created));
        assert!(folder.join("Half-Life - Source.app").exists());
        assert!(read_record(&home, "st").unwrap().contains(&70));
        for f in ["appmanifest_51.acf", "appmanifest_52.acf"] {
            std::fs::remove_file(apps.join(f)).unwrap();
        }

        // 卸载中（2048）：算卸载
        std::fs::write(apps.join("appmanifest_70.acf"), acf(70, "Half-Life: Source", "Half-Life", 2048)).unwrap();
        let r = sync(&home, "st", &folder, k, false, true).unwrap();
        assert_eq!(names(&r.removed), ["Half-Life - Source"]);
        assert!(!read_record(&home, "st").unwrap().contains(&70));

        // installdir 是绝对路径、带 ..：不算游戏
        for bad in ["/tmp", "../x", "a/../../b"] {
            std::fs::write(apps.join("appmanifest_60.acf"), acf(60, "Bad", bad, 4)).unwrap();
            assert!(installed(&prefix).iter().all(|g| g.appid != 60), "{bad}");
        }
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn incomplete_library_index_preserves_external_launchers() {
        let root = std::env::temp_dir().join(format!("keainie-steam-index-{}", std::process::id()));
        let (home, prefix) = fake(&root);
        let folder = root.join("Applications/Keainie");
        let k = Path::new("/opt/keainie");
        sync(&home, "st", &folder, k, false, true).unwrap();
        let index = prefix.join("drive_c/Program Files (x86)/Steam/steamapps/libraryfolders.vdf");
        let original = std::fs::read(&index).unwrap();
        for text in [
            "",
            "\"libraryfolders\" {",
            "\"libraryfolders\" \"busy\"",
            "\"libraryfolders\" { \"1\" { \"busy\" \"1\" } }",
        ] {
            std::fs::write(&index, text).unwrap();
            let r = sync(&home, "st", &folder, k, true, true).unwrap();
            assert!(r.removed.is_empty(), "{text:?}");
            assert!(r.kept.iter().any(|i| i.appid == 620));
        }
        std::fs::remove_file(&index).unwrap();
        std::os::unix::fs::symlink("libraryfolders.vdf", &index).unwrap();
        assert!(sync(&home, "st", &folder, k, true, true).unwrap().removed.is_empty());
        std::fs::remove_file(&index).unwrap();
        std::fs::write(&index, original).unwrap();
        assert!(sync(&home, "st", &folder, k, true, true).unwrap().kept.iter().any(|i| i.appid == 620));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn missing_library_notes_only_show_the_drive() {
        let root = std::env::temp_dir().join(format!("keainie-steam-note-{}", std::process::id()));
        let (home, prefix) = fake(&root);
        let index = prefix.join("drive_c/Program Files (x86)/Steam/steamapps/libraryfolders.vdf");
        std::fs::write(index, r#""libraryfolders" { "1" { "path" "E:\\fake_login\\76561198000000001" } }"#).unwrap();
        let r = sync(&home, "st", &root.join("apps"), Path::new("/opt/keainie"), true, true).unwrap();
        let notes = r.notes.join("\n");
        assert!(notes.contains("E:") && !notes.contains("fake_login") && !notes.contains("76561198000000001"));
        std::fs::remove_dir_all(root).unwrap();
    }

    /// 后台线程、Steam 退出时、手动 steam sync 可能同时跑：每个游戏只建一个启动器，记录不丢。
    #[test]
    fn concurrent_syncs() {
        let root = std::env::temp_dir().join(format!("keainie-steam-conc-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (home, _) = fake(&root);
        let folder = root.join("Applications/Keainie");
        for _ in 0..5 {
            let _ = std::fs::remove_dir_all(&folder);
            let _ = std::fs::remove_file(record_path(&home, "st").unwrap());
            std::thread::scope(|s| {
                for _ in 0..6 {
                    s.spawn(|| sync(&home, "st", &folder, Path::new("/opt/keainie"), false, true).unwrap());
                }
            });
            let mut apps: Vec<String> =
                std::fs::read_dir(&folder).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into()).collect();
            apps.sort();
            assert_eq!(apps, ["Half-Life - Source.app", "Portal 2.app"]);
            assert_eq!(read_record(&home, "st").unwrap(), BTreeSet::from([70, 620]));
        }
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn invalid_record_preserves_deleted_launcher_and_record() {
        let root = std::env::temp_dir().join(format!("keainie-invalid-record-{}", std::process::id()));
        let (home, _) = fake(&root);
        let folder = root.join("apps");
        let keainie = Path::new("/opt/keainie");
        sync(&home, "st", &folder, keainie, false, true).unwrap();
        let app = folder.join("Half-Life - Source.app");
        std::fs::remove_dir_all(&app).unwrap(); // 在合成游戏库里模拟用户已经移走启动器。
        let path = record_path(&home, "st").unwrap();
        let bad = b"620\nprivate-fixture-marker\n";
        std::fs::write(&path, bad).unwrap();
        let result = sync(&home, "st", &folder, keainie, false, true);
        let outcomes = (result.is_err(), app.exists(), std::fs::read(&path).unwrap() == bad);
        std::fs::remove_dir_all(root).unwrap();
        assert_eq!(outcomes, (true, false, true));
        let error = format!("{:#}", result.unwrap_err());
        assert!(error.contains(RECORD) && error.contains("2") && !error.contains("private-fixture-marker"));
    }

    #[test]
    fn unusable_record_stops_preview_and_manual_sync() {
        let root = std::env::temp_dir().join(format!("keainie-unreadable-record-{}", std::process::id()));
        let (home, _) = fake(&root);
        let folder = root.join("apps");
        let keainie = Path::new("/opt/keainie");
        let path = record_path(&home, "st").unwrap();
        std::fs::write(&path, [0xff, 0xfe]).unwrap();
        let preview = sync(&home, "st", &folder, keainie, true, true);
        let unchanged = std::fs::read(&path).unwrap() == [0xff, 0xfe];
        std::fs::remove_file(&path).unwrap();
        std::fs::create_dir(&path).unwrap();
        let manual = sync(&home, "st", &folder, keainie, false, false);
        let outcomes = (preview.is_err(), unchanged, manual.is_err(), folder.exists(), path.is_dir());
        std::fs::remove_dir_all(root).unwrap();
        assert_eq!(outcomes, (true, true, true, false, true));
    }

    #[test]
    fn no_steam() {
        let root = std::env::temp_dir().join(format!("keainie-steam-none-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (home, prefix) = fake(&root);
        std::fs::remove_file(prefix.join("drive_c/Program Files (x86)/Steam/steam.exe")).unwrap();
        assert!(installed(&prefix).is_empty());
        let e = sync(&home, "st", &root.join("A"), Path::new("/k"), true, false).unwrap_err().to_string();
        assert!(e.contains("没有装 Windows 版 Steam"), "{e}");
        std::fs::remove_dir_all(&root).unwrap();
    }
}
