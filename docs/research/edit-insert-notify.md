# 多行编辑框在插字通知里被销毁（B221）

真 Windows 2025 的 [nested](../../tools/nt-answers/edit/nested.windows-2025.txt) 把一轮编辑中的每条通知都记下来。
以 multi type 为例，选中 `hello big world` 中的 big，再打 X。前两次通知时 big 已删，后两次 X 已插入。
父窗口在第三次通知时销毁控件，真机到这里就停。底座原来还报一次 EN_CHANGE，父窗口循句柄读到的字数为零。

| 操作和销毁时机 | 销毁以后真机还发什么 | 依据 |
|---|---|---|
| 插字的 EN_UPDATE | 无 | nested 的 multi typeplain 1、type 3、send 3、paste 3、undo 3、undodeleted 1、enter 3 |
| 插字后横滚时的 EN_HSCROLL | EN_CHANGE | multi typescroll 2，和 typescroll 1 对照 |
| 删字的 EN_UPDATE | EN_CHANGE | multi back 1、clear 1、delscroll 1 |
| 字数受限，只插入一部分，插字的 EN_UPDATE | 无 | multi sendlimit、pastelimit 3 |
| 同上，插字的 EN_CHANGE | EN_MAXTEXT | multi sendlimit、pastelimit 4 |
| 多行框已满，回车折出一行又退回，插字的 EN_UPDATE | EN_CHANGE、EN_MAXTEXT | [around 32 位卷](../../tools/nt-answers/edit/around.windows-2025-32.txt) 的 multi full 1、3 |
| 同上，插字的 EN_CHANGE | EN_MAXTEXT | multi full 2、4 |

[0545](../../base/wine-patches/0545-edit-insert-notify.patch) 改 user32 和 comctl32_v6 的 edit.c。
在更新之前，调用者已经知道实际放下了多少字、是否因为行数过多而退回。把这一步作为参数传给通知函数，
嵌套的编辑各记各的。收到更新通知的返回值就能决定是否结束。保留原先删字、横滚和单行框的路径。
窗口销毁后只补尚欠的通知，立即返回失败给内部调用者，照旧释放重画区、粘贴副本和撤销副本。

