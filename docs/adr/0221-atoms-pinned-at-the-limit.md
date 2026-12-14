# ADR 0221：原子的引用数到头就钉住

- 状态：已采用（一个定型轮，ADR 0217「后来」）
- 日期：2026-12-14
- 靠的是：真 Windows 2022、2025（64 位、32 位）答的 `NtAddAtom/limit`、`NtQueryInformationAtom/limit_*`、`NtDeleteAtom/limit_*`、`NtQueryInformationAtom/cut_*`（`tools/nt-answers/q_atom.h`）；
  Codex T-250 审 bedeb77 找出来的反例（同一个名字加 65,536 次全成功、删一次就少两份）和它列的该问的题；
  [MS-ERREF] 2.3.1（0x40000019 是 STATUS_WAS_LOCKED，名字也对过 Wine 的 `include/ntstatus.h`，只当线索）。

## 背景
- 原子的引用数是 2 个字节。底座以前加到 ffff 以后照样答成功、引用数不涨，删的时候照常减：
  加了 65,537 次、删 65,535 次名字就没了，程序还以为有两份（Codex T-250 的反例）。真 Windows 到头怎么办以前没问过。
- 截短的题（`no_nul_room`）看的是原长那一格是不是 0，没看截断的地方；255 个字的名字只问过加，没问过读回。

## 问到的
- **到头**（两版、64 位一样；32 位的查询第一次没对齐、答 80000002，题改成按 8 对齐又问了一次）：
  同一个名字加 65,535 次，引用数 ffff、标志 0；第 65,536 次照样成功、同一个号，引用数还是 ffff、标志变成 1；
  之后删都答 40000019、什么都不改，删 65,537 次以后还找得到，引用数 ffff、标志 1。就是钉住了，永远在。
- **截短**：结果区是单数字节时往下取成双数（名字的字节数、写了几个字节都是双数），截断的地方写 0，后面一个字节不动；
  255 个字的名字读回和 40 个字的一样。底座本来就是这样。
- Wine 两处不一样（只当对照）：单数字节照写单数；引用数按 2 个字节绕回 0 往上数，里面记着真的次数，删到 0 就没了。

## 决定
- `base_nt::atom`：加的时候引用数已经是 ffff 的，钉住（`pinned`），引用数不动；钉住的删答 `Status::WAS_LOCKED`（0x40000019）、什么都不改；
  查到的标志是 1（和整数原子一样，原来叫 `INTEGER_FLAGS`，改叫 `PINNED`）。`Atoms::delete` 答 `Result<Status, Status>`。
- 新题 17 道进整卷：`NtQueryInformationAtom/cut_{40,255}_{minus_2,minus_1,exact,plus_1,plus_2}`、`NtAddAtom/limit`、
  `NtQueryInformationAtom/limit_{65535,65536,end}`、`NtDeleteAtom/limit_{one,all,more}`。题名按调用起
  （第一次问时叫 `AtomCut/*`、`AtomLimit/*`，记分只认调用名开头的，没算进去；只改了名字，答案照旧）。
  加到头那组一次加、删各最多 65,537 次、最多 30 秒，名字每次现造；GitHub 的机器用完就扔，钉住的原子留在上面不要紧。
  底座上整组 0.13 秒。

## 结果
- 新单测 `an_atom_added_too_often_stays_for_good` 先编译不过（没有 `WAS_LOCKED`、`delete` 答的不是状态），改完通过。
- 底座上 17 道新题和真 Windows 一字不差：整卷 1597 / 1662 → 1614 / 1679，原来的题一道没变；打补丁的 Wine 1603 → 1620；cmd 管道写文件 50 / 50。

## 没做的
- Codex T-250 列的别的题：非 ASCII 的大小写（é/É、σ/ς、ß/SS 这些）、号怎么复用、两条线程一起加删、空参数。以后一个原子小轮再问。
- 钉住的原子在底座里一直占着表里的一格；表满了（0x4000 个）答什么还没问过。
