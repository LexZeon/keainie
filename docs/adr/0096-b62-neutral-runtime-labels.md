# 0096：B62 用补丁 0009 去掉用户看得见的 CrossOver、CodeWeavers 字样；Mac 上的进程名不带「Windows」；更正 ADR 0091 的残留清单

- 状态：已采纳（自主决定）
- 日期：2026-12-11
- 关联：ADR 0091（B62 改成下次构建前必做）、docs/LEGAL.md、BACKLOG B62；Codex 的 T-026（docs/codex-tasks.md）

## 实测（k6 的实际文件，不是源码）
- k3、k5、k6 的 `wine --version` 都只打印 `wine-11.0`；按 UTF-16 搜 k6 全部 Windows 侧文件，版本资源里没有 CrossOver、CodeWeavers。
  ADR 0091、LEGAL.md、wine.yml 的发布说明模板、k6 发布页原来都写成「`wine --version`、版本资源里有」，是没实测就写的，这次一并更正。
- 用户看得见的残留只有四处：内置浏览器标题（ieframe.dll「CrossOver Web Browser」）、Windows 卸载列表（「CrossOver HTML engine」）、
  崩溃对话框里指向 CodeWeavers 兼容页、工单页的链接（winedbg.exe），以及程序名没覆盖时 Mac 上的进程名（加载器里嵌的 plist，
  「CrossOver-Hosted Application」、标识符 com.codeweavers.CrossOver.wineloader）。
- 其余命中都不是给用户看的：shell32 里文件关联的兼容键名 CrossOverFallback、NOCROSSOVERFALLBACK；mshtml 里注册表 INF 的注释；
  jsproxy、msxml3、winegstreamer 和 symbol.ttf 里的作者署名；Gecko 拼写词典里的一个单词。

## 决定
1. 采用 Codex 交的补丁 0009（LGPL-2.1-or-later），从 k7 起生效：上面四处换成中性说法。浏览器叫「Wine Web Browser」，
   卸载列表叫「Wine HTML Engine」（内部键名 CXHTML 和卸载命令不变，旧环境照样找得到这一条）；崩溃对话框链接到项目主页和 issues，
   提醒用户先看清要分享的内容；只在打开 TRACE 时出现的六条调试消息改成描述行为，一个内部函数改名。
2. **Mac 上的进程名用「Keainie Hosted Application」**，不用 Codex 草稿里的「Keainie-hosted Windows Application」：
   菜单栏、活动监视器里显示的就是它，等于一个应用名，而 LEGAL.md 规定产品名不使用「Windows」。标识符用 `io.github.lexzeon.keainie.wineloader`。
3. 保留：源码和字体作者的署名（许可证要求，也该保留）；文件关联的兼容键名（改了旧环境里的关联会失效）；
   0005 之前建的旧环境里 Windows 用户名 crossover（改了程序找不到原来的存档）。

## 验证
- 从源码包（crossover-sources-26.3.0.tar.gz，sha256 钉死）重新解出 wine 子树，按构建顺序打 0001～0008，再打 0009：都能零模糊打上。
  Codex 的检查脚本 12 项：干净源码 7 项失败，打完 0001～0008 还是这 7 项，打上 0009 后只剩「进程名」一项（脚本里写的是改名前的名字），
  plist 解析出来是「Keainie Hosted Application」和新标识符。
- 还没验证的：k7 实际编出来的二进制（构建后照上面的办法按 UTF-16 再搜一遍）；标识符换了以后，macOS 会把它当成另一个程序，
  以前给旧标识符的权限（如果有）要重新给。

## 后果
- 下一次构建运行时（k7）自动带上 0009；B62 在 k7 构建后用实际文件复查，查完才算做完。
