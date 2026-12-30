# 文件、登记项、管道和安全小题补差（B241）

合树复验沿用 B213 的 attrs 158、156，另外 25 处抬底 1170 行。下表及前后差值保留 gap-c 原轮记录。

从 579e5ce45 起，底座和本地 rt 配套，单次只跑一份题。20 题共 39 份，真机答案 8834 行，底座对上 8048 行。
[small.txt](../../tools/nt-answers/small.txt) 的底从 6832 提到 8048，共改 27 处。能作同机前后对照的 33 份净增 1092 行，逐份按行和出现次数核对，原先对上的没少。
另 124 行开工时就已高于旧底，crypt3 占 58，fclasses 50，piperoot 14，chromium/pipeinfo 2。

## 怎么选题

开工时没有 gap.md。按清单的 573 个跑法读各自答案，压缩的先解开，用总行数减原底，按同题合计排。
这一步用来挑题，清单没记实得。进表的题再拿本机输出按 small.sh 的规则计分，原题、答案、计分脚本都没改。
本线最靠前的是 crypt3（差 1114 行）。classes、nolen、wparams、chromium/xmsg、names、hkcr 要起别的进程，留在外面验。
图形、字体、输入法和编辑控件留给别的线。每格从左到右是 64 位、32 位，filetypes 只有 64 位。没有独立改前输出的写「—」。

| 题 | 原底 | 改这组前实得 | 本轮实得和新底 | 真机行数 |
|---|---:|---:|---:|---:|
| crypt3 | 470、470 | 499、499 | 867、867 | 1027、1027 |
| wowmark | 326、293 | 326、293 | 362、361 | 362、362 |
| filetypes | 331 | 331 | 420 | 676 |
| fclasses | 452、455 | 477、480 | 477、480 | 517、517 |
| attrs | 112、151 | 112、151 | 153、156 | 158、158 |
| chromium/secdirs | 277、277 | 277、277 | 299、299 | 310、310 |
| piperoot | 104、104 | 111、111 | 125、125 | 145、145 |
| devnames | 282、282 | 282、282 | 291、291 | 301、301 |
| pipewait | 36、36 | 36、36 | 40、40 | 43、43 |
| devtype | 108、108 | 108、108 | 112、112 | 112、112 |
| wowreg | 226、300 | 226、300 | 228、302 | 232、304 |
| relopen | 100、100 | 100、100 | 102、102 | 102、102 |
| chromium/toksec | 24、26 | 24、26 | 26、27 | 36、36 |
| chromium/pipeinfo | 18、18 | 19、19 | 19、19 | 19、19 |
| chromium/pipemode | 32、32 | 32、32 | 32、32 | 33、33 |
| chromium/secdup | 286、286 | —、— | 286、286 | 288、288 |
| reglink | 46、46 | —、— | 46、46 | 46、46 |
| crypt | 86、86 | —、— | 86、86 | 86、86 |
| linkroot | 139、139 | 139、139 | 139、139 | 140、140 |
| fileapc | 84、84 | 84、84 | 84、84 | 86、86 |

## 依据和实现

- [crypt3.c](../../tools/nt-answers/crypt3.c) 的 properties、pseudo 和微软「CNG Property Identifiers」。[0786](../../base/wine-patches/0786-bcrypt-properties.patch) 补算法句柄的类型、对象大小、长度范围、链接模式、填充标志和部分伪句柄。未知属性对外答不支持，库内部查属性仍走原入口。没有改密钥校验或算法实现。crypt 和 crypt3 跑清单规定的模式，没新增算法。两种位数的 crypt3 标准错误和改前逐字节相同，仍有 `GnuTLS error: Decryption has failed.` 和 `GnuTLS error: Encryption has failed.`。
- [wowmark.c](../../tools/nt-answers/wowmark.c)、[wowreg.c](../../tools/nt-answers/wowreg.c) 和微软「Accessing an Alternate Registry View」「DuplicateHandle」。补两边的安装、启动等空键。NT 第 7 类记号按本次打开保存，和权限、选择的视图分开。一次打开换了名字或复制以后沿用原记号。进程间传递仍读旧的第 9 种记录，只有旧格式带不全时才发第 10 种。用同进程的两棵树测了来回传递，混用旧底座收不到新格式。
- [filetypes.c](../../tools/nt-answers/filetypes.c) 和微软「File Types」。系统种子加内容分类、文件夹和驱动器等类型的名称、标志和已有图标。运行时脚本会先清掉脚本类，改成脚本跑完再放系统文件类型值。单测查 ScriptEngine 和打开命令同时在。没装的查看器、右键菜单处理类没有登记，没改 Mac 的文件关联。
- [attrs.c](../../tools/nt-answers/attrs.c) 的 short、zero、none、plain、empty 分开查返回值和输出句柄。打开目录、链接、区段、键控事件和键，以及创建作业、键控事件、键，按各自入口决定是否清零。允许空名字的匿名区段和键控事件仍能建。没有实现按名字打开键控事件。
- [devtype.c](../../tools/nt-answers/devtype.c)、[devnames.c](../../tools/nt-answers/devnames.c)、[relopen.c](../../tools/nt-answers/relopen.c) 和 [piperoot.c](../../tools/nt-answers/piperoot.c)。保护的物理内存区段只答拒绝或类型不对，不映射。路径中多出的盘符、空流名报名字无效。区分管道设备、根、端点和 NUL 的错误码，第 8、16 类照旧。
- [pipewait.c](../../tools/nt-answers/pipewait.c) 的 nowait_room、nowait_room_again、nowait_reader、nowait_message。两端同在本地时，字节流即时写看方向、未读量和队首正在等的读。例子里配额 4096，依次写 4000、200、96、1，实得从 `4000 200 96 1` 到 `4000 0 96 0`。先拿实例锁，放开对端读队才拿自己的写队，写完放锁再收尾。消息只处理没人等读时整条超过配额的情况。
- [secdirs.c](../../tools/nt-answers/chromium/secdirs.c) 的 token_default_dacl、in_global、inside_null、knowndlls maximum。没给权限表且无继承时沿用令牌的用户、管理员、SYSTEM 三条，明确给的和会话继承的另算。KnownDlls 目录最多 0x20003，里面的区段另算。[toksec.c](../../tools/nt-answers/chromium/toksec.c) 的 bytes_30_8、removed_before 分别保留对齐空隙、清掉成功移除的一项旧状态。保留项目的普通用户令牌和提权令牌之分。

