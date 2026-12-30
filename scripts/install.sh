#!/bin/sh
# Keainie 一句话安装（B77，ADR 0076）。MIT。
#
#   curl -fsSL https://raw.githubusercontent.com/LexZeon/keainie/main/scripts/install.sh | sh
#
# 做的事：
# 1. 检查是 Apple 芯片的 Mac、macOS 15 起；
# 2. 下载预先构建好的 Keainie.app（约 2 MB，按下面钉死的 sha256 核对），装到「应用程序」，再装默认的 Wine 运行时。
#    不用装 Xcode 命令行工具和 Rust（B77b，ADR 0105、0106）。
# 在源码目录里运行 scripts/install.sh、设了 KEAINIE_FROM_SOURCE=1、或者还没钉预构建包时，改为从源码构建：
#    检查 Xcode 命令行工具（没有就打开苹果的安装窗口）、下载或更新源码（默认 ~/.keainie/src）、
#    检查 Rust（没有的话问你要不要用官方的 rustup 装到你的用户目录）、构建 Keainie.app 装到「应用程序」。
# 不用 sudo，不改系统设置；系统弹窗、许可协议都由你自己点。
#
# 整个脚本包在 main() 里，最后一行才调用：curl | sh 是边下边跑的，下到一半断网时 sh 只读到一个没写完的函数，
# 报语法错，一步都不执行（顾问审查 649f884；scripts/test-install.sh 测截断）。
set -eu

repo=https://github.com/LexZeon/keainie.git
# 预先构建好的 Keainie.app（CI 的 .github/workflows/app.yml 构建、发布到 GitHub Releases）：标签和 sha256 钉死，
# 发新版时这两行一起改。空着时没有预构建包，照旧从源码构建
app_tag="app-v0.1.0-1"
app_sha256="5a72f7d4827dd426100c962976ebe0bdba5f2c591bcaa5e4dd0d9e3c9e5dfb2e"

say() { printf '%s\n' "$*"; }
die() {
    printf '错误：%s\n' "$*" >&2
    exit 1
}
# 问一句，回车或 y 算同意。`curl | sh` 时标准输入是脚本本身，所以从终端读；没有终端就当不同意
ask() {
    if ! (: </dev/tty) 2>/dev/null; then
        return 1
    fi
    printf '%s [Y/n] ' "$1" >/dev/tty
    read -r answer </dev/tty || return 1
    case "$answer" in
    "" | y | Y | yes | YES | 是 | 好) return 0 ;;
    *) return 1 ;;
    esac
}

# 下载预先构建好的 Keainie.app，按钉死的 sha256 核对，用包里的 install-app.sh 装（B77b，ADR 0106）。装到的位置写进 app
install_prebuilt() {
    url="https://github.com/LexZeon/keainie/releases/download/$app_tag/keainie-$app_tag.tar.gz"
    say "下载 Keainie.app（预先构建好的 ${app_tag}，约 2 MB）"
    dl=$(mktemp -d "${TMPDIR:-/tmp}/keainie-download.XXXXXX")
    trap 'rm -rf "${dl:?}"' EXIT
    curl -fL --retry 3 --proto '=https' --tlsv1.2 -sS -o "$dl/app.tar.gz" "$url" ||
        die "下载 Keainie.app 失败（${url}），检查网络后再运行一次"
    got=$(shasum -a 256 "$dl/app.tar.gz" | awk '{print $1}')
    [ "$got" = "$app_sha256" ] ||
        die "下载的文件和钉死的 sha256 对不上（得到 ${got}），没有安装。稍后再运行一次；一直这样请开 issue"
    mkdir "$dl/unpack"
    tar -xzf "$dl/app.tar.gz" -C "$dl/unpack" || die "解不开下载的包，没有安装"
    [ -d "$dl/unpack/Keainie.app" ] && [ -f "$dl/unpack/install-app.sh" ] || die "下载的包里缺东西，没有安装"
    # 装到哪：和 build-app.sh 一样，/Applications 能写就装那里，不然 ~/Applications；另一处的旧副本删掉
    if [ -w /Applications ]; then
        app=/Applications/Keainie.app
        other="$HOME/Applications/Keainie.app"
    else
        app="$HOME/Applications/Keainie.app"
        other=/Applications/Keainie.app
    fi
    # 先复制到临时位置、核对完整再换上，失败时原来那份留着（ADR 0099）
    sh "$dl/unpack/install-app.sh" "$dl/unpack/Keainie.app" "$app" "$other" ||
        die "安装 Keainie.app 失败（上面是原因），原来装的那份没动"
}

