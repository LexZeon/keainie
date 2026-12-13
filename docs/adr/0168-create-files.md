# 0168：底座建文件：先查参数，找到了按 disposition 打开或清空，没有就在那个文件夹里建；关上时删掉跟着最后一个句柄走

- 状态：已采用（x86_64 上经钉死的 k6 ntdll.dll 的入口单题全对，2026-12-13）
- 日期：2026-12-13
- 关联：ADR 0157（盘符和文件名）、ADR 0158（打开已有的文件）、ADR 0162（第 ② 关）、ADR 0167

## 背景
ADR 0167 以后，整卷探针走完了 ntdll.dll 自己的启动流程，进了 `main`，接着说「建不了临时文件夹」，退出码 2：
底座还没做 `NtCreateFile`。

它是有题的 28 种调用里还差的 7 种之一。原来只有整卷里的 15 道，问的是：
- 几种 disposition 碰到有的、没有的；
- 名字里的错；
- 文件和文件夹弄反了。

没问建文件夹、清空以后剩什么、关上时删掉，探针自己建临时文件夹偏偏就要建文件夹。

## 量出来的（第二十批 31 道，运行 49101010274）
题挪进 `tools/nt-answers/q_create.h`，单题和整卷共用。

名字接在测试文件的名字后面（`w.txt.a` 这样）。底座的测试文件夹几次运行共用，测试文件的名字每次不一样，旧的不会挡着新的。
原来的 15 道答案一字没变，两台服务器 64 位、32 位都一样。单题从 845 道到 891 道，和整卷一样。题共 988 道（32 位 986 道）。

- 成功时 IOSB 是 {0, 做了什么}（文档「NtCreateFile」：FILE_SUPERSEDED 0、FILE_OPENED 1、FILE_CREATED 2、FILE_OVERWRITTEN 3），
  句柄是 4 的倍数。
- 失败时 64 位句柄、IOSB 都不动；32 位把句柄清成 0，和 `NtOpenFile` 一样。
- 有的时候：
  - FILE_CREATE 是 C0000035，文件、文件夹都一样：建文件碰到文件夹、建文件夹碰到文件都是这个，不先看类型。
  - FILE_OPEN、FILE_OPEN_IF 是打开（1）。
  - FILE_OVERWRITE、FILE_OVERWRITE_IF 把文件清空（3），FILE_SUPERSEDE 也清空（0）。
  - 这三种碰到文件夹是 **C0000035**，不是「是文件夹」的 C00000BA。
- 没有的时候：FILE_OPEN、FILE_OVERWRITE 是 C0000034，FILE_CREATE、FILE_OPEN_IF、FILE_OVERWRITE_IF、FILE_SUPERSEDE 都建（2）。
- 带 FILE_DIRECTORY_FILE 的：
  - FILE_CREATE、FILE_OPEN_IF 建文件夹；新文件夹里能接着建文件。
  - FILE_OVERWRITE、FILE_SUPERSEDE 是 C000000D，文档也说只能配建、打开、没有就建。
- FILE_DELETE_ON_CLOSE：
  - 没要 DELETE 是 C000000D，文档也这么说。
  - 要了的打开成功（1），关上以后就找不到了（C0000034），文件、空文件夹都一样。
  - **不是空的文件夹打开也成功，关上以后还在。**
- disposition 是 6：C000000D。名字里的星号、正斜杠、空的一段：C0000033。前面的文件夹没有或者是文件：C000003A。

## 决定
1. **参数先查**（`base_nt::file::create_options`）：
   - 先照 `NtOpenFile` 查一遍（ADR 0158）；
   - 再查 disposition 在不在 0～5；
   - 要文件夹的只能配建、打开、没有就建；
   - 关上时删掉要有 DELETE 权限（通用权限换出来的也算，GENERIC_ALL 有）。

   都是 C000000D，谁先没问过。
2. **找**（`files::locate`）：照 ADR 0157 一段一段地找。只有最后一段没有时，说出在哪个文件夹里、叫什么，好在那里建；
   前面的没有照旧是 C000003A。`find` 改成在它上面包一层，`NtOpenFile`、`NtQueryAttributesFile` 的行为不变。
3. **有没有、怎么做**（`base_nt::file::decide`，一张表，照上面量出来的）：
   - 有的打开，要清空的清空；
   - 没有的建；
   - 别的给对应的状态码。

   文件、文件夹弄反了还是在打开时查（ADR 0158）。
4. **Mac 上**：
   - 清空：打开时带 O_TRUNC，Mac 这边要能写；程序能不能写还是看句柄的权限。挂上的只读文件夹里清空、关上时删都不给（C0000022，ADR 0164）。
   - 建文件夹：`mkdir` 再只读打开。
   - 建文件：O_CREAT|O_EXCL 读写打开。刚好被别人建了是 C0000035。
   - 一点权限都不要、在只读文件夹里：C0000022，什么都不建（没问过，照打开）。
5. **关上时删掉**：要删的路径记在 Mac 文件上。最后一个句柄关上（文件对象没人用了），就删文件或者空文件夹。
   删不掉的就留着，正好是「不是空的文件夹关上以后还在」。
6. **不管的**（题里都给的空）：初始大小、属性、扩展属性。NUL 设备哪种 disposition 都当打开，只有打开问过。

## 验证
- arm64 预演：NtCreateFile 这 46 道全对。
- **x86_64 上经钉死的 k6 ntdll.dll 的入口单题全对：记分牌单题 21 → 22 / 28。**
- 故意改坏 5 处都抓住：
  - 已有文件夹时清空的状态码；
  - 清空；
  - 关上时删掉；
  - 删要有 DELETE；
  - 换新的那一种的 Information。
- 跑完以后底座的测试文件夹里没有留下这批题建的东西。
- `scripts/check-base.sh`：221 通过、0 失败、27 忽略。

## 后果
- 有题的 28 种里底座写了 22 种，还差文件 1 种（`NtFsControlFile`）、注册表 5 种。
- 用带改动的 ntdll.dll 跑整卷探针：建好了临时文件夹，经底座答出 208 道，180 道和真 Windows 对上。
  然后在开管道那道（`NtCreateSection/file_is_a_pipe`）卡住。
- 对不上的 28 道，大多是探针自己准备题目时要用、底座还没做的调用：
  - 事件 `NtCreateEvent`：`new_handle` 建不出事件，NtClose 那几道拿到的是坏句柄 C0000008；
  - 复制句柄 `NtDuplicateObject`；
  - 管道 `NtCreateNamedPipeFile`；
  - 读 `NtReadFile`；
  - 查对象 `NtQueryObject`。

  整卷要跑完，先做这些。还有 `NtProtectVirtualMemory/zero_size` 这类几道单题对、整卷不对的，等整卷能跑完再一道道看。
- 共享方式还没管，和 ADR 0158 一样。
