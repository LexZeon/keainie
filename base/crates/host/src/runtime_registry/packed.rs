// SPDX-License-Identifier: LGPL-2.1-or-later
//! ADR 0262、0319、0320。拼包时照旧从空盘跑完两批登记，只把不随机器走的部分带走。
//! 清单来源、登记时新建的文件夹、种子装在一个文件里，一起核对、一起换。没有、坏了、
//! 运行时变了就回到逐个文件找资源和两次 regsvr32。用过的环境仍只映射自己的种子。

use super::{ready_file, Own};
use base_nt::{registrar, system_keys};
use std::io;
use std::path::Path;

pub(super) const PACK: &str = "KEAINIE_BASE_PACK_SEED";
pub(super) const MAGIC: &[u8] = b"KNFIRST1";

/// sysreg.c 量过的机器字段、附件由开门的机器填。没有逻辑处理器就不带任何一把编号键。
pub(super) fn blank() -> Vec<registrar::Step> {
    system_keys::steps(&system_keys::Facts {
        machine: &base_nt::info::Machine { processors: 0, physical_pages: 0, signature: 0 },
        vendor: "",
        processor: "",
        mhz: 0,
        computer: "",
        guid: "",
        mono: false,
        gecko: None,
        powershell: false,
    })
}

/// 路径不随包走。两套文件的名字、大小、修改时间仍逐一算进去（和环境里的种子用同一次查询）。
fn identity(print: &str) -> Option<String> {
    let (_, files) = print.rsplit_once('\n')?;
    Some(Own::identity(files, &format!("{:016x}", system_keys::PRINT)))
}

/// 和指纹一样用 FNV-1a 查残缺。包本身由安装器核对 SHA256。
fn check(bytes: impl Iterator<Item = u8>) -> [u8; 8] {
    bytes.fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3)).to_le_bytes()
}

// ADR 0357：拼包和本机预备各有自己的文件头。校验覆盖所有以零结尾的字段和种子本身。
pub(super) fn header(magic: &[u8], fields: &[&str], seed: &[u8]) -> Vec<u8> {
    let mut bytes = Vec::from(magic);
    bytes.extend([0; 8]);
    for field in fields {
        bytes.extend(field.as_bytes());
        bytes.push(0);
    }
    let sum = check(bytes[magic.len() + 8..].iter().chain(seed).copied());
    bytes[magic.len()..][..8].copy_from_slice(&sum);
    bytes
}

pub(super) fn checked<'a>(magic: &[u8], bytes: &'a [u8]) -> Option<&'a [u8]> {
    let (sum, rest) = bytes.strip_prefix(magic)?.split_first_chunk::<8>()?;
    (*sum == check(rest.iter().copied())).then_some(rest)
}

fn encode(fields: [&str; 5], seed: &[u8]) -> Vec<u8> {
    let mut bytes = header(MAGIC, &fields, seed);
    bytes.extend(seed);
    bytes
}

#[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
pub(crate) struct Packed {
    pub wide: Vec<String>,
    pub narrow: Vec<String>,
    user: String,
    folders: Vec<String>,
    seed: Vec<u8>,
}

fn valid(part: &str) -> bool {
    !matches!(part, "" | "." | "..") && !part.contains(['/', '\\', ':', '\r', '\n'])
}

pub(super) fn folders(text: &str) -> Option<Vec<String>> {
    text.lines().map(|s| s.split('\\').all(valid).then(|| s.to_owned())).collect()
}

fn decode(bytes: &[u8], print: &str) -> Option<Packed> {
    let rest = checked(MAGIC, bytes)?;
    let mut parts = rest.splitn(6, |b| *b == 0);
    let mut field = || std::str::from_utf8(parts.next()?).ok();
    if field()? != identity(print)? {
        return None;
    }
    let user = field()?.to_owned();
    let list = |s: &str| s.lines().map(|name| valid(name).then(|| name.to_owned())).collect::<Option<Vec<_>>>();
    let wide = list(field()?)?;
    let narrow = list(field()?)?;
    let folders = folders(field()?)?;
    let seed = parts.next()?;
    let size = u32::from_le_bytes(*seed.first_chunk()?) as usize;
    (size == seed.len()).then(|| Packed { wide, narrow, user, folders, seed: seed.to_vec() })
}

