//! 本机信息：芯片、核心、内存、系统版本、Rosetta、剩余磁盘。
//!
//! 全部通过 `sysctl`、`sw_vers`、`df` 这些系统自带命令取，不链接私有框架。取不到的字段给 `None` 或 0，
//! 不让自检因为某一项读失败就整体报错。

use std::path::Path;
use std::process::Command;

use serde::Serialize;

/// Rosetta 2（给 Mac 程序用的那份）的运行库。只有 RosettaLinux 的机器上没有这个文件。
pub const ROSETTA_RUNTIME: &str = "/Library/Apple/usr/libexec/oah/libRosettaRuntime";

#[derive(Debug, Clone, Serialize)]
pub struct HostInfo {
    pub apple_silicon: bool,
    /// 当前进程是不是被 Rosetta 转译着跑（应当是 false：Keainie 自己是 arm64 原生程序）。
    pub translated: bool,
    pub chip: String,
    pub performance_cores: u32,
    pub efficiency_cores: u32,
    pub logical_cpus: u32,
    pub memory_bytes: u64,
    pub macos_version: String,
    pub macos_build: String,
    pub rosetta: bool,
    pub free_disk_bytes: Option<u64>,
    /// 显卡。查一次要约 0.45 秒（system_profiler），只有 doctor 填（B67）；别的命令是 None。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gpu: Option<GpuInfo>,
}

/// 显卡信息，用来比较不同芯片上的测试结果（M3+ 手册，B67）。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct GpuInfo {
    /// 比如 Apple M2 Max。
    pub model: String,
    /// 显卡核数。
    pub cores: Option<u32>,
    /// 支持的 Metal 版本（system_profiler 的 `spdisplays_mtlgpufamilysupport`：`spdisplays_metal4` → `4`）。
    pub metal: Option<String>,
    /// 显卡驱动的代号：IOKit 里 `AGXAccelerator…` 类名后面那段，比如 M2 Max 是 `G14X`。
    pub generation: Option<String>,
}

/// 查显卡：system_profiler（型号、核数、Metal 版本）加 ioreg（代号，0.02 秒）。读不出来是 None。
pub fn probe_gpu() -> Option<GpuInfo> {
    let out = Command::new("/usr/sbin/system_profiler").args(["SPDisplaysDataType", "-json"]).output().ok()?;
    let mut gpu = parse_displays(&out.stdout)?;
    gpu.generation = run("/usr/sbin/ioreg", &["-rc", "AGXAccelerator", "-d", "1"]).and_then(|s| parse_agx_class(&s));
    Some(gpu)
}

/// `system_profiler SPDisplaysDataType -json` 的输出。有几块时取第一块显卡（`sppci_device_type` 是 `spdisplays_gpu` 的）。
pub fn parse_displays(json: &[u8]) -> Option<GpuInfo> {
    let v: serde_json::Value = serde_json::from_slice(json).ok()?;
    let list = v.get("SPDisplaysDataType")?.as_array()?;
    let gpu = list
        .iter()
        .find(|g| g.get("sppci_device_type").and_then(|t| t.as_str()) == Some("spdisplays_gpu"))
        .or_else(|| list.first())?;
    let text = |k: &str| gpu.get(k).and_then(|x| x.as_str()).map(str::trim).filter(|s| !s.is_empty());
    Some(GpuInfo {
        model: text("sppci_model").or_else(|| text("_name"))?.to_string(),
        cores: text("sppci_cores").and_then(|c| c.parse().ok()),
        metal: text("spdisplays_mtlgpufamilysupport")
            .and_then(|m| m.strip_prefix("spdisplays_metal"))
            .filter(|m| !m.is_empty())
            .map(str::to_string),
        generation: None,
    })
}

/// `ioreg -rc AGXAccelerator` 输出里的 `"IOClass" = "AGXAcceleratorG14X"` → `G14X`。
pub fn parse_agx_class(text: &str) -> Option<String> {
    text.lines().find_map(|l| {
        let rest = l.trim().strip_prefix("\"IOClass\" = \"AGXAccelerator")?;
        let g = rest.strip_suffix('"')?;
        (!g.is_empty() && g.chars().all(|c| c.is_ascii_alphanumeric())).then(|| g.to_string())
    })
}

/// 装了 Rosetta 2 没有：只看它的运行库在不在，不起子进程。
pub fn rosetta_installed() -> bool {
    Path::new(ROSETTA_RUNTIME).exists()
}

