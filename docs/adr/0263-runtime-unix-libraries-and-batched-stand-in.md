# 0263 运行时的 unix 库也装，替身 ntdll.so 成批过桥

- 状态：已采纳
- 日期：2026-12-14
- 相关：[0235](0235-unix-libraries-of-other-dlls.md)（别的 dll 的 unix 库、替身）、[0262](0262-registry-seed-from-runtime-scripts.md)（上一轮，枚举器的类）、
  [0264](0264-processor-features.md)（同一轮，放声音时调到空指针）

## 背景

ADR 0262 以后小游戏题还剩最后一行：XAudio2 建主声道时崩了。写了个只问声音设备的小程序：`GetDefaultAudioEndpoint` 答 80070490，
一个输出设备也没有。一路查下去：

- mmdevapi 照默认的驱动名单一个个试，`LoadLibrary("winecoreaudio.drv")` 成功，再拿映像的开头问 `NtQueryVirtualMemory` 的 1000 类
  要它的 unix 库（`winecoreaudio.so`，CoreAudio 那一半）。
- ADR 0235 第 3 条：运行时自己的 dll 旁边的 unix 库一律不装，直接答 C0000135。当时这么定，是因为那里有 Wine 的内核、窗口在 Mac 那一侧的
  那一半（`win32u.so` 这些），底座顶替了它们；而且每个开窗口的程序都去试 `win32u.so`，装到一半缺函数失败，白花 20 毫秒。
  可那个文件夹里也有声音驱动、加密、网络这些底座没有顶替的。
- 就算放它装，`winecoreaudio.so` 从 `@rpath/ntdll.so` 要 12 个函数，替身只有 `NtSetEvent` 一个。

把运行时的 27 个 unix 库都看了一遍（`otool -L` 看要装的库，`nm -m` 看从哪个库拿哪个函数）：除了底座顶替的 3 个，
要 `win32u.so` 或 GStreamer 的 4 个，剩下 20 个只要系统库和替身，要替身的函数从 0 个到 12 个不等。

## 决定

1. **运行时的也装，只有底座顶替的不装**：`unix_libraries::REPLACED` 是 `ntdll.so`、`win32u.so`、`winemac.so`（Wine 的内核、窗口、
   Mac 驱动在 Mac 那一侧的那一半），运行时文件夹里的这三个照旧不装也不试（`win32u.so` 不再白试，ADR 0235 省下的 20 毫秒还在）。
   别的和别人的 unix 库一样：先看要装的库（第 4 条照旧），再看下一条。
2. **装以前看它从替身拿哪些函数**：照苹果公开的 `<mach-o/nlist.h>` 读符号表里的导入（没定义、对外、不是弱导入；`n_desc` 高 8 位是
   从第几个库拿），从替身拿的每个函数替身里都要有（`dlsym` 问替身），缺的一次全说出来：「它要替身里还没有的 ntdll.so:wine_server_call」。
   不等 `dlopen` 失败才知道：`dlopen` 只说第一个缺的，而且失败以前已经把它要的系统框架装进来了。
3. **成批过桥**：替身 ntdll.so 转给底座的函数列在 `base/crates/host/unix/ntdll_calls.rs` 一份名单里（现在 17 个：声音驱动要的
   等待、睡、计时、申请放内存、查系统信息，还有注册表、令牌、进程信息那几个），替身和底座都 `include!` 它、各自展开，次序就是编号，两边不会对不上。
   - 替身：每个函数照 Wine 的 `winternl.h` 的真类型收参数（`BOOLEAN` 收成 u8、`ULONG` 收成 u32），放宽成 u64 排成一列，
     带着编号交给同一个入口 `KEAINIE_BASE_CALL`。窄的参数高位不会带进垃圾；7 个参数的 `NtCreateKey` 第 7 个在栈上，也照 C 调用约定收。
   - 底座：装上替身时把入口填进去；`serve_mac_side` 启动时按名字找好自己的系统调用（`Calls::named`），之后按编号直接调，不比字符串。
     `NtCurrentTeb` 不是系统调用：底座开的线程答它的 TEB，别的线程（CoreAudio、Metal 自己的）答 0，Wine 的 unix 库在那种线程上也不碰 TEB。
   - 以后要新的，名单里照 `winternl.h` 加一行；名单里的名字底座都得有实现，有测试一个个查。
4. **Wine 打日志的四个函数在替身里做，不过桥**（`include/wine/debug.h` 的接口）：默认什么都不打（频道第一次被问时记成全关，之后宏直接看频道）；
   `KEAINIE_BASE_VERBOSE` 打开时打 err、fixme；`WINEDEBUG` 照 Wine 的写法（`+all`、`warn+频道`、`-频道`）再开关。攒到换行再写，
   几条线程不搅在一行里。

依据：Wine 的接口（CrossOver 26.3.0 的 `include/winternl.h`、`include/wine/debug.h`、`dlls/mmdevapi/main.c` 怎么找驱动，只当对接线索），
苹果公开的 `<mach-o/loader.h>`、`<mach-o/nlist.h>`。各个系统调用怎么答还是底座原来照真 Windows 实测的那些。

## 结果

- 只问声音设备的小程序：`GetDefaultAudioEndpoint` 80070490 → 0，输出设备 0 → 1 个（这台 Mac 的扬声器）。
- 运行时的 27 个 unix 库：底座顶替 3 个；装得上 14 个（以前 0 个）：`winecoreaudio`、`bcrypt`、`crypt32`、`ws2_32`、`dwrite`、`odbc32`、
  `msv1_0`、`winebth`、`kerberos`、`netapi32`、`avicap32`、`ctapi32`、`qcap`、`winedmo`；缺替身函数的 7 个；要 `win32u.so`、GStreamer 的 4 个。
- 小游戏：主声道、源声道、开播都答 0，可放声音时调到空指针崩了，是另一件事，见 [ADR 0264](0264-processor-features.md)。
- 测试（`base/crates/host/tests/unix_libraries.rs`、`src/unix_libraries.rs`）：测试用的 unix 库加了两项，经替身调一圈底座（等事件、睡、计时、
  申请放内存、7 个参数的建键、写值读值、NtCurrentTeb 在测试线程上答 0、在底座开的线程上答它的 TEB）、试日志函数默认不打；
  运行时的也装上、能调；底座顶替的三个不装；改掉一个导入的名字（`_NtClose` → `_NtClosX`）就不装；符号表读出从哪个库拿哪个函数；
  名单里除了 NtCurrentTeb 每个底座都有实现。x86_64、arm64 都过。

## 还没做

- 7 个库缺的是 Wine 自己的小函数，不是系统调用：`ntdll_umbstowcs`、`ntdll_wcstoumbs`（Mac 这边的字和 UTF-16 互换）、`ntdll_wcsicmp`、
  `ntdll_wcsnicmp`、`ntdll_get_unix_file_name`（Windows 路径换成 Mac 路径）。下一批在替身里做前四个，最后一个过桥问底座的路径换算。
- `nsiproxy.so` 要 `wine_server_call`（Wine 的服务器协议），底座没有那个服务器，不走这条路。
- 新装得上的那些库（加密、网络、字体）各自的功能还没有题；整卷、真程序没有变化，说明现在的题还没碰到它们。
- 名单里的系统调用从 CoreAudio、Metal 自己的线程上调时，底座没有「这条线程是谁」：现在用到的几个（触发事件、等待、睡、计时）不需要，
  以后加的要看一下。
