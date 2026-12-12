# 0121：标准答案只从真 Windows 跑出来，Wine 的结果不算

- 状态：已采用（2026-12-12，自主决定）

## 依据的事实
- 第一批 117 道题（21 种系统调用），默认的 k6 有 16 道和真 Windows 不一样（[nt-answers.md](../research/nt-answers.md)）。照着 Wine 写，会把这些差别一起抄进底座。
- Windows Server 2022 和 2025 之间也有 1 道不一样：不同版本的真 Windows 本来就有差别。
- GitHub Actions 的公开仓库可以免费用真 Windows 的运行器。

## 推出的做法
1. 同一份探针（`tools/nt-answers/probe.c`）在真 Windows、k6 和底座上各跑一遍，每题一行「调用/题目、答案」，逐行比对。答案只写和地址、时间、机器无关的东西。
2. 标准答案由 `.github/workflows/answers.yml` 跑出来再存进 `tools/nt-answers/windows/`，不手写，不照着 Wine 改。探针或存的答案一变就重跑，对不上就失败。
3. 和任意一个真 Windows 版本一样就算对。一种调用的题全对才算 1 分（ADR 0120）。
4. 用文本表格，不用原来说的 JSON：一行一题，看差别直接用 `diff`，不用额外的库。

## 什么数据出现就改主意
- 有程序依赖某个版本特有的结果：那道题改成认版本，底座按对外报的版本回答。
- 运行器只有服务器版 Windows：发现某题和 Windows 10/11 桌面版不一样时，要补桌面版的答案。
  （2026-12-12：第一批 117 道在一台 Windows 11 桌面版上和 2025 全部相同，见 nt-answers.md。）
