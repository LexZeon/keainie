#!/bin/sh
# scripts/install.sh 的自测（B77，ADR 0076）：用假的系统命令走一遍「缺东西」的各个分支，不真的安装任何东西。MIT。
# 每种情况都要以错误退出，并且提示里有该有的话。CI 里跑。
set -eu
root=$(cd "$(dirname "$0")/.." && pwd)
work=$(mktemp -d "${TMPDIR:-/tmp}/keainie-install-test.XXXXXX")
trap 'rm -rf "${work:?}"' EXIT
mkdir -p "$work/home"
fails=0

# stub <命令名> <脚本内容>：放在 PATH 最前面的假命令
stub() {
    mkdir -p "$work/bin"
    printf '#!/bin/sh\n%s\n' "$2" >"$work/bin/$1"
    chmod +x "$work/bin/$1"
}

# check <说明> <输出里要有的话> <命令…>：没有终端（setsid）、空的家目录、只有系统的 PATH（没有 cargo、rustup）。
# 保险：下载（curl）、克隆（git）都是假的，会失败；PATH 里没有真的 cargo，构建也会失败。所以脚本万一没在该停的地方停下，
# 也走不到「装到应用程序」那一步（第一次写这个自测时，故意删掉一个检查做变异测试，脚本真的一路装到了 /Applications，ADR 0076）。
check() {
    name=$1
    want=$2
    shift 2
    stub curl 'exit 97'
    stub git 'exit 97'
    code=0
    out=$(HOME="$work/home" PATH="$work/bin:/usr/bin:/bin:/usr/sbin:/sbin" \
        perl -MPOSIX -e 'POSIX::setsid(); exec @ARGV or die "exec: $!"' -- "$@" </dev/null 2>&1) || code=$?
    if [ "$code" -ne 0 ] && printf '%s\n' "$out" | grep -q -- "$want"; then
        echo "ok   $name"
    else
        echo "FAIL ${name}（退出码 ${code}）"
        printf '%s\n' "$out" | sed 's/^/     /'
        fails=$((fails + 1))
    fi
    rm -rf "${work:?}/bin"
}

stub sysctl 'echo 0'
check "不是 Apple 芯片" "只支持 Apple 芯片" sh "$root/scripts/install.sh"

stub sw_vers 'echo 14.6'
check "macOS 太旧" "要 macOS 15 起，这台 Mac 是 14.6" sh "$root/scripts/install.sh"

export KT_MARK="$work/clt-asked"
# shellcheck disable=SC2016 # 假命令里的 $1、$KT_MARK 要等它运行时再展开
stub xcode-select 'case "$1" in -p) exit 2 ;; --install) touch "$KT_MARK" ;; esac'
check "没有 Xcode 命令行工具" "点「安装」" sh "$root/scripts/install.sh"
if [ -e "$KT_MARK" ]; then
    echo "ok   打开了苹果的安装窗口"
else
    echo "FAIL 没有运行 xcode-select --install"
    fails=$((fails + 1))
fi

check "没有 Rust、没有终端可问" "没有装 Rust" sh "$root/scripts/install.sh"

# 没有 Rosetta 2：一开始就提醒，安装继续往下走（这里到 Rust 那一步停下）
stub arch 'exit 1'
check "没有 Rosetta 时一开始就提醒" "还没装苹果的 Rosetta 2" sh "$root/scripts/install.sh"

# shellcheck disable=SC2016 # 同上
stub cargo 'case "$1" in --version) echo "cargo 1.80.0 (0000000 2024-01-01)" ;; *) exit 97 ;; esac'
check "Rust 太旧（没有 rustup）" "Rust 是 1.80.0" sh "$root/scripts/install.sh"

# 用 curl | sh 的方式运行（$0 不是 install.sh）时，放源码的地方被别的东西占了
mkdir -p "$work/occupied"
cp "$root/scripts/install.sh" "$work/piped"
export KEAINIE_SRC="$work/occupied"
check "放源码的地方被占了" "不是 Keainie 的源码" env KEAINIE_FROM_SOURCE=1 sh "$work/piped"
unset KEAINIE_SRC