impl HostInfo {
    /// `disk_probe` 是要看剩余空间的位置（一般是 Keainie 的根目录）；不存在时往上找最近的已存在目录。
    pub fn probe(disk_probe: &Path) -> Self {
        Self {
            apple_silicon: sysctl("hw.optional.arm64").as_deref() == Some("1"),
            translated: sysctl("sysctl.proc_translated").as_deref() == Some("1"),
            chip: sysctl("machdep.cpu.brand_string").unwrap_or_default(),
            performance_cores: sysctl_num("hw.perflevel0.physicalcpu").unwrap_or(0) as u32,
            efficiency_cores: sysctl_num("hw.perflevel1.physicalcpu").unwrap_or(0) as u32,
            logical_cpus: sysctl_num("hw.ncpu").unwrap_or(0) as u32,
            memory_bytes: sysctl_num("hw.memsize").unwrap_or(0),
            macos_version: run("sw_vers", &["-productVersion"]).unwrap_or_default(),
            macos_build: run("sw_vers", &["-buildVersion"]).unwrap_or_default(),
            rosetta: rosetta_installed(),
            free_disk_bytes: free_disk(disk_probe),
            gpu: None,
        }
    }

    /// 系统主版本号，比如 27.2.1 → 27。读不出来时是 0。
    pub fn macos_major(&self) -> u32 {
        self.macos_version.split('.').next().and_then(|s| s.parse().ok()).unwrap_or(0)
    }
}

fn run(cmd: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(cmd).args(args).output().ok()?;
    if !out.status.success() {
        return None;
    }
    let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (!s.is_empty()).then_some(s)
}

fn sysctl(key: &str) -> Option<String> {
    run("/usr/sbin/sysctl", &["-n", key])
}

fn sysctl_num(key: &str) -> Option<u64> {
    sysctl(key)?.parse().ok()
}

fn free_disk(probe: &Path) -> Option<u64> {
    let mut p = probe;
    while !p.exists() {
        p = p.parent()?;
    }
    let out = Command::new("/bin/df").arg("-k").arg(p).output().ok()?;
    parse_df_available_kib(&String::from_utf8_lossy(&out.stdout)).map(|kib| kib * 1024)
}

/// `df -k` 第二行的第 4 列是可用的 1K 块数。
fn parse_df_available_kib(text: &str) -> Option<u64> {
    text.lines().nth(1)?.split_whitespace().nth(3)?.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gpu_parse() {
        // 本机（M2 Max）的输出，去掉了显示器列表
        let m2 =
            br#"{"SPDisplaysDataType":[{"_name":"Apple M2 Max","spdisplays_mtlgpufamilysupport":"spdisplays_metal4",
            "spdisplays_vendor":"sppci_vendor_Apple","sppci_bus":"spdisplays_builtin","sppci_cores":"30",
            "sppci_device_type":"spdisplays_gpu","sppci_model":"Apple M2 Max"}]}"#;
        let want = GpuInfo { model: "Apple M2 Max".into(), cores: Some(30), metal: Some("4".into()), generation: None };
        assert_eq!(parse_displays(m2), Some(want));
        // 缺字段、Metal 3、第一项不是显卡
        let other = br#"{"SPDisplaysDataType":[{"_name":"Display","sppci_device_type":"spdisplays_display"},
            {"_name":"Apple M1","spdisplays_mtlgpufamilysupport":"spdisplays_metal3","sppci_device_type":"spdisplays_gpu"}]}"#;
        let g = parse_displays(other).unwrap();
        assert_eq!((g.model.as_str(), g.cores, g.metal.as_deref()), ("Apple M1", None, Some("3")));
        for bad in
            [&b""[..], b"{}", br#"{"SPDisplaysDataType":[]}"#, br#"{"SPDisplaysDataType":[{"sppci_cores":"8"}]}"#]
        {
            assert_eq!(parse_displays(bad), None);
        }
        let io = "+-o AGXAcceleratorG14X  <class AGXAcceleratorG14X, id 0x100000331>\n    {\n      \"IOClass\" = \"AGXAcceleratorG14X\"\n";
        assert_eq!(parse_agx_class(io).as_deref(), Some("G14X"));
        assert_eq!(parse_agx_class("\"IOClass\" = \"AGXAccelerator\""), None);
        assert_eq!(parse_agx_class(""), None);
    }

    #[test]
    fn df_parse() {
        let sample = "Filesystem     1024-blocks      Used Available Capacity iused ifree %iused  Mounted on\n\
                      /dev/disk3s3s1   482797652  13631436 279996064     5%  487k  2.8G    0%   /\n";
        assert_eq!(parse_df_available_kib(sample), Some(279996064));
        assert_eq!(parse_df_available_kib(""), None);
    }

    #[test]
    fn major() {
        let mut h = HostInfo::probe(Path::new("/"));
        h.macos_version = "27.2.1".into();
        assert_eq!(h.macos_major(), 27);
    }
}
