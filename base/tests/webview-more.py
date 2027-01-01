# SPDX-License-Identifier: LGPL-2.1-or-later
"""ADR 0403。真 WKWebView、无窗口、只有本机页面，两种位数的答话都要和同名的 .txt 一字不差。

python3 -I base/tests/webview-more.py <底座> <运行时> 题名… [--write]"""
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import os
from pathlib import Path
import shutil
import ssl
import subprocess
import sys
import tempfile
import threading

ROOT = Path(__file__).resolve().parents[2]
TESTS = ROOT / 'base/tests'
DLLS = ROOT / 'base/dlls'
OURS = ('webview2loader.dll', 'embeddedbrowserwebview.dll')
ARCHES = {'64': ('x86_64-w64-mingw32', 'x86_64-windows'), '32': ('i686-w64-mingw32', 'i386-windows')}


def cc(prefix, out, *args):
    subprocess.run([prefix + '-gcc', '-O2', '-std=c11', '-Wall', '-Wextra', '-Werror', '-static', '-Wl,--no-insert-timestamp',
                    '-o', out, *args, '-lole32', '-loleaut32', '-luuid', '-lgdi32', '-lshlwapi', '-ladvapi32', '-lversion',
                    '-lws2_32'], check=True)


def runtime(tmp, rt):
    """另摆一份系统目录，只换这棵树里的加载器，不动原来的运行时。"""
    (tmp / 'share').symlink_to(rt / 'share')
    wine = tmp / 'lib/wine'
    wine.mkdir(parents=True)
    arches = {folder: prefix for prefix, folder in ARCHES.values()}
    for src in (rt / 'lib/wine').iterdir():
        dest = wine / src.name
        if src.name not in arches:
            dest.symlink_to(src)
            continue
        dest.mkdir()
        for item in src.iterdir():
            if item.name == 'ntdll.dll':
                shutil.copyfile(item, dest / item.name)
            elif item.name.lower() not in OURS:
                (dest / item.name).symlink_to(item)
        for name in OURS:
            # 和 dlls/build.sh 一样，同名的 .rc 一起链
            out, source, parts = dest / name, DLLS / name, []
            if source.with_suffix('.rc').is_file():
                parts.append(tmp / (src.name + '.o'))
                subprocess.run([arches[src.name] + '-windres', '-O', 'coff', '-o', parts[-1], source.with_suffix('.rc')], check=True)
            cc(arches[src.name], out, '-shared', '-Wl,--kill-at', '-Wl,--disable-auto-image-base', source.with_suffix('.c'), *parts)
            subprocess.run([sys.executable, '-I', ROOT / 'base/d3d12/mark_builtin.py', out], check=True, stdout=subprocess.DEVNULL)
    return wine


class Echo(BaseHTTPRequestHandler):
    protocol_version = 'HTTP/1.1'

    def do_GET(self):
        body = ('加的头 ' + self.headers.get('X-Added', '没有')).encode()
        self.send_response(200)
        self.send_header('Content-Type', 'text/plain; charset=utf-8')
        self.send_header('Content-Length', str(len(body)))
        if self.path == '/cookie':
            self.send_header('Set-Cookie', 'a=1; Expires=Wed, 01 Jan 2070 00:00:00 GMT; Path=/')
            self.send_header('Set-Cookie', 'b=2; Path=/')
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *args):
        pass


def servers(tmp):
    """本机的两个服务，https 那个的证书是当场自己签的，谁也不认。"""
    ports = []
    for bad in (False, True):
        server = ThreadingHTTPServer(('127.0.0.1', 0), Echo)
        if bad:
            subprocess.run(['/usr/bin/openssl', 'req', '-x509', '-newkey', 'rsa:2048', '-nodes', '-days', '2', '-subj', '/CN=bad.localhost',
                            '-keyout', tmp / 'bad.key', '-out', tmp / 'bad.pem'], check=True, capture_output=True)
            context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
            context.load_cert_chain(tmp / 'bad.pem', tmp / 'bad.key')
            server.socket = context.wrap_socket(server.socket, server_side=True)
        server.handle_error = lambda *args: None
        threading.Thread(target=server.serve_forever, daemon=True).start()
        ports.append(str(server.server_port))
    return ports


def run(base, wine, tmp, name, bits, args):
    home = tmp / (name + bits)
    probe = home / 'base/drive_c/probe'
    stage = home / 'stage'
    probe.mkdir(parents=True)
    stage.mkdir()
    (probe / 'WebView2Loader.dll').write_bytes(b'Keainie')
    cc(ARCHES[bits][0], probe / 'probe.exe', '-municode', '-Wno-unused', '-I', DLLS / 'webview', TESTS / (name + '.c'))
    env = {k: v for k, v in os.environ.items() if not k.startswith(('KEAINIE_', 'WEBVIEW2_', 'DYLD_'))}
    env.update(KEAINIE_BASE_HEADLESS='1', KEAINIE_BASE_ONE_DISPLAY='1', KEAINIE_BASE_PRINT_TEST='1',
               KEAINIE_BASE_OPEN_TEST='1', KEAINIE_BASE_LANG='en-US', KEAINIE_HOME=str(home), KEAINIE_BASE_HOME=str(home / 'base'),
               KEAINIE_BASE_RT=str(wine.parents[1]), KEAINIE_BASE_STAGE=str(stage), TMPDIR=str(home))
    cmd = [base, '--ntdll-start', wine / 'x86_64-windows/ntdll.dll', probe / 'probe.exe', *args]
    got = subprocess.run(cmd, env=env, cwd=home, stdin=subprocess.DEVNULL, capture_output=True, text=True, timeout=90)
    if got.returncode:
        print(got.stdout, got.stderr[-3000:], file=sys.stderr)
        raise SystemExit(f'{name} {bits} 位退出码 {got.returncode}')
    return got.stdout


def main():
    args = [a for a in sys.argv[1:] if a != '--write']
    base, rt, names = Path(args[0]).resolve(), Path(args[1]).resolve(), args[2:]
    bad = 0
    with tempfile.TemporaryDirectory(prefix='more-', dir=os.environ.get('KEAINIE_NIGHT_TMPDIR')) as folder:
        tmp = Path(folder).resolve()
        wine = runtime(tmp, rt)
        ports = servers(tmp) if 'webview-site' in names else []
        for name in names:
            path = TESTS / (name + '.txt')
            for bits in ARCHES:
                got = run(base, wine, tmp, name, bits, {'webview-site': ports, 'webview-disk': [str(tmp / (name + bits))]}.get(name, []))
                if '--write' in sys.argv and bits == '64':
                    path.write_text(got)
                want, lines = path.read_text().splitlines(), got.splitlines()
                off = [(a, b) for a, b in zip(want, lines) if a != b]
                for a, b in off:
                    print(f'  该是 {a}\n  得到 {b}')
                good = not off and len(want) == len(lines)
                bad += not good
                print(f'{name} {bits} 位 {len(lines) - len(off)}/{len(want)}{"" if good else " 不符"}', flush=True)
    raise SystemExit(bool(bad))


if __name__ == '__main__':
    main()
