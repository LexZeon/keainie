#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""已有 C 盘，每次开新进程。用法和样本见 docs/research/coldstart.md。"""
import argparse
import os
from pathlib import Path
import subprocess
import tempfile
import time


def launch(base, nt, case, home, detail):
    env = dict(os.environ, KEAINIE_HOME=str(home), KEAINIE_BASE_HOME=str(home / 'b'),
               KEAINIE_BASE_HEADLESS='1', KEAINIE_BASE_ONE_DISPLAY='1', TMPDIR=str(home) + '/')
    for key in ('KEAINIE_BASE_STAGE', 'KEAINIE_BASE_FIRSTOPEN', 'DYLD_PRINT_LIBRARIES'):
        env.pop(key, None)
    if detail:
        env.update(KEAINIE_BASE_FIRSTOPEN='1', DYLD_PRINT_LIBRARIES='1')
    exe = Path.cwd() / (case + '.exe')
    command = [base, '--ntdll-start', nt, exe] + (['start'] if case == 'bench' else [])
    with (home / 'log').open('w+') as log, (home / 'out').open('w+b') as out:
        wall = time.time_ns()
        start = time.monotonic_ns()
        with subprocess.Popen(command, env=env, stdin=subprocess.DEVNULL, stdout=out, stderr=log) as p:
            # 带超时的 wait 会轮询，间隔可达 50 毫秒（ADR 0207）。
            p.wait()
            elapsed = time.monotonic_ns() - start
        log.seek(0)
        out.seek(0)
        text = log.read()
        got = out.read()
        if p.returncode or got != (b'ready\r\n' if case == 'line' else b''):
            raise RuntimeError(f'{case} 退出 {p.returncode}，输出 {got!r}\n{text}')
    if not detail:
        return elapsed / 1e6
    stamps = [('启动', wall)]
    images = set()
    rows = 0
    for row in text.splitlines():
        if row.startswith(f'台子计时 {p.pid} '):
            _, _, ns, _, name = row.split()
            stamps.append((name, int(ns)))
        if row.startswith(f'dyld[{p.pid}]: '):
            # 旧看守按 dyld 行数。另数路径，排除 move loaded to delayed 等状态消息。
            rows += 1
            data = row.split(': ', 1)[1]
            image = Path(data.partition('> ')[2] if data.startswith('<') else data)
            if not image.is_absolute():
                continue
            images.add(image.name if image.parent == base.parent else str(image))
    if not images or stamps[-1][0] != '收尾完毕':
        raise RuntimeError('缺分段或库清单')
    stamps.append(('结束', wall + elapsed))
    steps = {name: (b - a) / 1e6 for (name, a), (_, b) in zip(stamps, stamps[1:])}
    return steps, images, rows


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('old', type=Path)
    parser.add_argument('new', type=Path)
    parser.add_argument('ntdll', type=Path)
    parser.add_argument('rounds', type=int)
    args = parser.parse_args()
    if args.rounds < 1:
        parser.error('至少一轮')
    sides = [args.old.resolve(strict=True), args.new.resolve(strict=True)]
    nt = args.ntdll.resolve(strict=True)
    cases = ('bench', 'win', 'line')
    with tempfile.TemporaryDirectory(dir=Path.cwd()) as folder:
        home = Path(folder)
        for case in cases:
            for base in sides:
                launch(base, nt, case, home, False)
            before, limit = set(), 0
            for side, base in zip(('旧', '新'), sides):
                steps, images, rows = launch(base, nt, case, home, True)
                print(case, side, '库', len(images))
                print(case, side, 'dyld', rows)
                if side == '旧':
                    before, limit = images, rows
                if images - before or rows > limit or (case == 'bench' and rows > 48):
                    raise RuntimeError(f'{case} 装库超标，dyld {rows} 行，新增 {images - before}')
                for name, ms in steps.items():
                    print(case, side, name, f'{ms:.3f}')
        for i in range(args.rounds):
            for case in cases:
                for side in (i % 2, 1 - i % 2):
                    ms = launch(sides[side], nt, case, home, False)
                    print(case, '旧新'[side], '总计', f'{ms:.3f}', flush=True)


if __name__ == '__main__':
    main()
