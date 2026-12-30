# 连着快打字丢字母（Luanti）

现象：Luanti 5.18.1 的输入框里用台子连着打 `scan`，两回都成了 `san`；隔 0.7 秒打一个不丢。问题是谁丢的：底座、台子，还是游戏。

**底座和台子都没丢**，没有改代码。

| 送法 | 收法 | 结果 |
|---|---|---|
| SendInput，80 个字，一毫秒一个、一口气、按住三毫秒 | [fasttype.c](../../tools/nt-answers/fasttype.c)，照 SDL2 每帧取空消息，一帧 0、16、100 毫秒，收不收原始输入都试 | WM_KEYDOWN、WM_CHAR、WM_KEYUP、WM_INPUT 各 80，次序对。真 Windows Server 2025 和底座两种位数 8 行全一样 |
| 台子的 `text` | 同一道题 | 三十几个、四十个，一个不少 |
| 台子的 `text` | 真的 SDL2 2.32.10，数 SDL_KEYDOWN、SDL_TEXTINPUT | 一个不少 |
| 台子的 `text` | 同上，每收到一个字就 SDL_StopTextInput、SDL_StartTextInput | 键一个不少，字隔一个丢一个：`scanscan thequick` 剩 `sasathuk` |

最后一行就是丢法。SDL2 的 SDL_StopTextInput 会关掉 SDL_TEXTINPUT，关的时候把已经排着的一起扔掉
（SDL 2.32.10 的 `SDL_video.c`、`SDL_events.c`）。Luanti 5.18.1 每处理一个事件就看一眼焦点，焦点不在输入框里就停（`CIrrDeviceSDL.cpp`
的 `resetReceiveTextInputEvents`）。打进第一个字以后界面要是重搭一遍，焦点空一下，排着的第二个字就没了；隔得久的那时还没到，所以不丢。

没核实的：本机没有留着 Luanti，「第一个字引起界面重搭」是照源码和现象推的，没有在游戏里跟过。照这个推法，真 Windows 上同一帧里打进两个字也会丢；人手一般没有这么快。

台子不改：五毫秒一个字比人快，正好照得出这类毛病。拿它试软件、要打一整段字时，每个字中间加 `wait 50`。
