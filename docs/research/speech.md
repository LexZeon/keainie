# 朗读：`SpeechSynthesizer` 和 SAPI 用这台 Mac 的嗓子（2027-01-02，v5-138）

**一句话**：Windows 程序要「念出来」有两套接口，以前一套答成功却给空的（PDF4QT 一开就崩），一套只有架子。现在两套都照真 Windows 写了，
嗓子用 Mac 自己的，**不另装东西、成品不带一把嗓子**。浏览器类软件（Electron）网页里的朗读也跟着能用：看得到 50 把嗓子，念得了中文。

## 怎么接的

```
程序 → windows.media.speech（新） ┐
程序 → sapi → msttsengine（老）   ┴→ 底座（NtPowerInformation 里自己的一个号）→ AVSpeechSynthesis → 声音和标记
```

- 声音用 Apple 公开的 `AVSpeechSynthesizer.write`：**只进内存，不出声**。要从喇叭出来时，由 SAPI 照平常的路放，和别的声音一样归程序管。
- 挑嗓子：只摆说得出男女的，逗乐的（铃铛、机器人那些）不摆；用户自己录的嗓子不去要授权，也不列。头一把是 Mac 自己给那门语言挑的。
- 名字写 Mac 的，厂商不写 Microsoft。
- 词、句子的位置：词用 Mac 报的；**句子自己分**（公开的 `CFStringTokenizer`），因为 Mac 说的「一句」会被停顿、重读拆开，老嗓子干脆不报。

## 对真 Windows

| 题 | 段 | 行 | 对上 |
|---|---|---|---|
| [speech.cpp](../../tools/nt-answers/twenty/speech.cpp) | 新接口四段＋SAPI 一段 | 116 | 116 |
| [sapi5.cpp](../../tools/nt-answers/twenty/sapi5.cpp) | 说给谁听、脚本、设备 | 87 | 87 |
| 同上 | 登记、挑嗓子 | 69 | 47：那台真机只有英文嗓子，登记里还有它自己的文件路径 |
| 同上 | 老标签 | 195 | 178：差的是引擎怎么拆词 |
| [sayodd.cpp](../../tools/nt-answers/twenty/sayodd.cpp) | 写坏的标签、半路丢掉 | 见题单 | 差的是拆词和 Mac 起步慢 |

两种位数一样。Wine 自带的朗读测试也过（带假声卡时 378＋62 条，只差「没叫过 COM 却已经在套间里」那两条，是借来的声音库自己起的头）。

问出来的几条，没问以前都猜错了：

| 问什么 | 真机 |
|---|---|
| 老标签没闭合、错位嵌套 | 照念，不算错 |
| 缺该有的属性、`<` 后面是空格 | `80045042` |
| 像 SSML 但不合 | 改按老标签念；说明只要 SSML 才答 `80045003` |
| 念一段空的 | 照样有「开始、结束」两个事件，流号加一 |
| 丢掉没念的、不给新的 | 成功，状态全归零，流号从头 |
| 暂停时交一段 | 「开始」和头一句照发，从头一个词起停住 |

## 不出声的声卡

念到喇叭那条路在测试台子上一直没跑过，因为测试不许出声。[`tools/silentsound`](../../tools/silentsound) 是一块**假声卡**：链进 Wine 的声音驱动，
替掉它要叫的系统函数，程序看见一个喇叭，声音照时间收走、丢掉。不开、不问、不列这台 Mac 的任何设备。只在测试的运行时里用，成品里没有。
它头一次跑就照出三处：默认设备的号写错了地方、「跳几句」没做、跳过以后的事件时刻不对。

## 没做的

- 语速最慢只到真机的约三分之二（Mac 的朗读自己封顶）；老嗓子（Eloquence、Fred）不报书签。
- `<pron>` 只核对音标，念的是中间的字。
- 新接口的字幕轨（`TimedMetadataTracks`）、`ISpeechDataKey`、`SpCustomStream`、压缩的声音格式。
- 语音识别整类没有。

出处：Apple AVFAudio 文档，Microsoft Learn 的 SAPI 5.4 和 `Windows.Media.SpeechSynthesis`，W3C SSML 1.1。
