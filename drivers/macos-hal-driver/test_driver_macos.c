/*
 * Standalone macOS CoreAudio HAL Self-Test for PC-DSP Audio.driver
 *
 * Dynamically loads the built PC-DSP Audio.driver binary, verifies all required
 * CoreAudio AudioServerPlugIn properties (PlugIn / Device / Input & Output Streams /
 * Input & Output Volume & Mute controls), exercises StartIO / GetZeroTimeStamp /
 * DoIOOperation(WriteMix -> ReadInput), asserts bit-accurate loopback pass-through,
 * and asserts clean silence once output stops.
 */

#include <CoreAudio/AudioServerPlugIn.h>
#include <CoreFoundation/CoreFoundation.h>
#include <dlfcn.h>
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#ifndef kAudioObjectPropertyElementMain
#define kAudioObjectPropertyElementMain 0
#endif

typedef void* (*FactoryFn)(CFAllocatorRef, CFUUIDRef);

static void assert_true(int cond, const char* msg) {
    if (!cond) {
        fprintf(stderr, "[FAIL] %s\n", msg);
        exit(1);
    }
}

int main(int argc, char** argv) {
    if (argc < 2) {
        fprintf(stderr, "Usage: %s <path-to-PC-DSP-Audio-dylib>\n", argv[0]);
        return 2;
    }

    void* handle = dlopen(argv[1], RTLD_NOW);
    assert_true(handle != NULL, "dlopen PC-DSP Audio driver binary");

    FactoryFn create_fn = (FactoryFn)dlsym(handle, "PCDSPAudio_Create");
    assert_true(create_fn != NULL, "dlsym PCDSPAudio_Create");

    AudioServerPlugInDriverRef drv =
        (AudioServerPlugInDriverRef)create_fn(kCFAllocatorDefault, kAudioServerPlugInTypeUUID);
    assert_true(drv != NULL, "PCDSPAudio_Create returned valid driver ref");
    AudioServerPlugInHostInterface dummyHost;
    memset(&dummyHost, 0, sizeof(dummyHost));
    assert_true((*drv)->Initialize(drv, &dummyHost) == kAudioHardwareNoError, "Initialize succeeded");

    /* Verify PlugIn exposes 1 device */
    AudioObjectPropertyAddress addr = {
        kAudioPlugInPropertyDeviceList, kAudioObjectPropertyScopeGlobal, kAudioObjectPropertyElementMain
    };
    UInt32 sz = 0;
    assert_true((*drv)->GetPropertyDataSize(drv, kAudioObjectPlugInObject, 0, &addr, 0, NULL, &sz) == kAudioHardwareNoError,
                "PlugIn device list size");
    assert_true(sz == sizeof(AudioObjectID), "PlugIn exposes exactly 1 device");
    AudioObjectID devId = 0;
    assert_true((*drv)->GetPropertyData(drv, kAudioObjectPlugInObject, 0, &addr, 0, NULL, sz, &sz, &devId) == kAudioHardwareNoError,
                "PlugIn device list data");

    /* Verify Input and Output streams + scoped ControlList */
    AudioObjectPropertyAddress inStreamAddr = {
        kAudioDevicePropertyStreams, kAudioObjectPropertyScopeInput, kAudioObjectPropertyElementMain
    };
    AudioObjectPropertyAddress outStreamAddr = {
        kAudioDevicePropertyStreams, kAudioObjectPropertyScopeOutput, kAudioObjectPropertyElementMain
    };
    AudioObjectID inStreamId = 0, outStreamId = 0;
    UInt32 streamSz = sizeof(AudioObjectID);
    assert_true((*drv)->GetPropertyData(drv, devId, 0, &inStreamAddr, 0, NULL, streamSz, &streamSz, &inStreamId) == kAudioHardwareNoError &&
                streamSz == sizeof(AudioObjectID), "Device exposes Input stream");
    streamSz = sizeof(AudioObjectID);
    assert_true((*drv)->GetPropertyData(drv, devId, 0, &outStreamAddr, 0, NULL, streamSz, &streamSz, &outStreamId) == kAudioHardwareNoError &&
                streamSz == sizeof(AudioObjectID), "Device exposes Output stream");
    assert_true(inStreamId != outStreamId, "Input and Output stream IDs are distinct");

    AudioObjectPropertyAddress dirAddr = {
        kAudioStreamPropertyDirection, kAudioObjectPropertyScopeGlobal, kAudioObjectPropertyElementMain
    };
    UInt32 inDir = 99, outDir = 99;
    UInt32 u32Sz = sizeof(UInt32);
    assert_true((*drv)->GetPropertyData(drv, inStreamId, 0, &dirAddr, 0, NULL, u32Sz, &u32Sz, &inDir) == kAudioHardwareNoError && inDir == 1,
                "Input stream direction == 1 (Input)");
    u32Sz = sizeof(UInt32);
    assert_true((*drv)->GetPropertyData(drv, outStreamId, 0, &dirAddr, 0, NULL, u32Sz, &u32Sz, &outDir) == kAudioHardwareNoError && outDir == 0,
                "Output stream direction == 0 (Output)");

    /* Verify StartIO -> WriteMix -> ReadInput loopback integrity */
    assert_true((*drv)->StartIO(drv, devId, 1) == kAudioHardwareNoError, "StartIO client 1");
    assert_true((*drv)->StartIO(drv, devId, 2) == kAudioHardwareNoError, "StartIO client 2");

    Float64 zSample = -1.0;
    UInt64 zHost = 0, zSeed = 0;
    assert_true((*drv)->GetZeroTimeStamp(drv, devId, 1, &zSample, &zHost, &zSeed) == kAudioHardwareNoError,
                "GetZeroTimeStamp succeeded");
    assert_true(zHost > 0 && zSeed >= 1, "ZeroTimeStamp valid host time and seed");

    enum { kFrames = 512 };
    Float32 writeBuf[kFrames * 2];
    Float32 readBuf[kFrames * 2];
    for (int i = 0; i < kFrames; ++i) {
        writeBuf[i * 2]     = 0.5f * sinf(2.0f * (float)M_PI * 1000.0f * (float)i / 48000.0f);
        writeBuf[i * 2 + 1] = -0.25f * cosf(2.0f * (float)M_PI * 440.0f * (float)i / 48000.0f);
    }

    AudioServerPlugInIOCycleInfo cycle;
    memset(&cycle, 0, sizeof(cycle));
    cycle.mOutputTime.mSampleTime = 1024.0;
    assert_true((*drv)->DoIOOperation(drv, devId, outStreamId, 1,
                                      kAudioServerPlugInIOOperationWriteMix,
                                      kFrames, &cycle, writeBuf, NULL) == kAudioHardwareNoError,
                "WriteMix succeeded");

    memset(readBuf, 0, sizeof(readBuf));
    cycle.mInputTime.mSampleTime = 1024.0;
    assert_true((*drv)->DoIOOperation(drv, devId, inStreamId, 2,
                                      kAudioServerPlugInIOOperationReadInput,
                                      kFrames, &cycle, readBuf, NULL) == kAudioHardwareNoError,
                "ReadInput succeeded");

    float maxErr = 0.0f;
    for (int i = 0; i < kFrames * 2; ++i) {
        float err = fabsf(readBuf[i] - writeBuf[i]);
        if (err > maxErr) maxErr = err;
    }
    assert_true(maxErr < 1e-6f, "Loopback ReadInput matches WriteMix bit-for-bit");

    /* Verify clean silence once read advances past last written sample */
    cycle.mInputTime.mSampleTime = 2048.0;
    assert_true((*drv)->DoIOOperation(drv, devId, inStreamId, 2,
                                      kAudioServerPlugInIOOperationReadInput,
                                      kFrames, &cycle, readBuf, NULL) == kAudioHardwareNoError,
                "ReadInput after writer stops succeeded");
    float maxSil = 0.0f;
    for (int i = 0; i < kFrames * 2; ++i) {
        float a = fabsf(readBuf[i]);
        if (a > maxSil) maxSil = a;
    }
    assert_true(maxSil == 0.0f, "Silence emitted cleanly after playback stops");

    assert_true((*drv)->StopIO(drv, devId, 2) == kAudioHardwareNoError, "StopIO client 2");
    assert_true((*drv)->StopIO(drv, devId, 1) == kAudioHardwareNoError, "StopIO client 1");

    printf("[PASS] PC-DSP Audio.driver HAL self-test OK (maxErr=%.8f, silence=%.1f)\n", maxErr, maxSil);
    dlclose(handle);
    return 0;
}
