# 0129：系统调用的编号从 ntdll.dll 里读；共享数据页要先于任何系统调用放好

- 状态：草稿（2026-12-12，自主决定；编号表、句柄表在 arm64 上测过，共享数据页「还没跑」）
- 起因：第 ① 关的程序要写一行字、退出，第一次需要系统调用

## 依据的事实
- 借来的 ntdll.dll（Keainie Wine 的，入口见 Wine 公开源码 `include/wine/asm.h`）里，每个系统调用的入口都是同样的 32 字节：把编号放进 eax，
  看共享数据页 `0x7ffe0308` 的最低位。是 0 就执行 `syscall` 指令；是 1 就调用 `0x7ffe1000` 里写着的函数。
- 在 macOS 上 `syscall` 指令会进到苹果的内核，编号的意思完全不同。所以**没放好共享页就执行入口是危险的**，不只是会失败。
- 编号没有公开约定。这一份 ntdll.dll 里有 258 个，从 0 起一个不缺，和 Wine 公开的清单（`dlls/ntdll/ntsyscalls.h`）整张一致。
- Mac 程序默认把低 4 GB 整段禁用，`0x7ffe0000` 就在里面。Wine 的做法是链接启动器时把低 8 GB 留出来（`loader/main.c` 的 `WINE_RESERVE`、`configure.ac` 的 `-pagezero_size`）。

## 决定
1. 编号不写死，装进 ntdll.dll 以后从它的入口读（`base/crates/nt` 的 `numbers`）。32 个字节里除了编号，有一个对不上就不认，不猜。
2. 底座要有自己的可执行文件，链接时把低地址留出来；共享数据页和后面那一页放好、标志设成 1 以后，才许执行 ntdll.dll 的入口。
3. 和处理器、Mac 无关的行为单独放在 `base/crates/nt`，在 arm64 上就能测；测试直接读 `tools/nt-answers/windows` 里真 Windows 的答案，答案变了测试就会变。
4. 第一种写完的调用是 `NtClose`：句柄表在本进程里，查一次不用问别的进程；关对象的时候不拿着表的锁。14 道题和真 Windows 一样。
   它还没从 Windows 程序里调用过，所以算「已写、未验证」，不算分。

5. （已被 [ADR 0131](0131-check-data-first-and-mac-keeps-position.md) 取代：原来让 `pwrite` 自己发现坏地址，实测它会先写进一半。）
6. Windows 的退出码有 32 位，Mac 的只有 8 位。交给 Mac 时只截低 8 位，但低 8 位正好是 0 的失败（比如 0xC0001200）改成 1，
   不然脚本和 Keainie 会把失败当成成功。完整的退出码以后由底座自己转告别的 Windows 程序。

## 还没跑
- 留出低地址的可执行文件能不能在 `0x7ffe0000` 放页；从 Windows 代码里真的走一次入口。代码写好了，见 [ADR 0132](0132-low-addresses-and-entry.md)。

## 什么数据出现就改主意
- 换成别的 ntdll.dll（比如自己写的）以后入口的样子变了：只改 `numbers`。
- 量出来句柄表的锁在线程多的程序里占到 1% 以上：换成不用锁的读。
