// SPDX-License-Identifier: LGPL-2.1-or-later
// 替身 ntdll.so 里的字符串小函数（ADR 0266）：`ntdll_umbstowcs`、`ntdll_wcstoumbs`、`ntdll_wcsicmp`、`ntdll_wcsnicmp`。
// 运行时的 unix 库拿它们在 Mac 的字（UTF-8）和 Windows 的字（UTF-16）之间换、不分大小写比名字。都在替身里做，不过桥。
// 替身（unix/ntdll_so.rs）和底座的测试都 include! 这一份，只用核心库。
//
// 约定照 Wine 的 dlls/ntdll/unix/env.c 和 dlls/ntdll/locale_private.h（CrossOver 26.3.0，LGPL，只当接口线索，
// 运行时的库是照它写的）：长度都按单位算（UTF-8 是字节，UTF-16 是 16 位）；放不下就截断，返回写了几个；
// 坏的 UTF-8、落单的代理项换成 U+FFFD；Mac 上的 UTF-8 一定是 Unix 这边的字。

/// UTF-8 换成 UTF-16，写进 `dst`，返回写了几个。坏的字节照 Unicode 的「最大子部分」规则换成 U+FFFD
/// （和 `String::from_utf8_lossy` 一样）。放不下时截断，代理对不拆开（Wine 会先写半个，这里不写）。
pub fn utf8_to_utf16(src: &[u8], dst: &mut [u16]) -> usize {
    let mut written = 0;
    for c in String::from_utf8_lossy(src).chars() {
        let mut pair = [0u16; 2];
        let units = c.encode_utf16(&mut pair);
        if written + units.len() > dst.len() {
            break;
        }
        dst[written..written + units.len()].copy_from_slice(units);
        written += units.len();
    }
    written
}

/// UTF-16 换成 UTF-8，写进 `dst`：返回写了几个字节、是不是每个都换得了（落单的代理项换成 U+FFFD 就不是）。
/// 放不下时截断，一个字不拆开。
pub fn utf16_to_utf8(src: &[u16], dst: &mut [u8]) -> (usize, bool) {
    let (mut written, mut all) = (0, true);
    for c in char::decode_utf16(src.iter().copied()) {
        let c = c.unwrap_or_else(|_| {
            all = false;
            char::REPLACEMENT_CHARACTER
        });
        let mut bytes = [0u8; 4];
        let bytes = c.encode_utf8(&mut bytes).as_bytes();
        if written + bytes.len() > dst.len() {
            break;
        }
        dst[written..written + bytes.len()].copy_from_slice(bytes);
        written += bytes.len();
    }
    (written, all)
}

/// 一个 UTF-16 单位的大写：只认大写以后还是一个单位的（和底座比文件名、键名的一样，`base_nt::listing`），别的原样
pub fn upper(unit: u16) -> u16 {
    let mut upper = char::from_u32(u32::from(unit)).map(char::to_uppercase);
    match (upper.as_mut().and_then(Iterator::next), upper.as_mut().and_then(Iterator::next)) {
        (Some(one), None) if (one as u32) <= 0xffff => one as u16,
        _ => unit,
    }
}

/// 不分大小写比两串（`next` 给第 i 个单位，0 是结尾）：一个个比大写以后的差，不一样或者到了结尾就返回差；
/// 最多比 `most` 个，比完都一样答 0（`ntdll_wcsnicmp`；`ntdll_wcsicmp` 不限）
pub fn compare_ignoring_case(a: impl Fn(usize) -> u16, b: impl Fn(usize) -> u16, most: Option<usize>) -> i32 {
    let mut i = 0;
    loop {
        if most.is_some_and(|most| i >= most) {
            return 0;
        }
        let (x, y) = (a(i), b(i));
        let difference = i32::from(upper(x)) - i32::from(upper(y));
        if difference != 0 || x == 0 {
            return difference;
        }
        i += 1;
    }
}
