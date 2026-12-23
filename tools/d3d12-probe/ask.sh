#!/bin/bash
# SPDX-License-Identifier: MIT
# 出题：把工作区里的探针推到出题分支 dxc-probe（强推，只为用 CI 上的真 Windows，不进 main），等它做完，取回答案。约 1～2 分钟。
#   ask.sh answers <答案存到哪.tsv> [新行的前缀]…    让真 Windows（WARP）跑一遍 probe.cpp。给了前缀：先核对别的行和以前一样（info_ 开头的每台机器不同，
#                                                    不核对）、以前有的行这次都答了，都对才把那些行收进 answers/windows-2025.tsv；不对就说是哪些，答 1，不动那个文件
#   ask.sh dxc <放哪个文件夹> <hlsl 文件> '<名字> <dxc 的参数>'…   用真 Windows 自带的 dxc 编，一个名字出一个 <名字>.dxil，再用 shaders/dxil_header.py 写成头文件
#     例：ask.sh dxc /tmp/out typed.hlsl 'typed_float_store -T cs_6_0 -E cs_store' 'typed_uint_store -T cs_6_0 -E cs_store -D UINTS'
#   ask.sh fxc <放哪个文件夹> <hlsl 文件> '<名字> <fxc 的参数>'…   同上，用老编译器 fxc 编（着色器模型 5.x），一个名字出 <名字>.dxbc 和 <名字>.lst
#     （.lst 是 fxc 自己的汇编列表，/No 给每条指令标出在文件里的字节偏移：老字节码每条指令怎么编，照它和 .dxbc 对着看）
#   ask.sh ll <放哪个文件夹> <文件.ll>…              DXIL 的汇编文本装成容器、校验、签名（shaders/assemble.cpp），一个 <名字>.ll 出一个 <名字>.dxil：微软的编译器不生成的指令只能这样出题
#   ask.sh text <放哪个文件夹> <hlsl 文件> '<名字> <dxc 的参数>'…   dxc 编成汇编文本 <名字>.ll，拿来当上面那种的底子
# 要 gh 登录过、能推这个仓库。
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$here/../.." && pwd)
what=${1:?answers、dxc、fxc、ll 还是 text} out=${2:?存到哪}
shift 2
work=$(mktemp -d)
trap 'rm -rf "${work:?}"' EXIT
case $out in /*) ;; *) out=$PWD/$out ;; esac # 下面要换文件夹，相对的路径照原来的地方算
cd "$repo"

{
    cat <<'YML'
name: answers
on:
  workflow_dispatch:
permissions:
  contents: read
jobs:
  ask:
    runs-on: windows-2025
    timeout-minutes: 10
    defaults:
      run:
        shell: bash
    steps:
      - uses: actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1 # v7.0.1
        with:
          persist-credentials: false
YML
    case $what in
    answers)
        cat <<'YML'
      - name: D3D12 探针
        continue-on-error: true
        timeout-minutes: 2
        run: |
          g++ -std=c++17 -O2 -Wall -Wextra -static -o d3d12-probe.exe tools/d3d12-probe/probe.cpp -ld3d12 -ldxgi -ldxguid -luuid
          echo "==== 答案开始 ===="
          ./d3d12-probe.exe --warp | tr -d '\r'
          echo "==== 答案结束 ===="
YML
        ;;
    ll)
        cat <<'YML'
      - name: 把 DXIL 汇编装成容器
        run: |
          dxc=$(ls -d "/c/Program Files (x86)/Windows Kits/10/bin/"*/x64/dxc.exe | sort -V | tail -1)
          cd tools/d3d12-probe/shaders
          g++ -std=c++17 -O2 -static -o assemble.exe assemble.cpp -lole32 -luuid
          show() { echo "==== 文件 $1.dxil $(sha256sum < "$1.dxil" | cut -c1-64) ===="; base64 -w 76 "$1.dxil"; echo "==== 文件结束 ===="; }
YML
        for one in "$@"; do
            name=$(basename "$one" .ll)
            [[ $name =~ ^[a-z0-9_]+$ ]] || { echo "认不得的名字：$one" >&2; exit 2; }
            # shellcheck disable=SC2016 # $dxc 是给 CI 上的脚本用的
            printf '          ./assemble.exe "$(cygpath -w "$(dirname "$dxc")")" %s.ll %s.dxil && show %s\n' "$name" "$name" "$name"
        done
        ;;
    dxc | text)
        hlsl=${1:?哪个 hlsl}
        shift
        cat <<'YML'
      - name: dxc 把着色器编成 DXIL
        run: |
          dxc=$(ls -d "/c/Program Files (x86)/Windows Kits/10/bin/"*/x64/dxc.exe | sort -V | tail -1)
          "$dxc" --version || true
          cd tools/d3d12-probe/shaders
          show() { echo "==== 文件 $1 $(sha256sum < "$1" | cut -c1-64) ===="; base64 -w 76 "$1"; echo "==== 文件结束 ===="; }
YML
        for one in "$@"; do
            [[ $one =~ ^[a-z0-9_]+\ [A-Za-z0-9_\ =./-]+$ ]] || { echo "认不得的参数：$one" >&2; exit 2; }
            # shellcheck disable=SC2016 # $dxc 是给 CI 上的脚本用的
            if [ "$what" = text ]; then printf '          "$dxc" %s -Fc %s.ll %s && show %s.ll\n' "${one#* }" "${one%% *}" "$(basename "$hlsl")" "${one%% *}"
            else printf '          "$dxc" %s -Fo %s.dxil %s && show %s.dxil\n' "${one#* }" "${one%% *}" "$(basename "$hlsl")" "${one%% *}"; fi
        done
        ;;
    fxc)
        hlsl=${1:?哪个 hlsl}
        shift
        cat <<'YML'
      - name: fxc 把着色器编成老字节码
        run: |
          export MSYS_NO_PATHCONV=1
          fxc=$(ls -d "/c/Program Files (x86)/Windows Kits/10/bin/"*/x64/fxc.exe | sort -V | tail -1)
          cd tools/d3d12-probe/shaders
          show() { for f in "$1.dxbc" "$1.lst"; do echo "==== 文件 $f $(sha256sum < "$f" | cut -c1-64) ===="; base64 -w 76 "$f"; echo "==== 文件结束 ===="; done; }
