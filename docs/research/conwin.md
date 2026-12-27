# 控制台窗口第一轮（B153）

已有真机原卷。[第二轮](conwin2.md) 记了归属、尺寸、折行、配色、关闭、滚屏实测和追加题。下文保留第一轮记录。

依据微软《Creation of a Console》《Console Screen Buffers》《Console Input Buffer》《HandlerRoutine》，[stdgui](../../tools/nt-answers/stdgui/windows-2025.txt) 和 [conptystd](../../tools/nt-answers/conptystd/windows-2025.tsv)。Wine 的 kernelbase 和 condrv.h 只用来接句柄、认控制码和布局。决定见 [0330](../adr/0330-console-window.md)。以下没有真 Windows 的新答案。

## 给真 Windows 的题

[conwin.c](../../tools/nt-answers/conwin.c) 从可写的工作目录运行，不带参数。Mac 上已编出 `target-cx/b153/conwin.exe` 和 `conwin32.exe`。复制到真 Windows，在 cmd 里逐个运行，保留完整输出。文件是 UTF-8。

```bat
conwin.exe > conwin64.txt
conwin32.exe > conwin32.txt
```

题先保存 `HKCU\Console\%%Startup` 下 DelegationConsole 和 DelegationTerminal 的原始类型和内容，两个都设为 `{B23D10C0-E52E-411E-9D5B-C09FDF709C7D}`。原来没有的值结束时删掉，原来有的写回，自己新建的空键也清掉。两份不要同时跑，期间不要改委派设置或强杀父进程。还原失败报错，正常结束最后有 END。强制结束和断电无法保证还原。

- GUI 副本叫 AllocConsole 前后，码页、窗口、重复分配和最后一次 FreeConsole 怎样？
- CREATE_NEW_CONSOLE 另开自己，窗口类、可见性、所属线程和进程、标题、藏显和 SetWindowPos 怎样？默认的输入输出码页、模式、字体、颜色、最大尺寸和可见矩形各是什么？
- 窗口缩放、发一次按下和抬起、改缓冲区后各有几条记录？窗口挪出原点后，缩小缓冲区、建备用屏和切换时怎样？
- 子进程直接继承、离开后接父进程、父进程离开再接子进程是不是同一扇？点关闭两个处理函数收什么？同伴立即退出，主程序故意等十五秒，外面的进程从发关闭前的信号起计时，按区间答。两条通知先后不作比较。

临时的窗口规格沿用底座 80×25、8×16 和老十六色，留 300 行滚回，字体请求 Consolas。输入输出模式 0x1f7 和 3 来自原有 Console 题，代码页取环境 OEM。窗口类名、默认规格、最大尺寸和关闭期限仍要核准。改标题随画面异步交付。缩窗口目前只缩可见部分，不重排旧行。未验证高分屏、输入法、不同显示器间移动及真实鼠标和剪贴板。

## 先测后改

先加只改可见矩形、再从外面读回原字的题。旧的做法会把整张屏裁小。改前输出节选如下。

```text
assertion `left == right` failed
  left: (60, 18, [0, 0, 59, 17])
 right: (80, 50, [0, 1, 59, 18])
test conpty::service::tests::window_viewport ... FAILED
建屏 435.125µs 一万行 116.921625ms 格子 384000 B
```

改后输出节选。窗口题里的两条客户线在一个进程内，验证了窗口号、客户列表、通知、断开和背压。未经过跨进程投递。

```text
test console::tests::when_to_open_a_window ... ok
test console::tests::standard_handles_follow_real_windows ... ok
test result: ok. 14 passed; 0 failed; 0 ignored; 0 measured; 941 filtered out; finished in 0.00s
test conpty::service::tests::window_cost ... 建屏 181.542µs 一万行 113.042125ms 格子 384000 B
ok
test conpty::service::tests::window_viewport ... ok
test conpty::service::window::tests::alternate_keeps_its_own_cells ... ok
test conpty::service::window::tests::frame_and_history ... ok
test conpty::service::window::tests::frame_cost ... 首帧中位数 直接 541.375µs 管道 671.583µs
ok
test conpty::service::window::tests::last_client_closes_the_view ... ok
test conpty::service::window::tests::resize_and_mouse ... ok
test conpty::service::window::tests::title_and_buffer ... ok
test result: ok. 30 passed; 0 failed; 0 ignored; 0 measured; 583 filtered out; finished in 2.59s
```