## 复验

在有 night-tools 和 rt 的工作树根运行。底座运行时全程无窗口，给每份题建独立的家。输出最后一行给本轮明细目录。

~~~sh
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 SMALL_JOBS=1
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx" CARGO_BUILD_JOBS=3
mkdir -p "$CARGO_TARGET_DIR"
export KEAINIE_HOME="$(mktemp -d "$CARGO_TARGET_DIR/gap-c.XXXXXXXX")"
bash night-tools/dll.sh bcrypt &&
bash night-tools/small.sh attrs.c devnames.c devtype.c piperoot.c relopen.c fclasses.c chromium/pipeinfo.c chromium/pipemode.c filetypes.c wowmark.c wowreg.c reglink.c crypt.c crypt3.c chromium/secdirs.c chromium/toksec.c fileapc.c linkroot.c pipewait.c chromium/secdup.c
rmdir "$KEAINIE_HOME"
~~~

两轮 39 份卷子的标准输出逐份逐字节相同。以下摘自按新底跑的输出，每行依次是题名、实得、新底。

~~~text
attrs.c	153	153
attrs.c	156	156
chromium/secdirs.c	299	299
chromium/secdirs.c	299	299
chromium/toksec.c	26	26
chromium/toksec.c	27	27
crypt3.c	867	867
crypt3.c	867	867
filetypes.c	420	420
pipewait.c	40	40
pipewait.c	40	40
wowmark.c	361	361
wowmark.c	362	362
~~~

根目录和 base 都通过了 `cargo fmt --all --check`。两处分别以 `x86_64-apple-darwin` 和 `aarch64-apple-darwin` 为目标运行 `cargo clippy --offline -j 3 --all-targets --target "$arch" -- -D warnings`，四次都过。
单测按测试名去重，独立家跑的驱动器记录用例和指定 rt 后手动跑的登记测试已计入。没有跑全仓库的联网或图形验收。

| 目标 | base-nt | base-host 常规 | 独立家 | 实库登记 | 拼包和管道补测 | 合计通过 |
|---|---:|---:|---:|---:|---:|---:|
| x86_64 | 178 | 50 | 1 | 3 | 7 | 239 |
| aarch64 | 178 | 48 | 1 | 2 | 7 | 236 |

## 没答齐的

- 还有 786 行。crypt3 占 320 行，含没有后端的算法、部分长度限制和伪句柄。filetypes 占 256 行，多为运行时缺的外壳命令、图标和 COM 类。不能为了几格登记一个不能用的处理程序。
- 文件还缺命名流、部分文件及卷信息。管道的第 4、5、6、18 类有些只知道成功和长度。零配额、跨进程、多个读者、消息合计占用、同步等待仍要分开验。pipewait 剩三行涉及同步句柄在读或刷新期间把别的操作排在后面，底座保留现有行为。
- 32 位多级创建 Classes 的记号仍差一行。wowreg 还有原生调用和运行时实际提供快捷方式的库不同。目录安全描述符、进程 DACL、不同账号完整性级别也有差异。见[五份真机补题](questions-for-windows.md#gap-cb241)。
- 沙盒报 `底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)`。同进程序列化、复制和重连单测不能代替跨进程验收。网络、系统消息和跨进程 COM 合并视图未计入这次结果，外验命令见交班。
