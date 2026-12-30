# Keainie 对 Mono 的补丁

.NET Framework 程序靠 wine-mono 跑。它的系统库是字节码，每开一个程序都要现编一遍，空的 WPF 窗口有一大半时间花在这上面。
`base/mono/precompile.sh` 把常用的十八个事先编成机器码，编的时候用一份打了这里补丁的 Mono。

- 随包带走的还是官方那份 wine-mono 10.4.1，一个字节不改；打了补丁的只在打包时用（`.github/workflows/mono.yml`）。
- 源码是 wine-mono 用的那一笔：<https://github.com/wine-mono/mono>，提交 `1c2dfe7443db0c9d4d0c3195f657d567ca7c3ebb`，MIT。
  补丁也按 MIT 发布。
- 不提交上游：发现只写在这里和 `docs/research/`。

| 补丁 | 作用 |
|---|---|
| 0001 | 事先编的代码里不留这一回的装载地址：静态数据改记「哪个程序集的哪个字段」。不打的话，模块换个地方装就读错，`Char.GetUnicodeCategory` 这类答错 |
