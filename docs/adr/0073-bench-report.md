# 0073 硬件测试报告：scripts/bench.sh 和「硬件测试报告」issue 模板

- 日期：2026-12-11
- 状态：已采纳（自主决定；BACKLOG B68，M3+ 手册）

## 背景
Keainie 只在一台 M2 Max 上实测过。M3 以后的芯片我们没有（docs/m3-plus.md），要靠有这些 Mac 的人帮忙测。
手册里「拿到 M3 以后的 Mac 先做这些」的前三步（doctor、冒烟测试、图形数字）要一步步手动跑，别人很难照做，结果也没法放在一起比。

## 决定
1. `scripts/bench.sh <keainie> [报告文件=bench-report.md] [--quick]`：
   - 用 smoke.sh 的各个阶段（setup、env、required、gpu），在临时环境 `bench-<进程号>` 里跑，跑完移到废纸篓；
   - bgfx-bench 离屏 1280x720、每次 5 秒、N=10/40/80、每项 3 次取中位数：D3D11、Vulkan 用环境默认的后端（auto），
     D3D12 切到 wined3d（DXMT 的环境里 D3D12 还不能用，B48）；`--quick` 不跑 bgfx；
   - 报告是 Markdown：芯片、CPU、内存、GPU（核数、Metal 版本、驱动代号）、macOS、Rosetta、自检各项、探针结果、bgfx 表格。
2. 隐私：报告只从 `doctor --json` 里挑要的字段；写出前把家目录换成 `~`，用户名、全名、电脑名、主机名换成 `<隐藏>`
   （不到 3 个字符的不换，免得弄坏正文）；换完再查一遍（不分大小写），还有残留就不写报告、报错。
   `scripts/bench.sh --self-test` 检查这两步，CI 每次都跑；`bench-report.md` 写进 .gitignore，免得把别人的机器信息提交进来。
3. GitHub issue 表单 `.github/ISSUE_TEMPLATE/hardware-report.yml`（中英文：有新芯片 Mac 的人不一定看中文）：
   步骤、芯片、报告全文、其他情况，提交前必须勾选「看过报告，里面没有不想公开的信息」。不加标签（仓库里还没有这个标签，不替用户建）。
4. smoke.sh 每个探针那行的结果从 90 个字符放宽到 160，不然 d3d11-probe 的离屏帧率被截掉。

## 补充（顾问审查 7cf7828）
5. 用户名不到 3 个字符时不按名字换，但 Wine 日志和探针输出里常有 Windows 写法的路径（`Z:\Users\al\…`、`\\?\unix\Users\al\…`），
   会原样留下，最后的检查也只查 `/` 写法的家目录。现在不管名字多长，`Users` 后面那一段（`/`、`\` 两种写法）都换成 `<隐藏>`，
   最后的检查也查有没有没换掉的。自测加了两个字母用户名的 Mac、Windows、`\\?\unix` 路径样例；
   去掉替换规则、去掉这条检查的两个副本，自测都正确失败。

## 验证
- `--self-test` 通过；把去隐私换成原样输出（`cat`）的副本跑自测，正确报失败（家目录没换掉）。shellcheck、actionlint 通过。
- 本机完整跑一遍（M2 Max，macOS 27.2.1，Keainie Wine k5）：4 分 22 秒。自检 11 项全过，必过探针 9 个、图形探针 5 个全过；
  报告里查不到用户名、主机名、`/Users/`；临时环境已删。bgfx 中位数（帧/秒）：

| 后端 | API | N=10 | N=40 | N=80 |
|---|---|---|---|---|
| auto（DXMT） | D3D11 | 12027.3 | 1591.0 | 411.3 |
| auto（MoltenVK） | Vulkan | 9374.5 | 5261.3 | 1868.4 |
| wined3d（vkd3d） | D3D12 | 1033.3 | 366.0 | 116.1 |

  每项 3 次相差都在 3% 以内。N=80（每帧 6400 次绘制调用）时 Vulkan 是 D3D11 的 4.5 倍，和 research/bgfx-d3d11.md 里
  「DXMT 每次绘制调用开销大」的结论一致。
