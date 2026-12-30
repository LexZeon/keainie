# 覆盖前没能监听旧稿（B141⑭、B174）

据 Server 2025 的[存盘卷](../../tools/nt-answers/two-files/save.windows-2025.txt)和[硬链接卷](../../tools/nt-answers/windows/windows-2025.tsv)，
普通改名和建硬链接要查目标占用，明说 POSIX 的替换另算。以下是移动时目标已有写句柄、建链接时目标已打开的实测。

~~~text
SV/writing_7_MoveFileEx	5 wrote=1 doc=later new=new
SV/writing_7_posix	0 wrote=1 doc=new
NtSetInformationFile/link_open_target_replace	new oa=00000000 ob=00000000 set=C0000022:C0000022:0 x=00000000 y=00000000 cb=00000000 ca=00000000 mx=X my=Y mz=-
~~~

据 Apple openat(2)、kqueue(2)、pwrite(2)、renameatx_np(2)，Mac 端打开的写者没登记在底座的共享表里，
改名后仍可写旧文件。[普通覆盖](cover-writes.md)和[打印到已有文件](print-writes.md)原来已听写入，覆盖后旧稿无名又有改动就尝试克隆副本。
这次修的是准备失败的处理。答卷没有规定 Mac 缺描述符时该答哪个 Windows 错误，沿用已有的错误转换。

## 原来怎么丢稿

起点 2d206b224。打开旧稿或登记事件失败时，原来仍会改名。没有队列时只比长度和写入时间，
别的写者等长改写再恢复时间，正名下只读得到新交付的文件，旧描述符一关，另一份内容就找不回来了。

- [登记](../../base/crates/host/src/files/moves/writes.rs)将队列和长度、时间放在一起。需要监听时，创建队列、设关闭标志、登记事件任一步失败都交回错误。
- [改名和建硬链接](../../base/crates/host/src/files/moves.rs)在文件号固定的盘上遇到打开旧稿的资源错误也停手。发现目标不见了交上层重查。建硬链接先准备监听，再建临时名，免得缺描述符时还得打开目录清理。
- [输出文件](../../base/crates/host/src/files/output.rs)按微软 DOC_INFO_1、EndDocPrinter 和 [ADR 0334](../adr/0334-base-print.md)，结束作业时将失败交回，照旧核对、收掉自己的临时稿，不改投实体队列。
- 保留原有例外。明确要求 POSIX 替换、目标是符号链接本身、普通改名或建链接没有读旧稿的权限时，不强求登记。只准写的打印目标仍用写描述符，无法克隆。没有固定文件号的盘不启用这项保护。

## 实盘回放

[宿主题](../../base/crates/host/src/files/moves/aside_writes/unwatched.rs)只在本线程预排一次错误。打开旧稿给 EMFILE，建队列给 ENFILE，登记给 ENOMEM。
第三种已经建了真实队列。打印已有自己的打开错误处理，只测后两种。不改变进程或系统上限，未真的耗尽资源。
每种都测目标在测试目录和下一层，写入排在最后核对后、改名前或刚改完。打印临时稿始终和目标同目录。
修后应在改名前停下，由同一写者完成等长改写、还原时间，再检查正名内容和文件号、源名及链接数、已有二号副本和目录项总数。
改名和建链接从原句柄再试，打印重新提交虚拟 RAW 作业。测试报错数包含重试和清理检查。

| 入口 | aarch64 修前错组 | aarch64 修后 | x86_64 修后 |
|---|---:|---:|---:|
| 改名覆盖 | 12/12 | 0/12 | 0/12 |
| 硬链接覆盖 | 12/12 | 0/12 | 0/12 |
| 虚拟打印 | 8/8 | 0/8 | 0/8 |

另验 POSIX、符号链接和只写权限各两路，预排的队列故障都没有被取走。以上是固定时序，不能当成平常的丢稿率。

## 核对和耗时

aarch64 修前以及 x86_64 定稿的摘录如下。两架构定稿另各跑三轮新题。旧的正常写入覆盖 180 组、打印 75 组也在宿主筛选内。

~~~text
Rename Register 覆盖前 跨目录=true 交付=true 正名=ours
监听失败 Print 共 8 组，错 8 组
test result: FAILED. 0 passed; 3 failed; 0 ignored; 0 measured; 1529 filtered out; finished in 0.09s

监听失败 Link 共 12 组，错 0 组
监听失败 Print 共 8 组，错 0 组
监听失败 Rename 共 12 组，错 0 组
test result: ok. 228 passed; 0 failed; 8 ignored; 0 measured; 1415 filtered out; finished in 7.84s
test result: ok. 8 passed; 0 failed; 0 ignored; 0 measured; 1643 filtered out; finished in 10.08s
test result: ok. 21 passed; 0 failed; 0 ignored; 0 measured; 1240 filtered out; finished in 0.26s
~~~

aarch64 调试版，四对轮换先后，均设 KEAINIE_BASE_TEST_LOCAL_VOLUME=1。正常成功路径，不安排写者或故障。
[改名](../../base/crates/host/src/files/tests/rename_retry.rs)每批 48 次，[建硬链接](../../base/crates/host/src/files/tests/link_parent.rs)每批 100 次，
[虚拟打印](../../base/crates/host/src/files/moves/aside_writes/print.rs)每批 60 次。每轮取七批平均单次耗时的中位数，单位纳秒。

| 操作 | 修前四轮 | 修后四轮 | 四轮中位数 |
|---|---|---|---|
| 同目录改名覆盖 | 236799、210442、217849、254912 | 210566、211128、221925、217307 | 227324 → 214217.5 |
| 跨目录改名覆盖 | 295313、304603、304716、325438 | 330134、304874、296921、304827 | 304659.5 → 304850.5 |
| 硬链接覆盖 | 921725、1014298、1024379、1048289 | 916652、907180、988755、980946 | 1019338.5 → 948799 |
| 虚拟打印覆盖 | 2997599、3045932、2850097、2755803 | 3011029、2831387、2898320、2956491 | 2923848 → 2927405.5 |

未改的空名操作也有波动。同目录改到空名 114890 → 118625，跨目录 209744 → 213578.5，建新硬链接 452423 → 445830.5。这几轮不能据以断言加速。

## 还要验证

本轮只验同进程。初轮漏设本地卷开关，系统卷缓存会查询根目录和数据卷，扩大筛选时还带上了启动 /usr/bin/true 的旧题。
定稿设了本地卷开关，排除该题。没有用真实打印机。未测资源真正耗尽时的其他失败点、跨进程、客体、外盘或断电。
末次查名后换件、取完事件才写入、未刷新的映射写、卷不支持克隆或空间不足，仍可能丢稿。

沙盒外在有配套 rt、timeout 和两套 MinGW-w64 的独立 APFS 树根，照夜报最后两行命令复跑改名、建链接和打印。
两段脚本均经 bash -n、ShellCheck，未整段执行。再用两进程同时写旧稿、替换正名，核对最终内容和副本。
