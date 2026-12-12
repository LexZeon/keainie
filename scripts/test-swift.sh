#!/bin/sh
# Keainie.app 的 Swift 单元测试（apps/macos/tests）：逐个编译、运行，CI 里跑（ADR 0104）。MIT。
# 要 Xcode 命令行工具的 swiftc。新加的测试文件要在下面登记，没登记的直接报错，免得写了测试却没人跑。
set -eu
root=$(cd "$(dirname "$0")/.." && pwd)
mac="$root/apps/macos"
work=$(mktemp -d "${TMPDIR:-/tmp}/keainie-swift-tests.XXXXXX")
trap 'rm -rf "$work"' EXIT

# 登记表：测试文件名（不带 .swift）和要一起编译的源文件、编译选项
registered=" diagnose-report job-output launcher-scale open-with progress-text settings-changes "
for f in "$mac"/tests/*.swift; do
    name=$(basename "$f" .swift)
    case "$registered" in
        *" $name "*) ;;
        *)
            echo "错误：$f 没在 scripts/test-swift.sh 里登记" >&2
            exit 1
            ;;
    esac
done

failed=0
run() {
    name=$1
    shift
    if ! xcrun swiftc -swift-version 5 -target arm64-apple-macos15 "$@" "$mac/tests/$name.swift" \
        -o "$work/$name" 2>"$work/$name.log"; then
        echo "FAIL ${name}：编译失败" >&2
        cat "$work/$name.log" >&2
        failed=$((failed + 1))
        return 0
    fi
    if "$work/$name" >"$work/$name.out" 2>&1; then
        echo "ok   $name"
    else
        echo "FAIL ${name}：" >&2
        cat "$work/$name.out" >&2
        failed=$((failed + 1))
    fi
}

run diagnose-report "$mac/DiagnoseReport.swift"
run job-output -D JOB_OUTPUT_TEST "$mac/main.swift"
run launcher-scale "$mac/LauncherScale.swift"
run open-with "$mac/OpenWith.swift"
run progress-text "$mac/ProgressText.swift"
run settings-changes "$mac/SettingsChoice.swift"

if [ "$failed" -ne 0 ]; then
    echo "$failed 项失败" >&2
    exit 1
fi
echo "Swift 测试全部通过"
