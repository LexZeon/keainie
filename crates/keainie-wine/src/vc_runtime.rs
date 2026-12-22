//! VC 运行库（14.x 这一族，「Visual C++ 2015-2022」）先用原版：安装程序装进系统文件夹的、程序自己带在旁边的，都算原版。
//!
//! 真 Windows 上没有「内置的一份」：装了哪份就用哪份，新的顶替旧的（微软的文档「C++ binary compatibility between
//! Visual Studio versions」：14.x 各版二进制兼容，装的运行库要不旧于程序用的工具集）。Wine 默认先用自己内置的，
//! 哪怕系统文件夹里那份已经被安装程序换成原版：程序按文件读版本，读到的也是内置那份，比刚装的旧，就报「缺运行库」，装多少遍都一样
//! （2026-12-19 在影之刃零的启动器上量到，内置 14.42，装的 14.52）。
//!
//! 所以往每个环境的注册表里写一次「先原版，后内置」（`HKCU\Software\Wine\DllOverrides`，winecfg 的「函数库」页改的就是它，
//! 用户看得见、改得了、删得掉）。没有原版的环境照旧用内置的：系统文件夹里那份带着内置的记号，Wine 认得。
//!
//! 不用环境变量 `WINEDLLOVERRIDES` 说：它压过注册表，又被一路继承，Steam 开着时用户在 winecfg 里新设的，从 Steam 里开的游戏就不听。
//! 写在注册表里，次序由 Wine 排：环境变量、只给这个程序设的、整个环境的。
//!
//! 用户自己设过的优先，靠两条：
//! - 整个环境里设过的那几个不写，写过一次的不再写（用户删掉了就是不要）；
//! - 名字前面带星号的（winetricks 这么写）Wine 另算一条。64 位程序的 system32 里先找不带星号的，会先找到我们写的那条；
//!   32 位程序的 syswow64 和程序旁边的一样，先找带星号的，碍不着。所以环境变量里带星号的，补一条不带的；
//!   注册表里只给一个程序设的带星号的，在那个程序下面补一条不带星号、值一样的。
//!
//! 还管不到的：我们写过以后，用户才在注册表里加、改带星号的（winecfg 不加星号，要手工或者用 winetricks）。
//! 只影响 64 位程序用 system32 里的那份；32 位程序的、程序旁边带的都听用户的。

use std::path::{Path, PathBuf};

use crate::chromium::{unescape, value};

/// 这一族里 Wine 有内置的。没有内置的（比如 vcamp140）本来就只会用原版，不用写；以后 Wine 加了再补，已有的环境会补写新的那个
pub(crate) const LIBRARIES: [&str; 10] = [
    "concrt140",
    "msvcp140",
    "msvcp140_1",
    "msvcp140_2",
    "msvcp140_atomic_wait",
    "msvcp140_codecvt_ids",
    "vccorlib140",
    "vcomp140",
    "vcruntime140",
    "vcruntime140_1",
];

/// 记着替这个环境写过哪几个库的文件，和 `prefix` 放在一起。不靠注册表认：用户删掉我们写的那条以后要认得出来
pub fn stamp(prefix: &Path) -> PathBuf {
    prefix.with_file_name("vc-runtime-preferred")
}

/// 还没替这个环境写过的库
fn pending(prefix: &Path) -> Vec<&'static str> {
    let done = std::fs::read_to_string(stamp(prefix)).unwrap_or_default();
    LIBRARIES.into_iter().filter(|l| !done.lines().any(|d| d == *l)).collect()
}

/// 这个环境都写过了
pub fn settled(prefix: &Path) -> bool {
    pending(prefix).is_empty()
}

/// 记下都写过了（用户自己设过、没写的也算）
pub fn settle(prefix: &Path) -> std::io::Result<()> {
    std::fs::write(stamp(prefix), LIBRARIES.join("\n") + "\n")
}

