//! 每个环境自己的 DXMT 着色器缓存（B117，ADR 0278）。
//!
//! DXMT 编好的着色器默认放在 Mac 的用户缓存文件夹（`confstr(_CS_DARWIN_USER_CACHE_DIR)`）下的
//! `dxmt/<带扩展名的 exe 名>/shaders_<Metal 版本>.db`（SQLite，表 `cache_<转换器版本>`，两列 key、value）。
//! 这个文件夹磁盘紧时系统可以清掉，清了下一次玩又要边玩边编一遍（用户说的「第一次非常卡、第三次才流畅」）；
//! 按 exe 名放，不同环境里同名的程序还共用一份。
//!
//! 给了 `DXMT_SHADER_CACHE_PATH`（以 `/` 开头才认）以后，DXMT 直接在那个文件夹里放 `shaders_<版本>.db`，
//! 不再按 exe 分（DXMT 0.81 的 `dxmt_shader_cache.cpp`）。这里给每个环境一个自己的文件夹 `<环境>/shader-cache/`，
//! 第一次用时把这个环境里有的程序在旧位置攒下的缓存复制过来：
//! - 旧库只读打开（`mode=ro`），一个事务里读，读到的是同一刻的样子，写在 WAL 里还没归并的也算上
//!   （直接拷主文件会丢这些，Codex T-234 实测）；旧的一个字节都不动；
//! - 先写进同一个文件夹里的临时文件，关掉以后再只读打开核对（完整、每个旧键都在），才挪成正式的名字，有了就不盖；
//! - 都成了才记下「复制过了」、开始用新位置；没成这次照旧用默认位置，下次启动再试。
//!
//! 苹果自己的 Metal 编译缓存没有公开的换位置的办法，不动（Codex T-234）。

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::path::{Path, PathBuf};

/// DXMT 认的位置变量
pub const VAR: &str = "DXMT_SHADER_CACHE_PATH";
/// DXMT 的开关：是 `0` 时不用缓存
pub const SWITCH: &str = "DXMT_SHADER_CACHE";
/// 环境文件夹里放缓存的子文件夹
pub const FOLDER: &str = "shader-cache";
/// 复制过了的记号（在 [`FOLDER`] 里），内容是复制了哪些程序、多少条
pub const MARK: &str = ".copied";
/// DXMT 用 `MAX_PATH`（260 个 UTF-16 单位，含结尾的 0）的缓冲取变量，放不下时取到空串、照默认放
const MOST: usize = 259;

/// 启动前定下来的：给 DXMT 的位置（`None` 照 DXMT 默认）和为什么
#[derive(Debug, PartialEq, Eq)]
pub struct Prepared {
    pub value: Option<String>,
    pub outcome: Outcome,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    /// 用户自己给了位置（环境设置里，或者启动 keainie 时的环境变量），照用户的
    UserChoice,
    /// 用户关了缓存（`DXMT_SHADER_CACHE=0`）
    Off,
    /// 环境文件夹的路径太长或者不是 UTF-8，DXMT 读不全
    Unusable,
    /// 用环境自己的文件夹（以前复制过，或者没有要复制的）
    Ready,
    /// 这一次把旧位置的缓存复制过来了：几个程序、新库里一共几条
    Copied { programs: usize, entries: u64 },
    /// 复制没成（细节是给人查的技术信息）：这次照旧用默认位置，下次启动再试
    Failed(String),
}

/// 环境 `env_dir` 放着色器缓存的文件夹
pub fn folder(env_dir: &Path) -> PathBuf {
    env_dir.join(FOLDER)
}

/// DXMT 默认放缓存的地方：Mac 的用户缓存文件夹下的 `dxmt`
pub fn old_root() -> Option<PathBuf> {
    extern "C" {
        fn confstr(name: c_int, buf: *mut c_char, len: usize) -> usize;
    }
    // <unistd.h>：_CS_DARWIN_USER_CACHE_DIR
    const CS_DARWIN_USER_CACHE_DIR: c_int = 65538;
    let mut buf = vec![0u8; 1024];
    // 安全：缓冲是我们的，长度照实给；返回值含结尾的 0，比缓冲大说明放不下
    let len = unsafe { confstr(CS_DARWIN_USER_CACHE_DIR, buf.as_mut_ptr().cast(), buf.len()) };
    if len == 0 || len > buf.len() {
        return None;
    }
    buf.truncate(len - 1);
    let dir = PathBuf::from(String::from_utf8(buf).ok()?);
    dir.is_absolute().then(|| dir.join("dxmt"))
}

