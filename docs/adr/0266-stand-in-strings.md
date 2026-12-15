# 0266 替身第二批：字符串小函数做在替身里，替身先在底座旁边找

- 状态：已采纳
- 日期：2026-12-14
- 相关：[0263](0263-runtime-unix-libraries-and-batched-stand-in.md)（运行时的 unix 库也装、替身缺函数就不装）、[0235](0235-unix-libraries-of-other-dlls.md)（替身）、
  [0265](0265-fail-fast.md)（上一轮）

## 背景

ADR 0263 以后，运行时自己的 27 个 unix 库装得上 14 个。剩下的照 `mach-o/nlist.h` 读导入，缺的都是替身 ntdll.so 里没有的：

| 库 | 做什么 | 缺 |
|---|---|---|
| dnsapi | 查域名 | `ntdll_umbstowcs` |
| secur32 | 加密连接（HTTPS 的握手）、登录用的安全包 | `ntdll_umbstowcs` |
| localspl | 打印 | `ntdll_wcstoumbs` |
| winebus | 手柄、HID 设备 | `ntdll_umbstowcs` |
| mountmgr | 盘符、卷 | `ntdll_get_unix_file_name` 和 4 个字符串函数 |
| winspool | 打印池 | `ntdll_get_unix_file_name` |
| nsiproxy | 网络状态 | `wine_server_call` 等 |

4 个字符串函数是 Mac 的字（UTF-8）和 Windows 的字（UTF-16）互换、不分大小写比名字，不用底座的任何状态。

## 决定

1. `ntdll_umbstowcs`、`ntdll_wcstoumbs`、`ntdll_wcsicmp`、`ntdll_wcsnicmp` 做在替身里，不过桥。逻辑放在
   `base/crates/host/unix/strings.rs`，替身和底座的测试都 `include!` 这一份，测试测的就是替身里跑的。
   约定照 Wine 的 `include/wine/unixlib.h`、`dlls/ntdll/unix/env.c`（只当接口线索，运行时的库是照它写的）：
   - 长度按单位算，放不下就截断，返回写了几个；截断时不拆开一个字（UTF-16 的代理对、UTF-8 的多字节）。
   - 坏的 UTF-8 照 Unicode 的「最大子部分」规则换成 U+FFFD；落单的代理项换成 U+FFFD，`strict` 时答 -1。
   - Mac 给的字有不是 ASCII 的，先用 CoreFoundation 公开的 `CFStringNormalize` 合成 NFC：Mac 的文件系统给分解的名字
     （é 是 e 加一撇），Windows 程序比名字时要合起来的。全是 ASCII 的不碰 CoreFoundation，一个个照搬。
   - 不分大小写：每个单位大写以后比，大写成两个字的（ß）不变，和底座比文件名、键名的一样。
2. 替身先在底座程序旁边找，没有才用编底座时编出来的那一份（`OUT_DIR`）。以前只认 `OUT_DIR`：底座整个文件夹搬走就装不上
   unix 库；拿旧的底座二进制比前后，它用的也是新编的替身，比不出差别（这一轮就是这样发现的）。
3. `ntdll_get_unix_file_name`（Windows 路径换 Mac 路径，要过桥问底座的盘符）留到下一轮：要的是挂载管理和打印池，
   不如字符串函数急；`wine_server_call` 底座没有 wineserver，网络状态另想办法。

## 结果

- 运行时的库：dnsapi、secur32、localspl、winebus 不缺了（测试 `what_the_runtimes_own_libraries_still_lack` 照 `nm` 读导入，
  去掉替身里一个函数它就失败）；mountmgr、winspool 只缺 `ntdll_get_unix_file_name`，nsiproxy 缺 `wine_server_call`。
- 同一个小程序，上一版替身放在底座旁边当改前：

  | | 改前 | 改后 |
  |---|---|---|
  | `DnsQuery_A("localhost")` | C0000002 | 0，127.0.0.1 |
  | schannel 拿凭据 | 80090305（找不到安全包） | 0 |
  | 加密握手第一步 | 没走到 | 00090312（`SEC_I_CONTINUE_NEEDED`）、给出令牌 |
  | `DnsQueryConfig` 查 DNS 服务器 | C0000002 | 0 |

  微软文档《Creating a Secure Connection Using Schannel》：拿到凭据答 `SEC_E_OK`，握手第一步答 `SEC_I_CONTINUE_NEEDED`、
  给出要发给对方的令牌。端到端测试 `through_a_patched_ntdll_a_secure_connection_gets_its_first_message` 照这个比（第一步在本机生成，
  不用联网），去掉替身里的函数就答回 80090305。带 C 运行库的程序要经运行时 ntdll.dll 自己的启动流程跑，`check.sh` 给的 k6 ntdll
  走不到 kernel32，第一次进提交队列就在这里失败；和 ADR 0167 那几道一样改成要 `KEAINIE_BASE_PATCHED_NTDLL`。那几道以前没给就跳过、
  从来没自动跑过，现在 `tools/base-round/round.sh` 每轮拿当时的运行时跑这 7 道。
- 夹具库第 5 项经替身把 4 个函数各调一次：分解的「Café」合成 4 个字，落单的代理项严格换 -1、不严格 4 个字节，比较两条。
- 整卷、各记分牌见 STATUS.md 这一轮那一行。

## 还没做

- `ntdll_get_unix_file_name`：过桥问底座，Windows 路径换 Mac 路径（挂载管理、打印池）。
- nsiproxy 的 `wine_server_call`：查网卡、连接表，底座要自己答。
- 替身放在底座旁边的打包：`keainie-base` 旁边已经要有 `libbase_host.dylib`，以后打包时 `ntdll.so`、`winemac.so` 一起放。