/// 要写进环境的几条，`reg add` 的参数
pub fn adds(prefix: &Path) -> Vec<Vec<String>> {
    let pending = pending(prefix);
    if pending.is_empty() {
        return Vec::new();
    }
    let user_reg = std::fs::read(prefix.join("user.reg")).unwrap_or_default();
    let set = set_by_user(&String::from_utf8_lossy(&user_reg));
    let mut adds = Vec::new();
    for library in pending {
        let set: Vec<_> = set.iter().filter(|s| s.library == library).collect();
        if set.iter().any(|s| s.key.eq_ignore_ascii_case(EVERYWHERE)) {
            continue;
        }
        // 只给一个程序设的，不带星号的 Wine 自己会先看它；只有带星号的，补一条不带的
        let alone = set.iter().filter(|s| s.starred && !set.iter().any(|other| !other.starred && other.key == s.key));
        let copies: Option<Vec<_>> = alone.map(|s| Some(add(&s.key, library, s.order.as_deref()?))).collect();
        // 有抄不了的，这个库就整个环境都不写，免得盖过用户设的
        if let Some(copies) = copies {
            adds.extend(copies);
            adds.push(add(EVERYWHERE, library, "native,builtin"));
        }
    }
    adds
}

fn add(key: &str, library: &str, order: &str) -> Vec<String> {
    ["reg", "add", &format!(r"HKCU\{key}"), "/v", library, "/d", order, "/f"].map(String::from).into()
}

/// 给整个环境设的在这个键下面；只给一个程序设的在 `Software\Wine\AppDefaults\程序\DllOverrides`
const EVERYWHERE: &str = r"Software\Wine\DllOverrides";

/// 用户在注册表里设过的一条
struct Set {
    key: String,
    /// 名字前面带星号
    starred: bool,
    /// 小写，去掉星号。`.dll` 不去：注册表里写成 `msvcp140.dll` 的 Wine 不认（它只给环境变量里的去掉），等于没设过
    library: String,
    /// 设成什么。`None` 是抄不了：不是普通的字符串，或者键名里有英文以外的字（`reg import` 按 Wine 的代码页读，会读错）
    order: Option<String>,
}

