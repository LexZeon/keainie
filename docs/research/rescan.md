# 常用软件重扫复测（B144、B145）

2026-12-27。依据是 [B144、B145](../../BACKLOG.md) 的重扫记录、仓库里真 Windows 的答卷和下列公开接口。
只在独立的底座目录里跑，关了窗口和增量编译，Cargo 离线，四个编译作业，测试构建不带调试信息。
没有动借来的 Wine，也没占用 0383～0388。下文的时间都是这台机器的墙钟时间，重复七轮的取中位数。

## 截屏和映像地址

微软「BitBlt」和 [two/capture.c](../../tools/nt-answers/two/capture.c) 问的是画面。等多久是底座内部的选择。
原来截屏跟读写窗口 DC 共用连接和画板，停住的进程不答，后面的窗口一起等。现在截屏单用一块画板，
每个进程一条截屏连接，读、写各给 100 毫秒。等不到的一次先跳过，没答之前不再发下一张。
旧画板随超时作废，迟到的写入碰不到下一张。收到迟到的答话或断线时丢掉连接，下次重连。
这是每个进程的等待预算，几个不同进程都停住仍会分别等。

[imgbase.c](../../tools/nt-answers/firefox/imgbase.c) 和 [homes32.c](../../tools/nt-answers/homes32/homes32.c)
问同一映像在各进程里的地址。旧表只向后找 64 格，同一位置撞到第 65 个文件就放弃。
现在先直接读第一格，碰撞继续找，已有项不争写。4096 格都用完或地址段放不下时，
各进程从原来那段里按文件散列选同一个按 64 KB 对齐的候选。仍要查本进程的实际占用，撞上别的映射仍会另选。
没有清别人在用的表。

| 怎么量 | 改前 | 改后 |
| --- | ---: | ---: |
| x86_64，模拟一扇窗口不回答 | 20.002622 秒 | 100.695 毫秒 |
| x86_64，正常回答，32 × 32 像素抄 3000 次 | 41.712 毫秒 | 39.867 毫秒 |
| arm64，1000 个已登记映像轮流查 10 万次，含算散列 | 19.116 毫秒 | 16.448 毫秒 |

前两项用一对本地套接字，计传文件描述符、等答话和复制，不含实际渲染。另测了同一个欠着答话的进程再问 18 次，
连第一次合计不到一秒，并检查迟到的写入不会覆盖新画板。测试输出节选，先改前再改后。

```text
test peer::tests::b144_stopped_owner ... 停住一扇 20.002621875s
assertion failed: start.elapsed() < Duration::from_secs(1)
test homes::tests::b144_collisions_do_not_split_processes ...
  left: None
 right: Some(140668773072896)

test peer::tests::b144_stopped_owner ... 停住一扇 100.694542ms
ok
test homes::tests::b144_collisions_do_not_split_processes ... ok
test homes::tests::b144_full_table_still_has_a_shared_choice ... ok
```

在另一个新目录里把两张表头分别设为已用 24 GB、512 MB，项数都填 4096，后面每个键非零。
父进程对两个文件一直拿着共享 flock，子进程跑 x86_64 的 images 集成测试。结束后再读表头。

```text
test images_are_placed_like_real_windows ... ok
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 1 filtered out; finished in 0.07s
image-places-2 (25769803776, 4096)
image-places-low-1 (536870912, 4096)
```

## 端口和网页服务

