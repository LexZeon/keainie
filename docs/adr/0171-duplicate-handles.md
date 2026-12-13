# 0171：底座复制句柄（NtDuplicateObject）：先出题让真 Windows 答，关掉源句柄时新句柄落在同一个号码上

- 状态：已采用（x86_64 上经钉死的 k6 ntdll.dll 的入口单题全对，2026-12-13）
- 日期：2026-12-13
- 关联：ADR 0169（整卷走到哪）、ADR 0147（名字空间）、ADR 0123（记分）

## 背景
ADR 0169 以后，整卷探针经底座答到第 208 道，187 道对上。对不上的里面最多的一类，是探针准备题目时用 `DuplicateHandle` 复制出权限少的句柄
（`weaker_handle`）。它背后是 `NtDuplicateObject`，底座还没做，复制不出来，进程句柄那一串题拿到的都是坏句柄（C0000008）。
答案机里原来没有 `NtDuplicateObject` 的题。

## 量出来的（第二十二批 25 道，运行 49105039310、49105364903）
题在 `tools/nt-answers/q_dup.h`。题共 1033 道（32 位 1031 道），单题 936 道，和整卷一样。两台服务器 64 位、32 位都一样。

- **成功**：复制出的句柄指同一个事件。权限照要的给：给 0 就什么都不准，连等都等不了（`no_access` 的 same_event=0）；
  比源句柄多也行（`more_access_than_source`）。不认识的选项位、句柄属性位都不报错。
- **关掉源句柄（DUPLICATE_CLOSE_SOURCE）**：新句柄的号码和源句柄一样，先关、再放进空出来的位子。
  源句柄关不掉（HANDLE_FLAG_PROTECT_FROM_CLOSE）时不关，复制照样成功。
- **关不掉的属性**：给了 DUPLICATE_SAME_ATTRIBUTES，新句柄也关不掉（关它答 C0000235）；不给就关得掉。
- **新句柄放在哪不给**：照样复制、照样关源句柄。补的那道题（`no_target_handle_close_source_waitable`）看出来了：
  源事件已触发、新句柄不要权限，之后那个号码等不了，说明源句柄关了，没有权限的新句柄落在同一个号码上。
- **目标进程是 NULL**：只复制是 C000000D；要一起关源句柄就成功，只关源句柄、新句柄写 0（「关别的进程里的句柄」的用法）。
- **出错**：源进程是 NULL、源句柄不对都是 C0000008，拿线程的伪句柄当目标进程是 C0000024。失败时新句柄写成 0，64 位、32 位都是
  （建事件时 64 位是不动的，两个调用不一样）。
- **伪句柄**：当前进程、当前线程的伪句柄能复制成真句柄。只要 PROCESS_QUERY_LIMITED_INFORMATION 的能查进程，
  只要 PROCESS_TERMINATE 的查不了（C0000022）；照原样复制的是全部权限。一起关源句柄也没事（伪句柄本来就关不掉）。

## 决定
1. 句柄表加 `Handles::duplicate`，在一把锁里做完：
   - 新句柄指同一个对象；
   - 有名字的对象，把「名字还在」的那份引用也带过去，最后一个句柄关了名字才没；
   - 要关源句柄时先关、再放新的，号码就一样。
2. `base_nt::duplicate`：先查源进程（真句柄要 PROCESS_DUP_HANDLE，文档「DuplicateHandle」），再查目标进程，最后看源句柄。
   伪句柄复制成真句柄，照原样复制时权限是 PROCESS_ALL_ACCESS / THREAD_ALL_ACCESS（文档「Process Security and Access Rights」，0x1FFFFF）；
   事件认 GENERIC_ALL（同 ADR 0169），别的通用权限还没问过，照原样留着。现在只在这个进程自己里面复制，别的进程答 NOT_IMPLEMENTED。
3. 真的运行时里，进程句柄原来只能指「别的进程」，而且还没有哪个调用能拿到。改成能指这个进程自己：
   `Process` 多一个 `this()`，默认给不了，复制当前进程的伪句柄时用。
4. 答题用的测试宿主里，`event_is_set` 照探针里的 WaitForSingleObject：句柄没有 SYNCHRONIZE 就等不了、答 0；
   句柄不对、不是事件也答 0，不再直接停下。

## 验证
- arm64 预演：这 25 道全对。
- **x86_64 上经钉死的 k6 ntdll.dll 的入口单题全对。** `NtDuplicateObject` 是第 30 种有题的调用，记分牌单题 23 / 29 → 24 / 30。
- 故意改坏 7 处都抓住：
  - 不管给没给 SAME_ATTRIBUTES，都带上「关不掉」；
  - 源句柄关不掉也关；
  - 新句柄不落在源句柄的号码上；
  - 目标进程 NULL 答 C0000008；
  - 目标进程 NULL 时不关源句柄；
  - 伪句柄不管要什么都给全部权限；
  - 真句柄不管要什么都照原样。
- `scripts/check-base.sh`：221 通过、0 失败、27 忽略。

## 后果
- 整卷（用带改动的 ntdll.dll）：还是答到第 208 道，**对上的从 187 道到 196 道**，对不上的从 21 道到 12 道。进程句柄那一串都对上了。
- 还对不上的 12 道：
  - 读文件 `NtReadFile`（`file_text`）：6 道；
  - 保护句柄 2 道：kernelbase 的 SetHandleInformation 先调 `NtQueryObject`；
  - 内存几道：单题对、整卷不对（`NtProtectVirtualMemory/zero_size` 这类）。

  还是卡在开管道（`NtCreateNamedPipeFile`）。
- 答案机：第二次跑时 windows-2025 的 64 位「栈溢出」那组题（`exception/stack_overflow*`）有 9 道答得不一样，重跑一次就好了，
  前几次也没有过。这组题在服务器上偶尔不稳，以后再见到先重跑。记进 `docs/research/nt-answers.md`。
