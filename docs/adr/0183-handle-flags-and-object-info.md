# 0183：底座查、设句柄的标志和对象的信息（NtQueryObject、NtSetInformationObject，程序里的 GetHandleInformation、SetHandleInformation）：单题 31 / 37 → 33 / 39，整卷对上 1039 → 1113 道

- 状态：已采用（x86_64 上经钉死的 k6 ntdll.dll 的入口全对，2026-12-13）
- 日期：2026-12-13
- 关联：ADR 0171（复制句柄）、ADR 0181（睡一会儿，这次改了它的 4 道题）

## 背景
整卷里有 18 道对不上，卡在同一处：
- 复制句柄 16 道：探针用 kernel32 的 `GetHandleInformation` 看源句柄还在不在；
- 关句柄 2 道（`NtClose/protected`、`/protected_then_not`）：探针用 `SetHandleInformation` 给句柄加「保护不让关」。

这两个函数最后都到 `NtQueryObject`、`NtSetInformationObject`，底座还没做，一路上答「还没做」。
所以底座看起来是「源句柄关了」，保护也没加上。

依据的公开文档：
- 「NtQueryObject function (winternl.h)」「ZwQueryObject function (ntifs.h)」：
  - 5 个参数：句柄、类、放在哪、多大、实际多大放在哪；
  - 放不下答 STATUS_INFO_LENGTH_MISMATCH。
- 「OBJECT_INFORMATION_CLASS」：
  - 第 0 类是 PUBLIC_OBJECT_BASIC_INFORMATION：Attributes、GrantedAccess、HandleCount、PointerCount，再 10 个保留的 ULONG，共 56 字节；
  - 第 2 类是类型名。
- 「SetHandleInformation」「GetHandleInformation」：句柄有两个标志，HANDLE_FLAG_INHERIT（子进程继承）、HANDLE_FLAG_PROTECT_FROM_CLOSE（保护不让关）。
- 「OBJECT_ATTRIBUTES」：OBJ_INHERIT 是 2。
- 「ProbeForWrite function (wdm.h)」：长度是 0 时什么都不查。

kernel32 查、设这两个标志用的是第 4 类，这一类没有公开文档：
- 编号和排法（两个 BOOLEAN，先继承、后保护）参照 Wine 的 `include/winternl.h`（ObjectDataInformation，LGPL，只取接口）；
- `NtSetInformationObject` 的参数照 `NtQueryObject` 的前 4 个，Wine 的 ntdll 也是这样；
- 怎么答，全照真 Windows。

## 题（第三十批，运行 49129322158、49129827540、49130265755）
新建两边共用的 `tools/nt-answers/q_object.h`，56 道（查 32 道、设 24 道）。题共 1282 道（32 位 1280 道），单题 1197 道。
第一次问了 44 道，看答案时发现几处「几样都错时先说哪个」没问到，又补了 12 道。

64 位的 Server 2022 和 2025 答得一字不差。

查（`NtQueryObject`）：
- 第 4 类：
  - 新句柄两个都是 0；建的时候给了 OBJ_INHERIT，继承是 1；实际多大写 2；
  - 长度给 8 也只写 2 个字节；长度是 1、0 答 C0000004，实际多大照样写 2；
  - 放的地方是地址 1：C0000005，实际多大不写；
  - 一点权限都没有的句柄也能查；-1、-2 两个伪句柄能查，两个都是 0；-3、-4 是 C0000008。
- 第 0 类：
  - 普通的事件：Attributes 0、权限 1F0003、句柄 1 个；
  - 建的时候给了 OBJ_INHERIT：Attributes 2；保护着的：Attributes 1；
  - 再开一个只有 SYNCHRONIZE 的句柄：它的权限 100000、句柄 2 个；关掉以后又是 1 个；
  - 长度要正好 56，55、64 都是 C0000004，实际多大不写；
  - 地址不是 4 的倍数（地址 1 也是）：80000002；
  - 自己这个进程（-1）：权限 1FFFFF；这条线程（-2）也是 1FFFFF。
- 次序：
  1. 先看放的地方：要能写，第 0 类还要 4 的倍数。句柄坏了也先说这个（地址 1 配坏句柄：第 4 类 C0000005，第 0 类 80000002）；
  2. 再看句柄（C0000008）。类不认识、长度不够配坏句柄，都答 C0000008；
  3. 再看类：不认识的类 C0000003；
  4. 最后按类看长度。

