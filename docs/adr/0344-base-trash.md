# 0344 底座把回收交给 Mac，回收失败不能默许直删

- 日期：2026-12-27
- 状态：试做

## 依据

微软 [SHFILEOPSTRUCTW](https://learn.microsoft.com/windows/win32/api/shellapi/ns-shellapi-shfileopstructw)
说 FOF_ALLOWUNDO 尽量保留撤销机会，要求完整路径。FOF_WANTNUKEWARNING 可部分覆盖不确认的要求。
[SHFileOperationW](https://learn.microsoft.com/windows/win32/api/shellapi/nf-shellapi-shfileoperationw)
把用户取消和按标志静默取消都列在 DE_OPCANCELLED（0x75）下，另外还要查 fAnyOperationsAborted。
[IFileOperation::SetOperationFlags](https://learn.microsoft.com/windows/win32/api/shobjidl_core/nf-shobjidl_core-ifileoperation-setoperationflags)
给的默认值是 FOF_ALLOWUNDO 加 FOF_NOCONFIRMMKDIR。苹果公开的
[FileManager.trashItem](https://developer.apple.com/documentation/foundation/filemanager/trashitem%28at%3Aresultingitemurl%3A%29)
由系统决定放到哪儿。

[日常第 21 条](../research/daily.md)查到旧 shell32 没有 WINEHOMEDIR 就跳过回收。原版实测，要求回收的 1000 个小文件全从原处消失，替身里一个也没有。
这份源码的 IFileOperation 两个删除方法原来都答 E_NOTIMPL。资源管理器的删除菜单经 ISFHelper 调 SHFileOperationW。

## 决定

1. 只改底座的 shell32（0389～0393）。FO_DELETE 带 FOF_ALLOWUNDO 就逐项试回收，不预判哪块盘有废纸篓。
   IFileOperation 的 DeleteItem 和 DeleteItems 到 PerformOperations 才做，FOFX_RECYCLEONDELETE、FOFX_ADDUNDORECORD 也保护。
   没要求回收的照原来的直接删除分支。必须同时更新底座和两种位数的库，旧库仍会直删。
2. 照补丁 0079，PostMessageW 的专用编号 0x4b545253 只接本进程同步请求。传 UTF-16 长度、回话和 64 位地址。
   [底座](../../base/crates/host/src/files/trash.rs)用现有盘符表和 find_itself 认最后一段，拒绝盘根、受保护的挂载和不共享删除的打开。
   调系统前复核设备号和 inode，放开锁。链接本身没有尾斜杠。只在真正回收时装 Foundation，
   由 [NSFileManager](../../base/crates/host/src/cocoa/trash.m) 做回收，放回原处交给访达。不设 WINEHOMEDIR，不建回收目录或自行记还原信息。
3. **这里有意比 Windows 严。** 只有明确收到回收失败、能认准文件且能询问时，才另问这一个项目是否永久删除，默认「否」。
   只有这一次点「是」并复核文件身份和属性后才准直删。先前同意回收不算。无窗口、FOF_NOCONFIRMATION（即使又带 FOF_WANTNUKEWARNING）、
   FOF_NOERRORUI、答复丢失、名字过长或相对路径都不代答。不能继续就答 0x75 并置中止位。COM 回收取消暂答 HRESULT_FROM_WIN32(ERROR_CANCELLED)，
   GetAnyOperationsAborted 答真。失败停在这一项，前面已经回收的留在废纸篓。
   （2026-12-30 改，补丁 0805）说得出缘故的失败照真 Windows 答，不再报成取消。有人开着、文件夹里有东西开着、已经不在了这三种，
   IFileOperation 记下这一项、接着做后面的，整批答成功、只置中止位。SHFileOperationW 停在那一项，答 0x20、0x7c、2。
   没有废纸篓可放的照上面不变。真答案在 [delsink.c](../../tools/nt-answers/delsink.c)。
4. [SHEmptyRecycleBin](https://learn.microsoft.com/windows/win32/api/shellapi/nf-shellapi-shemptyrecyclebinw) 的 A、W 两版一律直接答 E_ACCESSDENIED。
   回收站的外壳文件夹也不清除、不还原。真实废纸篓里还有其他程序的文件，不扫描、不把名字交给 Windows 程序。
   [SHQueryRecycleBin](https://learn.microsoft.com/windows/win32/api/shellapi/nf-shellapi-shqueryrecyclebinw) 和文件夹枚举只在能列完整测试目录时答。
   真实清单和按卷统计答 E_NOTIMPL，不能答零冒充空。
5. Mac 环境变量 KEAINIE_BASE_TRASH_TEST 只要存在（包括空串）就只能走替身。目录须已存在、绝对路径、可写且在同卷。
   用 renameatx_np 的 RENAME_EXCL 防重名覆盖。目录不可用直接失败。只有映射得到的替身才能查询。

## 复测

在仓库根目录运行。用本次工作目录里编好的底座和两种 shell32。换构建目录时给 make 传 BASE、NTDLL、SHELL32（含两个位数子目录的目录）和 SOURCE（打完补丁的 shlfileop.c）。

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export CARGO_TARGET_DIR="$PWD/target-cx" TMPDIR="$PWD/target-cx"
nice make -j 4 -f base/tests/trash.mk confirm test
```

[脚本](../../base/tests/trash.py)每题自建 KEAINIE_HOME、C 盘、S 盘和假废纸篓，强制无窗口，临时系统目录让 COM 也装到新库。
[探针](../../base/tests/trash.c)先向底座核实无窗口替身，直接在 Windows 上跑会退出。文件、非空目录、只读、同名、中文和表情、指向目录的链接、
两种共享删除方式、COM 默认和显式标志、菜单、直接删除、查询、枚举、拒绝清空都跑了。外接盘、网络盘分别用缺目录和空配置模拟，权限题用不可写目录。
[确认题](../../base/tests/trash-confirm.c)取删除函数原文，弹窗和删除都只计数，含询问期间文件被替换。旧版 confirm 1/9，新版实测摘录如下。

```text
confirm 9/9
IFileOperation batch=0 hr=00000000 aborted=0
IFileOperation batch=1 hr=00000000 aborted=0
menu hr=00000000
query hr=00000000 count=11
enum hr=00000001 count=11
IFileOperation batch=0 hr=800704c7 aborted=1
IFileOperation batch=1 hr=800704c7 aborted=1
menu hr=80004005
delete 1000/1000 165.66 ms
PASS
delete 1000/1000 150.39 ms
PASS
```

单独比快慢，x86_64 调试构建，旧版探针在没有 WINEHOMEDIR 时才跑，只删题目自建的文件。创建不计时，逐个 SHFileOperationW，三轮交错。
旧版 428.62、362.04、370.78 毫秒，三次 saved 0。新版 184.61、178.97、184.38 毫秒，三次 saved 1000。替身只改名，这不是苹果接口的耗时。
不调 shell32 的空程序，每次起新进程到退出，不含环境初始化。第一轮每版 20 次的中位数 261.07、271.09 毫秒。两版放在同层目录后反复交换先后次序，结果如下。

```text
keainie-base False start median, n=60: 233.56 ms
keainie-base True start median, n=60: 230.33 ms
main_thread：全过
```

前两行 False 是改前，True 是改后。没测清系统缓存后的首次启动。沙盒报过下列限制，没有提权。没有测跨进程传句柄。

```text
nice: setpriority: Operation not permitted
底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)
```

## 还要核对

- 等真 Windows 答案。无回收能力的卷上，分别带 FOF_ALLOWUNDO、再加 FOF_NOCONFIRMATION、再加 FOF_WANTNUKEWARNING，记录提示、返回值和中止位。
  只读文件和拒绝共享删除的打开也各问一次。COM 两项中第一项失败，记录 PreDeleteItem、PostDeleteItem、FinishOperations、PerformOperations、
  GetAnyOperationsAborted 和第二项是否执行。无论答案如何，底座都不放宽静默删除。
- 没碰真实废纸篓，访达「放回原处」、真外接盘、网络卷和实际弹窗待验。苹果接口按路径接收，
  最后一次核对和系统取路径之间仍有并发改名窗口。没把它当作原子操作。
