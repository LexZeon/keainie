#!/usr/bin/env python3
# SPDX-License-Identifier: LGPL-2.1-or-later
"""真的两个卷之间移动，移到一半没了、目标盘满了，原稿还在不在（move-copy.md）。

  move-cut.py <keainie-base> <运行时> <工作夹> [回数] [种子]

自己做一个小磁盘映像当另一个卷，用完卸掉、删掉。只停自己起的进程。"""
import errno, hashlib, os, random, signal, subprocess, sys, time

base, runtime, work = (os.path.abspath(a) for a in sys.argv[1:4])
rounds, seed = int(sys.argv[4]) if len(sys.argv) > 4 else 60, int(sys.argv[5]) if len(sys.argv) > 5 else 1
random.seed(seed)
signal.signal(signal.SIGTERM, lambda *_: sys.exit(1))
image, disk, home = work + '/move.sparseimage', work + '/move', work + '/move-home'
here, there = work + '/move-here.bin', disk + '/there.bin'
SOURCE = r'''
#include <windows.h>
#include <stdio.h>
int wmain(int argc, wchar_t **argv)
{
    (void)argc;
    printf("start\n"); fflush(stdout);
    BOOL ok = MoveFileExW(argv[1], argv[2], MOVEFILE_COPY_ALLOWED | _wtoi(argv[3]));
    printf("%d %lu\n", ok, ok ? 0 : GetLastError());
    return 0;
}
'''
asked = os.path.join(os.path.dirname(os.path.abspath(__file__)), '../../tools/nt-answers/fulldisk')
quiet = dict(stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)


def digest(path):
    return hashlib.sha256(open(path, 'rb').read()).hexdigest() if os.path.exists(path) else None


def start(src, dst, flags=0):
    names = ['Z:' + p.replace('/', '\\') for p in (src, dst or disk)]
    env = dict(os.environ, KEAINIE_BASE_HEADLESS='1', KEAINIE_BASE_ONE_DISPLAY='1', KEAINIE_BASE_RT=runtime, KEAINIE_HOME=home)
    return subprocess.Popen([base, '--ntdll-start', runtime + '/lib/wine/x86_64-windows/ntdll.dll',
                             *([work + '/fulldisk.exe', names[1]] if dst is None else [work + '/move-cut.exe', *names, str(flags)])],
                            stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, env=env, cwd=work)


def write(path, size):
    data = os.urandom(size)
    with open(path, 'wb') as f:
        f.write(data)
    return hashlib.sha256(data).hexdigest()


with open(work + '/move-cut.c', 'w') as f:
    f.write(SOURCE)
subprocess.run(['x86_64-w64-mingw32-gcc', '-O1', '-static', '-municode', '-o', work + '/move-cut.exe', work + '/move-cut.c'], check=True)
subprocess.run(['x86_64-w64-mingw32-gcc', '-O1', '-static', '-o', work + '/fulldisk.exe', asked + '.c'], check=True)
os.makedirs(disk, exist_ok=True)
os.makedirs(home, exist_ok=True)
subprocess.run(['hdiutil', 'create', '-size', '200m', '-type', 'SPARSE', '-fs', 'APFS', '-volname', 'move', image], check=True, **quiet)
bad = 0
p = None
try:
    subprocess.run(['hdiutil', 'attach', image, '-nobrowse', '-mountpoint', disk], check=True, **quiet)
    tally = {}
    for n in range(rounds):  # 两个方向轮着来，四回里一回原来就有同名的
        src, dst = (here, there) if n % 2 else (there, here)
        for path in (src, dst):
            os.path.exists(path) and os.unlink(path)
        want, old = write(src, 40 << 20), write(dst, 1000) if n % 4 > 1 else None
        p = start(src, dst, 1 if old else 0)
        while b'start' not in (p.stdout.readline() or b'start'):
            pass
        time.sleep(random.uniform(0, 0.3))
        p.kill()
        p.stdout.close()
        p.wait()
        now = digest(src), digest(dst)
        state = '原处' if now[0] == want else '已到' if now[0] is None and now[1] == want else '丢了'
        tally[state] = tally.get(state, 0) + 1
        if state == '丢了':
            bad += 1
            print('第', n, '回', [os.path.exists(x) and os.path.getsize(x) for x in (src, dst)], flush=True)
    print('移到一半没了', rounds, '回', tally, flush=True)
    # 写到一半，用户在访达里把它改了名、原来的名字上放了自己的，接着盘才满：收半截时不能收掉用户的
    caught, others = 0, [there, disk + '/half.bin', disk + '/fill']
    for n in range(12):
        for path in [here] + others:
            os.path.exists(path) and os.unlink(path)
        want = write(here, 80 << 20)
        p = start(here, there)
        while p.poll() is None and not (os.path.exists(there) and os.path.getsize(there) > 1 << 20):
            pass
        p.poll() is None and p.send_signal(signal.SIGSTOP)
        half = p.poll() is None and os.path.getsize(there) < 40 << 20
        if half:
            os.rename(there, disk + '/half.bin')
            mine = write(there, 1000)
            with open(disk + '/fill', 'wb', buffering=0) as f:
                try:
                    while os.statvfs(disk).f_bavail * os.statvfs(disk).f_frsize > 8 << 20:
                        f.write(os.urandom(1 << 20))
                except OSError as e:  # 问到的空位不一定都写得进，写满了也算数
                    if e.errno != errno.ENOSPC:
                        raise
            caught += 1
        p.poll() is None and p.send_signal(signal.SIGCONT)
        said = p.communicate(timeout=100)[0].decode().split('\n')[-2].strip()
        if half and (digest(here) != want or digest(there) != mine or said != '0 112'):
            bad += 1
            print('低 换了名字以后盘满', said, digest(here) == want, digest(there) == mine, flush=True)
    print('换了名字以后盘满', caught, '回', flush=True)
    bad += not caught
    for path in others:
        os.path.exists(path) and os.unlink(path)
    # 目标盘写满：和真机逐行比（tools/nt-answers/fulldisk.c）
    for path in (here, there):
        os.path.exists(path) and os.unlink(path)
    said = start('fulldisk', None).communicate(timeout=100)[0].decode().splitlines()
    want = open(asked + '.windows-2025.txt').read().splitlines()
    for a, b in zip(said + [''] * len(want), want):
        print('好' if a == b else '低', a, '' if a == b else '真机：' + b)
        bad += a != b
finally:
    if p and p.poll() is None:  # 半路抛了错的，可能还停在 SIGSTOP 上，没人放它
        p.kill()
    subprocess.run(['hdiutil', 'detach', disk, '-force'], **quiet)
    for path in (image, here, work + '/move-cut.c', work + '/move-cut.exe', work + '/fulldisk.exe'):
        os.path.exists(path) and os.unlink(path)
    subprocess.run(['rm', '-rf', home])
    os.path.isdir(disk) and not os.path.ismount(disk) and os.rmdir(disk)
sys.exit(bool(bad))
