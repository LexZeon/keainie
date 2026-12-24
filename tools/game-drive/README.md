# 开一局真游戏、操控它、说它流不流畅

拿真游戏量帧率、停顿时用的一套：照用户的路子从环境里启动，自己过菜单、进关卡，发真的键盘鼠标，记下时刻，算每一段的帧率，收局还原。
这里不认游戏名，都是参数；照抄的例子是 [tools/milestones/M7b.sh](../milestones/M7b.sh)。

**会开窗口、动真的光标、占满显卡**：没人在用电脑时才跑。键鼠 8 秒内动过就不发，发到一半有人碰键鼠马上松开、停下，那一段作废。
要停就停你自己起的那个（`kill <进程号>`、Ctrl-C、关终端都行）：按着的键会松开，游戏、Steam 会收掉，环境的设置会还原；连还原都来不及的（机器死了），下一局开以前先还。

## 一局怎么走

```sh
play.sh --process 'Gam[e].exe' --graphics keainie-d3d12 --inside 'python3 -I inside.py "$LOG" 5 90' <局> <环境> 'C:\…\game.exe' &
# 等 <局>/ready 出现
drive.sh <局> raise
drive.sh <局> mix 打1 30          # 混着打 30 秒：跑、转镜头、攻击、跳，中间截五张
drive.sh <局> tell 打1            # 帧率、显卡每帧几毫秒、停了几次
drive.sh <局> stop
```

一局一个文件夹，记录、截图、每一步都在里面。

| 命令 | 做什么 |
|---|---|
| `play.sh` | 开一局、套三道保险（看门狗、卡住的命令、内存）、过菜单、收局还原设置、查 GPU。用户要接着玩就 `drive.sh <局> keep`，不按时间收，记录满了自己清 |
| `drive.sh` | 操控、截图、量：`do` `mix` `turn` `around` `shoot` `raise` `tell` `keep` `stop`。自己开的游戏先 `attach` |
| `ab.sh` | 同一局里几种跑法来回换着量：交完记录的控制文件里的开关，或者换上改过的着色器（换上去的回不到原来那份，两种不能混着比） |
| `saves.sh` | 测以前留一份存档，测完说变了哪几个，账号数字打成「…」 |
| `memory.sh` | 盯着游戏占多少内存，太多就停掉它 |
| `test.sh` | 自测：假游戏、假 Steam、假键鼠，把崩了、叫停、机器死了重来这些路走一遍。改了这里、`M7b.sh`、`queue.sh`、`stall.py` 就跑，约半分钟 |
| `glow.py`、`inside.py` | 菜单里亮的是第几项；现在在关卡里还是在菜单。给 `play.sh` 的 `--ready`、`--inside` 用 |
| `desk.swift`、`act.swift` | 问桌面（最前面是谁、窗口在哪、键鼠多久没动）、发键鼠。`build.sh` 编到 `target/game-drive`，别的脚本自己会编。两个都有 `--dry`，只说要做什么 |

一帧帧的耗时在 [tools/gpu-health](../gpu-health)：`frames.py`（一段的帧率、停顿，先看它）、`submits.py`（每个命令缓冲编多久、显卡空着在等谁）、
`passes.py`（每一趟的显卡时间）、`costs.py`（处理器花在哪种命令上）、`queue.sh`（要显卡的活排队）。

量之前先看截图：画少了东西、停在菜单里的帧率没有意义。有画对的一局时，`GAME_RIGHT=<那局> drive.sh <局> tell` 会比一帧画了多少。