/// 启动 `program`（Windows 路径或者 Mac 路径）以前：定 DXMT 的缓存放哪，第一次用时把旧的复制过来。
/// `user` 查用户自己设的变量（环境设置优先，再看启动 keainie 时的环境变量）；`old_root` 是 [`old_root`]（测试里换掉）
pub fn prepare(
    env_dir: &Path,
    prefix: &Path,
    program: &str,
    user: impl Fn(&str) -> Option<String>,
    old_root: Option<&Path>,
) -> Prepared {
    prepare_with(env_dir, prefix, program, user, old_root, &Words::default())
}

// ADR 0213：底层的文件、SQLite 错误保留原话，提示由启动它的命令交进来。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Words {
    pub create: String,
    pub write: String,
    pub link: String,
    pub copy: String,
    pub open: String,
    pub missing: String,
    pub memory: String,
    pub empty: String,
}

impl Default for Words {
    fn default() -> Self {
        Self {
            create: "创建文件夹 %1$@ 失败：%2$@".into(),
            write: "写入 %1$@ 失败：%2$@".into(),
            link: "建立硬链接 %1$@ 失败：%2$@".into(),
            copy: "复制 %1$@ 失败：%2$@".into(),
            open: "打开 %1$@ 失败：%2$@".into(),
            missing: "复制后 %1$@ 里少了 %2$@ 条".into(),
            memory: "内存不足".into(),
            empty: "查询没有返回记录：%@".into(),
        }
    }
}

use keainie_core::runlog::fill;

pub(crate) fn prepare_with(
    env_dir: &Path,
    prefix: &Path,
    program: &str,
    user: impl Fn(&str) -> Option<String>,
    old_root: Option<&Path>,
    words: &Words,
) -> Prepared {
    let keep = |outcome| Prepared { value: None, outcome };
    if user(VAR).is_some() {
        return keep(Outcome::UserChoice);
    }
    if user(SWITCH).as_deref() == Some("0") {
        return keep(Outcome::Off);
    }
    let dir = folder(env_dir);
    let Some(value) = dir.to_str().map(|d| format!("{d}/")) else {
        return keep(Outcome::Unusable);
    };
    if !dir.is_absolute() || value.encode_utf16().count() > MOST {
        return keep(Outcome::Unusable);
    }
    let ready = |outcome| Prepared { value: Some(value.clone()), outcome };
    if dir.join(MARK).exists() {
        return ready(Outcome::Ready);
    }
    match copy_old(&dir, prefix, program, old_root, words) {
        Ok(None) => ready(Outcome::Ready),
        Ok(Some((programs, entries))) => ready(Outcome::Copied { programs, entries }),
        Err(e) => keep(Outcome::Failed(e)),
    }
}

/// 把旧位置里这个环境有的程序的缓存复制进 `dir`，记下复制过了。没有要复制的答 `None`
fn copy_old(
    dir: &Path,
    prefix: &Path,
    program: &str,
    old_root: Option<&Path>,
    words: &Words,
) -> Result<Option<(usize, u64)>, String> {
    let io = |what: &str, p: &Path, e: std::io::Error| fill(what, &[&p.display().to_string(), &e.to_string()]);
    std::fs::create_dir_all(dir).map_err(|e| io(&words.create, dir, e))?;
    let sources = old_root.map(|root| sources(root, prefix, program)).unwrap_or_default();
    // 同一个 Metal 版本的几个旧库并进一个新库（DXMT 用给的位置时一个环境的程序共用一个库）
    let mut versions: BTreeMap<String, Vec<PathBuf>> = BTreeMap::new();
    for (_, files) in &sources {
        for f in files {
            let name = f.file_name().and_then(|n| n.to_str()).unwrap_or_default().to_string();
            versions.entry(name).or_default().push(f.clone());
        }
    }
    let mut entries = 0;
    for (name, files) in &versions {
        entries += copy_version(dir, name, files, words)?;
    }
    let programs: Vec<&str> = sources.iter().map(|(n, _)| n.as_str()).collect();
    let mark = dir.join(MARK);
    std::fs::write(&mark, format!("programs={}\nentries={entries}\n", programs.join(",")))
        .map_err(|e| io(&words.write, &mark, e))?;
    Ok((!sources.is_empty()).then_some((sources.len(), entries)))
}

