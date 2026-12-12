# 底座

自己从零写的 Windows 底座，还不能用，也不进 Keainie 的默认安装。

- 许可证：LGPL-2.1-or-later（[COPYING.LIB](COPYING.LIB)），和仓库其余部分（MIT）分开。原因见 [ADR 0119](../docs/adr/0119-own-base.md)。
- 现在做到哪、下一步做什么：[攻坚手册](../docs/base-handbook.md)。
- 规矩：Windows 的行为要有微软公开文档或真 Windows 的实测当依据，写在代码旁边；没做的功能明说「还没做」，不悄悄当成成功。
- 检查：`scripts/check-base.sh`。

| 部分 | 做什么 |
|---|---|
| `crates/pe` | 读 exe、dll，摆成装进内存以后的样子，改好重定位，查导出的函数 |
| `crates/host` | 在 Mac 这一侧把映像放进内存、设好权限、执行（只有 x86_64，经 Rosetta） |
