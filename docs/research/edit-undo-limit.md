# 多行编辑框撤销时改限长（B221）

真 Windows 2025 的 [64 位答卷](../../tools/nt-answers/edit/nestedrandom.windows-2025.txt)和
[32 位答卷](../../tools/nt-answers/edit/nestedrandom.windows-2025-32.txt)在第 2 段第 479 步有同一行。
多行框正在撤销一次替换。父窗口在删字通知里又插入了字，把限长降到比现有字数还小。
恢复原字时收到 EN_MAXTEXT（501），这时问 EM_CANUNDO，答 1。题内另算的一份答 0。

~~~text
v6 multi 2 step 479 (9) note 8: 300 "q zz\r\n\r\nzq r s tzz\r\n\r\nz s t" 23,23 m1 u1 / 501 "q zz\r\n\r\nzq r s tzz\r\n\r\nz s t" 2,2 m1 u1 / own 501 "q zz\r\n\r\nzq r s tzz\r\n\r\nz s t" 2,2 m1 u0
~~~

## 哪一条记录丢了

按 [nestedrandom.c](../../tools/nt-answers/edit/nestedrandom.c) 的固定种子，在底座逐步记下外层动作、通知和回调参数。
第 477 步用换行替换了 `q r s t` 中的 r。第 478 步反向选中整段。第 479 步发 EM_UNDO。

| 通知序号（从 0 起） | 发生了什么 |
| --- | --- |
| 0 | 删去换行，父窗口在 EN_UPDATE 中用 EM_REPLACESEL 插入 `zz\r\n\r\nz`，不保留撤销记录。 |
| 1～4 | 第一串的 EN_CHANGE 里再插入 `q r s t`。第一层替换返回时按调用参数清记录。 |
| 5 | 外层删除报 EN_CHANGE，再插入 `zz\r\n\r\nz`，这次要求能撤销。 |
| 6～7 | 这次更新时已有 27 个码元，限长降到 21。改变通知里选区 23,23，能撤销。 |
| 8 | 外层回到原位置 2，连一个 r 都放不进，报超限。原来在这里丢了上一步的插入计数。 |

[补丁 0549](../../base/wine-patches/0549-edit-undo-limit.patch) 同时改 user32 和 comctl32_v6 的 EDIT_TakeBack。
放回原字前按回调返回后的文字长度和限长判断。已经没有空位时保留当前的插入计数，仍交给原来的插字路径发超限通知。
有空位时仍把放回的字另记，避免下次撤销连带删掉回调插入的字。见 [nested 原卷](../../tools/nt-answers/edit/nested.windows-2025.txt)
的 multi undo 1 type、send、paste。未改只撤销输入、单行编辑和显式清记录的处理。

## 怎样判分

在 ec7390487 的无头底座上，用本线 Wine 构建目录的两份 edit.c 补齐 0536～0548，再比较加 0549 前后。
两版控件各编两种位数。新增 undo 参数按原种子跑第 2 段，不起子进程，按原卷逐行比。题内的模型和真机答案都没改。

| 程序 | 第五版宽字 | 第五版窄字建窗 | 第六版宽字 | 合计 |
| --- | --- | --- | --- | --- |
| 64 位 | 真机在这段崩溃，分卷略过 | 0 → 2 | 0 → 2 | 0 → 4/4 |
| 32 位 | 0 → 2 | 0 → 2 | 0 → 2 | 0 → 6/6 |

每组两行，一行是上面的差异，一行是整段结果。下列为第六版的改前、改后。
题内模型与控件第一次不同后会重建窗口，所以后续的通知计数和摘要也跟着变。
这里的 1 wrong 正好是原卷要对上的一次差异，不能把它算成底座比真机多错一处。

~~~text
v6 multi 2: 1000 steps 1834 notes hash d4ac59b2, 0 wrong, 0 handles wrong
v6 multi 2: 1000 steps 1841 notes hash 6e4b4817, 1 wrong, 0 handles wrong
~~~

另按原题的两个数字参数逐次跑 2、4、10 三组各五段，每段 1000 步。每种位数各 18 行和 32 位真机卷相同。
64 位第五版宽字组在这里只能借 32 位卷比。原题的跨进程总分未复测，保留原有下限。

## 再撤销两次

原卷在偏差后重建窗口，没有后续撤销答案。[短题](../../tools/nt-answers/edit/undolimit.c) 直接布置初始字和选区，
保留原窗口。0、20、40 三格重现上面的通知，末尾把限长放宽到 55，再发两次 EM_UNDO。
底座改前两次都答 0。改后第一次删掉最后插入的七个码元，第二次放回，选区 16～23。
另外比较只插一串、限长等于现有长度、多一格或三格、放回三个字和超限通知里清记录。

