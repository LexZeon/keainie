# 编辑框销毁时保留程序的子类（B139⑮）

微软「Subclassing Controls」「RemoveWindowSubclass」「DefSubclassProc」规定怎样逐层传递消息和移除子类。
「WM_DESTROY」「WM_NCDESTROY」说明父子收尾的次序。真 Windows 上，[Die 的 12 条 gone](../../tools/nt-answers/ansilayer/windows-2025.tsv)
都是 `edit 1 button 1`，程序后来装的那层能收到最后的销毁通知。
[procinner](../../tools/nt-answers/procinner/windows-2025.tsv) 里，列表、树的改名框都是 W 版，包括发 LVM_EDITLABELA 时。

## 消息在哪儿断了

列表和树的改名框、月历的年份框原先把旧过程存到父控件里。编辑框收到 WM_DESTROY 就把窗口过程换回旧的。
程序在外面套的那层收完 WM_DESTROY，接下来的 WM_NCDESTROY 就越过它了。树自己销毁时还会提前换回，
程序连 WM_DESTROY 都收不到。月历先销毁时，年份框还在，旧过程却跟着月历的数据一起没了。

[0523](../../base/wine-patches/0523-comctl32-editor-subclass.patch) 复用 0036、0047 的子类链。
控件用 SetWindowSubclass 注册，只摘自己的过程，没处理的消息交给 DefSubclassProc。
树的收尾回调返回时重新核对原树和编辑框。月历只记配对的微调框句柄。
列表仍按发起改名的那版取字和通知。两套公共控件共用这三份源码，各有自己的 DLL，重编要带上两套。

## 2026-12-28 同进程实测

从 `8b550dd34` 起步。工作目录里已有应用过前序补丁的 Wine 源码和构建目录，用 make -j3 编两版、两种位数并换进 rt。
在改前源码副本上用 patch -p1 重放 0523，三份文件 cmp 相同。旧版和回放版分别重编复测。

[新题](../../tools/nt-answers/labelgone.c) 在 A、W 两种消息开的列表改名框、树改名框和月历年份框上，
分别套 A、W、子类助手、助手外再套 A。每种按 Esc、按回车、直接销毁父控件。
判据是装上、返回时编辑框已销毁、每一层都依次收到 D 和 N。小写是助手，混合时应看到 DdNn。
这是底座回归判据，[新题还没在 Windows 上跑](questions-for-windows.md#self-a-004b139)。

| 题 | 64 位改前 → 改后 | 32 位改前 → 改后 |
|---|---:|---:|
| labelgone 默认版 | 4 → 48 / 48 | 4 → 48 / 48 |
| labelgone 第 6 版 | 4 → 48 / 48 | 4 → 48 / 48 |
| procinner | 376 → 380 | 368 → 372 |
| ansiold | 295 → 295 | 295 → 295 |
| ansilayer | 288 → 288 | 288 → 288 |

旧题照 small.sh 去回车、排序后逐行取交集。procinner 只变了两版、两种外层窗口发 LVM_EDITLABELA 的四行，
均从 `0 ph ph o- 0` 变成真机的 `1 hp hp -o 1`。ansiold 逐字相同。
ansilayer 每种位数各跑两对，新旧逐字相同，Die 收尾各 12/12。总数比表中下限 289 少 1，
18 行差异都在 [known](../../tools/nt-answers/ansilayer/known) 的 Lay/Edit_Wa1～3 和 Big/5_A* 短缓冲组，未降低下限。

```text
LabelGone/listA_A_esc	wide=0 installed=1 gone=1 seen=D
LabelGone/listA_A_esc	wide=1 installed=1 gone=1 seen=DN
LabelGone/year_M_parent	wide=1 installed=1 gone=1 seen=DN
LabelGone/year_M_parent	wide=1 installed=1 gone=1 seen=DdNn
底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)
```

每两行先旧后新。沙盒内只验同进程，没验跨进程、真实桌面、分配失败或程序在收尾中另开编辑框。

## 在有 rt、MinGW 和夜间脚本的 Mac 工作树复测

以下从仓库根运行，先更新两套 DLL。例子用临时测试家，重建前确认空间足够。

~~~bash
set -eu
export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_LANG=en-US
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
mkdir -p "$CARGO_TARGET_DIR"
d=$(mktemp -d "$CARGO_TARGET_DIR/labelgone.XXXXXX")
export TMPDIR="$d" KEAINIE_HOME="$d/home"
mkdir "$KEAINIE_HOME"
trap 'rm -rf "${d:?}"' EXIT
bash night-tools/dll.sh comctl32 comctl32_v6
(cd base && cargo build --locked -j 3 --target x86_64-apple-darwin -p base-host)
b="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
out=$(find "$b/build" -name winemac.so -exec ls -t {} + | head -1)
test -n "$out"
cp "$b/keainie-base" "$b/libbase_host.dylib" "${out%/*}"/*.so "$d/"
for a in x86_64 i686; do
    "$a-w64-mingw32-windres" tools/nt-answers/labelgone.rc -O coff -o "$d/$a.o"
    for v in plain six; do
        extra=()
        if [ "$v" = six ]; then extra=("$d/$a.o"); fi
        "$a-w64-mingw32-gcc" -O1 -Wall -Wextra -Werror -static tools/nt-answers/labelgone.c ${extra[@]+"${extra[@]}"} -lcomctl32 -o "$d/$v-$a.exe"
        (cd "$KEAINIE_HOME" && "$d/keainie-base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$d/$v-$a.exe")
    done
done
~~~

## 选题时复核 B139⑬

[edit/top.c](../../tools/nt-answers/edit/top.c) 只取带 WS_VISIBLE 的顶层 EDIT，重叠窗和弹窗、单行和带滚动条的多行、两版控件。
32 位和 64 位各 8 行对上 [Windows 2025](../../tools/nt-answers/edit/top.windows-2025.txt)。
临时在 Window::create_at 无界面返回处计数，每种位数都到达 8 次，计数已撤。
已有 patches/wine/0024 取窗口当前样式去边框，不再把创建参数里的可见位提前写回。未动这条路径。
仍要在隔离的 Mac 实屏上确认窗口最终出现，不能从无界面结果推断 AppKit 已显示。