/// 旧位置（`root/<exe 名>/shaders_<版本>.db`）里这个环境有的程序：在环境的 C 盘里找得到同名文件的，加上要启动的这个。
/// 答 (exe 名, 它的几个库)，按名字排好
fn sources(root: &Path, prefix: &Path, program: &str) -> Vec<(String, Vec<PathBuf>)> {
    let Ok(dirs) = std::fs::read_dir(root) else { return Vec::new() };
    let mut old: BTreeMap<String, Vec<(String, PathBuf)>> = BTreeMap::new();
    for d in dirs.flatten() {
        if !d.file_type().is_ok_and(|t| t.is_dir()) {
            continue;
        }
        let Some(name) = d.file_name().to_str().map(str::to_string) else { continue };
        let files = databases(&d.path());
        if !files.is_empty() {
            old.entry(name.to_lowercase()).or_default().push((name, d.path()));
        }
    }
    if old.is_empty() {
        return Vec::new();
    }
    let mut found = BTreeSet::new();
    let launched = program.rsplit(['\\', '/']).next().unwrap_or(program).to_lowercase();
    for name in [launched.clone(), format!("{launched}.exe")] {
        if old.contains_key(&name) {
            found.insert(name);
        }
    }
    let wanted: BTreeSet<&String> = old.keys().collect();
    find_files(&prefix.join("drive_c"), &wanted, &mut found);
    let mut out: Vec<(String, Vec<PathBuf>)> = Vec::new();
    for key in &found {
        for (name, path) in &old[key] {
            out.push((name.clone(), databases(path)));
        }
    }
    out
}

/// 文件夹里 DXMT 的库：`shaders_<数字>.db`
fn databases(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut out: Vec<PathBuf> = entries
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .filter(|e| {
            e.file_name()
                .to_str()
                .and_then(|n| n.strip_prefix("shaders_"))
                .and_then(|n| n.strip_suffix(".db"))
                .is_some_and(|v| !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit()))
        })
        .map(|e| e.path())
        .collect();
    out.sort();
    out
}

/// 在 `top` 下找名字（不分大小写）在 `wanted` 里的文件，找到的放进 `found`；都找到了就停。
/// 不跟符号链接（Wine 把「桌面」「文档」这些链到 Mac 的用户文件夹）
fn find_files(top: &Path, wanted: &BTreeSet<&String>, found: &mut BTreeSet<String>) {
    let mut stack = vec![top.to_path_buf()];
    while let Some(dir) = stack.pop() {
        if wanted.iter().all(|w| found.contains(*w)) {
            return;
        }
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for e in entries.flatten() {
            let Ok(kind) = e.file_type() else { continue };
            if kind.is_dir() {
                stack.push(e.path());
            } else if kind.is_file() {
                if let Some(name) = e.file_name().to_str().map(str::to_lowercase) {
                    if wanted.contains(&name) {
                        found.insert(name);
                    }
                }
            }
        }
    }
}

/// 把几个旧库 `files` 并成 `dir/name`：先写临时文件，核对过才挪成正式的名字（有了就不盖）。答新库里一共几条
fn copy_version(dir: &Path, name: &str, files: &[PathBuf], words: &Words) -> Result<u64, String> {
    let staging = dir.join(format!(".{name}.{}.part", std::process::id()));
    let target = dir.join(name);
    let clean = || {
        for p in [staging.clone(), staging.with_extension("part-journal")] {
            let _ = std::fs::remove_file(p);
        }
    };
    clean();
    let result = merge_into(&staging, files, words);
    let result = result.and_then(|entries| match std::fs::hard_link(&staging, &target) {
        Ok(()) => Ok(entries),
        // 已经有了（用户自己放的，或者别的启动先放了）：留着它
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Ok(entries),
        Err(e) => Err(fill(&words.link, &[&target.display().to_string(), &e.to_string()])),
    });
    clean();
    result
}

