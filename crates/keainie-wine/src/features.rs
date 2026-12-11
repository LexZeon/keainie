//! 检查一份 Wine 实际具备哪些能力：读它的文件，不信名字和版本号。
//!
//! 只做字节查找，不调用 `nm` 之类的开发工具（用户机器上不一定装了 Xcode 命令行工具）。

use std::path::{Path, PathBuf};

use keainie_core::Features;

/// `entry` 是 `…/bin/wine`。找不到文件的能力一律当作没有。
pub fn probe(entry: &Path) -> Features {
    let Some(unix) = unix_dir(entry) else { return Features::default() };
    let ntdll = std::fs::read(unix.join("ntdll.so")).unwrap_or_default();
    let winemac = std::fs::read(unix.join("winemac.so")).unwrap_or_default();
    let (mono, gecko) = addons(entry);
    let windows_file = |name: &str| {
        entry
            .parent()
            .and_then(Path::parent)
            .and_then(|root| std::fs::read(root.join("lib/wine/x86_64-windows").join(name)).ok())
            .unwrap_or_default()
    };
    let kernelbase = windows_file("kernelbase.dll");
    let advapi32 = windows_file("advapi32.dll");
    Features {
        msync: contains(&ntdll, b"WINEMSYNC\0"),
        dxmt_hooks: contains(&winemac, b"_macdrv_functions\0"),
        dllpath_prepend: contains(&ntdll, b"WINEDLLPATH_PREPEND\0"),
        mono,
        gecko,
        gstreamer: unix.join("winegstreamer.so").is_file(),
        // 补丁 0003 读的注册表键名（UTF-16）
        in_process_gpu: contains(&kernelbase, &utf16le(IN_PROCESS_GPU_KEY)),
        // 补丁 0003 按特征认 Chromium 时找的文件名（UTF-16），k6 起
        in_process_gpu_auto: contains(&kernelbase, &utf16le(IN_PROCESS_GPU_AUTO_MARK)),
        // 补丁 0004 在 explorer 里加的一行日志
        shell_taskbar: contains(&windows_file("explorer.exe"), SHELL_TASKBAR_MARK),
        // 补丁 0005 在 advapi32 里读的环境变量名（UTF-16）
        user_name: contains(&advapi32, &utf16le(USER_NAME_VAR)),
        // CrossOver 写死用户名的地方读这个变量（ASCII）
        crossover_user: contains(&advapi32, b"CX_REPORT_REAL_USERNAME\0"),
    }
}

/// 补丁 0003（patches/wine/）在 kernelbase 里读的注册表键。
const IN_PROCESS_GPU_KEY: &str = r"Software\Keainie\InProcessGpu";

/// 补丁 0003 按特征认 Chromium 时找的文件之一（Electron）。
const IN_PROCESS_GPU_AUTO_MARK: &str = r"resources\app.asar";

/// 补丁 0005（patches/wine/）在 advapi32 里读的环境变量。
pub const USER_NAME_VAR: &str = "KEAINIE_USERNAME";

/// 补丁 0004（patches/wine/）在 explorer 里的日志文字。
const SHELL_TASKBAR_MARK: &[u8] = b"keainie: taskbar on the host desktop";

