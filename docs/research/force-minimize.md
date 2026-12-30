# 同线程强制最小化（B180）

依据微软 ShowWindow、WINDOWPLACEMENT 和 [Windows 2025 答卷](../../tools/nt-answers/window/windows-2025.tsv)。
[状态题](../../tools/nt-answers/w_state.h)的 state_normal_11、state_max_11 调用 ShowWindow(SW_FORCEMINIMIZE)，
当场没有消息。取消息时先失去焦点，再收到标志 8130 的 WM_WINDOWPOSCHANGING，最后 WM_SIZE 报最小化。
这时窗口仍有 WS_VISIBLE，还是活动窗口，焦点为空。从最大化来的保留 WPF_RESTORETOMAXIMIZED。
state_min_11、state_maxmin_11 已经最小化，两段都没有消息。

[另一份题](../../tools/nt-answers/w_zoom.h)的 zm_forcemin 旁边有窗口接手，而且主窗刚从隐藏还原。
返回时 WS_VISIBLE 已清，尚未最小化，收了失去激活、焦点的消息。它没有记录之后的状态。
原实现把同线程请求全按这一行处理，单窗程序取消息后窗口还藏着。

## 改动和边界

[窗口状态](../../base/crates/host/src/calls/zoom.rs)遇到已经隐藏或最小化的窗口就返回。活动顶层窗口找不到下一扇能激活的窗口时，
让[窗口线程](../../base/crates/host/src/calls.rs)取消息时按原来的最小化流程摆，标志和跨线程的强制最小化共用。
[队列](../../base/crates/nt/src/queue.rs)只存完整窗口句柄，销毁时撤回，出队放锁后复核归属、可见性和当前状态。
有窗口接手时仍沿用原来的当场处理。跨线程仍按原先的次序。

单窗返回时的样式、双窗取消息后的状态、以前有没有最小化过对结果的影响，原卷不能拆开验证。
[补问](questions-for-windows.md#self-a-012b180)分开看这些条件。底座的 32、64 位各 12 行逐字相同。
其中 Force/1_0_0 取消息后仍隐藏，Force/0_0_1 连调两次都答 24，只收到一次最小化的 WM_SIZE。未据此改双窗后续处理或另定重复调用规则。

## 同进程复测

在 7a3c454e4 和改后版本，使用同一份 rt，无头单屏，逐屏 DPI 感知第二版。分别单跑 probe_state(-1) 和 probe_zoom()。
逐行比，包括返回值、当场和取消息后的消息次序、位置、样式、焦点。两种位数分数相同。

| 原卷 | 改前 | 改后 |
| --- | ---: | ---: |
| state 全段 | 61/181 | 65/181 |
| 其中命令 11 | 1/7 | 5/7 |
| zm 全段 | 47/69 | 47/69 |

只有上述四行变化。state_hidmax_11、state_hidmin_11 已在前一步隐藏，活动窗口仍答 0，真机答 m。
前者还差工作区高度。新增的[回归断言](../../base/tests/hands.py)覆盖五行和 zm_forcemin。
另复跑改前的 probe_layout，两种位数各 26/28，layout_parent 和 layout_parent_desktop 已对上。
layout_parent_popup 多两条 WM_ACTIVATEAPP，layout_parent_moved 少三条 WM_GETICON，本轮未改。

沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。未测跨进程、真实窗口、程序坞动画。
在有 rt 的 Mac 仓库根可单跑两种位数的原卷。脚本只执行上述两段，各用新家。

~~~bash
set -eu
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_RT="$PWD/rt"
mkdir -p "$CARGO_TARGET_DIR"
export TMPDIR="$CARGO_TARGET_DIR"
(cd base && cargo build -j 3 --target x86_64-apple-darwin -p base-host)
python3 -I -B - <<'PY'
from pathlib import Path
import os, shutil, subprocess, tempfile
target = Path("target-cx").resolve()
build = target / "x86_64-apple-darwin/debug"
nt = Path("rt/lib/wine/x86_64-windows/ntdll.dll").resolve()
answers = set(Path("tools/nt-answers/window/windows-2025.tsv").read_text().splitlines())
with tempfile.TemporaryDirectory(dir=target) as tmp:
    d = Path(tmp)
    shutil.copy(build / "keainie-base", d)
    (d / "libbase_host.dylib").symlink_to(build / "libbase_host.dylib")
    newest = max(build.glob("build/base-host/*/out/winemac.so"), key=lambda f: f.stat().st_mtime)
    for lib in newest.parent.glob("*.so"):
        (d / lib.name).symlink_to(lib)
    source = d / "part.c"
    source.write_text('''#include <windows.h>
#include <stdio.h>
#include <stdarg.h>
#include "w_state.h"
#include "w_zoom.h"
int main(int argc, char **argv) {
    if (argc != 2 || !SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)) return 1;
    if (!strcmp(argv[1], "state")) probe_state(-1); else probe_zoom();
    return 0;
}''')
    for arch in ("x86_64", "i686"):
        exe = d / (arch + ".exe")
        subprocess.run([arch + "-w64-mingw32-gcc", "-O1", "-Itools/nt-answers", source,
                        "-o", exe, "-luser32", "-lgdi32"], check=True)
        for part in ("state", "zoom"):
            with tempfile.TemporaryDirectory(dir=d) as home:
                env = dict(os.environ, KEAINIE_HOME=home, KEAINIE_BASE_HOME=home+"/base", TMPDIR=home)
                rows = subprocess.check_output([d/"keainie-base", "--ntdll-start", nt, exe, part],
                                               env=env, cwd=home, text=True, timeout=55).splitlines()
                print(arch, part, sum(row in answers for row in rows), len(rows))
                keys = ["state_"+s+"_11" for s in ("new", "normal", "max", "min", "maxmin")] if part == "state" else ["zm_forcemin"]
                for key in keys:
                    assert any(row.startswith("Window/"+key+"\t") and row in answers for row in rows), key
PY
~~~
