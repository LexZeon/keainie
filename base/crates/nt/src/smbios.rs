// SPDX-License-Identifier: LGPL-2.1-or-later
//! 给程序看的 SMBIOS 表（文档「GetSystemFirmwareTable」的 'RSMB'，内容照 DMTF 的公开规格 DSP0134「System Management BIOS Reference
//! Specification」3.0 版：处理器那条里两个字节的核数、线程数从这一版才有，WMI 的 Win32_Processor 要读）：这台「电脑」是谁做的、什么处理器、多少内存。查硬件的程序、按机器收授权的程序会读。
//! 只写真的：做机器的写 Keainie；没有的（序列号、机器的 UUID）照规格写「没有」，不编。

/// 表里要写的
#[derive(Debug, Clone)]
pub struct Facts {
    /// 处理器的名字、厂商（CPUID 第 0 叶）、ID（CPUID 第 1 叶的 EAX，高 4 字节是 EDX，规格 7.5.3）、多少 MHz（不知道是 0）
    pub processor: String,
    pub vendor: String,
    pub id: u64,
    pub mhz: u32,
    pub cores: u32,
    pub threads: u32,
    /// 物理内存，字节
    pub memory: u64,
}

/// 谁做的、第几版。登记项里的（[`crate::system_keys`]）也写这两个
pub const MAKER: &str = "Keainie";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// 「不知道」：好几种单选的格子里都是 2（规格 7.4.1、7.5.5、7.18.1 等）
const UNKNOWN: u8 = 2;
/// 没有错误信息的那块（规格 7.17、7.18）
const NO_ERROR_INFORMATION: u16 = 0xfffe;
/// 没有这个句柄（规格 7.5「Cache Handle」）
const NO_HANDLE: u16 = 0xffff;
const MEMORY_ARRAY: u16 = 0x1000;

/// 一条：头 4 个字节（种类、多长、句柄）、固定的一段、几个以 0 结尾的字、再一个 0（规格 6.1.2、6.1.3）
struct Record {
    bytes: Vec<u8>,
    strings: Vec<u8>,
    count: u8,
}

impl Record {
    fn new(kind: u8, handle: u16) -> Record {
        let [low, high] = handle.to_le_bytes();
        Record { bytes: vec![kind, 0, low, high], strings: Vec::new(), count: 0 }
    }
    /// 一格字：写它是第几个；空的写 0（没有）
    fn text(mut self, text: &str) -> Record {
        if text.is_empty() {
            self.bytes.push(0);
            return self;
        }
        self.count += 1;
        self.bytes.push(self.count);
        self.strings.extend(text.bytes().filter(|&b| b != 0));
        self.strings.push(0);
        self
    }
    fn put(mut self, bytes: &[u8]) -> Record {
        self.bytes.extend_from_slice(bytes);
        self
    }
    fn finish(mut self, out: &mut Vec<u8>) {
        self.bytes[1] = self.bytes.len() as u8;
        out.extend(self.bytes);
        // 一个字都没有的，是两个 0
        if self.strings.is_empty() {
            out.push(0);
        }
        out.extend(self.strings);
        out.push(0);
    }
}

/// RawSMBIOSData（文档「GetSystemFirmwareTable」）：用没用 2.0 的老办法叫、主版本、次版本、DMI 版本、后面多长，再是表
pub fn raw(facts: &Facts) -> Vec<u8> {
    let table = table(facts);
    let mut out = vec![0, 3, 0, 0];
    out.extend_from_slice(&(table.len() as u32).to_le_bytes());
    out.extend(table);
    out
}

