#!/bin/bash
# SPDX-License-Identifier: MIT
# 拿真游戏测以前留一份存档，测完看变了哪几个文件：测试不许把别人的存档弄丢。
#   saves.sh keep <存档文件夹> <留到哪>       留一份（那里已经有东西就不留，答 2，免得盖掉更早的）
#   saves.sh compare <存档文件夹> <留的那份>   一行一个「多了｜没了｜变了 路径」；一样答 0，有不一样答 1
# 路径里 6 位以上的数字（多半是账号）和邮箱打成「…」，结果可以直接贴出来。只看不改：要还原，自己从留的那份拷回去。
set -u
[ $# = 3 ] || { sed -n '4,5p' "$0" >&2; exit 2; }
[ -d "$2" ] || { echo "没有这个存档文件夹" >&2; exit 2; }
case $1 in
keep)
    [ ! -e "$3" ] || { echo "$3 已经有了，不盖" >&2; exit 2; }
    mkdir -p "$(dirname "$3")" && cp -Rp "$2" "$3" && echo "留好了，$(find "$3" -type f | wc -l | tr -d ' ') 个文件"
    ;;
compare)
    [ -d "$3" ] || { echo "没有留的那份" >&2; exit 2; }
    python3 -I - "$2" "$3" << 'PY'
import filecmp, os, re, sys

now, kept = sys.argv[1:]


def files(root):
    return {os.path.relpath(os.path.join(folder, name), root) for folder, _, names in os.walk(root) for name in names}


def hide(path):
    return re.sub(r"[\w.+-]+@[\w-]+\.[\w.]+|\d{6,}", "…", path)


here, there = files(now), files(kept)
changed = [("没了", p) for p in there - here] + [("多了", p) for p in here - there]
changed += [("变了", p) for p in here & there if not filecmp.cmp(os.path.join(now, p), os.path.join(kept, p), shallow=False)]
for how, path in sorted(changed, key=lambda x: x[1]):
    print(how, hide(path))
print("%d 个文件，不一样的 %d 个" % (len(here | there), len(changed)))
sys.exit(bool(changed))
PY
    ;;
*) sed -n '4,5p' "$0" >&2; exit 2 ;;
esac
