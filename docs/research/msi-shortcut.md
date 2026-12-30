# 取消 MSI 时保留改过的快捷方式（B208，2026-12-29）

微软 [Rollback Installation](https://learn.microsoft.com/windows/win32/msi/rollback-installation) 和
[Server 2025 的 M10 keep 第一段](../../tools/milestones/install/keep.windows-2025.txt)给出了安装取消时撤回改动、恢复原件的依据。
[Shortcut Table](https://learn.microsoft.com/windows/win32/msi/shortcut-table) 和
[M10 静默安装答卷](../../tools/milestones/install/msi-silent.windows-2025.txt#L157)还给出了快捷方式的目标、相对路径、工作目录和参数。
中途有人改参数时，底座要保住用户的稿。Windows 此时怎样处理，另见[真机题](questions-for-windows.md#self-c-055b208)。

## 原件、新稿和另一名

[0796](msi-target.md) 用卷号和文件号识别同名换件。[0802](msi-payload.md) 在撤销散件和 CAB 时还会核对正文。
CreateShortcuts 仍在 IPersistFile::Save 关掉写句柄后按路径补记文件号。写完马上换件，有可能记下另一份。
就算记对了，后来在原处改参数，文件号也不会变。

[小题](../../tools/nt-answers/msilink.c) 沿用 M10 的第一版安装包，在 InstallFiles 后、WriteIniValues 前写三份快捷方式。
old.lnk 原有一份内容为 original 的文件，new.lnk 和 control.lnk 原来没有。三份都指向同一份 a.txt。
按 MsiSetExternalUIW，在写完配置后读回目标、工作目录、参数，用另一名指向 old.lnk。只读快捷方式，不执行目标。
等长组按 [MS-SHLLINK] 的 StringData 把 --package 改成 --changed，恢复修改时间，重开核对。通过另一名改安装器放在 old.lnk 的那一份，直接改 new.lnk。
参见[真机 basic_nomtime_then_write](../../tools/nt-answers/windows/windows-2025.tsv#L2217)。

改前用 0802 的库，x86_64 和 i686 各七组，等长、截空和留写柄三组失败。以下两边相同。
existing、created、alias、control 各为 1 表示相应路径符合该组预期。backup 还核对留底数和里面的原文，pending 是查延后换件的返回值，2 为没有这个值。

~~~text
unchanged code=1602 ready=1 existing=1 created=1 alias=1 control=1
backup=1 pending=2
equal code=1602 ready=1 existing=0 created=0 alias=1 control=1
backup=0 pending=2
empty code=1602 ready=1 existing=0 created=0 alias=1 control=1
backup=0 pending=2
busy code=1602 ready=1 existing=0 created=1 alias=1 control=1
backup=0 pending=2
~~~

## 先写到内存，再占名字

[0803](../../base/wine-patches/0803-msi-shortcut.patch) 只改有回滚记录时的快捷方式写入。禁用回滚时仍由外壳直接保存。

1. 据微软 IPersistStream::Save、CreateStreamOnHGlobal、IShellLinkW::SetRelativePath 和 PathRelativePathToW，
   先从最终位置算相对路径，用同一份外壳对象写到内存。取流的实际字节数，核对不超过分配量。此时还没有移走原稿。
2. 据微软 BCryptHash 和 CreateFileW，用流里待写的字节记摘要。原件移不开就停，不走留一份副本后原处截短的分支。
   只用 CREATE_NEW 占空名，写完整后从写句柄记卷号、文件号。不在关掉写句柄后重新认稿。
3. 写失败只用自己的句柄处置残稿，尝试立即恢复原件。恢复不了就留下备份，不交给提交时的清理。
   撤销成功写出的文件时沿用 0802 的核对。文件号、正文或共享方式不符，就保留现稿和原件，接着处理其他文件。
   原件在 C 盘 Config.Msi 文件夹里的 .rbf 文件中。没有登记重启后盲目换件。

## 本机实测

基线 d1e46d35b。本地 Wine 的 files.c 和 journal.c 仍是早期稿，先用上轮保存的补丁前文件回放 0802，
再套 0803。两次都用 patch -F0，和实际编译用的五个文件逐字节相同。用 make -j 3 编两种位数的 msi.dll，换入本目录 rt。
测试宿主临时把卷缓存、卷时间和字体查找限在工作目录。[installs.sh](../../base/tests/installs.sh) 每组重建有标记的独立 C 盘。32 位和 64 位调用者安装的都是同一款 x64 包。

定稿两种位数各九组通过。除原七组，还查原件开着不共享删除和禁用回滚提交。各组另查相对路径的标志和带长度的宽串。
unchanged 和 reader 撤销后恢复旧稿、删新建稿。busy 只占用原有路径上安装的那份，新建稿仍应删。
swap 用内容相同的新文件换掉两份。locked 在写入前就占用原件，安装器跳过这份。两种提交均保留已改参数和对照快捷方式。以下摘自定稿输出。

~~~text
equal code=1602 ready=1 existing=1 created=1 alias=1 control=1
backup=1 pending=2
empty code=1602 ready=1 existing=1 created=1 alias=1 control=1
backup=1 pending=2
busy code=1602 ready=1 existing=1 created=1 alias=1 control=1
backup=1 pending=2
locked code=1602 ready=1 existing=1 created=1 alias=1 control=1
backup=1 pending=2
disabled code=0 ready=1 existing=1 created=1 alias=1 control=1
backup=1 pending=2
~~~

两边的外壳属性题均答「linkprops errors=0」。按脚本归一后，M10 两种位数各答以下三行。

~~~text
M10 expected 208 行相同
M10 fixed 25 行相同
M10 conditions 20 行相同
~~~

同一库的安装目标换名各四组通过。散件和 CAB 只抽了 unchanged、equal 两组，两种位数均通过。
以上回归在修正两条警告的换行之前。修正后把原件比较收紧到逐字节，重新编库并跑快捷方式九组，两种位数的输出与修正前逐行相同。两份不加底座夹具宏的题也编过，未在 Windows 上运行。

## 边界和外验

底座只核对默认数据流。恢复时最后一次核对与换名之间仍有空当，直接从 Mac 改、映射写、跨卷恢复中断和断电未验。
安装器沿用原有的失败处理，快捷方式写不成时仍可能继续安装。未量大型安装包耗时。
沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。本轮只验同进程。
请在有配套原始 Wine、rt、night-tools 和两套 MinGW-w64 的独立 Mac 验收树根重打整串补丁，复跑装卸。另按问题单取真机答案。

~~~bash
set -eu
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH KEAINIE_NIGHT_TMPDIR
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_OPEN_TEST=1 KEAINIE_BASE_PRINT_TEST=1
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/msi055.XXXXXXXX")
trap 'rm -rf "$work"' EXIT
export TMPDIR="$work" KEAINIE_HOME="$work/home" KEAINIE_BASE_TRASH_TEST="$work/trash"
mkdir "$KEAINIE_HOME" "$KEAINIE_BASE_TRASH_TEST"
bash night-tools/dll.sh msi
(cd base && cargo build --locked -j 3 --target x86_64-apple-darwin -p base-host --lib --bin keainie-base)
for group in shortcuts links keep conditions target payload; do
    bash base/tests/installs.sh "--$group"
done
~~~

2026-12-30 起，equal、empty、busy 三组取消后还原旧稿，改过的那份连同改过的新建稿挪进 Config.Msi，叫「….new」，理由见 [msi-payload.md](msi-payload.md#后来先挪开再还原)。上面的实测是改前的。
