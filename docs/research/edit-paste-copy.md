# 多行编辑框粘贴中途复制（B221）

真 Windows 2025 的 [nested 答卷](../../tools/nt-answers/edit/nested.windows-2025.txt) 中，
第五、第六版多行框都先删选区、再插文字。每一步都先通知 EN_UPDATE，再通知 EN_CHANGE。
[原题](../../tools/nt-answers/edit/nested.c) 让父窗口在其中一次通知里选中前两个字符，叫原编辑框执行 WM_COPY。
初始全文为 `hello big world`，选中 big。下表只列多行框。

| 何时复制 | 剪贴板原文 | 限长 | 真机粘贴后 | 选区 | EN_MAXTEXT |
|---|---|---:|---|---|---|
| 删除时，通知 1 或 2 | PST | 默认 | `hehello  world` | 4,4 | 无 |
| 删除时，通知 1 或 2 | PASTED | 14 | `hehello  world` | 4,4 | 无 |
| 插入时，通知 3 或 4 | PST | 默认 | `hello PST world` | 0,2 | 无 |
| 插入时，通知 3 或 4 | PASTED | 14 | `hello PA world` | 0,2 | 有 |

原来先把 PST 或 PASTED 另存，删字通知回来仍用先前那份。前两行分别得到 `hePSTllo  world` 和 `hePAllo  world`。
后者还多报一次超限。真机这两行撤销后都是 `hello  world`，光标在 2，重做后选中 2～4。

[Window/clip_open](../../tools/nt-answers/window/windows-2025.tsv) 的 again 表明同一窗口可以再开。
[around](../../tools/nt-answers/edit/around.windows-2025.txt) 的 multi pasteclip 显示编辑框仍开着剪贴板，父窗口用自己的句柄打不开。
[单行框延迟交字](edit-paste-selection.md) 发生在取数据时，这里取完数据才进删字通知。

[0544](../../base/wine-patches/0544-edit-paste-copy.patch) 改 user32 和 comctl32_v6。
按微软 [SetClipboardData](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-setclipboarddata)，交出去的内存归系统。
因此只在多行粘贴等删字通知回来时，为本框的复制留私有副本，成功交付才更新。插入前停止接收副本，
按实际字数交给原先的限长、通知和撤销流程。每层粘贴独立保存，回调销毁控件也收回副本。
不重新打开或读取其他窗口的剪贴板，不改剪切和单行粘贴。额外副本分配失败仍用先前的数据，没测低内存。

## 无头单屏实测

起点 3223e7854。先给本地两份 edit.c 缓存补齐 0536～0543，重编两种位数的 user32 和 comctl32_v6 作为基线。
从基线用 `patch -p1 -F0` 重放 0544，两份文件与编译用的逐字相同。原卷不分段试跑 50 秒超时，
改用题内的 PART=1～4 分段编译，分别传起始行号 0、2320、4640、6960，同进程串行跑。下表为逐行比较，两种位数结果相同。

| nested | 改前 | 加 0544 | 总行数 |
|---|---:|---:|---:|
| 第五版单行 | 2302 | 2302 | 2320 |
| 第五版多行 | 2277 | 2281 | 2320 |
| 第六版单行 | 2310 | 2310 | 2320 |
| 第六版多行 | 2272 | 2276 | 2320 |
| 合计 | 9161 | 9169 | 9280 |
| 其中 pastecopy | 200 | 208 | 208 |

两种位数各只改动 8 行，均为两版 multi paste、pastelimit 的 1 copy、2 copy。
还差的 111 行中，57 行真机自己崩溃。其他差异包括第五版单行 Delete 通知里重选后是否继续删、多行插字通知里销毁后是否继续通知。
本次没有照着真机的崩溃做。新参数 pastecopy 在同一进程跑普通和限长粘贴，含不操作、正反选、撤销、复制和嵌套粘贴。
改前后分别核对，两种位数均与各自整卷抽出的 208 行逐字相同。[题单](../../tools/nt-answers/small.txt) 只登记这组下限，原四卷起子进程的下限留待外验。

