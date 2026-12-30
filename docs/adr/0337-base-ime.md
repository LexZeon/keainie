# 0337 底座把 Mac 输入法的组字交给焦点窗口

- 状态：试做
- 日期：2026-12-27
- 记录：[输入法实测](../research/ime.md#底座输入法)、[两倍屏](../research/hidpi.md)、[Mac 键盘](../research/macfeel.md)

## 依据

Apple 的「NSTextInputClient」「NSTextInputContext」「Text Input Source Services」规定标记文字、选区、上字和屏幕矩形。
微软的「Input Method Manager」「WM_IME_SETCONTEXT」「WM_IME_COMPOSITION」「WM_IME_CHAR」「ImmGetCompositionStringW」
规定程序怎么取组字、选择自己画还是交给默认过程。「ITextStoreACP」「ITextStoreACPSink::OnLockGranted」
「ITfContextOwnerCompositionSink」规定文本库怎么让输入服务读写、怎么知道哪一段还在组字。
输入上下文的归属沿用真 Windows 的 `Window/as_imc`。Wine 的调用号和内存布局只用来接它的 PE 端。

## 决定

1. 普通窗口和标准编辑框共用一个藏着的 NSTextView。自绘窗口只取位置，不读正文。
   标准编辑框的听写需要改写特定范围时仍核对原文，再发 EM_REPLACESEL。控制台保留自己的客户。
2. 主线程只交出窗口号、输入上下文、键和 UTF-16 文字。输入线程排 VK_PROCESSKEY，
   取走且钩子放行后，窗口线程再核对归属，取下一条消息时处理文字。换焦点时清旧窗口的组字和待送的字。
   不能拿着队列、窗口表或上下文表的锁调窗口过程或文本库。
3. Rust 记组字状态，按 Wine 的 COMPOSITIONSTRING 接 ImeToAsciiEx。0340 让 imm32 接活动窗口、
   开关、取消、完成和候选位置。程序没吃掉的消息交还借来的默认过程和输入法窗口处理，底座不另发 WM_CHAR。
4. 实测只建好 TSF 文档还收不到字。0341 在焦点文档的顶层上下文请求同步写锁，视图窗口要相符。
   第一次替换选区，以后只换标记范围。文本库写入成功就不再走 IMM 消息，防止插两遍。
   这是两份 PE 之间的私有约定，不给 Windows 程序加接口，也不按程序名开关。
5. 位置存在窗口自己的单位里。候选位置或文本库给的矩形优先，接着是组字位置，最后用系统插入符。
   送到 AppKit 前换成屏幕上的点，台子读同一处。位置来源和退路的先后是本项目的选择。

## 第二轮（0343～0349，2026-12-27）

微软「ITextStoreACP::RequestLock」「ITextStoreACPSink::OnLockGranted」允许稍后授权。第 4 条改为请求可延后的写锁。
焦点文档顶层上下文自己保管每次输入的副本。等锁时也算接手，不能再让 IMM 插一次。拿到写锁才依次写。
窗口失焦、文档切走或弹栈都撤掉排队的字。已写进去的标记需要撤回时，在仍连接的原文本库里核对原范围和内容，再还原选区。

Apple「NSMarkedClauseSegmentAttributeName」「NSUnderlineStyleAttributeName」给出分段和线型。
本项目把有分段的单线映到已转换，粗线映到目标段，无转换信息保留生串。两段同样的线仍可分开。
微软「Composition String」「TF_DISPLAYATTRIBUTE」两边用同一份 UTF-16 边界。文本库通过
`GUID_PROP_ATTRIBUTE` 枚举范围，在组字回调和只读的 `OnEndEdit` 通知里都可取。

微软「ITextStoreACPSink::OnLayoutChange」「GetTextExt」允许布局暂时不可用。程序在第一键前通知布局时就申请锁取位置。
第 5 条把文本库和 IMM 位置分开存，
失效时依次退回程序的候选位置、组字位置、插入符、客户区左下角。Apple「firstRectForCharacterRange:actualRange:」要矩形，横竖两条边都保留。

## 边界

台子只从输入客户的方法实现开始测。没验证真机选词、听写、换屏和真实程序的文档切换。
已断开的文本库不能再写，原应用怎样清掉临时文字还要对答。见[第二轮实测](../research/ime.md#底座输入法第二轮)。
