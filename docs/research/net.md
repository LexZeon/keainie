# 网络边角（B206）

## 从哪一层改

[Net 的真机答卷](../../tools/nt-answers/net/windows-2025.tsv)里，拒绝连接时 `afd_refused_all` 只有 100，
`refused_nonblock` 却是 `poll=1:13,e0`。0601 在 ws2_32 换位，保留 AFD 的原答。
按微软《WSAPoll》数有事的数组项，同一个句柄的多份回答先合并，每项最多计一次。
《WSAEventSelect》的重新启用表说，调用接收函数即使失败也重新启用通知。底座在收失败、入队时也重开 READ 和 OOB。
`event_connected`、`event_read_more`、`event_read_then_close` 的顺序另有不依赖时钟的记账单测。

[Adapters 答卷](../../tools/nt-answers/adapters/windows-2025.tsv)的 `loop_state`、`loop_metric`、`loop_luid` 和 `skipped`
给出环回标志、接口开销、隔离舱及跳过友好名的实际结果。0602 按《GetAdaptersAddresses》《IP_ADAPTER_ADDRESSES_LH》
从 IP 接口表取开销和协议状态，跳过单播链也能筛接口。INCLUDE_ALL_INTERFACES 保留未绑定所问协议的接口。
跳过友好名仍有名字。前缀、网关、DNS、任播、多播和 WINS 检查是否按选项省略，未增加新的地址来源或隧道排序。

RFC 6761 §6.3、微软《DnsQuery_W》《DNS Constants》《DNS_RECORDW》是 0603 的依据。
localhost 及其子域的 A、AAAA 在本机回答，NO_WIRE_QUERY 不再交给系统解析器和 NetBIOS。
复制 MX、PTR、CNAME、NS、SOA、SRV 时，名字按指针另行转换。没有新增 DNS 缓存。
[netdns.c](../../tools/nt-answers/netdns.c) 用 RFC 1035、2782、3596 的格式造了九类应答，走 UTF-8 拆记录和宽字符复制两步。
没有给这些记录发真实 DNS 请求。

RFC 6265 §5.2、§5.4 及《GetUrlCacheEntryInfoW》是 0604 的依据。
WinINet 保留 Secure，HTTP 取不到这项，自动 Cookie 在跳转后重选。缓存按调用方容量写对齐字节。
[netstore.c](../../tools/nt-answers/netstore.c) 用单独的网址写六个字节，逐个缩短容量，再取流、解锁、删除。

RFC 9110 §8.4、§15.4.4，RFC 9112 §7.1，微软《WinHTTP Option Flags》《WinHttpSetTimeouts》《WINHTTP_STATUS_CALLBACK》
和《Error Messages》是 0605 的依据。303 转到 GET，HEAD 保持原方法。跳转关闭旧连接时清掉未读正文。
gzip 和 zlib 包装的 deflate 用 Wine 构建已有的 zlib，查询与读取共用 8192 字节的解压输出，线上长度单独计。
收发超时换成 12002。证书验证的错误保留到发通知时，回调给细分位，调用返回 12175。没有改变证书信任设置。

## 本机结果

在本目录预置的 `wine/src` 上改动。用 `wine/build` 的 make -j3 编五个 DLL 的两种位数，去调试信息后换进 `rt`。
没有用会从工作目录外复制源码的 dll.sh。以修改前留存的 13 个文件为起点，用 patch -F 0 重放 0601～0605，再用 cmp 对编译输入，逐文件相同。
没有从干净上游重打一遍前序补丁。

| 同一题 | 改前 | 改后，两种位数相同 |
|---|---|---|
| Loop/0/9f | flags=0 index6=0 compartment=0 metric=256,256 | flags=185 index6=1 compartment=1 metric=75,75 |
| Cookie/http | plain=1 secure=1 hidden=0 | plain=1 secure=0 hidden=0 |
| Web/set、Web/query | e=12009、e=87 | e=0、e=0 mode=3 n=4 |

[离线脚本](../../base/tests/net-loop.py) 在新家运行，退出 0，共 138 行。每个位数各有 18 组地址族和标志、9 类记录。
[内存题](../../base/tests/net-response.py) 从补过的 DLL 源码取实际函数，替换传输和回调。解压首轮 `decode cases=96 bad=8`，
末块 CR 和 LF 分开到时先置了结束标志，返回 122。改成读完末块行再置位。以下是终验节选。

```text
Loop/0/9f	u=0,0 p=5,2 name=1 flags=185 index6=1 compartment=1 metric=75,75
Query/localhost/1	e=0 type=1 loop=1 wide=1
Query/LOCALHOST./28	e=0 type=28 loop=1 wide=1
Query/localhost/16	e=9501
Cache/short	bad=0
Cache/read	size=6 same=1 first=1
Cache/again	absolute=0 relative=1 unlock=1
Cache/delete	ok=1 found=0
Web/receive	e=0 ms=2000
decode cases=96 bad=0
poll cases=3 bad=0
total bad=0
```

根和 base 工作区格式、两种架构 clippy --all-targets -- -D warnings 通过。
每架构 base-nt 的 socket、adapters 测试 22 项，base-host 的 poll 时间换算、网卡报文和路由测试 4 项，都通过。
ADR 0347 的 proxy-routing、proxy-timeout、proxy-privacy 三个替身通过，输出包括 `连接池 9 种组合，错误 0` 和 `隧道和请求头，错误 0`。

## 怎么复验

在配好同版本 `wine/src`、`wine/build` 和五个 DLL 的 `rt` 的本目录运行。去掉最后两个参数只跑离线部分。
回环服务绑定 127.0.0.1 的系统分配端口，TLS 用本次生成的自签证书。脚本退出清理自己的测试家和证书。

```sh
export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
(cd base && cargo build -j 3 -p base-host --target x86_64-apple-darwin) && python3 base/tests/net-loop.py --loop --tls
```

本次 bind 报 `PermissionError: [Errno 1] Operation not permitted`，没有继续尝试监听。
底座另报 `底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)`，未测跨进程。
真实事件次序、HTTP 连接复用、证书握手和整条超时路径待沙盒外验证。未改 net.sh 的旧豁免和 small.txt 的底。
未定的 Windows 返回值见[真机问题](questions-for-windows.md#netb206)。
