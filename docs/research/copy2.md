# CopyFile2 的消息和取消（B209）

微软 [CopyFile2](https://learn.microsoft.com/windows/win32/api/winbase/nf-winbase-copyfile2) 规定返回 HRESULT。
[扩展参数](https://learn.microsoft.com/windows/win32/api/winbase/ns-winbase-copyfile2_extended_parameters) 可以传取消标志、回调和上下文。
[消息](https://learn.microsoft.com/windows/win32/api/winbase/ns-winbase-copyfile2_message) 分流和块，流号从 1 起，块号从 0 起。
[回调动作](https://learn.microsoft.com/windows/win32/api/winbase/ne-winbase-copyfile2_message_action) 区分取消、停止、静默和暂停。
[0790](copy-progress.md) 接了 CopyFileEx 和跨卷移动，但 CopyFile2 的取消和回调还只写日志。已有目标时，预先要求取消仍会盖掉旧稿。

## 普通文件的缺省流

[0791](../../base/wine-patches/0791-copy2.patch) 沿用同一条复制路径。打开目标前查取消标志，读写之间和短写后也查。
一份调用一份状态，打开两头后发流开始，读到数据才知道实际块长，写之前发块开始，整块写完才发块完成。
消息带两个打开的句柄、流长和总长，完成时带累计写入量。嵌套复制可以在内层取消，外层接着做。

- 取消用 0790 的文件号和长度核对，确认还是自己写的目标才删。停止保留部分文件。两者都返回 800704d3。
  静默后不再回调，仍检查取消标志。停止和中途暂停还发一次流结束。
- 按 [CopyFile2ProgressRoutine](https://learn.microsoft.com/windows/win32/api/winbase/nc-winbase-pcopyfile2_progress_routine)，
  暂停时已经复制完成就成功。中途暂停返回 80070bea，保留已经写进的正文。**没有续传头，重新调用仍从头复制**。
- 准备源、准备目标、读取、写入失败时，错误消息带失败阶段、HRESULT 和当时写入量。回调可以改 LastError，返回给调用者的仍是原错误。
  没做命名流、稀疏块、定时轮询和可重启复制。已有目标一旦被截短就不能恢复。同长改写和核对后换件的风险沿用 0790。
- 空文件的消息次数、预置取消与已有目标、准备阶段的错误消息、暂停后的文件状态和回调中换名见[真机题](questions-for-windows.md#self-c-030b209)。
  本轮只验证底座的处理，尚无这些边界的 Windows 答案。

## 同进程实测

从 cf298c74d 配套的 wine/src 和 rt 起，0791 单独 patch -F0 后逐字节相同。用 make -j3 重编两种位数的 kernelbase.dll 换入 rt。
没重打全串。运行客体时临时把系统卷缓存、卷时间查询和字体目录限定到工作树，宿主源码已还原。
沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」，未测跨进程。

[copy2.c](../../tools/nt-answers/two-files/copy2.c) 链实库，两种位数结果相同。改前没有消息，18 组都失败，不能算成 18 个独立缺陷。
改后每种位数都过。to 是和源前缀一致的长度，-1 是名字不存在。swap 在第一块完成时把目标改名为 saved，在原处写三字节再取消。

~~~text
before hr=00000000 from=1048583 to=1048583 saved=-1 stream=0/0 chunks=0/0 last=0 errors=0/0/00000000 polls=0 bad=0 inner=0
copy2 failed=18/18

before hr=800704d3 from=1048583 to=3 saved=-1 stream=0/0 chunks=0/0 last=0 errors=0/0/00000000 polls=0 bad=0 inner=0
full hr=00000000 from=1048583 to=1048583 saved=-1 stream=1/1 chunks=17/17 last=1048583 errors=0/0/00000000 polls=0 bad=0 inner=0
cancel-end hr=800704d3 from=1048583 to=-1 saved=-1 stream=1/0 chunks=1/1 last=65536 errors=0/0/00000000 polls=0 bad=0 inner=0
stop-end hr=800704d3 from=1048583 to=65536 saved=-1 stream=1/1 chunks=1/1 last=65536 errors=0/0/00000000 polls=0 bad=0 inner=0
swap hr=800704d3 from=1048583 to=3 saved=65536 stream=1/0 chunks=1/1 last=65536 errors=0/0/00000000 polls=0 bad=0 inner=1
copy2 failed=0/18
~~~

合回 6a3069bbe 时，0791 沿用新版 [0789](move-copy.md) 的读句柄核对。0789～0791 在工作树副本按顺序用 `patch -F0` 回放。
两种位数重编后，第 37 组仍在两次核对之间换回旧稿，目标保留原来的 131079 字节。这组不用回调。
移动和 CopyFile2 的回调各自核对消息内容和流开始次数。

[故障夹具](../../base/tests/move-copy.py) 从本地打好补丁的源码抽出函数。第 38～44 组依次在第二次读时报错、第二次写时报盘满、
写入量为零、每次只写 4096 字节、静默后短写中途置取消、静默后盘满、只写了 4096 字节即盘满。
最后一组核对块号 0，流和文件的进度都是 4096，没有完成的块，回调改 LastError 后仍答原错误。

~~~text
37 ok=0 err=2 from=131079 to=131079 saved=-1 swap=2 deny=0 PASS
44 ok=0 err=112 from=131079 to=4096 saved=-1 swap=0 deny=0 PASS
move-copy failed=0/45
copy-progress failed=0/15
copy2 failed=0/18
~~~

两种位数各过同名、硬链接和覆盖。deleting、linkroot、rename 各 18、139、95 行，corners 8、posix 51 行，均达底。
沙盒外在备好 night-tools、Wine 构建树和 rt 的独立验收树根，运行[跨盘移动复测命令](move-copy.md#沙盒外复跑)。
其中 [move-copy.sh](../../base/tests/move-copy.sh) 已含本题。另按[补题命令](questions-for-windows.md#self-c-030b209)收真机答案。
