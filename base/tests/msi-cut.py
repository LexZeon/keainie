#!/usr/bin/env python3
# SPDX-License-Identifier: LGPL-2.1-or-later
"""换新版换到一半没了，下一次装卸别的以后有没有退干净（ADR 0321 旁边那份 msi-payload.md 的后半）。

  msi-cut.py <keainie-base> <运行时> <工作夹> <哪一种> [--exe cut-x86_64.exe] [--rounds 40] [--seed 1] [--from 0.02] [--to 1.1] [--cutter cut-at.dylib]

程序先编好放进工作夹：
  x86_64-w64-mingw32-gcc -O1 -static -o cut-x86_64.exe base/tests/msi-cut.c -lmsi -ladvapi32
  压在 CAB 里的加 -DCAB -lcabinet -lole32 -lshell32 -luuid

哪一种：
  once   随机时刻杀掉，再触发接着退
  twice  接着退的时候再杀一次
  user   两次之间用户自己改过几样，一样都不能丢
  mine   杀在三兆的新文件写到一半，用户后来把这个半截的改成了自己的，要留着
  link   两次之间用户把软件的文件夹挪到别处、原处留个链接。链接要还在
  two    两个安装器同时来接手
  flip   账本坏一位
  short  账本截短。只看有没有拿旧的盖掉用户改的，还不回来的原件要还在 Config.Msi
  across Program Files 在另一个卷上（小磁盘映像），留底只能复制过来、复制回去。随机时刻杀掉
  gone   和 across 一样，只是杀在三兆的留底复制到一半，两次之间用户把软件的文件删了。半截的不能当旧稿还回来
  roll   和 across 一样，只是换新版到最后一步失败，杀在它自己把三兆的文件写回一半的时候
  full   在自己的小磁盘映像里真的写满（只在 Mac 上，用完卸掉、删掉）
带 --cutter 时头一刀不看时间：第 n 回断在第 from + n × (to - from) / rounds 次改盘以前（cut-at.c）。
  程序加 -DFILES=10 编，一千来步，once --rounds 1100 --from 0 --to 1100 是全量。跑到头还没断的算装完了。
只停自己起的进程。"""
import argparse, os, random, signal, subprocess, sys, time

ask = argparse.ArgumentParser()
ask.add_argument('base'); ask.add_argument('runtime'); ask.add_argument('work'); ask.add_argument('kind')
ask.add_argument('--exe', default='cut-x86_64.exe'); ask.add_argument('--rounds', type=int, default=40)
ask.add_argument('--seed', type=int, default=1); ask.add_argument('--from', dest='low', type=float, default=0.02)
ask.add_argument('--to', dest='high', type=float, default=1.1)
ask.add_argument('--cutter', help='cut-at.c 编出来的库')
ask.add_argument('--keep', action='store_true', help='头一回不对就停下，留着现场')
args = ask.parse_args()
work, runtime = os.path.abspath(args.work), os.path.abspath(args.runtime)
exe = os.path.join(work, args.exe)
signal.signal(signal.SIGTERM, lambda *_: sys.exit(1))  # 被停下时也要卸盘、收进程
running = []


def start(home, *words, **more):
    for name in ('KEAINIE_BASE_HOME', 'KEAINIE_BASE_BATCH'):
        os.environ.pop(name, None)
    env = dict(os.environ, KEAINIE_BASE_HEADLESS='1', KEAINIE_BASE_ONE_DISPLAY='1', KEAINIE_BASE_RT=runtime,
               KEAINIE_BASE_LANG='en-US', KEAINIE_HOME=home, **more)
    p = subprocess.Popen([os.path.abspath(args.base), '--ntdll-start', runtime + '/lib/wine/x86_64-windows/ntdll.dll', exe, *words],
                         stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, env=env, cwd=work,
                         start_new_session=True)
    running.append(p)
    return p


def kill(p):
    """连它起的一起停：安装器、服务都是它的后代或同组。"""
    rows = [r.split() for r in subprocess.run(['ps', '-axo', 'pid=,ppid=,pgid='], capture_output=True, text=True).stdout.splitlines()]
    mine = {str(p.pid)}
    while True:
        more = {r[0] for r in rows if r[0] not in mine and (r[1] in mine or r[2] == str(p.pid))}
        if not more:
            break
        mine |= more
    for pid in mine:
        try:
            os.kill(int(pid), signal.SIGKILL)
        except ProcessLookupError:
            pass
    p.stdout.close()
    p.wait()


