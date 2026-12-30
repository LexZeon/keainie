# 自绘菜单量到一半删项（B133⑤）

微软《[WM_MEASUREITEM](https://learn.microsoft.com/windows/win32/controls/wm-measureitem)》
和《[MEASUREITEMSTRUCT](https://learn.microsoft.com/windows/win32/api/winuser/ns-winuser-measureitemstruct)》把窗口答的宽高交给所问的菜单项。
《[DRAWITEMSTRUCT](https://learn.microsoft.com/windows/win32/api/winuser/ns-winuser-drawitemstruct)》里的 itemData 是这项关联的数据。
[真 Windows 2025 答卷](../../tools/nt-answers/window/windows-2025.tsv)里 poplook_own_insert 只问插进来的 8 号，
own_delete 不再量剩下的两项。own_again、own_data、own_modify 沿用量好的尺寸，mark_ask_same 重设同一张回调位图又问一次。
这些题都在两次弹出之间改菜单。回调中途改菜单的次序另有[补问](questions-for-windows.md#self-a-053b133)。

## 先在旧树复现

[menuchange.c](../../tools/nt-answers/menuchange.c) 用三个同号项，数据是 1、2、3，量出来的高度分别为 11、12、13。
量第一项时 RemoveMenu 拿掉第二项。对照 b791f7f48 和改后，两种位数都是下面两行，先旧后新。

~~~text
MenuChange/popup_own_measure_next	 m1 * m2! m3 d1(54x11) d3(54x12) | d1(54x11) d3(54x12) changed=1 stale=1 failed=0
MenuChange/popup_own_measure_next	 m1 * m3 d1(64x11) d3(64x13) | d1(64x11) d3(64x13) changed=1 stale=0 failed=0
~~~

星号处移除，m2! 是第二项已查不到了还拿着它的数据问尺寸。原来照旧位置写回，第二项的答复给了第三项，
第三项自己的答复却没处放。竖线后再次打开仍错。画第一项时删掉第二项，也能看见 d2!。
如果程序存的是指针，收到消息时可能已经释放。题里只传数字，没有让程序崩溃。

[菜单表](../../base/crates/nt/src/menu.rs)给新插的项分配内部序号，重设位图时也换序号。
一般先看原位置，插删后位置不合才在同一菜单找。按命令号或数据找都分不清同号同数据重建。
每次从当前项取号和数据，放开锁才问窗口，回来核对序号、号和数据再存。量到一半重画菜单栏，跳过正在量的项。
[弹出菜单](../../base/crates/host/src/calls/track.rs)和[菜单栏](../../base/crates/host/src/calls/menu.rs)都把原位置交给
[绘制入口](../../base/crates/host/src/calls/ownmenu.rs)，每次发 WM_DRAWITEM 前复核这一项还在、仍要自绘、号和数据没换。

第一版只量开始时记下的项。中途插到头部的新项第一遍高为零，第二遍才量。
现在排版前再收一次缺尺寸的项，测得第一遍就有 74×14，原三项分别高 11、12、13。
只补一轮是底座防止程序每问必添的限制。连续改动时仍有项可能要等下次排版，这个上限和具体消息顺序都没有真机结论。
绘制途中改菜单没有重排当前整张菜单，仍在的项沿用原矩形。这里也没判定先弹普通菜单再追加自绘项的旧宽问题。

## 单进程、单屏、无头

每份 64 组。包含菜单栏和弹出菜单、整项自绘和回调位图、量时或画时换项。
失效按每次回调里遍历 GetMenuItemInfoW 查不到数据计，零高按画的矩形计，下面数有该现象的组数。

| 版本 | 64 位失效 | 32 位失效 | 64 位零高 | 32 位零高 |
| --- | ---: | ---: | ---: | ---: |
| 改前 | 16 | 16 | 2 | 2 |
| 只核原项 | 0 | 0 | 8 | 8 |
| 补量后 | 0 | 0 | 0 | 0 |

改后两种位数各三遍，六份逐字相同。没有真机新卷，未写进 small.txt。
旧卷 ownpicture、chromium/sysmenu 两种位数各 7/7、33/33。
另用临时入口调 [probe_ownmenu](../../tools/nt-answers/w_ownmenu.h)，再跑
[w_poplook.h](../../tools/nt-answers/w_poplook.h) 从 own 到 own_no_check 的一段，分别 30 和 13 行。
64 位对 window/windows-2025.tsv 共 43/43。windows32 卷里没有这组，32 位对同一 64 位卷为 42/43，
仅 ownmenu_bitmap 的 HBMMENU_CALLBACK 打成八个 f，64 位是十六个 f。
沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。跨进程和实屏未验。

## 复验

在带 rt、MinGW-w64、timeout 的 Mac 验收副本根运行。脚本只清自己建的临时目录。

~~~bash
set -eo pipefail
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_LANG=en-US KEAINIE_BASE_RT="$PWD/rt"
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH KEAINIE_BASE_PASTEBOARD
mkdir -p "$CARGO_TARGET_DIR"
d=$(mktemp -d "$CARGO_TARGET_DIR/menuchange.XXXXXXXX")
trap 'rm -rf "${d:?}"' EXIT
export KEAINIE_HOME="$d/home" TMPDIR="$d"
mkdir "$KEAINIE_HOME"
(cd base && cargo build --offline --locked -j 3 --target x86_64-apple-darwin -p base-host)
b="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
out=$(find "$b/build" -name winemac.so -exec ls -t {} + | head -1)
test -n "$out"
cp "$b/keainie-base" "$b/libbase_host.dylib" "${out%/*}"/*.so "$d/"
for a in x86_64 i686; do
    "$a-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/menuchange.c -luser32 -o "$d/$a.exe"
    for n in 1 2 3; do
        (cd "$KEAINIE_HOME" && timeout --foreground 50 "$d/keainie-base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$d/$a.exe") |
            tr -d '\r' > "$d/$a.$n"
        test "$(wc -l < "$d/$a.$n")" -eq 64
        test "$(grep -c 'stale=0 failed=0$' "$d/$a.$n")" -eq 64
        if grep -F 'x0)' "$d/$a.$n"; then exit 1; fi
        cmp "$d/x86_64.1" "$d/$a.$n"
    done
    grep 'popup_own_measure_next' "$d/$a.1"
done
~~~

## Rust 检查和收尾

根和底座各跑 cargo fmt --all --check。底座按 x86_64-apple-darwin、aarch64-apple-darwin 串行跑
`cargo clippy --offline --locked -j 3 --all-targets --target <目标> -- -D warnings`，均通过。
同样的两种目标，cargo test 设 `--test-threads=1`，每种各过以下三组。

- base-nt 库的 menu、window::、cursor:: 共 137 项，含移位、同号重建、重设回调位图、嵌套量尺寸、销毁和失败重试。略过一项手动计时。
- base-host 库的 calls 下 menu、track、paint、cursor、ownmenu 共 101 项。略过两项手动计时。
- base-host 的 window_calls 集成测试 6 项。x86_64 另跑 windows，略过 stage_*、idle_window 和 placement_cost。

~~~text
test result: ok. 62 passed; 0 failed; 0 ignored; 0 measured; 5 filtered out; finished in 28.17s
~~~

自动审批拒绝清理本轮测试家 target-cx/home-self-a-053（161252 KiB），仅报 approval request failed，未重试。
保留本轮 a053 下的程序和输出，target-cx 合计 1805964 KiB。上面的复验脚本用 bash -n 查过语法，
本轮用同样的构建、编题、运行和比较分步验过，未用脚本再建一个家。
