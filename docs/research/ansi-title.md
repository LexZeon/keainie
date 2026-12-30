# 建窗时标题末尾只有半个字（B139⑰）

[langtype.c](../../tools/nt-answers/langtype.c) 的 tail_create 把 `caf` 和一个双字节字的头一个字节交给
CreateWindowExA，在 W 版窗口过程的 WM_NCCREATE 里读标题。tail_Edit、tail_Static、tail_Button
另问控件建好后的文字、宽字符长度和字节长度。真 Windows 2025 答的标题里还有第四个字。
当时系统代码页是 1252，只给进程换了清单。[答案表](../../tools/nt-answers/langtype/answers.tsv)
里最后一个字按同一台机器上 MultiByteToWideChar 的答案填，不能据此断言四种本地系统都显示这个字。

## 改前

在 8fdb05814 的底座上，用同一份程序比较建窗和建好以后改字。日文的编辑框少一个字，窄版长度少两个字节。

~~~text
ja-JP/tail_convert	5 0063 0061 0066 30fb
ja-JP/tail_create	1 0063 0061 0066
ja-JP/tail_Edit	3 0063 0061 0066
ja-JP/tail_Edit_len	3 3
ja-JP/tail_Edit_set	4 0063 0061 0066 30fb
~~~

借来的 user32 在建窗时先把名字换成 UNICODE_STRING。原来的 RtlCreateUnicodeStringFromAsciiz
按不含结尾零的字节数换，双字节页上落单的首字节走单字节表，得到零，后面按字符串读就少一字。
[补丁 0525](../../base/wine-patches/0525-user32-ansi-title.patch) 只改 A 版普通标题。
照 tail_convert 用 MultiByteToWideChar(CP_ACP, 0, …, -1, …) 连同末尾的零换。
先问需要几格，含零的字节数能放进 16 位才申请，第二次返回格数不符就释放并退出。
资源号、空指针、W 版和 WM_CHAR 都走原路。没有改 ntdll 的通用转换。

## 单屏无头复测

用 night-tools/dll.sh 重编 user32，两个位数分别用 MinGW-w64 的 -O1 -static 编题。
改前、改后各用一个新家，每次只跑一个进程，KEAINIE_BASE_LANG 逐一指定语言。
按题名和完整输出对照，分母含题头说明的推定行。表中分数是每种语言、每个位数单算。

| 代码页或语言 | 改前 | 改后 | 改后 tail_* |
|---|---:|---:|---:|
| 936、950、932、949 | 156/170 | 163/170 | 22/22 |
| 法、俄、希腊、波兰、土耳其、泰、阿拉伯、希伯来、越南 | 170/170 | 170/170 | 22/22 |

两种位数改后输出相同。4,420 行里只有 56 行变化，都是四种双字节页的建窗、三个控件和三组长度。
[小题清单](../../tools/nt-answers/small.txt)提高原来五组的下限，另补 32 位繁中、日文和韩文。
四种代码页各差的七行仍是 own_A 的 sendW、postW_loopA、postW_loopW、postA_loopA、ime
和 own_W 的 sendA、postA_loopA。这些是消息转换，不能从建窗结果推定投递和实按用同一条规则。

~~~text
ja-JP/tail_create	1 0063 0061 0066 30fb
ja-JP/tail_Edit	4 0063 0061 0066 30fb
ja-JP/tail_Edit_len	4 5
ja-JP/tail_Edit_set	4 0063 0061 0066 30fb
~~~

另跑 ansiold（含资源号）、ansitext、ansimap、ansinote、ansidlg、ansiproc。
64 位分别对上 295、364、264、216、13、310 行，32 位分别 295、363、260、216、13、298，均达到清单下限。

## 补问本地代码页

新增 `--titles` 只用当前代码页，先问原来的 22 行，再把两个字逐字节截成 0 到 4 字节。
convert 是转换所需的格数（含零）和字，create 是建窗是否成功和 WM_NCCREATE 读到的字。
两种位数各 20 组都建成，字与同次转换一致。繁中第二个字节也是 a4，凑齐一对时没有被误当成落单的首字节。

~~~text
zh-TW/prefix_0	 空 convert=1 空 create=1 空
zh-TW/prefix_1	 a4 convert=2 003f create=1 003f
zh-TW/prefix_2	 a4a4 convert=2 4e2d create=1 4e2d
zh-TW/prefix_3	 a4a4c5 convert=3 4e2d 003f create=1 4e2d 003f
zh-TW/prefix_4	 a4a4c5e9 convert=3 4e2d 9ad4 create=1 4e2d 9ad4
~~~

[真机命令和待核对项](questions-for-windows.md#self-a-016b139)。未验超长标题、进程和系统代码页不同的情形、实屏和跨进程。
沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。
