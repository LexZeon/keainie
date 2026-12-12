/* SPDX-License-Identifier: LGPL-2.1-or-later
 * 测试用的小 dll：里面有各种要重定位的指针。同一份源码按两个基址各链接一次（见 two_bases.rs）。 */
typedef int (*fn)(int);
static int twice(int x) { return x * 2; }
static int thrice(int x) { return x * 3; }
__declspec(dllexport) int numbers[3000] = {1, 2, 3}; /* 跨好几页 */
__declspec(dllexport) fn table[600] = {[0] = twice, [1] = thrice, [599] = twice}; /* 指针分在两页上 */
static const char *const names[] = {"alpha", "beta", "gamma"};
__declspec(dllexport) int zeroed[5000]; /* 文件里没有内容，装进内存要补零 */
__declspec(dllexport) int add_one(int x) { return table[x & 1](x) + numbers[x & 3] + names[x & 1][0] + zeroed[x & 7]; }
__declspec(dllexport) void *self_pointer = &self_pointer;
int __stdcall entry(void *module, unsigned reason, void *reserved) { return module && reason < 4 && !reserved; }
