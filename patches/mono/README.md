# Keainie 对 Mono 的补丁

.NET Framework 程序靠 wine-mono 跑。它的系统库是字节码，每开一个程序都要现编一遍，空的 WPF 窗口有一大半时间花在这上面。
`base/mono/precompile.sh` 把常用的十八个事先编成机器码，编的时候用一份打了这里补丁的 Mono。

- 随包带走的是官方那份 wine-mono 10.4.1，只换三个文件：两份 `libmono-2.0-*.dll` 和 `System.Drawing.dll`
  （`.github/workflows/mono.yml` 编，`base/mono/pack.sh` 拼；编译器、参数、文件单都照 wine-mono 自己的）。
- 源码是 wine-mono 用的那一笔：<https://github.com/wine-mono/mono>，提交 `1c2dfe7443db0c9d4d0c3195f657d567ca7c3ebb`，MIT。
  补丁也按 MIT 发布。
- 不提交上游：发现只写在这里和 `docs/research/`。

| 补丁 | 作用 |
|---|---|
| 0001 | 事先编的代码里不留这一回的装载地址：静态数据改记「哪个程序集的哪个字段」。不打的话，模块换个地方装就读错，`Char.GetUnicodeCategory` 这类答错 |
| 0002 | 地区名照系统认：表里没有的名字、号去问系统，格式取那门语言最常说的地方的。WPF 按字体里每个名字的语言建 `CultureInfo`，一款字体带着 `pa-in` 就让软件画到一半退出。真机问过八十个名字和号（tools/nt-answers 里没收，答案带着微软的地区名单） |
| 0003 | `Graphics.GetNearestColor` 把颜色交进去再问。以前声明成只出不进，真彩的画布上答 0：属性表（PropertyGrid）左边的名字、分类标题全看不见 |
| 0004 | 和系统接口之间递东西照真机：VB.NET 的 `Declare` 里每个字符串（空的以前直接崩、宽字符给成单字节、中文路径抛异常）；窄字符用系统代码页，不再当 UTF-8（结构里的定长字符串和字符、字符数组、单个字符、`AsAny`）；`DateTime` 到哪都是 DATE（以前 `ref` 递的是乱地址，放在结构里就抛异常）；`BOOL` 返回值看满四个字节；`bool[]` 照 `ArraySubType`；没写标记的 `ref` 又进又出（COM 接口以前只进不出、类递的是乱地址、数组回来是空的），`[Out]` 的字符串数组抄得回来，放手过的 COM 对象再放一次不会停不下来。真机两版、两种位数问过五百多行 |
