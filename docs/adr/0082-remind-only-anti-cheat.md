# 0082：HoYoKProtect 这类反作弊「只提醒」：照样建启动器，专门说清风险

- 状态：已采纳（实测结果见 ADR 0085：反作弊驱动加载失败后闪退，提示改成「现在玩不了」）
- 日期：2026-12-11
- 关联：B76（用户重点：测绝区零）、顾问审查 e630e2d、ADR 0069（Steam 游戏的启动器）、docs/LEGAL.md

## 背景
Keainie 认得出来的反作弊（EasyAntiCheat、BattlEye、nProtect GameGuard、XIGNCODE3）会被拒绝：`open` 报错，
`steam sync` 不建启动器，因为这些反作弊不认 Wine，进不了游戏，还可能被当成作弊封号。
绝区零的 Steam 版带米哈游的 HoYoKProtect（内核驱动）。有报告说它在 Proton 下能玩，但没人能保证账号安全。
它是用户点名要测的游戏，按约定：先「只提醒」，实测后再定拒绝还是提醒。

本机看到的 Steam 版结构：安装目录（83 GB）里是 HoYoPlay 启动器（HYP.exe，Qt + CEF），
游戏和驱动在 `games/ZenlessZoneZero Game/` 下面（`ZenlessZoneZero.exe`、`HoYoKProtect.sys`）。
原来的检查只往 exe 的上层找，认不出来。

## 决定
1. 新加一类「只提醒」的反作弊，现在只有 HoYoKProtect（认 `HoYoKProtect.sys`）。在 exe 所在的文件夹、或者游戏的
   安装目录往下找三层，最多看 2 万个条目（真实的 83 GB 安装目录 0.18 秒）。
2. `keainie inspect` 输出 `anti_cheat_remind`；`keainie open` 照样能运行，计划里多一条提醒；`steam sync` 照样建启动器，
   提醒里点名是哪个游戏、哪个反作弊。
3. 提醒只说风险（能不能进游戏、会不会被当成异常封号都不确定），不提任何绕过的办法，Keainie 也不做任何绕过（LEGAL.md）。
4. 实测进不了游戏（反作弊报错、要装驱动、闪退）时，再考虑改成拒绝。

## 实测
- 单元测试：启动器在上层、驱动在下层也找得到；太深的不找；不算会拒绝的那一类；`steam sync` 照样建并且有专门的提醒；
  `inspect` 对启动器和游戏本体都带上提醒。
- 本机：`steam sync steam --dry-run` 会给 CS2 和绝区零建启动器，提醒里有「Zenless Zone Zero 带 HoYoKProtect 反作弊」；
  `inspect` HYP.exe 和 ZenlessZoneZero.exe 都是 `anti_cheat_remind: ["HoYoKProtect"]`，`anti_cheat` 为空。
