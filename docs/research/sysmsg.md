# 底座的系统消息（B201，2026-12-27）

[FormatMessageW](https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-formatmessagew) 的 FROM_SYSTEM 查系统表。
[真机题](../../tools/nt-answers/sysmessage.c) 对 0～20000 逐号查，忽略插入项。
[Windows Server 2025 的答案](../../tools/nt-answers/sysmessage/windows-2025.tsv)只记有无。
在原来没字、真机有字的号里，按以下公开表核对编号、常量名和含义，再另写中英文短句。

- [System Error Codes](https://learn.microsoft.com/en-us/windows/win32/debug/system-error-codes) 和 [MS-ERREF 2.2](https://learn.microsoft.com/en-us/openspecs/windows_protocols/ms-erref/18d8fbe8-a967-4f1c-ae50-99ca8e491d2d)，包括文件、服务重启、DNS、并行程序集、目录服务等。
- [Network Management Error Codes](https://learn.microsoft.com/en-us/windows/win32/netmgmt/network-management-error-codes)，包括共享、远程启动、分布式文件系统、加域等。2401、2402、2404 和系统表重合，各留一个系统表名称。
- [应用部署错误表](https://learn.microsoft.com/en-us/windows/win32/appxpkg/troubleshooting)，取 FACILITY_WIN32 的低 16 位。0x80073D2E 的说明和相邻行重复，和名称的意思不合，15662 留空。
- [MS-ERREF 2.1.1 HRESULT Values](https://learn.microsoft.com/en-us/openspecs/windows_protocols/ms-erref/705fb797-2175-4a90-b5a3-3918024b10b8) 用于 COM、存储、证书等高号。文档能确定含义，系统表是否逐个收录待[真机核对](questions-for-windows.md#sysmsgb201)。

## 12 月 28 日复查

MS-ERREF 说明错误的含义，没有保证 FROM_SYSTEM 能查到这个号。合并复查撤下 0600 新加的 270 个 HRESULT、对应翻译和设施声明。后来问到了（tools/nt-answers/askpack/messages.c）：270 个在真 Windows 上都有字，2026-12-30 用补丁 0860 全数收回。
哪些 HRESULT 有字也问全了（tools/nt-answers/sysmessage/hresults.c，三千二百来个）：补丁 0867 照它补了图形、图像、文字、剪贴板、类型库、计划任务、密钥和证书、下载、媒体里常碰到的 376 个，还有两千五百来个没写，多是可信平台、磁盘加密、设备管理这类。
原有 5 个高号和 FACILITY_WIN32 低位处理保留。等[两种位数的真机题](questions-for-windows.md#sysmsgb201)有结果后逐号决定。
下面是 12 月 27 日的原始记录，含撤下的部分。复查命令仍适用。

## 12 月 27 日改了什么

沿用[上次的办法](conpty4.md)，[补丁 0600](../../base/wine-patches/0600-kernelbase-sysmsg.patch) 给底座借用的 kernelbase 加资源。
winerror.mc 加 1710 个普通号和 270 个 HRESULT。已有的 FACILITY_WIN32 低位查表照旧，例如 0x80070005 和 5 共用一项。
zh_CN.po 给新增和旧表缺译的 822 项配简体中文。其他语言沿用原有译文，新增条目由 Wine 的 wmc 填英文。
没改格式化器、插入项处理、默认 Wine 或 Mac 界面。这里只核对有字和自写短句，没比真机措辞、长度或插入参数。

## 实测

给定的 rt，修改前后分别跑两种位数的 sysmessage.c。用 bash night-tools/dll.sh kernelbase 按顺序从头打补丁，重编两份 DLL 后跑。另在原表副本上以 patch -F0 单独应用 0600，和实际参与编译的两份文件逐字相同。
下面的 lost 是原有号丢失数，extra 是真机无字、底座有字的号数。新增集合与补丁普通号逐一相符。

```text
x86_64 windows 4494 before 1579 after 3289 added 1710 lost 0 extra 0 missing 1205
i686 windows 4494 before 1579 after 3289 added 1710 lost 0 extra 0 missing 1205
```

[检查脚本](../../tools/nt-answers/sysmessage/check.py) 按 [RESOURCEHEADER](https://learn.microsoft.com/en-us/windows/win32/menurc/resourceheader)、[MESSAGE_RESOURCE_DATA](https://learn.microsoft.com/en-us/windows/win32/api/winnt/ns-winnt-message_resource_data) 解编译后的资源。
每种语言分开查完整的 32 位编号和去空白后的文字，简中另查每条是否含汉字。34 是这次 wmc 输出的语言号数，与 Mac 界面语言数分开算。将首表第二块的索引改成第一块的副本、将首条正文第一个字改成零，两份内存副本分别被判重号、空串。

```text
语言 34 每表 3564 重号 0 空串 0 简中缺译 0
普通号 3289/4494 还差 1205 高号 275
after-i686.raw 逐号相符
after-x86_64.raw 逐号相符
names 3564 unique 3564
新消息逐字核对 1980 不同 0
i686 HRESULT 270
x86_64 HRESULT 270
```

高号包括原来 5 个。新增 1980 条在简中资源逐字对自写中文，其余每张表逐字对自写英文。另用临时 C 题对新增的 1980 项、补译的 822 项查 FormatMessageW 指定英文及简中、FormatMessageA 英文，普通号也查转成 HRESULT 后的英文。新增项另查德文、日文及语言号 0。去末尾换行再比。两种位数各跑三次，每次 16878 项，两边结果相同。

```text
default=0409 checks=16878 errors=0
default=0804 checks=16878 errors=0
default=040c checks=16878 errors=0
```

每次底座启动的 stderr 都有「别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。本题只在进程内查表，未做跨进程测试。两种位数的小题都印到 END。

## 复查

有本轮的 Wine 构建树，从仓库根目录运行。最后可接一份或多份 sysmessage.c 的标准输出文件，脚本会逐号比对。

```sh
bash night-tools/dll.sh kernelbase
python3 tools/nt-answers/sysmessage/check.py wine/build/dlls/kernelbase/winerror.res
```

余下的 1205 个普通号，3000～3999 有 379 个，4000～4999 有 405 个，5000～5999 有 274 个，其他共 147 个。现有真机题只能判定有字。还没有从上述文档核准这些号各自的名称和含义，未按相邻号延推。
