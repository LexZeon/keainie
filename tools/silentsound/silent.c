/* SPDX-License-Identifier: LGPL-2.1-or-later
 * A sound card that makes no sound.  Linked into Wine's Core Audio driver in place of the system functions the driver
 * calls (the linker takes a function of an object file before one of a framework), it gives the program one speaker of
 * 48000 frames a second, takes what is played at that pace and throws it away.  No device of this Mac is opened, asked
 * for or listed.  See build.sh. */
#include <AudioToolbox/AudioToolbox.h>
#include <AudioUnit/AudioUnit.h>
#include <CoreAudio/CoreAudio.h>
#include <CoreFoundation/CoreFoundation.h>
#include <mach/mach_time.h>
#include <pthread.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

enum { SPEAKER = 77, STREAM = 78, RATE = 48000, FRAMES = 512 };

static OSStatus give(UInt32 *size, void *out, const void *value, UInt32 count)
{
    if (out && *size < count) return kAudioHardwareBadPropertySizeError;
    if (out) memcpy(out, value, count);
    *size = count;
    return noErr;
}

static OSStatus property(AudioObjectID object, const AudioObjectPropertyAddress *a, UInt32 *size, void *out)
{
    int output = a->mScope != kAudioDevicePropertyScopeInput;
    AudioObjectID id = SPEAKER;

    if (object == kAudioObjectSystemObject)
    {
        if (a->mSelector == kAudioHardwarePropertyDefaultInputDevice) id = kAudioObjectUnknown;
        return give(size, out, &id, sizeof(id));    /* the devices, the default one, the one of a name */
    }
    switch (a->mSelector)
    {
    case kAudioObjectPropertyName:
    case kAudioDevicePropertyDeviceUID:
    {
        CFStringRef text = a->mSelector == kAudioObjectPropertyName ? CFSTR("Silent speaker") : CFSTR("keainie-silent");
        return give(size, out, &text, sizeof(text));
    }
    case kAudioDevicePropertyStreamConfiguration:
    {
        AudioBufferList list = { output ? 1 : 0, { { output ? 2 : 0, 0, NULL } } };
        return give(size, out, &list, sizeof(list));
    }
    case kAudioDevicePropertyPreferredChannelLayout:
    {
        AudioChannelLayout layout = { kAudioChannelLayoutTag_Stereo, 0, 0, { { 0 } } };
        return give(size, out, &layout, sizeof(layout));
    }
    case kAudioDevicePropertyNominalSampleRate:
    {
        Float64 rate = RATE;
        return give(size, out, &rate, sizeof(rate));
    }
    case kAudioDevicePropertyStreams:
        id = STREAM;
        return give(size, out, &id, sizeof(id));
    case kAudioDevicePropertyLatency:       /* the same four letters as a stream's */
    {
        UInt32 frames = FRAMES;
        return give(size, out, &frames, sizeof(frames));
    }
    }
    return kAudioHardwareUnknownPropertyError;
}

OSStatus AudioObjectGetPropertyDataSize(AudioObjectID object, const AudioObjectPropertyAddress *address, UInt32 more,
                                        const void *more_data, UInt32 *size)
{
    *size = 0;
    return property(object, address, size, NULL);
}

OSStatus AudioObjectGetPropertyData(AudioObjectID object, const AudioObjectPropertyAddress *address, UInt32 more,
                                    const void *more_data, UInt32 *size, void *data)
{
    return property(object, address, size, data);
}

OSStatus AudioObjectAddPropertyListener(AudioObjectID object, const AudioObjectPropertyAddress *address,
                                        AudioObjectPropertyListenerProc proc, void *user)
{
    return noErr;
}

OSStatus AudioObjectRemovePropertyListener(AudioObjectID object, const AudioObjectPropertyAddress *address,
                                           AudioObjectPropertyListenerProc proc, void *user)
{
    return noErr;
}

struct unit
{
    AURenderCallbackStruct from;
    AudioStreamBasicDescription format;
    Float32 volume;
    volatile int running;
    pthread_t thread;
};

