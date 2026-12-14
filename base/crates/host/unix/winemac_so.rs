// SPDX-License-Identifier: LGPL-2.1-or-later
//! 替身 `winemac.so`（ADR 0235）：DXMT 的 `winemetal.so` 链接时写着要 `@rpath/winemac.so`，可是一个函数也不从它拿
//! （要的表照名字在整个进程里找）。底座先装上这个空的同名替身，macOS 就不去找 Wine 自己的。build.rs 单独编成一个 dylib。
