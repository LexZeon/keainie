# 六类安装包在底座上还缺什么（B208）

最容易误判的是返回成功的空实现。单个 MSI 的安装记录能拿来回滚，多包事务的提交和撤销却都只答成功。Restart Manager 现能查[文件占用者](restart-file-users.md)，也能列出[只有映像的占用者](restart-images.md)。真实父子进程待验。

## 怎么查

2026-12-28，以 `1c770c5f8`、本地已打补丁的 Wine 源码和配套 `rt` 为准。只查源码、模块名、自己的题和已存答卷。没有取第三方安装器，没有看闭源程序内部。
[README 的进度](../../README.md)和管理器 [pe.rs](../../crates/keainie-core/src/pe.rs) 里的识别标记，只能说明管理器认得哪些包。
以下列公开接口可能走到的路径。某个版本有没有走、包是否自带替代实现，须另验。表里的「没做」指没有对应处理或只有空桩，「做了一半」指出哪一步会丢信息。未跑的单列。

### 系统调用对照

先查 [host 的分派](../../base/crates/host/src/calls.rs)和[补表](../../base/crates/host/src/calls/more.rs)，再查处理函数。只在 widths.tsv 有参数宽度不计实现。32 位由 wow64 转入同一张表，文件夹和键的视图仍要分开看（[ADR 0319](../adr/0319-32-bit-programs.md)）。

| 安装步骤 | 已接的调用 | 做了一半或没做 |
|---|---|---|
| 解包、检查剩余空间、换版、清理 | NtQueryVolumeInformationFile、NtCreateFile、NtReadFile、NtWriteFile、NtQueryDirectoryFile、NtSetInformationFile、NtFlushBuffersFile。改名、关时删见 [file.rs](../../base/crates/nt/src/file.rs) | NtFsControlFile 读链接有 FSCTL_GET_REPARSE_POINT，设链接缺 FSCTL_SET_REPARSE_POINT（[control.rs](../../base/crates/nt/src/control.rs)）。不能把普通文件解出推到目录联接也能建。 |
| 读取包、映射数据、登记产品 | NtCreateSection、NtMapViewOfSection、NtOpenKeyEx、NtCreateKey、NtQueryValueKey、NtSetValueKey、NtDeleteValueKey、NtDeleteKey | 没做 NtCreateTransaction、NtCommitTransaction、NtRollbackTransaction、NtCreateKeyTransacted、NtOpenKeyTransacted。借来的 ktmw32 会往下叫，advapi32 的 RegCreateKeyTransactedW 直接答未实现。与 MSI 自己的回滚记录分开。 |
| 判断安装范围、另开帮手 | NtOpenProcessToken、NtQueryInformationToken、NtCreateUserProcess、NtWaitForSingleObject。清单和旧式检测见 [installer.rs](../../base/crates/nt/src/installer.rs) | 只认清单、部分文件名和版本字段。收窄令牌的限制未全执行。NtLoadDriver 到特权检查为止，不能安装并启动内核驱动。每机器只涉及这个环境。 |
| 单实例、进度和父子通信 | NtCreateMutant、NtCreateEvent、NtCreateNamedPipeFile、NtFsControlFile 的连接、收发、窥看，NtDuplicateObject | [管道](../../base/crates/nt/src/pipe.rs)可写配额没扣对端未读字节。[跨进程复制](../../base/crates/host/src/peer.rs)可传文件、管道和事件，令牌、计时器、完成端口未接。 |
| 约好下次开机换文件、再运行安装程序 | MoveFileExW 通过登记值记下源和目标。环境空了再开时 [host/reboot.rs](../../base/crates/host/src/reboot.rs) 处理，随后 [restart.rs](../../base/crates/host/src/reboot/restart.rs) 查 RunOnce | 只做有盘符记录的本环境清单。跨卷、只读目标等有限制。RunOnce 的执行和等待有上限，见 [ADR 0321](../adr/0321-restart-when-nothing-is-running.md)。Restart Manager 另见下表。 |

### 安装器和 COM

Wine 文件名相对于本地 `wine/src/dlls/`。只把有源码或答卷支撑的行为列为已做。WiX Burn、Squirrel 和 MSIX 按功能拆开列依赖，没有这三类的整包运行结论。

