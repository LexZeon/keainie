//! 看 .msi 文件坏没坏：不打开、不安装，只看外层的容器（公开文档 [MS-CFB]「Compound File Binary File Format」）。
//! 没下完的 msi 交给 msiexec 只答一个错误号，在这里就能说清楚（ADR 0320）。

use std::fs::File;
use std::io;
use std::os::unix::fs::FileExt;
use std::path::Path;

/// 看出来的
#[derive(Debug, PartialEq, Eq)]
pub enum State {
    Whole,
    /// 开头对，后面缺：没下完、拷坏了
    Cut,
    /// 根本不是这种文件（比如存成了网页）
    Other,
}

/// 头里直接写着的 FAT 扇区有几个（2.2 节），再多的写在 DIFAT 扇区里（2.5 节）
const IN_HEADER: usize = 109;

pub fn state(path: &Path) -> io::Result<State> {
    let file = File::open(path)?;
    let size = file.metadata()?.len();
    let word = |at: u64| -> io::Result<u32> {
        let mut out = [0; 4];
        file.read_exact_at(&mut out, at)?;
        Ok(u32::from_le_bytes(out))
    };
    let mut head = [0; 8];
    if size < 8 || file.read_exact_at(&mut head, 0).is_err() || head != *b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1" {
        return Ok(State::Other);
    }
    // 从这里起读不到的就是缺了
    let whole = || -> io::Result<bool> {
        let shift = word(0x1c)? >> 16;
        if !matches!(shift, 9 | 12) {
            return Ok(false);
        }
        // 第 n 个扇区从哪开始：头占掉头一个
        let start = |sector: u32| (u64::from(sector) + 1) << shift;
        let per = 1usize << (shift - 2);
        let (fats, mut difat) = (word(0x2c)? as usize, word(0x44)?);
        // 扇区不会比文件还多：坏文件写着 42 亿个的，一个个跟下去要十几秒
        let Some(last) = fats.checked_sub(1).filter(|_| (fats as u64) << shift < size) else { return Ok(false) };
        // 最后一个 FAT 扇区在哪：它管着文件最后那一段
        let at = if last < IN_HEADER {
            word(0x4c + 4 * last as u64)?
        } else {
            let (skip, index) = ((last - IN_HEADER) / (per - 1), (last - IN_HEADER) % (per - 1));
            for _ in 0..skip {
                difat = word(start(difat) + 4 * (per as u64 - 1))?;
            }
            word(start(difat) + 4 * index as u64)?
        };
        let mut fat = vec![0; 1 << shift];
        file.read_exact_at(&mut fat, start(at))?;
        // 用着的最后一个扇区要在文件里；它自己可以不满（写到哪算哪）
        const FREE: u32 = u32::MAX;
        let used = fat.as_chunks::<4>().0.iter().rposition(|entry| u32::from_le_bytes(*entry) != FREE);
        Ok(used.is_none_or(|used| start((last * per + used) as u32) < size))
    };
    match whole() {
        Ok(true) => Ok(State::Whole),
        Ok(false) => Ok(State::Cut),
        Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => Ok(State::Cut),
        Err(e) => Err(e),
    }
}

/// 测试用：最小的完整容器，里面只有一个 FAT 扇区。不是能装的安装包
pub fn smallest() -> Vec<u8> {
    let mut file = vec![0xff; 1024];
    file[..512].fill(0);
    file[..8].copy_from_slice(b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1");
    (file[0x1e], file[0x2c]) = (9, 1);
    // FAT 自己占着头一个扇区（FATSECT）
    file[512] = 0xfd;
    file
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 有 `fats` 个 FAT 扇区、每个扇区 512 字节的容器，全用满，只留最后 `free` 个空着
    fn container(fats: usize, free: usize) -> Vec<u8> {
        const PER: usize = 128;
        let difats = fats.saturating_sub(IN_HEADER).div_ceil(PER - 1);
        let sectors = fats * PER - free;
        let mut file = vec![0; 512 * (1 + sectors)];
        let mut put = |at: usize, n: u32| file[at..at + 4].copy_from_slice(&n.to_le_bytes());
        put(0x1c, 9 << 16 | 0xfffe);
        put(0x2c, fats as u32);
        put(0x44, fats as u32);
        put(0x48, difats as u32);
        // FAT 扇区放在最前面，DIFAT 扇区跟在后面
        for i in 0..fats {
            let at = if i < IN_HEADER {
                0x4c + 4 * i
            } else {
                let (which, index) = ((i - IN_HEADER) / (PER - 1), (i - IN_HEADER) % (PER - 1));
                512 * (1 + fats + which) + 4 * index
            };
            put(at, i as u32);
        }
        for i in 0..difats {
            put(512 * (1 + fats + i) + 4 * (PER - 1), (fats + i + 1) as u32);
        }
        for i in 0..fats * PER {
            put(512 + 4 * i, if i < sectors { 0xffff_fffe } else { u32::MAX });
        }
        file[..8].copy_from_slice(b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1");
        file
    }

    #[test]
    fn a_file_cut_anywhere_is_seen() {
        let path = std::env::temp_dir().join(format!("keainie-msi-{}", std::process::id()));
        let of = |bytes: &[u8]| {
            std::fs::write(&path, bytes).unwrap();
            state(&path).unwrap()
        };
        for (fats, free) in [(1, 0), (1, 5), (3, 100), (IN_HEADER, 1), (IN_HEADER + 1, 0), (400, 7)] {
            let whole = container(fats, free);
            assert_eq!(of(&whole), State::Whole, "{fats} {free}");
            // 最后一个扇区可以不满
            assert_eq!(of(&whole[..whole.len() - 500]), State::Whole, "{fats} {free}");
            for size in [whole.len() - 512, whole.len() / 2, 600, 512, 100, 8] {
                assert_eq!(of(&whole[..size]), State::Cut, "{fats} {free} {size}");
            }
        }
        assert_eq!(of(&smallest()), State::Whole);
        // 写着 42 亿个 FAT 扇区，管着它们的那一个指着自己：一看就知道不完整，不跟着转
        let mut lies = container(1, 0);
        lies[0x2c..0x30].copy_from_slice(&u32::MAX.to_le_bytes());
        lies[0x44..0x48].copy_from_slice(&0u32.to_le_bytes());
        lies[1020..1024].copy_from_slice(&0u32.to_le_bytes());
        let start = std::time::Instant::now();
        assert_eq!(of(&lies), State::Cut);
        assert!(start.elapsed().as_secs_f64() < 0.5);
        for other in [&b""[..], b"hello", b"<!DOCTYPE html><html>"] {
            assert_eq!(of(other), State::Other);
        }
        std::fs::remove_file(&path).unwrap();
    }
}
