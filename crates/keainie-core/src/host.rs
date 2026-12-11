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
            rosetta: Path::new(ROSETTA_RUNTIME).exists(),
            free_disk_bytes: free_disk(disk_probe),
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
