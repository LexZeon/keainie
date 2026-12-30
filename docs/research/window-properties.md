# 按窗口保存外壳属性（B209）

微软《SHGetPropertyStoreForWindow》《Application User Model IDs (AppUserModelIDs)》说明程序可把应用标识等属性写在窗口上，
关窗前要把写过的值清掉。《IPropertyStore》规定按 PROPERTYKEY 读写，用 VT_EMPTY 删值，GetCount 和 GetAt 列举。
[原来的清单](stubs.md)列在第一档。原来的 shell32 每次都给一个空对象，SetValue 和 Commit 答成功，GetValue、GetCount、GetAt 答 80004001。
本次依据公开接口约定，尚无这道题的真 Windows 答卷。

## 存在哪里

[0535](../../base/wine-patches/0535-shell32-window-properties.patch) 改 shell32_main.c。
同进程里，同一窗口的接口共用一张表。键比较格式组 GUID 和属性号，替换不增项，清空其中一个键保留其余项。
支持 VT_LPWSTR、VT_CLSID、VT_BOOL、VT_I4、VT_UI4、VT_I8、VT_UI8 和 VT_FILETIME。其余类型答 E_NOTIMPL，保留旧值。
写入先复制再换入，取值时缺键给 VT_EMPTY，有键就给独立副本。调用者用 PropVariantClear 释放。Commit 不写文件。

- 按微软 SetPropW、GetPropW、RemovePropW，窗口上只挂一个序号。查本进程登记表时要同时对上窗口句柄和序号。
  序号随窗口属性一起销毁，参见 host 的 calls.rs 和 calls/find.rs 的 drop_props。旧接口即使还在，也不能向新窗口交付旧表。
  占用的私有名字为 Keainie.Shell.WindowStore。程序已有同名属性时不覆盖，返回失败。
- 表锁保护登记、接口计数和键表。底座的三个窗口属性入口直接查表，不调用窗口过程。读者在锁里留住所取的那一版，
  解锁后分配副本，写者摘下旧版后在锁外释放。COM 分配和清理都不拿表锁。
- 最后一个接口放手时，已清空或窗口已关就拆表。有值的活窗保留表，再取接口还能读回。
  若程序先释放所有接口，又违反文档约定直接关窗，后续查表经过该项时才回收。没有后续调用就可能留到进程退出。
- 只做本进程。不处理跨进程访问、任务栏固定或分组、属性变化的外壳通知。失效句柄暂答未实现。
  不把旧接口关窗后能否继续读、提交前另一接口看见的内容、空表越界的错误码作为验收条件，见[补问](questions-for-windows.md#self-a-029b209)。

## 底座复现

[windowprops.c](../../tools/nt-answers/windowprops.c) 建两个隐藏窗口，在第一个窗口写禁止固定标记和带汉字的应用标识。
改写输入及取回的字符串，查另一接口、另一个窗口、释放全部接口再打开、替换和逐项清空。
不带夹具的九项在 x86_64 和 i686 上各从 1 项到 9 项。下面两行在旧库的输出里同时出现。

~~~text
window/write 1
window/reopen 0
~~~

[stubs.sh](../../base/tests/stubs.sh) 另加 WINDOWPROPS_FIXTURE，三项只在底座验。
换组保留属性号，写入 GUID 后改动原件，再尝试写未支持的类型。两个线程各自取接口，先用事件交接核对读回，再做 400 次写或删、800 次读。
轮流先放接口或先关窗，共 64 个窗口，逐一查新窗口为空。这能查到串值，不能证明每一次都复用了同一数值的句柄，也没有量堆占用。

在工作目录自带的 Wine 源码上，shell32 已有 0611，缺 0614、0626、0631。
只取涉及的五个文件，用 patch -F0 -p1 顺序回放 0535、0614、0626、0631，make -j3 重编两种位数的 shell32.dll，去调试信息后换入 rt。
快捷方式属性另跑 `bash base/tests/installs.sh --links`，两种位数均为 `linkprops errors=0`。

加交接事件后逐行比 [stubs.expected](../../base/tests/stubs.expected) 的 window/ 段，三轮两种位数各 12 行相符。
另从 stubs.sh 只取 stubshell、windowprops、stubstock 合跑。第一次 x86_64 的 path/w、path/read 为 0，
核对本地 shcore 还没有 0615。回放仓库原有的 0615、重编两种 shcore、换入 rt，再跑三题，没改原题或原下限。
输出摘录如下。

~~~text
window/reopen 1
window/replace 1
window/group 1
window/delete 1
window/clear 1
window/thread 1
window/lifetime 1
x86_64 29 行相符
i686 29 行相符
~~~

## 沙盒外复测

用有 night-tools、配套 Wine 构建树和 rt 的一次性验收副本。从仓库根跑下列命令，重打全部补丁，测完整的 stubs 和快捷方式属性。
本轮沙盒拒绝跨进程放句柄，没跑完整 stubs、跨进程或真实桌面。若 target-cx 已有旧构建，请在有足够余量的干净副本里复测。

~~~bash
set -eu
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
mkdir -p "$CARGO_TARGET_DIR"
KEAINIE_HOME=$(mktemp -d "$CARGO_TARGET_DIR/windowprops.XXXXXX")
export KEAINIE_HOME TMPDIR="$KEAINIE_HOME"
trap 'rm -rf "${KEAINIE_HOME:?}"' EXIT
(cd base && cargo build -j 3 --locked --target x86_64-apple-darwin -p base-host)
bash night-tools/dll.sh kernelbase kernel32 user32 shell32 shcore shlwapi advapi32 ole32 setupapi cfgmgr32 powrprof wtsapi32 netapi32 iphlpapi
bash base/tests/stubs.sh
bash base/tests/installs.sh --links
~~~
