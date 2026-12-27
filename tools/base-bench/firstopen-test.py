#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""firstopen-test.py <底座> <运行时目录> [旧底座]。只在临时的 APFS 克隆里换包、加 dll。"""
from concurrent.futures import ThreadPoolExecutor
import filecmp
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile


def same(a, b):
    def tree(root):
        return {p.relative_to(root): p for p in root.rglob('*')}
    left, right = tree(a), tree(b)
    assert left.keys() == right.keys(), left.keys() ^ right.keys()
    for name, p in left.items():
        q = right[name]
        assert p.lstat().st_mode == q.lstat().st_mode, name
        if p.is_symlink():
            assert os.readlink(p).replace(str(a.parent), '@') == os.readlink(q).replace(str(b.parent), '@'), name
        elif p.is_file():
            assert filecmp.cmp(p, q, shallow=False), name
    print(a.name, len(left), '项逐一相同')


def test(base, runtime, root, old):
    rt = root / 'rt'
    subprocess.run(['cp', '-cRp', runtime, rt], check=True)
    nt = rt / 'lib/wine/x86_64-windows/ntdll.dll'
    folder = rt / 'share/keainie'
    if folder.exists():
        shutil.rmtree(folder)
    packed = folder / 'firstopen.bin'
    env = dict(os.environ, KEAINIE_BASE_HEADLESS='1', TMPDIR=str(root)+'/', KEAINIE_HOME=str(root))
    env.pop('KEAINIE_BASE_HOME', None)

    def run(home, args=('cmd', '/c', 'exit'), binary=base):
        home.mkdir(exist_ok=True)
        pids = Path(tempfile.mkdtemp(dir=root))
        result = subprocess.run([binary, '--ntdll-start', nt, *args], cwd=home, stdin=subprocess.DEVNULL,
                                env=dict(env, KEAINIE_BASE_HOME=str(home), KEAINIE_BASE_TEST_PIDS=str(pids)),
                                capture_output=True, timeout=90)
        assert result.returncode == 0 and '没登记上'.encode() not in result.stderr, result.stderr[-800:]
        return len(list(pids.iterdir())), result.stdout

    # 拼包时没有附件。包挪地方、装上附件，再和原来的做法比。
    addons = rt / 'share/wine'
    extras = [p for p in ('mono', 'gecko', 'powershell') if (addons / p).exists()]
    for name in extras:
        (addons / name).rename(root / name)
    subprocess.run([base, '--pack-seed', nt], env=env, check=True, timeout=90)
    for name in extras:
        (root / name).rename(addons / name)
    rt.rename(root / 'moved')
    nt = root / 'moved' / nt.relative_to(rt)
    packed = root / 'moved' / packed.relative_to(rt)
    original, fresh = root / 'o', root / 'n'
    seed = 'runtime-registry.seed'
    content = packed.read_bytes()
    packed.write_bytes(content[:len(content)//2])
    assert run(original)[0] == 3
    packed.write_bytes(content)
    fresh.mkdir()
    for name in ('computer-name', 'machine-guid'):
        shutil.copyfile(original / name, fresh / name)
    assert run(fresh)[0] == 1
    for name in ('drive_c', 'winsxs'):
        same(original / name, fresh / name)
    expected = (original / seed).read_bytes()
    assert expected == (fresh / seed).read_bytes(), '种子不相同'
    print('种子', len(expected), '字节逐一相同，含两种位数')
    with ThreadPoolExecutor(2) as pool:
        pair = list(pool.map(run, [root / 'r'] * 2))
    assert all(n == 1 for n, _ in pair), pair
    same(fresh / 'drive_c', root / 'r/drive_c')
    same(fresh / 'winsxs', root / 'r/winsxs')
    # 用两个进程定下来的名字和机器号，另建一份盘对照。
    single = root / 'single'
    single.mkdir()
    for name in ('computer-name', 'machine-guid'):
        shutil.copyfile(root / 'r' / name, single / name)
    assert run(single)[0] == 1
    assert (single / seed).read_bytes() == (root / 'r' / seed).read_bytes()
    assert run(root / 'r')[0] == 1
    print('两进程同时开新盘，再开不重做')
    key = r'HKCU\Software\FirstOpenTest'
    run(fresh, ['reg', 'add', key, '/ve', '/d', 'keepme', '/f'])
    added = nt.with_name('added.dll')
    shutil.copyfile(nt, added)
    n, text = run(fresh, ['reg', 'query', key, '/ve'])
    assert n == 3 and b'keepme' in text, (n, text)
    added.unlink()
    n, text = run(fresh, ['reg', 'query', key, '/ve'])
    assert n == 1 and b'keepme' in text, (n, text)
    print('加 dll 重登记，换回用包里的，两次都留着用户的值')
    # ADR 0319。只换点名登记的清单，dll 一个也没变，也要重做。
    inf = root / 'moved/share/wine/wine.inf'
    stat = inf.stat()
    os.utime(inf, ns=(stat.st_atime_ns, stat.st_mtime_ns + 2_000_000_000))
    n, text = run(fresh, ['reg', 'query', key, '/ve'])
    assert n == 3 and b'keepme' in text, (n, text)
    os.utime(inf, ns=(stat.st_atime_ns, stat.st_mtime_ns))
    n, text = run(fresh, ['reg', 'query', key, '/ve'])
    assert n == 1 and b'keepme' in text, (n, text)
    print('只换 wine.inf 的修改时间也重登记，换回用包里的，用户的值还在')
    if old:
        # ADR 0318。先用旧版真的写到账本里，带着原来的盘升级。
        previous = root / 'v'
        assert run(previous, ['reg', 'add', key, '/ve', '/d', 'oldvalue', '/f'], old)[0] == 3
        config = previous / 'drive_c/windows/Microsoft.NET/Framework/v4.0.30319/CONFIG/machine.config'
        if 'mono' in extras:
            config.write_bytes(b'edited by user')
        n, text = run(previous, ['reg', 'query', key, '/ve'])
        assert n == 1 and b'oldvalue' in text, (n, text)
        if 'mono' in extras:
            assert config.read_bytes() == b'edited by user'
        print('旧底座写的值和改过的配置升级后都在')


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(dir=Path.cwd(), prefix='x') as scratch:
        old = Path(sys.argv[3]).resolve() if len(sys.argv) > 3 else None
        test(Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve(), Path(scratch), old)
