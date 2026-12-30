# SPDX-License-Identifier: LGPL-2.1-or-later
"""ADR 0351。仓库根目录运行 python3 -I base/tests/webview.py [--real]。"""
import argparse
import os
from pathlib import Path
import shutil
import struct
import subprocess
import sys
import tempfile
import time

ROOT = Path(__file__).resolve().parents[2]
TARGET = ROOT / 'target-cx'
RT = ROOT / 'cx-things/rt'
if not RT.is_dir():
    RT = ROOT / 'rt'
EXPECTED = """loader registry version compare
ExtEscape probe
STA async controller parent bounds zoom color settings
cancel completed 14
html local script 42 host-ok message ping json
file disk title DOM preview stream
mapped source loading history resource completed
settings profile cookie value
close refs 0
"""


FAKE = EXPECTED.replace('cancel completed', 'fake key popup permission download close-request\ncancel completed')
FAKE = FAKE.replace('close refs', 'fake reload back forward stop\nfake dialog deferral certificate denied\nfake tier 2 HRESULT 31\n'
                    'fake post headers response binary deferral menu\nfake download new folder overwrite cancel swap\n'
                    'fake download replaced cancel occupied empty\n'
                    'fake download bytes pdf overwrite failure\nfake pdf swapped success=0 failed=1\nclose refs')


# ADR 0366。下载目标原来没有，PDF 已有原件。只在替身写完一整块时从 Mac 换走临时名。
SWAPS = {'swap.bin': b'test', 'switched': b'test', 'cancelled': b'test',
         'swap.pdf': b'%PDF', 'old.pdf': b'%PDF', 'close.pdf': b'%PDF'}


def collect(proc, site, swapped):
    deadline = time.monotonic() + 75
    while len(swapped) < len(SWAPS):
        try:
            return proc.communicate(timeout=0.05)
        except subprocess.TimeoutExpired:
            if time.monotonic() >= deadline:
                raise
        for name, chunk in SWAPS.items():
            if name in swapped:
                continue
            for path in site.glob(name + '.*.tmp'):
                if path.read_bytes() == chunk:
                    (site / (name + '.new')).replace(path)
                    swapped[name] = path
                    break
    return proc.communicate(timeout=max(0, deadline - time.monotonic()))


def check_swaps(site, swapped, originals):
    for name in SWAPS:
        dest, path = site / name, swapped.get(name)
        current = dest.read_bytes() if dest.exists() else None
        other = path.read_bytes() if path and path.exists() else None
        print(f'{name} 目标={current!r} 换入={other!r}')
        if other != b'next' or current != (b'orig' if name in originals else None):
            raise SystemExit('保存或关闭动了其他文件')
    if set(site.glob('*.tmp')) != set(swapped.values()):
        raise SystemExit('多出未清理的临时文件')


