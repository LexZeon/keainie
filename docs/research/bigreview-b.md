# 窗口和消息复查（B230）

在 `5f013922..4e95435ee` 按提交说明选任务。重点查回调和锁的先后、少发多发、取消息耗时、行为依据。
下表中的 self-a 只写末三位。共六个专题、26 个 self-a，区间内没有 self-a-021。另筛四个 salvage-a 与窗口的交界。
起点的提交本身是临时文件清理。没有把别的线的 firsthour4、sysmsg、fixtree 算进来。

## 看过哪些

| 任务和提交 | 查到哪一层 | 依据与边界 |
|---|---|---|
| hands 72bb4d7de，012 e86822a74，015 8fdb05814，019 0b0a8c94f，020 b0c71f609 | 激活和最小化、位置回写、批量句柄满表、去标题栏后是否再算边框，0515/0516 | [操作记录](hands.md)、Window/zn_min_place、out_bits、Restyle/nocaption_pump。表满的 1158 说明底座自己的资源耗尽。普通窗口越界落点仍等 minpos 的 --normal |
| hangs c4708a658，005 35245d491 | 收信、超时、答复、挂起窗口关闭、父子两遍销毁和 0517 | [ADR 0355](../adr/0355-hangs.md)、Window/destroy_tree。用户主动要求的同步发送保留原等待。查到同线程也会遇到旧的孩子名单 |
| msgspeed fa8c557ed，002 54a4d490f，006 1dcc310e9，018 715cbeed1 | 同线程窗口过程、单队列、建窗参数、来信优先标记、计时器编号和最早期限 | [原计时](msgspeed.md)、Events/when、Window/timer_*。查到撤计时器后旧的等待期限未作废 |
| 007 240c5f5dd，010 d1c418420，023 072fdafdf，027 4307dfc5e | GetQueueStatus、MsgWait、输入计数、筛消息号是否误清变化或抢走重画 | [七组唤醒](queue-wake.md)、[重画过滤](message-range.md)、Window/seam_peek_*、input_order_filtered |
| 008 61afa7a95，013 0b35d7171，014 f77ebe407，022 3ba7a5a15 | 父窗查找、写 MSG 前后两次取信、过滤生成的计时器、键盘钩子重入 | [父窗](child-filter.md)、[计时器](timer-pick.md)、[键盘钩子](key-again.md)。复现按键与字符错删、重复沿同一父链查找 |
| keys dcecf446a，016 428ff7690 | 六种键面、扩展回车、Alt 数字、异步换表，0525 的 A 版建窗标题 | [键面](keys.md)、[标题](ansi-title.md) 的 tail_create、tail_convert。未操作实际输入源 |
| cursor 4664e9d14，001 16849efb3 | ANI 未播放帧的位图回收、图标复制、插入符停闪、光标更新 | [跳帧](cursor-frames.md)、LoadImageW、WM_GETICON。未观察实屏动画 |
| multi fac8ea6da，003 8b550dd34，011 7a3c454e4，017 cc9a511a7 | 恢复时重读、枚举裁剪、忽略宽高、嵌套询问的作用范围 | [多屏](multi.md)、[选屏矩形](windowpos-dpi.md)、Window/layout_defer_no_size。实屏唤醒和询问中再改尺寸留外验 |
| 004 f042a27cd，009 6a7d0bb00，025 a191ffe85 | 0523/0524 的编辑框销毁和重开、MDI 客户区按程序位数写 LONG | [销毁通知](labelgone.md)、[重入](label-again.md)、[控件字节](mdi-long.md)。在本地副本补齐 0524，重编两版控件，另补 0587 |
| 024 820b16322，026 768d1d271 | 菜单边界算术、滚动露出部分和下一层命中 | Window/menutall_*、popup_click_outside、[窗外松开](menu-hit.md) |
| salvage-a-1～4 4eb88b169、78293cdcd、5edf9399a、159a3e543 | 对照旧 self-d 的文件表，交界查第三批 CS_OWNDC 的窗口存续期 | 收回清单、Private Display Device Contexts。未扩到其余绘图实现 |

## 改了哪些

