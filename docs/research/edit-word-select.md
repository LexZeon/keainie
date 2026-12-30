# 双击选词时销毁编辑框（B221）

微软《EM_SETWORDBREAKPROC》把断词过程登记给一个编辑框。《EditWordBreakProc》里 WB_LEFT、WB_RIGHT 的答复是正文里的下标，
零也是有效位置。《WM_NCDESTROY》说明窗口销毁时释放内部状态。底座在原窗口销毁后停止向它登记的过程询问词界。
[新题](../../tools/nt-answers/edit/wordselect.c)只记录调用，未释放程序代码，也未观察到实际软件崩溃。
下列数字是底座上的寿命检查。真 Windows 上的调用次序和选区还有[补问](questions-for-windows.md#self-a-054b221)。

## 两次双击套在一起

程序让左词界回调再发一次双击，内层问左词界时销毁编辑框。第五版宽字单行框的第 3 号，改前、改后各一行。

~~~text
WordSelect/v5_W_line_double_L_nest	 L5/11* +L5/11* +R0/0! R0/0! gone stale=2 failed=0
WordSelect/v5_W_line_double_L_nest	 L5/11* +L5/11* gone stale=0 failed=0
~~~

星号处执行动作，加号表示内层。原来内层、外层各拿空串问了一次右词界（叹号）。
此时应用可能已经在 WM_NCDESTROY 释放断词用的数据。普通双击销毁、销毁后立刻用相同控件号新建，也都会多问一次。

[0552](../../base/wine-patches/0552-edit-word-select.patch) 改 user32 和 comctl32_v6 的 edit.c。
EDIT_ComeBack 已经检查原控件是否销毁，原来断词入口丢掉了这个结果。现在入口先收好临时行表，
用返回值报告窗口是否仍在，另给调用方写词界。双击问完左边再决定要不要问右边，右边回来才选字。
Ctrl 加左右键和带 Shift 的扩选也在控件消失时停下。折行每问一次都同时核对窗口和原行表，保留 0542 的重排检查。

## 单进程、单屏、无头实测

从 269020416 起，给本线 Wine 缓存补上 0536～0551，make -j3 重编两库的两种位数作为基线。
0552 用 patch -F0 回放，两份源文件各自 cmp 相同，再重编替换 rt 里的两库。新题用 MinGW-w64 的 -Wall -Wextra -Werror 编过。
每种位数包括第五版宽字、窄字和第六版宽字，各分单行和多行，共六组。每组 36 种操作。

| 每种位数 | 改前 | 改后 |
| --- | ---: | ---: |
| 销毁后仍问断词的操作 | 18/216 | 0/216 |
| 销毁后调用次数 | 24 | 0 |
| 同号新框选区被改 | 0 | 0 |

两种位数逐字相同，改后各复跑一遍也相同。按题号逐行比，另外 198 行没有改变。
单跑第 3 和 215 号也能得到整卷里的行。换成等长新串后，外层双击仍把回调重选的 1～2 改为 0～11（第五版宽字单行）。
这类活窗口的选区没改。第六版窄字的断词编码未验。

[小题清单](../../tools/nt-answers/small.txt) 传 check，用[六行预期](../../tools/nt-answers/edit/wordselect.expected.txt)
检查每组确实跑完、回调触发、销毁成功、新框选区保留、失效次数为零。两种位数各抽出六行用 cmp 比过。
本轮已有编译缓存和前轮测试家，空间不足以再放 small.sh 的预热家和副本，直接串行启动各题。

| 旧题 | 64 位 | 32 位 | 比法 |
| --- | ---: | ---: | --- |
| breakproc | 390 | 390 | 原卷 |
| breakansi、breakclass | 16、14 | 16、14 | 同一份对应题的原卷 |
| breakwalk、ends、lines、scroll | 70、72、943、16 | 70、72、943、16 | 各题原卷，只有 scroll 在清单里有 32 位跑法 |
| reflow | 66 | 66 | 两份逐字相同，未有真机卷 |
| nestedanywhere | 5 | 5 | 分别传 1、3、5、9、11，第二参数均为 1，每组 1500 步，均报 0 wrong |

## 沙盒外复验

沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。
未验完整跨进程卷、实屏和实际应用。下列命令在有 night-tools、rt 和 Wine 的 Mac 验收副本根运行，需给 target-cx 留足空间。
重编两库，再用原脚本验收。Windows 单号命令见补问。

~~~bash
set -euo pipefail
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 SMALL_JOBS=1 SMALL_STRICT=1
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH KEAINIE_BASE_PASTEBOARD
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/wordselect.XXXXXXXX")
export KEAINIE_HOME="$work/home" TMPDIR="$work"
mkdir "$KEAINIE_HOME"
trap 'rm -rf "${work:?}"' EXIT
bash night-tools/dll.sh user32 comctl32_v6
(cd base && cargo build -j 3 --locked --target x86_64-apple-darwin -p base-host)
b="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
so=$(find "$b/build" -name winemac.so -print -quit)
test -n "$so"
cp "$b/keainie-base" "$b/libbase_host.dylib" "${so%/*}"/*.so "$work/"
bash tools/nt-answers/small.sh "$work/keainie-base" "$PWD/rt" "$work/check" edit/wordselect.c edit/breakproc.c edit/breakansi.c edit/breakclass.c edit/breakwalk.c edit/ends.c edit/lines.c edit/scroll.c edit/nestedanywhere.c
~~~