# 钉的预构建包：标签和 sha256 要么都空着，要么标签是 app-v<版本>[-<序号>]、sha256 是 64 位十六进制（ADR 0106）
tag=$(sed -n 's/^app_tag=//p' "$root/scripts/install.sh" | tr -d '"')
sha=$(sed -n 's/^app_sha256=//p' "$root/scripts/install.sh" | tr -d '"')
if { [ -z "$tag" ] && [ -z "$sha" ]; } ||
    { printf '%s\n' "$tag" | grep -Eq '^app-v[0-9]+\.[0-9]+\.[0-9]+(-[0-9]+)?$' &&
        printf '%s\n' "$sha" | grep -Eq '^[0-9a-f]{64}$'; }; then
    echo "ok   钉的预构建包格式对（${tag:-没钉}）"
else
    echo "FAIL 钉的预构建包格式不对：app_tag=${tag} app_sha256=${sha}"
    fails=$((fails + 1))
fi

# 下载预先构建好的 Keainie.app（B77b，ADR 0106）：用一份钉了假包的 install.sh，curl 是假的（从本地复制假包）。
# 假包里的 install-app.sh 只记下参数、然后报失败，所以 install.sh 一定停在「装」这一步，绝不会碰到「应用程序」
# 和这台 Mac 上真装着的 Keainie
mkdir -p "$work/pkg/stage"
cat >"$work/pkg/stage/install-app.sh" <<'EOF'
#!/bin/sh
printf '%s\n' "$@" >"$KT_INSTALL_ARGS"
echo "假的 install-app.sh：不真的装" >&2
exit 1
EOF
mkdir -p "$work/pkg/stage/Keainie.app/Contents"
(cd "$work/pkg/stage" && COPYFILE_DISABLE=1 tar -czf "$work/pkg/app.tar.gz" Keainie.app install-app.sh)
pkg_sha=$(shasum -a 256 "$work/pkg/app.tar.gz" | awk '{print $1}')
# pinned <sha256>：钉了 app-v0.1.0-test 和给定 sha256 的 install.sh，用 curl | sh 的方式运行（$0 不是 install.sh）
pinned() {
    sed -e 's/^app_tag=.*/app_tag=app-v0.1.0-test/' -e "s/^app_sha256=.*/app_sha256=$1/" \
        "$root/scripts/install.sh" >"$work/pinned"
}
export KT_PKG="$work/pkg/app.tar.gz" KT_INSTALL_ARGS="$work/install-args" KT_CURL_URL="$work/curl-url"
# shellcheck disable=SC2016 # 假命令里的变量要等它运行时再展开
fake_curl='out=; url=; while [ $# -gt 0 ]; do case "$1" in -o) out=$2; shift ;; https://*) url=$1 ;; esac; shift; done
printf "%s\n" "$url" >"$KT_CURL_URL"; cp "$KT_PKG" "$out"'
# prebuilt <说明> <输出里要有的话> [sha256]：和 check 一样没有终端、空家目录，但 curl 换成从本地复制假包；
# xcode-select 被调用就留记号（下载预构建包不该要 Xcode 命令行工具）
prebuilt() {
    name=$1
    want=$2
    pinned "${3:-$pkg_sha}"
    rm -f "$KT_INSTALL_ARGS" "$KT_CURL_URL" "$work/clt-touched"
    stub curl "$fake_curl"
    stub git 'exit 97'
    # shellcheck disable=SC2016 # 同上
    stub xcode-select 'touch "$KT_CLT"; exit 2'
    code=0
    out=$(HOME="$work/home" KT_CLT="$work/clt-touched" PATH="$work/bin:/usr/bin:/bin:/usr/sbin:/sbin" \
        perl -MPOSIX -e 'POSIX::setsid(); exec @ARGV or die "exec: $!"' -- sh "$work/pinned" </dev/null 2>&1) || code=$?
    if [ "$code" -ne 0 ] && printf '%s\n' "$out" | grep -q -- "$want"; then
        echo "ok   $name"
    else
        echo "FAIL ${name}（退出码 ${code}）"
        printf '%s\n' "$out" | sed 's/^/     /'
        fails=$((fails + 1))
    fi
    rm -rf "${work:?}/bin"
}
expect_file() {
    if [ "$2" = "$3" ]; then
        echo "ok   $1"
    else
        echo "FAIL ${1}：应为「$3」，得到「$2」"
        fails=$((fails + 1))
    fi
}

