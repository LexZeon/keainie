#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""B240。在仓库根运行。默认验拼好的 rt，也能给本轮编的目录。只改自己的临时 C 盘。"""
import argparse
import base64
import csv
import gzip
import hashlib
import io
import os
from pathlib import Path
import shutil
import subprocess
import tarfile
import tempfile
import threading
import zipfile
import zlib
from http.server import BaseHTTPRequestHandler, HTTPServer

ROOT = Path(__file__).resolve().parents[2]
TARGET = ROOT / "target-cx"


def loopback(run):
    """只在允许回环连接的机器上加 --loop。只请求本脚本自己的临时服务。"""
    class Server(HTTPServer):
        def server_bind(self):
            self.socket.bind(self.server_address)
            self.server_address = self.socket.getsockname()

    class Handler(BaseHTTPRequestHandler):
        def log_message(self, *args):
            pass

        def do_HEAD(self):
            self.do_GET()

        def do_GET(self):
            status = {"/go": 302, "/?ok": 200, "/?huge": 200, "/?short": 200, "/missing": 404}.get(self.path, 400)
            self.send_response(status)
            if status == 302:
                self.send_header("Location", "/?ok")
            if self.path == "/?huge":
                # 32 位装不下的长度。发完全零，不落盘。
                self.send_header("Content-Length", str((1 << 32) + 3))
                self.end_headers()
                for _ in range(1 << 12):
                    self.wfile.write(bytes(1 << 20))
            else:
                self.send_header("Content-Length", "5" if self.path == "/?short" else "3")
                self.end_headers()
            if self.command == "GET":
                self.wfile.write(b"abc")

    with Server(("127.0.0.1", 0), Handler) as server:
        url = f"http://127.0.0.1:{server.server_address[1]}"
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        try:
            assert run("curl", "-fsSL", url + "/go") == b"abc"
            assert run("curl", "-fsS", url + "?ok#part") == b"abc"
            assert run("curl", "-f", url + "/missing", code=22) == b""
            assert b"200" in run("curl", "-I", url + "/?ok")
            run("curl", "-sS", "-o", "NUL", url + "/?short", code=18)
            run("curl", "-sS", "-o", "NUL", url + "/?huge")
        finally:
            server.shutdown()
            thread.join()


