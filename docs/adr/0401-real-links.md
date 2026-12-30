# 0401 真建符号链接和目录联接

- 状态：已采用
- 日期：2026-12-30
- 相关：[0075](0075-no-whole-disk-z-drive.md)、[0251](0251-file-attributes-and-times.md)、[0367](0367-file-streams.md)、[0398](0398-open-room.md)，B264

## 依据

pnpm、npm、git、Scoop 和不少安装包要建链接，目录联接用得最多。以前底座只会跟着 Mac 上本来就有的符号链接走，程序自己建的一律答没做，
CreateSymbolicLinkW 失败以后还留下一个空文件或空文件夹，重试时看到的是「已经有了」。

题和 Windows Server 2025 的答案：

- [`mklinks.c`](../../tools/nt-answers/mklinks.c)，215 行，两种位数的答案一样：建、读回、列目录的属性和标签、跟着走和不跟着走、各种目标、改名、删除、校验；
- [`linkpriv.c`](../../tools/nt-answers/linkpriv.c)，36 行，只问了 64 位：没有特权、开没开开发者模式时谁建得了；
- [`tarlinks.c`](../../tools/nt-answers/tarlinks.c)，17 行，只问了 64 位：系统自带的 tar.exe 解出链接来是什么样。

公开文档：微软「CreateSymbolicLinkW」「FSCTL_SET_REPARSE_POINT」「REPARSE_DATA_BUFFER」；Apple 的 symlink(2)、renameatx_np(2)、fsetxattr(2)。

## 决定

1. **存法。** 两种都是普通的 Mac 符号链接，访达和别的 Mac 程序照样走得通。程序给的重解析数据原样记在链接自己的扩展属性 `io.github.lexzeon.keainie.reparse` 里，
   读回时一字节不差。是文件的、文件夹的还是联接，记在链接自己的权限位上（去掉给组、给别人的 x，Mac 不看链接的 x）：找文件、列目录本来就取了 stat，不用每条再读一次。
   没有这个记号的是 Mac 上建的，照旧看那头现在是不是文件夹。
2. **换法。** 程序先建一个空文件、空文件夹，再把它设成链接。Mac 的链接建好了改不了，所以在旁边用占位名建好，`RENAME_SWAP` 一步对换，
   核对换下来的还是原来那个、还是空的，才删掉它；不是就换回去。去掉重解析点反过来做。半路断了的占位由列目录的收走，里面有东西的不收，留着给人看见。
3. **范围。** 建的时候指哪都行，和真 Windows 一样；走的时候照 [0075](0075-no-whole-disk-z-drive.md) 只走得到给了程序的盘。指到没有的盘、共享、`..` 爬过了根的，
   Mac 那边写成一段一定断着的字，不会让访达走到别处去。经链接走进只读挂着的系统文件夹，一样不许改。
4. **特权。** 底座当开发者模式开着：带 `SYMBOLIC_LINK_FLAG_ALLOW_UNPRIVILEGED_CREATE` 的建得了，不带的答 1314，什么也不留。mklink 带着这一位。联接和直接发 FSCTL 的不要特权。
5. **盘。** 要卷有固定的文件号、会一步对换。APFS 可以；HFS+、exFAT、FAT32 答「不支持」（1），什么也不留。
6. **tar。** 符号链接、硬链接都真建，目标原样写进去。解包从不经过链接往里放；名字上有东西的先在旁边建好再换，建不成的原来那个还在。
   硬链接指着自己的不动，真 Windows 会把那个文件删掉。
7. `CopyFileEx` 带 `COPY_FILE_COPY_SYMLINK` 抄链接自己，`CreateDirectoryEx` 的样板是联接的连它指着哪一起抄。

## 后果

`mklinks.c` 两种位数 29 → 206 / 215。`linkpriv.c` 18 / 36，不一样的都是有意的：问的那台机器提了权、开发者模式默认关着。`tarlinks.c` 16 / 17。

列五千个普通文件没有变慢（21 毫秒）；两千条 Mac 建的链接 15～18 毫秒，前后一样；底座建的 15 → 12。建一条约 0.8 毫秒。

断在每一步（建了链接、建好了、换好了）、换的时候别人正往里放东西、整个换成了别的，都有单元测试（`files/reparse/tests.rs`）。
另外一边不停建删一边随机 `kill -9` 四十回，用户的文件一个没丢，建到一半的占位列一遍就没了。
删到一半给杀、名字又被重新建了的，占位照老规矩留着看得见。

和真 Windows 不一样的、没做的：

- 别的地方早就开着这个文件夹的句柄，看不到它变成了链接（`live_set_other_handle`）。换上去的是另一个 Mac 文件。
- 别的标签（WSL 的、云盘占位的）答没做（`set_tag_ms`、`set_tag_wsl`）。
- 只读的联接照样删得掉，真 Windows 答 5（`junction_read_only_delete`）。底座对只读的文件夹一直这样。
- 联接指着盘的根时，那头不报隐藏和系统（`junction_root`）；`xcopy` 抄来的文件夹没有存档那一位（`xcopy_junction`）。
- 环境整个搬了家、盘符改指别处以后，写着整条路的链接会断，相对的不会。
- 换位时，空文件夹上原来的安全描述符和时间不带过去。
- 用不带权限位的办法抄走的链接（`cp -R`），在底座里只当 Mac 的链接看。
- `SetVolumeMountPointW` 没动。ZIP 里的链接照旧整包拒绝，`tar -c` 遇到链接也拒绝。