def run(base, wine, tmp, mode, bits, *, empty_target=False):
    home = tmp / (mode + bits + ('-empty' if empty_target else ''))
    drive = home / 'base/drive_c'
    probe = drive / 'probe'
    probe.mkdir(parents=True)
    (drive / 'site').mkdir()
    (drive / 'site/disk.html').write_text('<title>disk</title><style>html,body{background:#13ae67}</style><body></body>')
    (drive / 'site/page.html').write_text('<title>local</title><p>127.0.0.1</p>')
    # 旁边放一份没有 PE 头的同名文件，能调用四个导出才算替换成功。
    (probe / 'WebView2Loader.dll').write_bytes(b'Keainie')
    exe = probe / 'probe.exe'
    shutil.copyfile(tmp / ('start.exe' if mode == 'start' else f'probe{bits}.exe'), exe)
    env = dict(os.environ, KEAINIE_BASE_HEADLESS='1', KEAINIE_BASE_ONE_DISPLAY='1',
               KEAINIE_BASE_PRINT_TEST='1', KEAINIE_HOME=str(home),
               KEAINIE_BASE_HOME=str(home / 'base'), TMPDIR=str(home))
    if 'KEAINIE_NIGHT_TMPDIR' in env:
        env['HOME'] = str(home)
    env.pop('WEBVIEW2_BROWSER_EXECUTABLE_FOLDER', None)
    env.pop('WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS', None)
    env.pop('KEAINIE_BASE_STAGE', None)
    env.pop('KEAINIE_BASE_WEBVIEW_TEST', None)
    env.pop('KEAINIE_WEBVIEW_FAKE', None)
    env.pop('DYLD_PRINT_LIBRARIES', None)
    if mode == 'real':
        env['KEAINIE_BASE_WEBVIEW_TEST'] = '1'
        # 和 stage-shot.py 一样，Windows 窗口只在台子里可见，不建 NSWindow。
        stage = probe / 'stage'
        stage.mkdir()
        env.update(KEAINIE_BASE_STAGE=str(stage), KEAINIE_BASE_SCALE='2', KEAINIE_BASE_TEST_DISPLAYS='2')
        (stage / 'request').write_text(f'shot {home / "web.bmp"}\n')
    site, swapped = drive / 'site', {}
    if mode == 'fake':
        # ADR 0366。关控件时，已有的 PDF 要保留，原本空着的名字也不能多出一份。
        originals = {'existing', 'swap.pdf', 'old.pdf', 'overwrite.pdf'}
        if not empty_target:
            originals.add('close.pdf')
        for name in originals:
            (site / name).write_bytes(b'orig')
        for name in SWAPS:
            (site / (name + '.new')).write_bytes(b'next')
        (site / 'occupied').write_bytes(b'mine')
        (site / 'folder').mkdir()
    cmd = [base, '--ntdll-start', wine / 'x86_64-windows/ntdll.dll', exe, mode]
    print(mode, bits, flush=True)
    if mode == 'start':
        # 同 run_exe.rs，另计第一次建环境，守的是已有环境的空程序。
        env.pop('KEAINIE_BASE_SCALE', None)
        env['KEAINIE_BASE_TEST_DISPLAYS'] = 'auto'
        subprocess.run(cmd, env=env, cwd=home, check=True, timeout=75)
        env['DYLD_PRINT_LIBRARIES'] = '1'
    # Popen 自己记住新进程的 pid。超时只收自己起的这一只。
    with subprocess.Popen(cmd, env=env, cwd=home, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True) as proc:
        try:
            stdout, stderr = collect(proc, site, swapped) if mode == 'fake' else proc.communicate(timeout=75)
        except subprocess.TimeoutExpired:
            proc.kill()
            stdout, stderr = proc.communicate()
            print(stdout, stderr, file=sys.stderr)
            raise
        result = subprocess.CompletedProcess(cmd, proc.returncode, stdout, stderr)
    print(result.stdout, end='', flush=True)
    if mode == 'fake' and not result.returncode:
        check_swaps(site, swapped, originals)
    if result.returncode or result.stdout != {'start': '', 'real': EXPECTED, 'fake': FAKE}[mode]:
        print(result.stderr, file=sys.stderr)
        expected = {'start': '', 'real': EXPECTED, 'fake': FAKE}[mode]
        if result.stdout != expected:
            print(f'实收 {result.stdout!r}，预期 {expected!r}', file=sys.stderr)
        raise SystemExit(f'{mode} {bits} 输出不符，退出码 {result.returncode}')
    if mode == 'fake':
        if (site / 'stop').exists():
            raise SystemExit('取消后留下了目标')
        if (site / 'empty').read_bytes() or not (site / 'folder').is_dir():
            raise SystemExit('空下载或 PDF 目标目录不符')
    if mode == 'real':
        answer = (stage / 'out').read_text()
        if not answer.endswith('.\n') or 'missing' in answer or not (home / 'web.bmp').is_file():
            raise SystemExit(f'台子回答不完整或缺图 {answer!r}')
        data = (home / 'web.bmp').read_bytes()
        if len(data) < 54 or data[:2] != b'BM':
            raise SystemExit(f'截图头不符 {len(data)} 字节，开头 {data[:16].hex()}')
        width, height = struct.unpack_from('<ii', data, 18)
        samples = {}
        def green(x, y):
            pos = 54 + (height - 1 - y) * ((width * 3 + 3) // 4 * 4) + x * 3
            pixel = data[pos:pos+3]
            samples[x, y] = pixel[::-1].hex()
            return len(pixel) == 3 and all(abs(a-b) <= 4 for a, b in zip(pixel, bytes.fromhex('67ae13')))
        # 父窗口 (100,100)，子窗口 (40,30)，Bounds (5,6)-(305,206)。
        colors = [green(240, 200), green(120, 120), green(460, 200)]
        if (width, height) != (2400, 1600) or colors != [True, False, False]:
            raise SystemExit(f'网页位置或底色不符 {width}x{height}，RGB {samples}，{answer}')
        print('stage child snapshot green')
    if mode == 'start':
        images = [line for line in result.stderr.splitlines() if line.startswith(f'dyld[{proc.pid}]')]
        print(f'start 装了 {len(images)} 份')
        if not images or len(images) > 48 or any('WebKit' in x or 'webview.so' in x for x in images):
            print(result.stderr, file=sys.stderr)
            raise SystemExit('没有收到装库记录，或超过启动预算')


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--real', action='store_true', help='替身过了再跑无可见窗口的 WKWebView')
    parser.add_argument('--abi-only', action='store_true', help='只对 SDK，不编译、不运行底座')
    parser.add_argument('--fixture-only', action='store_true', help='没有 SDK 时只编译和跑替身，跳过 IDL 核对')
    opts = parser.parse_args()
    if opts.fixture_only and (opts.real or opts.abi_only):
        parser.error('替身模式不读 SDK，也不启动 WebKit')
    subprocess.run([sys.executable, '-I', 'base/tests/webview-order.py'], cwd=ROOT, check=True)
    if opts.fixture_only:
        print('只跑替身，未核对 SDK', flush=True)
    else:
        subprocess.run([sys.executable, '-I', 'base/tests/webview-abi.py'], cwd=ROOT, check=True)
    if opts.abi_only:
        return
    TARGET.mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(prefix='web-', dir=os.environ.get('KEAINIE_NIGHT_TMPDIR', TARGET)) as folder:
        tmp = Path(folder)
        env = dict(os.environ, CARGO_INCREMENTAL='0', CARGO_PROFILE_DEV_DEBUG='0',
                   CARGO_PROFILE_TEST_DEBUG='0', CARGO_TARGET_DIR=str(TARGET), CARGO_BUILD_JOBS='3',
                   KEAINIE_HOME=str(tmp), KEAINIE_BASE_HEADLESS='1', TMPDIR=folder,
                   CLANG_MODULE_CACHE_PATH=str(TARGET / 'modules'))
        subprocess.run(['nice', 'make', '-j', '3', '-f', ROOT / 'base/tests/webview.mk',
                        'root=' + str(ROOT)], cwd=tmp, env=env, check=True)
        subprocess.run(['nice', 'cargo', 'build', '--offline', '--locked', '-j', '3', '-p', 'base-host',
                        '--target', 'x86_64-apple-darwin'], cwd=ROOT / 'base', env=env, check=True)
        base = TARGET / 'x86_64-apple-darwin/debug/keainie-base'
        # 与 open.py 一样另摆系统目录，绝不改原运行时。
        wine = tmp / 'lib/wine'
        wine.mkdir(parents=True)
        (tmp / 'share').symlink_to(RT / 'share')
        arches = {'x86_64-windows': '64', 'i386-windows': '32'}
        for src in (RT / 'lib/wine').iterdir():
            dest = wine / src.name
            if src.name not in arches:
                dest.symlink_to(src)
                continue
            dest.mkdir()
            for item in src.iterdir():
                if item.name.lower() == 'webview2loader.dll':
                    continue
                if item.name == 'ntdll.dll':
                    shutil.copyfile(item, dest / item.name)
                else:
                    (dest / item.name).symlink_to(item)
        for mode in (['fake', 'real'] if opts.real else ['fake']):
            for arch, bits in arches.items():
                shutil.copyfile(tmp / f'{mode}{bits}.dll', wine / arch / 'webview2loader.dll')
            if mode == 'fake':
                run(base, wine, tmp, 'start', '64')
            for bits in arches.values():
                run(base, wine, tmp, mode, bits)
                if mode == 'fake':
                    run(base, wine, tmp, mode, bits, empty_target=True)


if __name__ == '__main__':
    main()
