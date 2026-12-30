# Windows 动画库第三轮（B191）

依据 [Server 2025 第二卷](../../tools/nt-answers/uianim2/windows-2025.tsv)和[出题程序](../../tools/nt-answers/uianim2.c)。
行号从 1 起，含空行。[第一卷两份答案和前两轮](uianimation.md)另列。没有改题、答案或计时器频率。

## 原来少在哪

按系统 `diff` 左栏计少的行，右栏另计多的行。两种位数原来都对 1389 行。表里包括连带影响，
比如负时长排程失败会使后面的整组采样缺失。回调次序错也算差异。

| 题组 | 真机有、本地缺 | 本地多 | 细分（按缺行） |
|---|---:|---:|---|
| play | 88 | 29 | 圈号和估时 15，交替循环 Conclude 后 14，循环曲线导出 49，正弦导出 8 和浮点末位 2 |
| vector | 19 | 5 | Reset 次序 3，Finish 后两条曲线各 8 段 |
| chain | 24 | 25 | 压缩轨迹 4，优先级询问 2，交接及撤销后 18 帧。另多问了 3 次优先级 |
| limits | 49 | 20 | 负时长 37，高初速 10，关闭管理器 2 |
| 合计 | 180 | 79 | 修后两栏都是 0 |

## 规则和判别点

- **0566**。1360～1375 的线性 −1 可以创建，设初值、问时长是否已知、设初速都报
  `802a0007`。GetDuration 成功写 0，首帧到终点。1410～1449 高初速时，沿用第一卷的速度面积式，
  把加速段缩到零，匀速和减速按 (1−a−b) 与 b 分配。位移 8、初速 16、a=1/4、b=1/2 时，
  匀速 1/4 秒走 4，减速 1/2 秒再走 4。1509、1567 显式 Shutdown 把播放中的板直接从 3 变到 6，
  回调内查询仍报重入。0571 给两种时长加模块单测。
- **0567**。按 [OnLoopIterationChanged](https://learn.microsoft.com/en-us/windows/win32/api/uianimation/nf-uianimation-iuianimationloopiterationchangehandler2-onloopiterationchanged)
  和 28～29、58～73、266～273、466，报开始后从 UINT_MAX 进第 0 圈，整圈终点参与估时和通知；
  跳帧直接报 5→7，分数终点不多报。540～566 在回程中 Conclude 先通知曲线变更，再走完回程和一程正向，终值 10。
- **0568**。按 [GetCurve](https://learn.microsoft.com/en-us/windows/win32/api/uianimation/nf-uianimation-iuianimationvariable2-getcurve)、
  [IDCompositionAnimation](https://learn.microsoft.com/en-us/windows/win32/api/dcompanimation/nn-dcompanimation-idcompositionanimation)
  和 43～47、212～239、416～421、497～524，整段直线从当前位置写到本周期末，至多再写一个完整周期。
  交替的一来一回算一个周期。余下用 AddRepeat，分数由 End 截断，无限循环没有 End。685～727 的速度正弦
  用赫兹和度，0.5 秒相位 120°。令周期为 P，振幅先算 vP/(2π)，相位先乘再除得 2πt/P。
  1 和 1.25 秒分别得到 1.3797549926504842 和 1.379754992650484。1043～1050、1077～1080 向量先全部 Reset。
- **0569**。按 [Finish](https://learn.microsoft.com/en-us/windows/win32/api/uianimation/nf-uianimation-iuianimationstoryboard-finish)
  和 1056～1073、1247～1263。设压缩窗口长 D，要省去 E 秒，经过 t 秒，u=t/D。原时间推进
  t+E·f(u)，前半 f=2u²，后半 f=1−2(1−u)²。压缩从发出请求开始，包括等待。
  chain 2 在 0.25 秒压到 2.25 秒，D=2、E=1.25。原定 1.5 秒起步，实际 1.25 秒已走
  (1+1.25/2−1.25)×4=1.5。两种题共用曲线，导出按八等份写割线，第一分量斜率 3、5、7、9、9、7、5、3。
- **0570**。按 [Scheduling a Storyboard](https://learn.microsoft.com/en-us/windows/win32/uianimation/storyboard-construction)
  和 1108～1111、1174～1178、1241～1245、1308～1329，队列里尚未开始的板也参与比较。
  已有等待覆盖另一块板的剩余时间就不再问它。比较成功后才改排程。
  0.25 秒重复 Update，两个变量的当前板分别为 1 和 3。此刻撤销板 3，尚未交接的段继续原轨迹。
  没有实现任意长的依赖链撤销重排。

## 复测

2026-12-27，在本地沙盒用 `night-tools/dll.sh uianimation` 从头重放，模块源码和候选目录相同。
两种位数的模块单测各从 46 到 56，均为 `56 tests executed (0 marked as todo, 0 as flaky, 0 failures), 0 skipped.`
第一卷 random 两边都是 `seed=27182818 boards=4096 errors=0 retained=0 held=0`。
在仓库根目录，用含新 DLL 的运行时和不存在的工作目录运行：

```sh
bash tools/nt-answers/uianim.sh rt target-cx/anim-check
```

本次另传第三个参数 `target-cx/anim/bin/keainie-base`，用本树初编的底座。脚本在独立临时家里串行运行，退出时清掉家。
第二卷只有 64 位答案，32 位对同一份。第一卷的原始计分不删计时器行，另查 Pre/Post 交替、计数和终值，
其余 2529 行逐字相同。本地都是 7 对，真机分别 3 对、1 对。

```text
x86_64 uianim 2535/2536 extra=9
x86_64 uianim2 1569/1569 extra=0
i686 uianim 2531/2532 extra=13
i686 uianim2 1569/1569 extra=0
```

沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。这些题只用进程内对象。
没连合成设备。压缩的时间变换只改贯穿全板的直线，八等份只在半秒的样本得到验证。
[补题](../../tools/nt-answers/uianimfinish.c)两边各跑 5 组，输出相同且每组 refs=0。
其他截止时间、压缩中途再导出、多段和三次曲线还要[真机核对](questions-for-windows.md#animb191)。
