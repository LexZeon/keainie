# ADR 0227：探路窗口类

- 状态：已采用（探路轮，接 ADR 0225「决定」3）
- 日期：2026-12-14
- 靠的是：文档「RegisterClassExW」「GetClassInfoExW」「UnregisterClassW」「WNDCLASSEXW」「About Window Classes」、系统错误码（1410、1411、87、123）；
  真 Windows 2022、2025 的答案（运行 49259542145，`tools/nt-answers/window/` 的 `Window/class_*` 31 道，两版一样）；
  Wine 11.0（CrossOver 26.3.0 源码包）的 `dlls/user32/class.c`、`dlls/win32u/class.c`（LGPL，只当对接线索：哪些检查在哪一边）。

## 背景
ADR 0226 以后，底座上的 window.exe 停在注册类失败。注册类不用回调（只是一张表），真 Windows 的规矩先问清楚。题照文档写（Codex T-256 还没交，改成请它审题），
只打「有没有」「是不是同一个」「原子在哪一段」，不打句柄、地址、原子的号；错误码在调用后单独一句读。

## 真 Windows 答的（两版一样，本机 Wine k7 也一样）
- **原子**：注册成功答的原子在 0xC000～0xFFFF。同一个名字换一个实例注册、注销以后再注册，答的都是同一个原子；拿原子查（MAKEINTATOM）、拿原子注销都行。
- **名字**：不分大小写（`keainieclassa` 再注册答 1410 ERROR_CLASS_ALREADY_EXISTS，`KEAINIECLASSA` 查得到）；255 个字可以，256 个字答 87，空名字答 123 ERROR_INVALID_NAME。
- **实例**：不是全局类时按（实例、名字）分：同一个实例重名答 1410；别的实例可以注册同名的；拿别的实例、拿空实例都查不到（1411 ERROR_CLASS_DOES_NOT_EXIST）。
  全局类（CS_GLOBALCLASS）：别的实例再注册同名的答 1410，拿空实例查得到。
- **系统的类**：拿空实例查 `Button` 查得到，原子也在 0xC000 以上，样式 0x8B。
- **读回来**：GetClassInfoExW 答的就是这个类的原子；样式、两个额外字节数、窗口过程、实例、光标、背景都是注册时给的，菜单名、图标、小图标是空的，
  类名就是调用时传进去的那个指针。
- **不对的结构**：cbSize 不对、额外字节是负的答 87；没有窗口过程照样注册成功。
- **注销**：答 1；再注销、注销后查都答 1411。
- 底座现在：31 道对上 4 道，都是碰巧（借来的 user32 查不到时自己设 1411）。

## 顺带
- 困难地图里「栈用完那道题在 Server 2025 的某些机器上把整个出题程序弄崩」：这次又碰上了，打出来的是 Intel Xeon Platinum 8573C，
  扩展状态的特性位 0x608e7（带 AMX 的两位），带扩展状态的 CONTEXT 要 0x2d2f 字节（约 11.5 KB），比栈上剩的 10 KB 多，猜得对。
  那一组已经挪进子进程、在这种机器上打 `not_on_this_machine`，整卷别的题不受影响。

## 决定
1. 答案进 `tools/nt-answers/window/` 两份（旧题留原来的，只加这 31 行，放在 `Window/register` 前面，和出题的次序一样）。
2. **先后调一下**：窗口类排在用户态回调前面（ADR 0225 原来是回调第二、类第三）。类不用回调、答案已经在手上、题能直接涨。
   **下一个定型轮做窗口类**：一张（实例、名字）→ 类的表，原子从 0xC000 起分、同名共用；照上面的规矩答 NtUserRegisterClassExWOW、NtUserGetClassInfoEx、
   NtUserUnregisterClass。线索：cbSize、额外字节的检查在 Wine 的 win32u 那一边（`dlls/win32u/class.c`），借来的 user32 不查，底座要查；
   参数怎么摆（WNDCLASSEXW、两个 UNICODE_STRING、菜单名、fnid、flags）是 Wine 的，进 `base_host::wine` 的对接表。系统的类（Button 这些）以后跟着窗口一起做。
3. 再下一个定型轮做用户态回调（ADR 0225「决定」2 不变）。

## 后果
- 这一轮没改底座代码，整卷 1614 / 1679 不变；window.c 多了 31 道，答案进仓库。

## 后来
- 2026-12-14 做了（[ADR 0228](0228-window-classes.md)）。做之前按顾问提醒补问了 7 道：类的原子不在全局原子表里，和注册的窗口消息、剪贴板格式共用窗口系统自己那张表。
- 2026-12-14 Codex T-256 指出 3 处 `same_atom` 拿 0 比、恒假，改了题再问（[ADR 0229](0229-user-callbacks.md)）：查得到的全局类答的就是注册时的原子，查不到的两道去掉这一栏。上面的结论没有靠这一栏的。
