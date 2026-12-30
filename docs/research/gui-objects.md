# 本进程的 GDI 和 USER 对象数（B209）

微软 [GetGuiResources](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-getguiresources)
分别问一个进程的 GDI、USER 对象现在有多少，最多同时有过多少。对象种类见
[GDI Objects](https://learn.microsoft.com/windows/win32/sysinfo/gdi-objects) 和
[User Objects](https://learn.microsoft.com/windows/win32/sysinfo/user-objects)。
[真 Windows 2025](../../tools/nt-answers/window/windows-2025.tsv) 的 Window/od_misc 在窗口、系统菜单和自建菜单都在时答 res=1，表示 USER 数大于零。
这一行没有给具体个数。[先前的动画光标题](cursor-frames.md)和[窗口并发题](stressui.md)都遇到过借来的 user32 固定答错 120，没法从程序里判断回收。

## 怎么数

- [补丁 0554](../../base/wine-patches/0554-user32-gui-objects.patch) 认本进程伪句柄。真句柄用
  [GetProcessId](https://learn.microsoft.com/windows/win32/api/processthreadsapi/nf-processthreadsapi-getprocessid) 查，进程号必须一致。
  和 0553 一样借 NtUserCallOneParam 传一个数，子号 0x4b4e0003 只和[宿主](../../base/crates/host/src/calls.rs)约定。
  两种位数的 DWORD 均用 0、1 问当前，2、4 问峰值。GR_GLOBAL、别的进程和其他标志仍报未实现。
- [GDI 表](../../base/crates/host/src/gdi.rs)只在给进程分配句柄时加一。库存和系统颜色画刷、画笔另走系统的入口，
  见 [GetStockObject](https://learn.microsoft.com/windows/win32/api/wingdi/nf-wingdi-getstockobject)、
  [GetSysColorBrush](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-getsyscolorbrush)。
  删除时从表里拿走就扣掉。清像素和再次使用格子都不再扣。0596 留在空格里的旧代号也不算。
- [USER 计数](../../base/crates/nt/src/gui.rs)跟进程走。窗口、菜单、快捷键表、图标、光标、窗口位置批次和 HHOOK 共用。
  例如窗口和菜单同时在，关窗后才开始一批挪动，三个种类各自的峰值都是 1，进程的峰值只有 2。
  在各表原来的锁里用一次原子操作一起记当前和峰值，查数不拿表锁。动画的同一帧按分出的句柄计一次，分到一半失败照常收回。
  [DestroyAcceleratorTable](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-destroyacceleratortable)
  以前先查整张表再放锁，第二次拿锁清格子。现在在同一次加锁中核对类型、代数、释放并扣数，免得删掉同格新菜单。

## 底座实测

从 888197b09 起。无头、单屏、同一进程。[guiobjects.c](../../tools/nt-answers/guiobjects.c) 的 peak 在两次查询之间同时建 64 支笔和 64 个菜单，全部删完才问峰值。
tree 从三级菜单摘下孙菜单，再销毁根和最后一份。thread 让工作线程持有画刷和菜单，主线程用事件交班，按本进程伪句柄和有限查询权的真句柄各查一次。
64 位与 32 位的输出相同。每对先旧后新，peak 的 1 表示达到起点加 64，thread 的 1 是实际增量。

~~~text
Gui/peak	ok=1 gdi=0 user=0 freed=1
Gui/peak	ok=1 gdi=1 user=1 freed=1
Gui/tree	ok=1 full=0 detached=0 left=0
Gui/tree	ok=1 full=3 detached=1 left=0
Gui/thread	ok=1 gdi=0 user=0 real=1 freed=1
Gui/thread	ok=1 gdi=1 user=1 real=1 freed=1
Ani/gdi ?/120 done=32 ?/120 done=32 ?/120
Ani/gdi 3 done=32 3 done=32 3
~~~

[跳帧光标](../../tools/nt-answers/cursoredges.c)只用第二帧，热身后连做两批。三次计数一致，只能说明两批间没有净增长。
另逐项建删笔、画刷、区域、位图、内存 DC、字体、普通菜单、弹出菜单、快捷键表、隐藏窗口、图标、光标、窗口位置批次和本线程消息钩子。
14 项旧版全程零，新版各增一，释放后都回到原数。库存画刷、系统颜色画刷和线程插入符在本题均无增量。
底座给插入符存状态，没给它分 USER 句柄。无障碍事件订阅、DDE、桌面和窗口站没有计入。
内部的动画帧、共享图和绘制时暂用的对象按底座实际分配计，不能据此推断 Windows 的绝对数。

[清单](../../tools/nt-answers/small.txt)只收 check 三行[文档预期](../../tools/nt-answers/guiobjects.expected.txt)，两种位数各连跑三次逐字相同。
错误码、首次计数和逐个对象的增量留在[真机补问](questions-for-windows.md#self-a-058b209)。没有新题的真机答卷。
沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」，没测真实跨进程和实屏。

## 复验

在现有 wine/src 上从未改过的 resource.c 以 patch -F0 重放，和编译用的文件逐字相同。用 make -j3 重建两种位数的 user32。
旧题两位数各对上 chromium/sysmenu 33、ownpicture 7、guithread 9。随目录的 gdi32 少了
[0596](../../base/wine-patches/0596-gdi32-deleted-type.patch)，dcmem 各对 65/71，六行都是删除后的类型。
暂用已有 0596 重编，两份逐字相同于各自真机卷，均 71/71，guiobjects check 各再过一遍。复验后还原 gdi32 的源码、目标文件和库共七件，逐个 cmp。

以下留给沙盒外有 wine、rt 和 night-tools 的 Mac 验收副本。先重建含 0596 的库。两种位数分开编题，复核本进程查询，不能由此推断跨进程结果。
Windows 问题和命令见[补问](questions-for-windows.md#self-a-058b209)。

~~~bash
set -euo pipefail
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_LANG=en-US KEAINIE_BASE_RT="$PWD/rt"
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH KEAINIE_BASE_PASTEBOARD
mkdir -p "$CARGO_TARGET_DIR"
d=$(mktemp -d "$CARGO_TARGET_DIR/gui-objects.XXXXXXXX")
export KEAINIE_HOME="$d/home" TMPDIR="$d"
mkdir "$KEAINIE_HOME"
trap 'rm -rf "${d:?}"' EXIT
bash night-tools/dll.sh user32 gdi32
(cd base && cargo build --offline --locked -j 3 --target x86_64-apple-darwin -p base-host --lib --bin keainie-base)
b="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
so=$(find "$b/build" -name winemac.so -print -quit)
test -n "$so"
cp "$b/keainie-base" "$b/libbase_host.dylib" "${so%/*}"/*.so "$d/"
run_probe() {
    (cd "$KEAINIE_HOME" && timeout --foreground 45 "$d/keainie-base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$d/$1.exe" "${@:2}") | tr -d '\r'
}
for a in x86_64 i686; do
    for t in guiobjects cursoredges; do
        "$a-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static "tools/nt-answers/$t.c" -luser32 -lgdi32 -lcomctl32 -o "$d/$a-$t.exe"
    done
    run_probe "$a-guiobjects" check > "$d/$a.check"
    cmp tools/nt-answers/guiobjects.expected.txt "$d/$a.check"
    run_probe "$a-guiobjects"
    run_probe "$a-cursoredges" --skip
done
SMALL_JOBS=1 SMALL_COUNT=1 bash tools/nt-answers/small.sh "$d/keainie-base" "$PWD/rt" "$d/check" guiobjects.c guithread.c dcmem.c ownpicture.c chromium/sysmenu.c
~~~

上面命令通过 bash -n、ShellCheck，未整体执行。实测在目录内按前述方式分别编库、跑题、比对。
根与底座格式通过。底座 x86_64、aarch64 均通过全目标 Clippy 禁警告。两架构各过 base-nt 的 gui、cursor、window、hook、menu 130 项，
base-host 的 gdi、paint、hook、track、menu 相关 109 项，略三项手动计时。两架构各过 gdi 9、missing_window_calls 5、window_calls 6。
只编在 x86_64 的 windows 过 62，略 stage_*、placement_cost 和 idle_window。
