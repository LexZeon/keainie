//! 读可执行文件头，判断它是哪种 CPU 架构的程序。
//!
//! 用途：Wine 的 macOS 构建目前是 x86_64 程序，要靠 Rosetta 2 跑。自检时先看文件头，
//! 没装 Rosetta 就直接说清楚，而不是去运行它再看「Bad CPU type」报错。

use std::io::Read;
use std::path::Path;

const MH_MAGIC_64: u32 = 0xfeed_facf;
const FAT_MAGIC: u32 = 0xcafe_babe;
const FAT_MAGIC_64: u32 = 0xcafe_babf;
const CPU_TYPE_X86_64: u32 = 0x0100_0007;
const CPU_TYPE_ARM64: u32 = 0x0100_000c;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExeKind {
    /// Mach-O 程序（单架构或通用二进制），列出包含的架构。
    MachO(Vec<&'static str>),
    /// `#!` 开头的脚本。
    Script,
    Unknown,
}

impl ExeKind {
    pub fn archs(&self) -> &[&'static str] {
        match self {
            ExeKind::MachO(a) => a,
            _ => &[],
        }
    }

    /// 是否只能靠 Rosetta 跑：是 Mach-O，含 x86_64，不含 arm64。
    pub fn needs_rosetta(&self) -> bool {
        let a = self.archs();
        a.contains(&"x86_64") && !a.contains(&"arm64")
    }
}

pub fn inspect(path: &Path) -> std::io::Result<ExeKind> {
    let mut f = std::fs::File::open(path)?;
    let mut head = vec![0u8; 4096];
    let n = read_up_to(&mut f, &mut head)?;
    head.truncate(n);
    Ok(classify(&head))
}

fn read_up_to(f: &mut impl Read, buf: &mut [u8]) -> std::io::Result<usize> {
    let mut filled = 0;
    while filled < buf.len() {
        match f.read(&mut buf[filled..])? {
            0 => break,
            k => filled += k,
        }
    }
    Ok(filled)
}

fn cpu_name(cputype: u32) -> &'static str {
    match cputype {
        CPU_TYPE_X86_64 => "x86_64",
        CPU_TYPE_ARM64 => "arm64",
        _ => "other",
    }
}

pub fn classify(head: &[u8]) -> ExeKind {
    if head.starts_with(b"#!") {
        return ExeKind::Script;
    }
    let (Some(le), Some(be)) = (u32_at(head, 0, false), u32_at(head, 0, true)) else {
        return ExeKind::Unknown;
    };
    if le == MH_MAGIC_64 {
        return match u32_at(head, 4, false) {
            Some(cpu) => ExeKind::MachO(vec![cpu_name(cpu)]),
            None => ExeKind::Unknown,
        };
    }
    if be == FAT_MAGIC || be == FAT_MAGIC_64 {
        let entry = if be == FAT_MAGIC { 20 } else { 32 };
        let Some(count) = u32_at(head, 4, true) else { return ExeKind::Unknown };
        // 通用二进制最多也就几个架构；数字离谱说明不是 Mach-O（比如 Java 的 class 文件也用 cafebabe）。
        if count == 0 || count > 16 {
            return ExeKind::Unknown;
        }
        let mut archs = Vec::new();
        for i in 0..count as usize {
            match u32_at(head, 8 + i * entry, true) {
                Some(cpu) => archs.push(cpu_name(cpu)),
                None => return ExeKind::Unknown,
            }
        }
        return ExeKind::MachO(archs);
    }
    ExeKind::Unknown
}

fn u32_at(b: &[u8], off: usize, big_endian: bool) -> Option<u32> {
    let s: [u8; 4] = b.get(off..off + 4)?.try_into().ok()?;
    Some(if big_endian { u32::from_be_bytes(s) } else { u32::from_le_bytes(s) })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn thin(cpu: u32) -> Vec<u8> {
        let mut v = MH_MAGIC_64.to_le_bytes().to_vec();
        v.extend(cpu.to_le_bytes());
        v.extend([0u8; 24]);
        v
    }

    #[test]
    fn thin_binaries() {
        assert_eq!(classify(&thin(CPU_TYPE_X86_64)), ExeKind::MachO(vec!["x86_64"]));
        assert!(classify(&thin(CPU_TYPE_X86_64)).needs_rosetta());
        assert!(!classify(&thin(CPU_TYPE_ARM64)).needs_rosetta());
    }

    #[test]
    fn fat_binary() {
        let mut v = FAT_MAGIC.to_be_bytes().to_vec();
        v.extend(2u32.to_be_bytes());
        for cpu in [CPU_TYPE_X86_64, CPU_TYPE_ARM64] {
            v.extend(cpu.to_be_bytes());
            v.extend([0u8; 16]);
        }
        let k = classify(&v);
        assert_eq!(k, ExeKind::MachO(vec!["x86_64", "arm64"]));
        assert!(!k.needs_rosetta());
    }

    #[test]
    fn others() {
        assert_eq!(classify(b"#!/bin/sh\n"), ExeKind::Script);
        assert_eq!(classify(b"MZ"), ExeKind::Unknown);
        assert_eq!(classify(&[0xca, 0xfe, 0xba, 0xbe, 0, 0, 0, 50]), ExeKind::Unknown);
    }

    #[test]
    fn real_system_binary() {
        // macOS 自带的 /bin/ls 至少含 arm64。
        let k = inspect(Path::new("/bin/ls")).unwrap();
        assert!(k.archs().contains(&"arm64"), "{k:?}");
    }
}
