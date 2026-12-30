# 0347 底座按需读取 Mac 系统代理

- 日期：2026-12-27
- 状态：试做，见 B167 和[日常题 61](../research/daily.md)

## 读哪一份

微软的 [WinHttpGetIEProxyConfigForCurrentUser](https://learn.microsoft.com/windows/win32/api/winhttp/nf-winhttp-winhttpgetieproxyconfigforcurrentuser)
读当前连接的用户设置。[WinHttpGetDefaultProxyConfiguration](https://learn.microsoft.com/windows/win32/api/winhttp/nf-winhttp-winhttpgetdefaultproxyconfiguration)
读机器的 WinHTTP 设置。[WinHttpOpen](https://learn.microsoft.com/windows/win32/api/winhttp/nf-winhttp-winhttpopen)
把静态默认、自动、点名和直连分开。这四种访问方式不能都改成自动。

- 0410、0411 读当前用户的 `Software\Microsoft\Windows\CurrentVersion\Internet Settings`。
  注册表种子只备空键和 Connections。ProxyEnable（包括 0）、ProxyServer、ProxyOverride、AutoConfigURL、AutoDetect
  或 Connections 下的 DefaultConnectionSettings 有任意一项，整组就归 Windows。值碰巧和 Mac 相同也一样。
  旧版自动补写的 0 没有出处，保守地当成显式直连。清掉整组后恢复跟随。Windows 配置之间冲突时保留原连接记录，再用存在的单项覆盖。
- 底座只在当前用户按名查询、实际没有这个值时给默认答案，支持一次查多个。宿主默认值不参加枚举、写账或压缩。
  KeainieProxyDefault 是给两边认来源的临时标志。WinINet 读时不再补写，局部保存也不复制其余 Mac 默认值。
  机器 WinHttpSettings 单独优先，显式直连也算。机器未设置且用户仍跟随时才把 Mac 静态表借给机器默认入口。
  两个库不再自行解析可能带凭证的 http_proxy。应用自己处理的环境变量仍由应用决定。
- 0412、0414 让新请求按协议和网址选路，重定向重选。WinHTTP 每项请求有自己的目标，点名、直连及 WINHTTP_OPTION_PROXY 优先。
  WinINet 的预配置请求和 [INTERNET_OPTION_PER_CONNECTION_OPTION](https://learn.microsoft.com/windows/win32/api/wininet/ns-wininet-internet_per_conn_optionw)
  重读设置，进程显式代理保留。[SETTINGS_CHANGED](https://learn.microsoft.com/windows/win32/wininet/option-flags)
  仍走连接回收。没有主动向所有进程调用 InternetSetOption，也不迁移已发送的请求。

## 系统变化和隐私

按 Apple [SCDynamicStoreCopyProxies](https://developer.apple.com/documentation/systemconfiguration/scdynamicstorecopyproxies(_:))
在第一次代理查询或登记监听时动态取接口。只读开关、主机、端口、脚本网址和例外，拒绝带用户信息的地址，不走钥匙串，不记字典。
HTTP、HTTPS、SOCKS 写成 `http=主机:端口;https=主机:端口;socks=主机:端口`，IPv6 加方括号。
SOCKS 交给支持该协议的客户，两个 HTTP 库没有新增 SOCKS 握手。例外保留域名和 `*.local`，
简单主机名用 `<local>`。0443 按 RFC 4632 把 IPv4 网络地址（/1 至 /32）拆为完整的十进制段，
如 `169.254/16` 转 `169.254.*`，`172.16.0.0/12` 转 16 项。两个库只拿这种数字前缀匹配点分十进制地址，
也认带方括号的 IPv6 例外和不带括号的同一串地址。没有做 IPv6 网段或不同缩写之间的换算。
PAC 取 HTTP(S) 地址，自动发现映射到 PROXY_TYPE_AUTO_DETECT，查询开关不触发发现。

按 [RegNotifyChangeKeyValue](https://learn.microsoft.com/windows/win32/api/winreg/nf-winreg-regnotifychangekeyvalue)
登记监听上述两个键后才起一条线程。按 Apple SCDynamicStoreKeyCreateProxies、SCDynamicStoreSetNotificationKeys
和 SCDynamicStoreSetDispatchQueue 延迟登记代理键。派发队列只往容量为一的通道发信号。
登记前后各读一次，之后阻塞等通知，只有接口不可用或登记失败才每秒重读。有效默认值变化才触发 LAST_SET，
包括原来能读到、后来读不到。触发时不持锁。监听随进程保留，短时间内多次变化可能合并。
直接查询单独读取，多个值之间仍可能读到两次快照。0444 照微软 RegGetValueW 处理读到一半值变长或消失，
WinINet 最多读三轮，仍失败就报错，避免例外缺失时继续转发。

按 RFC 9110 §9.3.6、§11.7.2，0441 让 WinINet 复用连接时同时核对代理，隧道握手失败不能改成直连。
0442 让两个库只对代理发送 Proxy-Authorization。CONNECT 只带 Host 和代理认证，重定向时清掉上一次的代理认证，
去掉打印整份请求、认证数据和头值的调试输出。

0413 让 [WinHttpGetProxyForUrl](https://learn.microsoft.com/windows/win32/api/winhttp/nf-winhttp-winhttpgetproxyforurl)
继续走现有的发现、下载和 jsproxy/JScript。下载用直连会话，不执行残缺脚本，缓存沿用一分钟。
同一进程只放一个任务进共用解释路，排队在内最多等 5 秒。调用方超时后不杀线程，迟到的结果独立释放。
按 IActiveScriptSiteInterruptPoll::QueryContinue 每 4096 条指令检查，脚本预算 1 秒。原生阻塞调用仍可能占用工作线程。
只认首个 DIRECT 或 PROXY，指定脚本失败又没有静态后备时返回错误。时间、大小上限、失败取舍都是项目策略。

## 哪些程序用到

公开说明能确定设置来源，具体版本用哪个导出函数还要量。代码不认程序名。

| 软件 | Windows 上的系统设置入口 |
|---|---|
| [Chromium](https://www.chromium.org/developers/design-documents/network-settings/) | 系统模式取 WinINet 用户设置，核对当前用户代理和 Internet Settings 变化。 |
| [Electron](https://www.electronjs.org/docs/latest/api/structures/proxy-config) | session 的 system 模式跟 Chromium，单独指定的 fixed_servers、pac_script、direct 不改。 |
| [.NET HttpClient](https://learn.microsoft.com/dotnet/api/system.net.http.httpclient.defaultproxy) | DefaultProxy 先看环境变量，再读当前用户设置。显式 Handler 另算。 |
| [Qt Network](https://doc.qt.io/qt-6/qnetworkproxyfactory.html) | systemProxyForQuery 用 WinHTTP，核对用户配置及按网址的 PAC 答案。 |

## 离线复测

先跑原版分流题，再给副本按顺序打 0410～0414。把打好补丁的 dlls 目录传给
[分流题](../../base/tests/proxy-routing.py)和[超时题](../../base/tests/proxy-timeout.py)，各把标准输出编成独立测试运行。
超时题开了 AddressSanitizer 和 UndefinedBehaviorSanitizer。只用假字典、假下载和假时钟。
两个位数各编过七个 C 文件，未链接整套 Wine，没跑真实 PAC 或代理。Rust 只跑代理、系统键和监看（跳过字体），
底座库的 Clippy 和格式检查通过。沙盒拒绝 nice 调优先级，命令仍由 nice 启动，未提权。

```text
nice: setpriority: Operation not permitted
失败：HTTP 和 HTTPS 没有分开
0410～0414 正向应用、反向试打、逐文件比对通过
HTTP、HTTPS、三类例外通过
WinHTTP 请求选路、IPv6、PAC 返回值和凭证过滤通过
假时钟：1000 毫秒中断、5000 毫秒超时、排队超时、迟到结果释放、下载和脚本失败通过
test result: ok. 4 passed; 0 failed; 0 ignored; 0 measured; 652 filtered out; finished in 0.00s
test result: ok. 12 passed; 0 failed; 0 ignored; 0 measured; 995 filtered out; finished in 0.08s
test result: ok. 7 passed; 0 failed; 0 ignored; 0 measured; 1 filtered out; finished in 1.26s
```

目录里没有配套 ntdll.dll。按 ADR 0133 的短路径，用同一份无导入空 DLL 和入口返回 7 的 x64 EXE，
交替新起改前、改后进程，计到退出。dev 构建，不清系统缓存。另用 dyld 统计框架映像差集。
第一轮中位数高 0.587 毫秒，第二轮低 0.059 毫秒，未见稳定变慢。未覆盖完整运行时的首次登记。

```text
proxy-before 101 p50 25.642 ms p90 27.199 ms
debug 101 p50 26.229 ms p90 27.312 ms
proxy-before exit 7 dyld True SystemConfiguration True
debug exit 7 dyld True SystemConfiguration True
框架映像 354 354 新增 0
proxy-before 301 p50 26.829 ms p90 29.158 ms
debug 301 p50 26.770 ms p90 29.158 ms
```

## 复查结果

用上面的分流题、超时题和 [连接池与请求头](../../base/tests/proxy-privacy.py) 测 0441～0444。
三题用 AddressSanitizer、UndefinedBehaviorSanitizer。日志检查按源码中指定的 TRACE 参数计数，
没有采集本机日志。代理字典、登记通知、注册表读数、连接和时钟都用替身。没有向系统登记或读本机代理。
旧版闲置 2.1 秒读 2 次，连接池 9 种组合错 6 种，隧道失败后直连 1 次，请求头错 7 项，例外表变长错 2 项。改后节选如下。

```text
闲置 2.1 秒读取次数 0
test result: ok. 8 passed; 0 failed; 0 ignored; 0 measured; 776 filtered out; finished in 2.11s
连接池 9 种组合，错误 0
隧道失败后直连 0，敏感日志点 0
隧道和请求头，错误 0
两套例外匹配，错误 0
例外表在读取时变长，错误 0
```

给 proxy-privacy.py 的源码目录后加 `--bench`，生成的测试用 clang -O2 编。
四个普通头的直连请求，改前改后交替九轮，每轮各二十万次，取中位数，单位为纳秒每次。
WinHTTP 从 213 到 215，WinINet 从 621 到 623。只量拼装请求头，字符串转换用替身，不含连接和网络。

## 等真 Windows 和真机

1. 真 Windows 的隔离账户分别只改散值、只改连接设置、二者冲突，记录用户、机器、FLAGS、FLAGS_UI 的差异。
   再测显式直连、双开 WPAD 和 PAC、坏脚本、多候选和只设 SOCKS 时的错误、后备顺序。
2. 原会话和新会话各发下一次请求，分别只发 SETTINGS_CHANGED、再发 REFRESH，记录两把键的通知次序和句柄何时更新。
3. 专用 Mac 测试网络配无凭证的两个测试代理、PAC 和例外。用配套底座跑两种位数的客户，
   只按测试端收到的请求计数。核对 HTTPS 的 CONNECT、例外直连、切换后新请求改道、Windows 显式直连重开仍有效。
   分别换坏脚本、无响应和死循环，量调用返回和下一次成功时间。最后用完整运行时复测无网络程序冷启动。