def suite(args, arch, home):
    env = dict(os.environ, KEAINIE_BASE_HEADLESS="1", KEAINIE_BASE_ONE_DISPLAY="1",
               KEAINIE_BASE_RT=str(args.rt), KEAINIE_HOME=str(home), TMPDIR=str(home),
               KEAINIE_BASE_LANG="zh-CN")
    for name in ("KEAINIE_BASE_HOME", "KEAINIE_BASE_BATCH", "KEAINIE_BASE_PASTEBOARD"):
        env.pop(name, None)
    system = args.rt / "lib/wine"
    count = 0

    def run(tool, *params, code=0, data=b""):
        nonlocal count
        name = f"{arch}-windows/{tool}.exe"
        exe = args.tools / name if args.tools and (args.tools / name).exists() else system / name
        if tool == "systools-clip":
            exe = home / "systools-clip.exe"
        # 用文件而非管道接出入，连 WMIC 的 UTF-16 文件输出一起验。
        text, result = home / "stdin", home / "stdout"
        text.write_bytes(data)
        with text.open("rb") as src, result.open("wb") as dst:
            proc = subprocess.run([args.host, "--ntdll-start", system / "x86_64-windows/ntdll.dll", exe, *params],
                                  cwd=home, env=env, stdin=src, stdout=dst, stderr=subprocess.PIPE, timeout=30)
        if code is None:
            print(f"{arch} {tool} {params[0]} 退出状态 {proc.returncode}")
        elif proc.returncode != code:
            raise AssertionError((arch, tool, params, proc.returncode, code, proc.stderr[-400:]))
        else:
            count += 1
        return result.read_bytes()

    # 微软 where。以 /q 开始，等 C 盘初始化后再造样本。
    assert run("where", "/q", "cmd") == b""
    assert run("where", "/q", "absent-240.no", code=1) == b""
    assert b'\\cmd.exe"' in run("where", "/f", "$PATH:cmd.exe").lower()
    c = home / "base/drive_c"
    src = c / "src"
    (src / "空").mkdir(parents=True)
    (src / "中文").mkdir()
    doc = src / "中文/文 件.txt"
    doc.write_bytes("Alpha test\r\nBeta\r\n中文\r\n".encode())
    (src / "a.bin").write_bytes(bytes(range(256))*257)
    path = r"C:\src\中文\文 件.txt"
    assert run("where", "/r", r"C:\src", "*.txt").decode().strip() == path
    assert path in run("where", "/t", r"C:\src\中文:*.txt").decode()
    assert run("where", r"C:\src\a.bin").decode().strip() == r"C:\src\a.bin"

    if args.cmd:
        # 沙盒外才测 cmd 的查找、管道和批处理退出值。散装产物放临时 C 盘，
        # 完整运行时则直接按环境的 PATH 找，不能靠测试目录把缺件补齐。
        prefix = ""
        if args.tools:
            tools = c / "tools"
            tools.mkdir()
            for file in (args.tools / f"{arch}-windows").glob("*.exe"):
                shutil.copyfile(file, tools / file.name)
            prefix = "set PATH=C:\\tools;%PATH%\r\n"
        script = ("@echo off\r\n" + prefix +
                  "where /q choice.exe || exit /b 41\r\n"
                  "where /q missing240.no && exit /b 42\r\n"
                  "echo abc|findstr /x abc >nul || exit /b 43\r\n"
                  "choice /c AB /t 0 /d B >nul\r\nexit /b %errorlevel%\r\n")
        (c / "check.cmd").write_bytes(script.encode("ascii"))
        run("cmd", "/d", "/c", r"C:\check.cmd", code=2)
    if args.service:
        # 只查一个未登记的名字。输出实测值，等真机对照后再断言。
        run("sc", "query", "KeainieQuestion240Missing", code=None)

    # 微软 tasklist、whoami、reg、attrib、ipconfig。只操作本次建立的文件和键。
    tasks = run("tasklist", "/fi", "IMAGENAME eq tasklist.exe", "/fo", "csv", "/nh")
    assert b'"tasklist.exe"' in tasks.lower()
    run("taskkill", "/?")
    run("timeout", "/?")
    # 这里只记重定向时的原包状态，等真 Windows 答案再定。
    run("timeout", "/t", "0", "/nobreak", code=None)
    assert b"S-1-" in run("whoami", "/user", "/fo", "csv", "/nh")
    key = r"HKCU\Software\Systools240"
    run("reg", "add", key, "/v", "Name", "/t", "REG_SZ", "/d", "abc", "/f")
    assert b"abc" in run("reg", "query", key, "/v", "Name")
    run("reg", "delete", key, "/f")
    run("reg", "query", key, code=1)
    run("attrib", "+r", path)
    assert b"R" in run("attrib", path).split(b"C:")[0]
    run("attrib", "-r", path)
    assert b"R" not in run("attrib", path).split(b"C:")[0]
    assert run("ipconfig", "/all")

    # 微软 findstr、choice。一个输入行里命中两词不能列两次。
    assert run("findstr", "/in", "alpha test", path) == b"1:Alpha test\r\n"
    assert run("findstr", "/x", "Alpha", path, code=1) == b""
    assert run("findstr", "/n", "/c:中文", path).decode() == "3:中文\r\n"
    assert run("findstr", "/r", "^B[a-z]*$", path) == b"Beta\r\n"
    assert run("findstr", "/r", r"\<test\>", path) == b"Alpha test\r\n"
    assert run("findstr", "/v", "/b", "Alpha Beta", path).decode() == "中文\r\n"
    assert run("findstr", "/m", "/e", "test", path).decode("gbk").strip() == path
    assert run("findstr", "/c:a.b", data=b"axb\r\na.b\r\n") == b"a.b\r\n"
    assert run("findstr", "/s", "/m", "Beta", r"C:\src\*.txt").decode("gbk").strip() == path
    assert run("findstr", "/s", "/n", "中文", r"C:\src\*.txt").decode() == path + ":3:中文\r\n"
    (src / "中文/文本.gbk").write_bytes("中文\r\n".encode("gbk"))
    assert run("findstr", "/s", "中文", r"C:\src\*.gbk").decode() == "C:\\src\\中文\\文本.gbk:中文\r\n"
    (src / "中文/文本.gbk").unlink()
    assert run("findstr", "/x", "中文", data="中文\r\n".encode("utf-8-sig")).decode("utf-8-sig") == "中文\r\n"
    assert run("findstr", "/x", "中文", data="中文\r\n".encode("gbk")).decode("gbk") == "中文\r\n"
    run("findstr", "Beta", r"C:\src\*.absent", code=1)
    dirs = r"/d:C:\src\空;C:\src\中文"
    assert run("findstr", dirs, "/m", "Beta", "*.txt").decode("gbk").strip() == path
    run("findstr", r"/d:C:\src\空", "/m", "Beta", "*.txt", code=1)
    (c / "files").write_bytes((path + "\r\n").encode("utf-8-sig"))
    (c / "words").write_bytes("Alpha test\r\n中文\r\n".encode("utf-8-sig"))
    assert run("findstr", "/l", "/x", r"/g:C:\words", r"/f:C:\files").decode() == "Alpha test\r\n中文\r\n"
    run("findstr", r"/g:C:\missing", path, code=2)
    run("choice", "/t", "0", "/d", "n", code=2)
    assert run("choice", "/n", "/cs", "/c", "aA", data=b"A", code=2) == b"A\r\n"
    assert "选" in run("choice", "/m", "选", "/c", "123", "/t", "0", "/d", "3", code=3).decode()
    run("choice", "/t", "0", "/d", "X", code=255)
    run("choice", "/t", "10000", "/d", "Y", code=255)
    run("clip", data="中文\r\n".encode())

    tool = "i686" if arch == "i386" else arch
    subprocess.run([f"{tool}-w64-mingw32-gcc", "-Wall", "-Wextra", "-Werror", "-Os", "-municode", "-s",
                    ROOT / "base/tests/systools-clip.c", "-o", home / "systools-clip.exe"], check=True, env=env)
    for encoding in ("utf-8", "utf-16", "gbk"):
        run("systools-clip", data="中文\r\n".encode(encoding))
    if args.cross:
        run("clip", data="中文\r\n".encode())
        run("systools-clip", "read")

    # curl 的 file 协议和错误码，默认不依赖网络。netsh 只比接口数，不保存地址。
    local = "file:///C:/src/a.bin"
    assert run("curl", "-fsSL", local) == (src / "a.bin").read_bytes()
    run("curl", "--silent", "-o", r"C:\got", local)
    assert (c / "got").read_bytes() == (src / "a.bin").read_bytes()
    run("curl", "-s", "file:///C:/missing", code=37)
    run("curl", "-s", "-o", r"C:\missing\out", local, code=23)
    run("curl", "-s", "unknown://unused", code=1)
    run("curl", "-s", "-O", "file:///C:/NUL", code=23)
    if args.loop:
        loopback(run)
    assert len(run("netsh", "interface", "show", "interface").splitlines()) >= 2
    assert len(run("netsh", "interface", "ipv4", "show", "addresses").splitlines()) >= 2
    run("netsh", "interface", "ipv4", "show", "interfaces", "interface=Absent240", code=1)
    assert b"SCHEME_BALANCED" in run("powercfg", "/aliases")
    assert b"S3=0" in run("powercfg", "/a")

    # 微软 certutil。对照独立摘要、证书首尾、跨 64 KiB、空输入和失败后原件。
    binary = r"C:\src\a.bin"
    raw = (src / "a.bin").read_bytes()
    for alg in ("MD5", "SHA1", "SHA256", "SHA384", "SHA512"):
        digest = hashlib.new(alg, raw).hexdigest()
        assert digest in run("certutil", "-hashfile", binary, alg).decode().splitlines()
    run("certutil", "-hashfile", binary, "BAD", code=1)
    (c / "empty").touch()
    for source, expected in [(binary, raw), (r"C:\empty", b""), (path, doc.read_bytes())]:
        run("certutil", "-f", "-encode", source, r"C:\b64")
        encoded = (c / "b64").read_bytes().splitlines()
        assert encoded[0] == b"-----BEGIN CERTIFICATE-----" and encoded[-1] == b"-----END CERTIFICATE-----"
        assert base64.b64decode(b"".join(encoded[1:-1]), validate=True) == expected
        run("certutil", "-decode", r"C:\b64", r"C:\back", "-f")
        assert (c / "back").read_bytes() == expected
    run("certutil", "-encode", path, r"C:\back", code=1)
    assert (c / "back").read_bytes() == doc.read_bytes()
    run("certutil", "-f", "-encode", binary, binary, code=1)
    assert (src / "a.bin").read_bytes() == raw

    for switch, newline in [("-nocrlf", b""), ("-nocr", b"\n")]:
        run("certutil", "-f", switch, "-encodehex", binary, r"C:\hex", "12")
        assert (c / "hex").read_bytes().lower() == raw.hex().encode() + newline
        run("certutil", "-f", "-decodehex", r"C:\hex", r"C:\back", "12")
        assert (c / "back").read_bytes() == raw
    (c / "hex").write_bytes(b"00 21 7b ff")
    run("certutil", "-f", "-decodehex", r"C:\hex", r"C:\back", "4")
    assert (c / "back").read_bytes() == bytes.fromhex("00 21 7b ff")

    # 微软 robocopy 的 0、1、2、3、8，xcopy 的 0、1。
    pair = (r"C:\src", r"C:\dst")
    flags = ("/e", "/r:0", "/w:0", "/np", "/njh", "/njs")
    run("robocopy", *pair, *flags, "/l")
    assert not (c / "dst").exists()
    run("robocopy", *pair, *flags, code=1)
    assert (c / "dst/空").is_dir() and (c / "dst/中文/文 件.txt").read_bytes() == doc.read_bytes()
    run("robocopy", *pair, *flags)
    (c / "dst/extra").write_bytes(b"keep")
    run("robocopy", *pair, *flags, code=2)
    (c / "dst/a.bin").unlink()
    run("robocopy", *pair, *flags, code=3)
    assert (c / "dst/a.bin").read_bytes() == raw
    run("robocopy", *pair, "/mir", code=8)
    assert (c / "dst/extra").read_bytes() == b"keep"
    run("robocopy", pair[0], r"C:\src\bad", "/e", code=8)
    run("robocopy", r"C:\missing", pair[1], "/r:0", code=8)
    run("robocopy", pair[0], r"C:\sel", "*.txt", "/s", "/xf", "no", code=1)
    assert not (c / "sel/空").exists() and not (c / "sel/a.bin").exists()
    run("robocopy", pair[0], r"C:\skip", "/e", "/xd", "中文", "/xf", "*.bin")
    assert (c / "skip/空").is_dir() and not (c / "skip/中文").exists() and not (c / "skip/a.bin").exists()
    run("robocopy", *pair, *flags, "/xx")
    # 微软 robocopy。目标已有较旧和较新文件时按 /xn、/xo 筛选。
    (c / "times").mkdir()
    earlier = (c / "times/a.bin")
    earlier.write_bytes(b"original")
    stamp = (src / "a.bin").stat().st_mtime
    for flag, delta in [("/xn", -120), ("/xo", 120)]:
        os.utime(earlier, (stamp + delta, stamp + delta))
        run("robocopy", pair[0], r"C:\times", "*.bin", flag)
        assert earlier.read_bytes() == b"original"
    run("robocopy", pair[0], r"C:\times", "*.bin", code=1)
    assert earlier.read_bytes() == raw
    run("robocopy", pair[0], r"C:\small", "/s", "/max:100", code=1)
    assert (c / "small/中文/文 件.txt").exists() and not (c / "small/a.bin").exists()
    run("attrib", "+h", r"C:\src\空", "/d")
    run("robocopy", pair[0], r"C:\attrs", "/e", "/dcopy:DA", code=1)
    assert b"H" in run("attrib", r"C:\attrs\空", "/d").split(b"C:")[0]
    run("attrib", "-h", r"C:\src\空", "/d")
    run("robocopy", pair[0], r"C:\attrs", "/e", "/l")
    assert b"H" in run("attrib", r"C:\attrs\空", "/d").split(b"C:")[0]
    run("xcopy", pair[0], r"C:\xc", "/e", "/i", "/y")
    assert (c / "xc/a.bin").read_bytes() == raw
    run("attrib", "+r", r"C:\xc\a.bin")
    run("xcopy", binary, r"C:\xc", "/r", "/l", "/y")
    assert b"R" in run("attrib", r"C:\xc\a.bin").split(b"C:")[0]
    run("attrib", "-r", r"C:\xc\a.bin")
    run("xcopy", r"C:\src\*.missing", r"C:\xc", "/y", code=1)

    # 微软 fsutil、icacls、wmic、systeminfo、schtasks query。禁用任务，无触发器。
    run("fsutil", "file", "createnew", r"C:\blank", "4097")
    run("fsutil", "file", "createnew", r"C:\blank", "1", code=1)
    assert (c / "blank").read_bytes() == bytes(4097)
    assert b"C:\\" in run("fsutil", "fsinfo", "drives")
    assert b"Fixed Drive" in run("fsutil", "fsinfo", "drivetype", "C:")
    vol = run("fsutil", "fsinfo", "volumeinfo", "C:\\")
    assert b"File System Name" in vol and b"Max Component Length" in vol
    run("fsutil", "file", "createnew", r"C:\overflow", "9223372036854775808", code=1)
    assert not (c / "overflow").exists()
    assert len(run("fsutil", "volume", "diskfree", "C:").splitlines()) == 3
    assert b"(F)" in run("icacls", path)
    run("icacls", pair[0], "/verify", "/t")
    assert path in run("icacls", pair[0], "/t", "/findsid", "*S-1-5-18").decode()
    assert path in run("icacls", r"C:\src\*", "/t", "/findsid", "SYSTEM", "/q").decode()
    assert path in run("icacls", r"C:\src\中文\*.txt").decode()
    run("icacls", r"C:\src\*.absent", code=1)
    run("icacls", r"C:\missing", code=1)
    assert "Version=" in run("wmic", "os", "get", "Version", "/value").decode("utf-16")
    fields = run("wmic", "os", "get", "Version,Caption", "/value").decode("utf-16")
    assert "Version=" in fields and "Caption=" in fields
    all_os = run("wmic", "path", "Win32_OperatingSystem", "get", "/value").decode("utf-16")
    assert all(field in all_os for field in fields.splitlines() if field)
    rows = list(csv.reader(io.StringIO(run("systeminfo", "/fo", "csv").decode())))
    assert len(rows) == 2 and len(rows[0]) == len(rows[1]) and rows[1][2]
    for label, value in zip(*rows):
        if label.startswith("Virtual Memory:") and value:
            assert value.split()[0].isdigit() and value.endswith(" MB")
    assert len(run("systeminfo", "/fo", "csv", "/nh").splitlines()) == 1
    assert len(run("systeminfo", "/fo", "table").splitlines()) == 2
    assert b"OS Version" in run("systeminfo", "/fo", "list")
    (c / "task.xml").write_text('<Task xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">'
                               '<Settings><Enabled>false</Enabled></Settings><Actions><Exec>'
                               '<Command>Missing240.exe</Command></Exec></Actions></Task>')
    tn = ("/tn", "中文任务240")
    run("schtasks", "/query", *tn, code=1)
    run("schtasks", "/create", *tn, "/xml", r"C:\task.xml")
    tasks = run("schtasks", "/query", "/fo", "csv", "/nh").decode()
    assert [r"\中文任务240", "", "Disabled"] in list(csv.reader(io.StringIO(tasks)))
    assert "中文任务240" in run("schtasks", "/query", *tn, "/fo", "list").decode()
    assert "中文任务240" in run("schtasks", "/query").decode()
    assert b"Missing240.exe" in run("schtasks", "/query", *tn, "/xml")
    run("schtasks", "/delete", *tn, "/f")
    run("schtasks", "/query", *tn, code=1)

    # tar(5) 的 ustar。独立工具读写，坏档、越界均失败。
    tar = r"C:\a.tar"
    run("tar", "-cf", tar, "-C", "C:\\", "src")
    assert "src/中文/文 件.txt" in run("tar", "-tf", tar).decode()
    with tarfile.open(c / "a.tar") as archive:
        assert archive.extractfile("src/a.bin").read() == raw
    # RFC 1951、1952。独立工具验生成的 gzip，三种块和头部文件名都走一遍。
    gz = r"C:\a.tgz"
    run("tar", "-czf", gz, "-C", "C:\\", "src")
    unpacked = gzip.decompress((c / "a.tgz").read_bytes())
    assert unpacked == (c / "a.tar").read_bytes()
    streamed = run("tar", "-czvf", "-", "-C", "C:\\", "src")
    assert gzip.decompress(streamed) == unpacked
    assert run("tar", "-cf", "-", "-C", "C:\\", "src") == unpacked
    assert "src/中文/文 件.txt" in run("tar", "-tf", "-", data=streamed).decode()
    (c / "pipe").mkdir()
    run("tar", "-xzf", "-", "-C", r"C:\pipe", data=run("curl", "-fsSL", "file:///C:/a.tgz"))
    assert (c / "pipe/src/a.bin").read_bytes() == raw
    run("tar", "-xf", "-", data=b"bad", code=1)
    if args.cmd:
        (c / "cmdpipe").mkdir()
        script = ("@echo off\r\n" + prefix +
                  "curl -fsSL file:///C:/a.tgz | tar -xf - -C C:\\cmdpipe\r\n"
                  "exit /b %errorlevel%\r\n")
        (c / "check.cmd").write_bytes(script.encode("ascii"))
        run("cmd", "/d", "/c", r"C:\check.cmd")
        assert (c / "cmdpipe/src/a.bin").read_bytes() == raw
    for level, strategy, kind in [(0, 0, 0), (6, zlib.Z_FIXED, 1), (9, 0, 2)]:
        z = zlib.compressobj(level, zlib.DEFLATED, 31, 8, strategy)
        packed = z.compress(unpacked) + z.flush()
        assert (packed[10] >> 1) & 3 == kind
        (c / "a.tgz").write_bytes(packed)
        assert "src/中文/文 件.txt" in run("tar", "-tzf", gz).decode()
    with gzip.open(c / "a.tgz", "wb") as out:
        out.write(unpacked)
    (c / "gunzip").mkdir()
    run("tar", "-xf", gz, "-C", r"C:\gunzip")
    assert (c / "gunzip/src/a.bin").read_bytes() == raw
    (c / "broken").mkdir()
    damaged = bytearray((c / "a.tgz").read_bytes())
    damaged[-8] ^= 1
    for bad in (damaged, damaged[:-12], damaged + b"x"):
        (c / "a.tgz").write_bytes(bad)
        run("tar", "-xzf", gz, "-C", r"C:\broken", code=1)
        assert not list((c / "broken").iterdir())
    # PKWARE APPNOTE。中央目录带注释，普通存放和 Deflate 混用。
    zip_path = r"C:\sample.zip"
    sample = c / "sample.zip"
    run("tar", "-caf", zip_path, "-C", "C:\\", r".\src", "empty")
    with zipfile.ZipFile(sample) as z:
        assert z.testzip() is None and z.read("empty") == b""
        assert z.read("./src/中文/文 件.txt") == doc.read_bytes()
        assert z.getinfo("./src/空/").is_dir()
        assert z.read("./src/a.bin") == raw
    (c / "self").mkdir()
    run("tar", "-xf", zip_path, "-C", r"C:\self")
    assert (c / "self/src/a.bin").read_bytes() == raw
    run("tar", "-caf", r"C:\auto.tar.gz", "-C", "C:\\", "src")
    assert gzip.decompress((c / "auto.tar.gz").read_bytes()) == unpacked
    run("tar", "-caf", r"C:\a.7z", "-C", "C:\\", "src", code=1)
    assert not (c / "a.7z").exists()
    (c / "PKsample").write_bytes(b"data")
    run("tar", "-cf", r"C:\pk.tar", "-C", "C:\\", "PKsample")
    assert b"PKsample" in run("tar", "-tf", r"C:\pk.tar")
    with zipfile.ZipFile(sample, "w") as z:
        z.writestr("empty/", b"")
        z.writestr("中文/sample", b"Sample240")
        z.writestr("files/data", raw, zipfile.ZIP_DEFLATED)
        z.comment = b"test"
    assert "中文/sample" in run("tar", "-tf", zip_path).decode()
    (c / "unzipped").mkdir()
    run("tar", "-xf", zip_path, "-C", r"C:\unzipped")
    assert (c / "unzipped/empty").is_dir()
    assert (c / "unzipped/中文/sample").read_bytes() == b"Sample240"
    assert (c / "unzipped/files/data").read_bytes() == raw
    sample.write_bytes(sample.read_bytes().replace(b"Sample240", b"Broken240"))
    run("tar", "-xf", zip_path, "-C", r"C:\broken", code=1)
    for name in ("../escape", "link"):
        with zipfile.ZipFile(sample, "w") as z:
            member = zipfile.ZipInfo(name)
            if name == "link":
                member.create_system = 3
                member.external_attr = 0o120777 << 16
            z.writestr(member, b"../escape")
        run("tar", "-xf", zip_path, "-C", r"C:\broken", code=1)
        assert not (c / "escape").exists() and not list((c / "broken").iterdir())
    (c / "extract").mkdir()
    unpack = ("-xf", tar, "-C", r"C:\extract")
    run("tar", *unpack)
    assert (c / "extract/src/中文/文 件.txt").read_bytes() == doc.read_bytes()
    # tar(1) 默认覆盖。解过的包再解一遍，改过的内容换回来。只读的和同名的目录不动。
    copied = c / "extract/src/中文/文 件.txt"
    copied.write_bytes(b"changed")
    run("tar", *unpack)
    assert copied.read_bytes() == doc.read_bytes()
    copied.unlink()
    copied.mkdir()
    run("tar", *unpack, code=1)
    copied.rmdir()
    # 从正常包只改首字节，单独验证校验和。
    (c / "a.tar").write_bytes(b"X" + (c / "a.tar").read_bytes()[1:])
    run("tar", "-tf", tar, code=1)
    for item in ("../escape", "C:/escape", "bad:stream"):
        with tarfile.open(c / "a.tar", "w", format=tarfile.USTAR_FORMAT) as archive:
            archive.addfile(tarfile.TarInfo("first"))
            archive.addfile(tarfile.TarInfo(item))
        run("tar", *unpack, code=1)
        assert not (c / "escape").exists() and not (c / "extract/first").exists()
    # tar(5) pax。Python 默认的长名字、中文名和带小数的时间，覆盖路径也要校验。
    longname = "中文" * 25 + ".txt"
    (c / longname).write_bytes(b"long")
    run("tar", "-cf", r"C:\long.tar", "-C", "C:\\", longname)
    with tarfile.open(c / "long.tar") as archive:
        assert archive.extractfile(longname).read() == b"long"
    with tarfile.open(c / "long.tar", "w", format=tarfile.PAX_FORMAT) as archive:
        member = tarfile.TarInfo(longname)
        member.mtime = 1000000000.25
        member.size = 4
        archive.addfile(member, io.BytesIO(b"paxx"))
    run("tar", "-xf", r"C:\long.tar", "-C", r"C:\extract")
    assert (c / "extract" / longname).read_bytes() == b"paxx"
    # 只改一个字段，和上面已成功解包的同一份样本比。
    sample = (c / "long.tar").read_bytes()
    for invalid in (b"00000", b"9999999999999999999", b"5 a=b"):
        (c / "long.tar").write_bytes(sample[:512] + invalid + sample[512+len(invalid):])
        run("tar", "-tf", r"C:\long.tar", code=1)
    with tarfile.open(c / "long.tar", "w", format=tarfile.PAX_FORMAT) as archive:
        archive.addfile(tarfile.TarInfo("first"))
        member = tarfile.TarInfo("ordinary")
        member.pax_headers["path"] = "../escape"
        archive.addfile(member)
    run("tar", "-xf", r"C:\long.tar", "-C", r"C:\extract", code=1)
    assert not (c / "escape").exists() and not (c / "extract/first").exists()
    # git archive 的全局头、GNU 的长名字。解两遍都答 0，长名字不能截断。
    deep = "/".join(["长" * 20] * 3) + "/end.txt"
    for form in (tarfile.PAX_FORMAT, tarfile.GNU_FORMAT):
        head = {"comment": "0" * 40} if form == tarfile.PAX_FORMAT else None
        with tarfile.open(c / "long.tar", "w", format=form, pax_headers=head) as archive:
            member = tarfile.TarInfo(deep)
            member.size = 4
            archive.addfile(member, io.BytesIO(b"form"))
        for _ in range(2):
            run("tar", "-xf", r"C:\long.tar", "-C", r"C:\extract")
            assert (c / "extract" / deep).read_bytes() == b"form"
        (c / "extract" / deep).unlink()
    # 链接真建，指到外面的也照建，经过它的不往里放、报名字答 1，前后的文件照解（nt-answers/tarlinks.c）。解两遍，第二遍名字上都有东西。
    for form in (tarfile.PAX_FORMAT, tarfile.GNU_FORMAT):
        with tarfile.open(c / "long.tar", "w", format=form) as archive:
            for name, target in (("first", ""), ("hard", "first"), ("link", "../" * 40 + "escape"), ("link/last", "")):
                member = tarfile.TarInfo(name)
                if target:
                    member.type = tarfile.LNKTYPE if name == "hard" else tarfile.SYMTYPE
                    member.linkname = target
                archive.addfile(member)
        assert run("tar", "-tf", r"C:\long.tar").split() == [b"first", b"hard", b"link", b"link/last"]
        for _ in range(2):
            run("tar", "-xf", r"C:\long.tar", "-C", r"C:\extract", code=1)
            assert (c / "extract/first").samefile(c / "extract/hard") and (c / "extract/link").is_symlink()
            assert not (c / "extract/link").exists() and not (c / "escape").exists()
            assert not [left for left in (c / "extract").iterdir() if left.name.startswith((".keainie", "link.", "hard."))]
    # 重名的是指向外面的链接时，换掉链接本身，外面的文件不动。
    outside = home / "outside"
    outside.write_bytes(b"keep")
    (c / "extract/first").unlink()
    (c / "extract/first").symlink_to(outside)
    run("tar", "-xf", r"C:\long.tar", "-C", r"C:\extract", code=1)
    assert outside.read_bytes() == b"keep" and not (c / "extract/first").is_symlink()
    print(f"{arch} {count} 次启动通过")


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--rt", type=Path, default=ROOT / "rt")
    parser.add_argument("--tools", type=Path, help="有两个 *-windows 目录的编译产物")
    parser.add_argument("--host", type=Path, help="编好的 keainie-base")
    parser.add_argument("--loop", action="store_true", help="另测本地 HTTP 回环")
    parser.add_argument("--cmd", action="store_true", help="另测 cmd 的命令查找、管道和退出码")
    parser.add_argument("--service", action="store_true", help="另记 sc 查不存在的服务的退出码")
    parser.add_argument("--cross", action="store_true", help="另测跨进程剪贴板")
    args = parser.parse_args()
    args.rt = args.rt.resolve()
    args.host = (args.host or args.rt / "bin/keainie-base").resolve()
    if args.tools:
        args.tools = args.tools.resolve()
    TARGET.mkdir(exist_ok=True)
    for arch in ("x86_64", "i386"):
        with tempfile.TemporaryDirectory(dir=TARGET, prefix="systools-") as d:
            suite(args, arch, Path(d))
