//! 检查一份 Wine 实际具备哪些能力：读它的文件，不信名字和版本号。
//!
//! 只做字节查找，不调用 `nm` 之类的开发工具（用户机器上不一定装了 Xcode 命令行工具）。

use std::io::{self, Read};
use std::path::{Path, PathBuf};

use keainie_core::Features;

/// `entry` 是 `…/bin/wine`。找不到文件的能力一律当作没有。
pub fn probe(entry: &Path) -> Features {
    let Some(unix) = unix_dir(entry) else { return Features::default() };
    let windows = unix.with_file_name("x86_64-windows");
    let [msync, dllpath_prepend, wow64_known] =
        file_markers(&unix.join("ntdll.so"), [b"WINEMSYNC\0", b"WINEDLLPATH_PREPEND\0", WOW64_MARK]);
    let [dxmt_hooks] = file_markers(&unix.join("winemac.so"), [b"_macdrv_functions\0"]);
    // 补丁 0003 的注册表键与 Chromium 文件名都按 UTF-16LE 存在同一文件里。
    let [in_process_gpu, in_process_gpu_auto] = file_markers(
        &windows.join("kernelbase.dll"),
        [&utf16le(IN_PROCESS_GPU_KEY), &utf16le(IN_PROCESS_GPU_AUTO_MARK)],
    );
    let [shell_taskbar] = file_markers(&windows.join("explorer.exe"), [SHELL_TASKBAR_MARK]);
    let [user_name, crossover_user] =
        file_markers(&windows.join("advapi32.dll"), [&utf16le(USER_NAME_VAR), b"CX_REPORT_REAL_USERNAME\0"]);
    let (mono, gecko) = addons(entry);
    Features {
        msync,
        dxmt_hooks,
        dllpath_prepend,
        mono,
        gecko,
        gstreamer: unix.join("winegstreamer.so").is_file(),
        in_process_gpu,
        in_process_gpu_auto,
        shell_taskbar,
        user_name,
        crossover_user,
        // 有 32 位的 Unix 加载器时 Wine 自己会用它，不用管（macOS 上跑不了 32 位的 Unix 程序，实际不会有）
        wow64: wow64_known && !unix.with_file_name("i386-unix").join("wine").exists(),
    }
}

/// ntdll 检查 `WINEARCH` 时的报错文字：认得 `wow64` 这个值的 Wine 才有（Wine 9 起，CrossOver 26 也有）。
const WOW64_MARK: &[u8] = b"it must be win32, win64, or wow64";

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
    while let Some(pos) = bin.get(at..).and_then(|h| memchr::memmem::find(h, &needle)) {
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

const MARKER_CHUNK: usize = 8 * 1024;

fn file_markers<const N: usize>(path: &Path, needles: [&[u8]; N]) -> [bool; N] {
    std::fs::File::open(path).and_then(|file| read_markers(file, needles)).unwrap_or([false; N])
}

/// 每次保留最长标记长度减一的尾部。即使已找到全部标记也读到 EOF，保持读错时整文件结果作废的行为。
fn read_markers<const N: usize>(mut reader: impl Read, needles: [&[u8]; N]) -> io::Result<[bool; N]> {
    let overlap = needles.iter().map(|s| s.len()).max().unwrap_or(0).saturating_sub(1);
    let mut buffer = vec![0; MARKER_CHUNK + overlap];
    let mut tail = 0;
    let mut found = [false; N];
    loop {
        let count = match reader.read(&mut buffer[tail..tail + MARKER_CHUNK]) {
            Ok(0) => return Ok(found),
            Ok(n) => n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        };
        let end = tail + count;
        for (hit, needle) in found.iter_mut().zip(needles) {
            if !*hit && contains(&buffer[..end], needle) {
                *hit = true;
            }
        }
        tail = overlap.min(end);
        buffer.copy_within(end - tail..end, 0);
    }
}

/// 逐字节挨个比要 9 毫秒左右（启动程序时要查 6 个文件，约 6.5 MB），memchr 的子串查找用上向量指令（ADR 0159）
fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    !needle.is_empty() && memchr::memmem::find(haystack, needle).is_some()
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
    marker_tests!(wow64, NTDLL, b"..it must be win32, win64, or wow64..", b"..it must be win32 or win64..");

    #[test]
    fn wow64_not_needed_with_a_32_bit_loader() {
        let marker = b"..it must be win32, win64, or wow64..";
        assert!(!probe_with(&[(NTDLL, marker), ("lib/wine/i386-unix/wine", b"")], &[]).wow64);
        // 只有文件夹、没有加载器，照样只能走 WoW64
        assert!(probe_with(&[(NTDLL, marker)], &["lib/wine/i386-unix"]).wow64);
    }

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

    struct ShortReads<'a> {
        input: &'a [u8],
        limit: usize,
        bytes: usize,
        max_request: usize,
        interrupt_once: bool,
        fail_at_eof: bool,
    }

    impl Read for ShortReads<'_> {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            self.max_request = self.max_request.max(buf.len());
            if std::mem::take(&mut self.interrupt_once) {
                return Err(io::ErrorKind::Interrupted.into());
            }
            if self.input.is_empty() && self.fail_at_eof {
                return Err(io::Error::other("synthetic read error"));
            }
            let request = self.limit.min(buf.len());
            let bytes = self.input.read(&mut buf[..request])?;
            self.bytes += bytes;
            Ok(bytes)
        }
    }

    #[test]
    fn short_reads_match_whole_file_results_and_read_each_byte_once() {
        let wide = utf16le("探测");
        let needles: [&[u8]; 3] = [b"ABC\0", &wide, b"ABSENT"];
        for limit in 1..=8 {
            for prefix in 0..=8 {
                let mut file = vec![0x77; prefix];
                file.extend_from_slice(b"ABC\0");
                file.extend_from_slice(&wide);
                file.extend_from_slice(b"ABC");
                let expected = needles.map(|n| contains(&file, n));
                let mut reader = ShortReads {
                    input: &file,
                    limit,
                    bytes: 0,
                    max_request: 0,
                    interrupt_once: true,
                    fail_at_eof: false,
                };
                assert_eq!(read_markers(&mut reader, needles).unwrap(), expected);
                assert_eq!(reader.bytes, file.len());
                assert_eq!(reader.max_request, MARKER_CHUNK);
            }
        }
    }

    #[test]
    fn a_late_error_discards_even_a_complete_set_of_matches() {
        let reader =
            ShortReads { input: b"ABC", limit: 1, bytes: 0, max_request: 0, interrupt_once: false, fail_at_eof: true };
        assert!(read_markers(reader, [b"ABC"]).is_err());
    }
}
