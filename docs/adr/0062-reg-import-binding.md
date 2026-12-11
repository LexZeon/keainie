# 0062 导入 .reg：看不懂的行不导入，预览和导入绑定同一份内容

- 日期：2026-12-11
- 状态：已采纳（顾问审查 403777d 后的修改；补充 ADR 0061）

## 背景
顾问审查 ADR 0061 的实现，指出两个问题：
1. 预览读不懂的行只记了行号，没有算进提醒。真正导入的是 Wine 的 `reg import`，它的读法和我们不完全一样：
   我们读不懂的行 Wine 可能照样执行，这些改动用户在预览里看不到，Keainie.app 也不会把回车键换成「取消」。
2. 预览和导入是两次读文件：Keainie.app 先 `--dry-run` 再带 `--yes` 运行，MCP 先预览再带 `confirm` 调用一次。
   中间文件被换了，导入的就不是用户看过的内容。MCP 也没法保证 agent 真的先预览过。

## 决定
1. 有看不懂的行就不导入（宁可错拒）。提醒排在第一条，说明是第几行；命令行、MCP、Keainie.app 都拒绝，
   Keainie.app 的弹框只有「好」，不显示选环境的下拉框。确实要导入的，错误信息给出 `keainie run <环境> reg import '<路径>'`，
   由用户自己决定。
2. 预览带上文件内容的 SHA-256（`registry.sha256`）。
   - 没有终端时，`--yes` 必须和 `--expect-sha256 <值>` 一起用，值和这次读到的对不上就拒绝（先核对它，再说别的）。
   - 终端里问 y/N 的那次，核对的是同一次运行里刚打印的预览。
   - 导入前再读一次文件、核对，然后把这份字节写成 `~/.keainie/cache/reg-import-<进程>-<时间>.reg` 交给 Wine，导入完删掉。
     这样核对之后原文件再被换掉也不影响导入的内容。
   - MCP：`confirm: true` 必须带 `sha256`（预览返回的 `open.registry.sha256`），没带就报错、不导入；这也保证先做过预览。
   - Keainie.app：点「导入」时带上预览里的 sha256。
   - SHA-256 按公开标准 FIPS 180-4 写在 `keainie-core::sha256`，不加依赖。测试用 NIST 的标准向量（含一百万个 a），
     再在补位的边界长度上和系统的 shasum 对。
3. 补几处常见的自启动和劫持位置的提醒：Active Setup\Installed Components、Explorer\ShellExecuteHooks、
   ShellServiceObjectDelayLoad、Browser Helper Objects、Session Manager\KnownDLLs、
   `Windows NT\CurrentVersion\Windows` 下的 Load、Run 值（只认这个键，别的键下同名的值不提醒）。

## 验证
- 单元测试：坏行的提醒和拒绝、新提醒位置、别的键下的 Load/Run 不提醒、预览的 sha256；MCP 的 confirm 不带 sha256 报错、
  只多一次预览、没有导入。
- 本机命令行：`--yes` 不带 sha 拒绝并给出当前的值；sha 不对拒绝；预览后把文件换成另一份干净的 .reg 拒绝（「文件在预览之后变了」）；
  有坏行的拒绝并给出 `keainie run` 命令；带对的 sha 导入成功，`reg query` 核对，缓存里没有留下副本；终端里答 y 照样能导入。
- Keainie.app（屏幕解锁后实际点过）：有坏行的文件弹框只有「好」；没选环境点「导入」提示没导入；
  选了测试环境点「导入」，进度窗口留着「已导入到环境 regt2」，`reg query` 查到 `Clicked REG_DWORD 0x7`。