fn merge_into(staging: &Path, files: &[PathBuf], words: &Words) -> Result<u64, String> {
    {
        let db = Db::open(staging, OPEN_READWRITE | OPEN_CREATE, words)?;
        for file in files {
            let Err(first) = copy_from(&db, &read_only_uri(file)) else { continue };
            // 只读打不开 WAL 方式的库、旁边又没有 -wal、-shm 时（苹果的 SQLite 关库时留着它们，DXMT 的库一般都有）：
            // 主文件自己就是全部，拷一份读那一份，旧的照样不动
            let side = |end: &str| PathBuf::from(format!("{}{end}", file.display()));
            if side("-wal").exists() || side("-shm").exists() {
                return Err(format!("{}: {first}", file.display()));
            }
            let copy = PathBuf::from(format!("{}.source", staging.display()));
            let copied = std::fs::copy(file, &copy)
                .map_err(|e| fill(&words.copy, &[&file.display().to_string(), &e.to_string()]))
                .and_then(|_| copy_from(&db, &copy.display().to_string()));
            for end in ["", "-wal", "-shm", "-journal"] {
                let _ = std::fs::remove_file(format!("{}{end}", copy.display()));
            }
            copied.map_err(|e| format!("{}: {first}; {e}", file.display()))?;
        }
    }
    // 关掉写的那头再只读打开一次：完整，读得出来
    let check = Db::open(staging, OPEN_READONLY, words)?;
    let verdict = check.texts("PRAGMA integrity_check")?;
    if verdict != ["ok"] {
        return Err(format!("integrity_check: {}", verdict.join("; ")));
    }
    let mut entries = 0;
    for table in check.texts("SELECT name FROM sqlite_master WHERE type = 'table'")? {
        if is_cache_table(&table) {
            entries += check.number(&format!("SELECT count(*) FROM \"{table}\""))?.max(0) as u64;
        }
    }
    Ok(entries)
}

/// 把 `source`（文件名或者 URI）挂成 `old`，表都并进来，再摘掉
fn copy_from(db: &Db, source: &str) -> Result<(), String> {
    db.exec(&format!("ATTACH '{}' AS old", source.replace('\'', "''")))?;
    let copied = copy_tables(db);
    if copied.is_err() {
        let _ = db.exec("ROLLBACK");
    }
    let detached = db.exec("DETACH old");
    copied.and(detached)
}

/// 在一个事务里把 `old` 的每张缓存表并进 `main`（键一样的留先来的），核对旧的每个键都在
fn copy_tables(db: &Db) -> Result<(), String> {
    db.exec("BEGIN")?;
    for table in db.texts("SELECT name FROM old.sqlite_master WHERE type = 'table'")? {
        if !is_cache_table(&table) {
            continue;
        }
        // 和 DXMT 建的一样（cache.c）
        db.exec(&format!("CREATE TABLE IF NOT EXISTS main.\"{table}\" (key BLOB PRIMARY KEY, value BLOB NOT NULL)"))?;
        db.exec(&format!(
            "INSERT OR IGNORE INTO main.\"{table}\" (key, value) SELECT key, value FROM old.\"{table}\""
        ))?;
        let missing = db.number(&format!(
            "SELECT count(*) FROM old.\"{table}\" AS o WHERE NOT EXISTS (SELECT 1 FROM main.\"{table}\" AS m WHERE m.key = o.key)"
        ))?;
        if missing != 0 {
            return Err(fill(&db.1.missing, &[&table, &missing.to_string()]));
        }
    }
    db.exec("COMMIT")
}