| 类别和依据 | 常见路径 | 缺口和影响 |
|---|---|---|
| MSI，微软《Installer Object》《Installation Context》《Rollback Installation》和 [M10 自制包](../../tools/milestones/install/keep.c) | msi/database.c 走 StgOpenStorage、StgCreateDocfile 和 IStorage。WindowsInstaller.Installer 走 IDispatch。InstallFiles 和 WriteRegistryValues 用文件、键，CreateShortcuts 用 IShellLinkW 和 IPersistFile，延迟动作可能开子进程。 | **做了一半**。[0019](../../base/wine-patches/0019-msi-install-for-everyone-and-repair.patch) 记文件和键，不能恢复原键安全描述符、ODBC、已有服务和被移出的全局程序集，进程中断也没有整包自动回滚。msi/automation.c 的 EnableLog、LastErrorRecord 是成功空答。package.c 将 ALLUSERS=2 改作 1，未按 MSIINSTALLPERUSER 选用户。 |
| Inno Setup，《[Files]》《[Icons]》《[Run]》和 [Windows 2025 答卷](../../tools/milestones/install/inno.windows-2025.txt) | Program Files、卸载键、文件类型和 .lnk。核对两种视图、IShellLinkW、IPersistFile、另开卸载程序。遇占用可走 Restart Manager。 | **做了一半**。[0639](restart-file-users.md) 接了 RmRegisterResources 和 RmGetList，已验同进程文件和进程登记，跨进程待验。RmShutdown、RmRestart 没有关停或恢复。延后改名能处理一部分占用情况，不会替安装器判定哪些进程该关。 |
| NSIS，《NSIS Users Manual》第 4 章和 [setup.nsi](../../tools/milestones/install/setup.nsi) | SetRegView、SetShellVarContext、Rename、CreateShortCut、ExecWait、nsExec。用到键视图、文件重定向、IShellLinkW、IPersistFile、管道和子进程等待。 | **做了一半**。快捷方式基本字段见 [0018](../../base/wine-patches/0018-shell32-shortcuts-like-windows.patch)，属性存储见下。继承及复制句柄有上表的限制。脚本自己做的撤销、插件行为没有通用的 MSI 回滚可借。 |
| WiX Burn，《Chain》《RollbackBoundary》《MsiPackage》及微软《Multiple-Package Installations》 | 引导程序调度安装、缓存、子进程和命名管道。MSI 链可选事务。联网获取若采用 BITS，经过 IBackgroundCopyManager 和 IBackgroundCopyJob。引导程序自己的接口随包提供。 | **没做**。msi/msi.c 的 MsiBeginTransactionW、MsiJoinTransaction 给固定占位值，MsiEndTransaction 不分提交和回滚。单包内 RemoveExistingProducts 成功也推不出整条链能撤销。**做了一半**。qmgr/job.c 的 Suspend、GetPriority 返回 E_NOTIMPL，SetPriority 只答成功。未测提权帮手、链中断和恢复。 |
| Squirrel.Windows，项目的更新包与快捷方式说明，微软《ApplyDeltaW》《System.AppUserModel.ID》 | 按用户放版本目录、解 .nupkg、启动更新程序、清旧目录。托管版本依赖 CLR，见 [dotnet.rs](../../base/crates/nt/src/dotnet.rs)。快捷方式可经 IShellLinkW 查询 IPropertyStore。 | **没做**。用系统差分的包会碰到 msdelta/msdelta.spec 的 ApplyDeltaA/B/W 空桩。全量包和自带差分算法另验。**做了一半**。shell32/shelllink.c 的属性 SetValue、Commit 答成功，GetValue、GetCount、GetAt 未做。仅有 Mono 目录不能证明更新程序能跑。 |
| MSIX 解包，微软《IAppxFactory》《IAppxPackageReader》《IAppxFile》和 [ADR 0053](../adr/0053-open-other-file-types.md) | 标准路径从 IStream 经 IAppxFactory::CreatePackageReader 到 GetPayloadFiles、IAppxFilesEnumerator、IAppxFile::GetStream，清单另用 GetManifest。捆绑包还需 IAppxBundleFactory。 | **没做**。两套运行时目录均未见 AppxPackaging.dll，源码与登记中未找到对应工厂。appxdeploymentclient/package.c 的 PackageManager 添加、暂存接口是 E_NOTIMPL，部署也不能代替读取。普通 ZIP 路径即使能取文件，也没据此验过包清单、块映射或部署。 |

