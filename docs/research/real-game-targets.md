# 新底座的第一个真游戏靶子：候选（2026-12-14 查的）

自己写的小游戏题已经全对，下一关要一个真的开源游戏。只读了官方页面、GitHub 的发布信息和源码，没有下载、安装或运行任何东西；
所有「默认」都是从源码和构建配置读出来的，没有实机跑过。挑哪个、下载哪个等用户点头（NEEDS_YOU.md）。

## SDL 在 Windows 上默认用什么画（候选里有 5 个靠 SDL）

- SDL3：D3D11 → D3D12 → D3D9 → OpenGL → …（[SDL 3.2.0 `SDL_render.c` 的 `render_drivers[]`](https://github.com/libsdl-org/SDL/blob/release-3.2.0/src/render/SDL_render.c#L109-L147)）。
- SDL2：D3D9 → D3D11 → D3D12 → …（[2.32.10](https://github.com/libsdl-org/SDL/blob/release-2.32.10/src/render/SDL_render.c#L100-L108)）。环境变量
  `SDL_RENDER_DRIVER=direct3d11` 能切到 D3D11（[wiki](https://wiki.libsdl.org/SDL2/SDL_HINT_RENDER_DRIVER)），除非程序用 `SDL_HINT_OVERRIDE`。
- 软件渲染在 Windows 上经 GDI 的 BitBlt 上屏（[SDL3 `SDL_video.c`](https://github.com/libsdl-org/SDL/blob/release-3.2.0/src/video/SDL_video.c#L3388-L3427)）。
- 声音默认 WASAPI，其次 DirectSound；`SDL_AUDIODRIVER`（SDL2）、`SDL_AUDIO_DRIVER`（SDL3）设成 `dummy` 可以先不接声音。

## 候选

| 候选 | 图形 | 许可证 | Windows 包 | 联网、账号、DRM | 声音 / 手柄 |
|---|---|---|---|---|---|
| 甲 Crisp Game Lib Portable SDL3 版 v4.0：一个 exe 里 266 个街机小游戏 | 默认软件渲染（GDI），`-a` 走 SDL3 默认即 D3D11 | 代码 MIT | x86_64 zip 2.1 MB，静态链接 SDL3 的单个 exe | 都不要 | SDL3 音频（`-ns` 关）/ SDL3 手柄 |
| 乙 DOOM Retro v6.3 + Freedoom 0.13.0 | SDL2，64 位默认 D3D11（`SDL_HINT_OVERRIDE` 写死） | 引擎 GPL-3.0，Freedoom BSD-3 | win64 zip 4.2 MB + Freedoom 24.1 MB | 不要账号；每次启动用 WinHTTP 访问 api.github.com 查新版，连不上跳过 | SDL2_mixer、winmm MIDI（`-nosound`、`-nomusic`）/ SDL2 手柄 |
| 丙 Brogue CE v1.16：回合制地牢 | SDL2 默认 D3D9，环境变量切 D3D11，`--no-gpu` 走 GDI | 代码 AGPL-3.0，图块 CC BY-SA 4.0 | x86_64 zip 1.8 MB | 都不要 | 没有声音，没看到手柄 |
| 丁 Chocolate Doom 3.1.1（或 Crispy Doom 7.2）+ Freedoom | SDL2 默认 D3D9 | GPL-2.0 | win64 zip 9.8 MB | 单人不联网 | SDL2_mixer、winmm MIDI |
| 戊 SuperTux v0.7.0.1 | SDL2 默认 D3D9，`--renderer opengl` | GPL-3.0，素材多为 CC-BY-SA | win64 zip 317 MB | 联网默认关 | OpenAL / SDL2 手柄 |
| 己 OpenTTD 15.3 | 默认 OpenGL，其次 GDI（`-v win32`），没有 D3D | GPL-2.0，OpenGFX GPL-2.0 | win64 zip 10.7 MiB | 第一次运行提示下载基础图形（可手动放） | XAudio2、DirectMusic |
| 庚 Taisei v1.4.6 | 按构建逻辑默认 OpenGL 3.3（没核实） | 代码 MIT，素材 CC-BY 4.0 | win64 zip 213 MB | 都不要 | SDL3 |

## 出处

- 甲：仓库 https://github.com/joyrider3774/crisp-game-lib-portable-sdl ，发布 https://github.com/joyrider3774/crisp-game-lib-portable-sdl/releases/tag/v4.0 ；
  选渲染器在 `src/cglpSDL3/cglpSDL3.c`（不加 `-a` 是 `SDL_SOFTWARE_RENDERER`），静态链接见 `src/cglpSDL3/CMakeLists.txt`；
  参数 `-g <名字>` 直接进某个游戏、`-ms` 每个游戏截图、`-ns` 关声音。原作 https://github.com/abagames/crisp-game-lib-portable （MIT）。
- 乙：https://github.com/bradharding/doomretro ，发布 https://github.com/bradharding/doomretro/releases/tag/v6.3 ；
  默认 D3D11 见 [m_config.h](https://github.com/bradharding/doomretro/blob/v6.3/src/m_config.h#L988-L1001)、
  [i_video.c L1706](https://github.com/bradharding/doomretro/blob/v6.3/src/i_video.c#L1706)；查新版见
  [d_main.c](https://github.com/bradharding/doomretro/blob/v6.3/src/d_main.c#L2480-L2482)。Freedoom：https://github.com/freedoom/freedoom/releases/tag/v0.13.0 。
- 丙：https://github.com/tmewett/BrogueCE ，发布 https://github.com/tmewett/BrogueCE/releases/tag/v1.16 ；
  选渲染器 [tiles.c L626](https://github.com/tmewett/BrogueCE/blob/v1.16/src/platform/tiles.c#L626)，参数见 `src/platform/main.c`（`--no-gpu`、`-s`、`-vn`）。
- 丁：https://github.com/chocolate-doom/chocolate-doom/releases/tag/chocolate-doom-3.1.1 ，选渲染器
  [i_video.c](https://github.com/chocolate-doom/chocolate-doom/blob/chocolate-doom-3.1.1/src/i_video.c#L1269-L1314)。
- 戊：https://github.com/SuperTux/supertux/releases/tag/v0.7.0.1 。己：https://www.openttd.org/downloads/openttd-releases/latest 。
  庚：https://github.com/taisei-project/taisei/releases/tag/v1.4.6 。

## 建议

先甲：最小、最干净，GDI 和 D3D11 两条路在同一个程序里，能自动截图和真 Windows 比。再乙：默认就是 D3D11 的像样的真游戏，
碰的 Win32 杂项多一些（注册表、文件对话框、分层窗口、WinHTTP），先用 `-iwad freedoom2.wad -nomusic` 收窄。丙适合做每轮都跑的回归。

## 没核实的

各个 zip 里具体有哪些文件；DOOM Retro 用 `-iwad` 能不能完全不弹对话框；OpenTTD 的手柄；SuperTux、Taisei 声音和手柄的底层接口。
