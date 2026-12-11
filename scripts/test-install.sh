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

# shellcheck disable=SC2016 # 同上
stub cargo 'case "$1" in --version) echo "cargo 1.80.0 (0000000 2024-01-01)" ;; *) exit 97 ;; esac'
check "Rust 太旧（没有 rustup）" "Rust 是 1.80.0" sh "$root/scripts/install.sh"

# 用 curl | sh 的方式运行（$0 不是 install.sh）时，放源码的地方被别的东西占了
mkdir -p "$work/occupied"
cp "$root/scripts/install.sh" "$work/piped"
export KEAINIE_SRC="$work/occupied"
check "放源码的地方被占了" "不是 Keainie 的源码" sh "$work/piped"
unset KEAINIE_SRC

if [ "$fails" -ne 0 ]; then
    echo "install.sh 自测有 ${fails} 项失败"
    exit 1
fi
echo "install.sh 自测全部通过"