def finish(p):
    try:
        said = p.communicate(timeout=90)[0].decode('utf-8', 'replace').split('\n')
    except subprocess.TimeoutExpired:
        kill(p)
        return ['TIMEOUT']
    return [line.strip() for line in said if line.strip()] or ['NOTHING']


def cut(home, mode, after, *words):
    if args.cutter and mode != 'next':
        p = start(home, mode, *words, DYLD_INSERT_LIBRARIES=os.path.abspath(args.cutter), CUT_WHO=args.exe, CUT_AT=str(int(after)))
        p.wait()
        return kill(p)
    p = start(home, mode, *words)
    while True:
        line = p.stdout.readline()
        if not line or b'start' in line:
            break
    if args.kind == 'gone':  # 三兆的留底正复制到一半
        stop_at_half(p, lambda: [path for path in config(home) if path.endswith('.rbf')])
    if args.kind == 'mine':
        stop_at_half(p, lambda: big_files(home))
    if args.kind == 'roll':  # 还回去一个文件就少一份留底，再等下一个三兆的正写回一半
        most = kept = 0
        while kept >= most and p.poll() is None:
            kept = sum(name.endswith('.rbf') for name in config(home))
            most = max(most, kept)
        stop_at_half(p, lambda: big_files(home))
        for _ in range(random.choice((0, 5))):  # 慢的盘：写回一个文件要好几秒
            if p.poll() is None:
                time.sleep(0.6)
                os.killpg(p.pid, signal.SIGCONT)
                time.sleep(0.0005)
                os.killpg(p.pid, signal.SIGSTOP)
    time.sleep(after)
    kill(p)


def big_files(home):
    return [home + '/base/drive_c/Program Files/nn-cut/f%d.txt' % i for i in range(0, 60, 7)]


def is_half(path):
    return 65536 <= size(path) < 2900000


def stop_at_half(p, paths):
    while p.poll() is None and not any(is_half(path) for path in paths()):
        pass
    p.poll() is None and os.killpg(p.pid, signal.SIGSTOP)


def size(path):
    try:
        return os.path.getsize(path)
    except FileNotFoundError:
        return 0


def numbers(line):
    return {k: int(v) for k, v in (w.split('=') for w in line.split()[1:] if '=' in w)}


def config(home):
    folder = home + '/base/drive_c/Config.Msi'
    return [folder + '/' + name for name in (os.listdir(folder) if os.path.isdir(folder) else [])]


def damage(home):
    """改坏账本里真写了东西的那一段，时间照旧。"""
    for path in config(home):
        if not path.endswith('.rbs'):
            continue
        data, when = bytearray(open(path, 'rb').read()), os.stat(path)
        used = len(data.rstrip(b'\0'))
        if not used:
            continue
        if args.kind == 'flip':
            data[random.randrange(used)] ^= 1 << random.randrange(8)
        else:
            data = data[:random.randrange(used)]
        with open(path, 'wb') as f:
            f.write(data)
        os.utime(path, ns=(when.st_atime_ns, when.st_mtime_ns))


def change(home, marks, want=None):
    time.sleep(2.2)  # 写到一半的文件只认时间，两秒以内算安装器自己写的
    want = want or [random.choice('fv') + str(random.randrange(60)) for _ in range(6)]
    marks += [m for m in finish(start(home, 'user', *want))[-1].split() if m in want and m not in marks]


