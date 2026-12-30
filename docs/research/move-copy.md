# 跨盘移动时保住原件和另存的新稿（B141⑩）

微软 [MoveFileWithProgressW](https://learn.microsoft.com/windows/win32/api/winbase/nf-winbase-movefilewithprogressw)
说明，允许跨卷时用复制和删除完成移动。复制成功后删不掉源文件，仍答成功。
[Server 2025 的安装题](../../tools/milestones/install/keep.windows-2025.txt#L828)中，普通文件和只读文件都移走了，后者在目标上仍是只读。
[上轮](cross-volume.md)只测到改名答跨卷和底座放回旧稿。这里接着验 kernelbase 见到跨卷以后做的事。

## 旧稿和新稿各在哪里

[ReadFile](https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-readfile) 在同步读文件时返回成功且读出零字节才表示到了文件尾。
原循环把失败也当成文件尾。让第二次读失败，131079 字节只搬过去 65536 字节，程序却说搬完了，还删了原件。
另一次在读第一块后把原件改名，在原处存三个字节的新稿并设只读。程序搬完旧稿，按原路径解掉只读，删了新稿。
复制到自己的硬链接时，原来的对象号查询没认出是同一个文件，打开目标就把源清空了。

[0789](../../base/wine-patches/0789-kernelbase-copy-move.patch) 用以下办法保留文件。

- 依据微软 [FILE_ID_INFO](https://learn.microsoft.com/windows/win32/api/winbase/ns-winbase-file_id_info)
  和[真机第 59 类](../adr/0294-file-information-by-handle.md)，比较卷号和文件号。复制到自己或硬链接，走原有的拒绝分支。
  跨卷时一直留着改名用的句柄，开目标前先核对原名。另核对读句柄，因为读会跟随链接，改名认链接本身。
- CopyFileExW、CopyFile2 和跨卷复制共用读写循环。读失败或写不完就报错，不删源，清理后给回读写错误。写出一部分时继续写剩余字节。
- 复制完成后，核对两边长度、原件最后写入时间、两边名字和原句柄。查不清或已换就不删。
  [第 64 类](../adr/0249-dispose-on-close.md)带 POSIX 和忽略只读标志，通过改名用的原句柄删，不再按路径改属性或删文件。
  核对和放弃删除是底座避免丢稿的选择。并发时 Windows 的具体错误号和回调里的改名行为[待答](questions-for-windows.md#self-c-028b141)。

## 在工作树里复现

从 babce48a8 起，按现有 wine/src 重编两种 kernelbase.dll，换进 rt。0789 从改前的 file.c 单独用 patch -F0 回放，cmp 一致。
没有重打全串补丁。跑客体用的宿主临时把系统卷缓存、建卷时间和字体目录限制在工作树，已还原。沙盒报「别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。只测同进程。

[夹具](../../base/tests/move-copy.py)像 services-unit.py 一样从本地开源库取函数，编成独立题。
让改名答 STATUS_NOT_SAME_DEVICE，在指定的一次读、写或删时插入变动。文件、句柄、改名换稿和其他读写都走底座。
改前从原文件取函数，略去两个还不存在的辅助函数。两种位数各从 `move-copy failed=15/24` 到 `move-copy failed=0/24`。
其中 9、10、19 三项专查按句柄删的路径，旧实现没走到，不能当成三个独立故障。23 是强制让同卷硬链接走跨卷分支，真双卷没有这样的硬链接。

以下两种位数相同。第一组改前，第二组改后。5 是复制中换稿，6 是第二次读错，14 是复制到硬链接。
-1 表示名字不存在，3 表示新稿，其余非负数是核对过正文的字节数。

~~~text
5 ok=1 err=5 from=-1 to=131079 saved=131079 swap=1 deny=0 FAIL
6 ok=1 err=0 from=-1 to=65536 saved=-1 swap=0 deny=0 FAIL
14 ok=1 err=0 from=0 to=0 saved=-1 swap=0 deny=0 FAIL

5 ok=1 err=0 from=3 to=131079 saved=131079 swap=1 deny=0 PASS
6 ok=0 err=30 from=131079 to=65536 saved=-1 swap=0 deny=0 PASS
14 ok=0 err=32 from=131079 to=131079 saved=-1 swap=0 deny=0 PASS
~~~

[实库题](../../tools/nt-answers/two-files/move-copy.c)不替换任何调用。同卷两种位数各答以下三行。

~~~text
self ok=0 err=32 src=full dst=- saved=- callback=0 moved=0 err=0 replaced=0
alias ok=0 err=32 src=full dst=full saved=- callback=0 moved=0 err=0 replaced=0
overwrite ok=1 err=0 src=full dst=full saved=- callback=0 moved=0 err=0 replaced=0
~~~

旧卷 deleting、linkroot、rename 两种位数分别 18、139、95 行，corners、posix 单卷各 8、51 行，都达原底。
两架构宿主筛选各 128 过，含同卷模拟 EXDEV、替换、只读和删除，略过需另起进程的旧稿恢复。NT file、share 各架构合计 21 过。

## 还不能保证的事

读写失败仍可能留下部分目标，覆盖前的目标内容不会自动恢复。当时核对目标后到清空前仍有空当，文件号查询失败也不能认出同一文件。[0792 和 0820](copy-target.md) 已改为保留初查目标，核对写句柄，查不到或换稿就停笔。连同 [CopyFile2 消息](copy2.md)当时共 70 组。后来又加了 [0794 跨盘移动要求写到盘上](move-flush.md)的 15 组。[0795 删源前回读](move-verify.md)又加 16 组，共 101 组。
长度、时间查不出所有并写，尤其是同长改写。第 17 项截短刚写好的目标，得到成功且源还在，目标为零字节。
第 10 项在最后核对后才把旧稿移走并换入新稿，原句柄跟着旧稿走，另存名消失。原处是新稿，目标是完整旧稿。
未测外盘文件号变化、断电或跨进程。当时还没进度回调，底座答 callback=0 不能当成换稿通过。后续的[进度和取消](copy-progress.md)另测，下面命令也重编 kernel32。

## 合回字节锁和换稿题（re-self-d-101）

微软 [MoveFileExW](https://learn.microsoft.com/windows/win32/api/winbase/nf-winbase-movefileexw) 和
[CreateFileW](https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-createfilew) 区分跨卷复制和按重解析点本身打开。
[Server 2025 原生卷](../../tools/nt-answers/windows/windows-2025.tsv) 的 read_other_handle_partly_locked、tag_read_data_only、
dispose_ex_ignore_readonly 分别答了读触及独占锁、查标签的权限和忽略只读删除。

在 cf298c74d 上，原 d 线 0653 和 0789 都改了 [0032](../../base/wine-patches/0032-kernelbase-move-to-another-volume.patch)
沿用的复制循环。只留一份 0789，保留 0790 的进度、停止、取消和 A 版重入。
据 FILE_ID_INFO，开目标前和删源前都直接比较改名与读取的两个句柄，另按名复查。
文件号不同时，只在确认原件是重解析点才允许读到别的文件。查标签要读属性权限，另开链接本身核对，删除仍用原改名句柄。
early 在开读之前换稿，沿用 0789 的错误 2，原 d 线给 5。只要求失败且保住两头，错误号待真机答。

[第 37 组](../../base/tests/move-copy.py)让改名报跨卷，移走旧稿，打开三字节新稿来读。按名查读句柄时仍是新稿，
查改名句柄时已经放回旧稿。两次按名查各自都对得上。合并前覆盖了已有的 131079 字节目标，合并后原目标完整。
从工作树的 Wine 源码撤下 0653，分别回放原版和合并版 0789，再接 0790。两种位数各取函数复测，以下先旧后新。

~~~text
37 ok=1 err=0 from=131079 to=3 saved=-1 swap=2 deny=0 FAIL
move-copy failed=1/38
37 ok=0 err=2 from=131079 to=131079 saved=-1 swap=2 deny=0 PASS
move-copy failed=0/38
~~~

[字节锁题](../../tools/nt-answers/two-files/move-copy-locks.c)用另一句柄锁住第 0 或 65536 字节，逐字节核对 131079 字节正文。
[临时 DLL](../../base/tests/move-copy-locks.py)只对本题改名答跨卷，另在开读前、首块写完后换源，或把重新查找的目标名改指另一份文件。
锁、读写、硬链接、符号链接和删除都走底座。out 只替换复查路径，没测真的目录移动。
原 d 线改前的 partial 答 `ok=1 err=0 src=- dst=part`，link 留下的 alias 从只读变成可写。

合并后重编两种位数的 kernelbase 和 kernel32，进度题各 `copy-progress failed=0/15`。
锁题实库各 4 行通过，临时 DLL 各 17 行通过（含前 4 行）。以下是两边相同的输出节选。
symbolic 是本卷符号链接指向正文，真 Windows 的跨卷链接行为仍待确认。

~~~text
MC/late ok=0 err=33 src=old dst=part saved=- alias=-
MC/partial ok=0 err=33 src=old dst=part saved=- alias=-
MC/write ok=0 err=33 src=old dst=empty saved=- alias=-
MC/link ok=1 err=0 src=- dst=old.ro saved=- alias=old.ro
MC/swap ok=1 err=0 src=new.ro dst=old saved=old alias=-
MC/early ok=0 err=2 src=new.ro dst=new saved=old alias=-
MC/symbolic ok=1 err=0 src=- dst=old saved=- alias=old
MC/out ok=1 err=0 src=old dst=old saved=- alias=-
~~~

## 沙盒外复跑

在备好 night-tools、Wine 构建树和 rt 的独立验收树根运行。默认只验同卷。要验真双卷，先把 KEAINIE_TEST_OTHER_VOLUME
设为另一个可写测试卷上空目录的绝对路径。下段同时跑两个方向。看 move 和 readonly 的 src 是否消失，dst 是否分别为 full、ro。

~~~bash
set -eu
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 SMALL_JOBS=1 SMALL_STRICT=1
export KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_PRINT_TEST=1 KEAINIE_BASE_OPEN_TEST=1
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/recheck.XXXXXXXX")
trap 'rm -r "${work:?}"' EXIT
export TMPDIR="$work" KEAINIE_HOME="$work/home" KEAINIE_BASE_TRASH_TEST="$work/trash"
mkdir "$KEAINIE_HOME" "$KEAINIE_BASE_TRASH_TEST"
bash night-tools/dll.sh kernelbase kernel32
bash night-tools/small.sh deleting.c rename.c linkroot.c two-files/corners.c two-files/posix.c
host="$CARGO_TARGET_DIR/bin/keainie-base"
bash base/tests/move-copy.sh "$host" "$PWD/rt"
if [ -n "${KEAINIE_TEST_OTHER_VOLUME:-}" ]; then
    other=$(cd "$KEAINIE_TEST_OTHER_VOLUME" && pwd -P)
    test "$(stat -f %d "$other")" != "$(stat -f %d "$work")"
    second="Z:${other//\//\\}"
    for a in x86_64 i686; do
        "$a-w64-mingw32-gcc" -O1 -static -municode tools/nt-answers/two-files/move-copy.c -o "$work/$a.exe"
        run_move() {
            (cd "$work" && timeout --foreground 40 "$host" --ntdll-start \
                "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$work/$a.exe" "$@")
        }
        run_move "C:\\" "$second"
        run_move "$second" "C:\\"
        "$a-w64-mingw32-gcc" -std=c11 -O1 -static -municode -Wall -Wextra -Werror \
            tools/nt-answers/two-files/move-copy-locks.c -o "$work/$a.exe"
        remote=$(mktemp -d "$other/locks.XXXXXXXX")
        to="Z:${remote//\//\\}"
        run_move . "$to"
        run_move "$to" .
        rmdir "$remote"
    done
fi
~~~

small.sh 的工作目录留给验收者核对。真 Windows 分别跑[换稿和取消](questions-for-windows.md#self-c-028b141)及[锁与链接](questions-for-windows.md#self-d-101b141)。

## 真的两个卷（0897）

以前的题都是把改名答成跨卷来演。[move-cut.py](../../base/tests/move-cut.py) 做一个 200 兆的小磁盘映像当另一个卷，来回移 40 兆的文件，
随机时刻杀掉：180 回，要么整份还在原处，要么整份已到，没有一回丢，这一条本来就是好的。

目标盘写满时问了 Server 2025（[fulldisk.c](../../tools/nt-answers/fulldisk.c)，真机上用一个 40 兆的虚拟盘）：复制和移动都答 112，源件完好，
目标那个名字不在了，原来有一份旧的也一样。以前底座在目标那边留半截，占着满了的盘，看着又像抄好了。
[0897](../../base/wine-patches/0897-copy-disk-full.patch) 照做，[六行](../../tools/nt-answers/fulldisk.windows-2025.txt)全对。只删确认还是自己写的那一份。
`move-copy.py` 里盘满的六组跟着改了期望，101 组两种位数全过。

没要求写到盘上（MOVEFILE_WRITE_THROUGH）的移动，删源以前不逼着目标落盘，和 Windows、Mac 的 mv 一样：几千个小文件逐个落盘太慢。
这时断电，两边都可能没有，没试过。
