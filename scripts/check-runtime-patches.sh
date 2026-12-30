#!/bin/bash
# 用法：scripts/check-runtime-patches.sh <干净的 Wine 源码夹>
# 只复制补丁碰到的文件。中途失败也不会改动传入的源码。
set -euo pipefail
export LC_ALL=C

if [[ $# != 1 || ! -d $1 ]]; then
    echo "用法：$0 <干净的 Wine 源码夹>" >&2
    exit 1
fi
src=$(cd "$1" && pwd)
patches=("$(dirname "$0")"/../patches/wine/*.patch)
tmp=$(mktemp -d "${TMPDIR:-.}/keainie-patches.XXXXXXXX")
trap 'rm -rf "$tmp"' EXIT
export TMPDIR
TMPDIR=$(cd "$tmp" && pwd)
mkdir "$tmp/before"

# 兼顾新增文件（旧名是 /dev/null）和删除文件。补丁里的路径相对 Wine 根目录。
awk '($1 == "---" || $1 == "+++") && $2 ~ /^[ab]\// { print substr($2, 3) }' "${patches[@]}" |
    sort -u > "$tmp/files"
while IFS= read -r file; do
    if [[ $file == */* ]]; then
        mkdir -p "$tmp/before/${file%/*}"
    fi
    if [[ -f $src/$file ]]; then
        cp "$src/$file" "$tmp/before/$file"
    fi
done < "$tmp/files"
cp -R "$tmp/before" "$tmp/after"

check_patch() {
    local file=$1
    shift
    local args=(-d "$tmp/after" -p1 -s -f -F 0 --no-backup-if-mismatch "$@")
    if ! patch "${args[@]}" --dry-run < "$file" || ! patch "${args[@]}" < "$file"; then
        echo "补丁失败：${file##*/} $*" >&2
        exit 1
    fi
}

for file in "${patches[@]}"; do
    check_patch "$file"
done
echo "按序试打并应用 ${#patches[@]} 份补丁"
for ((i=${#patches[@]}-1; i>=0; i--)); do
    check_patch "${patches[i]}" -R
done
diff -qr "$tmp/before" "$tmp/after" || exit 1
echo "倒序回退 ${#patches[@]} 份补丁，文件与原件一致"
