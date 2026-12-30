# SPDX-License-Identifier: MIT
"""只在底座台子跑。真 Windows 单独运行 ime.exe，复问参数见 docs/research/input-print.md。"""
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile


def run(mode, commands, lang="zh-CN", scale=1, dpi=1, layout=None):
    env = dict(os.environ, KEAINIE_BASE_HEADLESS="1", KEAINIE_BASE_LANG=lang,
               KEAINIE_BASE_SCALE=str(scale))
    if layout:
        env["KEAINIE_BASE_STAGE_LAYOUT"] = layout
    path = Path(tempfile.mkdtemp(prefix="ime-", dir=env["KEAINIE_HOME"]))
    env["KEAINIE_BASE_STAGE"] = str(path)
    with (path / "err").open("w") as err:
        p = subprocess.Popen([base, "--ntdll-start", nt, probe, mode, str(dpi)],
                             env=env, stdout=subprocess.PIPE, stderr=err, text=True)
        lines = []
        for line in p.stdout:
            lines.append(line)
            if line.startswith("ready="):
                w = line.split()[0].split("=")[1]
                target = line.split()[-1].split("=")[1]
                (path / "in").write_text(
                    f"ime {target}\n{commands}\nwait 400\nime {target}\nclose {w}\n",
                    encoding="utf-8")
        code = p.wait()
    log = "".join(lines)
    (path / "result").write_text(log)
    print(mode, lang, scale, dpi, path.name, "exit", code, flush=True)
    if code or "focus=1" not in log:
        raise RuntimeError(f"{path}\n{log}")
    out = (path / "out").read_text()
    chars = "".join(re.findall(r"msg=0102 w=([0-9a-f]+)", log))
    return log, chars, out


def mixed():
    # ADR 0338、layouts 实测。台子只读美式表，右 Option 加 E 再按 E。
    acute = "key a5 down\nkey 45\nkey a5 up\n"
    for mode in ["stage", "off", "disable", "closed", "password", "raw"]:
        log, chars, _ = run(mode, acute + "key 45", layout="0409")
        assert "w=00e5" not in log and "msg=010f" not in log, log
        if mode == "password":
            assert "edit=1/" in log, log
        elif mode == "raw":
            assert "raw=1" in log and not chars, log
            assert re.findall("input=45/(.*)", log) == ["-1/00b4", "1/00e9"], log
        else:
            assert chars == "00e9", log
    # 逐字比顺序，避免漏一个又重一个时总数碰巧相同。
    log, chars, _ = run("stage", "key 41\nkey 42\n" * 250, layout="0409")
    assert chars == "00610062" * 250, log
    log, chars, _ = run("stage", (acute + "key 45\nkey 41\n") * 100, layout="0409")
    assert chars == "00e90061" * 100, log
    # 组字交上来的键是 VK_PROCESSKEY，不能再按原键翻字或吃掉等着的重音。
    log, chars, _ = run("stage", acute + "wait 60\ncompose ni\ncommit 你\nwait 80\nkey 45", layout="0409")
    assert chars == "4f6000e9" and log.count("w=00e5") == 2, log
    log, chars, _ = run("stage", "command left down\nkey 43\ncommand left up\nkey 41", layout="0409")
    assert chars == "00030061" and "w=00e5" not in log, log


def speed():
    log, _, _ = run("speed", "compose ni\ncommit 你\ncompose hao\ncommit 好\n" * 250)
    assert "letters=500 " in log and "order-error" not in log, log
    print(log, end="")


