#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""从 Metal System Trace 导出的几张表算「一帧花多少」（ADR 0297）。

用法（python3 -I 跑）：frame-cost.py <导出的文件夹> <从第几秒> <到第几秒>

导出的文件夹里是 frame-cost.sh 用 `xctrace export` 导出的 ca-client-present-request.xml、ProcessCPUUsage.xml、
metal-gpu-intervals.xml、time-profile.xml。只看出帧最多的那个进程（不认程序名），只看 [从, 到) 这段（跳过启动）。
打一行 TSV：出帧次数、帧/秒、帧间隔中位和 p99（毫秒）、进程 CPU（100% 是一个核）、每帧 CPU 毫秒、每帧 GPU 毫秒，
有 rusage.txt（frame-cost.sh 同时数的）再加每帧百万条指令、百万个周期、毫焦、性能核上的指令占多少；
再打几行 `#` 开头的给人看：GPU 按通道、落在能效核上的采样占多少、采样按线程。

xctrace 的 XML 第一次出现一个值时带 id，以后用 ref 指回去，这里先解开。
"""
import collections
import statistics
import sys
import xml.etree.ElementTree as ET
from pathlib import Path


def rows(path):
    """一张表的每一行：列名 -> 元素（ref 已解开）。文件不在或没有行答空"""
    if not path.exists():
        return []
    root = ET.parse(path).getroot()
    node = root.find(".//node")
    if node is None or node.find("schema") is None:
        return []
    cols = [c.findtext("mnemonic") for c in node.find("schema").findall("col")]
    byid = {}

    def resolve(e):
        if "ref" in e.attrib:
            return byid[e.attrib["ref"]]
        if "id" in e.attrib:
            byid[e.attrib["id"]] = e
        for child in e:
            resolve(child)
        return e

    return [dict(zip(cols, (resolve(c) for c in row))) for row in node.findall("row")]


def text(e):
    return None if e is None else (e.attrib.get("fmt") or e.text)


def num(e):
    try:
        return float(e.text)
    except (AttributeError, TypeError, ValueError):
        return None


def main():
    folder, t0, t1 = Path(sys.argv[1]), float(sys.argv[2]) * 1e9, float(sys.argv[3]) * 1e9
    span = (t1 - t0) / 1e9
    presents = collections.defaultdict(list)
    for r in rows(folder / "ca-client-present-request.xml"):
        t = num(r.get("timestamp"))
        if t is not None and t0 <= t < t1:
            presents[text(r.get("process"))].append(t)
    if not presents:
        sys.exit("这一段没有出帧")
    proc, times = max(presents.items(), key=lambda kv: len(kv[1]))
    times.sort()
    frames = len(times)
    gaps = [(b - a) / 1e6 for a, b in zip(times, times[1:])]
    p99 = statistics.quantiles(gaps, n=100)[98] if len(gaps) >= 2 else 0.0

    cpu = [num(r["cpu-usage"]) for r in rows(folder / "ProcessCPUUsage.xml")
           if text(r.get("process")) == proc and t0 <= (num(r.get("start")) or -1) < t1]
    cpu_pct = sum(cpu) / len(cpu) if cpu else 0.0

    gpu = collections.Counter()
    # 每帧几个命令缓冲区、几次交给显卡（ADR 0301：Mac 那半边最大的一块是 Metal 自己的派发队列把命令缓冲区交给驱动、进内核）
    buffers, submits, encoders = set(), set(), set()
    for r in rows(folder / "metal-gpu-intervals.xml"):
        if text(r.get("process")) == proc and t0 <= (num(r.get("start")) or -1) < t1:
            buffers.add(text(r.get("cmdbuffer-id")))
            submits.add(text(r.get("gpu-submission-id")))
            encoders.add(text(r.get("encoder-id")))
        if text(r.get("process")) == proc and text(r.get("event-depth")) == "0" and t0 <= (num(r.get("start")) or -1) < t1:
            gpu[text(r.get("channel-name"))] += num(r.get("duration")) or 0
    gpu_ms = sum(gpu.values()) / 1e6 / frames

    fields = [
        f"frames={frames}", f"fps={frames / span:.1f}", f"gap_median_ms={statistics.median(gaps):.2f}", f"gap_p99_ms={p99:.2f}",
        f"cpu_pct={cpu_pct:.1f}", f"cpu_ms_per_frame={cpu_pct / 100 * span * 1000 / frames:.3f}", f"gpu_ms_per_frame={gpu_ms:.3f}",
        f"cmdbuf_per_frame={len(buffers - {None}) / frames:.2f}", f"submits_per_frame={len(submits - {None}) / frames:.2f}",
        f"encoders_per_frame={len(encoders - {None}) / frames:.2f}",
    ]
    # frame-cost.sh 同时用 rusage.py 数的（ADR 0298）：指令数不管落在哪种核上都一样，当主分数；按这一段的帧率折成每帧
    usage = folder / "rusage.txt"
    if usage.exists() and "=" in usage.read_text(encoding="utf-8"):
        u = dict(kv.split("=") for kv in usage.read_text(encoding="utf-8").split()[0:6] if "=" in kv)
        per_frame = float(u["seconds"]) * frames / span
        fields += [
            f"minstr_per_frame={int(u['instructions']) / per_frame / 1e6:.2f}", f"mcycles_per_frame={int(u['cycles']) / per_frame / 1e6:.2f}",
            f"mj_per_frame={float(u['energy_mj']) / per_frame:.3f}", f"p_instr_pct={u['p_instructions_pct']}",
        ]
    print("\t".join(fields))
    print(f"# 进程 {proc}，{span:.0f} 秒")
    print("# GPU 每帧按通道：" + "、".join(f"{k} {v / 1e6 / frames:.3f} ms" for k, v in gpu.most_common()))
    threads = collections.Counter()
    on_efficiency = collections.Counter()
    for r in rows(folder / "time-profile.xml"):
        if text(r.get("process")) == proc and t0 <= (num(r.get("time")) or -1) < t1:
            thread = (text(r.get("thread")) or "?").split(" (")[0]
            threads[thread] += 1
            on_efficiency[thread] += "(E Core)" in (text(r.get("core")) or "")
    efficiency = sum(on_efficiency.values())
    total = sum(threads.values())
    if total:
        # 能效核慢，落在上面的多，同样的活花的 CPU 时间就多（同一个程序三遍每帧 CPU 差 ±16%，跟着这个走）
        print(f"# 落在能效核上的采样 {efficiency / total * 100:.0f}%")
        print(f"# 在跑的采样 {total} 个（约 1 毫秒一个）按线程（括号里是这条线程落在能效核上的）：" + "、".join(
            f"{k} {v / total * 100:.0f}%（{on_efficiency[k] / v * 100:.0f}%）" for k, v in threads.most_common(6)))


if __name__ == "__main__":
    main()