每种位数 60 格，分别在加补丁前、加补丁后和重打补丁后编跑。每轮两种位数输出相同，两轮加补丁的输出相同。
有空位的 24 格改前改后不变。另 36 格超限时的 u0 变成 u1，其中 12 格父窗口随后显式清掉记录，返回时仍是 u0。
这些是底座的实测，解除限长后究竟撤回哪段要等[真机补问](questions-for-windows.md#self-a-049b221)。

## 相邻题

- 从 nested 的多行组只取 undo、undotyped、undodeleted 和 sendfull，跳过跨进程续跑标记。
  两种位数各 928 格，均与补丁前逐字相同。各有 904 格与真机逐字相同，其余 24 格真机报崩溃。
- 其他分卷按 64、32 位次序列对上的行数。edit/undo 为 64、60，around 的 full 为 62、70，
  focus 为 96、96，clipboard 为 71、72，均达到原下限。
- nestedanywhere 的 2、3、4、5、10、11 组各跑 1～4 号种子，含回调销毁窗口。两种位数各 24 批，
  每批 1500 步，均对上 expected 的 0 wrong。这是控件内部一致性检查。临时替换的源码、目标文件、构建库和 rt 共 14 件逐件还原并用 cmp 核对。

## 沙盒外复验

沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。以下在有 rt、night-tools 和 Wine 构建缓存、
target-cx 为空的一次性 Mac 验收副本根执行。重打补丁会更换副本里的库。先核两种位数的第 2 段和短题，
最后检查带子进程的整卷。实屏和真 Windows 答案另验。

~~~bash
set -eo pipefail
export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_LANG=en-US KEAINIE_BASE_RT="$PWD/rt"
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH KEAINIE_BASE_PASTEBOARD
mkdir -p "$CARGO_TARGET_DIR"
d=$(mktemp -d "$CARGO_TARGET_DIR/undo.XXXXXXXX")
export TMPDIR="$d" KEAINIE_HOME="$d/home"
mkdir "$KEAINIE_HOME"
trap 'rm -rf "${d:?}"' EXIT
bash night-tools/dll.sh user32 comctl32_v6
(cd base && cargo build -j 3 --locked --target x86_64-apple-darwin -p base-host --lib --bin keainie-base)
b="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
out=$(find "$b/build" -name winemac.so -exec ls -t {} + | head -1)
test -n "$out"
cp "$b/keainie-base" "$b/libbase_host.dylib" "${out%/*}"/*.so "$d/"
ntdll="$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll"
for a in x86_64 i686; do
    s=
    if [ "$a" = i686 ]; then s=-32; fi
    "$a-w64-mingw32-gcc" -O1 -static tools/nt-answers/edit/nestedrandom.c -lgdi32 -luser32 -o "$d/$a.exe"
    (cd "$KEAINIE_HOME" && timeout --foreground 55 "$d/keainie-base" --ntdll-start "$ntdll" "$d/$a.exe" undo) |
        tr -d '\r' > "$d/$a.undo"
    grep -E '^v[56] multi (ansi )?2( step|:)' "tools/nt-answers/edit/nestedrandom.windows-2025$s.txt" | diff -u - "$d/$a.undo"
    "$a-w64-mingw32-gcc" -std=c11 -Wall -Wextra -Werror -O1 -static tools/nt-answers/edit/undolimit.c -luser32 -o "$d/$a-limit.exe"
    (cd "$KEAINIE_HOME" && timeout --foreground 55 "$d/keainie-base" --ntdll-start "$ntdll" "$d/$a-limit.exe" all) |
        tr -d '\r' > "$d/$a.limit"
    test "$(wc -l < "$d/$a.limit")" -eq 60
done
cmp "$d/x86_64.limit" "$d/i686.limit"
grep '^UndoLimit/0 ' "$d/x86_64.limit"
SMALL_JOBS=1 SMALL_STRICT=1 SMALL_COUNT=1 bash tools/nt-answers/small.sh "$d/keainie-base" "$PWD/rt" "$d/check" edit/nestedrandom.c |
    awk -F '\t' '{print} NF==3 {n++; if ($2 !~ /^[0-9]+$/ || $2+0 < $3+0) bad++} END {exit (n != 5 || bad != 0)}'
~~~

## Rust 检查和现场

根和 base 的 `cargo fmt --all --check` 通过。按上面的编译变量在 base 分别跑
`cargo clippy --locked -j 3 --all-targets --target <目标> -- -D warnings`，
两种架构均过。单测用 `cargo test --locked -j 3 --target <目标> -p <包> --lib -- <筛选词> --test-threads=1`。

- base-nt 取 window、paint、region、queue、input、caret、keyboard、scroll、scroll_area、menu 模块。
- base-host 取 calls 下 paint、scroll、family、dpi、cursor、menu、relate、abroad 及 edit_encoding、edit_events、cocoa::edit。
- x86_64、aarch64 各过 NT 255 和宿主 133。各跳过 far_child_cost、cropped_cost 和 measure 三项手动计时。
  本轮没有跑 Rust 集成卷。初编加测试家一度超过 2 GiB，分批清编译缓存。自动审批拒绝清测试家和临时目录，见夜报。
