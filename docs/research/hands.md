# 窗口、按钮和滚动条（B180）

依据是真 Windows 2025 的[窗口答案](../../tools/nt-answers/window/windows-2025.tsv)和同目录上层的 [window.c](../../tools/nt-answers/window.c)。初查有 [daily](daily.md)、[layouts](layouts.md)，没有 titlebar 开头的报告。
在底座的单屏无窗口桌面跑同进程题。窗口部分按原卷设逐屏 DPI 感知 v2，消息框沿用原卷的初始 DPI。未跑整卷、跨进程题和 Mac 桌面。

## 逐行比

只数原卷有答案、这回也问了的行。把消息先后、位置、返回值全算进去，任务栏高度和重画差异也算错。
初测状态单跑，滚动条接在布局等题后面。复测又把滚动条单独跑，每段用新家。下表取初测和第二轮，435 行里完全相同的从 250 到 279。加消息框后第三轮是 278，只有 ba_return_2 比第二轮多一次通知。此题按住箭头移开 500 毫秒，回来 4 毫秒就松开。同一个程序单跑滚动条又得到一次 v1:0，78/79。

| 原卷题名 | 改前 | 改后 | 总数 | 观察 |
| --- | ---: | ---: | ---: | --- |
| layout | 26 | 26 | 28 | 其中 BeginDeferWindowPos 的 12 行全对，包括不同父窗口、无效窗口、一起显隐和回调次序。 |
| barchar | 25 | 25 | 25 | Alt、F10、禁用项、WM_MENUCHAR 等已有助记键题全对。 |
| ba | 73 | 78 | 79 | 修了控件箭头、翻页、滑块和带 Tab 停靠的控件多问颜色、先后不对。 |
| zm | 44 | 47 | 69 | 核对整窗拖动开关、拖边角、取消。 |
| zn | 28 | 42 | 53 | 最小化、还原和自画标题栏。第一轮把创建时就最小化也算进沉底，发现两行退步，补检查后改回。 |
| state | 54 | 61 | 181 | 改了无效命令、最大化后不激活地还原、最小化和最大化位置、还原标志。 |

先写 [hands.py](../../base/tests/hands.py) 和 Rust 的 zoom 测试。改前后者报 `left: None`、`right: Some((Normal, 32816, false))`。
回归脚本对批量挪动、助记键、指定的拖动和状态转换逐行断言。受工作区等影响的部分另查位置和还原标志，输出的分数仍然只认整行。实现取舍见 [ADR 0354](../adr/0354-hands.md)。

- `zn_closewindow` 落下时和 `zn_showmin` 相同，保留活动窗口，`zn_min` 让出前台。补丁 0515 分开两条路。
- `zn_own_caption` 中途只问矩形，松手摆一次，标志 204。打开整窗拖动后，`zn_own_caption_full` 中途摆用 80214，松手用 205。关着还没画虚框。
- `ba_ctl_drag` 的滑块跟踪、落点、结束分别是 h5、h4、h8。0137 是父窗口答槽色。复测得到
  `0210 h5:30c 0137 h5:42c 0137 0137 h5:54c 0137 0137 h4:54c 0137 0137 h8:0c 0137 pos=54`。
- `ba_hold_page`、`ba_hold_away` 这回都对上，移出再回来受计时影响。150、350、650、1050 毫秒各收 1、1、6、12 次（第二轮）。这四行和 ba_corner、ba_return_3 在原卷没有答案，没计分。

## 消息框的默认按钮

另跑 [w_msgbox.h](../../tools/nt-answers/w_msgbox.h) 里十个框，单独比按钮编号、样式、可见状态、找不到哪一个按钮、DM_GETDEFID、焦点和结束结果。补丁 0516 前只有 1/10，补丁后 64、32 位各 10/10。字体、图标、窗口样式等仍有不同，没合进上面的整行分数。
例如 `msgbox_enter` 按回车选第二个按钮，改前焦点在 2、默认编号却是 1，现在同为 2。`msgbox_ok` 的确定按钮编号从 1 改成 2，`msgbox_long` 点关闭从返回 2 改为 1。
32 位用原卷的 `--msgbox-child` 入口单跑，编整卷时原有 w_more.h:629 报长整数转 LONG 截断警告，那段没有执行。

## 差在哪里

- `zm_metrics` 在原卷有任务栏，这里没有。`zm_max` 的 WM_WINDOWPOSCHANGING 原卷给 W-8-8+8+56，这里给 W-8-8+8+8，最后都落在 W-8-8+8+8。不能把所有差异归给任务栏。
- `state_normal_11` 的 SW_FORCEMINIMIZE 在原卷取消息后是可见且最小化，这里仍隐藏。另有只剩一扇窗时的焦点、带主人的弹窗激活次序、子窗口重算边框次数和重画不同。`zm_dbl_top` 原卷双击上边框后高度 727，这里仍是 200。只有一个工作区的数据，没照抄高度。
- `ba_ctl_noneed` 同时禁用两头，原卷 both=8，这里 both=1，两边都成功，enabled 都从 0 回到 1。等确认 BOOL 的数值是否稳定。
- 新写[五份真机题](questions-for-windows.md)。四份自动题在底座 32、64 位输出相同，含 END 分别是 handsbatch 6 行、handsdlg 12 行、handsrect 9 行、handsstate 19 行。这里只记录现状。分开改同一扇窗的位置和大小，底座只留下大小。Tab 走 11 → 14 → 15 → 11，编辑框回车按 11，按钮上回车按 15。改写 WM_MOVING 后回车落在偏移 27,7，Esc 回原位。等真机验证这些结果。
- handssnap 只编了两种位数，等隔离桌面手动试 Win+方向键、最大化拖回、双击边框、滚动条移出移回和长按。没有改 Mac 偏好或加入猜测的贴靠规则。

## 复测

从仓库根用本线的 rt 和 night-tools 运行。每个程序单用一个新目录，退出时删掉。最后一行输出目录要还不存在。

```sh
(
  set -e
  export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
  mkdir -p "$CARGO_TARGET_DIR"
  export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 TMPDIR="$CARGO_TARGET_DIR"
  export KEAINIE_HOME=$(mktemp -d "$TMPDIR/hands.XXXXXX")
  trap 'rmdir "$KEAINIE_HOME"' EXIT
  bash night-tools/dll.sh user32
  bash night-tools/small.sh keydrag.c captionmore.c placement.c dailyplace.c
  python3 -I base/tests/hands.py target-cx/bin/keainie-base rt target-cx/hands-check
)
```

小题分批跑，32、64 位同分。原输出的末列是过关线。
```text
captionmore.c	15	15
keydrag.c	5	5
placement.c	24	24
dailyplace.c	11	4
```

另拿两种位数的程序顺序跑 probe_zoom2、probe_zorder，分别有 42/53、42/69 行一样。沙盒里报过「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」，没有测跨进程传句柄。
在 base 里沿用上述环境，两种架构分别代入 arch，顺次运行。相关单测合计 273 个通过，0 个失败，3 个原来标了忽略的手动计时没跑。
```sh
cargo fmt --all --check
for arch in x86_64 aarch64; do
  cargo clippy --offline -j 3 --all-targets --target "$arch-apple-darwin" -- -D warnings
  cargo test --offline -j 3 --target "$arch-apple-darwin" -p base-host -p base-nt --lib -- --test-threads=1 zoom:: window:: scroll:: params:: menu:: calls::drag:: calls::dpi:: calls::caption::
done
```
