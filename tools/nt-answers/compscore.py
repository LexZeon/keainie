# SPDX-License-Identifier: MIT
# 依据三份题的输出。接口按段内次序逐行对，每次读回按帧名、读法、坐标逐点对。
import difflib
import os
from pathlib import Path
import re
import subprocess
import sys


def sections(text):
    cases = {}
    codes = []
    for line in text.splitlines():
        if line.startswith("== "):
            key = line[3:]
            if key in cases:
                raise ValueError("重复的段名 " + key)
            rows = cases[key] = []
        elif line.startswith("!! 退出码 "):
            codes.append((key, int(line.split()[-1])))
        else:
            rows.append(line)
    # dispatchq 末尾把前面所有非零退出码又汇总了一遍，invalid 只跑一次。
    if len(codes) > 1 and len(codes) % 2 == 0:
        n = len(codes) // 2
        if all(k == key for k, _ in codes[n:]) and [v for _, v in codes[n:]] == [v for _, v in codes[:n]]:
            codes = codes[:n]
    if len(dict(codes)) != len(codes):
        raise ValueError("同一段有多个退出码")
    return [(name, rows, dict(codes).get(name, 0)) for name, rows in cases.items()]


def observations(name, rows):
    calls, caller, pixels = [], [], {}
    frame = None
    occurrences = {}
    dedicated = name in ("factory", "dedicated 1", "dedicated 2")
    for row in rows:
        if re.fullmatch(r'.+ (screen|print) ok=[01]', row):
            occurrences[row] = occurrences.get(row, 0) + 1
            frame = f"{row} #{occurrences[row]}"
        if re.fullmatch(r'y[0-9]+( [0-9a-f]{6}){11}', row) and frame:
            y, *colors = row.split()
            for x, color in zip((1, 9, 15, 17, 24, 35, 48, 60, 70, 79, 92), colors):
                key = (frame, y, x)
                if key in pixels:
                    raise ValueError("重复的采样点 " + str(key))
                pixels[key] = color
        # dispatchq dedicated 1 和 2 连 submit 1 与 job 1 都能交换次序。
        # 只分开两个线程并行打印的几行，线程内次序、事件和回调的次序仍须相同。
        elif dedicated and row.startswith(("submit 1 ", "IDispatcherQueueController_ShutdownQueueAsync(",
                                           "IAsyncAction_QueryInterface(", "IAsyncAction_put_Completed(")):
            caller.append(row)
        elif row.startswith("DllPath "):
            calls.append(row.lower())
        else:
            calls.append(row)
    return calls + caller, pixels


def score(name, expected, actual, diff):
    ref, points = observations(name, expected)
    got, samples = observations(name, actual)
    matches = difflib.SequenceMatcher(None, ref, got, autojunk=False)
    equal = sum(m.size for m in matches.get_matching_blocks())
    for line in difflib.unified_diff(ref, got, n=1, lineterm=""):
        print(line, file=diff)
    for key in sorted(points.keys() | samples.keys()):
        if points.get(key) != samples.get(key):
            print(*key, points.get(key), samples.get(key), file=diff)
    # 多出来的输出也扣分，不能靠重复打印凑满。
    equal = max(0, equal - max(0, len(got) - len(ref)))
    same = sum(samples.get(k) == v for k, v in points.items())
    return equal, len(ref), max(0, same - max(0, len(samples) - len(points))), len(points)


def null_cases(cases):
    # devices 中空设备的三代工厂、四种接口不依赖显卡。原题照跑，另把这些行单列出来。
    selected = False
    rows = []
    for row in next(rows for name, rows, _ in cases if name == "devices"):
        if row.startswith("factory release "):
            break
        if row.startswith(("v1 ", "v2 ", "v3 ")):
            selected = " null " in row
        if selected:
            rows.append(row)
    if not rows:
        raise ValueError("找不到空设备的答案")
    return rows


