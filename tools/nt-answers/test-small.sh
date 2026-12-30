#!/bin/bash
# SPDX-License-Identifier: MIT
# timeout(1)：题结束了，继承输出的后代还在。只等主进程，收尾要用这道题的家。
set -eu
here=$(cd "$(dirname "$0")" && pwd)
dir=$(mktemp -d)
trap 'rm -rf "${dir:?}"' EXIT
cp "$here"/{small,links}.sh "$dir/"
printf 'sample.c\tanswer\t1\tbatch\n' > "$dir/small.txt"
echo ok > "$dir/answer"
printf '#!/bin/bash\nexit 0\n' > "$dir/x86_64-w64-mingw32-gcc"
cat > "$dir/base" <<'BASE'
#!/bin/bash
case "$*" in
    *nothing-*) exit 0 ;;
    --stop*)
        test -z "${KEAINIE_BASE_HOME:-}" && test "$PWD" = "$KEAINIE_HOME" || exit 1
        echo "$PWD" >> "$LOG"
        touch "$PWD/stopped"
        exit 0 ;;
esac
test "${KEAINIE_BASE_BATCH:-}" = 1 || exit 1
printf 'ok\r\n'
# 持有标准输出，最多等两秒。若先等管道关上再收尾，就会多出一行。
(for ((i=0;i<40;i++)); do test ! -f stopped || exit 0; sleep .05; done; echo late) &
exit 124
BASE
chmod +x "$dir/base" "$dir/x86_64-w64-mingw32-gcc"
cp "$dir/x86_64-w64-mingw32-gcc" "$dir/i686-w64-mingw32-gcc"
export PATH="$dir:$PATH" LOG="$dir/log" KEAINIE_BASE_HOME="$dir/other"
"$dir/small.sh" "$dir/base" "$dir" "$dir/work"
cmp "$dir/answer" "$dir/work/sample.txt"
test "$(wc -l < "$LOG")" -eq 1
case $(cat "$LOG") in "$dir"/work/h.*/home-sample) ;; *) exit 1 ;; esac

# 点名的题题单里没有（写错后缀、漏了文件夹）：说出是哪几个、一题不跑、退出 2。以前悄悄略过，少跑了也看不出来。
status=0; said=$("$dir/small.sh" "$dir/base" "$dir" "$dir/named" sample.c sample.cpp gone.c 2>&1) || status=$?
test "$status" = 2
case $said in *sample.cpp*gone.c*) ;; *) exit 1 ;; esac
test "$(wc -l < "$LOG")" -eq 1

# 同一个输出目录重跑。第一轮已经写完、还未计分时，第二轮只写了一半。
# 原来两轮同用 print.raw，第一轮只读到半份，还会把第二轮在写的文件删掉。
printf 'print.c\tanswer\t2\t-\n' > "$dir/small.txt"
printf 'first\nlast\n' > "$dir/answer"
cat > "$dir/print-base" <<'BASE'
#!/bin/bash
case "$*" in *nothing-*|--stop*) exit 0 ;; esac
test "${KEAINIE_BASE_PRINT_TEST:-}" = 1 || exit 1
printf 'first\r\n'
if [ "$ROUND" = 1 ]; then
    printf 'last\r\n'
    touch "$LOG.ready"
    for ((i=0;i<200;i++)); do test ! -f "$LOG.half" || exit 0; sleep .05; done
else
    touch "$LOG.half"
    for ((i=0;i<200;i++)); do
        if test -f "$LOG.scored"; then printf 'last\r\n'; exit 0; fi
        sleep .05
    done
fi
exit 1
BASE
chmod +x "$dir/print-base"
unset KEAINIE_BASE_PRINT_TEST
ROUND=1 "$dir/small.sh" "$dir/print-base" "$dir" "$dir/work" & first=$!
for ((i=0;i<200;i++)); do test ! -f "$LOG.ready" || break; sleep .05; done
test -f "$LOG.ready"
ROUND=2 "$dir/small.sh" "$dir/print-base" "$dir" "$dir/work" & second=$!
status=0
wait "$first" || status=1
touch "$LOG.scored"
wait "$second" || status=1
test "$status" = 0
cmp "$dir/answer" "$dir/work/print.txt"

# 真 Windows print2d 的通知可以和返回交错，但不能倒序，失败退出也不能靠已写的行得分。
printf 'print2d.c\tanswer\t5\t-\n' > "$dir/small.txt"
printf 'Print2D/case\t0\nPrint2D/status\tpage\nPrint2D/AddPage\t0\nPrint2D/status\tdone\nPrint2D/Close\t0\n' > "$dir/answer"
cat > "$dir/print2d-base" <<'BASE'
#!/bin/bash
case "$*" in *nothing-*|--stop*) exit 0 ;; esac
test "${KEAINIE_BASE_PRINT_TEST:-}" = 1 || exit 1
printf 'Print2D/case\t0\nPrint2D/AddPage\t0\nPrint2D/Close\t0\n'
if [ "$ROUND" = reverse ]; then
    printf 'Print2D/status\tdone\nPrint2D/status\tpage\n'
else
    printf 'Print2D/status\tpage\nPrint2D/status\tdone\n'
fi
echo END
if [ "$ROUND" = timeout ]; then exit 124; fi
exit 0
BASE
chmod +x "$dir/print2d-base"
ROUND=ok "$dir/small.sh" "$dir/print2d-base" "$dir" "$dir/work"
for kind in reverse timeout; do
    if ROUND=$kind "$dir/small.sh" "$dir/print2d-base" "$dir" "$dir/work" > "$dir/rejected"; then exit 1; fi
    grep -q '退步：' "$dir/rejected"
done
grep -q '打印题退出 124' "$dir/work/print2d.err"