fn utf16le(s: &str) -> Vec<u8> {
    s.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

/// Wine 要求的 Mono、Gecko 版本写在 appwiz.cpl 里的安装包文件名中（UTF-16 字符串，比如 `wine-mono-10.4.1-x86.msi`）。
/// 运行时的 `share/wine/` 下有同一版本的解包目录时，Wine 直接用它，不会弹窗问要不要下载。
fn addons(entry: &Path) -> (bool, bool) {
    let Some(root) = entry.parent().and_then(Path::parent) else { return (false, false) };
    let appwiz = std::fs::read(root.join("lib/wine/x86_64-windows/appwiz.cpl")).unwrap_or_default();
    let share = root.join("share/wine");
    let mono = wanted_version(&appwiz, "wine-mono-")
        .is_some_and(|v| share.join("mono").join(format!("wine-mono-{v}")).is_dir());
    let has_32bit = root.join("lib/wine/i386-windows").is_dir();
    let gecko = wanted_version(&appwiz, "wine-gecko-").is_some_and(|v| {
        let dir = |arch: &str| share.join("gecko").join(format!("wine-gecko-{v}-{arch}")).is_dir();
        dir("x86_64") && (!has_32bit || dir("x86"))
    });
    (mono, gecko)
}

/// 在 UTF-16LE 文本里找 `<prefix><版本>-`，版本只含数字和点、以数字开头。
/// 同一个前缀也出现在翻译文字里（比如 `wine-mono-Paket`），那些不是版本号，跳过。
pub fn wanted_version(bin: &[u8], prefix: &str) -> Option<String> {
    let needle: Vec<u8> = prefix.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let units = |from: usize| bin[from..].as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c));
    let mut at = 0;
    while let Some(pos) = bin.get(at..).and_then(|h| h.windows(needle.len()).position(|w| w == needle)) {
        let start = at + pos + needle.len();
        let mut version = String::new();
        let mut ends_with_dash = false;
        for u in units(start) {
            match char::from_u32(u as u32) {
                Some(c) if c.is_ascii_digit() || c == '.' => version.push(c),
                Some('-') => {
                    ends_with_dash = true;
                    break;
                }
                _ => break,
            }
        }
        if ends_with_dash && version.starts_with(|c: char| c.is_ascii_digit()) {
            return Some(version);
        }
        at = at + pos + 1;
    }
    None
}