前后在 x86_64-apple-darwin 调试构建里把 `abcdefgh你好0123456789\r\n` 交给 Screen::print 一万次，每 64 行清一次待交付的字节。改前是伪控制台，改后走窗口标记、可见区 80×25，保留同一测试的输出模式 7。测的是滚屏和填格，不含画图、程序启动和跨进程写。格子占用按实际容量乘元素大小。首帧题另测，取 21 对中位数。不能从这些数推断开门速度或进程内存。

## 卡住的地方

在本次工作目录运行过以下命令。环境脚本在本地构建目录，指向新建的家目录和给定运行时的独立副本，未改原件。

```sh
source target-cx/b153/env.sh
mkdir -p cw
KEAINIE_HOME="$PWD/cw" python3 tools/nt-answers/conwin-stage.py "$b/keainie-base" "$nt"
```

```text
nice: setpriority: Operation not permitted
底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)
底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)
底座还没做 NtUserCallTwoParam 的 SetIMECompositionRect（子号 6）
底座还没做这个系统调用的这种用法：NtUserCallTwoParam（0x133e）
> windows
.
```

nice 报调优先级失败后仍启动了命令，没提权。台子等窗口超时，原日志存放在 `target-cx/b153/stage-log/conwin-vbhgb9rs/`。在跨进程放句柄处停下，没再跑底座程序。后续去掉了重复设置输入法位置的 Imm 调用，保留 AppKit 的光标定位，未实现通用 SetIMECompositionRect。脚本现遇到放句柄失败直接报告。未取得窗口截图。

## 在这份工作目录复测

在允许进程间放句柄的 Mac 上，从仓库根目录执行。第一条 Python 命令开 cmd.exe，输入中文、用上箭头翻历史、最大化再恢复、鼠标选中四格、右键复制再粘贴、滚上去再滚回来、关窗口。看打印目录里的 log 和子进程 BMP。第一次轮询看见窗口的时间包括台子等待，日志另记窗口服务开始到首帧被接走的时间和窗口进程的驻留字节数。

```sh
source target-cx/b153/env.sh
mkdir -p cw
KEAINIE_HOME="$PWD/cw" python3 tools/nt-answers/conwin-stage.py "$b/keainie-base" "$nt"
python3 tools/nt-answers/conwin-check.py "$b/keainie-base" "$nt"
mkdir -p "$KEAINIE_BASE_HOME/drive_c"
for exe in conwin conwin32; do
    (cd "$KEAINIE_BASE_HOME/drive_c" && nice "$b/keainie-base" --ntdll-start "$nt" "$work/$exe.exe") > "$work/$exe-base.txt"
done
```

[旧题脚本](../../tools/nt-answers/conwin-check.py) 取两种位数的 conptystd、ptyvt、ptyvt2、ptyscreen、afunix、stdgui 和仓库当前的 windows-2025 答案逐行比，保留原始输出和错误日志。stdgui 本身不印 END。只跑了 --compile-only，十二个 exe 均编成，没有六题的运行结果。上轮的结果不能代替本轮。无窗口的开门耗时还要用改前和改后的同配置底座交替测。

## 重编和单测

当前目录已有构建结果。若另起工作目录，先准备同一份给定运行时的可写副本，三个底座 .so 放在 keainie-base 旁边。下面用本次工作目录已有的环境脚本（设置 CARGO_INCREMENTAL、CARGO_PROFILE_DEV_DEBUG、CARGO_PROFILE_TEST_DEBUG 为 0，CARGO_TARGET_DIR 指向本目录的 target-cx，KEAINIE_BASE_HEADLESS=1，单显示器，en-US）。

```sh
source target-cx/b153/env.sh
nice base/shell/build-console.sh "$(dirname "$nt")"
nice x86_64-w64-mingw32-gcc -Wall -Wextra -Werror -O2 -static -municode tools/nt-answers/conwin.c -o "$work/conwin.exe" -ladvapi32 -luser32
nice i686-w64-mingw32-gcc -Wall -Wextra -Werror -O2 -static -municode tools/nt-answers/conwin.c -o "$work/conwin32.exe" -ladvapi32 -luser32
cd base
nice cargo build --offline --locked -j 4 --lib --bin keainie-base --target x86_64-apple-darwin -p base-host
nice cargo test --offline --locked -j 4 --target x86_64-apple-darwin -p base-nt --lib -- console:: dos::
nice cargo test --offline --locked -j 4 --target x86_64-apple-darwin -p base-host --lib conpty:: -- --include-ignored --nocapture --test-threads=1
```
