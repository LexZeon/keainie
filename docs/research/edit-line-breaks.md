# 多行编辑框在换行和回车旁折行（B221）

[真 Windows 2025 行首卷](../../tools/nt-answers/edit/lines.windows-2025.txt)每版用四种字体，每种 120 段。
[题目](../../tools/nt-answers/edit/lines.c)给多行编辑框设置排版宽度，一次放入整串，依次问 EM_GETLINECOUNT 和 EM_LINEINDEX。
下面列行首字符索引。换行指单个 LF，回车指单个 CR。行内的换行在文字都放得下时可以留在原行，见 [ends](../../tools/nt-answers/edit/ends.windows-2025.txt) 的 w0 s1、s7。

| 版本、字体号、题号 | 宽度 | 改前 | 真机和改后 |
| --- | ---: | --- | --- |
| 5、0、0 | 30 | 0 3 6 11 12 17 | 0 3 6 11 14 17 |
| 6、0、1 | 31 | 0 4 8 11 14 | 0 1 4 8 11 14 |
| 5、1、55 | 85 | 0 1 12 | 0 7 12 |
| 6、2、78 | 108 | 0 10 | 0 11 |
| 5、3、4 | 34 | 0 10 13 | 0 8 10 13 |
| 5、0、75 | 105 | 0 11 14 | 0 8 11 14 |
| 5、0、21 | 51 | 0 3 8 19 20 | 0 3 8 20 |

[补丁 0555](../../base/wine-patches/0555-edit-line-breaks.patch) 改 user32 和 comctl32_v6 的 edit.c。

- 第 1 段开头是换行接斜线，第 55 段是换行接连字符。放不下退回来找折点时，原先只看空白和文字分析给出的断词处。标点让后一处消失，于是一路退到制表符，或没有候选只好在最宽处截断。两版现在也看单独换行之后、回车之前。仍从能放下的字数往前退一格起找。第 0 段第六版字体 0 在索引 9 起排，能放 5 个字，真机下一行仍从 12 起。
- 第五版还会把折点外的换行或回车加一个字带上。第 75 段第二个制表符超出行宽，带上它和换行后恰好用完本段。后面的 CR CR LF 仍要另占一行。第 4 段带上回车和 b，后面的 CR LF 也一样。现在分开判断用完了几个字、段尾是否已经算完。第 21 段的 CR LF LF 沿用建行时三字一起算的规则。
- 没改全局 ScriptBreak、程序指定的断词规则或密码显示。第五版只在默认断词时记录多带了换行，断词回调返回后仍先查行表有没有重建。原卷仅据行首判断，不据此改取字、移动光标或删除。具体行长和标点替换见[真机补问](questions-for-windows.md#self-a-060b221)。

## 无头单屏实测

从 7fd9a0a21 编底座。先用原有 rt 测，再用本目录 Wine 的编译缓存重编两个库各两种位数，换入 rt。0555 从两个原文件用 patch -F0 回放，结果与编译稿逐字相同。
两种位数都对同一份原卷，改前 943/960，改后各两次 cmp 全同。第五版多对 11 行，第六版多对 6 行。小题清单原有 64 位，抬底到 960 并登记 32 位。
补题 edges 的 22 段各问 11 种宽度，两版共 484 行。底座两种位数结果相同。没有拿底座输出当真机答案。

| 同进程回归 | 64 位 | 32 位 |
| --- | ---: | ---: |
| ends、break、wrap | 72、144、129 | 72、144、129 |
| breakproc、breakansi、breakclass、breakwalk | 390、16、14、70 | 390、16、14、70 |
| scroll、relayout、wordselect check | 16、16、6 | 16、16、6 |
| sequence 0、undo | 193、64 | 196、60 |

按 small.sh 的非空行重复次数计。sequence 传 0 直接做题，跳过负责重开的外层进程。wordselect 对项目的六行预期。
沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」，未在沙盒里验跨进程和可见窗口。
原始 Wine 缓存、两个库的对象文件、编译出的 DLL 和 rt 内副本共 14 件已经还原并逐件 cmp。

## 沙盒外复验

以下在有 rt、Wine 和 night-tools 的 Mac 验收副本根目录用 bash 跑。预留空的 target-cx，重打整套补丁，再按清单复验。要跑 Windows 补题见上面的补问。

~~~bash
set -euo pipefail
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 SMALL_JOBS=1 SMALL_STRICT=1
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH KEAINIE_BASE_PASTEBOARD
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/linebreak.XXXXXXXX")
export KEAINIE_HOME="$work/home" TMPDIR="$work" KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_LANG=en-US
mkdir "$KEAINIE_HOME"
trap 'rm -rf "${work:?}"' EXIT
bash night-tools/dll.sh user32 comctl32_v6
(cd base && cargo build --locked -j 3 --target x86_64-apple-darwin -p base-host)
b="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
so=$(find "$b/build" -name winemac.so -print -quit)
test -n "$so"
cp "$b/keainie-base" "$b/libbase_host.dylib" "${so%/*}"/*.so "$work/"
bash tools/nt-answers/small.sh "$work/keainie-base" "$PWD/rt" "$work/check" edit/{lines,ends,break,wrap,breakproc,breakansi,breakclass,breakwalk,scroll,relayout,wordselect,sequence,undo}.c
for a in x86_64 i686; do
    "$a-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/edit/lines.c -lgdi32 -o "$work/$a.exe"
    (cd "$KEAINIE_HOME" && "$work/keainie-base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$work/$a.exe" edges > "$work/$a.txt")
    test "$(wc -l < "$work/$a.txt")" -eq 484
done
cmp "$work/x86_64.txt" "$work/i686.txt"
~~~

## 检查和限制

根目录、base 各跑 cargo fmt --all --check。base 对 x86_64-apple-darwin 和 aarch64-apple-darwin 各跑
`cargo clippy --locked --offline -j 3 --target <目标> --all-targets -- -D warnings`。两次均通过。
相同的目标和编译限制下，cargo test 只跑相关库单测，单线程。base-nt 选 window、winproc、font、caret、gdi、scroll、scroll_area，
base-host 选 calls 下的 edit、paint、scroll 和 cocoa::edit、gdi。各略过建窗和绘图计时共三项。下为 aarch64 的结果，x86_64 通过数相同。

~~~text
test result: ok. 149 passed; 0 failed; 1 ignored; 0 measured; 1106 filtered out; finished in 1.47s
test result: ok. 108 passed; 0 failed; 2 ignored; 0 measured; 1319 filtered out; finished in 0.32s
~~~

复验脚本用 bash -n 检查，未在沙盒外整段运行。开工已有约 1.4 GiB 产物，初编后 small.sh 同时留预热家和测试家期间 du -sh 报 2.1G，超过限制。
随后清理编译缓存，改用单个新家串行跑，分架构清编译产物。自动审批拒绝清理 target-cx 下的 home-self-a-060、small.xr172A、a060/orig 和 a060/check，
只返回 approval request failed，未重试。收尾 du -sk target-cx 为 1641476 KiB。
