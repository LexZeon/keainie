# 0346 底座换声音设备时保留默认流

- 日期：2026-12-27
- 状态：试做，见 B166 和[日常题 65、66](../research/daily.md)

## 哪些流跟着走

微软 [Automatic Stream Routing](https://learn.microsoft.com/windows/win32/coreaudio/automatic-stream-routing)
从 Windows 10 1607 起给 WASAPI 的入口是把 DEVINTERFACE_AUDIO_RENDER 或 DEVINTERFACE_AUDIO_CAPTURE
的 GUID 字符串交给 ActivateAudioInterfaceAsync。[StreamFlags](https://learn.microsoft.com/windows/win32/coreaudio/audclnt-streamflags-xxx-constants)
里的 AUTOCONVERTPCM 管格式转换。即使两个入口现在选中同一只耳机，也不能据此把点名开的流改成跟随。
[Stream Routing](https://learn.microsoft.com/windows/win32/coreaudio/stream-routing) 也列了 WAVE 和 DirectSound 的默认播放和采集。

0407、0408 把上述入口分开。默认接口、WAVE_MAPPER、DirectSound 的默认和默认通信设备用内部激活标识，
保留原有公开参数检查。共享流初始化时再取一次当前端点。DirectSound 缓存区分默认标识和具体 GUID。
waveOut 和 waveIn 不再从通知回调里关流、重开和重排缓冲。旧编号表只调整已知项，新增设备的完整列表看
IMMDeviceEnumerator。没有重做 WinMM 的设备编号、名称和计数缓存。

[Recovering from an Invalid-Device Error](https://learn.microsoft.com/windows/win32/coreaudio/recovering-from-an-invalid-device-error)
和 [IAudioClient](https://learn.microsoft.com/windows/win32/api/audioclient/nn-audioclient-iaudioclient)
说明端点失效后程序要重开。普通 IMMDevice 激活和独占流留在原端点。端点消失或原 UID 对应的硬件对象已换，
缓冲、起停、时钟等操作答 AUDCLNT_E_DEVICE_INVALIDATED。重新插上不复活旧流。
本轮没有实现 IAudioSessionEvents 的断开原因，也没有单独监听同一硬件的采样率变化。

## 谁做什么

- Apple 的 [AudioObjectAddPropertyListener](https://developer.apple.com/documentation/coreaudio/audioobjectaddpropertylistener)
  和 [TN2091](https://developer.apple.com/library/archive/technotes/tn2091/) 是 Mac 侧依据。
  0405 在音频驱动初始化时监听设备列表、默认输出、默认输入。属性回调只合并唤醒，桥接线程转成 Windows 事件。
  监听和工作线程随进程存活，固定模块防止回调落到已卸载的代码。空闲时没有定时扫描。
- [IMMDeviceEnumerator](https://learn.microsoft.com/windows/win32/api/mmdeviceapi/nn-mmdeviceapi-immdeviceenumerator)、
  [IMMNotificationClient](https://learn.microsoft.com/windows/win32/api/mmdeviceapi/nn-mmdeviceapi-immnotificationclient)
  和[登记规则](https://learn.microsoft.com/windows/win32/api/mmdeviceapi/nf-mmdeviceapi-immdeviceenumerator-registerendpointnotificationcallback)
  要求客户自己保活。0407 在同一线程处理硬件和注册表变化，按方向和 UID 找原来的对象，更新活动列表和状态，再按角色比较含 Wine 设置的有效默认项。
  默认项可以为空。派发时不持设备锁或登记锁，不替客户增减引用。注销摘下登记，等已借走的回调返回。
  快速变更合并到重读时的快照，中间一闪而过的设备可能看不到。
- 0406 一次借一条流，关闭先摘链，等借用结束。停旧单元前先准备好新单元，停机、启动和销毁都不拿流表锁或音频锁。
  保留应用侧环形缓冲、借出的指针、事件、帧计数和播放状态。输入端按新采样率重建转换器，丢掉尚未转换的旧硬件帧。
  没有默认项时先停硬件，保留自动流。列表查询失败或新单元还不能用，间隔 50、150、500、1000 毫秒再查，
  单元仍开不成就让程序重开。这些间隔是底座的工程取舍。
- 依据 [ISimpleAudioVolume](https://learn.microsoft.com/windows/win32/api/audioclient/nn-audioclient-isimpleaudiovolume)
  和 IAudioStreamVolume，0409 去掉向系统设备写音量的路径，在流内对交错 PCM 和 32 位浮点样本应用增益。
  未做 A-law、μ-law 的软件增益。切换不申请麦克风权限。拔耳机后不会替程序决定是否暂停。

## 无声验证

先写 [流测试](../../base/tests/audio-switch.c)，原版两种入口都在切到第二个设备时失败。末轮同一套测试重跑的原始输出节选如下。

```text
失败 2027 s->dev_id == 2 && s->playing && s->held_frames == 17
失败 2156 !check_flow(eRender)
监听合并、借出缓冲、并发切换与开关流各 10000 次通过
新增=4 移除=2 状态=5 默认=12 空默认=3 并发注销通过
32 输入输出通过
监听合并、借出缓冲、并发切换与开关流各 10000 次通过
新增=4 移除=2 状态=5 默认=12 空默认=3 并发注销通过
64 输入输出通过
```

[通知测试](../../base/tests/audio-notify.c) 取补丁中的刷新、派发和注销函数，枚举数据、注册表、锁和客户都用替身。
回调试取两把锁并核对设备表，注销发生在最后一次新增和状态通知之间。还测了第一次绑定失败后恢复、48 kHz 到
44.1 kHz 的输入缓冲尺寸、固定流失效、暂停、通信角色和切换后左右声道的增益。没做实际重采样或硬件 I/O。
普通测试只链接 libSystem，另开 AddressSanitizer 和 UndefinedBehaviorSanitizer 也通过。

从仓库根目录运行。SRC 指向打过补丁的 Wine 源码，GEN 指向生成的 Wine 头文件目录（含 config.h 和 IDL 产物）。
本轮用 Wine 的 IDL 经两种位数的 widl 生成头，独立编译时用空 config.h。两种 PE 各编了 mmdevapi 的
devenum、main、client，winmm 的 waveform 和 dsound 的 dsound、primary、capture 七个目标文件。
Mac 侧编了 x86_64 的 coreaudio.o。五份补丁在借来的源码上顺序应用后 11 个文件逐字相同，全部反向试打成功。

```sh
nice make -j 4 -f base/tests/audio-switch.mk SRC="$src" GEN="$gen"
target-cx/audio-switch 32 bench
target-cx/audio-switch 64 bench
```

沙盒报 `nice: setpriority: Operation not permitted`，没有提高权限，make 自行继续。测试用低地址放 WoW64 指针槽，
链接器报 `ld: warning: -no_pie is deprecated when targeting new OS versions`。没有完整运行时的 ntdll.dll，
没有链接整套 Wine、运行 PE 或跑会读目录外运行时的全仓检查。

## 性能范围

两种入口都在 x86_64 测试进程里，32 走驱动的 WoW64 参数转换。每轮 20000 次开流，计创建到返回，不含关闭。
100 万次取缓冲、提交静音帧和内存渲染，每次 480 帧、48 kHz。用进程用户加系统 CPU 时间除以所代表的
10000 秒音频时长，折合单核占用，不含定时调度、混音器和硬件。改前改后交替五轮取中位数。
cold 是新起无音频测试进程到退出，交替 31 次取中位数。空进程只解析参数，两个标签都没启动 PE。
这些数不能推算真实放音占用或 Windows 程序冷启动。开流多约 0.1 微秒，其余差别在波动范围内。

```text
target-cx/original 32 open=500 ns cpu=0.001447% cold=8.914 ms
target-cx/mock 32 open=596 ns cpu=0.001432% cold=8.708 ms
target-cx/original 64 open=502 ns cpu=0.001459% cold=7.682 ms
target-cx/mock 64 open=596 ns cpu=0.001439% cold=7.577 ms
```

## 复查设备切换

Apple AudioObjectGetPropertyData 通过返回值报告查询是否成功，成功读到 kAudioObjectUnknown 才是没有默认设备。
旧路径把查询失败当成空默认项，或者把暂时读不到声道、名称、UID 的设备当成已拔掉。没有下一次通知时，
默认流可能一直停着，点名开的流也可能提前失效。0440 用内部的 S_FALSE 标出不完整的设备表，
也包括非空默认编号在这批设备里找不到的情形。沿用上面的四次重试，最后一次仍不全才发布能读到的部分。

替身模拟属性读取失败、空默认项、默认编号和设备表不同步、声道查询失败。原版和改后输出节选如下。
改后两种入口都另跑过 AddressSanitizer 和 UndefinedBehaviorSanitizer。没有接触设备或测试真实蓝牙、爆音。

```text
失败 2508 p.result == S_FALSE
失败 2654 !check_snapshot(eRender)
监听合并、借出缓冲、并发切换与开关流各 10000 次通过
32 输入输出通过
64 输入输出通过
```

## 等真 Windows 和真机

1. 两种位数分别比较默认 GUID 异步激活、GetDefaultAudioEndpoint 后 Activate、按 ID 激活。各分不加标志、只加 AUTOCONVERTPCM、事件模式。旧设备仍在、拔掉、全部消失后重接，分别记第一次失败的方法、返回码、时钟和断开原因。独占和通信角色也要分开问。
2. 记三个角色的默认 ID 或空值，以及新增、状态、移除的相对次序。同一 UID 重接是否算新增，快速插拔是否合并，默认暂缺多久才失效，仍待核对。再问 waveIn、waveOut 和 DirectSound 已暂停和未交还的缓冲怎么处理。
3. 真机复测由用户操作。两种位数各开同一组默认流和点名流，保持静音，只送静音帧。先接 USB，再连蓝牙，拔掉当前输出，最后重接。记录通知、帧位置、队列和关闭耗时，确认不重复回调、不挂死、系统音量未变。输入先用替身，真实输入留给用户在已授权的专用环境单独验。用同一台机器和同一套配套模块比较开流、稳态 CPU 与不碰音频的 PE 冷启动。
