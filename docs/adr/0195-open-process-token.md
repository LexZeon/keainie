# 0195：底座能打开进程的令牌（`NtOpenProcessToken`、`Ex`），会触发事件（`NtSetEvent`）；底座的令牌算普通用户、没提权

- 状态：已采用
- 日期：2026-12-13
- 关联：ADR 0154（令牌、查令牌）、ADR 0185（会话目录和符号链接）、ADR 0194（第二条线程）、ADR 0121（标准答案）

## 背景
- 整卷里查令牌的 15 道一道都没答：探针先用 `OpenProcessToken` 拿令牌，借来的 kernelbase 走 `NtOpenProcessToken`，底座还没做。
  令牌对象底座早就有了（ADR 0154），单题是测试直接塞的句柄。
- ADR 0194 让线程跑起来以后，整卷新碰到 `NtSetEvent` 没做（探针叫醒等着的线程用它）。
- 顾问在一台 Windows 11 桌面机上，以普通用户、中完整性、没提权的账号跑了整卷：64 位、32 位各两遍，两遍一样，和存着的答案各差 9 道。
  - 7 道是链接：会话目录里的 `Local`、`Global`、`Session` 用 GENERIC_READ 打开答 C0000022，后面 8 道查询也就没答。
    顾问另测了：只要查询（0x1）和 MAXIMUM_ALLOWED 打得开，GENERIC_READ、READ_CONTROL 打不开。
    也就是普通用户对这几个链接没有 READ_CONTROL。标准答案机（GitHub 上的服务器）是管理员。
  - 1 道是 `NtOpenFile/folder_device` 的磁盘特性：0x220020，和 `device_disk` 是同一个跟机器走的位。
  - 还说 MSVC 编不过探针的两处。

## 决定
1. **底座的令牌算普通用户、没提权**：游戏一般这么跑，Windows 上管理员账号默认开的程序也是这样（文档「How User Account Control works」）。
   - 答案取决于权限检查的题，出题时想好普通用户会答什么：能改成两种账号答得一样的就改，改不了的把普通用户的答案也记下，两种都算对；
   - 底座照普通用户做。会话目录里链接的权限检查还没照普通用户改：底座现在用 GENERIC_READ 也打得开，和管理员一样，也算对。
2. **出题**：
   - 链接题改用只要查询（SYMBOLIC_LINK_QUERY）打开，两种账号答得一样；
   - 另问一道用 GENERIC_READ 打开的（`NtOpenSymbolicLinkObject/local_generic_read`）；
   - 桌面机的 3 道答案记进 `windows-11-desktop.tsv`（64 位、32 位各一份）：`local_generic_read` 的 C0000022、`no_query_access` 的 open=C0000022、`folder_device`。
   - MSVC 的两处：读处理器签名改用文件开头的 `cpuid` 包装；`machine()` 用了只有 gcc 编得过的东西，包上 `#ifndef _MSC_VER`。
3. **第三十四批，打开令牌 18 道**（`q_token.h` 的 `q_token_open`，题都记在 `NtOpenProcessToken` 名下，单题里也问）：
   - 依据：文档「ZwOpenProcessTokenEx」「OpenProcessToken」（进程句柄要有 PROCESS_QUERY_LIMITED_INFORMATION）、
     「Access Rights for Access-Token Objects」；
   - 问了要的权限、进程句柄的权限、坏句柄、伪句柄、放句柄的地方是空的、Ex 的句柄属性；打开了就查一次 TokenUser，看给没给 TOKEN_QUERY。
4. **`NtOpenProcessToken`、`NtOpenProcessTokenEx`**（规则在 `base_nt::token::open`）：
   - 放句柄的地方先查能不能写，不能写答 C0000005；
   - 进程句柄：要能查（有限地查也行）。只能读内存的答 C0000022；不是进程的、线程的伪句柄答 C0000024；令牌的伪句柄答 C0000008；
   - 权限：通用权限照文档换成令牌的。MAXIMUM_ALLOWED 给全部，因为自己进程的令牌，默认的安全描述给这个用户全部权限。
     什么权限都不要答 C0000022，和打开链接一样；
   - Ex 的句柄属性：OBJ_INHERIT 能继承，不认识的位不报错。
5. **`NtSetEvent`**：要 EVENT_MODIFY_STATE，返回原来触发了没有（文档「ZwSetEvent」），叫醒在等的线程（ADR 0194）。

## 结果
- 第三十四批（运行 49149444517 出的题有毛病，改了以后重问）：
  - 第一次问，打开成功的那几道都答「没拿到句柄」。原因是题写成了 `token_open_say(id, pNtOpenProcessToken(…, &h), h)`：
    C 语言不规定参数谁先算，`h` 在打开以前就读了，`twice` 那道也一样。改成先打开、再说，重新问。
  - 两台机器、64 位和 32 位答得一样，19 道（18 道令牌加 `local_generic_read`），旧题一道没变。
  - 重问那次 2025 抽到开着 AMX 的机器，「栈溢出」那组答「这台答不了」（ADR 0187）。所以只把新题插进存着的答案，那组留原来的。
  - 和原来想的不一样的两处：什么权限都不要答 C0000022；令牌的伪句柄当进程答 C0000008，不是 C0000024。
  - 服务器上用 GENERIC_READ 打开链接答 00000000，桌面机答 C0000022，两种都算对。
- 单题：arm64 上 17 组全过；x86_64 经真入口 34 / 40 → **35 / 41**（`NtOpenProcessToken` 18 道全对）。
  故意改坏 2 处都抓住了：权限给 0 也让打开、令牌的伪句柄答 C0000024。
- `tests/run_exe.rs` 开线程那道加一段：一条线程一直等事件，主线程 50 毫秒后 `SetEvent`，它醒来返回 5。
  故意让 `NtSetEvent` 不触发也抓住了：等 10 秒超时，线程还在跑。
- 整卷（探针 1347 道）：
  - 只换底座：1230 → **1264**；
  - 再加 Wine 补丁：1236 → **1270**；
  - 按调用算 28 / 41 → **30 / 42**：查令牌 15 道、打开令牌 18 道全对，链接多的那道也对上。没有哪道变差。

## 还没做
- 会话目录里的链接照普通用户的权限检查（GENERIC_READ、READ_CONTROL 答 C0000022）；
- 别的进程的令牌、线程的令牌（`NtOpenThreadToken`）；
- 令牌的别的查询类别（组、特权、完整性级别、提权没有）：题还没出。
