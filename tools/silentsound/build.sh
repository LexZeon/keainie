#!/bin/bash
# SPDX-License-Identifier: MIT
# 编一块不出声的声卡：build.sh <Wine 的编译夹> <放哪个 .so>。拿它换掉测试用的那份运行时里的
# lib/wine/x86_64-unix/winecoreaudio.so，程序就看见一个喇叭，放的声音照时间收走、丢掉。
# 跑的时候带 KEAINIE_SILENT_MICROPHONE=1 还有一个什么都听不见的麦克风（不碰 Mac 真的，也不弹授权框）。测放声音的路、又不许出声时用。
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
objects=$1/dlls/winecoreaudio.drv
clang -arch x86_64 -O1 -Wall -Werror -Wno-unused-parameter -Wno-deprecated-declarations \
  -dynamiclib -install_name @rpath/winecoreaudio.so -Wl,-rpath,@loader_path/ -o "$2" \
  "$here/silent.c" "$objects/coreaudio.o" "$objects/coremidi.o" "$1/dlls/ntdll/ntdll.so" \
  -framework CoreFoundation -framework CoreAudio -framework AudioUnit -framework AudioToolbox -framework CoreMIDI \
  -framework AppKit