/// DXMT 的表名：`cache_<数字>`（只认这样的，拼进 SQL 不用担心引号）
fn is_cache_table(name: &str) -> bool {
    name.strip_prefix("cache_").is_some_and(|v| !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit()))
}

/// 只读打开 `path` 的 SQLite URI（https://sqlite.org/uri.html）：除了字母数字和 `/._~-` 都写成 %XX，
/// 引号、问号、井号、空格、中文都不会被当成别的意思
fn read_only_uri(path: &Path) -> String {
    use std::os::unix::ffi::OsStrExt;
    let mut out = String::from("file:");
    for &b in path.as_os_str().as_bytes() {
        if b.is_ascii_alphanumeric() || b"/._~-".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out + "?mode=ro"
}

const OPEN_READONLY: c_int = 0x1;
const OPEN_READWRITE: c_int = 0x2;
const OPEN_CREATE: c_int = 0x4;
const OPEN_URI: c_int = 0x40;
const OPEN_NOMUTEX: c_int = 0x8000;
const SQLITE_OK: c_int = 0;
const SQLITE_ROW: c_int = 100;
const SQLITE_DONE: c_int = 101;

// macOS 自带的 libsqlite3，函数照 SDK 的 sqlite3.h
#[link(name = "sqlite3")]
extern "C" {
    fn sqlite3_open_v2(name: *const c_char, db: *mut *mut c_void, flags: c_int, vfs: *const c_char) -> c_int;
    fn sqlite3_close_v2(db: *mut c_void) -> c_int;
    fn sqlite3_busy_timeout(db: *mut c_void, ms: c_int) -> c_int;
    fn sqlite3_errmsg(db: *mut c_void) -> *const c_char;
    fn sqlite3_prepare_v2(
        db: *mut c_void,
        sql: *const c_char,
        bytes: c_int,
        stmt: *mut *mut c_void,
        tail: *mut *const c_char,
    ) -> c_int;
    fn sqlite3_step(stmt: *mut c_void) -> c_int;
    fn sqlite3_column_text(stmt: *mut c_void, column: c_int) -> *const c_char;
    fn sqlite3_column_int64(stmt: *mut c_void, column: c_int) -> i64;
    fn sqlite3_finalize(stmt: *mut c_void) -> c_int;
}

/// 一个 SQLite 连接（只在一条线程上用）
struct Db<'a>(*mut c_void, &'a Words);

impl<'a> Db<'a> {
    fn open(path: &Path, flags: c_int, words: &'a Words) -> Result<Self, String> {
        use std::os::unix::ffi::OsStrExt;
        let name = CString::new(path.as_os_str().as_bytes()).map_err(|e| e.to_string())?;
        let mut db = std::ptr::null_mut();
        // 安全：名字以 0 结尾；不管成不成 db 都要关（Drop）
        let rc = unsafe { sqlite3_open_v2(name.as_ptr(), &mut db, flags | OPEN_URI | OPEN_NOMUTEX, std::ptr::null()) };
        let db = Db(db, words);
        if rc != SQLITE_OK {
            return Err(fill(&words.open, &[&path.display().to_string(), &db.error()]));
        }
        // 旧库正被写着（锁住）时等一会儿，不马上算失败
        // 安全：连接开着
        unsafe { sqlite3_busy_timeout(db.0, 2000) };
        Ok(db)
    }

    fn error(&self) -> String {
        if self.0.is_null() {
            return fill(&self.1.memory, &[]);
        }
        // 安全：连接还在；返回的字符串归 SQLite 管，马上拷出来
        unsafe { CStr::from_ptr(sqlite3_errmsg(self.0)) }.to_string_lossy().into_owned()
    }

    /// 跑一句，把每一行头一列交给 `row`
    fn each(&self, sql: &str, mut row: impl FnMut(*mut c_void)) -> Result<(), String> {
        let text = CString::new(sql).map_err(|e| e.to_string())?;
        let mut stmt = std::ptr::null_mut();
        // 安全：连接开着，语句以 0 结尾；准备好的语句最后一定 finalize
        unsafe {
            if sqlite3_prepare_v2(self.0, text.as_ptr(), -1, &mut stmt, std::ptr::null_mut()) != SQLITE_OK {
                return Err(format!("{sql}: {}", self.error()));
            }
            let result = loop {
                match sqlite3_step(stmt) {
                    SQLITE_ROW => row(stmt),
                    SQLITE_DONE => break Ok(()),
                    _ => break Err(format!("{sql}: {}", self.error())),
                }
            };
            sqlite3_finalize(stmt);
            result
        }
    }

