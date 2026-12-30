# 批量回收中途停下，剩下的原件还在吗（B164，2026-12-27）

> 以下为旧提交 `70fc2c63` 的 self-d-005 记录。第二批复验另列。

[ADR 0344](../adr/0344-base-trash.md) 要求回收失败且不能询问时停在这一项。微软 [SHFileOperationW](https://learn.microsoft.com/windows/win32/api/shellapi/nf-shellapi-shfileoperationw) 和
[IFileOperation::PerformOperations](https://learn.microsoft.com/windows/win32/api/shobjidl_core/nf-shobjidl_core-ifileoperation-performoperations) 都要求另查有没有中止。
底座的具体回调次序和返回码沿用补丁 0391。真 Windows 还没交卷，不能用这里的数推断它的行为。

旧分支的 [trash.c](../../base/tests/trash.c) 在 DeleteItems 里传只有一项的数组。即使失败后继续删，测试也看不出来。
现树已有[三处占用和解除后重试](recycle-batch.md)，保留这套测试，另跑下面的回调和故障题。
[新题](../../tools/nt-answers/trashbatch.c) 一次给三项，每项内容是自己的文件名，按 UTF-16LE 写。
[检查脚本](../../base/tests/trash.py) 分别比对回调、返回值、中止位、原目录和假废纸篓里的完整名单、每份文件的内容。
它从题号算应该留哪些原件，程序声称成功也得交出回收的文件。

| 题号 | 做法 | 在底座上核对什么 |
|---|---|---|
| sh0～3 | SHFileOperationW，双零结尾的三个完整路径 | 0 全成，1～3 占住第几项就停在哪一项 |
| queue0～3 | 连续三次 DeleteItem，再执行一次 | 排队后还都在，核对每项的 PreDeleteItem、PostDeleteItem 和最后的 FinishOperations |
| array0～3 | 把三项装进 IShellItemArray，一次 DeleteItems | 和逐项排队比较，包括第一项就失败和最后一项才失败 |
| warn、recycle、record | 占住第二项，依次加 FOF_WANTNUKEWARNING、换 FOFX_RECYCLEONDELETE、换 FOFX_ADDUNDORECORD | 静默时第二、三项都留下 |
| veto | 第二项的 PreDeleteItem 返回 E_ABORT | 没有这一项的 PostDeleteItem，也没轮到第三项 |
| offline | 第二项回调把这次新建的 bin 改名为 paused | 三个文件都没被占用。此时能直删，仍须中止，第一项还在改名后的替身里 |

前 16 组可在[隔离的真 Windows](questions-for-windows.md#b164-批量回收) 和底座分别跑。最后一组只在无窗口的底座替身上做。
每组都带 FOF_NO_UI，前三行的各组和 veto、offline 加 FOF_ALLOWUNDO。占用用 CreateFileW，只给 FILE_SHARE_READ。
queued 和 left 由低到高三位表示原名还在，分别在排完队、执行后读，6 就是第二、三项在。pre、post 后面是文件序号，斜杠后是该项的 HRESULT。
result 是整次执行的返回值，query 是查中止位的返回值，setup 非零或没有 END 要先查题目本身。

## 本机结果

使用工作目录里的 rt，64、32 位各 17 组，含 END 的 18 行完全相同。各 51 份文件，28 份留在原处，23 份在替身里，逐字节核过。摘录如下。

~~~text
sh2 result=00000075 aborted=1 setup=00000000 left=6
queue2 queued=7 pre=1 post=1/00000000 pre=2 post=2/800704c7 finish=800704c7 result=800704c7 query=00000000 aborted=1 setup=00000000 left=6
array2 queued=7 pre=1 post=1/00000000 pre=2 post=2/800704c7 finish=800704c7 result=800704c7 query=00000000 aborted=1 setup=00000000 left=6
veto queued=7 pre=1 post=1/00000000 pre=2 finish=80004004 result=80004004 query=00000000 aborted=1 setup=00000000 left=6
offline queued=7 pre=1 post=1/00000000 pre=2 post=2/800704c7 finish=800704c7 result=800704c7 query=00000000 aborted=1 setup=00000000 left=6
batch 17 kept=28 saved=23
PASS
~~~

另外按输出在临时目录重建两头，故意改一处再交检查脚本。回调拒绝后又继续、谎报未中止、缺 END、丢第二项、同名不同内容、首项没回收、误收第三项，七次全被拒绝。
沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。占用只在同一进程测。
没碰真废纸篓、弹窗、外接盘或网络卷。假目录改名只验回收不可用时的处理。

## 在 Mac 仓库根复测

需要带 ADR 0344 补丁的 rt。下列命令从这次构建结果取对应的动态库。每种位数用自己的临时家和假废纸篓，退出时由脚本清理。
[trash.mk](../../base/tests/trash.mk) 的 test 也带上了 batch。

~~~bash
set -eo pipefail
export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
unset KEAINIE_BASE_BATCH KEAINIE_BASE_HOME KEAINIE_BASE_RT
mkdir -p "$CARGO_TARGET_DIR"
export TMPDIR="$CARGO_TARGET_DIR"
out=$(cd base && cargo build --offline -j 3 --target x86_64-apple-darwin -p base-host --message-format=json |
  python3 -Ic 'import sys,json
for msg in map(json.loads,sys.stdin):
    if msg["reason"]=="build-script-executed" and "base-host" in msg["package_id"]:
        print(msg["out_dir"])')
test -f "$out/winemac.so"
b="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
bin="$CARGO_TARGET_DIR/trashbatch-bin"
mkdir -p "$bin"
cp "$b/keainie-base" "$b/libbase_host.dylib" "$out"/*.so "$bin/"
make -j 3 -f base/tests/trash.mk batch BASE="$bin/keainie-base" NTDLL="$PWD/rt/lib/wine/x86_64-windows/ntdll.dll" SHELL32="$PWD/rt/lib/wine"
~~~
