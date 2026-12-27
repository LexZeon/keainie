# 控制台第四轮（B153，窗口里的转义）

依据微软《Console Virtual Terminal Sequences》《SetConsoleCursorPosition》《SetConsoleWindowInfo》和 [vtwin 真机卷](../../tools/nt-answers/vtwin/windows-2025.tsv)、[conkeys 真机卷](../../tools/nt-answers/conkeys/windows-2025.tsv)。窗口服务见 [ADR 0330](../adr/0330-console-window.md)，上轮见 [conwin3](conwin3.md)。

## 以哪一屏为准

- vtwin「回家」「存了又滚」「问光标」分别落在第 70 行、102 行、答第 30 行第 5 列。格子和 Win32 接口仍用缓冲坐标，转义里的位置、保存的光标和边距用窗口坐标。1049 另开窗口大小的格子，回来换回原来整份。伪控制台和本地终端沿用整份缓冲的坐标。
- 「边距从头」换行时顶行变历史，窗口下移，滚动区下面的字跟着窗口走。「边距里换行」只挪区内的行。「滚上去两行」用 S，窗口不动。写到底再换行，历史和滚动区一起上移。
- 「清两回」「放光标/3」「缓冲写满清屏」要求 2J 找到最后有字的行，连可见屏下面也查。只倒查已经分配的行。放不下新的一屏才丢队头，写空白至多写一屏。3J 去掉窗口上面的历史，硬复位丢掉全部行。
- 「改大小」把宽度改成 100、高度改成 40。后面 [探针](../../tools/nt-answers/vtwin.c) 仍请求右边界 119，超出缓冲宽度。在服务里核对了这些请求失败，真机卷也一直是 100×40。因此「翻回去」没测到有效的 120 列矩形。另测了有效矩形，沿用窗口跟随光标的处理，在解释转义前先让光标可见。
- **请真机补问**：「翻回去」移到首次「改大小」之前，或把矩形换成 0,20–99,59，记录 SetConsoleWindowInfo 的返回值、写之前的窗口和六组写之后的结果。还想核对屏下有字时 3J 会不会保留这些字。

## 标准输入为 NUL

conkeys 的 both/06 问模式答 6，both/32 读输入记录答 1。底座原来给所有非控制台句柄答无效句柄。借来的 kernelbase 在 console_ioctl 还把成功和无效参数之外的状态全改成无效句柄。现在仅 NUL 的 READ_INPUT 返回 STATUS_INVALID_DEVICE_REQUEST，[0214](../../base/wine-patches/0214-console-read-nul.patch) 只为这个读请求保留该状态，Wine 错误表把它换成 ERROR_INVALID_FUNCTION。这里依据 Win32 结果选择内部传递的状态，没量真机的 NT 状态。

给定的 Wine 已含 0213。在工作目录内复制 console.c 应用 0214，用已有的构建目录和 Homebrew bison 链接了两份。系统 bison 先报 mcy.y 语法错误，换用项目指定的版本后通过。Wine path.c 的 UrlUnescapeW 有一条 next 可能未初始化的警告。底座和两份 kernelbase 要一起更新。以下是本次生成的文件，未替换运行时。

```text
-rwxr-xr-x@ 1 lexzeon  staff  5587064 Dec 27 07:26 target-cx/vw4-wine/i386-windows/kernelbase.dll
-rwxr-xr-x@ 1 lexzeon  staff  5823464 Dec 27 07:26 target-cx/vw4-wine/x86_64-windows/kernelbase.dll
```

## 验到哪一层

改前编出两种位数的 vtwin 和 conkeys。用给定运行时无头试跑 64 位 vtwin，输出摘录如下。该运行时的起始大小是 80×300。跨进程放句柄被拒后停止装载器测试，没换方法绕过。nice 的优先级请求也被拒，编译命令自行继续。

```text
nice: setpriority: Operation not permitted
底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)
100/什么都不说	缓冲80×300 窗口0,75-79,99 光标4,99 色7 | 0-9a 10-19b 20-29c 30-39d 40-49e 50-59f 60-69g 70-79h 80-89i 90-99j
```

[窗口服务测试](../../base/crates/host/src/conpty/service/vtwin.rs) 按原题顺序读 131 行。第 1 行只检查卷面退出码，余下 130 行逐字比较，包括键盘回信。cls 在这里按借来的 WCMD_clear_screen 调用填字、填色、定位，未测 system 启动子进程。给定的 our.txt 中 cls 后还有字，此处尤其要在沙盒外复核。临时从 ptyvt.c 的 T 表取出 45 组，通过 WRITE_FILE 送给服务，按原卷逐行核对前四行八列和属性。另从 ptyscreen 取转义、问光标、备用和回主屏，从 ptyvt2 取切前、切回、连字，核对格子和回信。没有跑完整的 pty 各卷、两种位数的端到端比对或仓库全套检查。small.txt 的 131、118 是验收目标。

三次各改坏一处，依次把纵坐标边界换成缓冲、把 2J 改回填空白、让从头开始的局部边距不进历史。每次恢复后再改下一处。下列为失败摘录和恢复后的检查结果。

