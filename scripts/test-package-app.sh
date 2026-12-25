#!/bin/sh
# scripts/package-app.sh 的自测（B77b，ADR 0105）：打包一个假的 Keainie.app，核对包里有什么、sha256 对不对、
# 解开后用包里的 install-app.sh 能装上。只用临时目录，不碰「应用程序」，登记「打开方式」用假命令。CI 里跑。MIT。
set -eu
root=$(cd "$(dirname "$0")/.." && pwd)
work=$(mktemp -d "${TMPDIR:-/tmp}/keainie-package-app-test.XXXXXX")
trap 'rm -rf "${work:?}"' EXIT
fails=0

fake() {
    mkdir -p "$1/Contents/MacOS" "$1/Contents/Helpers"
    cat >"$1/Contents/Info.plist" <<EOF2
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>${2:-io.github.lexzeon.keainie}</string>
<key>CFBundleShortVersionString</key><string>0.1.0</string>
</dict></plist>
EOF2
    printf '#!/bin/sh\necho "keainie 0.1.0"\n' >"$1/Contents/Helpers/keainie"
    chmod +x "$1/Contents/Helpers/keainie"
    printf 'app' >"$1/Contents/MacOS/Keainie"
    if [ "${3:-}" != no-licenses ]; then
        mkdir -p "$1/Contents/Resources"
        printf 'MIT\n' >"$1/Contents/Resources/LICENSE"
        printf 'third party\n' >"$1/Contents/Resources/THIRD-PARTY-LICENSES.txt"
    fi
    # 访达会留下的扩展属性：包里不能带出 ._ 文件
    xattr -w com.apple.FinderInfo 0000000000000000000000000000000000000000000000000000000000000000 "$1/Contents/MacOS/Keainie" 2>/dev/null || true
}

expect() {
    if [ "$2" = "$3" ]; then
        echo "ok   $1"
    else
        echo "FAIL ${1}：应为「$3」，得到「$2」"
        fails=$((fails + 1))
    fi
}

# 1. 正常打包
fake "$work/build/Keainie.app"
mkdir -p "$work/out"
if sh "$root/scripts/package-app.sh" "$work/build/Keainie.app" "$work/out" keainie-app-test >"$work/log" 2>&1; then r=是; else r=否; fi
expect "打包成功" "$r" 是
expect "包和 sha256 文件都在" "$(find "$work/out" -type f | sed 's|.*/||' | sort | tr '\n' ' ')" "keainie-app-test.tar.gz keainie-app-test.tar.gz.sha256 "
if (cd "$work/out" && shasum -a 256 -c keainie-app-test.tar.gz.sha256 >/dev/null 2>&1); then r=是; else r=否; fi
expect "sha256 文件核对得上" "$r" 是
expect "sha256 文件里只写文件名，不带打包时的目录" "$(awk '{print $2}' "$work/out/keainie-app-test.tar.gz.sha256")" keainie-app-test.tar.gz
list=$(tar -tzf "$work/out/keainie-app-test.tar.gz" | sort)
expect "包里有 Keainie.app 和 install-app.sh，在同一层" \
    "$(printf '%s\n' "$list" | grep -cE '^(Keainie\.app/Contents/Info\.plist|install-app\.sh)$')" 2
expect "包里没有 ._ 文件" "$(printf '%s\n' "$list" | grep -c '/\._\|^\._' || true)" 0

# 2. 解开后用包里的脚本装：和 install.sh 以后的做法一样
mkdir -p "$work/unpack" "$work/apps"
tar -xzf "$work/out/keainie-app-test.tar.gz" -C "$work/unpack"
if [ -x "$work/unpack/install-app.sh" ]; then r=是; else r=否; fi
expect "包里的 install-app.sh 可以执行" "$r" 是
printf '#!/bin/sh\nexit 0\n' >"$work/lsregister" && chmod +x "$work/lsregister"
if KEAINIE_LSREGISTER="$work/lsregister" sh "$work/unpack/install-app.sh" "$work/unpack/Keainie.app" "$work/apps/Keainie.app" >"$work/log" 2>&1; then r=是; else r=否; fi
expect "解开后能装上" "$r" 是
expect "装上的命令行能跑" "$("$work/apps/Keainie.app/Contents/Helpers/keainie" --version 2>/dev/null || echo 跑不起来)" "keainie 0.1.0"