def object_cases(cases):
    # 从原答案抽取连续的建树、变换、动画和释放调用。无外进程窗口，无显卡，
    # 只在解绑后提交一次，所以不计读屏、帧率、异进程测试和各中间帧的提交。
    sections = {k: rows for k, rows, _ in cases}
    tree = sections["tree"]
    def block(name, start, end):
        rows = sections[name]
        lo = next(i for i, row in enumerate(rows) if row.startswith(start))
        hi = next(i for i, row in enumerate(rows[lo:], lo) if row.startswith(end))
        return rows[lo:hi+1]

    out = block("tree", "d.CreateTargetForHwnd ", "d.CreateSurface ")[:-1]
    out.remove("d.CreateTargetForHwnd 80070005")
    out += block("transform", "v.SetTransform ", "fx release ")
    out += block("animation", "d.CreateAnimation ", "a release ")
    out += block("tree", "b.SetOffsetX ", "target.SetRoot ")
    last = max(i for i, row in enumerate(tree) if row.startswith("target.SetRoot "))
    closing = tree[last+1:tree.index("target release 0", last)+1]
    return [row for row in out if not re.match(
        r"^(d\.(Commit|WaitForCommitCompletion|GetFrameStatistics|CheckDeviceState) |rate |valid |"
        r"DwmFlush|y[0-9]|.+ (screen|print) ok=)", row)] + [
        row for row in closing if not row.startswith(("d.GetFrame", "rate ", "d.CheckDevice", "valid "))]


def run(rt, work, probe, arch, floor):
    out = work / (probe + "-" + arch)
    out.mkdir()
    answers = Path(__file__).with_name(probe) / "windows-2025.tsv"
    cmd = [rt / "bin/keainie-base", "--ntdll-start", rt / "lib/wine/x86_64-windows/ntdll.dll",
           work / "bin" / arch / (probe + ".exe")]
    passed = calls = pixels = count = exits = 0
    cases = sections(answers.read_text(encoding="utf-8-sig"))
    extra = []
    if probe == "dcomp":
        extra.append(("devices-null", null_cases(cases), 0))
        extra.append(("objects-null", object_cases(cases), 0))
    extra_failed = False
    with (out / "diff.txt").open("w") as diff, (out / "out.txt").open("w") as log:
        for i, (name, expected, code) in enumerate(cases + extra):
            print("== " + name, file=diff)
            with (out / f"{i:02}.err").open("wb") as err:
                try:
                    p = subprocess.run([*cmd, *name.split()], cwd=os.environ["KEAINIE_HOME"],
                                       stdout=subprocess.PIPE, stderr=err, timeout=60)
                    data, status = p.stdout, p.returncode
                except subprocess.TimeoutExpired as error:
                    data, status = error.stdout or b"", "进程超时"
            rows = data.decode("utf8", "replace").splitlines()
            print("== " + name, *rows, sep="\n", file=log)
            if status:
                print("!! 退出码", status, file=log)
            if status != code:
                print("退出码", code, "实际", status, file=diff)
            if i >= len(cases):
                ok, total, _, _ = score(name, expected, rows[1:], diff)
                failed = status != 0 or rows[:1] != cases[0][1][:1] or rows[1:] != expected
                extra_failed |= failed
                print(f"dcomp {name} {arch} 行 {ok}/{total} 退出码 {status}", "未过" if failed else "")
                continue
            exits += status == code
            ok, total, same, size = score(name, expected, rows, diff)
            passed += ok
            calls += total
            pixels += same
            count += size
    result = passed + pixels + exits
    bad = extra_failed or result < floor or exits != len(cases)
    print(f"{probe} {arch} {result}/{calls+count+len(cases)} 行 {passed}/{calls} "
          f"点 {pixels}/{count} 退出码 {exits}/{len(cases)} 底 {floor}", "未过" if bad else "")
    return bad


if __name__ == "__main__":
    _, rt, work, probe, arch, floor = sys.argv
    sys.exit(run(Path(rt), Path(work), probe, arch, int(floor)))
