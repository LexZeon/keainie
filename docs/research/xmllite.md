# XmlLite 读到一半就坏了的 XML（B157）

[xmlcut.c](../../tools/nt-answers/xmlcut.c) 用内存流喂给 IXmlReader 一份 271 字节的 XML。
原文一次，每个位置截断、换十种字节、删一个字节，共 1 + 271 × 12 = 3253 题。
[Windows Server 2025 的答案](../../tools/nt-answers/xmlcut/windows-2025.tsv)里 659 题正常结束，其余 2594 题报错，没有一题转圈。

[0237](../../base/wine-patches/0237-xmllite-reader.patch) 接在已有补丁后面。两种位数各 **3253/3253**，
差异清单为空。两边用的是同一份真答案。去掉本地输出的回车和最后单独一行 `END`，按原顺序用 `cmp` 比整份文件。
每行都比题号、最终 HRESULT、节点数和哈希。哈希含节点种类、限定名、取到的值和元素的属性。
另把探针里的内存流临时换成每次最多给一个字节、最后答 S_OK 和零字节的同步流，两边的输出也都和原探针相同。
没测异步流。

## 为什么停不下来

按 [ISequentialStream::Read](https://learn.microsoft.com/windows/win32/api/objidl/nf-objidl-isequentialstream-read)，
这次读了多少看实际交回的字节数。旧代码拿缓冲区里还剩多少作判断。半个 UTF-8 字符留在尾部时，
读不到新数据也能重复尝试解码。还有一条路，开头一块先转码，读声明时又去补读，出来以后再次按原长度收走同一块。
带断言的旧版在 `cut/002` 后停在 `reader.c` 第 932 行，原输出节选如下。

```text
cut/002	c00cee01 0 811c9dc5
Assertion failed: len, file …/dlls/xmllite/reader.c, line 932
```

按 XML 1.0 [1]、[39]、[43] 和这卷的截断题，在 `reader_read_node` 一处把关。
比较读之前和之后的已丢弃长度加当前偏移，压缩缓冲区不算走过字符。
答 S_OK 必须消耗输入或换了解析状态。只有读完根和后面的空白、注释、处理指令才准答 S_FALSE。
同步读到零字节就记住流尾，没完成的语法按所在位置报错。扫描到坏编码前的完整节点照常交出。
UTF-16 的两种字节序和 UTF-8 走同一条补读路径，原始缓冲区只留下没转完的字节。
XML 1.0 [2]、[66] 要求数字引用落在合法字符范围，逐位累加时就查上界，超过 U+FFFF 的合法码点写成一对代理项。

## 哪一步报什么

以下是这卷能区分的情形。错误码省去共同的 `c00cee`，题号里的下标从零算。`cut/nnn` 保留前 nnn 字节，
`setxx/nnn` 把该处换成十六进制 xx。语法对照 [XML 1.0](https://www.w3.org/TR/xml/) 和
[Namespaces in XML 1.0](https://www.w3.org/TR/xml-names/)。

| 末两位 | 碰到的情形 | 真机题号 |
|---|---|---|
| 01 | 只剩开头的 `<`，属性值未完，或元素还没闭合就到尾 | cut/001、086、143 |
| 04 | 开头无法认出编码、声明的编码名未知，或 UTF-8 多字节字符只剩开头 | setca/000、set78/030、cut/165 |
| 21 | 属性值后面又跟属性，中间缺空白 | set78/092 |
| 22 | 引用没以分号收尾。截在 `&#x` 后也答这个 | cut/155、160 |
| 23 | 空元素的斜线后缺 `>`，或声明的问号后跟了别的字符 | cut/171、set00/037 |
| 24 | 等号后没找到属性值的起引号 | cut/085 |
| 25 | 属性名后缺等号 | set00/013 |
| 26 | 引号内直接写了 `<` | set3c/086 |
| 28 | 刚读到 `&#` 就到尾，还没有数字 | cut/154 |
| 2b | 非法 XML 字符或 UTF-8 序列损坏 | set00/041、setca/165 |
| 2c | `&` 后没有合法的名字起始字符 | cut/153 |
| 2d | 根外出现正文，或 `<!` 后的标记无法识别 | set00/038、set3c/042 |
| 2e | CDATA 开头写错或没有结束符 | set3c/206、cut/212 |
| 2f | 注释起止标记损坏或没写完 | set00/043、cut/044 |
| 39 | 前缀和冒号之后缺本地名 | cut/072 |
| 3a | 空文档、序言后缺根，或根后又来了一个元素 | cut/000、038、set3c/257 |
| 3b | 结束标签的名字与栈顶不匹配，先比名字再查 `>` | set3c/251 |
| 3d | 保留的处理指令目标 `xml` 后缺声明要求的空白 | set00/005 |
| 40 | 声明的版本、字段或收尾不完整 | cut/006、017、035 |
| 41 | 编码名为空或含不允许的字符 | set27/030、set20/031 |
| 47 | 名字和分号齐全，实体没有声明 | set78/123 |
| 4a | 处理指令缺目标、目标后的分隔或结束符 | cut/002、003、058 |
| 4d | 正文中直接出现 CDATA 结束符 `]]>` | set3e/203 |
| 61 | 限定名起始字符不对，或名字还没有分隔字符就到尾 | set3c/070、cut/071 |
| 62 | 限定名中又来一个冒号 | set78/076 |
| 63 | 实体名里出现冒号 | set26/086 |
| 65 | 整个开始标签读完仍然找不到元素或属性前缀的声明 | set78/070、113 |
| 66 | 前缀绑定到空地址 | set27/086 |

`27`、`29`、`2a` 在答案里各出现零次。要再问真机，给 `<r>&#xG;</r>`、`<r>&#x;</r>` 和
允许 DTD 时缺左方括号、左圆括号的声明分别做题。还想问 UTF-16 孤立代理项、声明和签名冲突的准确错误码。
下方压力测试只验证能读完或拒绝，没有相应的真机逐行答案。

## 节点和取值分开看

同样的错误码不一定交出相同的节点。注释、处理指令和 CDATA 的正文分别够 3、2、3 个字符后才到尾，
真机先交出节点，取值失败，下一次 Read 报错。正文里的坏实体前已经有非空白文字时也有这种情况。
换入零字节和损坏 UTF-8 的结果不能混用。末尾的 FF 从剩五字节到只剩四字节，错误码也变了。

```text
whole/000	00000001 24 f3bd73f2
cut/003	c00cee4a 0 811c9dc5
cut/046	c00cee2f 2 2e9fb5ee
cut/047	c00cee2f 3 88ae9538
cut/057	c00cee4a 3 3bdfee4d
cut/058	c00cee4a 4 7aecd93d
cut/214	c00cee2e 13 b12232a8
cut/215	c00cee2e 14 8ff5953a
set26/147	c00cee22 6 76af26ed
set26/148	c00cee22 7 b0494a90
setff/266	c00cee2b 24 0bfb0802
setff/267	c00cee04 24 0bfb0802
```

## 长输入和坏编码

[xmlstress.c](../../tools/nt-answers/xmlstress.c) 照 xmlcut 的编法，无参数跑压力测试。默认深度限制下先拒绝，
显式把 MaxElementDepth 置零后再读五万层。另测一个有一百万个字母的元素名、UTF-16 大小端及各少一个字节、
两种方向的声明冲突、过长 UTF-8 和越界引用。把多字节字符、实体和结束符的第一个字节放在偏移 8191，
让剩下的部分落在下一块。两种位数都退出 0，七种跨块输入各读出三个节点。以下节选自 64 位。

```text
LE bytes=18 hr=00000001 nodes=3 ms=1.100
odd bytes=17 hr=c00cee04 nodes=2 ms=0.018
BE bytes=18 hr=00000001 nodes=3 ms=0.013
odd bytes=17 hr=c00cee04 nodes=2 ms=0.001
mismatch bytes=86 hr=c00cee04 nodes=0 ms=0.230
"<?x" bytes=3 hr=c00cee4a nodes=0 ms=0.083
"<r>&#x110000;</r>" bytes=17 hr=c00cee2b nodes=1 ms=0.115
"<r>&#4294967361;</r>" bytes=20 hr=c00cee2b nodes=1 ms=0.001
pair bytes=17 hr=00000001 nodes=3 ms=0.002
limit bytes=350000 hr=c00cee81 nodes=256 ms=0.111
deep bytes=350000 hr=00000001 nodes=100000 ms=27.026
name bytes=1000003 hr=00000001 nodes=1 ms=9.286
```

32 位的最后三行如下。

```text
limit bytes=350000 hr=c00cee81 nodes=256 ms=0.147
deep bytes=350000 hr=00000001 nodes=100000 ms=32.368
name bytes=1000003 hr=00000001 nodes=1 ms=11.319
```

## 20 MiB 正常文档

`xmlstress.exe bench` 在内存里放一个根、20479 个各占 1024 字节的 item 元素和末尾空白。
用 QueryPerformanceCounter 只量 Read 循环，不含造文档、建流和 SetInput。用同一套构建参数，先编带 0192 的原文件，
再打 0237 重编。两边各七遍，每遍都是 `bytes=20971520 hr=00000001 nodes=61440`。
正文顺着缓冲区扫描，只在遇到标记、引用或块边界时重新取指针。

| 位数 | 补丁 | 七次用时（毫秒） | 中位数（毫秒） |
|---|---|---|---|
| 64 | 前 | 180.478、180.763、177.734、177.981、179.609、179.613、179.029 | 179.609 |
| 64 | 后 | 109.772、106.563、106.204、107.179、107.809、106.664、108.095 | 107.179 |
| 32 | 前 | 255.504、253.251、254.622、253.513、252.326、254.188、251.306 | 253.513 |
| 32 | 后 | 107.038、106.173、105.495、106.307、105.743、105.921、105.831 | 105.921 |

计时期间另有图片测试在跑。沙盒拒绝调整调度优先级和底座的跨进程句柄功能。命令仍带 nice，没提权，没重试这两项。

```text
nice: setpriority: Operation not permitted
底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)
```

## WIC 的五种格式

从第 50250 份坏 JPEG 取出原样的 XMP，`</rdf:Description>` 后面是 CA，随后是斜线。
只把这 212 字节交给 XmlLite，64、32 位分别打印了下面一行。

```text
XMP bytes=212 hr=c00cee2b nodes=6 ms=0.401
XMP bytes=212 hr=c00cee2b nodes=6 ms=0.253
```

按 [wic.md](wic.md) 的办法，用当前源码重编 windowscodecs 和 xmllite。
[据原图变异的测试](../../tools/nt-answers/wicfuzz.c)用 `wicfuzz.exe 60000 jpeg 50001`，
再把 jpeg 换成 png、gif、tiff、bmp。两种位数各跑 50001～110000，合计 600000 份。
每次先检查未改的原图，坏图允许拒绝。十次退出码都是 0，两种位数的五份日志分别用 cmp 比过，一样。

```text
png seed frames=1 items=1 text=1 xmp=0
png done=60000 frames=8530 items=4727
gif seed frames=2 items=38 text=0 xmp=0
gif done=60000 frames=18162 items=357799
tiff seed frames=1 items=13 text=0 xmp=0
tiff done=60000 frames=11281 items=37225
jpeg seed frames=1 items=16 text=0 xmp=2
jpeg done=60000 frames=20218 items=171526
bmp seed frames=1 items=0 text=0 xmp=0
bmp done=60000 frames=15943 items=0
```

另用 wic.py 的计分法复核，第一卷 64、32 位各 348、349 行。预留构建目录里的旧 WIC 第二卷各 253 行，
从当前源码重编后各 303 行。第二卷无参数退出 1，短缓冲区的 14 项计入 bad，真机也有相同的汇总行。
单跑 `wic2.exe meta` 两种位数都退出 0。

```text
Wic2/matrix	tested=159 bad=14 skipped=4
Wic2/meta_XMP	0 n=2 [http://ns.adobe.com/xap/1.0/] CreatorTool=31/Brush [http://ns.adobe.com/xap/1.0/] Label=31/Blue & Red
Wic2/container_xmp	0 same=1 n=1
```
