# 建注册表键时带的权限，和键一起留下（B137⑤）

微软《ZwCreateKey》允许不要 Disposition。《OBJECT_ATTRIBUTES》《RegCreateKeyExW》规定创建时指定的安全描述符用于新对象。
[Server 2025 整卷](../../tools/nt-answers/windows/windows-2025.tsv)的 NtCreateKey/new 和 existing 分别返回 1、2。
[64 位](../../tools/nt-answers/regshare/windows-2025.tsv)和[32 位](../../tools/nt-answers/small32/regshare.windows-2025.txt)的 Reg/race 都是 `first=1 subkeys_new=20 failed=0 values=1200 keys=20`。
Reg/guarded 测的是已有键改权限，未测省掉处置的创建调用。

## 重现和处理

[上次短写复查](ledger-short-write.md)留下了建键后另写描述符的问题。
旧入口先建键，再两次从程序给的地址读回处置，还要按句柄号找回对象。没要处置就不装描述符。即使装了，写第二笔失败也没把错误带回。
中断前的 aarch64 入口测试记录为「要求返回处置=false，第 1 次」，读到 116 字节，期望 28。续做时已有半成品，未另编旧版重现。

按 [ADR 0369](../adr/0369-registry-create-security.md)，[宿主](../../base/crates/host/src/calls.rs)把描述符交给[建键入口](../../base/crates/nt/src/registry/ledger.rs)。
[键的权限映射](../../base/crates/nt/src/security.rs)和查询使用同一组通用位。追账后仍须创建，才算出需要记下的描述符。
[父键](../../base/crates/nt/src/registry.rs)能查到子键以前，描述符已在子键上，整笔也已写全。只有新式带描述符的建键记录多八个字节。
核账和回放共用配对检查。原有独立的设置操作仍可单独回放。

## 测法和输出

- [调用入口](../../base/crates/host/tests/key_watches.rs)用受保护的空 DACL 建键，用空指针 DACL 重开。两种处置参数都核对第一次的 28 字节和通知次数。
- 内存账逐字节截断、逐字节翻转一位，再接一条长度相同、校验正确但内容不同的记录。三种情况都不收下建键。用原来的逐条读法核对完整记录，未跑旧版二进制。
- 写锁拿到时才发现别人已建好，不得多写。通知回调里查写锁已放、权限可读，另测从头读、压成树、种子多出同名普通键和链接冲突。
  换种子测试初版手排的描述符把属主和组放在 DACL 前，实作序列化时 DACL 在前，出现 `129 passed; 1 failed`。改用实际记账的字段顺序构造对照。
- [文件账](../../base/crates/host/src/hive.rs)把附带描述符的建键加入原来的七种短写和重试。再单独破坏第二条最后一个字节。
  共享打开拒接坏账。独占时分别保留和改变开机标志，两次都按字节比对原件，核对退回的账尾、保留的前键、重建和重开。诊断摘录如下。

~~~text
底座：注册表的账本追加失败：write zero
底座：注册表的账本只核对到 72 字节，首页记的是 381 字节
~~~

下表依次为 base-nt、base-host 选测和 key_watches，串行驱动。忽略项按原设置跳过，另排除 400 线程和枚举本机字体的题。
压短失败题主动把测试目录改为只读，预期打印 Permission denied (os error 13)，恢复权限后通过。

~~~text
aarch64 nt test result: ok. 130 passed; 0 failed; 0 ignored; 0 measured; 987 filtered out; finished in 1.95s
aarch64 host test result: ok. 72 passed; 0 failed; 4 ignored; 0 measured; 923 filtered out; finished in 11.60s
aarch64 watch test result: ok. 12 passed; 0 failed; 3 ignored; 0 measured; 1 filtered out; finished in 1.42s
x86_64 nt test result: ok. 130 passed; 0 failed; 0 ignored; 0 measured; 987 filtered out; finished in 3.13s
x86_64 host test result: ok. 73 passed; 0 failed; 6 ignored; 0 measured; 1031 filtered out; finished in 11.91s
x86_64 watch test result: ok. 12 passed; 0 failed; 3 ignored; 0 measured; 1 filtered out; finished in 1.71s
~~~

## 沙盒外复测

本轮只用同一进程多次打开临时账本，没有真实断电、盘满、混用新旧程序或安装器。完整入口测试要枚举字体，regshare 和新题要启动子进程。
[真机观察题](questions-for-windows.md#keycreateb137⑤)已用两个 MinGW 编译器加 -Wall -Wextra -Werror 编过，未运行。没有把预期当成真机答卷写进 small.txt。
在有 rt 和 night-tools 的工作树根执行下段。核对 reglink 两种位数各 46 行、regshare 各 48 行。
新题应看到 Create/0、Create/1 两次成功，第二次处置为 2，first、again、child 都保留第一次的权限，end 三个数都是零。脚本检查这三次都读到带保护位的相同字串。具体条目和次序还要与 Windows 对照。

~~~bash
(
set -eu
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_BUILD_JOBS=3 CARGO_NET_OFFLINE=true
export CARGO_TARGET_DIR="$PWD/target-cx" KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/check-c-003.XXXXXX")
trap 'rm -rf "${work:?}"' EXIT
export KEAINIE_HOME="$work/home" TMPDIR="$work/tmp"
mkdir "$KEAINIE_HOME" "$TMPDIR"
(
cd base
for target in aarch64-apple-darwin x86_64-apple-darwin; do
  cargo test --locked -j 3 --target "$target" -p base-nt --lib -- registry:: security:: system_keys:: registrar:: seed:: names::tests:: reboot:: --test-threads=1
  cargo test --locked -j 3 --target "$target" -p base-host --lib -- hive::tests:: calls::keys::tests:: runtime_registry:: --test-threads=1 --skip one_of_many_goes_on_with_what_was_left
  cargo test --locked -j 3 --target "$target" -p base-host --test key_watches -- --test-threads=1
done
)
bash night-tools/small.sh reglink.c regshare.c
base="$CARGO_TARGET_DIR/bin/keainie-base"
export KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_LANG=en-US
for cpu in x86_64 i686; do
  export KEAINIE_HOME="$work/$cpu"
  mkdir "$KEAINIE_HOME"
  "$cpu-w64-mingw32-gcc" -Wall -Wextra -Werror -O1 -static -municode tools/nt-answers/keycreate.c -o "$work/$cpu.exe" -ladvapi32
  (
    cd "$KEAINIE_HOME"
    result=0
    "$base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$work/$cpu.exe" > "$work/$cpu.out" || result=$?
    cat "$work/$cpu.out"
    "$base" --stop 1
    exit "$result"
  )
  awk -F '\t' '
    { sub(/\r$/, "", $2) }
    $1=="Create/first" { first=$2 }
    $1=="Create/again" { again=$2 }
    $1=="Create/child" { child=$2 }
    END { exit !(first ~ /^D:P.*\(/ && first==again && again==child) }
  ' "$work/$cpu.out"
done
)
~~~