fn table(facts: &Facts) -> Vec<u8> {
    let version = VERSION;
    let mut out = Vec::new();
    // 0：BIOS（规格 7.1）。没有真的 ROM：段地址、大小是 0；第 3 位是「不支持这些特性」
    Record::new(0, 0)
        .text(MAKER)
        .text(version)
        .put(&[0; 2])
        .text("")
        .put(&[0])
        .put(&(1u64 << 3).to_le_bytes())
        .put(&[0, 0, 0xff, 0xff, 0xff, 0xff])
        .finish(&mut out);
    // 1：整机（规格 7.2）。UUID 全 0 是「没有」（7.2.1）；怎么开的机：按电源键（6）
    Record::new(1, 1)
        .text(MAKER)
        .text(MAKER)
        .text(version)
        .text("")
        .put(&[0; 16])
        .put(&[6])
        .text("")
        .text("")
        .finish(&mut out);
    // 3：机箱（规格 7.4）：几样状态都不知道
    Record::new(3, 3)
        .text(MAKER)
        .put(&[UNKNOWN])
        .text("")
        .text("")
        .text("")
        .put(&[UNKNOWN; 4])
        // 厂家自己的 4 字节、多高、几根电源线、里面的东西几样、一样多长：都没有
        .put(&[0; 8])
        .text("")
        .finish(&mut out);
    // 4：处理器（规格 7.5）：中央处理器（3）、插着而且开着（0x41）；核数一个字节，放不下写 0xff
    let count = |n: u32| n.min(0xff) as u8;
    let long = |n: u32| (n.min(0xffff) as u16).to_le_bytes();
    Record::new(4, 4)
        .text("CPU 0")
        .put(&[3, UNKNOWN])
        .text(&facts.vendor)
        .put(&facts.id.to_le_bytes())
        .text(&facts.processor)
        // 电压、外频不知道；最快、现在多少 MHz
        .put(&[0; 3])
        .put(&long(facts.mhz))
        .put(&long(facts.mhz))
        .put(&[0x41, UNKNOWN])
        .put(&[NO_HANDLE.to_le_bytes(); 3].concat())
        .text("")
        .text("")
        .text("")
        .put(&[count(facts.cores), count(facts.cores), count(facts.threads)])
        // 能跑 64 位（7.5.9 的第 2 位）、不止一个核（第 3 位）；种类的后一格同样是「不知道」
        .put(&[0b1100, 0, UNKNOWN, 0])
        // 几个核、开着几个、几条线程，两个字节的
        .put(&long(facts.cores))
        .put(&long(facts.cores))
        .put(&long(facts.threads))
        .finish(&mut out);
    // 16：内存插槽的那一组（规格 7.17）：在主板上（3）、系统内存（3）、没有校验（3）；最多多大用后面 8 字节的那格
    Record::new(16, MEMORY_ARRAY)
        .put(&[3, 3, 3])
        .put(&0x8000_0000u32.to_le_bytes())
        .put(&NO_ERROR_INFORMATION.to_le_bytes())
        .put(&1u16.to_le_bytes())
        .put(&facts.memory.to_le_bytes())
        .finish(&mut out);
    // 17：一条内存（规格 7.18）：多大按 MB，放不下 15 位的写 0x7fff、真的在后面 4 字节
    let megabytes = facts.memory >> 20;
    let (short, long) = if megabytes < 0x7fff { (megabytes as u16, 0) } else { (0x7fff, megabytes as u32) };
    Record::new(17, MEMORY_ARRAY + 1)
        .put(&MEMORY_ARRAY.to_le_bytes())
        .put(&NO_ERROR_INFORMATION.to_le_bytes())
        .put(&[0xff; 4])
        .put(&short.to_le_bytes())
        .put(&[UNKNOWN, 0])
        .text("DIMM 0")
        .text("")
        // 哪种内存不知道，细节也不知道（第 2 位）；速度不知道是 0
        .put(&[UNKNOWN, 1 << 2, 0, 0, 0])
        .text("")
        .text("")
        .text("")
        .text("")
        .put(&[0])
        .put(&long.to_le_bytes())
        // 设的速度、最低最高和设的电压：不知道是 0
        .put(&[0; 8])
        .finish(&mut out);
    // 127：完了（规格 7.45）
    Record::new(127, 127).finish(&mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 照规格走一遍：(种类, 固定的一段, 几个字)
    fn walk(mut rest: &[u8]) -> Vec<(u8, Vec<u8>, Vec<String>)> {
        let mut out = Vec::new();
        while !rest.is_empty() {
            let size = rest[1] as usize;
            let (fixed, after) = rest.split_at(size);
            let end = after.windows(2).position(|w| w == [0, 0]).unwrap();
            let strings = after[..end]
                .split(|&b| b == 0)
                .filter(|s| !s.is_empty())
                .map(|s| String::from_utf8(s.to_vec()).unwrap());
            out.push((fixed[0], fixed.to_vec(), strings.collect()));
            rest = &after[end + 2..];
        }
        out
    }

    #[test]
    fn the_table_can_be_walked_and_says_what_was_given() {
        let facts = Facts {
            processor: "Test CPU".into(),
            vendor: "GenuineIntel".into(),
            id: 0x0f8b_fbff_0009_06ea,
            mhz: 2400,
            cores: 12,
            threads: 300,
            memory: 64 << 30,
        };
        let raw = raw(&facts);
        assert_eq!(raw[..4], [0, 3, 0, 0]);
        assert_eq!(u32::from_le_bytes(raw[4..8].try_into().unwrap()) as usize, raw.len() - 8);
        let all = walk(&raw[8..]);
        assert_eq!(all.iter().map(|r| r.0).collect::<Vec<_>>(), [0, 1, 3, 4, 16, 17, 127]);
        // 各条固定的一段多长（规格每一节的 Length）
        assert_eq!(all.iter().map(|r| r.1.len()).collect::<Vec<_>>(), [0x18, 0x1b, 0x16, 0x30, 0x17, 0x28, 4]);
        let (system, cpu, memory) = (&all[1], &all[3], &all[5]);
        assert_eq!(system.2[system.1[5] as usize - 1], "Keainie");
        assert_eq!(system.1[8..0x18], [0; 16], "没有 UUID");
        assert_eq!(cpu.2[cpu.1[0x10] as usize - 1], "Test CPU");
        assert_eq!(cpu.2[cpu.1[7] as usize - 1], "GenuineIntel");
        assert_eq!(cpu.1[8..0x10], [0xea, 0x06, 0x09, 0, 0xff, 0xfb, 0x8b, 0x0f]);
        assert_eq!(cpu.1[0x14..0x18], [0x60, 9, 0x60, 9]);
        // 一个字节放不下的写 0xff，后面两个字节的才是真的
        assert_eq!(cpu.1[0x23..0x26], [12, 12, 0xff]);
        assert_eq!(cpu.1[0x2a..], [12, 0, 12, 0, 0x2c, 1]);
        assert_eq!(memory.1[0xc..0xe], [0xff, 0x7f]);
        assert_eq!(memory.1[0x1c..0x20], (64u32 << 10).to_le_bytes());
        // 小内存直接写在两个字节里
        let small = Facts { memory: 8 << 30, ..facts };
        assert_eq!(walk(&super::raw(&small)[8..])[5].1[0xc..0xe], 8192u16.to_le_bytes());
    }
}
