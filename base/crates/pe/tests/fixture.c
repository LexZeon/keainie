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
/* 整数和小数混着传，后面几个走栈：核对 Windows 的调用约定 */
__declspec(dllexport) double mix(int a, double b, long long c, float d, int e, double f, short g) { return a + b * 2 + (double)c * 3 + d * 4 + e * 5 + f * 6 + g * 7; }
/* 反过来调用底座给的函数，七个参数 */
typedef long long (*host_fn)(int, long long, int, long long, int, long long, int);
__declspec(dllexport) long long call_back(host_fn f, int x) { return f(x, -2, 3, 1LL << 40, 5, -6, 7) + x; }
__declspec(dllexport) int writes(int x) { zeroed[4999] += x; return zeroed[4999]; }
int __stdcall entry(void *module, unsigned reason, void *reserved) { return module && reason < 4 && !reserved; }
