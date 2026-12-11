# 0063 换到 Wine 版本更低的运行时要 --force

- 日期：2026-12-11
- 状态：已采纳（自主决定；B56，顾问 4）

## 背景
`keainie env set <环境> --runtime <id>` 可以随便换运行时。顾问提醒：从新版换回旧版，Wine 不会给环境「降级」。

## 查证（CrossOver 26.3.0 源码里的 Wine 11）
- `programs/wineboot/wineboot.c` 的 `update_wineprefix`：环境里的 `.update-timestamp` 和这份 Wine 的 wine.inf 的修改时间
  **不一样**就重跑一遍 wine.inf（不分新旧），所以换回旧版时旧版的 wine.inf 也会跑。
- `dlls/setupapi/fakedll.c` 的 `create_dest_file`：system32 里的文件是 Wine 自己的占位 DLL 就整个覆盖（不比版本），
  是用户装的真 DLL 就不动。
- 所以换回旧版后：Wine 自带的占位 DLL 换成旧版的；新版才有的 DLL 的占位文件留下来，旧版没有对应的内置 DLL，加载不了；
  新版写进注册表的设置不会删，旧版不一定认。
- 本机现有的运行时（Keainie Wine k1～k5、Gcenx 的 wine-stable-11.0）`wine --version` 都是 wine-11.0：同一个 Wine 版本，
  wine.inf 内容基本一样，之间互换没有上面的问题。

## 决定
1. 比较两边 `wine --version` 里的版本号（`wine-11.0`、`wine-10.0 (Staging)`、`wine-11.0-rc2` 只取数字，缺的位当 0）。
   新运行时的 Wine 版本比环境现在的低时，不带 `--force` 就报错不改，说明会出什么问题，建议新建环境；带 `--force` 放行，打印同样的提醒。
2. 同一个 Wine 版本的不同构建（k1～k5 之间、Keainie Wine 和 Gcenx 之间）不拦；功能上的差别已经有各自的检查
   （用户名 ADR 0039、用户目录 ADR 0041、外壳）。
3. 原来的运行时没装了、或者版本号看不懂时比不了，放行（不因为看不懂就拦住用户）。
4. MCP 的 env_set 工具不传 `--force`：降级只能由用户自己在命令行确认。
5. 换运行时前等环境里的程序退出（已有，ADR 0034 那一组检查），这里不变。
- 顾问顺带提的「apply_env_set 上面的注释」：现在的位置是对的（之前已经挪回），没改。

## 验证
- 单元测试：版本号解析（含 Staging、rc、三段、看不懂的）、比较（10 和 10.0 一样）；同版本不拦、升级不拦、降级要 --force、
  --force 返回提醒、原来的运行时没装或版本看不懂时放行。
- 本机：用 `KEAINIE_WINE` 指向一个 `--version` 报 wine-10.0 (Staging) 的假 wine，`env set --runtime user` 被拦下并说明原因，
  配置没变；加 `--force` 打印提醒，接着被已有的用户名检查拦下（新环境的用户名只有 k5 支持），环境还是 k5。
