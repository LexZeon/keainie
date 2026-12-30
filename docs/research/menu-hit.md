# 滚动菜单的窗外点击（B133⑤）

真 Windows 的 [Window/popup_click_outside、menutall_right_outside](../../tools/nt-answers/window/windows-2025.tsv)
在窗外点击时退出菜单，没有执行命令。底座现已修正滚动菜单把窗外松开认作选中命令的问题。

## 怎么找到的

复查[菜单贴边](menu-edge.md)时，从摆好窗口接着看鼠标落在哪一层。真机 Window/menutall_uneven 的各项不等高，
menutall_arrow_click 一次滚一项，menutall_pick_last 滚后仍能点最后一项。
[原题](../../tools/nt-answers/w_menutall.h)里 menutall_keys 滚前滚后两次都是 `i0:1,20 i9:1,20`。
GetMenuItemRect 给的矩形不能直接用来判定滚后点中了谁。

[track.rs](../../base/crates/host/src/calls/track.rs) 的 Popup::seen 过滤完全看不见的项，剩下的给整项矩形，
绘制后再盖上箭头。原先 Calls::hit 用窗口边界判断箭头和边框，却对窗口外的点也查整项。
于是半露的一项能在窗外被点中，还能挡住它下方的父菜单。问题在宿主，没发现上轮试摆算法改变了命中判断。

先在 a191ffe85 加松开测试。若旧版窗外没选命令，停下查输入路径。修后要求窗外松开无命令、按下取消，
露出部分仍能选，箭头和边框不能点透，子菜单外仍能选下层。只把边界判断提到查项之前，没改绘制、滚动、
GetMenuItemRect、关闭时机、消息顺序和命令投递。

## 复现

用真实 popup_layout、fit 和 step，给四个自绘项高度 30、30、20、100，菜单限高 100。
两头各留 20，向下一个箭头步长 30 后，前两项可见部分占 30，第三项占 20，第四项只露出 10。
窗口纵坐标 [100,200)，第四项整项 [170,270)。让鼠标已选第四项，再把消息交给 menu_input。
下表是底座单测，没执行菜单命令。第二项测试另造一层窗口和菜单栏，直接查 hit。

| 纵坐标 | 动作 | 改后 |
|---|---|---|
| 210 | 左键松开 | 没有命令，沿用原来窗外松开的处理 |
| 200 | 左键按下 | 取消，无命令 |
| 175 | 左键松开 | 选中第 4 项 |
| 179、180、199 | 点落在两层重叠处 | 依次为第四项、下箭头、边框 |
| 200、210 | 在上层窗口下边或再往下 | 有父菜单或菜单栏时落到相应一层，空处不命中 |

x86_64 改前的断言，二元组依次是结束循环、命令号。改后两种宿主架构都通过。

~~~text
assertion `left == right` failed: 消息 0x202，纵坐标 210
  left: (true, Some(4))
 right: (false, None)
~~~

本机 macOS，仓库钉的 Rust 1.100.1。无头单屏，单线程，没另查机器负载。仓库根目录复测两项，使用有空间的测试树。

~~~bash
set -eu
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
mkdir -p "$CARGO_TARGET_DIR"
KEAINIE_HOME=$(mktemp -d "$CARGO_TARGET_DIR/menuhit.XXXXXX")
export KEAINIE_HOME
trap 'rmdir "$KEAINIE_HOME"' EXIT
cd base
for a in x86_64 aarch64; do
    cargo test --locked --offline -j 3 -p base-host --target "$a-apple-darwin" --lib -- --test-threads=1 calls::track::
done
~~~

这里只测进程内的菜单选择。未跑 Windows 程序、实屏和跨进程，不能据此断定真机拖出松开时的关闭时机。
[补问与运行步骤](questions-for-windows.md#self-a-026b133)用同一组高度，分别点黑条、点外面、从黑条拖出。