[补题](../../tools/nt-answers/edit/pasteagain.c) 另看每次通知谁开着剪贴板、粘贴和两次撤销时的选区、结束后剪贴板的文字。
用 MinGW-w64 两种位数加 `-std=c11 -Wall -Wextra -Werror` 编过。底座改前和改后分别双位数一致，
各有 28/64 行变化。插字通知里复制、空选区两组都没变。以下是底座改前、改后的同一行，补题还没有真机答卷。

~~~text
Again/v5_1_0 400/1 copy0 300/0 400/0 300/0 "hePSTllo  world"/5,5/1 "hello  world"/2,2/1 "hePSTllo  world"/2,5/1 clip="he"
Again/v5_1_0 400/1 copy0 300/0 400/0 300/0 "hehello  world"/4,4/1 "hello  world"/2,2/1 "hehello  world"/2,4/1 clip="he"
~~~

## 相邻题

- around、limit、sequence 传 0。两种位数的 around 各对上 666/696，64 位逐字同改前。取其中剪贴板段分别为 71、72/72，焦点段各 96/96。
  limit 各 504/504，sequence 分别 193、196/196。这里的顺序是 64 位、32 位。
- 用 small.sh 串行跑 caret、changeseen、comboitem、ends、hidden、relayout、scroll、undo 的 13 份编法。实得 1432，原下限合计 1432，每份都过底。
- nestedanywhere 直接给组号 2、3、4、5、10、11，各用种子 1 和 2。两种位数合计 24 次，每次 1500 步，均答 `0 wrong`。
  包含两版多行、第五版 ANSI、允许和不允许销毁。随机题只查文字、行表和选区自洽。

## 沙盒外复验

沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。
在备有 night-tools、Wine 构建目录、rt 和足够空间的验收副本根运行。下面换入两库，验 notifyd、整卷起子进程和独立分卷。
真实桌面和其他程序参与的剪贴板没有测。Windows 补题见[问题单](questions-for-windows.md#self-a-040b221)。

~~~bash
set -eo pipefail
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 SMALL_JOBS=1 SMALL_STRICT=1
export KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_LANG=en-US
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH KEAINIE_BASE_PASTEBOARD
mkdir -p "$CARGO_TARGET_DIR"
w=$(mktemp -d "$CARGO_TARGET_DIR/pastecopy.XXXXXX")
export KEAINIE_HOME="$w/home" TMPDIR="$w"
mkdir "$KEAINIE_HOME"
trap 'rm -rf "${w:?}"' EXIT
for a in x86_64 aarch64; do
    (cd base && cargo test --locked -j 3 --target "$a-apple-darwin" -p base-host --lib -- clipboard:: pasteboard:: --test-threads=1)
done
bash night-tools/dll.sh user32 comctl32_v6
bash night-tools/small.sh edit/nested.c edit/around.c edit/limit.c |
    awk -F '\t' '{print} NF==3 {n++; if ($2 !~ /^[0-9]+$/ || $2+0 < $3+0) bad++} END {exit (n != 18 || bad != 0)}'
for a in x86_64 i686; do
    "$a-w64-mingw32-gcc" -std=c11 -Wall -Wextra -Werror -O1 -static tools/nt-answers/edit/pasteagain.c -luser32 -o "$w/$a.exe"
    (cd "$KEAINIE_HOME" && timeout --foreground 45 "$CARGO_TARGET_DIR/bin/keainie-base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$w/$a.exe" --isolated) |
        tr -d '\r' > "$w/$a.txt"
    test "$(wc -l < "$w/$a.txt")" -eq 64
done
cmp "$w/x86_64.txt" "$w/i686.txt"
cat "$w/x86_64.txt"
~~~
