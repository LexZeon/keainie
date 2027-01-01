#!/usr/bin/env python3
# SPDX-License-Identifier: LGPL-2.1-or-later
"""离线造小包，试清单、体积表、草稿收件，以及少文件、同名错版和摘要不符。"""
from contextlib import redirect_stdout, redirect_stderr
import hashlib
import os
import json
import shutil
import subprocess
from io import BytesIO, StringIO
from pathlib import Path
import tarfile
import tempfile
import unittest
from unittest.mock import patch

import package
import release


def sha(data):
    return hashlib.sha256(data).hexdigest()


def archive(path, prefix, files):
    path.parent.mkdir(parents=True, exist_ok=True)
    with tarfile.open(path, "w:xz", preset=0) as out:
        for name, data in files.items():
            member = tarfile.TarInfo(prefix + "/" + name)
            member.size = len(data)
            out.addfile(member, BytesIO(data))
    value = sha(path.read_bytes())
    Path(str(path) + ".sha256").write_text(f"{value}  {path.name}\n")
    return value


class Release(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.addCleanup(os.chdir, os.getcwd())
        os.chdir(tmp.name)

    def test_inventory(self):
        entries = package.inventory(mesa=True)
        # 自己写的库一加就会编进包里，清单跟着登，不然正式拼包才知道
        for source in (release.HERE / "dlls").glob("*.c"):
            for arch in package.BINS:
                self.assertIn(f"lib/wine/{arch}/{source.stem}.dll", entries)
        root = Path(release.BASE)
        for name in entries:
            path = root / name
            path.parent.mkdir(exist_ok=True, parents=True)
            path.write_bytes(b"x")
        (root / "bin/keainie-base").chmod(0o755)
        (root / "keainie-runtime.json").write_text(
            '{"id":"keainie-base-0.1.1","kind":"base","version":"0.1.1","entry":"bin/keainie-base"}')
        (root / package.SEED).write_bytes(b"KNFIRST1test")
        package.prepare(root)
        with redirect_stdout(StringIO()):
            package.check(root, True)
        for name in ("bin/webview.so", "lib/wine/i386-windows/webview2loader.dll",
                     "lib/wine/i386-windows/embeddedbrowserwebview.dll",
                     "lib/wine/x86_64-windows/conpty.dll", "share/keainie/firstopen.bin",
                     "lib/wine/x86_64-unix/winecoreaudio.so", package.DOC + "/licenses/WebView2-SDK.txt"):
            path = root / name
            saved = path.read_bytes()
            path.unlink()
            with self.assertRaisesRegex(ValueError, "缺"):
                package.check(root, True)
            path.write_bytes(saved)
        for name in ("share/keainie/registry.seed", "bin/fixture.so", "lib/wine/x86_64-unix/wine"):
            (root / name).write_bytes(b"x")
            with self.assertRaisesRegex(ValueError, "多"):
                package.check(root, True)
            (root / name).unlink()
        old, new = Path("old.tar.xz"), Path("new.tar.xz")
        archive(old, "old", {"gone": b"gone", "bin/keainie-base": b"old"})
        archive(new, "new", {k: b"x" for k in entries})
        out = StringIO()
        with redirect_stdout(out), redirect_stderr(StringIO()):
            package.compare(old, new)
        rows = out.getvalue().splitlines()[1:]
        self.assertEqual(sum(int(row.split("\t")[3]) for row in rows), len(entries) - 7)

    def test_pack(self):
        # 照 wine.yml 的目录摆小文件。只把编译器和生成种子的程序换成替身，拼包用系统 bash。
        def put(name, data="样本"):
            path = Path(name)
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(data)

        def stub(name, body):
            put(name, "#!/bin/bash\nset -eu\n" + body + "\n")
            Path(name).chmod(0o755)

        for name in ("pack.sh", "package.py", "package-files.txt", "rust-licenses.py", "Cargo.toml",
                     "COPYING.LIB", "NOTICE", "dlls/webview/LICENSE.txt"):
            path = Path("base") / name
            path.parent.mkdir(parents=True, exist_ok=True)
            shutil.copy(release.HERE / name, path)
        shutil.copy(release.HERE.parent / "LICENSE", ".")
        shutil.copytree(release.HERE / "d3d12/licenses", "base/d3d12/licenses")
        for path in package.inventory():
            name = Path(path).name
            if name == "choice.exe":
                continue
            if path.startswith(("lib/wine/", "share/wine/")):
                put("wine/" + path)
            elif path.startswith("bin/"):
                put("host/" + name)
            elif path.startswith("lib/"):
                put("deps/" + path)
            elif "/licenses/" in path and name not in ("WebView2-SDK.txt", "ICU.txt"):
                if not (Path("base/d3d12/licenses") / name).exists():
                    put("deps/licenses/" + name)
        for name in ("AUTHORS", "LICENSE", "SOURCE.txt"):
            put("wine/share/doc/keainie-wine/" + name)
        for name in ("LICENSE", "LICENSE.OLD", "THIRD-PARTY.txt", "LICENSE-LLVM.txt", "SOURCE.txt"):
            put("dxmt/" + name)
        for folder in ("wine/share/doc/keainie-wine", "dxmt"):
            shutil.copy("base/COPYING.LIB", folder)
        for arch in package.BINS:
            for name in ("d3d10core", "d3d11", "dxgi", "winemetal"):
                put(f"dxmt/{arch}/{name}.dll")
        for path in ("dxmt/x86_64-unix/winemetal.so", "wine/share/wine/gecko/extra", "deps/SOURCE.txt",
                     "deps/lib/extra.dylib", "wine/lib/wine/i386-windows/setupx.dll16",
                     "wine/lib/wine/x86_64-unix/wine", "base/dlls/conpty.c", "icu/icu4c-79.1-sources.tgz"):
            put(path)
        for path in package.inventory(mesa=True).keys() - package.inventory().keys():
            put("mesa/" + (Path(path).name if "/licenses/" in path else path))
        put("mesa/SOURCE.txt")
        put("crate/LICENSE-MIT")
        meta = json.dumps({"packages": [dict(source="test", manifest_path="crate/Cargo.toml",
                                             name="sample", version="0", license="MIT", repository="test")]})
        stub("tools/cargo", f"""test "$1" = metadata
echo '{meta}'""")
        stub("base/icu/build.sh", """mkdir -p "$2/share/icu"
echo data > "$2/share/icu/icudt79l.dat"
echo notice > "$2/share/doc/keainie-base/licenses/ICU.txt" """)
        for script in ("dlls/build", "shell/build-console", "shell/build-powershell", "media/build"):
            stub("base/" + script + ".sh", "exit 0")
        # ADR 0407。64 位的 d3d12 换成自己写的，要盖得住借来的那份。
        stub("base/d3d12/build.sh", """for f in windows/d3d12.dll unix/d3d12.so; do
    mkdir -p "$1/x86_64-${f%/*}"
    echo ours > "$1/x86_64-$f"
done""")
        # B240。原包没有 choice，where 有旧版。生成种子前必须两种位数都换成新程序。
        stub("base/shell/build-systools.sh", """for arch in x86_64 i386; do
    for exe in choice where; do echo "new-$arch" > "$1/$arch-windows/$exe.exe"; done
done""")
        stub("host/keainie-base", """test "$1" = --pack-seed
for arch in x86_64 i386; do
    for exe in choice where; do
        grep -qx "new-$arch" "$(dirname "$0")/../lib/wine/$arch-windows/$exe.exe"
    done
done
d="$(dirname "$0")/../share/keainie"
mkdir -p "$d"
printf KNFIRST1sample > "$d/firstopen.bin" """)

        def run():
            env = dict(os.environ, PATH=str(Path("tools").absolute()) + ":" + os.environ["PATH"],
                       KEAINIE_ICU_SRC="icu", KEAINIE_HOME=str(Path("home").absolute()))
            return subprocess.run(["/bin/bash", "base/pack.sh", "wine", "deps", "dxmt", "out", "host", "mesa"],
                                  env=env, capture_output=True, text=True, errors="replace")

        extra = "wine/lib/wine/x86_64-unix/fixture.so"
        put(extra)
        failed = run()
        self.assertNotEqual(failed.returncode, 0)
        self.assertIn("fixture.so", failed.stderr)
        self.assertEqual(list(Path("out").iterdir()), [])
        Path(extra).unlink()
        done = run()
        self.assertEqual(done.returncode, 0, done.stderr)
        root = Path("out") / release.BASE
        self.assertIn(sha("样本".encode()), (root / release.DOC / "SOURCE.txt").read_text())
        for part in ("windows/d3d12.dll", "unix/d3d12.so"):
            self.assertEqual((root / "lib/wine" / ("x86_64-" + part)).read_text(), "ours\n")
        self.assertNotEqual(run().returncode, 0)
        with redirect_stdout(StringIO()):
            package.check(root, True)

    def test_collect(self):
        # 用本地样本的摘要代替官方源码摘要。拼包、校验和选件仍走正式路径。
        here = Path("base")
        here.mkdir()
        Path("scripts").mkdir()
        git = "a" * 40
        cx = b"cx"
        Path("crossover-sources-1.tar.gz").write_bytes(cx)
        Path("scripts/build-wine.sh").write_text(f"CX_VERSION=1\nCX_SHA256={sha(cx)}\n")
        deps = Path("got/deps-src")
        deps.mkdir(parents=True)
        (deps / "left.part").write_bytes(b"unfinished")
        text = f"提交 {git}\n"
        fetch = ""
        for n in range(8):
            data = str(n).encode()
            name = f"d{n}.tar.gz" if n else "icu4c-1-sources.tgz"
            (deps / name).write_bytes(data)
            text += f"d{n}：https://test.invalid/{name}（sha256 {sha(data)}）\n"
            if n:
                fetch += f"fetch d{n} tar.gz {sha(data)} \\\n"
            else:
                (here / "icu").mkdir()
                (here / "icu/build.sh").write_text(f"version=1 sum={sha(data)}\n")
        (here / "deps.sh").write_text(fetch)
        doc = release.DOC
        parts = {f"{arch}-windows/{name}.dll": b"dll" for arch in ("x86_64", "i386")
                 for name in ("dxgi", "winemetal", "d3d10core", "d3d11")}
        parts["x86_64-unix/winemetal.so"] = b"so"
        files = {"lib/wine/" + path: data for path, data in parts.items()}
        gl = {"lib/keainie/" + name: b"gl" for name in
              ("libvulkan_kosmickrisp.dylib", "mesa/libEGL.1.dylib", "mesa/libgallium-26.3.3.dylib")}
        files |= gl
        mesa = Path("mesa/mesa.tar.gz")
        archive(mesa, "mesa", gl)
        parts["SOURCE.txt"] = f"提交 {git}".encode()
        files[doc + "dxmt-SOURCE.txt"] = parts["SOURCE.txt"]
        files[doc + "wine-SOURCE.txt"] = f"提交 {git} {sha(cx)}".encode()
        files[doc + "SOURCE.txt"] = text.encode()
        dx = Path("dxmt") / (release.DXMT + "-dev.tar.xz")
        source = Path("dxmt") / (release.DXMT + "-dev-source.tar.gz")
        value = archive(Path("got/out") / (release.BASE + ".tar.xz"), release.BASE, files)
        archive(dx, release.DXMT, parts)
        source.write_bytes(b"src")
        Path(str(source) + ".sha256").write_text(f"{sha(b'src')}  {source.name}\n")
        with patch.object(release, "HERE", here):
            with self.assertRaisesRegex(ValueError, "提交"):
                release.collect("b" * 40, value)
            archive(dx, release.DXMT, {**parts, "x86_64-unix/winemetal.so": b"XX"})
            with self.assertRaisesRegex(ValueError, "DXMT"):
                release.collect(git, value)
            archive(dx, release.DXMT, parts)
            archive(mesa, "mesa", {**gl, "lib/keainie/mesa/libEGL.1.dylib": b"XX"})
            with self.assertRaisesRegex(ValueError, "Mesa"):
                release.collect(git, value)
            archive(mesa, "mesa", gl)
            icu = deps / "icu4c-1-sources.tgz"
            icu.write_bytes(b"!")
            with self.assertRaisesRegex(ValueError, "icu4c"):
                release.collect(git, value)
            self.assertFalse(Path("up").exists())
            icu.write_bytes(b"0")
            with redirect_stdout(StringIO()):
                release.collect(git, value)
        self.assertEqual(len(list(Path("up").iterdir())), 12)
        self.assertFalse(Path("up/left.part").exists())


if __name__ == "__main__":
    unittest.main()
