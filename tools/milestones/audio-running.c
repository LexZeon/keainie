// SPDX-License-Identifier: MIT
// 有没有在放声音：打 1 或 0（M4 验收用）。都是苹果公开的 CoreAudio 接口（<CoreAudio/AudioHardware.h>）：
//   audio-running <pid>  这个进程此刻在不在往输出设备送声音（kAudioHardwarePropertyTranslatePIDToProcessObject、
//                        kAudioProcessPropertyIsRunningOutput，macOS 14 起有）；进程没开过声音打 0
//   audio-running        默认输出设备此刻有没有哪个程序在用（kAudioDevicePropertyDeviceIsRunningSomewhere）
// 编：clang -O2 -o audio-running audio-running.c -framework CoreAudio
#include <CoreAudio/CoreAudio.h>
#include <stdio.h>
#include <stdlib.h>

static int ask(AudioObjectID object, AudioObjectPropertySelector what, UInt32 qualifier_size, const void *qualifier, void *value,
               UInt32 size)
{
    AudioObjectPropertyAddress where = {what, kAudioObjectPropertyScopeGlobal, kAudioObjectPropertyElementMain};
    return AudioObjectGetPropertyData(object, &where, qualifier_size, qualifier, &size, value) == noErr;
}

int main(int argc, char **argv)
{
    UInt32 running = 0;
    if (argc > 1) {
        pid_t pid = (pid_t)strtol(argv[1], NULL, 10);
        AudioObjectID process = kAudioObjectUnknown;
        if (!ask(kAudioObjectSystemObject, kAudioHardwarePropertyTranslatePIDToProcessObject, sizeof pid, &pid, &process,
                 sizeof process) ||
            process == kAudioObjectUnknown) {
            printf("0\n");
            return 0;
        }
        if (!ask(process, kAudioProcessPropertyIsRunningOutput, 0, NULL, &running, sizeof running)) {
            printf("none\n");
            return 2;
        }
    } else {
        AudioDeviceID device = 0;
        if (!ask(kAudioObjectSystemObject, kAudioHardwarePropertyDefaultOutputDevice, 0, NULL, &device, sizeof device) || !device ||
            !ask(device, kAudioDevicePropertyDeviceIsRunningSomewhere, 0, NULL, &running, sizeof running)) {
            printf("none\n");
            return 2;
        }
    }
    printf("%u\n", running ? 1u : 0u);
    return 0;
}