设（`NtSetInformationObject`）：
- 设了保护，查得到，关就答 C0000235；解开以后关得掉。
- 两个字节不是 0 就算有（给 2、3 查出来是 1、1）。
- 长度要正好 2：1、8、0 都是 C0000004，标志不变；读不了 C0000005。
- 只改这一个句柄，同一个事件的另一个句柄不受影响。一点权限都没有的句柄也能设。
- 句柄坏了、0、-1、-2 都答 **C0000022**（不是 C0000008）。
- 第 0 类和不认识的类：C0000003。
- 次序和查的不一样，句柄最后看：类不对 C0000003、长度不对 C0000004、读不了 C0000005，都比坏句柄先说。
- 复制句柄：
  - 给了 DUPLICATE_SAME_ATTRIBUTES，两个标志照搬；
  - 不给、句柄属性也给 0，两个都没有；
  - 句柄属性给 OBJ_INHERIT | 1，两个都有。1 就是「保护不让关」，和第 0 类的 Attributes 一样。

32 位（WoW64）有 7 道和 64 位不一样，都在第 0 类和次序上：
- 第 0 类长度不对时实际多大写 0，配坏句柄也是；
- 地址 1 是 C0000005（配坏句柄是 C0000008），没对齐的地址照样答；
- 不认识的类先于坏句柄。

底座现在只跑 64 位程序，这几处等做 32 位时再照着做。

## 决定
1. 句柄表（`base_nt::handles`）：
   - 每个句柄带两个标志 `HandleFlags { inherit, protect }`，原来只有「保护」；
   - 加 `insert_with`（建的时候就带标志）、`set_flags`、`describe`（连同标志和指着同一个对象的句柄个数）、`count`；
   - 复制句柄时，新句柄的标志由调用的人从源句柄的算出来。
2. 新文件 `base_nt::object`，`query` 和 `set` 照上面的次序答：
   - 句柄个数只数这个进程的句柄表；伪句柄不在表里，只数表里指着这个进程、这条线程的；
   - PointerCount 是内核自己的计数，不问，照句柄个数写；保留的 10 个写 0。
3. `Object::same`：两个句柄指着的是不是同一个对象。进程分别开的句柄各有一份，指着这个进程的都算同一个。
4. 建、开东西时看 OBJECT_ATTRIBUTES 里的 OBJ_INHERIT：
   - 事件、section（有没有名字都看）、按名字开的目录和 section、`NtOpenFile`、`NtCreateFile`、开管道；
   - 句柄属性里的 1 在复制时问过是「保护」，建的时候没问过，照同一个意思算。
5. `NtDuplicateObject` 收下句柄属性：DUPLICATE_SAME_ATTRIBUTES 照搬源句柄的，不然照给的属性。原来是收下不管。
6. 继承这个标志现在只记着：底座还不能开子进程，等 `NtCreateUserProcess` 做了才用得上。

## 顺手修的：睡 0 那几道题不稳
第三十批第二次问的时候，Server 2025 那台「两遍不一样」：第二十九批睡 0 的 3 道一遍答 40000024，一遍答 0。
睡 0 让出去没有，要看当时有没有别的线程在等着跑。文档「SleepEx」说的也是有别的线程要跑才让出去，所以两种都对。
`misaligned_by_4` 读到的也是 0，一样。
- 这 4 道改成只记「是不是这两种之一」（`either`），存的答案照改；
- 第三次问，两台都跑两遍，答得一样；
- 底座还是答 40000024，题照样对。

还修了一处测试：提交前在干净副本里跑检查时，`base/crates/host/tests/api_sets.rs` 的两个测试同时把测试用的 dll
编进同一个文件，一个还在写、另一个就去读，两个都没过。改成一个测试程序只编一次（`OnceLock`），文件名带上进程号。

## 验证
- x86_64 上经钉死的 k6 ntdll.dll 的入口，单题每一组都打「全对」，新加的 `NtQueryObject`、`NtSetInformationObject` 也是，
  **单题 31 / 37 → 33 / 39**。
- arm64 预览 16 个测试都过。
- `scripts/check-base.sh`：236 通过、0 失败、28 忽略。
- 故意改坏 14 处都抓住：
  - 查的：不看对齐、不先验放的地方、第 4 类长度要正好、长度不够不写实际多大、第 0 类不报保护、
    句柄个数总是 1、个数把别的对象也算上、线程的伪句柄不能查；
  - 设的：坏句柄答 C0000008、长度只要够、两个字节弄反；
  - 句柄属性的 1 不算保护、复制不照搬标志、建事件不看 OBJ_INHERIT。

## 后果
- **整卷**：答到第 1153 道，**对上的从 1039 道到 1113 道**，对不上的从 58 道到 40 道：
  - 新加的 56 道全对；
  - 复制句柄 16 道、关保护的句柄 2 道对上了。
- 一路上「还没做」的调用里不再有 `NtQueryObject`。
- 整卷还是停在建子进程（`NtCreateUserProcess`）。

## 还没做
- 第 2 类（类型名）和别的类。
- 子进程继承句柄：要先能开子进程。
- 32 位程序那 7 道不一样的。
