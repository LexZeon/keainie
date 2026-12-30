# 菜单选中后改状态（B133⑤）

微软《[EnableMenuItem](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-enablemenuitem)》区分启用、变灰和禁用。
《[MENUITEMINFOW](https://learn.microsoft.com/windows/win32/api/winuser/ns-winuser-menuiteminfow)》规定分隔线不能选，
《[RemoveMenu](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-removemenu)》从菜单中移走指定项。
[真 Windows 2025](../../tools/nt-answers/window/windows-2025.tsv) 的 popup_click_grayed、menubar_click_grayed
都通知选中了 66（十六进制），却没有执行。popup_click_returncmd 返回 101，popup_click_notify 收到 cmd:101:0。
barchar_alt_gray 和 barchar_alt_run_gray 还区分了助记键直接命中和窗口答 WM_MENUCHAR 要执行灰项，后者先通知选中。

## 先复现

[menupick.c](../../tools/nt-answers/menupick.c) 在 WM_MENUSELECT 中调用 EnableMenuItem，等 WM_ENTERIDLE 再给自己的窗口投回车。
对照 55d0d7332 和改后，每对先旧后新。第一对让第一项变灰，第二对把灰项重新启用。

~~~text
MenuPick/post_enter_gray	seen=1 open=0 ret=1 cmd=41 count=1 idle=2 failed=0
MenuPick/post_enter_gray	seen=1 open=0 ret=1 cmd=0 count=0 idle=3 failed=0
MenuPick/ret_enter_enable	seen=1 open=0 ret=0 cmd=0 count=0 idle=3 failed=0
MenuPick/ret_enter_enable	seen=1 open=0 ret=41 cmd=0 count=0 idle=2 failed=0
~~~

《[TrackPopupMenuEx](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-trackpopupmenuex)》的 TPM_RETURNCMD 决定返回的是不是命令号。
第一对没有该标志，ret=1 只说明调用成功，要看收到几次 WM_COMMAND。题目只计数，没让程序操作文件。
另在宿主单测中，把滚动菜单第四项露出来的十行中的一点作为鼠标松开位置。旧树禁用后仍答 Some(4)，应为空。

## 哪份数据用在哪儿

[菜单循环](../../base/crates/host/src/calls/track.rs)在打开时把菜单项连同矩形记下来。绘制、选中通知和下一次输入之间，
程序都能改菜单。以前松开鼠标、按回车和用助记键只看记下来的状态，甚至能展开刚禁用的子菜单。
现在保留原来的矩形用于命中，交出命令前到[菜单表](../../base/crates/nt/src/menu.rs)核对原项。先查原位置，
插删移位后再按插入时的序号找。同号的邻项不能替它答，重设位图时更新量尺寸的序号，插入序号不动。

《[SetMenu](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-setmenu)》换下来的菜单仍可用，另查窗口上挂的是否仍是这张。
《[WM_INITMENUPOPUP](https://learn.microsoft.com/windows/win32/menurc/wm-initmenupopup)》要的是子菜单的位置。
展开前取当前序号对应的位置，放锁后发消息，回来再核对。停留等来的展开也走这条路。
这里只允许原项仍有的命令和子菜单通过，避免按旧布局执行别的命令。没重排打开的菜单，也没改已经交出命令后退出菜单的次序。

## 单进程无头结果

两种位数各 95 组，改前两份逐字节相同，改后每份三遍，去掉回车符后六份相同。单独统计每种位数的一遍。

| 观察到的结果 | 组数 | 改前 | 改后 |
| --- | ---: | ---: | ---: |
| MF_GRAYED、MF_DISABLED 或 MIIM_STATE 禁用后仍交出命令 | 24 | 24 | 0 |
| 移除、删除重插或改成分隔线后仍交出命令 | 24 | 24 | 0 |
| 重新启用后交出命令 | 7 | 0 | 7 |
| 禁用父项后仍初始化子菜单 | 6 | 6 | 0 |
| 不改、先禁再启、只禁同号邻项、打勾后交出命令 | 32 | 32 | 32 |
| 父项不改时正常展开 | 2 | 2 | 2 |

这张表只列底座行为。移除后同号项顶上来、原位插回不同命令时真机会不会重选，菜单何时关闭和是否再进空闲通知，
见[补问](questions-for-windows.md#self-a-055b133)。未拿到新题真机答卷，不改 small.txt。
旧题 ownpicture 和 chromium/sysmenu 各位数逐行对答案，分别 7/7、33/33。menuchange 两种位数各 64 组没有失效数据或零高。
沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。跨进程、实屏、实际应用未验。

## 在有 rt 的 Mac 验收副本根复跑

用 MinGW-w64 和 timeout。顺序编题、运行，脚本只清本次新建的目录。复核同进程命令，实屏鼠标和 Windows 答卷另验。

~~~bash
set -eo pipefail
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_LANG=en-US KEAINIE_BASE_RT="$PWD/rt"
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH KEAINIE_BASE_PASTEBOARD
mkdir -p "$CARGO_TARGET_DIR"
d=$(mktemp -d "$CARGO_TARGET_DIR/pick.XXXXXXXX")
trap 'rm -rf "${d:?}"' EXIT
export KEAINIE_HOME="$d/home" TMPDIR="$d"
mkdir "$KEAINIE_HOME"
(cd base && cargo build --offline --locked -j 3 --target x86_64-apple-darwin -p base-host)
b="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
out=$(find "$b/build" -name winemac.so -exec ls -t {} + | head -1)
test -n "$out"
cp "$b/keainie-base" "$b/libbase_host.dylib" "${out%/*}"/*.so "$d/"
for a in x86_64 i686; do
    "$a-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/menupick.c -luser32 -o "$d/$a.exe"
    for n in 1 2 3; do
        (cd "$KEAINIE_HOME" && timeout --foreground 50 "$d/keainie-base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$d/$a.exe") |
            tr -d '\r' > "$d/$a.$n"
        cmp "$d/x86_64.1" "$d/$a.$n"
    done
    awk '
      $2 != "seen=1" || $8 != "failed=0" {bad++}
      /parent_/ {if (($1 ~ /_keep$/) != ($3 == "open=1")) bad++; next}
      {want = ($1 ~ /_(keep|enable|twice|other|check)$/)}
      /\/(bar|post)_/ {if ($5 != "cmd=" (want ? 41 : 0) || $6 != "count=" (want ? 1 : 0)) bad++; next}
      {if ($4 != "ret=" (want ? 41 : 0)) bad++}
      END {print NR, bad+0; exit (NR!=95 || bad!=0)}
    ' "$d/$a.1"
done
~~~

## 检查范围

根和底座的 `cargo fmt --all --check` 通过。底座串行跑两个架构的
`cargo clippy --offline --locked -j 3 --all-targets --target <目标> -- -D warnings` 和相关测试，
测试统一用 `--test-threads=1`。每种目标各过 base-nt 的 menu、window::、cursor:: 138 项，
base-host 的 calls::menu、track、paint、cursor、ownmenu 102 项和 window_calls 6 项。各略三项手动计时。
x86_64 另跑 windows，跳过 stage_*、idle_window、placement_cost，62 项通过。

复验脚本用 bash -n 查过语法，分步跑了构建、编题和比较。抽出 awk 对两份改前输出各答 `95 61`，
改后各答 `95 0`。未用整段脚本另建家。自动审批分别拒绝清理 target-cx/home055 和 target-cx/a055 下的
unit、trash、tmp，均只报 approval request failed，未重试。已清本次复制的底座程序和编出的题目程序。