fn set_by_user(user_reg: &str) -> Vec<Set> {
    let mut key = None;
    let mut found = Vec::new();
    for line in user_reg.lines() {
        if let Some(rest) = line.strip_prefix('[') {
            // 键名里的中括号写成 `\[`、`\]`，后面只跟一个时间：从最后一个 `]` 切
            let name = unescape(rest.rsplit_once(']').map_or("", |(name, _)| name));
            let lower = name.to_ascii_lowercase();
            let one_program = lower.starts_with(r"software\wine\appdefaults\") && lower.ends_with(r"\dlloverrides");
            key = (one_program || name.eq_ignore_ascii_case(EVERYWHERE)).then_some(name);
        } else if let (Some(key), Some((name, data))) = (&key, value(line)) {
            let (starred, library) = split_star(&name.to_ascii_lowercase());
            let order =
                data.strip_prefix('"').and_then(|d| d.strip_suffix('"')).filter(|_| key.is_ascii()).map(unescape);
            found.push(Set { key: key.clone(), starred, library, order });
        }
    }
    found
}

/// 名字带不带星号，和去掉星号以后的
fn split_star(name: &str) -> (bool, String) {
    let rest = name.strip_prefix('*');
    (rest.is_some(), rest.unwrap_or(name).to_string())
}

/// 启动程序时 `WINEDLLOVERRIDES` 的值：`said` 是 Keainie 要设的（或者用户给这个环境设的），`shell` 是用户在终端里设的。
/// 同名的后写的算数，所以终端里的放最后；都没有就不设
pub fn overrides(said: Option<String>, shell: Option<String>) -> Option<String> {
    let parts: Vec<_> = [said, shell].into_iter().flatten().collect();
    let filled: Vec<_> = parts.iter().filter(|p| !p.is_empty()).map(String::as_str).collect();
    (!parts.is_empty()).then(|| spelled_out(&filled.join(";")))
}

/// 带星号的库补一条不带星号的，不然 64 位程序在 system32 里会先找到注册表里我们写的那条。
/// 格式照 Wine：`;` 隔开几段，每段 `名字,名字=次序`，名字之间也可以是空格、制表符，不分大小写，带不带 `.dll` 都认
fn spelled_out(said: &str) -> String {
    let (mut starred, mut plain) = (Vec::new(), Vec::new());
    for (names, order) in said.split(';').filter_map(|part| part.split_once('=')) {
        for name in names.split([',', ' ', '\t']).map(str::to_ascii_lowercase) {
            let (star, name) = split_star(name.strip_suffix(".dll").unwrap_or(&name));
            if !star {
                plain.push(name);
            } else if LIBRARIES.contains(&name.as_str()) {
                starred.push((name, order));
            }
        }
    }
    let mut out = said.to_string();
    for (name, order) in starred.iter().filter(|(name, _)| !plain.contains(name)) {
        out += &format!(";{name}={order}");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const GLOBAL: &str = r"Software\Wine\DllOverrides";

    fn of(program: &str) -> String {
        format!(r"Software\Wine\AppDefaults\{program}\DllOverrides")
    }

    /// 一个环境：`live` 是服务端里的注册表（马上生效），`user.reg` 是它上次存盘的样子
    struct Env {
        root: std::path::PathBuf,
        live: std::collections::BTreeMap<(String, String), String>,
    }

    impl Env {
        fn new(tag: &str) -> Self {
            let root = std::env::temp_dir().join(format!("keainie-vc-runtime-{tag}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&root);
            std::fs::create_dir_all(root.join("prefix")).unwrap();
            Self { root, live: Default::default() }
        }

        fn set(&mut self, key: &str, name: &str, value: &str) {
            self.live.insert((key.to_lowercase(), name.to_lowercase()), value.into());
        }

        /// 服务端存盘，照 Wine 写文件的样子转义
        fn save(&self) {
            let mut text = String::from("WINE REGISTRY Version 2\n");
            let escape = |c: char| match c {
                '\\' | '[' | ']' => format!("\\{c}"),
                _ if c.is_ascii() => c.into(),
                _ => format!("\\x{:04x}", u32::from(c)),
            };
            for ((key, name), value) in &self.live {
                let key: String = key.chars().map(escape).collect();
                text += &format!("\n[{key}] 1797026009\n#time=1dd896c427b48d4\n\"{name}\"=\"{value}\"\n");
            }
            std::fs::write(self.root.join("prefix/user.reg"), text).unwrap();
        }

        /// 由 Keainie 启动一个程序：该写进注册表的先写（Wine 的 `reg` 改的是服务端里的），
        /// 返回它（和它再启动的程序）拿到的 `WINEDLLOVERRIDES`
        fn launch(&mut self, shell: Option<&str>) -> String {
            let prefix = self.root.join("prefix");
            for add in adds(&prefix) {
                assert!(add.iter().all(|a| a.is_ascii()), "英文以外的字 `reg import` 会读错：{add:?}");
                let add: Vec<_> = add.iter().map(String::as_str).collect();
                let ["reg", "add", key, "/v", name, "/d", value, "/f"] = add[..] else { panic!("{add:?}") };
                self.set(key.strip_prefix(r"HKCU\").unwrap(), name, value);
            }
            settle(&prefix).unwrap();
            assert!(settled(&prefix) && adds(&prefix).is_empty());
            overrides(None, shell.map(Into::into)).unwrap_or_default()
        }

        /// 照 Wine 的次序找：每个名字先看环境变量（名字去掉 `.dll`），再看给这个程序设的，再看整个环境的（都不去）。
        /// `starred_first`：先找带星号的名字。程序旁边的、32 位程序的 syswow64 里的是这样；64 位程序的 system32 里的反过来
        fn order(&self, var: &str, program: &str, library: &str, starred_first: bool) -> &'static str {
            let mut names = [library.to_string(), format!("*{library}")];
            if starred_first {
                names.reverse();
            }
            let in_var = |name: &str| {
                let mut found = None;
                for (names, order) in var.split(';').filter_map(|e| e.split_once('=')) {
                    let bare = |n: &str| n.to_lowercase().trim_end_matches(".dll").to_string();
                    if names.split([',', ' ', '\t']).any(|n| bare(n) == name) {
                        found = Some(order.to_string());
                    }
                }
                found
            };
            let in_reg = |key: &str, name: &str| self.live.get(&(key.to_lowercase(), name.to_string())).cloned();
            let said = names
                .iter()
                .find_map(|name| in_var(name).or_else(|| in_reg(&of(program), name)).or_else(|| in_reg(GLOBAL, name)));
            match said.unwrap_or_default().chars().next() {
                Some('n') => "原版",
                _ => "内置",
            }
        }
    }

    impl Drop for Env {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    /// 没人设过：装在系统文件夹里的（64 位、32 位）、程序旁边带的都先用原版
    #[test]
    fn the_original_comes_first() {
        let mut env = Env::new("first");
        let var = env.launch(None);
        for library in LIBRARIES {
            assert_eq!(env.order(&var, "game.exe", library, false), "原版", "{library}");
            assert_eq!(env.order(&var, "game.exe", library, true), "原版", "{library}");
        }
        assert_eq!(env.order(&var, "game.exe", "d3d11", false), "内置");
    }

    /// 终端里写的名字带不带星号、带不带 .dll、大小写怎样，都算数
    #[test]
    fn the_shell_has_the_last_word_however_the_name_is_written() {
        for said in ["msvcp140=b", "*msvcp140=b", "MSVCP140.dll=b", "x=n;vcomp140 *MSVCP140.DLL=b"] {
            let mut env = Env::new("shell");
            let var = env.launch(Some(said));
            for starred_first in [false, true] {
                assert_eq!(
                    env.order(&var, "game.exe", "msvcp140", starred_first),
                    "内置",
                    "{said}，先找带星号的 {starred_first}：{var}"
                );
            }
            assert_eq!(env.order(&var, "game.exe", "vcruntime140", false), "原版", "{said}");
        }
    }

    /// Steam 开着的时候在 winecfg 里设，从 Steam 里再开的游戏就照新设的（它继承的是 Steam 的环境变量，注册表也还没存盘）
    #[test]
    fn settings_made_while_a_program_runs_count_at_once() {
        for key in [GLOBAL.to_string(), of("game.exe")] {
            let mut env = Env::new("running");
            env.save();
            let steam = env.launch(None);
            env.set(&key, "msvcp140", "builtin");
            assert_eq!(env.order(&steam, "game.exe", "msvcp140", false), "内置", "{key}");
            assert_eq!(env.order(&steam, "game.exe", "msvcp140", true), "内置", "{key}");
            // 用 keainie 再开一个，读到的还是没存盘以前的文件
            let again = env.launch(None);
            assert_eq!(env.order(&again, "game.exe", "msvcp140", false), "内置", "{key}");
        }
    }

    /// 只给一个程序设的，对它算数（名字里有中括号的也是），别的程序照样先用原版
    #[test]
    fn a_setting_for_one_program_stays_with_it() {
        for program in ["Game [v1].exe", "old.exe"] {
            let mut env = Env::new("one");
            env.set(&of(program), "msvcp140", "builtin");
            env.save();
            let var = env.launch(None);
            assert_eq!(env.order(&var, program, "msvcp140", false), "内置", "{program}");
            assert_eq!(env.order(&var, "launcher.exe", "msvcp140", false), "原版", "给 {program} 设的管到了别的程序");
        }
    }

    /// 用户以前就给整个环境设过的不写：带星号的、不带的、大小写不同的都算；同名的键在别处的不算。
    /// 名字写成带 .dll 的 Wine 不认，等于没设过，照样写我们那条
    #[test]
    fn libraries_the_user_set_are_left_alone() {
        let mut env = Env::new("set");
        env.set(GLOBAL, "*msvcp140", "builtin");
        env.set(GLOBAL, "VCRUNTIME140", "builtin");
        env.set(GLOBAL, "vcomp140.dll", "builtin");
        env.set(GLOBAL, "d3d11", "native");
        env.set(r"Software\Other\DllOverrides", "concrt140", "builtin");
        env.save();
        let written: Vec<_> = adds(&env.root.join("prefix")).into_iter().map(|a| a[4].clone()).collect();
        assert_eq!(written.len(), LIBRARIES.len() - 2, "{written:?}");
        assert!(["concrt140", "msvcp140_1", "vcomp140"].iter().all(|l| written.contains(&l.to_string())));
        assert_eq!(env.order("", "game.exe", "vcomp140", false), "内置", "带 .dll 的不认，这时还是 Wine 默认的");
        let var = env.launch(None);
        for starred_first in [false, true] {
            assert_eq!(env.order(&var, "game.exe", "vcomp140", starred_first), "原版", "先找带星号的 {starred_first}");
            for library in ["msvcp140", "vcruntime140"] {
                assert_eq!(
                    env.order(&var, "game.exe", library, starred_first),
                    "内置",
                    "{library}，先找带星号的 {starred_first}"
                );
            }
        }
    }

    /// 只给一个程序设的、带星号的：对它照样算数，别的程序仍先用原版
    #[test]
    fn a_starred_setting_for_one_program_still_counts() {
        for program in ["Game [v1].exe", "old.exe"] {
            let mut env = Env::new("starred");
            env.set(&of(program), "*msvcp140", "builtin");
            env.save();
            let var = env.launch(None);
            for starred_first in [false, true] {
                let order = |program: &str, library: &str| env.order(&var, program, library, starred_first);
                assert_eq!(order(program, "msvcp140"), "内置", "{program}，先找带星号的 {starred_first}");
                assert_eq!(order("launcher.exe", "msvcp140"), "原版", "给 {program} 设的管到了别的程序");
                assert_eq!(order(program, "vcruntime140"), "原版", "{program}");
            }
        }
    }

    /// 同一个程序两种写法都设了的，两条都照用户的，不改
    #[test]
    fn both_spellings_for_one_program_stay_as_they_are() {
        let mut env = Env::new("both");
        env.set(&of("old.exe"), "*msvcp140", "builtin");
        env.set(&of("old.exe"), "msvcp140", "native");
        env.save();
        let var = env.launch(None);
        assert_eq!(env.order(&var, "old.exe", "msvcp140", false), "原版");
        assert_eq!(env.order(&var, "old.exe", "msvcp140", true), "内置");
        assert_eq!(env.order(&var, "launcher.exe", "msvcp140", false), "原版");
    }

    /// 键名里有中文的抄不了（`reg import` 会读错），那个库就整个环境都不写，用户给它设的照样算数；别的库照写
    #[test]
    fn a_program_name_that_cannot_be_imported_keeps_its_setting() {
        let mut env = Env::new("chinese");
        env.set(&of("游戏.exe"), "*msvcp140", "builtin");
        env.save();
        let var = env.launch(None);
        for starred_first in [false, true] {
            assert_eq!(env.order(&var, "游戏.exe", "msvcp140", starred_first), "内置");
            assert_eq!(env.order(&var, "游戏.exe", "vcruntime140", starred_first), "原版");
        }
    }

    /// 只写一次：用户在 winecfg 里删掉我们写的那条，下回启动不再写回去
    #[test]
    fn what_the_user_removes_stays_removed() {
        let mut env = Env::new("removed");
        env.launch(None);
        env.live.remove(&(GLOBAL.to_lowercase(), "msvcp140".into())).unwrap();
        env.save();
        let var = env.launch(None);
        assert_eq!(env.order(&var, "game.exe", "msvcp140", false), "内置");
        assert_eq!(env.order(&var, "game.exe", "vcruntime140", false), "原版");
        // 以后这一族里多了新的，只补新的那个
        let prefix = env.root.join("prefix");
        std::fs::write(stamp(&prefix), LIBRARIES[1..].join("\n")).unwrap();
        env.live.clear();
        env.save();
        let written: Vec<_> = adds(&prefix).into_iter().map(|a| a[4].clone()).collect();
        assert_eq!(written, [LIBRARIES[0]]);
    }

    /// 几处合在一起：Keainie 要设的在前，用户在终端里设的在最后；没人要设就不设
    #[test]
    fn shell_overrides_come_last() {
        let of = |said: Option<&str>, shell: Option<&str>| overrides(said.map(Into::into), shell.map(Into::into));
        assert_eq!(of(None, None), None);
        assert_eq!(of(Some("mscoree,mshtml="), None).unwrap(), "mscoree,mshtml=");
        assert_eq!(of(Some("mscoree="), Some("msvcp140=b;x=n")).unwrap(), "mscoree=;msvcp140=b;x=n");
        // 特地设成空的也是设了：不能让终端里的漏进来
        assert_eq!(of(Some(""), None).unwrap(), "");
        assert_eq!(of(None, Some("*x=n;*msvcp140=b")).unwrap(), "*x=n;*msvcp140=b;msvcp140=b");
        assert_eq!(of(None, Some("x\t*msvcp140=b")).unwrap(), "x\t*msvcp140=b;msvcp140=b");
        // 两种写法都写了的，照用户写的
        assert_eq!(of(None, Some("*msvcp140=b;msvcp140=n")).unwrap(), "*msvcp140=b;msvcp140=n");
    }
}