| 可重现的题 | 改前实见 | 处理和复验 |
|---|---|---|
| [packetfocus.c](../../tools/nt-answers/packetfocus.c) 先看 VK_PACKET，翻译后焦点从父窗 P 转到子窗 C，按 P 取 | 先写入子窗 WM_KEYDOWN，再删父窗 WM_CHAR。两种位数都是 `C:100,e7 C:100,e7 C:101,e7` | [队列](../../base/crates/nt/src/queue.rs)改投时使旧窗的只看记录失效。两种位数都是 `P:102,4e2d C:100,e7 C:101,e7`。单测要求两遍同一条、各一次，不锁定跨窗次序 |
| [队列单测](../../base/crates/nt/src/queue.rs) removing_mouse_before_child_packet_keeps_the_post_after_it。父窗鼠标先入队，只看并翻译子窗的 VK_PACKET，再向父窗投递 0x8371 | 第一次写给程序的是鼠标移动 512。只认父窗重筛时跳过了子窗的字符，移走 33649，鼠标还在。只清旧焦点记录也复现 | 第一次认定是输入，第二次就在输入中找同窗同号的第一条。两遍不放锁，这条一定还是原来的。复测取到 512，按下、字符、投递都还在。同步改了 [paint_order.rs](../../base/crates/nt/src/window/paint_order.rs) 的调用 |
| [destroybranch.c](../../tools/nt-answers/destroybranch.c) 在第一个孩子的 WM_DESTROY 中让它接收兄弟为子窗 | 新子树和旧名单各发一次，`destroy=2 nc=1 alive=0`。移给另一顶层窗时 `destroy=1 nc=0 alive=1` | [宿主](../../base/crates/host/src/calls.rs)第一遍同 Act::DestroyChild 核对当前父窗，再放锁通知。两种位数分别变为 `1/1/0` 和 `0/0/1`。到 WM_NCDESTROY 才改挂的第三组保持原样 |
| [timerwake.c](../../tools/nt-answers/timerwake.c) 第一只到点，问过状态，设第二只 300 毫秒，另一线程 60 毫秒后撤第一只并留到主线程等完 | 只在超时重查时拿到第二只，两种位数均 `kill=1 wait=0 ms=1500 id=2`。让撤销线程直接退出会掩盖问题 | 跨线程成功撤销窗口计时器后放开队列锁，通知等待线程重算。最终发布版 64、32 位分别为 297、313 毫秒，调试版复测各为 297 毫秒。固定时钟单测改前唤醒代数 0 → 0，改后变化，下一期限 300000 |
| [treeend.c](../../tools/nt-answers/treeend.c) 树控件编辑 old 为 new，用 TVM_ENDEDITLABELNOW 取消 | 结束时隐藏编辑框，失焦再次提交。普通版和第 6 版、32/64 位都是 `begin=1 end=2 text=1 gone=1 label=new`。确认、通知中移焦点也各发两次 | [0587](../../base/wine-patches/0587-comctl32-tree-end-edit.patch) 把原来只包住键盘与失焦入口的保护移至共同的结束函数，通知后核对树再还原。四份取消现在都是 `begin=1 end=1 text=0 gone=1 label=old`，六种操作各一次结束。 |
| [message_range.rs](../../base/crates/nt/tests/message_range.rs) 指定父窗，64 条输入或计时器轮流属于另两扇窗 | 查空每次问父链 64 遍。014 只给投递省了重复查询 | 保留投递原来的排除表。给输入和计时器各用一次查找内的 16 格。64 → 2 次。算期限也记住命中的子窗，仍选最早。换父窗、同格不同代、下一次筛选重新查 |

