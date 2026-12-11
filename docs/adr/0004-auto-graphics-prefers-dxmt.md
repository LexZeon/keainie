# 0004 图形后端 auto：能用 DXMT 就用，否则 wined3d

- 日期：2026-12-11
- 状态：已采纳（自主决定）

## 背景
新环境默认是 `auto`。DXMT 只替换 d3d10core/d3d11/dxgi，D3D9 等仍走 Wine 自己的实现，所以对非 D3D10/11 程序没有副作用。

## 决定
`auto`：运行时具备 DXMT 能力（读文件探测）且装了 DXMT 组件，就用 DXMT；否则用 wined3d。显式选 `dxmt` 但条件不满足时报错并说明原因。

## 后果
装好 Keainie Wine 和 DXMT 后，已有环境不用改配置就会用上 DXMT。将来加 DXVK/D3D9 路线时，在这里扩展选择规则。
