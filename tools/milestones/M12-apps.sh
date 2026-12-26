#!/bin/bash
# SPDX-License-Identifier: MIT
# 里程碑 M12「二十五款常用软件做得成平常的一件事」：一款款下载、核对摘要、解开，走 App 那条路
#（keainie runtime use、env create、run）不开窗口地开，在台子上点，拿成品文件核对，停掉、删掉解开的。答「M12 n / 25」。
#
#   tools/milestones/M12-apps.sh <keainie> <底座运行时夹> <下载夹> <出夹> [名…]
#
# 名单和「平常的一件事」在 docs/research/targets.md 末尾；每款一份 apps/<名>.sh。
# 下载夹里的安装包留着下回用（核对过摘要才用）。出夹里每款一个文件夹：log、截图、成品。
# M12_JOBS=2 两款并排（最多两款）。盘剩不到 13 GB 停下等。运行时一律去掉 winecoreaudio.so：不出声、不弹麦克风框。
# M12_KEEP=文件夹：过了的留下解开的软件和名单（list），拿去从 Keainie.app 里开真窗口：M11_ONLY=big M11_BIG="$(cat 那夹/list)" M11-app.sh。
# 有许可页、登录页、人机验证的不点，记成停在那一页。全过答 0，否则 1。
set -u
[ $# -ge 4 ] || { sed -n 3,14p "$0"; exit 2; }
here=$(cd "$(dirname "$0")" && pwd)
keainie=$1 runtime=$(cd "$2" && pwd) || exit 2
keainie=$(cd "$(dirname "$keainie")" && pwd)/${keainie##*/}
mkdir -p "$3" "$4" || exit 2
dl=$(cd "$3" && pwd) out=$(cd "$4" && pwd)
shift 4
all="imagemagick node go java git krita gimp inkscape openscad meshlab librecad winscp godot audacity handbrake mpchc mpv obs sharex chrome libreoffice thunderbird telegram keepassxc qbittorrent"
names=${*:-$all}
jobs=${M12_JOBS:-1}
[ "$jobs" -le 2 ] || jobs=2

# 运行时照抄一份（去掉出声的那个库），所有软件共用
base=$(mktemp -d /private/tmp/m12.XXXXXX) || exit 2
trap 'rm -rf -- "${base:?}"' EXIT
cp -Rc "$runtime" "$base/rt" && chmod -R u+w "$base/rt" || exit 2
rm -f "$base/rt/lib/wine/x86_64-unix/winecoreaudio.so"

one() { # 名
    local free
    while free=$(df -g /private/tmp | awk 'NR==2{print $4}'); [ "$free" -lt 13 ]; do
        echo "盘剩 ${free} GB，不到 13，等着"
        sleep 60
    done
    rm -rf -- "${out:?}/$1"
    mkdir -p "$out/$1"
    bash "$here/apps/run-one.sh" "$1" "$keainie" "$base/rt" "$dl" "$out/$1" >"$out/$1/log" 2>&1
    tail -n 1 "$out/$1/log"
}

n=0
for name in $names; do
    [ -f "$here/apps/$name.sh" ] || { echo "没有这一款：$name"; continue; }
    one "$name" &
    n=$((n + 1))
    [ $((n % jobs)) -ne 0 ] || wait
done
wait
good=0 total=0
for name in $names; do
    total=$((total + 1))
    case $(tail -n 1 "$out/$name/log" 2>/dev/null) in "过 "*) good=$((good + 1)) ;; esac
done
echo "M12 $good / $total"
[ "$good" = "$total" ]