微软 [PeekMessageW](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-peekmessagew) 的 PM_REMOVE 应移走交给调用者的那条。
[TranslateMessage](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-translatemessage) 产生单独的投递。
参照 [PK/peeked](../../tools/nt-answers/chromium/packet.windows-2025.txt) 和 [Window/accel_typeahead](../../tools/nt-answers/window/windows-2025.tsv)。
旧的只看记录起点就有，008 使父窗也能收改投的键，复现了这对消息在父窗过滤下的冲突。
[WM_DESTROY](https://learn.microsoft.com/windows/win32/winmsg/wm-destroy) 通知正在销毁的窗口及其孩子，
[SetParent](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-setparent) 改变父子关系。起点已有同线程按旧名单递归。
计时器漏唤醒也在起点已有，依据 Window/timer_other_thread、timer_kill_pending 和
[MsgWaitForMultipleObjectsEx](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-msgwaitformultipleobjectsex)。
没动已生成的 WM_TIMER，也没把唤醒当成一条新消息。

微软 [TVM_ENDEDITLABELNOW](https://learn.microsoft.com/windows/win32/controls/tvm-endeditlabelnow) 要求取消时放弃更改，
[TVN_ENDLABELEDIT](https://learn.microsoft.com/windows/win32/controls/tvn-endlabeledit) 取消时传空指针。
ansiold 的 Mdi 只记有无结束，不能证明次数。新题在含 0523、0524 的版本上先复现，再加 0587。没有把旧的失焦路径归因于 0523。

### 取消息计时

先量原生 aarch64 发布版的 Rust 队列和窗口表。指定父窗，另一扇无关顶层窗积着相同数量的到点计时器或 WM_INPUT。
起点还不按子孙收，故只比三版答案相同的查空。每组按起点、审前、审后运行，再倒序，合计六轮。每轮七批去掉第一批。
每个数字取 36 个批均值的中位数，单位纳秒。每批取 100000 除以条数的整数部分，零条按一条算。
起点只移入 parent_filter_cost，去掉当时 due_for_message 尚不收的窗口表参数。各版独立编译。最初复用过旧产物的一次作废。

- 1024 条，按父窗只看计时器 1589.35 → 15275.77 → 1024.49，算期限 205.32 → 15231.10 → 811.42，查输入 1604.60 → 15541.67 → 2229.81。
- 64 条，同序分别为 107.67 → 966.74 → 76.90、14.15 → 968.82 → 64.81、106.88 → 995.38 → 161.03。
- 1 条无关，审前到审后分别为 19.41 → 20.29、17.20 → 16.87、20.59 → 21.55。两项多了约 0.9 纳秒。
- 不限窗口、队头直接命中，first_match_cost 每批 100000 次。审前到审后，投递 7.79 → 7.73、输入 11.21 → 11.62、取计时器 7.43 → 8.47、算期限 3.69 → 2.80。
  早先用 16 个二元组的版本投递 7.85 → 10.44、输入 11.27 → 13.48，未采用。最终把句柄与是否命中分开存。
- remove_input_cost 每批 100000 次按键入队、只看再按 PM_REMOVE 取走，26.71 → 24.83。审前的 remove_seen 少最后一个来源参数，计时题也对应去掉。
- 原有 message_range_cost 测空队列按键盘范围查空，四批去首批，六轮合计 18 批的中位数 4.94 → 4.83。
  不限窗口对 1024 个到点计时器只查键盘，起点到审前 1268.69 → 5.58，审后 5.15。

同一格反复撞号时仍会多问窗口表。没有加队列常驻字段。上面不含系统调用、焦点改投、实际绘图和消息回调。
算期限和查输入仍慢于不认子窗的起点，队头取单个计时器也比审前多约 1 纳秒。

再用 x86_64 发布宿主跑两种位数的程序，交替先后顺序。原有 [parentpeek.c](../../tools/base-bench/parentpeek.c)
在一扇无关窗积 4096 条投递，按父窗查空。曾让投递也用新表，64 位 4441.65 → 4993.75、32 位 4547.90 → 5210.40，故退回投递原实现。
复测六轮，每轮四批去首批，18 批的中位数分别 4575.00 → 4366.65、4604.15 → 4606.25。换八扇无关窗为 4322.90 → 4456.25、4570.85 → 4472.90。

[新计时题](../../tools/base-bench/parenttimer.c) 在另一扇窗设 10 毫秒计时器，等 40 毫秒并核对状态，再按父窗查空。
先试四轮时，连空队列的两个位数都一快一慢。最终版交替跑八轮，每轮七批去首批，取 48 批中位数。以下均为审前 → 审后，单位纳秒。
每批 1024 只查 80 次、64 只查 1000 次、1 只或空队列查 10000 次。

- 1024 只，64 位 27795.62 → 1388.75，32 位 28011.88 → 1491.88。改查键盘为 302.50 → 305.00、396.88 → 390.62。
- 64 只，64 位 2033.60 → 416.00，32 位 2112.70 → 488.40。只有一只为 327.20 → 335.41、417.00 → 420.91。
- 空队列，64 位 104.11 → 110.00，32 位 186.12 → 183.41。只有重复查同一父链时两种位数都明显省时。

## 放心哪些

| 核对项 | 有什么把握 | 还不能说明什么 |
|---|---|---|
| 锁和超时 | run_events_until、handle 在拿到事件、标记开始后放队列锁再调过程，结束时重新上锁。hold_on 与 start 同步，已开始并借有指针的不能超时归还。hung_child_does_not_hold_parent、hung_close_tracks_one_pause、foreign_window_reply 通过 | 未证所有交错都安全。用户过程本身不返回，仍可能阻塞同线程窗口。半包和截止只在进程内的流对上验 |
| 两遍销毁 | [hangtree.c](../../tools/nt-answers/hangtree.c) 的 idle、before、inside，32/64 位六次均为 `trace=DRdnN peek=11 end=00`。前两组父窗 0 毫秒，inside 分别 5016、5000 毫秒 | 未验跨进程和祖孙三条不同线程。改挂发生在 82 回调里时，底座仍收走已经收到 2 的兄弟。缺真机答案，保留原第二遍 |
| 筛选、唤醒、重画 | 按[原方法](message-range.md)只选 Window 队列和筛选 16 行、timer 16 行、last_filter 7 行，两种位数各 39/39。timerpick 七组、childfilter 三组、keyagain 六组去回车后两种位数一致 | 后三份是底座交叉核对。单给 QS_TIMER 的语义和换焦点后的跨窗次序还需真机 |
| DPI、菜单、样式 | 同窗与另一窗嵌套询问、跨屏恢复、负坐标屏、滚动窗外选择、已最小化的极端移动都过了对应单测。x86_64 的去标题栏、私有 DC、动画光标两项也过 | 未操作物理显示器和真实输入源。普通窗口右下边超出 LONG 和在 DPI 询问中直接改本窗大小仍见 [015](questions-for-windows.md#self-a-015b180)、[017](questions-for-windows.md#self-a-017b187) |
| Unicode 与键盘钩子 | [packet.c](../../tools/nt-answers/chromium/packet.c) 去回车后对各自的 [64 位原卷](../../tools/nt-answers/chromium/packet.windows-2025.txt)、[32 位原卷](../../tools/nt-answers/small32/packet.windows-2025.txt)，各 38 行相同。另对 Window/input_window 到 input_order_filtered 22 行、hook_window 和 hook_keyboard 三种 4 行，均相同。KeyAgain/quit 两边都是 `calls=1 post=0 inner=- seen=Q left=Q up=1` | 32 位题把有符号 LPARAM 转为 64 位打印，不能直接拿两份输出互比。未测物理键盘和其他输入源 |
| 公共控件 | 0587 前后 [labelgone](../../tools/nt-answers/labelgone.c) 和 [labelagain](../../tools/nt-answers/labelagain.c) 各四份逐字节相同，每份 48 和 16 组。ansiold 两种位数各对上 295/315 行，达到 [small.txt](../../tools/nt-answers/small.txt) 下限。另 18 行 Quiet、2 行 Mdi 属[已知两类差异](../../tools/nt-answers/ansiold/known)，32 位 Mdi 的两行名称与 64 位不全相同 | 原 rt 的 64 位 labelgone 退出 1、列表重开是 110。换入匹配的控件后是 111，第二次结束也收到。未覆盖所有通知中删项、调序的组合 |

### 构建和复测

本地配套的 rt 公共控件 DLL 是 12 月 27 日的。对工作区 wine/src 逆向试贴核对 0522、0523 已在，0524 未在。
只在 target-cx 副本上补 0524。用本地 Wine 的 Makefile 把控件四个变动源文件的目标文件和两版 DLL 输出改到临时目录，
其余使用已有资源和导入库，make -j3 编 32/64 位。用同一份 rt 副本先后换入补丁前后的 DLL。0587 重放后与实编源码 cmp 一致。
没有改原 rt 和 wine/src。git apply --check 也通过，Git 对 wine/src/.gitattributes 第一行的宏位置发出提示。夜间重放用的是 patch。下面是配有完整夜间工具的工作树从头复测的方式，不用这次的临时路径。

在隔离的开发工作树、已备好 rt 和夜间编译工具时，从根目录运行下面的 bash。
重打 DLL 这一步会替换该工作树的运行时副本。对照时把计时题移到审前树，按上文适配 remove_seen 的参数。

~~~bash
set -e
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export CARGO_TARGET_DIR="$PWD/target-cx" KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_LANG=en-US
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH KEAINIE_BASE_STAGE
mkdir -p "$CARGO_TARGET_DIR"
d=$(mktemp -d "$CARGO_TARGET_DIR/bigreview-b.XXXXXX")
trap 'rm -rf "${d:?}"' EXIT
mkdir "$d/home"
export TMPDIR="$d" KEAINIE_HOME="$d/home"
(cd base && cargo test --locked -j 3 -p base-nt --target aarch64-apple-darwin --lib -- removing_mouse_before_child_packet moving_focus_after_packet repeated_input_and_timers --test-threads=1)
(cd base && cargo test --locked -j 3 -p base-nt --target aarch64-apple-darwin --release --test message_range -- --ignored --nocapture --test-threads=1)
(cd base && cargo build --locked -j 3 -p base-host --target x86_64-apple-darwin --release --lib --bin keainie-base)
b="$CARGO_TARGET_DIR/x86_64-apple-darwin/release"
out=$(find "$b/build" -name winemac.so -exec ls -t {} + | head -1)
test -n "$out"
cp "$b/keainie-base" "$b/libbase_host.dylib" "${out%/*}"/*.so "$d/"
bash night-tools/dll.sh comctl32 comctl32_v6
run_probe() (
    cd "$KEAINIE_HOME"
    "$d/keainie-base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$d/$1.exe" "${@:2}"
)
for a in x86_64 i686; do
    cc="$a-w64-mingw32-gcc"
    for t in packetfocus timerwake destroybranch timerpick childfilter keyagain hangtree; do
        "$cc" -std=c11 -Wall -Wextra -Werror -O1 -static "tools/nt-answers/$t.c" -luser32 -o "$d/$t.exe"
        if [ "$t" = hangtree ]; then
            for m in idle before inside; do run_probe "$t" "$m"; done
        else
            run_probe "$t"
        fi
    done
    "$cc" -O1 -static tools/nt-answers/ansiold.c -lcomctl32 -lgdi32 -o "$d/ansiold.exe"
    run_probe ansiold > "$d/ansiold.raw"
    tr -d '\r' < "$d/ansiold.raw" > "$d/ansiold.txt"
    want=tools/nt-answers/ansiold/windows-2025.tsv
    if [ "$a" = i686 ]; then want=tools/nt-answers/small32/ansiold.windows-2025.txt; fi
    LC_ALL=C comm -12 <(LC_ALL=C sort "$want") <(LC_ALL=C sort "$d/ansiold.txt") | grep -c .
    "$cc" -O1 -static tools/nt-answers/chromium/packet.c -luser32 -o "$d/packet.exe"
    run_probe packet > "$d/packet.raw"
    want=tools/nt-answers/chromium/packet.windows-2025.txt
    if [ "$a" = i686 ]; then want=tools/nt-answers/small32/packet.windows-2025.txt; fi
    diff -u "$want" <(tr -d '\r' < "$d/packet.raw")
    "$a-w64-mingw32-windres" tools/nt-answers/labelgone.rc -O coff -o "$d/label.o"
    for t in treeend labelgone labelagain; do
        "$cc" -O1 -static "tools/nt-answers/$t.c" -lcomctl32 -o "$d/$t.exe"
        run_probe "$t"
        "$cc" -O1 -static "tools/nt-answers/$t.c" "$d/label.o" -lcomctl32 -o "$d/$t-6.exe"
        run_probe "$t-6"
    done
    "$cc" -std=c11 -Wall -Wextra -Werror -O1 -static tools/base-bench/parenttimer.c -luser32 -o "$d/parenttimer.exe"
    run_probe parenttimer
    "$cc" -std=c11 -Wall -Wextra -Werror -O1 -static tools/base-bench/parentpeek.c -luser32 -o "$d/parentpeek.exe"
    run_probe parentpeek
done
for f in msgall.c taskpaint.c events.c farchild.c; do
    bash tools/nt-answers/small.sh "$d/keainie-base" "$KEAINIE_BASE_RT" "$d/small" "$f"
done
~~~

非计时检查在底座工作区按架构顺序跑。均使用无头单屏与独立临时家。根和底座 `cargo fmt --all --check` 通过。
底座 `cargo clippy -j 3 --all-targets --target "$arch-apple-darwin" -- -D warnings` 在 arch 为 x86_64、aarch64 时均通过。
两架构 NT 各 300 过，far_child_cost 是原有手动计时，未选跑。宿主 x86_64 43、aarch64 41 过。
两边 keyboard_layouts 和 window_calls 各 5、6 过。x86_64 另过 windows 24、gdi 2。
没有把流对测试算成跨进程验证。每次 Windows 小题启动时都见下列提示。

~~~text
底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)
~~~
