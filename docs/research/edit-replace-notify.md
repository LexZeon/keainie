# 编辑框替换选区时销毁，父窗口还收到什么（B221）

真 Windows Server 2025 的 [nested 答卷](../../tools/nt-answers/edit/nested.windows-2025.txt) 记录父窗口每次收到 WM_COMMAND 时读到的文字长度和选区。
[原题](../../tools/nt-answers/edit/nested.c) 在 `hello big world` 里选中 `big`，收到指定的第几次通知时销毁编辑框。
400 是 EN_UPDATE，300 是 EN_CHANGE，501 是 EN_MAXTEXT。点表示销毁调用已经返回，之后三个零是向旧句柄查询的结果。

## 第五版多行框

先删字再插字。删掉选区后剩 12 个字，下面三种操作都在第一次更新时销毁。
退格到改变通知为止，替换还报一次插字的更新，限长恰好是 12 时只剩超限通知。

~~~text
v5 multi back 1 destroy: 400:12,6,6 . 300:0,0,0 =1 gone
v5 multi send 1 destroy: 400:12,6,6 . 300:0,0,0 400:0,0,0 =1 gone
v5 multi sendfull 1 destroy: 400:12,6,6 . 300:0,0,0 501:0,0,0 =1 gone
~~~

限长是 14 的 sendlimit 和 pastelimit 仍报更新。在第二次通知才销毁也一样。
undo 会删掉刚才打的 X，接着放回 big，所以还有更新。undotyped 只撤回新打的字，没有后半步。
enter 在第二次通知里销毁有更新，第一次真机崩溃。普通打字和第六版多行替换也有真机崩溃的格子，保留底座在这些位置的处理。

[补丁 0547](../../base/wine-patches/0547-edit-replace-notify.patch) 在删字成功后、通知前记住下一步。
WM_NCDESTROY 会清零限长和文字长度，回来后才问就分不清 sendlimit 和 sendfull。
每次调用把阶段放在自己的栈帧里。销毁后只用原来的父窗口和控件标识发通知，不再插字、滚动或重建撤销记录。
控件仍在时，插入位置、要粘贴的文字和限长照旧在通知回来后重新取。插字过程中销毁见 [0545](edit-insert-notify.md)。

## 两版单行框

单行框换完字才通知。下列两行都只放下两个字，在超限通知里销毁。
收到 EM_REPLACESEL 到这里就结束，收到 WM_PASTE 还会发更新和改变。

~~~text
v6 line sendlimit 1 destroy: 501:14,8,8 . =1 gone
v6 line pastelimit 1 destroy: 501:14,8,8 . 400:0,0,0 300:0,0,0 =1 gone
~~~

两版各自复用 [around 的 paste destroy](edit-clipboard.md) 已有的单行粘贴收尾。
第五版沿用销毁时的编号，第六版沿用 0。nested 只核对了消息码和旧句柄，截短时的编号还要另问。
粘贴一个字也放不下的情况没有同样的真机答案，没改。

## 两种位数对答

在 a5809a4a1 上，无头单屏。先备份 Wine 构建缓存和 rt，给两份 edit.c 按序打上 0536～0546 作基线。
再用 `patch -F0 -p1` 回放 0547，两份文件都与改稿 cmp 一致。两轮均用 `make -j3` 编 user32 和 comctl32_v6，
把两种位数的库去掉调试信息后换进 rt。两轮使用同一组题目程序。

nested 编 PART=1～4，分别传 0、2320、4640、6960 在同一进程跑各段。先核题号、顺序和总行数，再逐行和原答卷比较。
两个位数各只有 15 行变化，先前相同的行全部保留。改后两种位数的整卷输出逐字相同。

| 组别 | 64 位 | 32 位 |
|---|---|---|
| 第五版单行 | 2310 → 2311 | 2310 → 2311 |
| 第五版多行 | 2293 → 2306 | 2293 → 2306 |
| 第六版单行 | 2310 → 2311 | 2310 → 2311 |
| 第六版多行 | 2293 → 2293 | 2293 → 2293 |
| 整卷 | 9206 → 9221/9280 | 9206 → 9221/9280 |
| replacegone | 410 → 425/425 | 410 → 425/425 |

