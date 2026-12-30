# 0341　第一次建 Mac 窗口时订阅改钟和电源变化

2026-12-27，试做。接 [0333](0333-wake-one.md)、[0335](0335-timer-apcs.md)。[日常检查和前后数字](../research/daily.md)。

## 依据

微软《WM_TIMECHANGE》说明系统时间改变时通知顶层窗口。《SetWaitableTimer》说明绝对到期时间跟系统时间一起调整。[broadcast 的真机答案](../../tools/nt-answers/broadcast/windows-2025.tsv)里隐藏顶层收得到，子窗口和只收消息的窗口都没有。《WM_POWERBROADCAST》《PBT_APMPOWERSTATUSCHANGE》《GetSystemPowerStatus》把变化通知和查询分开。

苹果提供 NSSystemClockDidChangeNotification 和 IOPSNotificationCreateRunLoopSource。前者走默认通知中心，后者是运行循环的源。底座此前能读电量，绝对计时器每次检查也能重算，但已经睡下的线程不会因为改钟马上重查。

## 决定

第一次创建 Mac 窗口时在主线程装一次观察者。通知只在串行队列上排工作。装电源源和读第一份快照也排到那里。没有新增轮询或常驻专用线程。主循环保留电源源，观察者与进程同寿命。

- 改钟后通过弱引用找到当前进程，调用 wait::changed 让等待者重看条件，再逐个给本桌面顶层窗口排 WM_TIMECHANGE。窗口线程自行收取，不在系统回调里运行窗口过程。
- 读到第一份内置电池快照只记住。后面只比较供电、充电和百分比，这是底座选的通知粒度。读不到就保留上次记录。比较后放锁，经现有输入队列交 PBT_APMPOWERSTATUSCHANGE，程序再问电源状态。查询失败仍沿用原来的默认答案，避免把读失败误报成接上电源。

## 后果

只开控制台、隐藏窗口或只收消息的窗口而从未建 Mac 窗口的进程没有这两个观察者。安装前的变化不补发。没有为纯时区变化合成改钟。电池估计时间单独改变不发消息，低电量模式开关另算。系统投递、真机通知的次数和时序见 [dailychange.c](../../tools/nt-answers/dailychange.c)，等答案。
