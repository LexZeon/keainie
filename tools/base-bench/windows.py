# SPDX-License-Identifier: MIT
"""B138。底座和 Wine 一起换，同一份 windows.exe 先预热，再旧新交替各五遍。msgspeed 各三十遍，逐轮交换先后。
python3 -I windows.py headless|split|msgspeed 旧底座 旧ntdll.dll 新底座 新ntdll.dll windows.exe 新结果目录
python3 -I windows.py msgsplit 计数文件
两个 ntdll 都用 x86_64-windows 的。split 要用带 window-count 的底座。输出时间都是纳秒。
"""
import os
from pathlib import Path
from statistics import median
import subprocess
import sys


def stages(path, messages=False):
    # windows.c 的每一段前后都睡过一轮取样。取这两次睡眠之间的差，允许一段跨过取样点。
    before = None
    labels = iter(("popups.create", "popups.destroy", "children.create", "children.destroy", "show.hide"))
    if messages:
        labels = iter(("PeekMessageW_empty", "SendMessageW_null", "PostMessageW+GetMessageW", "SetWindowPos",
                       "GetWindowRect", "GetClientRect", "SetTimer", "popup.pair", "popups.create", "popups.destroy"))
    result = {}
    for block in path.read_text().split("@ ")[1:]:
        table = {k: (int(n), int(t)) for k, n, t in map(str.split, block.splitlines()[1:])}
        if before is None:
            before = table
            continue
        diff = {}
        for k, (n, t) in table.items():
            a, b = before.get(k, (0, 0))
            if n != a:
                diff[k] = n - a, t - b
        if "NtDelayExecution" not in diff:
            continue
        before = table
        if not any(n >= 300 for n, _ in diff.values()):
            continue
        label = next(labels, None)
        # msgsplit 初设、撤销各一次，分别紧接着量客户区、紧挨着一建一关。这一对每轮读钟三次。
        if messages and label == "GetClientRect" and diff.get("NtUserSetTimer", (0,))[0] == 1:
            del diff["NtUserSetTimer"]
        if label == "popup.pair" and diff.get("NtUserKillTimer", (0,))[0] == 1:
            del diff["NtUserKillTimer"]
        ticks = 900 if label == "popup.pair" else 2
        if not label or diff["NtDelayExecution"][0] != 1 or diff.get("NtQueryPerformanceCounter", (0,))[0] != ticks:
            raise ValueError(f"{path} 取样没对齐")
        del diff["NtDelayExecution"], diff["NtQueryPerformanceCounter"]
        if any(n % 300 for n, _ in diff.values()):
            raise ValueError(f"{path} {label} 有额外调用")
        for k, (n, t) in diff.items():
            result[label, k] = n // 300, t / n
    if next(labels, None):
        raise ValueError(f"{path} 没有取全各段")
    return result


def run(folder, base, dll, exe, mode, name):
    env = dict(os.environ, KEAINIE_BASE_HEADLESS="1", KEAINIE_BASE_ONE_DISPLAY="1")
    env.pop("KEAINIE_BASE_COUNT", None)
    counts = folder / (name + ".count")
    if mode == "split":
        env["KEAINIE_BASE_COUNT"] = str(counts)
    out = folder / (name + ".out")
    with out.open("wb") as stdout, (folder / (name + ".err")).open("wb") as stderr:
        subprocess.run([base, "--ntdll-start", dll, exe, mode], env=env, stdout=stdout, stderr=stderr, check=True)
    lines = out.read_text().splitlines()
    if not lines or lines[-1] != "END":
        raise ValueError(f"{out} 没有跑完")
    if mode == "split":
        return stages(counts)
    return {(key, ""): (int(n) if mode == "msgspeed" else 1, float(ns)) for key, ns, n in map(str.split, lines[:-1])}


def main():
    if len(sys.argv) == 3 and sys.argv[1] == "msgsplit":
        print("项目\t调用或分段\t次数\t每次")
        for (label, key), (n, ns) in stages(Path(sys.argv[2]), messages=True).items():
            print(f"{label}\t{key}\t{n}\t{ns:.1f}")
        return
    if len(sys.argv) != 8 or sys.argv[1] not in ("headless", "split", "msgspeed") or not os.environ.get("KEAINIE_HOME"):
        sys.exit(__doc__)
    mode = sys.argv[1]
    old, dll0, new, dll1, exe, folder = map(Path.resolve, map(Path, sys.argv[2:]))
    folder.mkdir()
    runs = {"old": [], "new": []}
    speed = mode == "msgspeed"
    pair = (("old", old, dll0), ("new", new, dll1))
    for i in range(31 if speed else 6):
        for side, base, dll in (reversed(pair) if speed and i % 2 else pair):
            data = run(folder, base, dll, exe, mode if i or speed else "headless", side + str(i))
            if speed and (len(data) != 10 or (i > 1 and data.keys() != runs[side][0].keys())):
                raise ValueError(f"{side}{i} 没有取全十项")
            if i:
                runs[side].append(data)
    print("项目\t调用或分段\t旧次数\t旧每次\t新次数\t新每次")
    for label, key in dict.fromkeys(k for side in runs.values() for row in side for k in row):
        cells = [label, key]
        for rows in runs.values():
            pairs = [row.get((label, key), (0, 0)) for row in rows]
            if len({n for n, _ in pairs}) != 1:
                raise ValueError(f"{label} {key} 各遍次数不一致")
            cells.extend([str(pairs[0][0]), f"{median(t for _, t in pairs):.1f}"])
        print("\t".join(cells))


if __name__ == "__main__":
    main()
