#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""firstopen.py <底座> <ntdll> <几遍> [--old 旧底座] [--profile-old 加了计数的旧底座]

在当前目录建临时夹。每遍一张新盘，两个进程先后跑，等到退出。
另跑一遍开台子的分段，文件按最后一次改状态的时间归段（硬链接也算），不跟链接。
"""
import argparse
import os
from pathlib import Path
from statistics import median
import subprocess
import tempfile
import time


def launch(base, nt, program, home, profile):
    env = dict(os.environ, KEAINIE_HOME=str(home), KEAINIE_BASE_HOME=str(home / 'b'),
               KEAINIE_BASE_HEADLESS='1', TMPDIR=str(home) + '/')
    for key in ('STAGE', 'FIRSTOPEN', 'TEST_PIDS', 'SAVE_REGISTRY', 'SEED_FOR_ALL'):
        env.pop('KEAINIE_BASE_' + key, None)
    if profile:
        pids = home / 'pids'
        pids.mkdir()
        env.update(KEAINIE_BASE_STAGE=str(home), KEAINIE_BASE_FIRSTOPEN='1',
                   KEAINIE_BASE_TEST_PIDS=str(pids))
    with (home / 'log').open('w+') as log:
        start = time.time_ns()
        begin = time.monotonic_ns()
        with subprocess.Popen([base, '--ntdll-start', nt, *program], cwd=home, env=env,
                              stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=log) as proc:
            _, status, usage = os.wait4(proc.pid, 0)
            end = time.monotonic_ns()
            proc.returncode = os.waitstatus_to_exitcode(status)
        log.seek(0)
        text = log.read()
    if proc.returncode or '没登记上' in text or '没能运行' in text:
        raise RuntimeError(f'{program} 退出 {proc.returncode}\n{text}')
    if profile:
        detail(start, start + end - begin, home, text, proc.pid)
        for file in pids.iterdir():
            file.unlink()
        pids.rmdir()
    return (end - begin) / 1e6, usage.ru_maxrss / 1048576


def detail(start, end, home, text, pid):
    times = [(start, '启动')]
    counts, children = {}, {}
    for line in text.splitlines():
        row = line.split()
        if len(row) != 5:
            continue
        tag, who, a, b, step = row
        if tag == '台子计时' and int(who) == pid:
            times.append((int(a), step))
        if tag == '开门计数':
            if int(who) == pid:
                counts[step] = int(a) + int(b)
            else:
                children[who] = int(a) + int(b)
    if 'Operation not permitted' in text:
        print(next(line for line in text.splitlines() if 'Operation not permitted' in line))
    if len(times) == 1:
        raise RuntimeError('没有台子计时')
    # 末次状态改变归到所在段；第二次开的不要算上一次留下没动过的。
    files = [p.lstat().st_ctime_ns for p in (home / 'b').rglob('*') if p.is_symlink() or p.is_file()]
    pids = {p.name: p.stat().st_ctime_ns for p in (home / 'pids').iterdir() if int(p.name) != pid}
    print('步骤\t毫秒\t系统调用\t文件\t子进程')
    counts['启动'] = 0
    for (a, name), (b, following) in zip(times, times[1:] + [(end, '结束')]):
        spawned = [k for k, t in pids.items() if a <= t < b]
        calls = '—'
        if name in counts and following in counts and all(k in children for k in spawned):
            calls = counts[following] - counts[name] + sum(children[k] for k in spawned)
        # 解 Mono 的 cab 用系统 tar，计不到它内部的调用。
        tar = text.count('开门解包') if name == '摆框架' else 0
        print(f'{name}\t{(b-a)/1e6:.2f}\t{calls}\t{sum(a <= t < b for t in files)}\t{len(spawned)+tar}')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('base', type=Path)
    parser.add_argument('ntdll', type=Path)
    parser.add_argument('rounds', type=int)
    parser.add_argument('--old', type=Path)
    parser.add_argument('--profile-old', type=Path)
    args = parser.parse_args()
    if args.rounds < 1:
        parser.error('至少跑一遍')
    nt = args.ntdll.resolve(strict=True)
    sides = {'新': args.base.resolve(strict=True)}
    if args.old:
        sides['旧'] = args.old.resolve(strict=True)
    with tempfile.TemporaryDirectory(dir=Path.cwd(), prefix='f') as root:
        gui = Path(root) / 'win.exe'
        source = Path(__file__).resolve().with_suffix('.c')
        gui.with_suffix('.c').write_bytes(source.read_bytes())
        subprocess.run(['nice', 'make', '-j', '4', '-f', '-'], cwd=root, check=True,
                       env=dict(os.environ, TMPDIR=root + '/'), text=True,
                       input='all:\n\tx86_64-w64-mingw32-gcc -O2 -mwindows -o win.exe win.c -luser32\n')
        for kind, program in [('命令行', ['cmd', '/c', 'exit']), ('窗口', [gui])]:
            samples = {}
            for side, base in sides.items():
                print(kind, side, '另量一遍，先新盘，再开过的盘', flush=True)
                profile = args.profile_old.resolve() if side == '旧' and args.profile_old else base
                with tempfile.TemporaryDirectory(dir=Path.cwd(), prefix='f') as home:
                    for _ in range(2):
                        launch(profile, nt, program, Path(home), True)
                    # 正式计时以前让两份底座都从同一路径跑过。
                    if profile != base:
                        launch(base, nt, program, Path(home), False)
            for n in range(args.rounds):
                for side in list(sides)[::1 if n % 2 else -1]:
                    with tempfile.TemporaryDirectory(dir=Path.cwd(), prefix='f') as home:
                        for mode in ('首次', '再开'):
                            pair = launch(sides[side], nt, program, Path(home), False)
                            samples.setdefault((side, mode), []).append(pair)
            for (side, mode), values in samples.items():
                ms, rss = zip(*values)
                print(kind, side, mode, f'{median(ms):.2f} ms {median(rss):.2f} MiB',
                      ' '.join(f'{x:.2f}' for x in ms), flush=True)
                print('逐遍峰值 MiB', ' '.join(f'{x:.2f}' for x in rss), flush=True)


if __name__ == '__main__':
    main()
