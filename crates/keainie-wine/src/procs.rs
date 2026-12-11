//! 找环境里正在运行的 Wine 进程（macOS 的进程表，不启动 Wine）。
//!
//! 用途：有的程序会启动一个同名的新进程接手，自己以非零退出码结束（Steam 更新后重启，退出码 42）。
//! `keainie run` 在程序非零退出时看看有没有这样的接手进程，有就等它结束，不报失败（B32，ADR 0034）。
//!
//! 每个 Wine 进程的 unix 环境里有 `WINEPREFIX`（由 keainie 设好、一路继承），argv[0] 是 Windows 程序路径。
//! 用 `sysctl(KERN_PROCARGS2)` 读：同一用户的进程允许读，只是几次系统调用。

use std::path::Path;

/// 从程序路径（unix 或 Windows 形式）取不带 `.exe` 的小写文件名，用来比较是不是同一个程序。
pub fn exe_stem(path: &str) -> String {
    let name = path.rsplit(['\\', '/']).next().unwrap_or(path).to_ascii_lowercase();
    name.strip_suffix(".exe").map(str::to_string).unwrap_or(name)
}

/// 解析 `KERN_PROCARGS2` 的结果：`argc`（i32），可执行文件路径，若干 `\0`，`argc` 个参数，然后是环境变量。
/// Wine 会就地改写 argv（去掉加载器那一项、把 argv[0] 换成 Windows 路径），参数后面会多出空串，
/// 所以环境变量取后面所有非空的串（末尾 macOS 自己加的几项也在里面，不影响按名字找）。
pub fn parse_procargs(data: &[u8]) -> Option<(Vec<String>, Vec<String>)> {
    let argc = i32::from_ne_bytes(data.get(..4)?.try_into().ok()?);
    if argc < 0 {
        return None;
    }
    let rest = &data[4..];
    let exec_end = rest.iter().position(|b| *b == 0)?;
    let mut i = exec_end;
    while rest.get(i) == Some(&0) {
        i += 1;
    }
    let mut strings = rest[i..].split(|b| *b == 0).map(|s| String::from_utf8_lossy(s).into_owned());
    let argv: Vec<String> = strings.by_ref().take(argc as usize).collect();
    if argv.len() != argc as usize {
        return None;
    }
    let env = strings.filter(|s| !s.is_empty()).collect();
    Some((argv, env))
}

/// `KERN_PROCARGS2` 结果里的可执行文件路径（参数和环境变量前面那一项）。
pub fn exec_path(data: &[u8]) -> Option<String> {
    let rest = data.get(4..)?;
    let end = rest.iter().position(|b| *b == 0)?;
    Some(String::from_utf8_lossy(&rest[..end]).into_owned())
}

/// 可执行文件在 `dir` 下面的进程的 pid（比如某个运行时里的 wine、wineserver）。
pub fn running_from(dir: &Path) -> Vec<u32> {
    sys::all_pids()
        .into_iter()
        .filter(|pid| sys::procargs(*pid).and_then(|d| exec_path(&d)).is_some_and(|p| Path::new(&p).starts_with(dir)))
        .collect()
}

/// 这个进程是不是这个环境里、这个程序的一个实例。
pub fn is_instance(argv: &[String], env: &[String], prefix: &Path, stem: &str) -> bool {
    let want = format!("WINEPREFIX={}", prefix.display());
    env.contains(&want) && argv.first().is_some_and(|a0| exe_stem(a0) == stem)
}

/// 环境里正在运行的、程序名（不分大小写、不管 `.exe`）和 `program` 一样的 Wine 进程的 pid。
pub fn instances(prefix: &Path, program: &str) -> Vec<u32> {
    let stem = exe_stem(program);
    sys::all_pids()
        .into_iter()
        .filter(|pid| {
            sys::procargs(*pid)
                .and_then(|d| parse_procargs(&d))
                .is_some_and(|(argv, env)| is_instance(&argv, &env, prefix, &stem))
        })
        .collect()
}

#[cfg(target_os = "macos")]
mod sys {
    use std::os::raw::{c_int, c_uint, c_void};

    extern "C" {
        // libproc（在 libSystem 里）
        fn proc_listallpids(buffer: *mut c_void, buffersize: c_int) -> c_int;
        fn sysctl(
            name: *mut c_int,
            namelen: c_uint,
            oldp: *mut c_void,
            oldlenp: *mut usize,
            newp: *mut c_void,
            newlen: usize,
        ) -> c_int;
    }

    const CTL_KERN: c_int = 1;
    const KERN_PROCARGS2: c_int = 49;

    pub fn all_pids() -> Vec<u32> {
        // 进程数会变，留出余量；不够就加倍再试。
        let mut cap = 4096usize;
        loop {
            let mut buf = vec![0 as c_int; cap];
            let bytes = (cap * std::mem::size_of::<c_int>()) as c_int;
            // SAFETY: buf 有 cap 个 c_int，传入的字节数和它一致；返回值是写入的 pid 个数。
            let n = unsafe { proc_listallpids(buf.as_mut_ptr().cast(), bytes) };
            if n < 0 {
                return Vec::new();
            }
            let n = n as usize;
            if n < cap {
                buf.truncate(n);
                return buf.into_iter().filter(|p| *p > 0).map(|p| p as u32).collect();
            }
            cap *= 2;
        }
    }

