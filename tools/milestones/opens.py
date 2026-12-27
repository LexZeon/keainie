# SPDX-License-Identifier: MIT
"""给 opens.sh 读清单、看最后一屏、合计。"""
from pathlib import Path
import re
import subprocess
import sys


def select(path, names):
    rows = {}
    for line in path.read_text().splitlines():
        if not line or line.startswith("#"):
            continue
        parts = line.split("\t")
        if len(parts) not in (6, 7):
            sys.exit(f"清单列数不对：{line}")
        name, url, sha, exe, _, want = parts[:6]
        if (name in rows or not re.fullmatch(r"[a-z0-9][a-z0-9_-]*", name)
                or not re.fullmatch(r"https://\S+/[^/?#]+\.(zip|7z|exe)", url, re.I)
                or (sha and not re.fullmatch("[0-9a-f]{64}", sha))
                or not exe or Path(exe).is_absolute() or ".." in Path(exe).parts
                or not re.fullmatch(r"(窗口|字|输出|托盘)=.+", want)):
            sys.exit(f"请检查清单：{line}")
        rows[name] = line
    for name in dict.fromkeys(names or rows):
        if name not in rows:
            sys.exit(f"没有这一款：{name}")
        print(rows[name])


# 舞台 tree 的列和缩进见 base/crates/host/src/calls/stage.rs。类名不算标题，
# 隐藏的父窗口下面的控件也不算。小框的界限取自头两轮的 Vim Initialisation 和 Working directory。
ERROR = re.compile(r"\b(error|failed|failure|not found|cannot|could not|unable to|exception|fatal|"
                   r"has stopped working|bad image|missing dll)\b|错误|失败|找不到|无法启动", re.I)


def judge(log, work, want):
    titles = []
    body = []
    hidden = None
    small = False
    # 控件正文的换行可能还留着回车。别把同一段报错的下半句丢了。
    tree = (log / "final").read_bytes().decode(errors="replace").replace("\r", " ")
    for line in tree.split("\n"):
        if line.startswith("> shot "):
            break
        if not line.lstrip().startswith("window "):
            continue
        depth = len(line) - len(line.lstrip())
        if hidden is not None and depth > hidden:
            continue
        hidden = None
        fields = line.split(maxsplit=7)
        width, height, visible = map(int, fields[4:7])
        if not visible or width <= 0 or height <= 0:
            hidden = depth
            continue
        text = fields[7].partition("] ")[2]
        if depth:
            body.append(text)
        elif width > 32 and height > 32:
            titles.append(text)
            small = width <= 550 and height <= 250
    kind, value = want.split("=", 1)
    screen = work.parent / "screen"
    images = sorted(work.glob("last*.bmp"))
    words = []
    for i, image in enumerate(images):
        # 和 tools/milestones/screen.m 的说明一样，Vision 从截图认字。子进程各有一张。
        rect = [str(image), "0", "0", "1920", "1080"]
        subprocess.run(["sips", "-s", "format", "png", image, "--out", log / f"{i}.png"],
                       stdout=subprocess.DEVNULL, check=True, timeout=15)
        if kind == "字":
            words.extend(subprocess.check_output([screen, "text", *rect], timeout=30, text=True).splitlines())
    if kind == "字":
        (log / "text").write_text("\n".join(words))
        if not images:
            return "看图失败"
    if kind == "托盘":
        # 舞台的 tray：一行一个图标，`tray 1 hwnd=… hidden=0 image=1 tip="…"`。只进托盘的程序没有窗口才是对的
        shown = [i for i in tree.split("\n") if i.startswith("tray ") and " hidden=0 " in i and f'tip="{value}' in i]
        return "过" if shown else "托盘里没有"
    if not titles:
        return "没有可见窗口"
    for line in titles + body + words:
        error = ERROR.search(line)
        if error:
            return "报错框 " + error[0]
    if len(titles) == 1 and small:
        return "只剩小对话框"
    if any(value in line for line in (titles if kind == "窗口" else words)):
        return "过"
    return "标题不符" if kind == "窗口" else "截图未认出期望的字"


def read(path):
    return path.read_text(errors="replace").strip() if path.is_file() else ""


# base/crates/host/src/calls.rs 和 unix.rs 在名字后面打出括号和编号。
# 同一个名字、不同地址只列一遍，表里仍按原始行数计。
CUES = ("底座还没做", "unimplemented function", "Unhandled")


def clues(log, found):
    counts = [0, 0, 0]
    for line in read(log / "err.txt").splitlines():
        for i, cue in enumerate(CUES):
            _, hit, rest = line.partition(cue)
            if not hit:
                continue
            counts[i] += 1
            text = rest.strip(" :：")
            if i == 0:
                text = text.partition("（")[0]
                _, colon, name = text.partition("：")
                if colon and not name.startswith("0x"):
                    text = name.strip()
            elif i == 1:
                text = text.split(" ", 1)[0].rstrip(",，")
            else:
                text = re.split(r" (?:at |in |on |0x)", text, 1)[0].rstrip(":")
            found[i].add(text or cue)
    return counts


def report(out):
    found = [set() for _ in CUES]
    pending = []
    good = total = code = 0
    print("款\t过没过\t首窗(秒)", *CUES, "说明", sep="\t")
    for line in (out / "list.tsv").read_text().splitlines():
        name, *fields = line.split("\t")
        known = fields[-1].startswith("还不行：")
        log = out / name
        download = read(log / "download")
        if download:
            pending.append(f"{name}\t{download}")
            continue
        result = read(log / "status") or "没有结果"
        total += 1
        cleanup = read(log / "cleanup")
        if cleanup:
            note = ("符合期望" if result == "过" else result) + "，" + cleanup
            code = 1
        elif result == "过":
            good += 1
            note = "可以去掉标记了" if known else ""
        else:
            note = result
            if known:
                note += "（" + fields[-1] + "）"
            if not known or result in ("没有结果", "看图失败", "查不到进程", "看图"):
                code = 1
        print(name, "过" if result == "过" and not cleanup else "没过", read(log / "seconds") or "-",
              *clues(log, found), note, sep="\t")
    for cue, names in zip(CUES, found):
        if names:
            print(cue + "：" + "、".join(sorted(names)))
    if pending:
        print("下载失败或待核对（没跑）", *pending, sep="\n")
        code = 2
    print(f"开得了 {good} / {total}")
    return code


if __name__ == "__main__":
    action, folder, *args = sys.argv[1:]
    if action == "select":
        select(Path(folder), args)
    elif action == "judge":
        try:
            print(judge(Path(folder), Path(args[0]), args[1]))
        except (OSError, subprocess.SubprocessError, ValueError) as error:
            sys.exit(f"看图失败：{error}")
    elif action == "report":
        sys.exit(report(Path(folder)))