static void *play(void *user)
{
    struct unit *unit = user;
    AudioUnitRenderActionFlags flags;
    AudioTimeStamp time = { 0 };
    mach_timebase_info_data_t base;
    AudioBufferList list;
    uint64_t next = mach_absolute_time();
    void *buffer;
    UInt32 size = FRAMES * (unit->format.mBytesPerFrame ? unit->format.mBytesPerFrame : 8);
    Float64 rate = unit->format.mSampleRate > 0 ? unit->format.mSampleRate : RATE;

    mach_timebase_info(&base);
    buffer = calloc(1, size);
    time.mFlags = kAudioTimeStampSampleTimeValid | kAudioTimeStampHostTimeValid;
    while (unit->running && buffer)
    {
        list.mNumberBuffers = 1;
        list.mBuffers[0].mNumberChannels = unit->format.mChannelsPerFrame;
        list.mBuffers[0].mDataByteSize = size;
        list.mBuffers[0].mData = buffer;
        time.mHostTime = next;
        flags = 0;
        if (unit->from.inputProc) unit->from.inputProc(unit->from.inputProcRefCon, &flags, &time, 0, FRAMES, &list);
        time.mSampleTime += FRAMES;
        next += (uint64_t)(FRAMES / rate * 1e9 * base.denom / base.numer);
        mach_wait_until(next);
    }
    free(buffer);
    return NULL;
}

AudioComponent AudioComponentFindNext(AudioComponent after, const AudioComponentDescription *description)
{
    static int one;
    return after ? NULL : (AudioComponent)&one;
}

OSStatus AudioComponentInstanceNew(AudioComponent component, AudioComponentInstance *instance)
{
    struct unit *unit = calloc(1, sizeof(*unit));

    if (!unit) return kAudio_MemFullError;
    unit->volume = 1;
    *instance = (AudioComponentInstance)unit;
    return noErr;
}

OSStatus AudioOutputUnitStop(AudioUnit instance)
{
    struct unit *unit = (struct unit *)instance;

    if (unit->running)
    {
        unit->running = 0;
        pthread_join(unit->thread, NULL);
    }
    return noErr;
}

OSStatus AudioOutputUnitStart(AudioUnit instance)
{
    struct unit *unit = (struct unit *)instance;

    if (unit->running) return noErr;
    unit->running = 1;
    if (!pthread_create(&unit->thread, NULL, play, unit)) return noErr;
    unit->running = 0;
    return kAudio_MemFullError;
}

OSStatus AudioComponentInstanceDispose(AudioComponentInstance instance)
{
    AudioOutputUnitStop(instance);
    free(instance);
    return noErr;
}

OSStatus AudioUnitInitialize(AudioUnit instance) { return noErr; }
OSStatus AudioUnitUninitialize(AudioUnit instance) { return AudioOutputUnitStop(instance); }

OSStatus AudioUnitSetProperty(AudioUnit instance, AudioUnitPropertyID id, AudioUnitScope scope, AudioUnitElement element,
                              const void *data, UInt32 size)
{
    struct unit *unit = (struct unit *)instance;

    if (id == kAudioUnitProperty_StreamFormat && size >= sizeof(unit->format)) memcpy(&unit->format, data, sizeof(unit->format));
    if (id == kAudioUnitProperty_SetRenderCallback && size >= sizeof(unit->from)) memcpy(&unit->from, data, sizeof(unit->from));
    return noErr;
}

OSStatus AudioUnitGetProperty(AudioUnit instance, AudioUnitPropertyID id, AudioUnitScope scope, AudioUnitElement element,
                              void *data, UInt32 *size)
{
    struct unit *unit = (struct unit *)instance;

    if (id != kAudioUnitProperty_StreamFormat) return kAudioUnitErr_InvalidProperty;
    return give(size, data, &unit->format, sizeof(unit->format));
}

OSStatus AudioUnitSetParameter(AudioUnit instance, AudioUnitParameterID id, AudioUnitScope scope, AudioUnitElement element,
                               AudioUnitParameterValue value, UInt32 offset)
{
    ((struct unit *)instance)->volume = value;
    return noErr;
}

OSStatus AudioUnitGetParameter(AudioUnit instance, AudioUnitParameterID id, AudioUnitScope scope, AudioUnitElement element,
                               AudioUnitParameterValue *value)
{
    *value = ((struct unit *)instance)->volume;
    return noErr;
}

OSStatus AudioUnitRender(AudioUnit instance, AudioUnitRenderActionFlags *flags, const AudioTimeStamp *time, UInt32 bus,
                         UInt32 frames, AudioBufferList *data)
{
    return kAudioUnitErr_NoConnection;      /* there is no microphone */
}

/* the synthesizer for MIDI would play on the real speaker */
OSStatus NewAUGraph(AUGraph *graph) { return kAudio_ParamError; }