YML
        for one in "$@"; do
            [[ $one =~ ^[a-z0-9_]+\ [A-Za-z0-9_\ =./-]+$ ]] || { echo "认不得的参数：$one" >&2; exit 2; }
            # shellcheck disable=SC2016 # $fxc 是给 CI 上的脚本用的
            printf '          "$fxc" -nologo %s -No -Lx -Fo %s.dxbc -Fc %s.lst %s > said.txt 2>&1 && show %s || cat said.txt\n' "${one#* }" "${one%% *}" "${one%% *}" "$(basename "$hlsl")" "${one%% *}"
        done
        ;;
    *) echo "认不得：$what" >&2; exit 2 ;;
    esac
} > "$work/answers.yml"

# 用另一份暂存区拼提交，不碰工作区和用户的暂存区
export GIT_INDEX_FILE=$work/index
git read-tree HEAD
git add tools/d3d12-probe/probe.cpp tools/d3d12-probe/old.h tools/d3d12-probe/shaders
git update-index --add --cacheinfo "100644,$(git hash-object -w "$work/answers.yml"),.github/workflows/answers.yml"
commit=$(echo "探针出题（只为用 CI 上的真 Windows）" | git commit-tree "$(git write-tree)" -p HEAD)
unset GIT_INDEX_FILE
git push -q -f origin "$commit:refs/heads/dxc-probe"
sleep 5 # 刚推上去马上触发，CI 有时拿到的还是上一个提交
gh workflow run answers.yml --ref dxc-probe > /dev/null
run=
for _ in 1 2 3 4 5 6; do
    sleep 6
    run=$(gh run list --workflow answers.yml --limit 5 --json databaseId,headSha --jq ".[] | select(.headSha==\"$commit\") | .databaseId" | head -1)
    [ -n "$run" ] && break
done
[ -n "$run" ] || { echo "CI 没用上这个提交 $commit" >&2; exit 1; }
gh run watch "$run" --interval 10 > /dev/null 2>&1 || true
gh run view "$run" --log > "$work/ci.log"

python3 -I - "$what" "$work/ci.log" "$out" "$here/answers/windows-2025.tsv" "$@" <<'PY'
import base64, hashlib, os, sys
what, log, out, kept, *prefixes = sys.argv[1:]
said = []
for line in open(log, encoding="utf-8", errors="replace"):
    parts = line.rstrip("\n").split("\t", 2) # 活的名字、步骤的名字、时间戳空一格再是正文
    if len(parts) == 3: said.append(parts[2].split(" ", 1)[1] if " " in parts[2] else "")
if what != "answers":
    os.makedirs(out, exist_ok=True)
    name, digest, text, done = None, None, [], 0
    for line in said:
        if line.startswith("==== 文件 "):
            name, digest, text = line.split()[2], line.split()[3], []
        elif line.startswith("==== 文件结束 ====") and name:
            data = base64.b64decode("".join(text))
            assert hashlib.sha256(data).hexdigest() == digest, name + " 的摘要对不上"
            open(os.path.join(out, os.path.basename(name)), "wb").write(data)
            print(name, len(data), "字节")
            name, done = None, done + 1
        elif name: text.append(line.strip())
        elif "error" in line: print(line)
    sys.exit(0 if done == len(prefixes) * (2 if what == "fxc" else 1) else 1)
begin, end = said.index("==== 答案开始 ===="), said.index("==== 答案结束 ====")
answers = [line for line in said[begin + 1:end] if line]
open(out, "w", encoding="utf-8").write("\n".join(answers) + "\n")
print("真 Windows 答了", len(answers), "行")
if prefixes:
    name = lambda line: line.split("\t")[0]
    mine = lambda one: name(one).startswith(tuple("D3D12/" + prefix for prefix in prefixes))
    local = lambda one: name(one).startswith("D3D12/info_")
    rows = open(kept, encoding="utf-8").read().split("\n")
    was, now = ({name(line): line for line in lines if line.startswith("D3D12/")} for lines in (rows, answers))
    lost = [one for one in was if one not in now and not (mine(one) and local(one))] # 中途崩了、或者题改了名（改了名的先把旧行删掉）
    other = [one for one in now if not mine(one) and not local(one) and one in was and was[one] != now[one]]
    unknown = [one for one in now if not mine(one) and not local(one) and one not in was]
    if lost: print("以前有、这次没答的：", *lost)
    if other: print("别的行和以前不一样：", *other)
    if unknown: print("以前没有、也不在给的前缀里的（没收）：", *unknown)
    if lost or other or unknown: sys.exit(1)
    # 照探针打印的次序放：没给前缀的行留旧的（info_ 的数每次不同），别的开头几行说明原样
    fresh = [line if mine(line) or name(line) not in was else was[name(line)] for line in answers if line.startswith("D3D12/")] # 旧的里没有的只会是 info_
    first = next(i for i, line in enumerate(rows) if line.startswith("D3D12/"))
    rest = [line for line in rows[first:] if not line.startswith("D3D12/")]
    open(kept, "w", encoding="utf-8").write("\n".join(rows[:first] + fresh + rest))
    print("收了", sum(map(mine, now)), "行，别的行都和以前一样")
PY
echo "CI 第 $run 次"
