# .NET 程序调系统接口时参数怎么传（2027-01-02，v5-140）

**一句话**：Kinovea（看视频动作的软件）在我们这里一开就崩，根是 VB.NET 写的一个小组件把空字符串传给系统接口。把「参数怎么传」整类一次问全，
三台真机、十四段 548 行，照出来的比那一个崩溃常见得多：结构里的中文、日期、是与否的返回值、没写标记的 `ref` 都会错。改在 Mono 的运行时里（`patches/mono/0004`）。
改完 Kinovea 打开片子、走几帧、画一条线都成；调用的快慢和以前一样（一次 65 到 205 纳秒）。

## 以前错在哪、真机怎么做

| 传什么 | 真机 | 我们以前 |
|---|---|---|
| VB.NET `Declare` 里的每个字符串（`VBByRefStr`） | 递一块和原文一样长的缓冲区，回来照原来的长度换成新字符串；空的递空指针 | 空的当场崩；宽字符一个字递一个字节；中文回来时抛异常 |
| 结构里的定长字符串、单个字符（`WIN32_FIND_DATA`、`LOGFONT` 这种写法，没写 `Unicode` 的） | 用系统的代码页；放不下的截掉，末尾留 0 | 当成 UTF-8，`é`、中文都变样 |
| 窄的字符数组、单个字符、返回的字符 | 同上，来回都换 | 直接砍成低 8 位 |
| `DateTime` | 到哪都是一个双精度的天数：按值、`ref`、结构里、数组里、回叫里 | `ref` 递出去的是参数自己的地址，写回来就乱；放在结构里抛异常 |
| 返回 `BOOL` | 四个字节里有一位不是 0 就是真 | 只看最低一个字节，返回 256 的当成假 |
| `bool[]` | 默认一格四个字节，写了 `ArraySubType` 照它 | 一律按一个字节 |
| `AsAny`（老式的「什么都行」） | 递一份抄的，写明 `Out` 才抄回来；`StringBuilder`、`bool[]` 也行 | 不认这两样；递的是原件；英文以外的字符数组当场崩 |
| 没写标记的 `ref` 接口（`ByRef x As IShellFolder`） | 又进又出，引用计数两边都平；没换过的，回来还是同一个对象 | 只进不出，回来还是空的——Kinovea 第二处停在这里 |
| `ref` 的类 | 对面拿到一份拷贝，回来总是一个新对象 | 递的是乱地址 |
| `ref` 的数组 | 对面拿到一份拷贝；没说多大的，回来只有一格，写了 `SizeParamIndex`、`SizeConst` 照它 | 回来是空的 |
| `[Out]` 的 `string[]`，宽的窄的都算 | 抄回来 | 从来不抄 |
| 只写 `[Out]` 的数组 | 对面看到的是清空过的（数字和宽字符的数组除外，那是原件） | 看到原来的内容 |
| 接口数组 | 只有写了 `[In, Out]` 才抄回来 | 递的指针没加引用，用完就是野的 |
| 结构里的接口 | 递进去加一个引用，收拾结构时减掉 | 不加也不减 |
| 回叫里的标记 | 看委托上写的 | 看被叫的那个函数，匿名函数上没有标记，就当成没写 |
| COM 对象放手两次 | 第二次答 0，再用就抛 `InvalidComObjectException` | `FinalReleaseComObject` 转圈停不下来；再用整个程序当场没了 |

只有改了运行时里的单子，事先编好的系统库才不能混用，所以镜像的版本号也跟着换了。

## 还没照的（在类库里，待办 B326）

- 错误号换成哪种异常：真机把 80070005 换成 `UnauthorizedAccessException`、8007007e 换成 `FileNotFoundException`、80131620 换成 `IOException`，
  Mono 大多给一个 `COMException`。
- VARIANT 里 `DBNull`、`Missing`、`char` 的类型号；`Marshal.GetActiveObject`、`Marshal.GetHRForLastWin32Error` 没做。
- 带 `Currency` 标记的 `decimal`；`object` 里放一个只有自己那种接口的对象，真机说是 `VT_UNKNOWN`，我们说 `VT_DISPATCH`。

没照的每一行都在 [marshal-todo.txt](../../base/mono/marshal-todo.txt)，拼附件时拿其余的逐行对。

## 有意不照的

- `ref` 的类被对面清空：真机抛 `NullReferenceException`，我们给 `null`。
- 早就放完手的 COM 对象再放：真机答 -1，我们答 0（老的循环写法只认 0 才停）。
- 按值返回一个带接口的结构：真机不肯（`MarshalDirectiveException`），我们给得出。

## 怎么问的

考题是一份 C# 程序加一个看得见字节的小 dll：dll 把收到的参数原样印出来，再往里写东西，看回来变成什么。一起带到真机，用真机自己的编译器编。
规矩只从这些答案和公开文档推，没看过 .NET 运行库的源码。COM 那几段里，小 dll 自己数每个对象还剩几个引用，放手以后该是 0。回叫里的 `StringBuilder` 真机自己会崩，不考。

考题：[marshal.cs](../../base/mono/marshal.cs)、[eye.c](../../base/mono/eye.c)，答案 [marshal-x64.txt](../../base/mono/marshal-x64.txt)、[marshal-x86.txt](../../base/mono/marshal-x86.txt)。