prebuilt "预构建包：sha256 对上了才交给包里的安装脚本" "原来装的那份没动"
expect_file "下载的是钉死的发布地址" "$(cat "$KT_CURL_URL" 2>/dev/null)" \
    "https://github.com/LexZeon/keainie/releases/download/app-v0.1.0-test/keainie-app-v0.1.0-test.tar.gz"
if [ -w /Applications ]; then dest=/Applications/Keainie.app; else dest="$work/home/Applications/Keainie.app"; fi
expect_file "装到哪：和 build-app.sh 一样选" "$(sed -n 2p "$KT_INSTALL_ARGS" 2>/dev/null)" "$dest"
expect_file "预构建包不要 Xcode 命令行工具" "$([ -e "$work/clt-touched" ] && echo 问了 || echo 没问)" 没问

prebuilt "预构建包：sha256 对不上就不装" "对不上" "$(printf '0%.0s' $(seq 64))"
expect_file "sha256 对不上时没运行包里的安装脚本" "$([ -e "$KT_INSTALL_ARGS" ] && echo 运行了 || echo 没运行)" 没运行

fake_curl='exit 22'
prebuilt "预构建包：下载失败就停下" "下载 Keainie.app 失败"
expect_file "下载失败时没运行包里的安装脚本" "$([ -e "$KT_INSTALL_ARGS" ] && echo 运行了 || echo 没运行)" 没运行

# 没钉预构建包、或者 KEAINIE_FROM_SOURCE=1 时，照旧从源码构建：先要 Xcode 命令行工具
cp "$root/scripts/install.sh" "$work/unpinned"
sed -i '' -e 's/^app_tag=.*/app_tag=/' -e 's/^app_sha256=.*/app_sha256=/' "$work/unpinned"
stub xcode-select 'exit 2'
check "没钉预构建包时照旧从源码构建" "点「安装」" sh "$work/unpinned"
pinned "$pkg_sha"
stub xcode-select 'exit 2'
check "KEAINIE_FROM_SOURCE=1 时从源码构建" "点「安装」" env KEAINIE_FROM_SOURCE=1 sh "$work/pinned"

# 下到一半断网（顾问审查 649f884）：curl | sh 是边下边跑的，没下完整的脚本必须什么都不做。
# 脚本整个包在 main() 里、最后一行才调用，截断的脚本只是一个没写完的函数，sh 报语法错，不执行任何一步
total=$(wc -l <"$root/scripts/install.sh")
for pct in 10 25 50 75 90 99; do
    n=$((total * pct / 100))
    head -n "$n" "$root/scripts/install.sh" >"$work/cut-$pct"
    stub curl 'exit 97'
    stub git 'exit 97'
    code=0
    out=$(HOME="$work/home" PATH="$work/bin:/usr/bin:/bin:/usr/sbin:/sbin" \
        perl -MPOSIX -e 'POSIX::setsid(); exec @ARGV or die "exec: $!"' -- sh "$work/cut-$pct" </dev/null 2>&1) || code=$?
    # 没下到 main() 的开头时什么都还没定义，正常退出也算对；要紧的是一步都没开始
    if ! printf '%s\n' "$out" | grep -q "安装 Keainie"; then
        echo "ok   只下了 ${pct}% 的脚本：什么都没做"
    else
        echo "FAIL 只下了 ${pct}% 的脚本就开始执行了（退出码 ${code}）"
        printf '%s\n' "$out" | head -5 | sed 's/^/     /'
        fails=$((fails + 1))
    fi
    rm -rf "${work:?}/bin"
done

if [ "$fails" -ne 0 ]; then
    echo "install.sh 自测有 ${fails} 项失败"
    exit 1
fi
echo "install.sh 自测全部通过"
