#!/bin/sh
# 把构建好的 Keainie.app 和 install-app.sh 打成一个包，给一句话安装下载用，不用装 Xcode 和 Rust（B77b，ADR 0105）。MIT。
# 用法：scripts/package-app.sh <构建好的 Keainie.app> <输出目录> <名字>
# 输出 <名字>.tar.gz 和 <名字>.tar.gz.sha256（里面只写文件名，在输出目录里 shasum -a 256 -c 能核对）。
set -eu
[ $# -eq 3 ] || {
    echo "用法：$0 <构建好的 Keainie.app> <输出目录> <名字>" >&2
    exit 2
}
root=$(cd "$(dirname "$0")/.." && pwd)
app=$1
out=$2
name=$3
error() {
    echo "错误：$*" >&2
    exit 1
}
# 名字进文件名和下载地址：只要字母、数字、点、横线，不以点开头
case "$name" in
    "" | .* | *[!A-Za-z0-9.-]*) error "包的名字只能用字母、数字、点和横线：$name" ;;
esac
[ "$(/usr/libexec/PlistBuddy -c 'Print :CFBundleIdentifier' "$app/Contents/Info.plist" 2>/dev/null)" = io.github.lexzeon.keainie ] ||
    error "$app 不是 Keainie.app"
for f in LICENSE THIRD-PARTY-LICENSES.txt; do
    [ -s "$app/Contents/Resources/$f" ] || error "$app 里没有 Contents/Resources/${f}：用 scripts/build-app.sh 重新构建（分发要附许可证）"
done
# 自己写的 D3D12：带了就要（和一起放的视频、声音解码器）九个文件齐，也只许这九个（别把 DXMT 的 dll、编译的中间文件带出去）；发布的必须带（KEAINIE_REQUIRE_D3D12=1）
d3d12="$app/Contents/Resources/d3d12"
if [ -e "$d3d12" ] || [ "${KEAINIE_REQUIRE_D3D12:-0}" = 1 ]; then
    [ "$(cd "$d3d12" 2>/dev/null && find . -type f | LC_ALL=C sort | tr '\n' ' ')" = "./i386-windows/msauddecmft.dll ./x86_64-unix/d3d12.so ./x86_64-unix/dxgi.so ./x86_64-unix/msauddecmft.so ./x86_64-unix/msmpeg2vdec.so ./x86_64-windows/d3d12.dll ./x86_64-windows/dxgi.dll ./x86_64-windows/msauddecmft.dll ./x86_64-windows/msmpeg2vdec.dll " ] ||
        error "$d3d12 里该正好是 dxgi、d3d12、msmpeg2vdec、msauddecmft 的 dll 和 so 九个文件：用 scripts/build-app.sh 重新构建"
fi
[ -d "$out" ] || error "输出目录 $out 不存在"
pack="$out/$name.tar.gz"
[ ! -e "$pack" ] && [ ! -e "$pack.sha256" ] || error "$pack 已经有了，不覆盖"

stage=$(mktemp -d "${TMPDIR:-/tmp}/keainie-package.XXXXXX")
trap 'rm -rf "${stage:?}"' EXIT
cp -R "$app" "$stage/Keainie.app"
cp "$root/scripts/install-app.sh" "$stage/install-app.sh"
chmod 755 "$stage/install-app.sh"
# 不带访达留下的扩展属性和 ._ 文件：签过名的 App 里多出这些，校验签名会失败
xattr -cr "$stage"
COPYFILE_DISABLE=1 tar --no-mac-metadata -czf "$pack.part" -C "$stage" Keainie.app install-app.sh
mv "$pack.part" "$pack"
(cd "$out" && shasum -a 256 "$name.tar.gz") >"$pack.sha256"
echo "已打包：$pack"
cat "$pack.sha256"
