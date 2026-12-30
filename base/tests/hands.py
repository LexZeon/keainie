# SPDX-License-Identifier: LGPL-2.1-or-later
"""从仓库根运行 python3 -I base/tests/hands.py <底座> <运行时> <尚不存在的输出目录>。"""
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile

# 真 Windows 2025 的 window.c 在这些题之前声明了逐屏感知。只跑同进程的几段，
# 不调用整卷入口（还有剪贴板等题）。消息先后也算，不能把一行拆开排序。
SOURCE = r'''
#define main unused_window_main
#include "window.c"
#undef main
int main(int argc, char **argv)
{
    if (argc != 2) return 1;
    if (!strcmp(argv[1], "buttons")) return msgbox_child();
    if (!SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)) return 1;
    if (!strcmp(argv[1], "state")) probe_state(-1);
    else if (!strcmp(argv[1], "bars")) probe_bars();
    else if (!strcmp(argv[1], "windows")) {
        probe_layout();
        probe_zoom();
        probe_zoom2();
        probe_barchar();
    } else return 1;
    return 0;
}
'''
ANSWERS = Path(__file__).resolve().parents[2] / "tools/nt-answers"


def read_rows(path):
    rows = {}
    for line in path.read_text().splitlines():
        key, sep, data = line.partition("\t")
        if sep and key.startswith("Window/"):
            rows[key[7:]] = data
    return rows


def check(paths):
    expected = read_rows(ANSWERS / "window/windows-2025.tsv")
    got = {}
    for path in paths:
        got.update(read_rows(path))
    required = {key for key in expected if key.startswith(("layout_defer_", "barchar_", "ba_drag"))}
    # state_normal_11、state_max_11 不在这里：那时前台在别的程序，单跑时前台是自己。两种都另有题（forcebehind.c、forcemin.c）
    required.update("""
        state_close_window state_open_icon state_normal_12 state_min_12
        state_new_11 state_min_11 state_maxmin_11 zm_forcemin
        zn_create_min zn_create_min_hidden zn_min_place zn_min_place_rect state_place_min_again state_place_min_tomax
        zn_closewindow zn_openicon zn_min zn_min_restore zn_minnoactive zn_minnoactive_restore
        zn_under_min zn_under_min_restore zn_alone_min zn_alone_restore zn_owner_min
        zm_drag_caption zm_drag_corner zm_drag_escape zn_grip zn_grip_full zn_grip_topleft_full
        zn_own_caption zn_own_caption_full zn_own_syscommand_full
        zm_max_normal zm_min_restore zm_placement_normal zm_then_restore
        ba_ctl_right ba_ctl_page ba_ctl_drag ba_ctl_tabstop ba_ctl_v_up ba_hold_page
    """.split())
    failed = []
    for key in sorted(required):
        if got.get(key) != expected[key]:
            failed.append(key)
    # 系统任务栏高度、是否排队重画各机不同。另比状态、还原标志和实际大小。
    def fields(line, names):
        return [word for word in line.split(" is=")[-1].split() if word.split("=")[0] in names]

    for key in ("state_max_1", "state_max_4", "state_max_10", "state_hidmax_4",
                "state_maxmin_1", "state_place_tomax_normal", "state_place_max_point",
                "state_place_min_tomax_back", "state_info_track"):
        names = {"place", "min", "max"}
        if key not in ("state_place_max_point", "state_place_min_tomax_back"):
            names.update(("at", "client"))
        if fields(got.get(key, ""), names) != fields(expected[key], names):
            failed.append(key)
    for group in ("layout_defer", "barchar", "ba", "zm", "zn", "state"):
        keys = [key for key in expected if key.startswith(group + "_")]
        print(group, sum(got.get(key) == expected[key] for key in keys), "/", len(keys))
    # w_msgbox.h 在设置 DPI 前另跑。字体和图标会改整行，单比按钮、默认 ID、焦点、关闭时的返回值。
    def buttons(line):
        return re.findall(r"\b(?:def|focus|result|nobutton)=\w+|\bButton:\d+:\w+:\d+", line)

    boxes = [key for key in expected if key.startswith("msgbox_") and " result=" in expected[key]]
    wrong = [key for key in boxes if buttons(got.get(key, "")) != buttons(expected[key])]
    print("msgbox_buttons", len(boxes) - len(wrong), "/", len(boxes))
    failed.extend(wrong)
    if got.get("msgbox_done") != expected["msgbox_done"]:
        failed.append("msgbox_done")
    if failed:
        sys.exit("没对上 " + " ".join(failed))


def run(base, runtime, out):
    out.mkdir(parents=True, exist_ok=False)
    env = dict(os.environ, KEAINIE_BASE_HEADLESS="1", KEAINIE_BASE_ONE_DISPLAY="1",
               KEAINIE_BASE_LANG="en-US", KEAINIE_BASE_RT=str(runtime), TMPDIR=str(out))
    env.pop("KEAINIE_BASE_HOME", None)
    env.pop("KEAINIE_BASE_BATCH", None)
    source = out / "hands.c"
    exe = out / "hands.exe"
    source.write_text(SOURCE)
    subprocess.run(["x86_64-w64-mingw32-gcc", "-O1", "-I", ANSWERS, source, "-o", exe,
                    "-luser32", "-lgdi32", "-ladvapi32", "-lcomctl32"], check=True, env=env)
    for part in ("state", "windows", "bars", "buttons"):
        with tempfile.TemporaryDirectory(dir=out) as home, (out / (part + ".tsv")).open("wb") as stdout:
            subprocess.run([base, "--ntdll-start", runtime / "lib/wine/x86_64-windows/ntdll.dll", exe, part],
                           env=dict(env, KEAINIE_HOME=home), cwd=home, timeout=55, check=True,
                           stdin=subprocess.DEVNULL, stdout=stdout)
    check(out.glob("*.tsv"))


if __name__ == "__main__":
    run(*(Path(arg).resolve() for arg in sys.argv[1:]))
