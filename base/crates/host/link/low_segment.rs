// SPDX-License-Identifier: LGPL-2.1-or-later
//! 占住前面 8 GB 的空段（ADR 0132、0246）：不占磁盘、只占地址，大小就是 `low::LOW` 的大小。
//!
//! build.rs 把它单独编成一个目标文件，只链进可执行文件和测试，不进 `libbase_host.dylib`：dylib 不能放在固定的地址上，
//! 而且可执行文件里有这一段时，Rosetta 不预先翻译它里面的代码（ADR 0246），所以底座的代码都放在 dylib 里。
//! 符号不导出；`no_dead_strip`：没人引用它，链接器也要留着。做法参考了 Wine：loader/main.c 的 WINE_RESERVE
//! （CrossOver 26.3.0 的源码），Copyright 2000 Alexandre Julliard，LGPL-2.1-or-later。
#![no_std]

core::arch::global_asm!(
    ".zerofill KEAINIE_LOW,KEAINIE_LOW,_keainie_base_low,0x1fffff000,12",
    ".no_dead_strip _keainie_base_low",
);
