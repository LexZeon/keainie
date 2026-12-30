# SPDX-License-Identifier: LGPL-2.1-or-later
"""在仓库根目录运行。默认只测离线部分，--loop 另起自己的回环服务，--tls 加一张临时自签证书。"""
import argparse
import errno
import gzip
import os
from pathlib import Path
import shutil
import socket
import ssl
import subprocess
import tempfile
import threading
import time
import zlib
from contextlib import contextmanager
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

ROOT = Path.cwd()
TARGET = ROOT / "target-cx"
RT = ROOT / "rt"
PROBES = ROOT / "tools/nt-answers"


class Server(ThreadingHTTPServer):
    # HTTPServer 默认取主机名会查 DNS。只绑定数字地址，不查名字。
    def server_bind(self):
        self.socket.bind(self.server_address)
        self.server_address = self.socket.getsockname()
        self.server_name, self.server_port = self.server_address


class Reply(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, *args):
        pass

    def do_GET(self):
        try:
            self.respond()
        except (BrokenPipeError, ConnectionResetError):
            pass

    do_POST = do_GET

    def respond(self):
        body = b"hello world"
        code, headers = 200, {}
        if self.path == "/slow":
            time.sleep(0.6)
        if self.path in ("/303", "/never", "/limit"):
            code = 302 if self.path != "/303" else 303
            headers["Location"] = "/limit" if self.path == "/limit" else "/final"
            body = b"redirect"
        if self.path == "/final" and (self.command != "GET" or "Content-Length" in self.headers):
            code = 400
        if self.path in ("/chunks", "/gzip", "/raw", "/deflate"):
            encoding = "deflate" if self.path == "/deflate" else "gzip"
            if self.path != "/raw" and encoding not in self.headers.get("Accept-Encoding", ""):
                code = 400
            headers["Content-Encoding"] = encoding
            body = zlib.compress(body) if encoding == "deflate" else gzip.compress(body, mtime=0)
        if self.path == "/chunks":
            headers["Transfer-Encoding"] = "chunked"
            body = b"".join(b"%x\r\n" % len(p) + p + b"\r\n" for p in (body[:5], body[5:])) + b"0\r\n\r\n"
        else:
            headers["Content-Length"] = str(len(body))
        self.send_response(code)
        for key, value in headers.items():
            self.send_header(key, value)
        self.send_header("Connection", "close")
        self.end_headers()
        if self.path == "/body":
            time.sleep(0.6)
        self.wfile.write(body)


@contextmanager
def serve(directory, tls=False):
    with Server(("127.0.0.1", 0), Reply) as server:
        if tls:
            config = directory / "tls.cnf"
            config.write_text("[req]\ndistinguished_name=dn\nprompt=no\nx509_extensions=ext\n"
                              "[dn]\nCN=127.0.0.1\n[ext]\nsubjectAltName=IP:127.0.0.1\n")
            cert, key = directory / "test.pem", directory / "key.pem"
            subprocess.run(["openssl", "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "1",
                            "-config", config, "-keyout", key, "-out", cert], check=True, cwd=directory)
            context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
            context.load_cert_chain(cert, key)
            server.socket = context.wrap_socket(server.socket, server_side=True)
        thread = threading.Thread(target=server.serve_forever)
        thread.start()
        try:
            yield str(server.server_port)
        finally:
            server.shutdown()
            thread.join()


def refuses():
    """这台 Mac 连没人听的端口会不会马上被回绝。防火墙开着隐身模式时一直没有回音，底座也就没得说。"""
    with socket.socket() as bound, socket.socket() as other:
        bound.bind(("127.0.0.1", 0))
        other.settimeout(1)
        return other.connect_ex(bound.getsockname()) == errno.ECONNREFUSED