# 3. 不是 Keainie 的包不打；输出目录里已有同名包不覆盖
fake "$work/other/Keainie.app" com.example.other
if sh "$root/scripts/package-app.sh" "$work/other/Keainie.app" "$work/out" other >"$work/log" 2>&1; then r=是; else r=否; fi
expect "别人的 App 不打包" "$r" 否
before=$(shasum -a 256 "$work/out/keainie-app-test.tar.gz" | awk '{print $1}')
if sh "$root/scripts/package-app.sh" "$work/build/Keainie.app" "$work/out" keainie-app-test >"$work/log" 2>&1; then r=是; else r=否; fi
expect "同名包已经在时不覆盖" "$r" 否
expect "原来的包没被改" "$(shasum -a 256 "$work/out/keainie-app-test.tar.gz" | awk '{print $1}')" "$before"
# 4. 没带许可证文件的 App 不打包（分发编好的程序要附上）
fake "$work/nolicense/Keainie.app" io.github.lexzeon.keainie no-licenses
if sh "$root/scripts/package-app.sh" "$work/nolicense/Keainie.app" "$work/out" nolicense >"$work/log" 2>&1; then r=是; else r=否; fi
expect "没带许可证文件不打包" "$r" 否
expect "包里带着许可证文件" \
    "$(printf '%s\n' "$list" | grep -cE '^Keainie\.app/Contents/Resources/(LICENSE|THIRD-PARTY-LICENSES\.txt)$')" 2
# 自己写的 D3D12 和视频解码器：带了就要正好九个文件；发布的必须带
lib="$work/own/Keainie.app/Contents/Resources/d3d12"
fake "$work/own/Keainie.app"
mkdir -p "$lib/x86_64-windows" "$lib/i386-windows" "$lib/x86_64-unix"
for f in x86_64-windows/dxgi.dll x86_64-windows/d3d12.dll x86_64-unix/dxgi.so x86_64-unix/d3d12.so x86_64-unix/msmpeg2vdec.so x86_64-unix/msauddecmft.so x86_64-windows/msauddecmft.dll i386-windows/msauddecmft.dll; do printf 'x' >"$lib/$f"; done
own() { if sh "$root/scripts/package-app.sh" "$work/own/Keainie.app" "$work/out" "$1" >"$work/log" 2>&1; then echo 是; else echo 否; fi; }
expect "自己写的 D3D12、解码器缺一个文件不打包" "$(own missing)" 否
printf 'x' >"$lib/x86_64-windows/msmpeg2vdec.dll"
expect "九个文件齐了能打包" "$(own whole)" 是
printf 'x' >"$lib/x86_64-windows/d3d11.dll"
expect "多带一个别人的 dll 不打包" "$(own extra)" 否
if KEAINIE_REQUIRE_D3D12=1 sh "$root/scripts/package-app.sh" "$work/build/Keainie.app" "$work/out" without >"$work/log" 2>&1; then r=是; else r=否; fi
expect "发布时没带自己写的 D3D12 不打包" "$r" 否
# 5. 名字只能是字母、数字、点、横线（进 URL 和文件名）
if sh "$root/scripts/package-app.sh" "$work/build/Keainie.app" "$work/out" "../x" >"$work/log" 2>&1; then r=是; else r=否; fi
expect "名字带 ../ 不打包" "$r" 否

if [ "$fails" -ne 0 ]; then
    echo "$fails 项失败"
    exit 1
fi
echo "全部通过"