    pub fn procargs(pid: u32) -> Option<Vec<u8>> {
        let mut mib = [CTL_KERN, KERN_PROCARGS2, pid as c_int];
        let mut size = 0usize;
        // SAFETY: 先只取大小（oldp 为空），再按这个大小分配缓冲区读；mib 长度 3 和 namelen 一致。
        unsafe {
            if sysctl(mib.as_mut_ptr(), 3, std::ptr::null_mut(), &mut size, std::ptr::null_mut(), 0) != 0 || size == 0 {
                return None;
            }
            let mut buf = vec![0u8; size];
            if sysctl(mib.as_mut_ptr(), 3, buf.as_mut_ptr().cast(), &mut size, std::ptr::null_mut(), 0) != 0 {
                return None;
            }
            buf.truncate(size);
            Some(buf)
        }
    }
}

#[cfg(not(target_os = "macos"))]
mod sys {
    pub fn all_pids() -> Vec<u32> {
        Vec::new()
    }
    pub fn procargs(_pid: u32) -> Option<Vec<u8>> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn procargs(argv: &[&str], env: &[&str]) -> Vec<u8> {
        let mut d = (argv.len() as i32).to_ne_bytes().to_vec();
        d.extend_from_slice(b"/opt/wine/bin/wine\0\0\0\0");
        for s in argv.iter().chain(env) {
            d.extend_from_slice(s.as_bytes());
            d.push(0);
        }
        d.extend_from_slice(b"\0ptr_munge=\0");
        d
    }

    #[test]
    fn stems_ignore_case_dirs_and_exe() {
        assert_eq!(exe_stem(r"C:\Program Files (x86)\Steam\steam.exe"), "steam");
        assert_eq!(exe_stem("/Users/x/.keainie/envs/s/prefix/drive_c/Program Files (x86)/Steam/Steam.exe"), "steam");
        assert_eq!(exe_stem("cmd"), "cmd");
        assert_eq!(exe_stem("Setup.EXE"), "setup");
    }

    #[test]
    fn reads_the_executable_path() {
        assert_eq!(exec_path(&procargs(&["a"], &[])).as_deref(), Some("/opt/wine/bin/wine"));
        assert_eq!(exec_path(b"\x01\0\0\0no-nul"), None);
        assert_eq!(exec_path(b"\x01"), None);
        // 本进程（cargo test）不在随便一个目录下面
        assert!(running_from(Path::new("/nonexistent-keainie-dir")).is_empty());
    }

    #[test]
    fn parses_and_matches_wine_process() {
        let prefix = Path::new("/Users/x/.keainie/envs/steam/prefix");
        let d = procargs(
            &[r"C:\Program Files (x86)\Steam\steam.exe", "-silent"],
            &["WINEDEBUG=-all", "WINEPREFIX=/Users/x/.keainie/envs/steam/prefix", "WINEMSYNC=1"],
        );
        let (argv, env) = parse_procargs(&d).unwrap();
        assert_eq!(argv.len(), 2);
        // 环境变量之后还有 macOS 自己加的几项（ptr_munge= 等），也会读进来
        assert!(
            env.starts_with(&["WINEDEBUG=-all".into(), "WINEPREFIX=/Users/x/.keainie/envs/steam/prefix".into()]),
            "{env:?}"
        );
        assert!(is_instance(&argv, &env, prefix, "steam"));
        // 别的环境、别的程序都不算
        assert!(!is_instance(&argv, &env, Path::new("/Users/x/.keainie/envs/other/prefix"), "steam"));
        assert!(!is_instance(&argv, &env, prefix, "steamwebhelper"));
        // 前缀只是另一个环境的开头也不算
        let d2 = procargs(&["steam.exe"], &["WINEPREFIX=/Users/x/.keainie/envs/steam/prefix2"]);
        let (a2, e2) = parse_procargs(&d2).unwrap();
        assert!(!is_instance(&a2, &e2, prefix, "steam"));
    }

    #[test]
    fn handles_wine_rewritten_argv() {
        // 实测（restart-probe 的子进程）：argc 是 4，但 Wine 改写后只剩 3 个参数，后面跟着空串，然后才是环境变量
        let d = procargs(
            &[r"Z:\Users\x\restart-probe-x86_64.exe", "child", "3", ""],
            &["", "WINEPREFIX=/p", "WINEDEBUG=-all"],
        );
        let (argv, env) = parse_procargs(&d).unwrap();
        assert_eq!(exe_stem(&argv[0]), "restart-probe-x86_64");
        assert!(env.contains(&"WINEPREFIX=/p".to_string()), "{env:?}");
        assert!(is_instance(&argv, &env, Path::new("/p"), "restart-probe-x86_64"));
    }

    #[test]
    fn rejects_truncated_procargs() {
        assert!(parse_procargs(&[1, 0]).is_none());
        let mut d = 5i32.to_ne_bytes().to_vec();
        d.extend_from_slice(b"/bin/x\0only-one\0");
        assert!(parse_procargs(&d).is_none());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn reads_own_process() {
        // 自己的进程一定读得到，argv[0] 是测试程序本身
        let pid = std::process::id();
        assert!(sys::all_pids().contains(&pid));
        let (argv, _env) = parse_procargs(&sys::procargs(pid).unwrap()).unwrap();
        assert!(!argv.is_empty());
    }
}