def rounds():
    clean = work + '/clean-' + args.exe[:-4]
    if not os.path.isdir(clean):
        os.makedirs(clean)
        print(*finish(start(clean, 'prep')), sep='\n')
    bad, tally = 0, {}
    home = work + '/round-%d' % os.getpid()
    for n in range(args.rounds):
        subprocess.run(['rm', '-rf', home])
        subprocess.run(['cp', '-cR', clean, home], check=True, stderr=subprocess.DEVNULL)
        at = args.low + n * (args.high - args.low) / args.rounds if args.cutter else random.uniform(args.low, args.high)
        if args.kind in ('across', 'gone', 'roll'):
            subprocess.run(['rm', '-rf', work + '/small/apps'])
            apps = home + '/base/drive_c/Program Files'
            subprocess.run(['cp', '-R', apps, work + '/small/apps'], check=True)
            subprocess.run(['rm', '-rf', apps])
            os.symlink(work + '/small/apps', apps)
        cut(home, 'fail' if args.kind == 'roll' else 'up', at)
        left, marks = len(config(home)), []
        if args.kind in ('flip', 'short'):
            damage(home)
        if args.kind in ('user', 'short'):
            change(home, marks)
        if args.kind == 'mine':
            change(home, marks, ['f%d' % (i * 7) for i, path in enumerate(big_files(home)) if is_half(path)])
        app, moved = home + '/base/drive_c/Program Files/nn-cut', home + '/moved'
        if args.kind == 'link' and os.path.isdir(app):
            os.rename(app, moved)
            os.symlink(moved, app)
        if args.kind == 'gone':
            for name in os.listdir(app) if os.path.isdir(app) else []:
                name.endswith('.txt') and os.unlink(app + '/' + name)
        if args.kind in ('twice', 'user'):
            cut(home, 'next', random.uniform(0.01, 0.35))
        if args.kind == 'user':
            change(home, marks)
        if args.kind == 'two':
            both = [start(home, 'next') for _ in range(2)]
            [finish(p) for p in both]
        words = finish(start(home, 'next', *marks))
        said = words[-1]
        state, n_of = said.split()[0], numbers(said)
        tally[state] = tally.get(state, 0) + 1
        good = state in ('OLD', 'NEW') and not n_of['lost'] and not n_of['rbs'] and (n_of['rbf'] == 0 or args.kind in ('user', 'mine'))
        good = good and (not os.path.isdir(moved) or os.path.islink(app))
        if args.kind == 'flip':  # 坏的那一条没人管了，别的照旧
            good = 'lost' in n_of and not n_of['lost'] and min(n_of['old'], n_of['new']) <= 3
        if args.kind == 'gone':
            good = 'half' in n_of and not n_of['half']
        if args.kind == 'short':
            good = 'lost' in n_of and not n_of['lost']
        if not good:
            bad += 1
            print('第 %d 回 %.3f 杀，剩 %d 件：%s %s' % (n, at, left, said, ' '.join(marks + words[-2:-1])), flush=True)
            if args.keep:
                sys.exit('留着 ' + home)
    subprocess.run(['rm', '-rf', home])
    print(args.kind, args.exe, args.rounds, '回', tally, '不对', bad)
    return bad


def on_small(what):
    """做一个小磁盘映像挂在 工作夹/small，做完 what 卸掉、删掉。"""
    image, disk = work + '/small.sparseimage', work + '/small'
    quiet = dict(stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    os.makedirs(disk, exist_ok=True)
    subprocess.run(['hdiutil', 'create', '-size', '900m', '-type', 'SPARSE', '-fs', 'APFS', '-volname', 'small', image], check=True, **quiet)
    try:
        subprocess.run(['hdiutil', 'attach', image, '-nobrowse', '-mountpoint', disk], check=True, **quiet)
        return what()
    finally:
        for p in running:
            if p.poll() is None:
                kill(p)
        subprocess.run(['hdiutil', 'detach', disk, '-force'], **quiet)
        os.path.exists(image) and os.unlink(image)
        os.path.isdir(disk) and not os.path.ismount(disk) and os.rmdir(disk)


def full():
    """留几兆给安装器，看它自己退得干不干净，再腾出地方看下一次。"""
    disk, bad = work + '/small', 0
    room = lambda: os.statvfs(disk).f_bavail * os.statvfs(disk).f_frsize
    for leave in (0, 0, 1, 2, 3, 5, 8, 12, 18, 25) * max(1, args.rounds // 40):
        home = disk + '/home'
        subprocess.run(['rm', '-rf', home])
        os.makedirs(home)
        if not finish(start(home, 'prep'))[-1].startswith('OLD'):
            sys.exit('旧版没装好')
        with open(disk + '/fill', 'wb', buffering=0) as f:
            while room() - (leave << 20) >= 4096:
                try:
                    f.write(os.urandom(min(4 << 20, room() - (leave << 20))))
                except OSError:
                    break
        now = finish(start(home, 'up'))[-2:]
        os.unlink(disk + '/fill')
        later = finish(start(home, 'next'))[-1]
        ok = later.split()[0] in ('OLD', 'NEW') and numbers(later)['rbf'] == numbers(later)['rbs'] == 0
        bad += not ok
        print('好' if ok else '低', leave, 'MB', *now, '| 腾出地方以后', later, flush=True)
    print('full', args.exe, '不对', bad)
    return bad


random.seed(args.seed)
sys.exit(bool(on_small(full) if args.kind == 'full' else on_small(rounds) if args.kind in ('across', 'gone', 'roll') else rounds()))