# 从源码构建 Keainie.app 并装好，装到的位置写进 app（开发者、没钉预构建包时）
build_from_source() {
    # 2. Xcode 命令行工具（swiftc 构建 Keainie.app，git 下载源码）
    if ! xcode-select -p >/dev/null 2>&1 || ! xcrun --find swiftc >/dev/null 2>&1; then
        say "需要苹果的 Xcode 命令行工具（约 1 GB），构建 Keainie 要用。"
        xcode-select --install >/dev/null 2>&1 || true
        die "已经请系统打开安装窗口：在窗口里点「安装」并同意苹果的许可协议，装好后再运行一次这条命令。没看到窗口的话，在终端里运行 xcode-select --install"
    fi

    # 3. 源码：在源码目录里运行就用那份，不然下载到 ~/.keainie/src
    if [ -n "$src" ]; then
        say "用这份源码：${src}"
    else
        src=${KEAINIE_SRC:-${KEAINIE_HOME:-$HOME/.keainie}/src}
        if [ -d "$src/.git" ]; then
            say "更新源码：${src}"
            git -C "$src" pull --ff-only --quiet || die "更新 ${src} 失败（里面有改动的话，挪走这个文件夹再运行一次）"
        elif [ -e "$src" ]; then
            die "${src} 已经存在，但不是 Keainie 的源码；挪走它，或者设 KEAINIE_SRC 换个地方"
        else
            say "下载源码到 ${src}"
            mkdir -p "$(dirname "$src")"
            git clone --depth 1 --quiet "$repo" "$src"
        fi
    fi

    # 4. Rust：版本钉在 rust-toolchain.toml 里
    [ -x "$HOME/.cargo/bin/rustup" ] && PATH="$HOME/.cargo/bin:$PATH"
    if ! command -v rustup >/dev/null 2>&1; then
        if command -v cargo >/dev/null 2>&1; then
            # 没有 rustup（比如 Homebrew 装的 Rust）：版本够新就用它
            need=$(sed -n 's/^rust-version = "\(.*\)"$/\1/p' "$src/Cargo.toml" | head -1)
            have=$(cargo --version | awk '{print $2}')
            lowest=$(printf '%s\n%s\n' "$need" "$have" | sort -t. -k1,1n -k2,2n -k3,3n | head -1)
            [ "$lowest" = "$need" ] || die "这台 Mac 上的 Rust 是 ${have}，Keainie 要 ${need} 起：升级 Rust 后再运行一次"
        else
            say "需要 Rust 来构建 Keainie：用官方的 rustup 装到你的用户目录（~/.cargo、~/.rustup，几百 MB，不用管理员密码）。"
            if ask "现在安装 Rust 吗？"; then
                curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain none
                PATH="$HOME/.cargo/bin:$PATH"
            else
                die "没有装 Rust。可以自己运行 curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh 装好后再运行一次这条命令"
            fi
        fi
    fi
    export PATH
    if command -v rustup >/dev/null 2>&1; then
        channel=$(sed -n 's/^channel = "\(.*\)"$/\1/p' "$src/rust-toolchain.toml")
        say "准备 Rust ${channel}"
        # rustup 的英文提示只在出错时打出来
        if ! out=$(rustup toolchain install "$channel" --profile minimal 2>&1); then
            printf '%s\n' "$out" >&2
            die "装 Rust ${channel} 失败（上面是 rustup 的原话）；检查网络后再运行一次"
        fi
    fi

    # 5. 构建、装到「应用程序」（在源码目录里构建，rustup 才会用 rust-toolchain.toml 里钉死的版本）
    say "构建 Keainie.app（第一次要几分钟）"
    cd "$src"
    # 装在哪由 build-app.sh 告诉我们：/Applications 和 ~/Applications 都有副本时不能自己猜（顾问 issue #2，B90）
    installed=$(mktemp "${TMPDIR:-/tmp}/keainie-installed.XXXXXX")
    KEAINIE_INSTALLED_TO="$installed" sh scripts/build-app.sh --install
    app=$(cat "$installed")
    rm -f "$installed"
    keainie="$app/Contents/Helpers/keainie"
    [ -n "$app" ] && [ -x "$keainie" ] || die "没找到装好的 Keainie.app"
}