def second():
    keys = "compose n\ncompose ni 1\ncompose ni 2\ncompose n\nuncompose\ncompose hao\ncommit 好"
    for mode in ("async", "busy"):
        log, chars, _ = run(mode, keys + ("\nwait 2500" if mode == "busy" else ""))
        assert not chars and "msg=010f" not in log and "overlap" not in log, log
        assert re.findall(r"store=.+/(.*)", log) == [
            "006e", "006e0069", "006e", "", "00680061006f", "597d"], log
        assert re.findall("sel=(.*)", log)[:4] == ["1,1", "1,1", "2,2", "1,1"], log
        if mode == "async":
            assert log.index("async=6/00040300") < log.index("grant=6") < log.index("store="), log
    log, chars, _ = run("async-read", "compose ni\ncommit 你")
    assert "read=80040201/0" in log and not chars and "store=0,2/4f60" in log, log
    for mode, end in [("async-cancel", 0), ("async-complete", 2)]:
        log, chars, _ = run(mode, "compose ni\nwait 250")
        assert "finish=1" in log and f"owner=end/0/{end}/" in log, log
        assert not chars and "msg=010f" not in log and ("store=0,2/\n" in log) == (end == 0), log
    for mode in ("async-pop", "async-doc", "async-blur"):
        log, chars, _ = run(mode, "compose ni\ncommit 你")
        assert "grant=6" in log and "store=" not in log and not chars and "msg=010f" not in log, log
    log, chars, _ = run("async-selection", "compose ni\nuncompose\ncompose hao\ncommit 好")
    assert not chars and "sel=1,3" in log, log
    assert re.findall(r"store=.+/(.*)", log) == [
        "0061006e00690064", "0061006200630064", "006100680061006f0064", "0061597d0064"], log
    log, chars, out = run("first-layout", "compose ni")
    assert log.index("ext=0,0/201,222") < log.index("ready=") < log.index("store="), log
    assert not chars and re.findall(r"^ime (.*)", out, re.M) == ["201 222 203 240", "217 222 219 240"], out
    assert "ime 217 186 219 204" in run("scroll", "compose ni")[2]
    assert "ime 100 309 101 310" in run("plain", "compose ni")[2]
    log, chars, _ = run("async-rollback", "compose ni\nwait 250")
    assert re.findall("store=.+/(.*)", log) == ["006e0069", ""] and not chars, log
    assert log.count("owner=end/") == 1 and "msg=010e" not in log, log
    segments = "segments 2 细:東京|粗:へ|细:行く\ncommit 東京へ行く"
    log, chars, _ = run("stage", segments, "ja-JP")
    assert chars == "67714eac3078884c304f", log
    assert "10=5/0202010202 20=16/00000000020000000300000005000000 80=2" in log, log
    log, chars, _ = run("async", segments, "ja-JP")
    assert not chars and re.findall("style=(.*)", log) == ["0,2/2/1/0", "2,1/1/1/1", "3,2/2/1/0"], log
    log, chars, _ = run("async-style", segments, "ja-JP")
    assert re.findall("after=(.*)", log) == ["1", "1"] and "style-error" not in log, log
    assert not chars and re.findall("style=(.*)", log) == ["0,2/2/1/0", "2,1/1/1/1", "3,2/2/1/0"], log
    log, _, _ = run("undo", "compose ni\ncommit 你")
    assert "edit=3/00614f600064" in log and re.findall("undo=(.*)", log) == [
        "1/0061006200630064", "1/00614f600064"], log
    # 退格连删到空，重复取消，之后另起一串，不能退掉前一次结果。
    log, chars, _ = run("async", "commit 好\n" + "".join(
        f"compose {'n' * n}\n" for n in range(32, 0, -1)) + "uncompose\nuncompose\ncommit 你")
    assert not chars and log.count("owner=end/") == 1, log
    assert re.findall("store=.+/(.*)", log) == ["597d"] + [
        "597d" + "006e" * n for n in range(32, 0, -1)] + ["597d", "597d4f60"], log
    for mode, where in [("no-layout", "109 160 111 178"), ("vertical", "201 238 219 240"),
                        ("move", "249 90 251 108"), ("full", "9 10 11 28"), ("cross", "2209 90 2211 108")]:
        cmd = "screens 1,2\nwait 150\n" if mode == "cross" else ""
        log, _, out = run(mode, cmd + "compose ni", dpi=4)
        assert re.findall(r"^ime (.*)", out, re.M)[-1] == where, out
        if mode == "cross":
            assert "moved=1200,80/320,160/192" in log, log
        if mode == "no-layout":
            assert "ext=2,2/217,222" in log and log.count("lock=") >= 2, log
    print("第二轮通过")


def check():
    mixed()
    keys = "compose n\ncompose ni 1\ncommit 你😀\ncompose あ\nuncompose\ncommit 한"
    log, chars, _ = run("stage", keys)
    assert chars == "4f60d83dde00d55c", log
    assert "80=1 100=1" in log and "800=6/604f3dd800de" in log, log
    assert re.findall("msg=(....)", log)[:11] == [
        "0100", "010d", "010f", "0100", "010f", "0100", "010f",
        "0286", "0286", "0286", "010e"], log
    assert run("char", keys)[1] == chars
    log, chars, out = run("tsf", keys)
    assert "store=3,4/4f60d83dde00\n" in log and "store=3,3/4f60d83dde00d55c" in log, log
    assert "owner=end/0/3/00000000" in log and not chars and "msg=010f" not in log, log
    assert "ime 109 160 111 178" in out, out
    assert "ime 233 222 235 240" in out, out
    for lang, cp, word, expected in [("zh-CN", 936, "你", "00c400e3"),
                                     ("ja-JP", 932, "あ", "008200a0"),
                                     ("ko-KR", 949, "한", "00c700d1")]:
        log, chars, _ = run("ansi", f"compose a\ncommit {word}", lang)
        assert f"acp={cp} " in log and chars == expected, log
    for mode in ["off", "disable", "closed", "raw", "password"]:
        log, chars, _ = run(mode, "compose ni\ncommit 你\nkey 41")
        assert "w=00e5" not in log and "msg=010f" not in log, log
        if mode == "password":
            assert "edit=1/" in log, log
        elif mode == "raw":
            assert "raw=1" in log and not chars, log
        else:
            assert chars == "0061", log
    assert run("reopen", "commit 好")[1] == "597d"
    assert "edit=3/4f60d83dde00" in run("edit", "compose ni\ncommit 你😀")[0]
    for mode, want in [("complete", "006e0069"), ("cancel", ""), ("switch", "")]:
        log, chars, _ = run(mode, "compose ni")
        assert chars == want and log.count("msg=010e") == 1, log
    log, chars, out = run("own", "compose ni\nwait 150\nwindows\ncommit 你")
    assert not chars and "800=2/604f" in log and " 1 [Wine IME]" not in out, log
    for dpi in (1, 2, 3, 4):
        for mode, where in [("point", "121 184 122 185"), ("candidate", "151 210 152 211"),
                            ("exclude", "151 206 152 222"), ("tsf", "217 222 219 240")]:
            log, _, out = run(mode, "compose ni", scale=2, dpi=dpi)
            assert f"ime {where}\n" in out, out
    print("通过")


if __name__ == "__main__":
    base, nt, probe, *options = sys.argv[1:]
    if options == ["speed"]:
        speed()
    elif options == ["second"]:
        second()
    elif options == ["bench"]:
        log, _, _ = run("bench", "key 41\nwait 3\n" * 500)
        assert "keys=500 " in log, log
        print(log, end="")
    else:
        check()
        second()