## 离线验收

在仓库根目录，材料只要 MinGW、已装好的两个 Rust 目标和本地 rt。开发构建，Apple 芯片 Mac，未采集机器型号或其他进程负载。串行跑，不测性能。每次起新临时目录，里面的 C 盘和家目录用完删除。没有重启 Mac。

```sh
export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
(cd base && cargo build --offline -j 3 --target x86_64-apple-darwin -p base-host)
bash base/tests/installs.sh
# 下面这条只在允许底座进程彼此通信的环境里另跑
bash base/tests/installs.sh --process
```

- [离线脚本](../../base/tests/installs.sh) 两种位数各编一份 [keep.c](../../tools/milestones/install/keep.c)。两边造的都是同一设计的 x64 包，换的是调用者和 msi.dll 的位数。只与 [Windows Server 2025 答卷](../../tools/milestones/install/keep.windows-2025.txt) 对应段落比较。去掉回车，沿用 M10 对 two.ini 两个键的顺序归一。退出码和全部选中行都要对。
- `--keep` 取第 1、3、6、8、10、14 段。先有用户文件再取消、升级已写第二版时取消、卸到一半取消、改目录装完删两件再修、修到一半取消、正常升级和正在卸旧版时取消。正常升级那一段只看两个返回码和是否收到卸旧版的消息。取消的几段还看文件、ini、产品状态和登记值。没有把主动取消算成断电恢复。
- `--quick` 含 scopes，取第 15 段原来没有同名键的两组，保留正常安装和卸载。在 ALLUSERS=1 和清空 ALLUSERS 时分别读 HKLM、HKCU 的 Software\\Classes 64 位视图，含类、文件关联和 MIME。两边都查，卸载后也查。只验证按安装范围分流的登记，包里明写 HKLM 的项仍留在机器范围。未切换真人账号。
- 同组的 [restart.c](../../tools/milestones/install/restart.c) 新增 stage，用 MoveFileExW 约好替换。第一次退出后从 Mac 读到 old 和 new 两份，下一次打开要只剩新版，再开仍是新版。带 `--process` 另测机器 RunOnce，按 ADR 0321 第六条须依次看到续装、首开、再开各一次，三行都读到 new。没有要求异步的用户 RunOnce 必须先完成。
- [installcom.c](../../tools/nt-answers/installcom.c) 是观察题，输出 HRESULT，不以进程返回 0 认定接口都有效。只在内存中读写快捷方式属性。Appx 工厂需要公开 SDK 头文件，未提供时明确跳过。真机待问的细节见[问题单](questions-for-windows.md#installsb208)。

### 这次的结果

定稿脚本不带参数，退出 0。两种位数下面几行相同，摘一份。各段单独启动，分别检查「收拾」「答完」，拼起来与原答卷一样只留一份结尾。初次连跑六段，两边也各对了 208 行，但运行时修改了脚本，末尾报 `$1: unbound variable`，整次作废。随后分段跑完，没碰运行中的脚本。

```text
首开：held.txt「new」
再开：held.txt「new」
Installer.Version=00000000
SetValue=00000000 Commit=00000000 GetValue=80004001 same=0 ShellLink=80004001
AppxFactory=skip (appxpackaging.h)
M10 expected 208 行相同
M10 scopes 76 行相同
```

两种位数都能通过 IDispatch 读非空版本字串。ShellLink 最后一列是整道属性题最后一个 HRESULT，创建对象已成功，当时失败在 GetValue（E_NOTIMPL）。后续 [0611](link-properties.md) 已复测应用标识和重开。AppxFactory 缺编译头文件，运行时有无此类仍要实问。
沙盒报 `底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)`，停在跨进程这一步。没跑 `--process`、强制失败的外部动作、其他进程占用和需要启动服务的题。静默返回 3010、ForceReboot 经 msiexec /@ 恢复、双用途包的用户选择当时未测。后来 [0608 补了双用途包](msi-dual.md)，两种位数均已复测装、修、卸。