/// `…/bin/wine` → `…/lib/wine/x86_64-unix`。
pub fn unix_dir(entry: &Path) -> Option<PathBuf> {
    let root = entry.parent()?.parent()?;
    let dir = root.join("lib/wine/x86_64-unix");
    dir.is_dir().then_some(dir)
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    !needle.is_empty() && haystack.windows(needle.len()).any(|w| w == needle)
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::fs;
    use std::sync::atomic::{AtomicUsize, Ordering};

    const NTDLL: &str = "lib/wine/x86_64-unix/ntdll.so";
    const WINEMAC: &str = "lib/wine/x86_64-unix/winemac.so";
    const GST: &str = "lib/wine/x86_64-unix/winegstreamer.so";
    const KERNELBASE: &str = "lib/wine/x86_64-windows/kernelbase.dll";
    const ADVAPI: &str = "lib/wine/x86_64-windows/advapi32.dll";
    const EXPLORER: &str = "lib/wine/x86_64-windows/explorer.exe";
    const APPWIZ: &str = "lib/wine/x86_64-windows/appwiz.cpl";

    fn probe_with(files: &[(&str, &[u8])], dirs: &[&str]) -> Features {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!("keainie-probe-{}-{id}", std::process::id()));
        fs::create_dir(&root).unwrap();
        fs::create_dir_all(root.join("lib/wine/x86_64-unix")).unwrap();
        for dir in dirs {
            fs::create_dir_all(root.join(dir)).unwrap();
        }
        for &(name, data) in files {
            let path = root.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, data).unwrap();
        }
        let features = probe(&root.join("bin/wine"));
        fs::remove_dir_all(root).unwrap();
        features
    }

    // 一次只放一个标记，连同其他字段一起断言，防止同一文件里的能力互相误判。
    macro_rules! marker_tests {
        ($field:ident, $file:expr, $yes:expr, $no:expr) => {
            mod $field {
                use super::*;

                #[test]
                fn present() {
                    let f = probe_with(&[($file, $yes)], &[]);
                    assert_eq!(f, Features { $field: true, ..Features::default() });
                }

                #[test]
                fn absent() {
                    assert_eq!(probe_with(&[($file, $no)], &[]), Features::default());
                }
            }
        };
    }

    marker_tests!(msync, NTDLL, b"WINEMSYNC\0", b"WINEMSYNC_QLIMIT\0");
    marker_tests!(dxmt_hooks, WINEMAC, b"_macdrv_functions\0", b"_macdrv_functions_v2\0");
    marker_tests!(dllpath_prepend, NTDLL, b"WINEDLLPATH_PREPEND\0", b"WINEDLLPATH_PREPEND");
    marker_tests!(
        in_process_gpu,
        KERNELBASE,
        &utf16(r"Software\Keainie\InProcessGpu"),
        br"Software\Keainie\InProcessGpu"
    );
    marker_tests!(in_process_gpu_auto, KERNELBASE, &utf16(r"resources\app.asar"), br"resources\app.asar");
    marker_tests!(shell_taskbar, EXPLORER, b"keainie: taskbar on the host desktop", b"keainie: taskbar");
    marker_tests!(user_name, ADVAPI, &utf16("KEAINIE_USERNAME"), b"KEAINIE_USERNAME");
    marker_tests!(crossover_user, ADVAPI, b"CX_REPORT_REAL_USERNAME\0", b"CX_REPORT_REAL_USERNAME");

    #[test]
    fn gstreamer_present() {
        assert!(probe_with(&[(GST, b"")], &[]).gstreamer);
    }

    #[test]
    fn gstreamer_absent_for_directory() {
        assert!(!probe_with(&[], &[GST]).gstreamer);
    }

    #[test]
    fn mono_present() {
        let appwiz = utf16("wine-mono-10.4.1-x86.msi");
        let f = probe_with(&[(APPWIZ, &appwiz)], &["share/wine/mono/wine-mono-10.4.1"]);
        assert!(f.mono && !f.gecko);
    }

    #[test]
    fn mono_absent_for_wrong_version() {
        let appwiz = utf16("wine-mono-10.4.1-x86.msi");
        assert!(!probe_with(&[(APPWIZ, &appwiz)], &["share/wine/mono/wine-mono-10.4.0"]).mono);
    }

    const GECKO64: &str = "share/wine/gecko/wine-gecko-2.47.4-x86_64";

    #[test]
    fn gecko_present_on_64_bit_only_runtime() {
        let appwiz = utf16("wine-gecko-2.47.4-x86_64.msi");
        let f = probe_with(&[(APPWIZ, &appwiz)], &[GECKO64]);
        assert!(f.gecko && !f.mono);
    }

    #[test]
    fn gecko_absent_when_32_bit_runtime_lacks_x86_addon() {
        let appwiz = utf16("wine-gecko-2.47.4-x86_64.msi");
        assert!(!probe_with(&[(APPWIZ, &appwiz)], &[GECKO64, "lib/wine/i386-windows"]).gecko);
    }

    #[test]
    fn dxmt_present_with_both_markers() {
        assert!(probe_with(&[(WINEMAC, b"_macdrv_functions\0"), (NTDLL, b"WINEDLLPATH_PREPEND\0")], &[]).dxmt());
    }

    #[test]
    fn dxmt_absent_without_either_marker() {
        assert!(!probe_with(&[], &[]).dxmt());
        assert!(!probe_with(&[(WINEMAC, b"_macdrv_functions\0")], &[]).dxmt());
        assert!(!probe_with(&[(NTDLL, b"WINEDLLPATH_PREPEND\0")], &[]).dxmt());
    }

    #[test]
    fn reads_markers_from_files() {
        let root = std::env::temp_dir().join(format!("keainie-features-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let unix = root.join("lib/wine/x86_64-unix");
        std::fs::create_dir_all(&unix).unwrap();
        std::fs::create_dir_all(root.join("bin")).unwrap();
        let entry = root.join("bin/wine");
        assert_eq!(probe(&entry), Features::default());

        std::fs::write(unix.join("ntdll.so"), b"..WINEMSYNC\0..WINEDLLPATH_PREPEND\0..").unwrap();
        std::fs::write(unix.join("winemac.so"), b"\0_macdrv_functions\0").unwrap();
        let f = probe(&entry);
        assert!(f.msync && f.dxmt_hooks && f.dllpath_prepend && f.dxmt());

        // 只是前缀相同不算：WINEMSYNC_QLIMIT 不能当成 WINEMSYNC。
        std::fs::write(unix.join("ntdll.so"), b"WINEMSYNC_QLIMIT\0").unwrap();
        assert!(!probe(&entry).msync);
        // kernelbase 里有补丁 0003 的注册表键（UTF-16）才算
        let win64 = root.join("lib/wine/x86_64-windows");
        std::fs::create_dir_all(&win64).unwrap();
        std::fs::write(win64.join("kernelbase.dll"), b"Software\\Keainie\\InProcessGpu").unwrap();
        assert!(!probe(&entry).in_process_gpu);
        std::fs::write(win64.join("kernelbase.dll"), utf16le(r"..Software\Keainie\InProcessGpu..")).unwrap();
        assert!(probe(&entry).in_process_gpu);
        // 按特征认（k6 起）：kernelbase 里有 resources\app.asar（UTF-16）才算
        assert!(!probe(&entry).in_process_gpu_auto);
        std::fs::write(win64.join("kernelbase.dll"), utf16le(r"..Software\Keainie\InProcessGpu..resources\app.asar.."))
            .unwrap();
        let f = probe(&entry);
        assert!(f.in_process_gpu && f.in_process_gpu_auto);
        // explorer 里有补丁 0004 的日志文字才算
        assert!(!probe(&entry).shell_taskbar);
        std::fs::write(win64.join("explorer.exe"), b"..keainie: taskbar on the host desktop\n..").unwrap();
        assert!(probe(&entry).shell_taskbar);
        // advapi32 里有补丁 0005 读的变量名（UTF-16）才算
        std::fs::write(win64.join("advapi32.dll"), b"KEAINIE_USERNAME").unwrap();
        assert!(!probe(&entry).user_name);
        std::fs::write(win64.join("advapi32.dll"), utf16le("..KEAINIE_USERNAME..")).unwrap();
        assert!(probe(&entry).user_name);
        assert!(!probe(&entry).crossover_user);
        std::fs::write(win64.join("advapi32.dll"), b"..CX_REPORT_REAL_USERNAME\0..").unwrap();
        assert!(probe(&entry).crossover_user);
        std::fs::remove_dir_all(&root).unwrap();
    }

    fn utf16(s: &str) -> Vec<u8> {
        s.encode_utf16().flat_map(u16::to_le_bytes).collect()
    }

    #[test]
    fn reads_wanted_addon_versions() {
        // 和真实的 appwiz.cpl 一样：翻译文字在前，安装包文件名在后；奇数偏移也要能找到。
        let mut bin = b"\x01".to_vec();
        bin.extend(utf16("wine-mono-Paket\0wine-gecko-2.47.4-x86_64.msi\0wine-mono-10.4.1-x86.msi\0"));
        assert_eq!(wanted_version(&bin, "wine-mono-").as_deref(), Some("10.4.1"));
        assert_eq!(wanted_version(&bin, "wine-gecko-").as_deref(), Some("2.47.4"));
        assert_eq!(wanted_version(&utf16("wine-mono-pakket\0"), "wine-mono-"), None);
        // 只是 ASCII（不是 UTF-16）不算。
        assert_eq!(wanted_version(b"wine-mono-10.4.1-x86.msi", "wine-mono-"), None);
    }

    #[test]
    fn addons_need_matching_unpacked_dirs() {
        let root = std::env::temp_dir().join(format!("keainie-addons-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let win64 = root.join("lib/wine/x86_64-windows");
        std::fs::create_dir_all(&win64).unwrap();
        std::fs::create_dir_all(root.join("lib/wine/i386-windows")).unwrap();
        std::fs::write(win64.join("appwiz.cpl"), utf16("wine-gecko-2.47.4-x86_64.msi\0wine-mono-10.4.1-x86.msi\0"))
            .unwrap();
        let entry = root.join("bin/wine");
        assert_eq!(addons(&entry), (false, false));

        let share = root.join("share/wine");
        std::fs::create_dir_all(share.join("mono/wine-mono-10.3.0")).unwrap();
        std::fs::create_dir_all(share.join("gecko/wine-gecko-2.47.4-x86_64")).unwrap();
        // Mono 版本不对；Gecko 缺 32 位。
        assert_eq!(addons(&entry), (false, false));

        std::fs::create_dir_all(share.join("mono/wine-mono-10.4.1")).unwrap();
        std::fs::create_dir_all(share.join("gecko/wine-gecko-2.47.4-x86")).unwrap();
        assert_eq!(addons(&entry), (true, true));
        std::fs::remove_dir_all(&root).unwrap();
    }
}
