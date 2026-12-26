// SPDX-License-Identifier: LGPL-2.1-or-later
//! .NET 程序的头（ECMA-335 II.25.3.3「CLI header」）里管「几位的进程能装它」的几位。
//!
//! 只有中间代码、不挑处理器的（C# 编译器的 `anycpu`）文件头写的是 32 位的，64 位 Windows 上却开成 64 位的进程、装得进 64 位的进程；
//! 点了「首选 32 位」的（`anycpu32bitpreferred`）文件头一样，开成 32 位的。真 Windows Server 2025 上四种编法都问过（`tools/nt-answers/anycpu.c`）。

/// COMIMAGE_FLAGS_ILONLY、COMIMAGE_FLAGS_32BITREQUIRED（II.25.3.3.1「Runtime flags」）
const IL_ONLY: u32 = 1;
const REQUIRES_32: u32 = 2;
/// 「首选 32 位」：4.5 起才有，标准里没写，编译器写成 `REQUIRES_32 | PREFERS_32`（文档「CorFlags.exe」的 /32BITPREF）
const PREFERS_32: u32 = 0x2_0000;

/// 读出来的那几位
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Clr(u32);

impl Clr {
    /// 头多长（II.25.3.3：Cb 是 72）
    pub const SIZE: usize = 72;

    /// `header` 是头那一段；说自己不够长的不认
    pub fn parse(header: &[u8]) -> Option<Clr> {
        let word = |at: usize| Some(u32::from_le_bytes(header.get(at..at + 4)?.try_into().ok()?));
        (word(0)? as usize >= Clr::SIZE).then_some(Clr(word(16)?))
    }

    /// 只有中间代码：系统不接它的导入、不看它的入口，直接交给 mscoree.dll
    pub fn il_only(self) -> bool {
        self.0 & IL_ONLY != 0
    }

    /// 不挑处理器：文件头写着 32 位，64 位的进程也装得下
    pub fn any_width(self) -> bool {
        self.il_only() && (self.0 & REQUIRES_32 == 0 || self.prefers_32())
    }

    pub fn prefers_32(self) -> bool {
        self.il_only() && self.0 & PREFERS_32 != 0
    }

    /// 文件头写着 32 位的 exe，在 64 位 Windows 上开成 64 位的进程
    pub fn starts_wide(self) -> bool {
        self.any_width() && !self.prefers_32()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header(flags: u32) -> [u8; Clr::SIZE] {
        let mut bytes = [0; Clr::SIZE];
        bytes[..4].copy_from_slice(&72u32.to_le_bytes());
        bytes[16..20].copy_from_slice(&flags.to_le_bytes());
        bytes
    }

    /// 真 Windows Server 2025（anycpu.c）：`exe_anycpu` 是 64 位的进程，`exe_x86`、`exe_anycpu32bitpreferred` 是 32 位的；
    /// 映像信息里「不挑处理器」那一位，`x86` 的没有，另外两种都有
    #[test]
    fn the_flags_say_how_wide_a_process_gets() {
        // （标志，不挑处理器，首选 32 位，开成 64 位的）
        for (flags, any, prefers, wide) in [
            (0x0_0001, true, false, true),
            (0x0_0003, false, false, false),
            (0x2_0003, true, true, false),
            // 带着机器码的（C++/CLI）照文件头
            (0x0_0000, false, false, false),
            (0x2_0002, false, false, false),
        ] {
            let clr = Clr::parse(&header(flags)).unwrap();
            assert_eq!((clr.any_width(), clr.prefers_32(), clr.starts_wide()), (any, prefers, wide), "{flags:#x}");
        }
    }

    #[test]
    fn a_broken_header_is_not_read() {
        let mut short = header(1);
        short[0] = 71;
        assert_eq!(Clr::parse(&short), None);
        assert_eq!(Clr::parse(&header(1)[..18]), None);
    }
}
