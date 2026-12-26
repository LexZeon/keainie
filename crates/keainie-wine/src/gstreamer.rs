//! GStreamer 组件：Wine 的 Media Foundation、DirectShow、WMV 解码靠 winegstreamer，它要 GStreamer 的库和插件。
//!
//! 用 GStreamer 官方的 macOS 通用安装包，但不装进 /Library（那要管理员密码）：用系统自带的 `pkgutil --expand-full`
//! 解开，只取 Wine 要用的子包，用 `ditto --arch x86_64` 合并并只留 x86_64（Wine 在 Rosetta 下跑），
//! 再预先建好插件索引（不然第一次放视频要等几十秒）。ADR 0027，docs/research/gstreamer-media.md。

use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use anyhow::{bail, Context, Result};
use keainie_core::runlog::fill;

use crate::Words;

/// 要的子包（安装包里的名字去掉 `-<版本>-universal.pkg`）。不要 GPL 的 codecs-gpl 系列。
pub const SUBPACKAGES: &[&str] = &[
    "base-system-1.0",                 // glib、gobject 等基础库
    "base-crypto",                     // libcrypto：HLS 等插件要
    "gstreamer-1.0-core",              // gstreamer 本身和基础插件
    "gstreamer-1.0-system",            // applemedia：VideoToolbox 硬件解码
    "gstreamer-1.0-playback",          // decodebin
    "gstreamer-1.0-codecs",            // isomp4（MP4 解封装）等
    "gstreamer-1.0-codecs-restricted", // asf（WMV 解封装）等
    "gstreamer-1.0-libav",             // FFmpeg 的解码器（LGPL）
    "gstreamer-1.0-effects",           // deinterlace 等：winegstreamer 启动时就要
];

/// 装好后用来判断「装全了」的文件。
pub const MARKER: &str = "lib/libgstreamer-1.0.0.dylib";
pub const REGISTRY: &str = "registry-x86_64.bin";

/// 把官方安装包解开，合并要用的子包到 `root`（只留 x86_64）。`work` 是临时目录，调用方负责清理。
/// 出错的话照 `words` 说。`hold` 给每个解包的程序当标准输入（见 [`crate::download`]）
pub(crate) fn unpack(
    pkg: &Path,
    version: &str,
    work: &Path,
    root: &Path,
    hold: impl Fn() -> Result<Stdio>,
    words: &Words,
) -> Result<()> {
    let expanded = work.join("expanded");
    let status = Command::new("/usr/sbin/pkgutil")
        .arg("--expand-full")
        .arg(pkg)
        .arg(&expanded)
        .stdin(hold()?)
        .stdout(Stdio::null())
        .status()
        .with_context(|| fill(&words.run_failed, &["pkgutil"]))?;
    if !status.success() {
        bail!(fill(&words.expand_failed, &[&pkg.display().to_string(), &status.to_string()]));
    }
    std::fs::create_dir_all(root)?;
    for name in SUBPACKAGES {
        let payload = expanded.join(format!("{name}-{version}-universal.pkg")).join("Payload");
        if !payload.is_dir() {
            bail!(fill(&words.no_subpackage, &[name, &payload.display().to_string()]));
        }
        let status = Command::new("/usr/bin/ditto")
            .args(["--arch", "x86_64"])
            .arg(&payload)
            .arg(root)
            .stdin(hold()?)
            .status()
            .with_context(|| fill(&words.run_failed, &["ditto"]))?;
        if !status.success() {
            bail!(fill(&words.merge_failed, &[name, &status.to_string()]));
        }
    }
    if !root.join(MARKER).is_file() {
        bail!(fill(&words.no_marker, &[MARKER]));
    }
    Ok(())
}

/// 运行 Wine 时要设的环境变量。`dir` 是装好的组件目录（索引里记着插件的绝对路径，所以要在最终位置建）。
pub fn launch_vars(dir: &Path) -> Vec<(String, String)> {
    let lib = dir.join("lib");
    let mut out = vec![
        // winegstreamer.so 按 @rpath 找 libgstreamer 等；找不到时 dyld 再到这里找。保留系统默认的后两项。
        ("DYLD_FALLBACK_LIBRARY_PATH".to_string(), format!("{}:/usr/local/lib:/usr/lib", lib.display())),
        ("GST_PLUGIN_SYSTEM_PATH_1_0".to_string(), lib.join("gstreamer-1.0").display().to_string()),
        ("GST_REGISTRY_1_0".to_string(), dir.join(REGISTRY).display().to_string()),
    ];
    let scanner = dir.join("libexec/gstreamer-1.0/gst-plugin-scanner");
    if scanner.is_file() {
        out.push(("GST_PLUGIN_SCANNER_1_0".to_string(), scanner.display().to_string()));
    }
    out
}

/// 预先建好插件索引：用组件里的 gst-inspect（x86_64，和 Wine 一样在 Rosetta 下跑）扫一遍插件。
/// 出错的话照 `words` 说
pub(crate) fn build_registry(dir: &Path, hold: Stdio, words: &Words) -> Result<()> {
    let inspect = dir.join("bin/gst-inspect-1.0");
    let mut cmd = Command::new(&inspect);
    cmd.env_clear().env("HOME", std::env::var_os("HOME").unwrap_or_default());
    for (k, v) in launch_vars(dir) {
        cmd.env(k, v);
    }
    // 在进程里扫（不另开 gst-plugin-scanner），实测快得多。
    cmd.env("GST_REGISTRY_FORK", "no").stdin(hold).stdout(Stdio::null()).stderr(Stdio::null());
    let mut child = cmd.spawn().with_context(|| fill(&words.run_failed, &[&inspect.display().to_string()]))?;
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            if !status.success() {
                bail!(fill(&words.index_failed, &[&status.to_string()]));
            }
            break;
        }
        if start.elapsed() > Duration::from_secs(600) {
            let _ = child.kill();
            let _ = child.wait();
            bail!(fill(&words.index_timeout, &[]));
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    if !dir.join(REGISTRY).is_file() {
        bail!(fill(&words.index_missing, &[REGISTRY]));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launch_vars_point_into_the_component() {
        let dir = Path::new("/c/gst");
        let vars = launch_vars(dir);
        let get = |k: &str| vars.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
        assert_eq!(get("DYLD_FALLBACK_LIBRARY_PATH"), Some("/c/gst/lib:/usr/local/lib:/usr/lib"));
        assert_eq!(get("GST_PLUGIN_SYSTEM_PATH_1_0"), Some("/c/gst/lib/gstreamer-1.0"));
        assert_eq!(get("GST_REGISTRY_1_0"), Some("/c/gst/registry-x86_64.bin"));
        // 没有扫描程序文件时不设（让 GStreamer 用默认的）
        assert_eq!(get("GST_PLUGIN_SCANNER_1_0"), None);
        assert!(SUBPACKAGES.iter().all(|s| !s.contains("gpl")));
    }
}
