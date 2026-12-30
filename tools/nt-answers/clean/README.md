# B126 补题

依据和已有对照见[文件清单](../../../docs/research/clean/README.md)。这些题不读被测程序的实现，也不从底座生成答案。只用普通桌面账号，在一次性英文 Windows Server 2025 x64 上收卷。新题尚无真机卷，不进 small.txt。

## 出题

在仓库根运行 `bash tools/nt-answers/clean/build.sh`。需要两种目标的 MinGW-w64。脚本在 target-cx/clean-a 生成 23 个 exe 和 run.cmd。复编会更新程序，不删旧答案。只带这 24 个文件到真机的独立空目录。在该目录打开 cmd，执行 `run.cmd`。若已有 answers 就拒绝运行，复测另用空目录。

每项单独执行。退出 0 表示走完且已有的断言成立，未断言的行仍要逐行看。1 是已知判据不符，2 是准备失败或超时。其他退出码、缺行、异常结束都单列。每次只交回 answers 内的 33 份文本，另记系统版本、位数、是否有控制台及可选图形运行时。每份最后一行为 exit 和退出码。运行器返回非零时也保留已有输出。

## 怎样比较

| 程序 | 每个位数问什么 | 不能混在一起判的情况 |
|---|---|---|
| core、fixed | 初始地址边界、共享页、跨页再提交、线程身份、TLS、栈、临界区、等待和 APC | fixed 需要固定基址。另有 32 位 large。limit 的错误来自查询，旧卷 most_past 是分配。page 0～3 从 0x1000、0x7ffdf000、0x7ffe0000、0x7ffe1000 查询，64 位另问 0xfffff000、0x100000000、0x140000000。最后一页可能被主映像占用 |
| zero | 同进程按 0、1、20、21、22、23、30、31、32、33 逐次开线程 | 状态、等待、退出码按十六进制，未等或未取到记 ffffffff。句柄 kept、null、set 分别是哨兵仍在、清空、其他值 |
| exception | 0、15、16 个自定义异常参数，记录个数、最后一项、顺序和继续执行 | 不在调试器下跑。旧题超限给了 20 个 |
| text | UTF-8 缺尾、恰好与短缓冲，路径末段，普通模块、同步契约、缺契约、缺文件 | load 0～3 按上述装库顺序。失败立即取错。kept 只在查到 Sleep 后出现 |
| objects | 计时器与映射重名、重开、关闭前后再试、尝试按较大长度映射 | 0 表示映射、1 表示计时器。记录成功后残留的 777，不自动判错 |
| dispatch | 本线程先看后取、改消息、库存对象和无上下文查名 | peek 后两数为通知数、取走数。改动能否保留待答 |
| messages、messages child | 消息窗口、组合框、同线程和跨线程回写。另开自己查优先级与挂起计数 | child 是跨进程组。measure 的 0 和 1 区分发送方。消息发送成功与过程返回值分栏 |
| graphics | 系统目录装库、精确名、大小写变体和缺名 | 可选组件缺失只记装库结果，不据此判绘制或设备能力 |
| system | 架构环境变量关系、系统信息第 23、28 类的长度与重复查询 | same 只比较同进程两次输出，内容变化不打分。长度十进制、状态十六进制 |
| devices | 不带参数查事件与标准端，另用 NUL 重定向输入 | 脚本始终重定向输出。要验控制台输出端，分别直接执行 devices-x86_64.exe 和 devices-i686.exe，抄下 std 两行 |
| devices names | 临时目录内列两个名字 | 已有 b126-names 就停止。仅清理由本题创建的文件 |
| devices queue | 无网址的请求队列，等待期间取消两次 | 只在初答挂起时看取消结果。取消、等待、取结果的错误分开比 |
| devices net | 只查无效接口号、本机名长度和未连接套接字 | 不绑定、不连接、不传主机名。仅在隔离测试机跑 |

每种位数 11 个程序，加 child、names、queue、net、redirected 各一份。32 位再加一份 large。卷名例如 `messages-x86_64child.txt`。运行器不做配对判分。设备能力、地区和时钟等随环境变化的项应先核条件。

## 回到底座复验

在有足够配额的独立工作树，先用原题复核已有基线。下面的命令只测 gstls.c，一次一份。看列出的得分和底分，不能只看退出码。其后用同一次构建跑新题。临时家与二进制都在工作树，终端中输出的是底座结果，不放进真机卷。

```bash
set -e
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_LANG=en-US KEAINIE_BASE_RT="$PWD/rt"
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
bash tools/nt-answers/clean/build.sh
home=$(mktemp -d "$CARGO_TARGET_DIR/clean-replay.XXXXXX")
export KEAINIE_HOME="$home" TMPDIR="$home"
trap 'rm -rf "${home:?}"' EXIT
bash night-tools/small.sh gstls.c
cd "$home"
for test in core-x86_64 core-i686 fixed-x86_64 fixed-i686 large-i686; do
    echo "$test"
    "$CARGO_TARGET_DIR/bin/keainie-base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$CARGO_TARGET_DIR/clean-a/$test.exe" < /dev/null
done
```

在单独的 bash 中执行以上命令，退出时只清本次临时家。原题的细账另见 small.sh 输出的路径。其余题按上表单独替换程序名和参数。设备、跨进程、图形组只在具有相应条件的测试机上复验。
