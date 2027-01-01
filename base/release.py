#!/usr/bin/env python3
# SPDX-License-Identifier: LGPL-2.1-or-later
"""ADR 0322。离线核对构建产物，只把逐一认过的文件放进草稿目录。"""
import hashlib
from pathlib import Path
import re
import shutil
import sys
import tarfile

HERE = Path(__file__).resolve().parent
BASE = "keainie-base-0.1.1"
DXMT = "keainie-dxmt-v0.81-k4"
DOC = "share/doc/keainie-base/"
SHA = r"[0-9a-f]{64}"


def digest(stream):
    h = hashlib.sha256()
    for chunk in iter(lambda: stream.read(1024 * 1024), b""):
        h.update(chunk)
    return h.hexdigest()


def verify(path, expected):
    with path.open("rb") as stream:
        if digest(stream) != expected:
            raise ValueError(f"{path} 摘要不对")


def sidecar(path):
    text = path.with_name(path.name + ".sha256").read_text().split()
    if len(text) != 2 or text[1] != path.name or not re.fullmatch(SHA, text[0]):
        raise ValueError(f"{path} 校验单不对")
    return text[0]


def dependencies(source):
    # 同时对脚本和包内声明，重复八行同一个地址也不能过。
    deps = (HERE / "deps.sh").read_text()
    pins = {f"{name}.{ext}": sha for name, ext, sha in
            re.findall(rf"^fetch (\S+) (\S+) ({SHA}) ", deps, re.M)}
    icu = (HERE / "icu/build.sh").read_text()
    version, sha = re.findall(rf"^version=([0-9.]+) sum=({SHA})$", icu, re.M)[0]
    pins[f"icu4c-{version}-sources.tgz"] = sha
    listed = re.findall(rf"^[^：\n]+：(https:[^（\n]+)（sha256 ({SHA})）$", source, re.M)
    if len(pins) != 8 or len(listed) != 8 or {url.split("/")[-1]: sha for url, sha in listed} != pins:
        raise ValueError("七份依赖和 ICU 的来源或摘要不对")
    return pins


def read_selected(archive, wanted):
    found = {}
    with tarfile.open(archive, "r|*") as stream:
        for member in stream:
            name = member.name
            if name not in wanted:
                continue
            if not member.isfile() or name in found:
                raise ValueError(f"归档条目不对 {name}")
            f = stream.extractfile(member)
            found[name] = f.read().decode() if name.endswith(".txt") else digest(f)
    if found.keys() != wanted:
        raise ValueError(f"{archive} 缺 {sorted(wanted - found.keys())}")
    return found


def collect(commit, expected):
    if not re.fullmatch("[0-9a-f]{40}", commit) or not re.fullmatch(SHA, expected):
        raise ValueError("提交或包摘要的格式不对")
    package = Path("got/out") / f"{BASE}.tar.xz"
    dxmt = Path("dxmt") / f"{DXMT}-dev.tar.xz"
    source = Path("dxmt") / f"{DXMT}-dev-source.tar.gz"
    if sidecar(package) != expected:
        raise ValueError("验收的摘要和构建记录不同")
    for path in (package, dxmt, source):
        verify(path, sidecar(path))

    # DXMT 的 k4 名字没有随每块补丁变。用本次 DXMT 作业的二进制逐一对，不能只看包名。
    parts = {f"{arch}-windows/{name}.dll" for arch in ("x86_64", "i386")
             for name in ("d3d10core", "d3d11", "dxgi", "winemetal")} | {"x86_64-unix/winemetal.so"}
    docs = {BASE + "/" + DOC + f for f in ("SOURCE.txt", "wine-SOURCE.txt", "dxmt-SOURCE.txt")}
    inside = read_selected(package, docs | {f"{BASE}/lib/wine/{p}" for p in parts})
    built = read_selected(dxmt, {f"{DXMT}/{p}" for p in parts} | {DXMT + "/SOURCE.txt"})
    for part in parts:
        if inside[f"{BASE}/lib/wine/{part}"] != built[f"{DXMT}/{part}"]:
            raise ValueError(f"DXMT 版本不同 {part}")
    # 新版 OpenGL（ADR 0329）同样逐一对，包里的得是这一趟编的那份。
    gl = {"lib/keainie/libvulkan_kosmickrisp.dylib", "lib/keainie/mesa/libEGL.1.dylib",
          "lib/keainie/mesa/libgallium-26.3.3.dylib"}
    packed = read_selected(package, {f"{BASE}/{p}" for p in gl})
    fresh = read_selected(Path("mesa/mesa.tar.gz"), {f"mesa/{p}" for p in gl})
    for part in gl:
        if packed[f"{BASE}/{part}"] != fresh[f"mesa/{part}"]:
            raise ValueError(f"Mesa 版本不同 {part}")
    if inside[BASE + "/" + DOC + "dxmt-SOURCE.txt"] != built[DXMT + "/SOURCE.txt"]:
        raise ValueError("DXMT 来源记录不符")
    for name in docs:
        if f"提交 {commit}" not in inside[name]:
            raise ValueError(f"{name} 没有本次构建提交")
    wine = (HERE.parent / "scripts/build-wine.sh").read_text()
    version = re.findall(r"^CX_VERSION=([0-9.]+)$", wine, re.M)[0]
    sha = re.findall(rf"^CX_SHA256=({SHA})$", wine, re.M)[0]
    cx = Path(f"crossover-sources-{version}.tar.gz")
    verify(cx, sha)
    if sha not in inside[BASE + "/" + DOC + "wine-SOURCE.txt"]:
        raise ValueError("Wine 源码记录和构建脚本不同")
    assets = [package, package.with_name(package.name + ".sha256"), cx]
    for file, sha in dependencies(inside[BASE + "/" + DOC + "SOURCE.txt"]).items():
        path = Path("got/deps-src") / file
        verify(path, sha)
        assets.append(path)

    out = Path("up")
    out.mkdir()
    for path in assets:
        shutil.copyfile(path, out / path.name)
    shutil.copyfile(source, out / f"{DXMT}-source.tar.gz")
    print(f"{BASE} {package.stat().st_size} 字节，sha256 {expected}，对应源码 10 份")


if __name__ == "__main__":
    try:
        collect(*sys.argv[1:])
    except (OSError, ValueError, IndexError, tarfile.TarError) as error:
        sys.exit(str(error))
