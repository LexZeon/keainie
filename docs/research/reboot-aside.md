# 续装时连续两次坏账，旧单的名字也被占了（B137⑫）

2026-12-28。Server 2025 的 [64 位](../../tools/nt-answers/reboot.windows-2025.txt)和
[32 位](../../tools/nt-answers/small32/reboot.windows-2025.txt)答卷里，删除那一段以三个空字符结尾，允许覆盖的目标前有感叹号。
真机只问到了登记。进度本和旧单是底座自己的，留底按 [ADR 0321 第 3、8 条](../adr/0321-restart-when-nothing-is-running.md)。
[上次损坏进度的测试](reboot-progress.md)核对了新稿和第一次留下的坏账。

## 第一次留好的原件去了哪

加题后先跑改前实现。aarch64 在同一临时目录重开注册表。先后登记删 one 和删 two，每次都做到删除后中断，
在原名写入新稿，把进度本末字节翻一位，再接手。两个新稿都在，下一张改名单也能完成。两次诊断却都报留在
`reboot.broken`。逐字节比第一本时读到了第二本，路径末段从 UTF-16 的 111、110、101 变成了 116、119、111。

另一题让 `reboot.old` 指向一份文字恰好相同的文档。旧代码沿链接读到了相同内容，撤掉了登记，另存的文件找不到。
改前节选如下。

~~~text
assertion `left == right` failed: reboot.broken
---- reboot::tests::aside_skips_occupied_names stdout ----
Error: Os { code: 2, kind: NotFound, message: "No such file or directory" }
test result: FAILED. 0 passed; 2 failed; 0 ignored; 0 measured; 1047 filtered out; finished in 0.07s
~~~

## 两类留底

[宿主](../../base/crates/host/src/reboot.rs)共用原名、.2、.3 依次往后的规则。登记格式、进度格式和正常换文件的路径不变。

- 坏账要挪原件。按 Apple renameatx_np(2)，在打开的目录里复用[改到空名](../../base/crates/host/src/files/moves.rs)的操作，重名才试下一个。即使旧名是同一进度本的硬链接，原来的 `reboot.todo` 也必须消失，否则下一圈仍会读到它。
- 旧单先独占新建，再写成可读的字。重名时按 Apple open(2)、stat(2) 查是不是上回已写好还没撤登记的那一份。跳过特殊文件，不跟符号链接，读入至多应有长度加一。初改只防符号链接，加同文硬链接后又报 `2 passed; 1 failed`。现在还要核对打开的文件只有一个名字。写入失败时复用[凭据清理](../../base/crates/host/src/files/remains.rs)，核对设备、文件号和建立时间。没建成的文件不做清理。
- 占名题给两种留底都摆上同文符号链接、非空目录、不同内容的普通文件和同文硬链接。两边都要用 .5，前四份不动。再放回相同登记，.5 可以复用，不再多出 .6。
- 把自建目录设成只读，坏账挪不走时核对原件和登记。恢复后先按子进程方式只收坏账。目录再次只读时旧单写不成，登记仍在。恢复后再开，核对两份留底和原文档。

未模拟真实盘满、断电或外部进程在核对后立即换件。独占接手只约束底座进程。单个普通文件的内容完全相同时，仍分不出是否由底座所写。
卷不支持 RENAME_EXCL 时沿用原来的占位或先查空再改名，最后一步仍有空当。

## 双架构单测

逐组跑，线程数设为一。宿主筛选 `reboot:: hive::tests:: files::moves:: review_replaced_ticket`，跳过起 400 个线程的
`one_of_many_goes_on_with_what_was_left`。忽略的是手工计时题。NT 筛选 `reboot:: file::tests:: share:: registry::`。
以下每组先宿主后 NT。注册表压短失败题把自己的临时目录设成只读，按预期报 `Permission denied (os error 13)`。

~~~text
aarch64
test result: ok. 122 passed; 0 failed; 2 ignored; 0 measured; 927 filtered out; finished in 14.33s
test result: ok. 97 passed; 0 failed; 0 ignored; 0 measured; 1036 filtered out; finished in 1.70s
x86_64
test result: ok. 124 passed; 0 failed; 3 ignored; 0 measured; 1035 filtered out; finished in 14.67s
test result: ok. 97 passed; 0 failed; 0 ignored; 0 measured; 1036 filtered out; finished in 2.67s
~~~

四道新题在每个架构上各串行复跑五轮，40/40 通过。下面的命令通过 bash -n 和 ShellCheck，两个位数的 restart.c 也都编过，未在沙盒里启动。

## 沙盒外复测

在带本地 rt 和两种 MinGW 的验收工作树根执行。用 [M10 自制程序](../../tools/milestones/install/restart.c) 分两次登记，
换另一种位数的程序接手。第一回移走盘符记号模拟旧版，预期保留两份文件，第二回正常覆盖。两回都预放损坏的进度本，逐份查留底。
该命令只做顺序接手，不测两进程抢先或真实强退。

~~~bash
set -eu
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_RT="$PWD/rt"
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/reboot-aside.XXXXXX")
trap 'rm -rf -- "${work:?}"' EXIT
export TMPDIR="$work" KEAINIE_HOME="$work/home"
mkdir "$KEAINIE_HOME" "$work/bin"
(
cd base
for target in aarch64-apple-darwin x86_64-apple-darwin; do
    cargo test --offline --locked -j 3 --target "$target" -p base-host --lib -- reboot::tests::aside_ --test-threads=1
done
cargo build --offline --locked -j 3 -p base-host --target x86_64-apple-darwin
)
b="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
out=$(find "$b/build" -name winemac.so -exec ls -t {} + | head -1)
test -n "$out"
cp -c "$b/keainie-base" "$b/libbase_host.dylib" "${out%/*}"/*.so "$work/bin/"
for arch in x86_64 i686; do
    "$arch-w64-mingw32-gcc" -O1 -static -municode -o "$work/$arch.exe" tools/milestones/install/restart.c -ladvapi32 -luser32
done
cd "$work"
run_restart() {
    "$work/bin/keainie-base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$work/$1.exe" "${@:2}" </dev/null
}
d="$KEAINIE_HOME/base"
c="$d/drive_c/捏捏重启"
run_restart i686 stage
mv "$d/reboot.drives" saved
printf '%s\n' '\??\C:\捏捏重启\new.txt' '!\??\C:\捏捏重启\held.txt' > expected
ln -s "$work/expected" "$d/reboot.old"
printf keep > "$d/reboot.broken"
printf first > "$d/reboot.todo"
run_restart x86_64 mark 首开
test -L "$d/reboot.old"
cmp expected "$d/reboot.old.2"
test "$(cat "$c/held.txt")" = old
test "$(cat "$c/new.txt")" = new
run_restart x86_64 stage
printf second > "$d/reboot.todo"
run_restart i686 mark 再开
test "$(cat "$c/held.txt")" = new
test ! -e "$c/new.txt"
test ! -e "$d/reboot.todo"
test "$(cat "$d/reboot.broken")" = keep
test "$(cat "$d/reboot.broken.2")" = first
test "$(cat "$d/reboot.broken.3")" = second
cmp expected "$d/reboot.old.2"
cat "$c/log.txt"
~~~