32 位 full 的 400、300、501 分别是更新、改变、超限。斜线后是控件号。第五版后续通知仍用原编号，第六版为零，
两版的消息都带原来的窗口句柄。第六版只在插字超限的收尾用这个规则。没有改窗口销毁时保存的编号。
[64 位卷](../../tools/nt-answers/edit/around.windows-2025.txt) 的这八行真机自己崩溃，底座两种位数都沿用 32 位的完整次序。
nested 只记通知，没记超限时的编号。限长截短与行数超限使用同一套超限通知规则，另用[补题](questions-for-windows.md#self-a-041b221)核编号。

## 同进程实测

起点 2b235724b，单屏、无窗口。先给本地两份 edit.c 缓存打上 0536～0544，核对上一轮的回放结果。
前后分别用 `make -j3` 重编两个库的两种位数，去调试信息后放进 rt。另从基线用 `patch -F0 -p1` 重放 0545，两份文件均与编译用的逐字相同。

[nested.c](../../tools/nt-answers/edit/nested.c) 加参数 insertgone，选多行框的插字和删字、滚动对照。
先删后插的情形从第三次通知起销毁，避开真机在删字中崩溃的格子。[around.c](../../tools/nt-answers/edit/around.c) 加参数 full，
单跑不自动竖滚的两行框。独立题都与整卷相应行逐字比较，[题单](../../tools/nt-answers/small.txt) 单列下限。
整卷用原题的 PART=1～4 和起始号 0、2320、4640、6960 跑 nested，around 传 0。nested 两种位数共用一份真机卷，around 各对各的。

| 题 | 64 位 | 32 位 |
|---|---:|---:|
| nested insertgone | 128 → 152/152 | 128 → 152/152 |
| around full | 62 → 62/70 | 62 → 70/70 |

整卷逐行比，原来对上的全部保留。nested 每种位数只变 24 行，都是分卷里原来不符的行。
around 各变 8 行，恰是 full 的八格。

| 整卷 | 64 位 | 32 位 |
|---|---:|---:|
| nested 第五版单行 | 2302 → 2302/2320 | 2302 → 2302/2320 |
| nested 第五版多行 | 2281 → 2293/2320 | 2281 → 2293/2320 |
| nested 第六版单行 | 2310 → 2310/2320 | 2310 → 2310/2320 |
| nested 第六版多行 | 2276 → 2288/2320 | 2276 → 2288/2320 |
| nested 合计 | 9169 → 9193/9280 | 9169 → 9193/9280 |
| around | 666 → 666/696 | 666 → 674/696 |

nested 仍差 87 行，57 行是真机崩溃。其余包括第五版单行框 Delete 回调重选、第五版多行框删字阶段销毁后少报插字更新。
本次只处理已经进入多行插入阶段的通知。整卷启动子进程的跑法还没验，保留原门槛。

改前、改后各摘一行，点是父窗口销毁控件后回来的位置。

~~~text
v5 multi typeplain 1 destroy: 400:16,7,7 . 300:0,0,0 =1 gone
v5 multi typeplain 1 destroy: 400:16,7,7 . =1 gone
v6 multi full 1 destroy: 400/7:8,1,1,m1 . 300/7:0,0,0,m0 =1 gone
v6 multi full 1 destroy: 400/7:8,1,1,m1 . 300/0:0,0,0,m0 501/0:0,0,0,m0 =1 gone
~~~

[同号重建补题](../../tools/nt-answers/edit/insertid.c) 用 MinGW-w64 两种位数加 `-std=c11 -Wall -Wextra -Werror` 编过。
底座前后各 48 行，双位数分别一致，28 行有变化。改后实际销毁且重建的 22 格，新框都保留 fresh，原框句柄都失效。
例为第六版行数超限。A0 指通知仍带失效的原句柄，控件号是 0。还没有真机补题答案。

~~~text
Insert/43 v6 op3 at1 new1 400/73/A1 del1 new1 300/0/A0 501/0/A0 alive0 fresh1
~~~

## 相邻题

- 复编修改后的 around，两个位数传 0 的输出都和原题在新库上的 696 行逐字相同。nested 的 pastecopy 各 208/208，limit 各 504/504，sequence 分别 193、196/196，均达到原下限。
- [nestedanywhere](../../tools/nt-answers/edit/nestedanywhere.c) 直接传组号 2、3、4、5、10、11，种子各 1、2。两种位数合计 24 次，每次 1500 步，均答 `0 wrong`。查文字、选区、行表和文字句柄自洽，含允许销毁的组。
- small.sh 单份串行，caret、changeseen、comboitem、ends、hidden、relayout、scroll、undo 的 13 份编法均过底。按份数、实得、下限、未过底份数汇总为 `13 1432 1432 0`。
- 还原本地两份源文件、四份对象文件、四份未剥离的库和 rt 四份库，14 件均与初始备份逐字相同。

## 沙盒外复验

沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。
带子进程的整卷和 notifyd 留给验收副本。请在备有 night-tools、Wine 构建缓存、rt 和充足空间的副本根运行，
会重打补丁并换入两库。真机补题另见[问题单](questions-for-windows.md#self-a-041b221)。

~~~bash
set -eo pipefail
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx" CARGO_BUILD_JOBS=3
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 SMALL_JOBS=1 SMALL_STRICT=1
export KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_LANG=en-US
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH KEAINIE_BASE_PASTEBOARD
mkdir -p "$CARGO_TARGET_DIR"
w=$(mktemp -d "$CARGO_TARGET_DIR/insertgone.XXXXXX")
export KEAINIE_HOME="$w/home" TMPDIR="$w"
mkdir "$KEAINIE_HOME"
trap 'rm -rf "${w:?}"' EXIT
for a in x86_64 aarch64; do
    (cd base && cargo test --locked -j 3 --target "$a-apple-darwin" -p base-host --lib -- pasteboard:: --test-threads=1)
done
bash night-tools/dll.sh user32 comctl32_v6
bash night-tools/small.sh edit/nested.c edit/around.c edit/limit.c |
    awk -F '\t' '{print} NF==3 {n++; if ($2 !~ /^[0-9]+$/ || $2+0 < $3+0) bad++} END {exit (n != 22 || bad != 0)}'
for a in x86_64 i686; do
    "$a-w64-mingw32-gcc" -std=c11 -Wall -Wextra -Werror -O1 -static tools/nt-answers/edit/insertid.c -luser32 -lgdi32 -o "$w/$a.exe"
    (cd "$KEAINIE_HOME" && timeout --foreground 45 "$CARGO_TARGET_DIR/bin/keainie-base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$w/$a.exe" all) |
        tr -d '\r' > "$w/$a.txt"
    test "$(wc -l < "$w/$a.txt")" -eq 48
done
cmp "$w/x86_64.txt" "$w/i686.txt"
cat "$w/x86_64.txt"
~~~
