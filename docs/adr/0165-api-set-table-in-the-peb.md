# 0165：底座照 Wine 的 unix 侧放 API 集合表

- 状态：已采用（x86_64 上经钉死的 k6 运行时验证，2026-12-13）
- 日期：2026-12-13
- 关联：ADR 0162（第 ② 关走 ntdll.dll 自己的启动流程）、ADR 0164（底座的盘）

## 背景
ADR 0164 在开发目录里给 Wine 的 ntdll.dll 加了 `FILE_EXECUTE` 的改动，kernel32.dll 装上了，接着不出声地以 0x35（找不到 dll）退出。
hello.exe 导入的 `api-ms-win-crt-runtime-l1-1-0.dll` 这类名字不是真文件，是 API 集合的名字（文档「Windows API sets」），
装载器照一张表换成真正的 dll（这里是 ucrtbase.dll）。

Wine 的 ntdll.dll 从 PEB 的 ApiSetMap 找这张表。表由 Wine 的 unix 侧放（`dlls/ntdll/unix/loader.c` 的 `load_apiset_dll`，
LGPL，只为接口）：
- 把 `apisetschema.dll` 整个只读地映射进来（`SEC_COMMIT`、`PAGE_READONLY`，不是当映像）；
- 找第一个叫 `.apiset` 的节，查节在文件里的那一段整个都在，开头的 Version 是 6，接着的 Size 不比节大；
- 把节在文件里的开头填进 PEB 的 ApiSetMap。放不了就说一句，接着跑。

## 决定
底座照着做（`base_host::api_sets`）：
- `find`：照上面三条查，表的内容一个字节不动；
- `place`：用 `Calls::map_read_only` 映射。它和程序自己 `NtCreateSection(SEC_COMMIT, PAGE_READONLY)` 再 `NtMapViewOfSection`
  走同一条路，程序查得到：映射的、只读的，写了会出错。`map_image` 和它共用同一段代码；
- `run_in_ntdll` 从 ntdll.dll 所在的文件夹（就是挂成 `C:\windows\system32` 的那个）拿 `apisetschema.dll`，表的地址写进 PEB 的
  0x68（Wine 的 include/winternl.h，64 位）。放不了时说「底座：没放 API 集合表：…」，接着跑，和 Wine 一样。

顺手加了一处调试提示：设了 `KEAINIE_BASE_VERBOSE` 时，程序每映射一个映像，底座说一句放在哪、多大。
崩在哪个 dll 里，拿崩溃地址对一下就知道。

## 测试
- `host/tests/api_sets.rs`：
  - 用 mingw 编一个只有 `.apiset` 节的小 dll（`apiset.c`），找得到，开头是 6；
  - 版本不是 6、表比节大、没有这个节、文件在节中间断了，这四种都不认；
  - 映射以后查到的是映射的、已提交、只读的，从文件开头映射，写会出错；
  - 文件不存在时错误里有文件名；
  - 钉死运行时里那份真的 `apisetschema.dll` 也找得到，列了几百个名字。
- 变异检查：去掉版本检查，测试失败。
- 第 ② 关的测试（`scripts/check-base.sh` 带上）多查一条：没说「没放 API 集合表」。
- `scripts/check-base.sh` 全过：198 个通过，0 个失败。

## 结果
用开发目录里带 `FILE_EXECUTE` 改动的 ntdll.dll 跑 hello.exe：
- kernel32.dll、kernelbase.dll、ucrtbase.dll 都映射进来了，不再说找不到 dll；
- 接着调用了还没做的 `NtGetNlsSectionPtr`、`NtInitializeNlsFiles`；
- 最后崩在 kernelbase.dll 的 `init_locale`（偏移 0x87c05）：它拿 `RtlGetLocaleFileMappingAddress`（要 `NtInitializeNlsFiles`）
  和 `NtGetNlsSectionPtr` 的结果当地址用，两个调用都没做，拿到的是乱的。

钉死的 k6 ntdll.dll 还停在 ADR 0164 说的 c0000022，第 ② 关的测试照旧钉在那里。

## 下一步
做 NLS 表的两个调用（照 Wine unix 侧的 `dlls/ntdll/unix/env.c`）：
- `NtInitializeNlsFiles` 只读地映射 `locale.nls`，告诉默认的 LCID；
- `NtGetNlsSectionPtr` 按种类（排序 9、代码页 11、规范化 12 等）先找 `\NLS\NlsSection…` 这个名字的 section，没有就从文件建一个，
  再只读地映射进来。

这些文件是 Wine 自己的数据，在运行时的 `share/wine/nls` 里。

## 没选的
- **把表做进底座、不读 `apisetschema.dll`**：表跟着 Wine 的版本变，底座自己抄一份就会和 ntdll.dll 对不上。
- **映射成映像（`SEC_IMAGE`）**：Wine 不这么做。表在文件里的位置和在内存里的位置不一样，当映像映射，填进 PEB 的地址就错了。