微软「Using SO_REUSEADDR and SO_EXCLUSIVEADDRUSE」、B144⑤ 和
[httpd 的 taken、takes](../../tools/nt-answers/httpd/windows-2025.txt#L372)。
同一底座目录、同一地址族和传输协议下，显式绑具体地址时共用端口的读锁，全地址独占拿写锁。
前者遇上已有的独占答拒绝访问（10013），后者遇上已有的具体地址答地址在用（10048）。
端口给 0 时先由系统挑，登记失败换回未绑的套接字。打开同一文件两次，分别测了共用登记表和独立登记表，
也测了还有一个读者、最后一个关闭后重试、TCP 和 UDP 隔开、IPv4 和 IPv6 隔开。
本机网页服务在真正监听的回环套接字上保留整个端口，传给 Mac 的监听地址仍是回环。
额外的控制码只用于底座自己的 httpapi.dll，旧版底座和新版 DLL 不要混用。

沙盒中改前的普通绑和独占绑都在第一个 bind 就失败，没到第二次。不重试。下面是原输出和后来不绑端口的测试。

```text
nice: setpriority: Operation not permitted
test net::tests::b144_exclusive_wildcard ... Error: Status(3221225506)
FAILED
test net::tests::b144_plain_bind ... Error: Status(3221225506)
FAILED

test net::tests::b144_port_claims ... ok
具体地址登记、释放一万次 13.761583ms
```

普通全地址绑定、隐式选端口和日常收发不拿这把锁。显式具体地址绑定以前没有这一步，
现在 x86_64 单量登记和释放约 1.38 微秒一次，**没有普通 bind 的前后数字，不能确认总开销不增加**。
没有实测跨进程真套接字、双栈地址重叠、把已绑定套接字交给另一进程后原进程先关的情况。
后两种目前不处理跨族冲突或转交保留。没有重跑 httpd.c，原来的三行差异保留待对。
共享队列、验证身份、缓存和 RequestInfo 都没有按猜测填结果。

## 桌面、旧盘符和重扫里的其他几条

- [nofront 的答卷](../../tools/nt-answers/nofront/windows-2025.txt) 里桌面属于 csrss.exe，
  外壳属于 explorer.exe。底座用不同的进程号和线程号，按进程号和有限查询句柄都能找到桌面主人的映像名。
  号码由底座分配，没有启动系统进程。其余打开权限等答案。按点找窗口时本地和别的进程都没命中，
  才看可见外壳是不是覆盖这一点，屏幕外和别的桌面不算。
- [ADR 0075](../adr/0075-no-whole-disk-z-drive.md) 的旧盘符照留。用户已共享软件目录时，程序路径和工作目录
  一起用能看到同级资料的盘。测试覆盖原盘指向 bin 或 bin 下的 64bit、普通文件查询、没有共享上层和其他目录。
- B152 已有伪控制台和 ConDrv 服务端。0x1208b 已分派给 GET_EVENTS。补测设备名、控制码和事件记录。
  B145① 已有标准句柄测试。没有启动终端软件。
- 按「MoveFileExW」测原文件换备份、临时文件换正名 500 轮，每轮都读回两份内容，未复现 B144⑨。
  下次要同时记失败的状态码、源和目标的打开、关闭、改名次序，不要收集文件内容。
- 还需要真实画面的有 EVR、DXGI 桌面复制、透明菜单、安装窗口裁边、D3DKMT、gamma 和首次程序坞显示。
  插件扫描还要同版本、同插件、空缓存，分别量真 Windows、默认运行时和底座。照 ADR 0085 保留 Wine 导出。

三组单元测试的输出节选。第二组的三项计时另跑，两个需要绑端口的测试过滤掉。

```text
test socket::tests::the_codes ... ok
test console::tests::standard_handles_follow_real_windows ... ok
test window::tests::the_shell_is_under_every_window ... ok
test result: ok. 90 passed; 0 failed; 0 ignored; 0 measured; 898 filtered out; finished in 0.60s

test files::tests::b144_rotate_settings ... ok
test net::tests::b144_enum_events ... ok
test net::tests::b144_port_claims ... ok
test peer::tests::b144_desktop_image ... ok
test peer::tests::b144_stopped_owner ... 停住一扇 102.266ms
ok
test run::tests::b145_nested_program_drive ... ok
test result: ok. 15 passed; 0 failed; 3 ignored; 0 measured; 701 filtered out; finished in 0.35s

test calls::paint::layered::tests::composition_order ... ok
test calls::paint::layered::tests::mixed_scale_capture_uses_screen_origin ... ok
test calls::paint::layered::tests::rows_land_where_they_say ... ok

test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 716 filtered out; finished in 0.01s
```

底座工作区格式检查、x86_64 的 base-host 和 base-nt 库与测试的 Clippy（警告当错误）通过。
沙盒不准 nice 调优先级，命令自身继续运行，未提权。没有跑整套 scripts/check.sh，其中有本轮不允许的目录外依赖和联网、图形测试。
没有运行 Windows 程序。以下是交叉编译输出节选，四份题和底座自己的 httpapi.dll 两种位数都编过。

```text
x86_64-w64-mingw32-gcc -std=c11 -O2 -Wall -Wextra -Werror ../../tools/nt-answers/bindall.c -o x86_64-bindall.exe -lws2_32
x86_64-w64-mingw32-gcc -std=c11 -O2 -Wall -Wextra -Werror ../../tools/nt-answers/httpcache.c -o x86_64-httpcache.exe -lhttpapi
i686-w64-mingw32-gcc -std=c11 -O2 -Wall -Wextra -Werror ../../tools/nt-answers/deskowner.c -o i686-deskowner.exe -luser32
i686-w64-mingw32-gcc -std=c11 -O2 -Wall -Wextra -Werror ../../tools/nt-answers/httpqueue.c -o i686-httpqueue.exe -lhttpapi
```

## 等答案和真机复测

在真 Windows 普通用户的交互桌面上分别跑 32 位、64 位，每份都不带参数，保留标准输出和系统版本。
不必给管理员权限。下面的错误号只说已有答案的两项，其他组合等答案。

| tools/nt-answers 下的文件 | MinGW 链接 | 看什么 |
| --- | --- | --- |
| [bindall.c](../../tools/nt-answers/bindall.c) | `-lws2_32` | 只绑系统挑的端口。先看 v4 tcp mode0，all-first 的 second 应是 10013，local-first 应是 10048。再比关闭后重试、独占和重用选项、UDP、IPv6 |
| [deskowner.c](../../tools/nt-answers/deskowner.c) | `-luser32` | 尽量露出桌面，记录三种打开权限、系统目录匹配和 64 个点的分布。只印计数，不印用户窗口的内容 |
| [httpqueue.c](../../tools/nt-answers/httpqueue.c) | `-lhttpapi` | 父进程设队列长度，子进程按名字打开、读、关，父进程再读。没有登记网址 |
| [httpcache.c](../../tools/nt-answers/httpcache.c) | `-lhttpapi` | 未登记网址时的缺项、加入、重名、短缓冲、范围、另一队列和清空 |

在允许本地端口的测试 Mac 上用同一套新底座和 httpapi.dll 跑 bindall，再和真 Windows 逐行比。
用 `b144_exclusive_wildcard` 验关闭后重绑，`b144_plain_bind` 加 `--ignored --nocapture` 在新旧实现各量七轮。
原有 httpd.c 链接 `-lhttpapi -lws2_32`，在允许监听的隔离测试机重跑，对比 taken、takes 和全部答卷。

图形复测另在允许开窗的机器上做。用 `two/capture.c`（`-luser32 -lgdi32`）对比正常截图的像素。
让测试窗口进程在调试器里停住，连续截屏，核对其他窗口仍更新，恢复后再看该窗口。
旧环境另给软件目录一个空盘符后，从原来的 Mac 路径启动，核对资料能打开、旧盘符还能用。