def check(work, args):
    debug = TARGET / "x86_64-apple-darwin/debug"
    out = max((debug / "build").rglob("winemac.so"), key=lambda p: p.stat().st_mtime).parent
    for path in (debug / "keainie-base", debug / "libbase_host.dylib", *out.glob("*.so")):
        shutil.copy2(path, work)
    base = [work / "keainie-base", "--ntdll-start", RT / "lib/wine/x86_64-windows/ntdll.dll"]
    home = work / "home"
    home.mkdir()
    os.environ.update(KEAINIE_HOME=str(home), KEAINIE_BASE_RT=str(RT), KEAINIE_BASE_LANG="en-US",
                      KEAINIE_BASE_HEADLESS="1", KEAINIE_BASE_ONE_DISPLAY="1", TMPDIR=str(work))
    for key in ("KEAINIE_BASE_HOME", "KEAINIE_BASE_BATCH"):
        os.environ.pop(key, None)

    def run(exe, *params, expected=()):
        p = subprocess.run([*base, exe, *params], check=True, cwd=work, timeout=25, text=True, stdout=subprocess.PIPE)
        print(p.stdout, end="", flush=True)
        for line in expected:
            if line not in p.stdout:
                raise RuntimeError(f"{exe.name} 缺少 {line}")
        if exe.name == "netflags.exe" and p.stdout.count("e=0 loop=1 wrong=0") != 18:
            raise RuntimeError("网卡组合没答全")
        if "wrong=1" in p.stdout:
            raise RuntimeError("网卡地址链和标志不符")

    for tool, arch in (("x86_64", "x86_64"), ("i686", "i386")):
        print(arch, flush=True)
        cc = [tool + "-w64-mingw32-gcc", "-O1", "-Wall", "-Werror", "-static"]
        for test, libs in (("netflags", "-ldnsapi -liphlpapi -lws2_32"), ("netdns", "-ldnsapi"),
                           ("netstore", "-lwininet"), ("netweb", "-lwinhttp"), ("netsel", "-lws2_32")):
            subprocess.run([*cc, "-o", work / (test + ".exe"), PROBES / (test + ".c"), *libs.split()], check=True)
        run(work / "netflags.exe", "local", expected=("Query/sub.localhost/1\te=0 type=1 loop=1 wide=1",
            "Loop/0/9f\tu=0,0 p=5,2 name=1 flags=185 index6=1 compartment=1 metric=75,75",
            "Gaa/999/0\te=87", "Query/localhost/1\te=0 type=1 loop=1 wide=1", "Query/LOCALHOST./28\te=0 type=28 loop=1 wide=1"))
        run(work / "netdns.exe")
        run(work / "netstore.exe", expected=("Cookie/http\te=0 plain=1 secure=0 hidden=0",
            "Cookie/https\te=0 plain=1 secure=1 hidden=0", "Cookie/all\te=0 plain=1 secure=1 hidden=1",
            "Cache/short\tbad=0", "Cache/read\tsize=6 same=1 first=1", "Cache/delete\tok=1 found=0"))
        web = work / "netweb.exe"
        run(web, expected=("Web/timeout\te=87", "Web/query\te=0 mode=3 n=4", "Web/receive\te=0 ms=2000"))
        source = work / "response.c"
        with source.open("w") as out_file:
            subprocess.run(["python3", "base/tests/net-response.py", "wine/src/dlls"], stdout=out_file, check=True)
        subprocess.run([*cc, "-DZ_SOLO", "-DFAR=", "-Iwine/src/libs/zlib", "-o", work / "response.exe",
                        source, f"wine/build/libs/zlib/{arch}-windows/libz.a"], check=True)
        run(work / "response.exe")
        if args.loop:
            refused = ("Poll/refused\tn=1 mask=13",) if refuses() else ()
            run(work / "netsel.exe", expected=(*refused, "Poll/three\tn=3 masks=100,10,110",
                "Events/failed\twait=0 rc=0 mask=1", "Events/part\twait=0 rc=0 mask=1"))
            with serve(work) as port:
                run(web, port, expected=tuple(f"Web/{p}\te=0 status=200 bytes=11 match=1" for p in
                    ("303", "gzip", "deflate", "chunks")) + ("Web/never\te=0 status=302", "Web/limit\te=12156",
                    "Web/body\te=12002", "Web/slow\te=12002", "Web/raw\te=0 status=200 bytes=31 match=0"))
        if args.tls:
            with serve(work, True) as port:
                run(web, port, "tls", expected=("Web/cert\te=12175 status=0 bytes=0 match=0 secure=8",))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--loop", action="store_true")
    parser.add_argument("--tls", action="store_true")
    with tempfile.TemporaryDirectory(dir=TARGET, prefix="net-") as tmp:
        check(Path(tmp), parser.parse_args())