main() {
    say "== 安装 Keainie（可爱捏）"

    # 1. 机器
    [ "$(uname -s)" = Darwin ] || die "Keainie 只能装在 Mac 上"
    [ "$(sysctl -n hw.optional.arm64 2>/dev/null || true)" = 1 ] || die "Keainie 只支持 Apple 芯片（M1 起）的 Mac"
    macos=$(sw_vers -productVersion)
    [ "${macos%%.*}" -ge 15 ] || die "Keainie 要 macOS 15 起，这台 Mac 是 ${macos}，先在「系统设置 → 通用 → 软件更新」里升级"
    # Rosetta 2：Wine 运行时是 x86_64 的，运行 Windows 程序要它。装它要同意苹果的许可协议，由用户自己做。
    # 一开始就说，用户可以边等构建边装；最后再提醒一次（装运行时本身只下载、解压，不需要它）
    rosetta=yes
    if ! arch -x86_64 /usr/bin/true 2>/dev/null; then
        rosetta=no
        say "提醒：这台 Mac 还没装苹果的 Rosetta 2，运行 Windows 程序要用。安装照常继续；可以现在另开一个终端窗口运行 softwareupdate --install-rosetta（要同意苹果的许可协议）。"
    fi

    # 2. 在源码目录里运行就用那份源码构建（开发者）；不然有钉好的预构建包就下载它，不用 Xcode 命令行工具和 Rust
    src=
    case "$0" in
    */install.sh | install.sh)
        here=$(cd "$(dirname "$0")/.." && pwd)
        [ -f "$here/Cargo.toml" ] && [ -f "$here/scripts/build-app.sh" ] && src=$here
        ;;
    esac
    if [ -z "$src" ] && [ -n "$app_tag" ] && [ "${KEAINIE_FROM_SOURCE:-}" != 1 ]; then
        install_prebuilt
    else
        build_from_source
    fi
    keainie="$app/Contents/Helpers/keainie"
    [ -n "$app" ] && [ -x "$keainie" ] || die "没找到装好的 Keainie.app"

    # 已有的启动器换成新装的 keainie、带上新功能（按住 Option 双击先看启动设置，ADR 0077）
    # ADR 0395：更新没成不影响主体安装，保留命令行给出的原因和下一步。
    if ! "$keainie" launcher update >/dev/null; then
        say "'$keainie' launcher update"
    fi

    say "安装默认的 Wine 运行时（核对 sha256）"
    if ! "$keainie" runtime install; then
        say "提醒：运行时没装好，稍后可以运行 '$keainie' runtime install 重试"
    fi

    if [ "$rosetta" = no ]; then
        say ""
        say "还差一步：Wine 运行时要苹果的 Rosetta 2。在终端里运行 softwareupdate --install-rosetta，按提示同意苹果的许可协议。"
    fi

    say ""
    say "装好了：${app}"
    say "- 在「应用程序」里能找到 Keainie；在访达里双击 .exe、.msi 就用它运行"
    say "- 以后更新：再运行一次这条安装命令"
    say "- 命令行（给开发者和 Claude 用）：${keainie}"
    say ""
    # 接上开源社区：哪里求助、怎么一起开发；M3 以后的芯片还没人实测过，请用户帮忙（docs/m3-plus.md）
    say "遇到问题、有建议、想一起开发：https://github.com/LexZeon/keainie/issues"
    chip=$(sysctl -n machdep.cpu.brand_string 2>/dev/null || true)
    case "$chip" in
    *M1* | *M2*) ;;
    *) say "这台 Mac 是 ${chip:-新的 Apple 芯片}，Keainie 还没在这种芯片上实测过。欢迎帮忙测一下、一起适配：https://github.com/LexZeon/keainie/issues/new?template=hardware-report.yml" ;;
    esac
    # 打开 Keainie 的说明窗口，用户马上能看到装好的应用和下一步（没有图形界面时，比如 ssh 登录，就算了）
    open "$app" >/dev/null 2>&1 || true
}

main "$@"
