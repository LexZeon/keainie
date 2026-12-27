// SPDX-License-Identifier: MIT
// Mesa「Environment Variables」：只给这份无窗口构建的 C 代码两个固定选项。
// KosmicKrisp 没有变换反馈，自动探测只到 2.1。ADR 0329 记录了这个上限的代价。
// 不导出 getenv，不调用 setenv，其他库、客户程序和子进程看不到这两个值。
#pragma once
// Meson 把 -include 也交给 .S，汇编文件读不了下面的 C
#ifndef __ASSEMBLER__
#include <stdlib.h>
#include <string.h>
static inline char *keainie_gl_option(const char *key)
{
    // 不带 COMPAT：带了的话，要核心的也给兼容（get_gl_override）
    static char gl[] = "4.5", glsl[] = "450";
    if (!strcmp(key, "MESA_GL_VERSION_OVERRIDE")) return gl;
    if (!strcmp(key, "MESA_GLSL_VERSION_OVERRIDE")) return glsl;
    return getenv(key);
}
#define getenv(key) keainie_gl_option(key)
#endif
