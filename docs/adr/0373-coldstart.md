# ADR 0373　底座启动时只查一遍全年时区，按依赖装替身

- 日期 2026-12-27，试做，B210。[实测和复测](../research/coldstart.md)
- 依据为 POSIX localtime_r、微软 DYNAMIC_TIME_ZONE_INFORMATION、真 Windows 的 `dynamic_zone_*` 和 `time_zone_*`，
  以及苹果公开的 mach-o/loader.h、mach-o/nlist.h、dlfcn.h、CFString.h。接 [ADR 0235](0235-unix-libraries-of-other-dlls.md) 和 [ADR 0266](0266-stand-in-strings.md)。

装载器先查动态时区，随即打开 TimeZoneInformation。两次都按日查全年，再二分到换钟那一秒。
映射程序前先开一条短线程查，和装库同时做。第一次查询若先到就由它算，线程开不成也一样。
只在第一次开始查的一秒内共用结果，按单调钟算。每次仍取 UTC 年、时区名、当前偏差和夏令时标志，任一不同就重算。
不写盘，不改注册表填值时机。代价是早退或根本不问时区的程序可能白查一遍。
若同一秒内时区库原地改写，只改了别的日期的规则，这一秒内可能还用旧规则。

以前第一个 unix 库要用替身时，三份全装。现在逐个看 Mach-O 加载命令，连只要名字、一个函数也不要的依赖都算。
平面名字空间、符号表缺失或带动态查找的仍装全套。每份各自记一次，给底座的入口填好才装要它的库。
保留原有的库来源和导入检查。没声明依赖却自己用 dlsym 找其他替身的情形，还得用实际程序核对。
替身 ntdll.so 只有把非 ASCII 的 UTF-8 转成 UTF-16 时才用 CoreFoundation 合成 NFC，
到那时才装。缺接口和创建字符串失败一样保留原字。别的库照旧可以先带进这个框架。

苹果 ld(1) 的 `-dead_strip_dylibs` 用在 x86_64 壳和宿主。最小进程对照和未定义符号表显示，两处都链接了没有引用的转码库。
由链接器判断哪些依赖没有用，不写死要删的库名。替身保留自己的 install name 和原链接方式。
