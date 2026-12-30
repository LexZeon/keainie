# SPDX-License-Identifier: LGPL-2.1-or-later
"""在仓库根目录运行 python3 -I base/tests/stage-shot.py [local|software|gdi|child-gdi|gpu|direct]，默认 gpu。

现成的底座和运行时用 SHOT_BASE、SHOT_RT 给，就不另外编。"""
import fcntl
import os
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
import time

root = Path.cwd()
target = root / 'target-cx'
target.mkdir(exist_ok=True)
work = Path(tempfile.mkdtemp(prefix='shot-', dir=target))
env = dict(os.environ, TMPDIR=str(work), CARGO_TARGET_DIR=str(target),
           CARGO_INCREMENTAL='0', CARGO_PROFILE_TEST_DEBUG='0', CARGO_PROFILE_DEV_DEBUG='0',
           KEAINIE_HOME=str(work), KEAINIE_BASE_STAGE=str(work), KEAINIE_BASE_HEADLESS='1',
           KEAINIE_BASE_SCALE='2', KEAINIE_BASE_TEST_DISPLAYS='2')
mode = sys.argv[1] if len(sys.argv) > 1 else 'gpu'
exe = work / 'shot.exe'
print(work, flush=True)
subprocess.run(['nice', 'make', '-j', '4', '-f', '-'], input=f'''probe:
\tx86_64-w64-mingw32-gcc -O2 -Wall base/tests/stage-shot.c -o "{exe}" -lgdi32 -luser32 -ld3d11 -ldxgi
''', text=True, check=True, env=env)
arch = 'x86_64-apple-darwin'
ready = os.environ.get('SHOT_BASE')
if not ready:
    subprocess.run(['nice', 'cargo', 'build', '--offline', '-j', '4', '-p', 'base-host', '--target',
                    arch, '--lib', '--bin', 'keainie-base'], env=env, cwd=root / 'base', check=True)
base = Path(ready) if ready else target / arch / 'debug' / 'keainie-base'
nt = Path(os.environ.get('SHOT_RT', root / 'cx-things/rt')) / 'lib/wine/x86_64-windows/ntdll.dll'
env['HOME'] = str(work)
children = []


def until(test):
    end = time.monotonic() + 40
    while time.monotonic() < end:
        if result := test():
            return result
        for child in children:
            if child.poll() is not None:
                for log in ('view', 'ready'):
                    if (work / log).exists():
                        print(log, (work / log).read_text(errors='replace')[-400:], flush=True)
                raise RuntimeError(f'进程 {child.pid} 已退出 {child.returncode}')
        time.sleep(.02)
    raise RuntimeError('等不到回答')


def start(name, *args):
    log = work / name
    with log.open('wb') as out:
        children.append(subprocess.Popen([base, '--ntdll-start', nt, exe, *args], env=env, cwd=work, stdout=out))
    line = until(lambda: next((s for s in log.read_text(errors='replace').splitlines() if s.startswith(name+' ')), None))
    print(line, flush=True)
    return line.split()


try:
    _, hwnd, owner, dpi = start('view', *(['local'] if mode == 'local' else []))
    assert dpi == '192', dpi
    if mode in ('gdi','child-gdi','gpu','direct'):
        _, painter, _ = start('ready', mode, hwnd)
        assert painter != owner
        assert (work / f'.painter-{children[-1].pid}').exists()
    if mode == 'software':
        # 这个进程扮演只画图的那一个。第一张答半分辨率的绿图，第二张不答。
        pid = os.getpid()
        painter = (work / f'.painter-{pid}').open('w')
        fcntl.flock(painter, fcntl.LOCK_EX)
        key = f'{int(hwnd, 16)} 1\n'
        painter.write(key)
        painter.flush()
    time.sleep(.4)
    path = work / 'out'
    bmp = work / 'screen.bmp'
    (work / 'in').write_text(f'shot {bmp}\n')
    if mode == 'software':
        request = work / '.shot'
        until(request.exists)
        folder = work / ('.shot-' + request.read_text())
        (folder / f'{pid}.layers').write_text(key)
        (folder / f'{pid}-{int(hwnd,16)}-1').write_bytes(struct.pack('<II',100,60)+bytes.fromhex('00ff00ff')*6000)
        (folder / f'{pid}.done').touch()
    answer = until(lambda: path.exists() and path.read_text().endswith('.\n') and path.read_text())
    print(answer, end='')
    data = bmp.read_bytes()
    width, height = struct.unpack_from('<ii', data, 18)
    assert (width, height) == (2400, 1600), (width, height)

    def rgb(x, y):
        at = 54 + (height-1-y)*((width*3+3)//4*4) + x*3
        return data[at:at+3][::-1].hex()

    points = [rgb(x, y) for x, y in [(120,120), (160,160), (259,180), (260,180), (340,260)]]
    print(width, height, *points)
    assert 'missing' not in answer and points == ['ff0000','00ff00','00ff00','0000ff','0000ff']
    if mode == 'software':
        bmp = work / 'late.bmp'
        with (work / 'in').open('a') as script:
            script.write(f'shot {bmp}\n')
        answer = until(lambda: 'missing' in path.read_text() and path.read_text())
        print(answer.split('.\n')[-2], end='')
        assert f'missing {pid} {hwnd} 1 140 140 340 180' in answer
        data = bmp.read_bytes()
        assert rgb(160,160) == 'ff00ff' and rgb(260,180) == '0000ff'
finally:
    for child in reversed(children):
        if child.poll() is None:
            child.terminate()
        child.wait(timeout=5)