整卷剩下的 59 行中，57 行是真机崩溃。另两行是两版多行框的 scrollcaret 1 clear5，在竖滚通知里清除前五字。
真机在更新前又报一次竖滚，底座只在更新后报。此次没有改滚动。

[小题清单](../../tools/nt-answers/small.txt) 加入 replacegone，直接在本进程里做，旧的带子进程下限保留。
这 425 格包含真机能回答的销毁、改限长和不干预对照，以及退格、清除、撤销纯输入。
两种位数改前和改后的独立分卷都和各自整卷抽出的对应行完全一致。

## 补问与边界

[insertid.c](../../tools/nt-answers/edit/insertid.c) 新增 replace，见 [Windows 命令与题号](questions-for-windows.md#self-a-043b221)。
用两种位数的 MinGW-w64 加 `-std=c11 -O1 -Wall -Wextra -Werror -static` 编译。
原参数 all 的 48 行在原题、扩题及补丁前后逐字一致。replace all 两种位数各 192 行，改动影响各 52 行。
同号重建的 144 格都能读回 fresh，通知里没见新句柄。单跑 replace 49 和连跑的第 49 号逐字相同。
下列三行是底座结果，A0 意为传来原句柄，IsWindow 答否。回调里改限长和编号、完全放不下的粘贴，以及真机曾崩溃的组合都待真机采样。

~~~text
Replace/1 v5 send at1 mode1 400/73/A1 del1 new1 300/73/A0 400/73/A0 =1 alive0 fresh1
Replace/49 v5 linepaste at1 mode1 501/73/A1 del1 new1 400/73/A0 300/73/A0 =1 alive0 fresh1
Replace/145 v6 linepaste at1 mode1 501/73/A1 del1 new1 400/0/A0 300/0/A0 =1 alive0 fresh1
~~~

## 随机回调里的文字句柄

[nestedanywhere](../../tools/nt-answers/edit/nestedanywhere.c) 第 5 组第 4 个种子问第五版 ANSI 多行框，允许通知里销毁。
旧题用 GetWindowTextW 取宽串，再把 EM_GETHANDLE 交出的窄串转回宽串比较。两种位数都报一次 handle。

| 库 | 64 位 | 32 位 |
|---|---|---|
| 打到 0546，旧题 | step 1115: handle | step 1115: handle |
| 打到 0547，旧题 | step 1012: handle | step 1012: handle |

每次通知会用随机数决定下一步，通知次数变了，两次序列也会分开。64 位用本地临时题把两边的字逐个打出来。
两次都是 46 个字，头三个宽字符是 `4e2d 6587 ff0c`，代码页 1252 的窄串转回来是 `3f 3f 2c`，后面相同。
改后第 1011 步撤销时销毁窗口，第 1012 步在新框里替换选区，第一次查句柄就碰到这三个字。

据真机 [breakclass](../../tools/nt-answers/edit/breakclass.windows-2025.txt) 的 plain A 和 plain W，
以及微软 [WideCharToMultiByte](https://learn.microsoft.com/windows/win32/api/stringapiset/nf-stringapiset-widechartomultibyte)，
句柄按建窗版本交字，转成窄串有些字只能用近似字或替代字符。现在对 A 版把宽串按 CP_ACP 转一次，逐字节比句柄内容。
W 版直接比 UTF-16。两者都查容量、锁定是否成功和末尾的零。没有改底座的文字转换，也没改随机题期望文件和下限。
这项自洽检查验证的是句柄中的字节，不保证从窄串能还原所有原字。

新题在打到 0546 和 0547 的两份库上跑第 5 组种子 4，两种位数都得到 `v5 multi ansi destroy 4: 0 wrong`。
另在临时题把期望窄串的末字节改成 1，两种位数都从 `step 0: handle` 开始，五步报错五次。

## 其他回归

- 新库用 nestedanywhere 的 0～5 和 8～11 组，各传种子 1～4。32、64 位各 40 批每批 1500 步。
  组别和种子一起对照 [期望](../../tools/nt-answers/edit/nestedanywhere.expected.txt)，80 批全部答 `0 wrong`。
- 两种位数的 pastecopy、insertgone、delselect 各 208/208、152/152、864/864，并逐行核对整卷。
- around 在同进程传 0，64 位对上 666/696，32 位 674/696。按同一位数次序，clipboard 对上 71、72/72，
  full 对上 62、70/70，focus 都是 96/96。
- small.sh 串行跑 caret、changeseen、comboitem、ends、hidden、limit、relayout、scroll、scrollmargin、sequence、undo。
  编法数、实得、下限、未过底份数为 `18 2861 2861 0`。Wine 和 rt 还原，14 个文件与备份逐个 cmp 一致。

## 构建与底座测试

根和 base 的 `cargo fmt --all --check` 均过。底座的 x86_64-apple-darwin、aarch64-apple-darwin
各跑 `cargo clippy -j 3 --all-targets --target <目标> -- -D warnings`。均通过。
两架构的窗口、消息、键鼠、剪贴板和绘制相关单测分别通过 NT 338、338 项，宿主 150、149 项，
window_calls 各 6 项。两份宿主清单相差的 copied_parent_keeps_the_selected_view 只在 x86_64 编译。
默认忽略的计时和独立盘符题没跑，另略过依赖 notifyd 的 other_programs_hear_what_is_said。
x86_64 的 windows 略过 stage_*、idle_window、placement_cost，实测
`test result: ok. 59 passed; 0 failed; 0 ignored; 0 measured; 5 filtered out; finished in 29.21s`。

## 沙盒外复验

沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。
带子进程的整卷及 notifyd 留到外面验。在有 Wine 缓存、night-tools 和 rt 的验收副本根用 bash 运行。
下列命令重打补丁、替换两个库。仍用无头单屏，未验真实窗口及系统剪贴板。

~~~bash
set -eo pipefail
export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_BUILD_JOBS=3 CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_LANG=en-US KEAINIE_BASE_RT="$PWD/rt"
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH KEAINIE_BASE_PASTEBOARD
mkdir -p "$CARGO_TARGET_DIR"
w=$(mktemp -d "$CARGO_TARGET_DIR/replace.XXXXXX")
export KEAINIE_HOME="$w/home" TMPDIR="$w"
mkdir "$KEAINIE_HOME"
trap 'rm -rf "${w:?}"' EXIT
for a in x86_64 aarch64; do
    (cd base && cargo test --locked -j 3 --target "$a-apple-darwin" -p base-host --lib -- pasteboard:: --test-threads=1)
done
bash night-tools/dll.sh user32 comctl32_v6
(cd base && cargo build -j 3 --locked --target x86_64-apple-darwin -p base-host)
b="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
out=$(find "$b/build" -name winemac.so -exec ls -t {} + | head -1)
test -n "$out"
cp "$b/keainie-base" "$b/libbase_host.dylib" "${out%/*}"/*.so "$w/"
SMALL_JOBS=1 SMALL_STRICT=1 SMALL_COUNT=1 bash tools/nt-answers/small.sh "$w/keainie-base" "$PWD/rt" "$w/small" edit/{nested,nestedanywhere,nestedrandom,around,sequence,undo}.c |
    awk -F '\t' '{print} NF==3 {n++; if ($2 !~ /^[0-9]+$/ || $2+0 < $3+0) bad++} END {exit (n != 33 || bad != 0)}'
for a in x86_64 i686; do
    "$a-w64-mingw32-gcc" -std=c11 -Wall -Wextra -Werror -O1 -static tools/nt-answers/edit/insertid.c -luser32 -lgdi32 -o "$w/$a.exe"
    (cd "$KEAINIE_HOME" && timeout --foreground 50 "$w/keainie-base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$w/$a.exe" replace all) |
        tr -d '\r' > "$w/$a.txt"
    test "$(wc -l < "$w/$a.txt")" -eq 192
done
cmp "$w/x86_64.txt" "$w/i686.txt"
~~~