```text
assertion `left == right` failed: 100/回家
assertion `left == right` failed: 100/清屏
assertion `left == right` failed: 100/边距从头
test conpty::service::vtwin::pty_answers ... ok
test conpty::service::vtwin::pty_more ... ok
target-cx/vw4-nt.log:test result: ok. 12 passed; 0 failed; 0 ignored; 0 measured; 950 filtered out; finished in 0.00s
target-cx/vw4-debug.log:test result: ok. 40 passed; 0 failed; 0 ignored; 0 measured; 615 filtered out; finished in 4.09s
target-cx/vw4-final.log:test result: ok. 40 passed; 0 failed; 0 ignored; 0 measured; 615 filtered out; finished in 2.68s
```

base 格式检查和 base-host、base-nt 的 x86_64 全目标 Clippy 通过。复跑窗口服务、终端和底座控制台测试时，从仓库根目录执行以下命令。发布测试去掉 --release 即为调试测试。

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export KEAINIE_BASE_HEADLESS=1 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_HOME="$(mktemp -d "$PWD/target-cx/vw4-XXXXXX")"
export KEAINIE_BASE_HOME="$KEAINIE_HOME/base" TMPDIR="$KEAINIE_HOME"
cd base
nice cargo test --offline --locked -j 4 --target x86_64-apple-darwin -p base-nt --lib console::
nice cargo test --offline --locked -j 4 --release --target x86_64-apple-darwin -p base-host --lib conpty:: -- --include-ignored --test-threads=1 --nocapture
```

## 一万行

窗口重画直接取格子，省去拼给外面终端的字符串。window_cost 每种尺寸各做五次，第一次一万行，再从满屏滚一万行。ten_thousand_lines 每次在假终端收齐字节，交替十一对，测试程序打印的「改前」是上轮的直接写法，「改后」是经过 Terminal 的时间。本轮比较两份发布测试程序的「改后」一栏，先各跑一次，再交替九对和三十二对。计时不含 Windows 子进程或画窗。

```text
target-cx/vw4-before.log:test conpty::service::tty::tests::ten_thousand_lines ... 一万行 改前 19.375209ms 改后 18.172ms
target-cx/vw4-final.log:test conpty::service::tty::tests::ten_thousand_lines ... 一万行 改前 19.03575ms 改后 17.422125ms
80x300 初次 45 次中位数 4.525125 → 2.832583 ms
80x300 满屏 45 次中位数 4.367459 → 2.701166 ms
120x9001 初次 45 次中位数 8.011 → 6.189125 ms
120x9001 满屏 45 次中位数 4.402375 → 2.757875 ms
ten_thousand_lines 9 次中位数 17.0155 → 17.051833 ms
ten_thousand_lines 32 次中位数 17.0326455 → 17.1371875 ms
```

前两组窗口滚动都更快。假终端三十二对中位数多了约 0.10 毫秒。为免短行退步，让终端在收窄 UTF-16 时同时检查高字节，普通短行先交完队列就直接写，省去入队、出队。仍逐字节核对收端，改后再用同一份改前程序交替跑三十二对。下面是这次的结果。

```text
80x300 初次 160 次中位数 4.6939165 → 2.9455204999999998 ms
80x300 满屏 160 次中位数 4.555958 → 2.8087705 ms
120x9001 初次 160 次中位数 8.2745005 → 6.4054795 ms
120x9001 满屏 160 次中位数 4.5990835 → 2.892979 ms
ten_thousand_lines 32 次中位数 17.722979 → 17.636146 ms
target-cx/vw4-debug2.log:test result: ok. 40 passed; 0 failed; 0 ignored; 0 measured; 615 filtered out; finished in 4.11s
target-cx/vw4-optimized.log:test result: ok. 40 passed; 0 failed; 0 ignored; 0 measured; 615 filtered out; finished in 2.65s
```

最后一组，120×9001 满屏再滚一万行由 4.60 降到 2.89 毫秒。终端由 17.72 到 17.64 毫秒，差距小，按持平看。以上只说明这两项测试的结果。工作目录已有的 target-cx 起初 5.9 GB，本轮后约 6.2 GB。

## 沙盒外面又照出的一件：照号码继承的句柄

装载器在沙盒里跑不了，收进来以后真跑，vtwin 差一行：新开的控制台里 `system("cls")` 什么也没清。`system`、`_spawn` 把句柄号码写在启动参数里，子进程照号码用；底座把控制台的句柄交过去时只剩一个空设备，字写出去就没了。标准句柄那三个另外给过，所以 cmd 里一条条敲没事，make、git、脚本里再开一层的才没有输出。

照 [coninherit.c](../../tools/nt-answers/coninherit.c)（真答案 12 行，对 10 行）：交过去时带上是哪一头、哪一屏，另开的屏幕缓冲连占着它的那条线一起交；接的那边在同一个控制台里才照做，脱离了的、另开控制台的只当字符设备。差的两行是另开控制台和 CREATE_NO_WINDOW：真 Windows 上系统给的标准句柄会改接到新的控制台，自己开的 CONOUT$ 不会，我们一律不改接；CREATE_NO_WINDOW 那边真 Windows 有个看不见的控制台，我们没有。

vtwin 两种位数 131 行、conkeys 118 行全对，假终端整套、伪控制台 107 和 58 行没有退步。