pub(crate) fn read(system: &Path, print: &str) -> Option<Packed> {
    if std::env::var_os(PACK).is_some() {
        return None;
    }
    let file = ready_file(system)?.with_file_name("firstopen.bin");
    let mut bytes = Vec::new();
    std::io::Read::read_to_end(&mut super::seed_file(&file).ok()?, &mut bytes).ok()?;
    decode(&bytes, print)
}

pub(super) fn save(home: &Path, print: &str, user: &str, folders: &[String], seed: &[u8]) -> io::Result<()> {
    let id = identity(print).ok_or(io::ErrorKind::InvalidData)?;
    let wide = std::fs::read_to_string(home.join("amd64.list"))?;
    let narrow = std::fs::read_to_string(home.join("x86.list"))?;
    let bytes = encode([&id, user, &wide, &narrow, &folders.join("\n")], seed);
    decode(&bytes, print).ok_or(io::ErrorKind::InvalidData)?;
    std::fs::write(home.join("seed"), bytes)
}

impl Packed {
    pub(super) fn local(self, own: &Own) -> Option<(Vec<u8>, Vec<String>)> {
        if self.user != own.user {
            return None;
        }
        // 不重放不变的系统项。与 dll 脚本同名的值要保留最后登记的那一份。
        let mut tree = registrar::Tree::from_seed(own.user, &self.seed)?;
        let fixed: std::collections::HashSet<_> = blank().into_iter().collect();
        let mut changes = (own.keys)();
        changes.retain(|step| !fixed.contains(step));
        tree.register(&changes);
        Some((tree.to_bytes(), self.folders))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ADR 0357：本机预备和拼包共用校验以后，拼包的五段顺序、校验范围和字节序照旧。
    #[test]
    fn firstopen_format_is_unchanged() {
        let bytes = encode(["a", "b", "c", "d", "e"], &[4, 0, 0, 0]);
        let expected = [b"KNFIRST1" as &[u8], &[224, 10, 136, 195, 89, 26, 183, 162], b"a\0b\0c\0d\0e\0\x04\0\0\0"];
        assert_eq!(bytes, expected.concat());
    }

    #[test]
    fn moved_but_not_changed() -> std::io::Result<()> {
        let print = "旧位置\n文件";
        let id = identity(print).ok_or(io::ErrorKind::InvalidData)?;
        let seed = registrar::Tree::new("U").to_bytes();
        let make = |dll, folder| encode([&id, "U", dll, "", folder], &seed);
        let bytes = make("a.dll", r"Users\Public");
        for end in 0..bytes.len() {
            assert!(decode(&bytes[..end], print).is_none());
        }
        let mut bad = bytes.clone();
        bad[24] ^= 1;
        assert!(decode(&bad, print).is_none());
        assert!(decode(&make("../a.dll", ""), print).is_none());
        assert!(decode(&make("a.dll", r"Users\..\.."), print).is_none());
        assert!(decode(&bytes, "旧位置\n新文件").is_none());
        let again = decode(&bytes, "新位置\n文件").ok_or(io::ErrorKind::InvalidData)?;
        assert_eq!(again.seed, seed);
        assert_eq!(again.folders, [r"Users\Public"]);
        Ok(())
    }

    /// sysreg.c、wowreg.c。空白机器登记一次，分别换处理器、附件和环境，再和各自从头摆的逐字节比。
    #[test]
    fn same_bytes_on_different_machines() {
        let user = "S-1-5-21-1";
        let build = |steps: &[registrar::Step]| {
            let mut tree = registrar::Tree::new(user);
            tree.register(steps);
            tree.to_bytes()
        };
        let seed = build(&blank());
        for (processors, mono, gecko, powershell) in [(1, false, None, false), (12, true, Some("2.0"), true)] {
            let machine = base_nt::info::Machine { processors, physical_pages: 1024, signature: 0x100 };
            let facts = system_keys::Facts {
                machine: &machine,
                processor: "P",
                vendor: "V",
                mhz: 80,
                computer: "PC",
                guid: "number",
                mono,
                gecko,
                powershell,
            };
            let keys = || system_keys::steps(&facts);
            let own = Own { user, keys: &keys, print: String::new(), shared: String::new(), different: &Vec::new };
            let packet =
                Packed { wide: vec![], narrow: vec![], user: user.into(), folders: vec![], seed: seed.clone() };
            assert!(packet.local(&own).is_some_and(|(bytes, _)| bytes == build(&keys())));
        }
    }
}