    fn exec(&self, sql: &str) -> Result<(), String> {
        self.each(sql, |_| {})
    }

    /// 每一行头一列的文字
    fn texts(&self, sql: &str) -> Result<Vec<String>, String> {
        let mut out = Vec::new();
        self.each(sql, |stmt| {
            // 安全：语句停在一行上；文字归 SQLite 管，马上拷出来
            let p = unsafe { sqlite3_column_text(stmt, 0) };
            if !p.is_null() {
                out.push(unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned());
            }
        })?;
        Ok(out)
    }

    /// 头一行头一列的数
    fn number(&self, sql: &str) -> Result<i64, String> {
        let mut out = None;
        // 安全：语句停在一行上
        self.each(sql, |stmt| out = out.or(Some(unsafe { sqlite3_column_int64(stmt, 0) })))?;
        out.ok_or_else(|| fill(&self.1.empty, &[sql]))
    }
}

impl Drop for Db<'_> {
    fn drop(&mut self) {
        // 安全：连接是我们开的，只关一次；空指针 SQLite 也认
        unsafe { sqlite3_close_v2(self.0) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    static TEST_WORDS: std::sync::LazyLock<Words> = std::sync::LazyLock::new(Words::default);

    fn temp(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("keainie-shader-cache-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// 照 DXMT 的样子建一个库：表 cache_<table>，几条 (key, value)，十六进制
    fn database(path: &Path, table: u32, rows: &[(&str, &str)]) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let db = Db::open(path, OPEN_READWRITE | OPEN_CREATE, &TEST_WORDS).unwrap();
        db.exec(&format!("CREATE TABLE cache_{table} (key BLOB PRIMARY KEY, value BLOB NOT NULL)")).unwrap();
        for (k, v) in rows {
            db.exec(&format!("INSERT INTO cache_{table} VALUES (x'{k}', x'{v}')")).unwrap();
        }
    }

    fn rows(path: &Path, table: u32) -> Vec<String> {
        let db = Db::open(path, OPEN_READONLY, &TEST_WORDS).unwrap();
        db.texts(&format!("SELECT hex(key) || '=' || hex(value) FROM cache_{table} ORDER BY key")).unwrap()
    }

    fn nobody(_: &str) -> Option<String> {
        None
    }

    #[test]
    fn the_users_own_choice_wins() {
        let root = temp("choice");
        let set = |name: &str| (name == VAR).then(|| "/elsewhere/".to_string());
        let off = |name: &str| (name == SWITCH).then(|| "0".to_string());
        let prefix = root.join("env/prefix");
        assert_eq!(
            prepare(&root.join("env"), &prefix, "x.exe", set, None),
            Prepared { value: None, outcome: Outcome::UserChoice }
        );
        assert_eq!(
            prepare(&root.join("env"), &prefix, "x.exe", off, None),
            Prepared { value: None, outcome: Outcome::Off }
        );
        assert!(!folder(&root.join("env")).exists());
        // DXMT 读不全的路径照默认
        let long = root.join("a".repeat(250));
        assert_eq!(prepare(&long, &prefix, "x.exe", nobody, None).outcome, Outcome::Unusable);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn nothing_old_switches_right_away() {
        let root = temp("empty");
        let env = root.join("env");
        let got = prepare(&env, &env.join("prefix"), "x.exe", nobody, Some(&root.join("old")));
        assert_eq!(got, Prepared { value: Some(format!("{}/", folder(&env).display())), outcome: Outcome::Ready });
        assert!(folder(&env).join(MARK).exists());
        assert_eq!(prepare(&env, &env.join("prefix"), "x.exe", nobody, None).outcome, Outcome::Ready);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn old_caches_of_programs_in_the_environment_come_along() {
        let root = temp("copy");
        let (old, env) = (root.join("old dxmt"), root.join("env"));
        let prefix = env.join("prefix");
        // 环境里有 Game.exe（不同大小写）、other.exe；stranger.exe 只在链到外面的文件夹里，不算
        for f in ["drive_c/Games/Game.exe", "drive_c/x/y/other.exe"] {
            std::fs::create_dir_all(prefix.join(f).parent().unwrap()).unwrap();
            std::fs::write(prefix.join(f), b"MZ").unwrap();
        }
        std::fs::create_dir_all(root.join("outside")).unwrap();
        std::fs::write(root.join("outside/stranger.exe"), b"MZ").unwrap();
        std::os::unix::fs::symlink(root.join("outside"), prefix.join("drive_c/Desktop")).unwrap();
        database(&old.join("game.exe/shaders_7.db"), 32, &[("01", "aa"), ("02", "bb")]);
        database(&old.join("game.exe/shaders_9.db"), 32, &[("09", "99")]);
        database(&old.join("other.exe/shaders_7.db"), 32, &[("02", "ff"), ("03", "cc")]);
        database(&old.join("stranger.exe/shaders_7.db"), 32, &[("04", "dd")]);
        database(&old.join("launched.exe/shaders_7.db"), 31, &[("05", "ee")]);
        std::fs::write(old.join("game.exe/notes.txt"), b"not a cache").unwrap();
        let before = std::fs::read(old.join("game.exe/shaders_7.db")).unwrap();

        let got = prepare(&env, &prefix, r"D:\elsewhere\Launched.exe", nobody, Some(&old));
        assert_eq!(got.outcome, Outcome::Copied { programs: 3, entries: 5 });
        assert_eq!(got.value, Some(format!("{}/", folder(&env).display())));
        let new = folder(&env);
        // 键一样的留先来的（按名字 game.exe 在 other.exe 前）；版本不同的表都留着
        assert_eq!(rows(&new.join("shaders_7.db"), 32), ["01=AA", "02=BB", "03=CC"]);
        assert_eq!(rows(&new.join("shaders_7.db"), 31), ["05=EE"]);
        assert_eq!(rows(&new.join("shaders_9.db"), 32), ["09=99"]);
        let mut left: Vec<String> =
            std::fs::read_dir(&new).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        left.sort();
        assert_eq!(left, [MARK, "shaders_7.db", "shaders_9.db"], "临时文件都收拾了");
        // 旧的一个字节都没动
        assert_eq!(std::fs::read(old.join("game.exe/shaders_7.db")).unwrap(), before);
        assert_eq!(rows(&old.join("stranger.exe/shaders_7.db"), 32), ["04=DD"]);
        // 第二次不再复制
        database(&old.join("game.exe/shaders_7.db").with_file_name("shaders_8.db"), 32, &[("08", "88")]);
        assert_eq!(prepare(&env, &prefix, "game.exe", nobody, Some(&old)).outcome, Outcome::Ready);
        assert!(!new.join("shaders_8.db").exists());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn rows_still_in_the_write_ahead_log_are_copied() {
        // Codex T-234 实测：只拷主文件会丢还在 WAL 里的；这里写的那头一直开着
        let root = temp("wal");
        let (old, env) = (root.join("old"), root.join("env"));
        let file = old.join("game.exe/shaders_7.db");
        database(&file, 32, &[]);
        let writer = Db::open(&file, OPEN_READWRITE, &TEST_WORDS).unwrap();
        assert_eq!(writer.texts("PRAGMA journal_mode=WAL").unwrap(), ["wal"]);
        writer.exec("INSERT INTO cache_32 VALUES (x'01', x'aa')").unwrap();
        writer.exec("PRAGMA wal_checkpoint(TRUNCATE)").unwrap();
        writer.exec("INSERT INTO cache_32 VALUES (x'02', x'bb')").unwrap();
        // 只拷主文件：少一条（WAL 方式的库没有 -shm 只读打不开，读写打开）
        std::fs::copy(&file, root.join("plain.db")).unwrap();
        let plain = Db::open(&root.join("plain.db"), OPEN_READWRITE, &TEST_WORDS).unwrap();
        assert_eq!(plain.texts("SELECT hex(key) FROM cache_32").unwrap(), ["01"]);
        drop(plain);
        let got = prepare(&env, &env.join("prefix"), "game.exe", nobody, Some(&old));
        assert_eq!(got.outcome, Outcome::Copied { programs: 1, entries: 2 });
        assert_eq!(rows(&folder(&env).join("shaders_7.db"), 32), ["01=AA", "02=BB"]);
        drop(writer);
        // 旁边没有 -wal、-shm 的 WAL 方式的库（比如拷过来的）：只读打不开，拷一份读
        let alone = root.join("old2/game.exe/shaders_7.db");
        std::fs::create_dir_all(alone.parent().unwrap()).unwrap();
        std::fs::copy(root.join("plain.db"), &alone).unwrap();
        let env2 = root.join("env2");
        let got = prepare(&env2, &env2.join("prefix"), "game.exe", nobody, Some(&root.join("old2")));
        assert_eq!(got.outcome, Outcome::Copied { programs: 1, entries: 1 });
        let mut left: Vec<String> = std::fs::read_dir(alone.parent().unwrap())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        left.sort();
        assert_eq!(left, ["shaders_7.db"], "旧位置没多出文件");
        let mut made: Vec<String> = std::fs::read_dir(folder(&env2))
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        made.sort();
        assert_eq!(made, [MARK, "shaders_7.db"]);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn failed_copy_uses_the_supplied_words() {
        let root = temp("words");
        let path = root.join("100% %2$@ 雪😀");
        std::fs::write(&path, b"").unwrap();
        let words = Words { create: "%2$@ / %1$@".into(), ..Words::default() };
        let got = prepare_with(&path, &root, "a.exe", nobody, None, &words);
        assert!(matches!(got.outcome, Outcome::Failed(s) if s.ends_with(&format!(" / {}", folder(&path).display()))));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_broken_old_cache_keeps_the_default_and_tries_again() {
        let root = temp("broken");
        let (old, env) = (root.join("old"), root.join("env"));
        std::fs::create_dir_all(old.join("game.exe")).unwrap();
        std::fs::write(old.join("game.exe/shaders_7.db"), vec![0x5a; 4096]).unwrap();
        let got = prepare(&env, &env.join("prefix"), "game.exe", nobody, Some(&old));
        assert_eq!(got.value, None);
        assert!(matches!(got.outcome, Outcome::Failed(_)), "{got:?}");
        let left: Vec<_> = std::fs::read_dir(folder(&env)).unwrap().collect();
        assert!(left.is_empty(), "没有记号、没有临时文件：{left:?}");
        assert_eq!(std::fs::read(old.join("game.exe/shaders_7.db")).unwrap(), vec![0x5a; 4096]);
        // 修好了下次就成
        std::fs::remove_file(old.join("game.exe/shaders_7.db")).unwrap();
        database(&old.join("game.exe/shaders_7.db"), 32, &[("01", "aa")]);
        let got = prepare(&env, &env.join("prefix"), "game.exe", nobody, Some(&old));
        assert_eq!(got.outcome, Outcome::Copied { programs: 1, entries: 1 });
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn odd_characters_in_paths_stay_part_of_the_name() {
        let root = temp("odd");
        let old = root.join("旧 缓存?#%'");
        database(&old.join("game.exe/shaders_7.db"), 32, &[("01", "aa")]);
        assert!(read_only_uri(&old).ends_with("%E7%BC%93%E5%AD%98%3F%23%25%27?mode=ro"));
        let env = root.join("env");
        let got = prepare(&env, &env.join("prefix"), "game.exe", nobody, Some(&old));
        assert_eq!(got.outcome, Outcome::Copied { programs: 1, entries: 1 });
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn the_default_place_is_the_users_cache_folder() {
        let root = old_root().expect("Mac 上总有用户缓存文件夹");
        assert!(root.is_absolute() && root.ends_with("dxmt"), "{}", root.display());
        assert!(root.parent().unwrap().is_dir());
    }
}
