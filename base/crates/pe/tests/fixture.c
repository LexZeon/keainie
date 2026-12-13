/* SPDX-License-Identifier: LGPL-2.1-or-later
 * 测试用的小 dll：里面有各种要重定位的指针。同一份源码按两个基址各链接一次（见 two_bases.rs）；
 * crates/host 的测试真的执行它。 */
typedef int (*fn)(int);
static int twice(int x) { return x * 2; }
static int thrice(int x) { return x * 3; }
__declspec(dllexport) int numbers[3000] = {1, 2, 3}; /* 跨好几页 */
__declspec(dllexport) fn table[600] = {[0] = twice, [1] = thrice, [599] = twice}; /* 指针分在两页上 */
static const char *const names[] = {"alpha", "beta", "gamma"};
__declspec(dllexport) int zeroed[5000]; /* 文件里没有内容，装进内存要补零 */
__declspec(dllexport) int add_one(int x) { return table[x & 1](x) + numbers[x & 3] + names[x & 1][0] + zeroed[x & 7]; }
__declspec(dllexport) void *self_pointer = &self_pointer;
#ifdef __x86_64__
/* 线程数据块里的一格，直接从 gs 取：Windows 的 64 位代码就是这样找到自己的线程的 */
__declspec(dllexport) unsigned long long from_gs(unsigned long long offset) { unsigned long long v; __asm__ volatile("movq %%gs:(%1), %0" : "=r"(v) : "r"(offset)); return v; }
/* 中途回一趟底座，前后各看一次：两次都要是自己的线程数据块 */
__declspec(dllexport) int same_thread_after(void (*f)(void)) { unsigned long long self = from_gs(0x30), peb = from_gs(0x60); f(); return self == from_gs(0x30) && peb == from_gs(0x60); }
/* 现在用的栈在哪 */
__declspec(dllexport) unsigned long long where_stack(void) { volatile char here = 0; return (unsigned long long)&here; }
/* 照真 Windows 的那道题（start_stack_grow）：从线程数据块的 StackLimit（NT_TIB 第 3 项）往下一页一页写，返回栈往下长了多少 */
__declspec(dllexport) unsigned long long stack_grows(int pages) {
    char *volatile *tib = (char *volatile *)from_gs(0x30); volatile char *limit = tib[2]; int i;
    for (i = 1; i <= pages; i++) limit[-i * 0x1000] = 1;
    return (unsigned long long)(limit - tib[2]);
}
#endif
/* 整数和小数混着传，后面几个走栈：核对 Windows 的调用约定 */
__declspec(dllexport) double mix(int a, double b, long long c, float d, int e, double f, short g) { return a + b * 2 + (double)c * 3 + d * 4 + e * 5 + f * 6 + g * 7; }
/* 反过来调用底座给的函数，七个参数 */
typedef long long (*host_fn)(int, long long, int, long long, int, long long, int);
__declspec(dllexport) long long call_back(host_fn f, int x) { return f(x, -2, 3, 1LL << 40, 5, -6, 7) + x; }
__declspec(dllexport) int writes(int x) { zeroed[4999] += x; return zeroed[4999]; }
int __stdcall entry(void *module, unsigned reason, void *reserved) { return module && reason < 4 && !reserved; }
