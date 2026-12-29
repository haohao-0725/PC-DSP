/*
 * PC-DSP Audio.driver — Zero-Kext macOS CoreAudio User-Space HAL AudioServerPlugIn
 *
 * Exposes a zero-latency 2-channel stereo virtual loopback audio device ("PC-DSP Audio")
 * supporting 44.1 kHz, 48 kHz, and 96 kHz Float32 PCM with scope-exact Input & Output
 * volume/mute controls so macOS system output routes cleanly into PC-DSP's 64-bit DSP engine.
 *
 * License: MIT
 */

#include <CoreAudio/AudioServerPlugIn.h>
#include <CoreFoundation/CoreFoundation.h>
#include <mach/mach_time.h>
#include <math.h>
#include <pthread.h>
#include <stdatomic.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#ifndef kAudioObjectPropertyElementMain
#define kAudioObjectPropertyElementMain 0
#endif

/* ============================================================================
 * Constants & Object Map
 * ============================================================================ */

#define kPlugIn_BundleID          "com.pcdsp.audio.driver"
#define kDevice_UID               "com.pcdsp.audio.driver.device"
#define kDevice_ModelUID          "com.pcdsp.audio.driver.model"
#define kDevice_Name              "PC-DSP Audio"
#define kDevice_Manufacturer      "PC-DSP"

enum {
    kObjectID_PlugIn             = kAudioObjectPlugInObject,
    kObjectID_Device             = 2,
    kObjectID_Stream_Input       = 3,
    kObjectID_Volume_In_Master   = 4,
    kObjectID_Mute_In_Master     = 5,
    kObjectID_Stream_Output      = 6,
    kObjectID_Volume_Out_Master  = 7,
    kObjectID_Mute_Out_Master    = 8,
};

#define kNumChannels            2U
#define kZeroTimeStampPeriod    16384U
#define kRingBufferFrames       65536U
#define kSafetyOffsetFrames     0U
#define kLatencyFrames          0U
#define kVolumeMinDB            (-64.0f)
#define kVolumeMaxDB            (0.0f)

static const Float64 kSupportedSampleRates[] = { 44100.0, 48000.0, 96000.0 };
#define kNumSupportedSampleRates (sizeof(kSupportedSampleRates) / sizeof(kSupportedSampleRates[0]))

/* ============================================================================
 * Driver State
 * ============================================================================ */

static pthread_mutex_t          gStateMutex         = PTHREAD_MUTEX_INITIALIZER;
static pthread_mutex_t          gIOMutex            = PTHREAD_MUTEX_INITIALIZER;
static AudioServerPlugInHostRef gHost               = NULL;
static _Atomic uint32_t         gRefCount           = 0;
static UInt64                   gIOClientCount      = 0;

static Float64                  gSampleRate         = 48000.0;
static Float64                  gHostTicksPerFrame  = 0.0;
static UInt64                   gAnchorHostTime     = 0;
static UInt64                   gNumberTimeStamps   = 0;
static Float64                  gPreviousTicks      = 0.0;
static UInt64                   gTimeStampSeed      = 1;

static _Atomic float            gOutVolumeScalar    = 1.0f;
static _Atomic uint32_t         gOutMuted           = 0;
static _Atomic float            gInVolumeScalar     = 1.0f;
static _Atomic uint32_t         gInMuted            = 0;

static _Atomic uint64_t         gLastOutputEndSample = 0;
static _Atomic uint32_t         gHasActiveWriter     = 0;

/* Pre-allocated interleaved stereo Float32 loopback ring buffer */
static Float32 gRingBuffer[kRingBufferFrames * kNumChannels];

/* Forward declaration of COM vtable */
static AudioServerPlugInDriverInterface  gDriverInterface;
static AudioServerPlugInDriverInterface* gDriverInterfacePtr = &gDriverInterface;

/* ============================================================================
 * Helpers
 * ============================================================================ */

static void update_clock_ticks_per_frame(Float64 sampleRate) {
    mach_timebase_info_data_t tb;
    mach_timebase_info(&tb);
    gHostTicksPerFrame = ((Float64)tb.denom / (Float64)tb.numer) * (1000000000.0 / sampleRate);
}

static Float32 scalar_to_db(Float32 scalar) {
    if (scalar <= 0.0f) return kVolumeMinDB;
    if (scalar >= 1.0f) return kVolumeMaxDB;
    Float32 shaped = scalar * scalar;
    return kVolumeMinDB + shaped * (kVolumeMaxDB - kVolumeMinDB);
}

static Float32 db_to_scalar(Float32 db) {
    if (db <= kVolumeMinDB) return 0.0f;
    if (db >= kVolumeMaxDB) return 1.0f;
    Float32 norm = (db - kVolumeMinDB) / (kVolumeMaxDB - kVolumeMinDB);
    return sqrtf(norm);
}

static Float32 scalar_to_linear_gain(Float32 scalar) {
    if (scalar <= 0.001f) return 0.0f;
    if (scalar >= 0.999f) return 1.0f;
    Float32 db = scalar_to_db(scalar);
    return powf(10.0f, db / 20.0f);
}

static AudioStreamBasicDescription make_stream_asbd(Float64 sr) {
    AudioStreamBasicDescription asbd;
    memset(&asbd, 0, sizeof(asbd));
    asbd.mSampleRate       = sr;
    asbd.mFormatID         = kAudioFormatLinearPCM;
    asbd.mFormatFlags      = kAudioFormatFlagIsFloat | kAudioFormatFlagsNativeEndian | kAudioFormatFlagIsPacked;
    asbd.mBytesPerPacket   = kNumChannels * sizeof(Float32);
    asbd.mFramesPerPacket  = 1;
    asbd.mBytesPerFrame    = kNumChannels * sizeof(Float32);
    asbd.mChannelsPerFrame = kNumChannels;
    asbd.mBitsPerChannel   = 32;
    return asbd;
}

static AudioStreamRangedDescription make_stream_ranged_desc(Float64 sr) {
    AudioStreamRangedDescription desc;
    desc.mFormat = make_stream_asbd(sr);
    desc.mSampleRateRange.mMinimum = sr;
    desc.mSampleRateRange.mMaximum = sr;
    return desc;
}

static Boolean is_supported_sample_rate(Float64 sr) {
    for (size_t i = 0; i < kNumSupportedSampleRates; ++i) {
        if (fabs(kSupportedSampleRates[i] - sr) < 1.0) {
            return true;
        }
    }
    return false;
}

/* ============================================================================
 * IUnknown & Factory Entry Point
 * ============================================================================ */

static HRESULT PCDSP_QueryInterface(void* inDriver, REFIID inUUID, LPVOID* outInterface) {
    if (inDriver != &gDriverInterfacePtr || outInterface == NULL) {
        return E_INVALIDARG;
    }
    CFUUIDRef req = CFUUIDCreateFromUUIDBytes(NULL, inUUID);
    if (req == NULL) {
        return E_NOINTERFACE;
    }
    Boolean match = CFEqual(req, IUnknownUUID) || CFEqual(req, kAudioServerPlugInDriverInterfaceUUID);
    CFRelease(req);

    if (match) {
        atomic_fetch_add(&gRefCount, 1);
        *outInterface = &gDriverInterfacePtr;
        return S_OK;
    }
    *outInterface = NULL;
    return E_NOINTERFACE;
}

static ULONG PCDSP_AddRef(void* inDriver) {
    if (inDriver != &gDriverInterfacePtr) return 0;
    return (ULONG)(atomic_fetch_add(&gRefCount, 1) + 1);
}

static ULONG PCDSP_Release(void* inDriver) {
    if (inDriver != &gDriverInterfacePtr) return 0;
    uint32_t prev = atomic_fetch_sub(&gRefCount, 1);
    return (prev > 0) ? (ULONG)(prev - 1) : 0;
}

__attribute__((visibility("default")))
void* PCDSPAudio_Create(CFAllocatorRef inAllocator, CFUUIDRef inRequestedTypeUUID) {
    (void)inAllocator;
    if (inRequestedTypeUUID == NULL) {
        return NULL;
    }
    if (CFEqual(inRequestedTypeUUID, kAudioServerPlugInTypeUUID)) {
        atomic_fetch_add(&gRefCount, 1);
        return &gDriverInterfacePtr;
    }
    return NULL;
}

/* ============================================================================
 * Lifecycle & Device Configuration
 * ============================================================================ */

static OSStatus PCDSP_Initialize(AudioServerPlugInDriverRef inDriver, AudioServerPlugInHostRef inHost) {
    if (inDriver != &gDriverInterfacePtr) return kAudioHardwareBadObjectError;
    pthread_mutex_lock(&gStateMutex);
    gHost = inHost;
    update_clock_ticks_per_frame(gSampleRate);
    memset(gRingBuffer, 0, sizeof(gRingBuffer));
    atomic_store_explicit(&gLastOutputEndSample, 0, memory_order_release);
    atomic_store_explicit(&gHasActiveWriter, 0, memory_order_release);
    pthread_mutex_unlock(&gStateMutex);
    return kAudioHardwareNoError;
}

static OSStatus PCDSP_CreateDevice(
    AudioServerPlugInDriverRef inDriver,
    CFDictionaryRef inDescription,
    const AudioServerPlugInClientInfo* inClientInfo,
    AudioObjectID* outDeviceObjectID
) {
    (void)inDriver; (void)inDescription; (void)inClientInfo; (void)outDeviceObjectID;
    return kAudioHardwareUnsupportedOperationError;
}

static OSStatus PCDSP_DestroyDevice(AudioServerPlugInDriverRef inDriver, AudioObjectID inDeviceObjectID) {
    (void)inDriver; (void)inDeviceObjectID;
    return kAudioHardwareUnsupportedOperationError;
}

static OSStatus PCDSP_AddDeviceClient(
    AudioServerPlugInDriverRef inDriver,
    AudioObjectID inDeviceObjectID,
    const AudioServerPlugInClientInfo* inClientInfo
) {
    (void)inClientInfo;
    if (inDriver != &gDriverInterfacePtr || inDeviceObjectID != kObjectID_Device) {
        return kAudioHardwareBadObjectError;
    }
    return kAudioHardwareNoError;
}

static OSStatus PCDSP_RemoveDeviceClient(
    AudioServerPlugInDriverRef inDriver,
    AudioObjectID inDeviceObjectID,
    const AudioServerPlugInClientInfo* inClientInfo
) {
    (void)inClientInfo;
    if (inDriver != &gDriverInterfacePtr || inDeviceObjectID != kObjectID_Device) {
        return kAudioHardwareBadObjectError;
    }
    return kAudioHardwareNoError;
}

static OSStatus PCDSP_PerformDeviceConfigurationChange(
    AudioServerPlugInDriverRef inDriver,
    AudioObjectID inDeviceObjectID,
    UInt64 inChangeAction,
    void* inChangeInfo
) {
    (void)inChangeInfo;
    if (inDriver != &gDriverInterfacePtr || inDeviceObjectID != kObjectID_Device) {
        return kAudioHardwareBadObjectError;
    }
    Float64 nextRate = (Float64)inChangeAction;
    if (!is_supported_sample_rate(nextRate)) {
        return kAudioDeviceUnsupportedFormatError;
    }

    pthread_mutex_lock(&gStateMutex);
    pthread_mutex_lock(&gIOMutex);
    gSampleRate = nextRate;
    update_clock_ticks_per_frame(gSampleRate);
    gAnchorHostTime = mach_absolute_time();
    gNumberTimeStamps = 0;
    gPreviousTicks = 0.0;
    gTimeStampSeed += 1;
    memset(gRingBuffer, 0, sizeof(gRingBuffer));
    atomic_store_explicit(&gLastOutputEndSample, 0, memory_order_release);
    atomic_store_explicit(&gHasActiveWriter, 0, memory_order_release);
    pthread_mutex_unlock(&gIOMutex);
    pthread_mutex_unlock(&gStateMutex);

    if (gHost != NULL) {
        AudioObjectPropertyAddress devAddr = {
            kAudioDevicePropertyNominalSampleRate,
            kAudioObjectPropertyScopeGlobal,
            kAudioObjectPropertyElementMain
        };
        AudioObjectPropertyAddress streamAddrs[2] = {
            { kAudioStreamPropertyVirtualFormat,  kAudioObjectPropertyScopeGlobal, kAudioObjectPropertyElementMain },
            { kAudioStreamPropertyPhysicalFormat, kAudioObjectPropertyScopeGlobal, kAudioObjectPropertyElementMain },
        };
        gHost->PropertiesChanged(gHost, kObjectID_Device, 1, &devAddr);
        gHost->PropertiesChanged(gHost, kObjectID_Stream_Input, 2, streamAddrs);
        gHost->PropertiesChanged(gHost, kObjectID_Stream_Output, 2, streamAddrs);
    }
    return kAudioHardwareNoError;
}

static OSStatus PCDSP_AbortDeviceConfigurationChange(
    AudioServerPlugInDriverRef inDriver,
    AudioObjectID inDeviceObjectID,
    UInt64 inChangeAction,
    void* inChangeInfo
) {
    (void)inDriver; (void)inDeviceObjectID; (void)inChangeAction; (void)inChangeInfo;
    return kAudioHardwareNoError;
}

/* ============================================================================
 * Property Dispatch: PlugIn / Device / Streams / Input & Output Controls
 * ============================================================================ */

static Boolean PCDSP_HasProperty(
    AudioServerPlugInDriverRef inDriver,
    AudioObjectID inObjectID,
    pid_t inClientProcessID,
    const AudioObjectPropertyAddress* inAddress
) {
    (void)inClientProcessID;
    if (inDriver != &gDriverInterfacePtr || inAddress == NULL) return false;

    switch (inObjectID) {
        case kObjectID_PlugIn:
            switch (inAddress->mSelector) {
                case kAudioObjectPropertyBaseClass:
                case kAudioObjectPropertyClass:
                case kAudioObjectPropertyOwner:
                case kAudioObjectPropertyManufacturer:
                case kAudioObjectPropertyOwnedObjects:
                case kAudioPlugInPropertyDeviceList:
                case kAudioPlugInPropertyTranslateUIDToDevice:
                case kAudioPlugInPropertyResourceBundle:
                    return true;
                default:
                    return false;
            }

        case kObjectID_Device:
            switch (inAddress->mSelector) {
                case kAudioObjectPropertyBaseClass:
                case kAudioObjectPropertyClass:
                case kAudioObjectPropertyOwner:
                case kAudioObjectPropertyName:
                case kAudioObjectPropertyManufacturer:
                case kAudioObjectPropertyOwnedObjects:
                case kAudioObjectPropertyControlList:
                case kAudioDevicePropertyDeviceUID:
                case kAudioDevicePropertyModelUID:
                case kAudioDevicePropertyTransportType:
                case kAudioDevicePropertyRelatedDevices:
                case kAudioDevicePropertyClockDomain:
                case kAudioDevicePropertyDeviceIsAlive:
                case kAudioDevicePropertyDeviceIsRunning:
                case kAudioDevicePropertyStreams:
                case kAudioDevicePropertyNominalSampleRate:
                case kAudioDevicePropertyAvailableNominalSampleRates:
                case kAudioDevicePropertyIsHidden:
                case kAudioDevicePropertyZeroTimeStampPeriod:
                    return true;
                case kAudioDevicePropertyDeviceCanBeDefaultDevice:
                case kAudioDevicePropertyDeviceCanBeDefaultSystemDevice:
                case kAudioDevicePropertyLatency:
                case kAudioDevicePropertySafetyOffset:
                case kAudioDevicePropertyPreferredChannelsForStereo:
                case kAudioDevicePropertyPreferredChannelLayout:
                    return (inAddress->mScope == kAudioObjectPropertyScopeInput) ||
                           (inAddress->mScope == kAudioObjectPropertyScopeOutput);
                default:
                    return false;
            }

        case kObjectID_Stream_Input:
        case kObjectID_Stream_Output:
            switch (inAddress->mSelector) {
                case kAudioObjectPropertyBaseClass:
                case kAudioObjectPropertyClass:
                case kAudioObjectPropertyOwner:
                case kAudioObjectPropertyOwnedObjects:
                case kAudioObjectPropertyName:
                case kAudioStreamPropertyIsActive:
                case kAudioStreamPropertyDirection:
                case kAudioStreamPropertyTerminalType:
                case kAudioStreamPropertyStartingChannel:
                case kAudioStreamPropertyLatency:
                case kAudioStreamPropertyVirtualFormat:
                case kAudioStreamPropertyPhysicalFormat:
                case kAudioStreamPropertyAvailableVirtualFormats:
                case kAudioStreamPropertyAvailablePhysicalFormats:
                    return true;
                default:
                    return false;
            }

        case kObjectID_Volume_In_Master:
        case kObjectID_Volume_Out_Master:
            switch (inAddress->mSelector) {
                case kAudioObjectPropertyBaseClass:
                case kAudioObjectPropertyClass:
                case kAudioObjectPropertyOwner:
                case kAudioObjectPropertyOwnedObjects:
                case kAudioControlPropertyScope:
                case kAudioControlPropertyElement:
                case kAudioLevelControlPropertyScalarValue:
                case kAudioLevelControlPropertyDecibelValue:
                case kAudioLevelControlPropertyDecibelRange:
                case kAudioLevelControlPropertyConvertScalarToDecibels:
                case kAudioLevelControlPropertyConvertDecibelsToScalar:
                    return true;
                default:
                    return false;
            }

        case kObjectID_Mute_In_Master:
        case kObjectID_Mute_Out_Master:
            switch (inAddress->mSelector) {
                case kAudioObjectPropertyBaseClass:
                case kAudioObjectPropertyClass:
                case kAudioObjectPropertyOwner:
                case kAudioObjectPropertyOwnedObjects:
                case kAudioControlPropertyScope:
                case kAudioControlPropertyElement:
                case kAudioBooleanControlPropertyValue:
                    return true;
                default:
                    return false;
            }

        default:
            return false;
    }
}

static OSStatus PCDSP_IsPropertySettable(
    AudioServerPlugInDriverRef inDriver,
    AudioObjectID inObjectID,
    pid_t inClientProcessID,
    const AudioObjectPropertyAddress* inAddress,
    Boolean* outIsSettable
) {
    (void)inClientProcessID;
    if (inDriver != &gDriverInterfacePtr || inAddress == NULL || outIsSettable == NULL) {
        return kAudioHardwareIllegalOperationError;
    }
    *outIsSettable = false;

    if (inObjectID == kObjectID_Device && inAddress->mSelector == kAudioDevicePropertyNominalSampleRate) {
        *outIsSettable = true;
    } else if ((inObjectID == kObjectID_Stream_Input || inObjectID == kObjectID_Stream_Output) &&
               (inAddress->mSelector == kAudioStreamPropertyVirtualFormat ||
                inAddress->mSelector == kAudioStreamPropertyPhysicalFormat)) {
        *outIsSettable = true;
    } else if ((inObjectID == kObjectID_Volume_In_Master || inObjectID == kObjectID_Volume_Out_Master) &&
               (inAddress->mSelector == kAudioLevelControlPropertyScalarValue ||
                inAddress->mSelector == kAudioLevelControlPropertyDecibelValue)) {
        *outIsSettable = true;
    } else if ((inObjectID == kObjectID_Mute_In_Master || inObjectID == kObjectID_Mute_Out_Master) &&
               inAddress->mSelector == kAudioBooleanControlPropertyValue) {
        *outIsSettable = true;
    }
    return kAudioHardwareNoError;
}

static OSStatus PCDSP_GetPropertyDataSize(
    AudioServerPlugInDriverRef inDriver,
    AudioObjectID inObjectID,
    pid_t inClientProcessID,
    const AudioObjectPropertyAddress* inAddress,
    UInt32 inQualifierDataSize,
    const void* inQualifierData,
    UInt32* outDataSize
) {
    (void)inClientProcessID; (void)inQualifierDataSize; (void)inQualifierData;
    if (inDriver != &gDriverInterfacePtr || inAddress == NULL || outDataSize == NULL) {
        return kAudioHardwareIllegalOperationError;
    }

    switch (inObjectID) {
        case kObjectID_PlugIn:
            switch (inAddress->mSelector) {
                case kAudioObjectPropertyBaseClass:
                case kAudioObjectPropertyClass:
                    *outDataSize = sizeof(AudioClassID); return kAudioHardwareNoError;
                case kAudioObjectPropertyOwner:
                case kAudioObjectPropertyOwnedObjects:
                case kAudioPlugInPropertyDeviceList:
                case kAudioPlugInPropertyTranslateUIDToDevice:
                    *outDataSize = sizeof(AudioObjectID); return kAudioHardwareNoError;
                case kAudioObjectPropertyManufacturer:
                case kAudioPlugInPropertyResourceBundle:
                    *outDataSize = sizeof(CFStringRef); return kAudioHardwareNoError;
                default:
                    return kAudioHardwareUnknownPropertyError;
            }

        case kObjectID_Device:
            switch (inAddress->mSelector) {
                case kAudioObjectPropertyBaseClass:
                case kAudioObjectPropertyClass:
                    *outDataSize = sizeof(AudioClassID); return kAudioHardwareNoError;
                case kAudioObjectPropertyOwner:
                case kAudioDevicePropertyRelatedDevices:
                    *outDataSize = sizeof(AudioObjectID); return kAudioHardwareNoError;
                case kAudioObjectPropertyName:
                case kAudioObjectPropertyManufacturer:
                case kAudioDevicePropertyDeviceUID:
                case kAudioDevicePropertyModelUID:
                    *outDataSize = sizeof(CFStringRef); return kAudioHardwareNoError;
                case kAudioObjectPropertyOwnedObjects:
                    if (inAddress->mScope == kAudioObjectPropertyScopeGlobal) {
                        *outDataSize = 6 * sizeof(AudioObjectID);
                    } else if (inAddress->mScope == kAudioObjectPropertyScopeInput ||
                               inAddress->mScope == kAudioObjectPropertyScopeOutput) {
                        *outDataSize = 3 * sizeof(AudioObjectID);
                    } else {
                        *outDataSize = 0;
                    }
                    return kAudioHardwareNoError;
                case kAudioObjectPropertyControlList:
                    if (inAddress->mScope == kAudioObjectPropertyScopeGlobal) {
                        *outDataSize = 4 * sizeof(AudioObjectID);
                    } else if (inAddress->mScope == kAudioObjectPropertyScopeInput ||
                               inAddress->mScope == kAudioObjectPropertyScopeOutput) {
                        *outDataSize = 2 * sizeof(AudioObjectID);
                    } else {
                        *outDataSize = 0;
                    }
                    return kAudioHardwareNoError;
                case kAudioDevicePropertyStreams:
                    if (inAddress->mScope == kAudioObjectPropertyScopeGlobal) {
                        *outDataSize = 2 * sizeof(AudioObjectID);
                    } else if (inAddress->mScope == kAudioObjectPropertyScopeInput ||
                               inAddress->mScope == kAudioObjectPropertyScopeOutput) {
                        *outDataSize = 1 * sizeof(AudioObjectID);
                    } else {
                        *outDataSize = 0;
                    }
                    return kAudioHardwareNoError;
                case kAudioDevicePropertyTransportType:
                case kAudioDevicePropertyClockDomain:
                case kAudioDevicePropertyDeviceIsAlive:
                case kAudioDevicePropertyDeviceIsRunning:
                case kAudioDevicePropertyDeviceCanBeDefaultDevice:
                case kAudioDevicePropertyDeviceCanBeDefaultSystemDevice:
                case kAudioDevicePropertyLatency:
                case kAudioDevicePropertySafetyOffset:
                case kAudioDevicePropertyIsHidden:
                case kAudioDevicePropertyZeroTimeStampPeriod:
                    *outDataSize = sizeof(UInt32); return kAudioHardwareNoError;
                case kAudioDevicePropertyNominalSampleRate:
                    *outDataSize = sizeof(Float64); return kAudioHardwareNoError;
                case kAudioDevicePropertyAvailableNominalSampleRates:
                    *outDataSize = (UInt32)(kNumSupportedSampleRates * sizeof(AudioValueRange));
                    return kAudioHardwareNoError;
                case kAudioDevicePropertyPreferredChannelsForStereo:
                    *outDataSize = 2 * sizeof(UInt32); return kAudioHardwareNoError;
                case kAudioDevicePropertyPreferredChannelLayout:
                    *outDataSize = (UInt32)(offsetof(AudioChannelLayout, mChannelDescriptions) +
                                            kNumChannels * sizeof(AudioChannelDescription));
                    return kAudioHardwareNoError;
                default:
                    return kAudioHardwareUnknownPropertyError;
            }

        case kObjectID_Stream_Input:
        case kObjectID_Stream_Output:
            switch (inAddress->mSelector) {
                case kAudioObjectPropertyBaseClass:
                case kAudioObjectPropertyClass:
                    *outDataSize = sizeof(AudioClassID); return kAudioHardwareNoError;
                case kAudioObjectPropertyOwner:
                    *outDataSize = sizeof(AudioObjectID); return kAudioHardwareNoError;
                case kAudioObjectPropertyOwnedObjects:
                    *outDataSize = 0; return kAudioHardwareNoError;
                case kAudioObjectPropertyName:
                    *outDataSize = sizeof(CFStringRef); return kAudioHardwareNoError;
                case kAudioStreamPropertyIsActive:
                case kAudioStreamPropertyDirection:
                case kAudioStreamPropertyTerminalType:
                case kAudioStreamPropertyStartingChannel:
                case kAudioStreamPropertyLatency:
                    *outDataSize = sizeof(UInt32); return kAudioHardwareNoError;
                case kAudioStreamPropertyVirtualFormat:
                case kAudioStreamPropertyPhysicalFormat:
                    *outDataSize = sizeof(AudioStreamBasicDescription); return kAudioHardwareNoError;
                case kAudioStreamPropertyAvailableVirtualFormats:
                case kAudioStreamPropertyAvailablePhysicalFormats:
                    *outDataSize = (UInt32)(kNumSupportedSampleRates * sizeof(AudioStreamRangedDescription));
                    return kAudioHardwareNoError;
                default:
                    return kAudioHardwareUnknownPropertyError;
            }

        case kObjectID_Volume_In_Master:
        case kObjectID_Volume_Out_Master:
            switch (inAddress->mSelector) {
                case kAudioObjectPropertyBaseClass:
                case kAudioObjectPropertyClass:
                    *outDataSize = sizeof(AudioClassID); return kAudioHardwareNoError;
                case kAudioObjectPropertyOwner:
                    *outDataSize = sizeof(AudioObjectID); return kAudioHardwareNoError;
                case kAudioObjectPropertyOwnedObjects:
                    *outDataSize = 0; return kAudioHardwareNoError;
                case kAudioControlPropertyScope:
                case kAudioControlPropertyElement:
                    *outDataSize = sizeof(UInt32); return kAudioHardwareNoError;
                case kAudioLevelControlPropertyScalarValue:
                case kAudioLevelControlPropertyDecibelValue:
                case kAudioLevelControlPropertyConvertScalarToDecibels:
                case kAudioLevelControlPropertyConvertDecibelsToScalar:
                    *outDataSize = sizeof(Float32); return kAudioHardwareNoError;
                case kAudioLevelControlPropertyDecibelRange:
                    *outDataSize = sizeof(AudioValueRange); return kAudioHardwareNoError;
                default:
                    return kAudioHardwareUnknownPropertyError;
            }

        case kObjectID_Mute_In_Master:
        case kObjectID_Mute_Out_Master:
            switch (inAddress->mSelector) {
                case kAudioObjectPropertyBaseClass:
                case kAudioObjectPropertyClass:
                    *outDataSize = sizeof(AudioClassID); return kAudioHardwareNoError;
                case kAudioObjectPropertyOwner:
                    *outDataSize = sizeof(AudioObjectID); return kAudioHardwareNoError;
                case kAudioObjectPropertyOwnedObjects:
                    *outDataSize = 0; return kAudioHardwareNoError;
                case kAudioControlPropertyScope:
                case kAudioControlPropertyElement:
                case kAudioBooleanControlPropertyValue:
                    *outDataSize = sizeof(UInt32); return kAudioHardwareNoError;
                default:
                    return kAudioHardwareUnknownPropertyError;
            }

        default:
            return kAudioHardwareBadObjectError;
    }
}

static OSStatus PCDSP_GetPropertyData(
    AudioServerPlugInDriverRef inDriver,
    AudioObjectID inObjectID,
    pid_t inClientProcessID,
    const AudioObjectPropertyAddress* inAddress,
    UInt32 inQualifierDataSize,
    const void* inQualifierData,
    UInt32 inDataSize,
    UInt32* outDataSize,
    void* outData
) {
    (void)inClientProcessID;
    if (inDriver != &gDriverInterfacePtr || inAddress == NULL || outDataSize == NULL || outData == NULL) {
        return kAudioHardwareIllegalOperationError;
    }

    switch (inObjectID) {
        case kObjectID_PlugIn:
            switch (inAddress->mSelector) {
                case kAudioObjectPropertyBaseClass:
                    if (inDataSize < sizeof(AudioClassID)) return kAudioHardwareBadPropertySizeError;
                    *((AudioClassID*)outData) = kAudioObjectClassID;
                    *outDataSize = sizeof(AudioClassID);
                    return kAudioHardwareNoError;
                case kAudioObjectPropertyClass:
                    if (inDataSize < sizeof(AudioClassID)) return kAudioHardwareBadPropertySizeError;
                    *((AudioClassID*)outData) = kAudioPlugInClassID;
                    *outDataSize = sizeof(AudioClassID);
                    return kAudioHardwareNoError;
                case kAudioObjectPropertyOwner:
                    if (inDataSize < sizeof(AudioObjectID)) return kAudioHardwareBadPropertySizeError;
                    *((AudioObjectID*)outData) = kAudioObjectUnknown;
                    *outDataSize = sizeof(AudioObjectID);
                    return kAudioHardwareNoError;
                case kAudioObjectPropertyManufacturer:
                    if (inDataSize < sizeof(CFStringRef)) return kAudioHardwareBadPropertySizeError;
                    *((CFStringRef*)outData) = CFSTR(kDevice_Manufacturer);
                    *outDataSize = sizeof(CFStringRef);
                    return kAudioHardwareNoError;
                case kAudioObjectPropertyOwnedObjects:
                case kAudioPlugInPropertyDeviceList:
                    if (inDataSize < sizeof(AudioObjectID)) return kAudioHardwareBadPropertySizeError;
                    *((AudioObjectID*)outData) = kObjectID_Device;
                    *outDataSize = sizeof(AudioObjectID);
                    return kAudioHardwareNoError;
                case kAudioPlugInPropertyTranslateUIDToDevice:
                    if (inDataSize < sizeof(AudioObjectID)) return kAudioHardwareBadPropertySizeError;
                    if (inQualifierDataSize == sizeof(CFStringRef) && inQualifierData != NULL) {
                        CFStringRef uid = *((const CFStringRef*)inQualifierData);
                        if (uid != NULL && CFEqual(uid, CFSTR(kDevice_UID))) {
                            *((AudioObjectID*)outData) = kObjectID_Device;
                        } else {
                            *((AudioObjectID*)outData) = kAudioObjectUnknown;
                        }
                    } else {
                        *((AudioObjectID*)outData) = kAudioObjectUnknown;
                    }
                    *outDataSize = sizeof(AudioObjectID);
                    return kAudioHardwareNoError;
                case kAudioPlugInPropertyResourceBundle:
                    if (inDataSize < sizeof(CFStringRef)) return kAudioHardwareBadPropertySizeError;
                    *((CFStringRef*)outData) = CFSTR("");
                    *outDataSize = sizeof(CFStringRef);
                    return kAudioHardwareNoError;
                default:
                    return kAudioHardwareUnknownPropertyError;
            }

        case kObjectID_Device:
            switch (inAddress->mSelector) {
                case kAudioObjectPropertyBaseClass:
                    if (inDataSize < sizeof(AudioClassID)) return kAudioHardwareBadPropertySizeError;
                    *((AudioClassID*)outData) = kAudioObjectClassID;
                    *outDataSize = sizeof(AudioClassID);
                    return kAudioHardwareNoError;
                case kAudioObjectPropertyClass:
                    if (inDataSize < sizeof(AudioClassID)) return kAudioHardwareBadPropertySizeError;
                    *((AudioClassID*)outData) = kAudioDeviceClassID;
                    *outDataSize = sizeof(AudioClassID);
                    return kAudioHardwareNoError;
                case kAudioObjectPropertyOwner:
                    if (inDataSize < sizeof(AudioObjectID)) return kAudioHardwareBadPropertySizeError;
                    *((AudioObjectID*)outData) = kObjectID_PlugIn;
                    *outDataSize = sizeof(AudioObjectID);
                    return kAudioHardwareNoError;
                case kAudioObjectPropertyName:
                    if (inDataSize < sizeof(CFStringRef)) return kAudioHardwareBadPropertySizeError;
                    *((CFStringRef*)outData) = CFSTR(kDevice_Name);
                    *outDataSize = sizeof(CFStringRef);
                    return kAudioHardwareNoError;
                case kAudioObjectPropertyManufacturer:
                    if (inDataSize < sizeof(CFStringRef)) return kAudioHardwareBadPropertySizeError;
                    *((CFStringRef*)outData) = CFSTR(kDevice_Manufacturer);
                    *outDataSize = sizeof(CFStringRef);
                    return kAudioHardwareNoError;
                case kAudioDevicePropertyDeviceUID:
                    if (inDataSize < sizeof(CFStringRef)) return kAudioHardwareBadPropertySizeError;
                    *((CFStringRef*)outData) = CFSTR(kDevice_UID);
                    *outDataSize = sizeof(CFStringRef);
                    return kAudioHardwareNoError;
                case kAudioDevicePropertyModelUID:
                    if (inDataSize < sizeof(CFStringRef)) return kAudioHardwareBadPropertySizeError;
                    *((CFStringRef*)outData) = CFSTR(kDevice_ModelUID);
                    *outDataSize = sizeof(CFStringRef);
                    return kAudioHardwareNoError;
                case kAudioObjectPropertyOwnedObjects: {
                    AudioObjectID items[6];
                    UInt32 count = 0;
                    if (inAddress->mScope == kAudioObjectPropertyScopeGlobal) {
                        items[0] = kObjectID_Stream_Input;
                        items[1] = kObjectID_Volume_In_Master;
                        items[2] = kObjectID_Mute_In_Master;
                        items[3] = kObjectID_Stream_Output;
                        items[4] = kObjectID_Volume_Out_Master;
                        items[5] = kObjectID_Mute_Out_Master;
                        count = 6;
                    } else if (inAddress->mScope == kAudioObjectPropertyScopeInput) {
                        items[0] = kObjectID_Stream_Input;
                        items[1] = kObjectID_Volume_In_Master;
                        items[2] = kObjectID_Mute_In_Master;
                        count = 3;
                    } else if (inAddress->mScope == kAudioObjectPropertyScopeOutput) {
                        items[0] = kObjectID_Stream_Output;
                        items[1] = kObjectID_Volume_Out_Master;
                        items[2] = kObjectID_Mute_Out_Master;
                        count = 3;
                    }
                    UInt32 maxItems = inDataSize / sizeof(AudioObjectID);
                    if (count > maxItems) count = maxItems;
                    if (count > 0) memcpy(outData, items, count * sizeof(AudioObjectID));
                    *outDataSize = count * sizeof(AudioObjectID);
                    return kAudioHardwareNoError;
                }
                case kAudioObjectPropertyControlList: {
                    AudioObjectID ctrls[4];
                    UInt32 count = 0;
                    if (inAddress->mScope == kAudioObjectPropertyScopeGlobal) {
                        ctrls[0] = kObjectID_Volume_In_Master;
                        ctrls[1] = kObjectID_Mute_In_Master;
                        ctrls[2] = kObjectID_Volume_Out_Master;
                        ctrls[3] = kObjectID_Mute_Out_Master;
                        count = 4;
                    } else if (inAddress->mScope == kAudioObjectPropertyScopeInput) {
                        ctrls[0] = kObjectID_Volume_In_Master;
                        ctrls[1] = kObjectID_Mute_In_Master;
                        count = 2;
                    } else if (inAddress->mScope == kAudioObjectPropertyScopeOutput) {
                        ctrls[0] = kObjectID_Volume_Out_Master;
                        ctrls[1] = kObjectID_Mute_Out_Master;
                        count = 2;
                    }
                    UInt32 maxItems = inDataSize / sizeof(AudioObjectID);
                    if (count > maxItems) count = maxItems;
                    if (count > 0) memcpy(outData, ctrls, count * sizeof(AudioObjectID));
                    *outDataSize = count * sizeof(AudioObjectID);
                    return kAudioHardwareNoError;
                }
                case kAudioDevicePropertyStreams: {
                    AudioObjectID streams[2];
                    UInt32 count = 0;
                    if (inAddress->mScope == kAudioObjectPropertyScopeGlobal) {
                        streams[0] = kObjectID_Stream_Input;
                        streams[1] = kObjectID_Stream_Output;
                        count = 2;
                    } else if (inAddress->mScope == kAudioObjectPropertyScopeInput) {
                        streams[0] = kObjectID_Stream_Input;
                        count = 1;
                    } else if (inAddress->mScope == kAudioObjectPropertyScopeOutput) {
                        streams[0] = kObjectID_Stream_Output;
                        count = 1;
                    }
                    UInt32 maxItems = inDataSize / sizeof(AudioObjectID);
                    if (count > maxItems) count = maxItems;
                    if (count > 0) memcpy(outData, streams, count * sizeof(AudioObjectID));
                    *outDataSize = count * sizeof(AudioObjectID);
                    return kAudioHardwareNoError;
                }
                case kAudioDevicePropertyTransportType:
                    if (inDataSize < sizeof(UInt32)) return kAudioHardwareBadPropertySizeError;
                    *((UInt32*)outData) = kAudioDeviceTransportTypeVirtual;
                    *outDataSize = sizeof(UInt32);
                    return kAudioHardwareNoError;
                case kAudioDevicePropertyRelatedDevices:
                    if (inDataSize < sizeof(AudioObjectID)) return kAudioHardwareBadPropertySizeError;
                    *((AudioObjectID*)outData) = kObjectID_Device;
                    *outDataSize = sizeof(AudioObjectID);
                    return kAudioHardwareNoError;
                case kAudioDevicePropertyClockDomain:
                    if (inDataSize < sizeof(UInt32)) return kAudioHardwareBadPropertySizeError;
                    *((UInt32*)outData) = 0;
                    *outDataSize = sizeof(UInt32);
                    return kAudioHardwareNoError;
                case kAudioDevicePropertyDeviceIsAlive:
                    if (inDataSize < sizeof(UInt32)) return kAudioHardwareBadPropertySizeError;
                    *((UInt32*)outData) = 1;
                    *outDataSize = sizeof(UInt32);
                    return kAudioHardwareNoError;
                case kAudioDevicePropertyDeviceIsRunning:
                    if (inDataSize < sizeof(UInt32)) return kAudioHardwareBadPropertySizeError;
                    pthread_mutex_lock(&gStateMutex);
                    *((UInt32*)outData) = (gIOClientCount > 0) ? 1U : 0U;
                    pthread_mutex_unlock(&gStateMutex);
                    *outDataSize = sizeof(UInt32);
                    return kAudioHardwareNoError;
                case kAudioDevicePropertyDeviceCanBeDefaultDevice:
                case kAudioDevicePropertyDeviceCanBeDefaultSystemDevice:
                    if (inDataSize < sizeof(UInt32)) return kAudioHardwareBadPropertySizeError;
                    *((UInt32*)outData) = 1;
                    *outDataSize = sizeof(UInt32);
                    return kAudioHardwareNoError;
                case kAudioDevicePropertyLatency:
                    if (inDataSize < sizeof(UInt32)) return kAudioHardwareBadPropertySizeError;
                    *((UInt32*)outData) = kLatencyFrames;
                    *outDataSize = sizeof(UInt32);
                    return kAudioHardwareNoError;
                case kAudioDevicePropertySafetyOffset:
                    if (inDataSize < sizeof(UInt32)) return kAudioHardwareBadPropertySizeError;
                    *((UInt32*)outData) = kSafetyOffsetFrames;
                    *outDataSize = sizeof(UInt32);
                    return kAudioHardwareNoError;
                case kAudioDevicePropertyNominalSampleRate:
                    if (inDataSize < sizeof(Float64)) return kAudioHardwareBadPropertySizeError;
                    pthread_mutex_lock(&gStateMutex);
                    *((Float64*)outData) = gSampleRate;
                    pthread_mutex_unlock(&gStateMutex);
                    *outDataSize = sizeof(Float64);
                    return kAudioHardwareNoError;
                case kAudioDevicePropertyAvailableNominalSampleRates: {
                    UInt32 count = inDataSize / sizeof(AudioValueRange);
                    if (count > kNumSupportedSampleRates) count = (UInt32)kNumSupportedSampleRates;
                    AudioValueRange* ranges = (AudioValueRange*)outData;
                    for (UInt32 i = 0; i < count; ++i) {
                        ranges[i].mMinimum = kSupportedSampleRates[i];
                        ranges[i].mMaximum = kSupportedSampleRates[i];
                    }
                    *outDataSize = count * sizeof(AudioValueRange);
                    return kAudioHardwareNoError;
                }
                case kAudioDevicePropertyIsHidden:
                    if (inDataSize < sizeof(UInt32)) return kAudioHardwareBadPropertySizeError;
                    *((UInt32*)outData) = 0;
                    *outDataSize = sizeof(UInt32);
                    return kAudioHardwareNoError;
                case kAudioDevicePropertyZeroTimeStampPeriod:
                    if (inDataSize < sizeof(UInt32)) return kAudioHardwareBadPropertySizeError;
                    *((UInt32*)outData) = kZeroTimeStampPeriod;
                    *outDataSize = sizeof(UInt32);
                    return kAudioHardwareNoError;
                case kAudioDevicePropertyPreferredChannelsForStereo:
                    if (inDataSize < 2 * sizeof(UInt32)) return kAudioHardwareBadPropertySizeError;
                    ((UInt32*)outData)[0] = 1;
                    ((UInt32*)outData)[1] = 2;
                    *outDataSize = 2 * sizeof(UInt32);
                    return kAudioHardwareNoError;
                case kAudioDevicePropertyPreferredChannelLayout: {
                    UInt32 reqSize = (UInt32)(offsetof(AudioChannelLayout, mChannelDescriptions) +
                                              kNumChannels * sizeof(AudioChannelDescription));
                    if (inDataSize < reqSize) return kAudioHardwareBadPropertySizeError;
                    AudioChannelLayout* layout = (AudioChannelLayout*)outData;
                    memset(layout, 0, reqSize);
                    layout->mChannelLayoutTag = kAudioChannelLayoutTag_UseChannelDescriptions;
                    layout->mNumberChannelDescriptions = kNumChannels;
                    layout->mChannelDescriptions[0].mChannelLabel = kAudioChannelLabel_Left;
                    layout->mChannelDescriptions[1].mChannelLabel = kAudioChannelLabel_Right;
                    *outDataSize = reqSize;
                    return kAudioHardwareNoError;
                }
                default:
                    return kAudioHardwareUnknownPropertyError;
            }

        case kObjectID_Stream_Input:
        case kObjectID_Stream_Output: {
            Boolean isInput = (inObjectID == kObjectID_Stream_Input);
            switch (inAddress->mSelector) {
                case kAudioObjectPropertyBaseClass:
                    if (inDataSize < sizeof(AudioClassID)) return kAudioHardwareBadPropertySizeError;
                    *((AudioClassID*)outData) = kAudioObjectClassID;
                    *outDataSize = sizeof(AudioClassID);
                    return kAudioHardwareNoError;
                case kAudioObjectPropertyClass:
                    if (inDataSize < sizeof(AudioClassID)) return kAudioHardwareBadPropertySizeError;
                    *((AudioClassID*)outData) = kAudioStreamClassID;
                    *outDataSize = sizeof(AudioClassID);
                    return kAudioHardwareNoError;
                case kAudioObjectPropertyOwner:
                    if (inDataSize < sizeof(AudioObjectID)) return kAudioHardwareBadPropertySizeError;
                    *((AudioObjectID*)outData) = kObjectID_Device;
                    *outDataSize = sizeof(AudioObjectID);
                    return kAudioHardwareNoError;
                case kAudioObjectPropertyOwnedObjects:
                    *outDataSize = 0;
                    return kAudioHardwareNoError;
                case kAudioObjectPropertyName:
                    if (inDataSize < sizeof(CFStringRef)) return kAudioHardwareBadPropertySizeError;
                    *((CFStringRef*)outData) = isInput ? CFSTR("PC-DSP Audio Input") : CFSTR("PC-DSP Audio Output");
                    *outDataSize = sizeof(CFStringRef);
                    return kAudioHardwareNoError;
                case kAudioStreamPropertyIsActive:
                    if (inDataSize < sizeof(UInt32)) return kAudioHardwareBadPropertySizeError;
                    *((UInt32*)outData) = 1;
                    *outDataSize = sizeof(UInt32);
                    return kAudioHardwareNoError;
                case kAudioStreamPropertyDirection:
                    if (inDataSize < sizeof(UInt32)) return kAudioHardwareBadPropertySizeError;
                    /* 1 = Input, 0 = Output per CoreAudio specification */
                    *((UInt32*)outData) = isInput ? 1U : 0U;
                    *outDataSize = sizeof(UInt32);
                    return kAudioHardwareNoError;
                case kAudioStreamPropertyTerminalType:
                    if (inDataSize < sizeof(UInt32)) return kAudioHardwareBadPropertySizeError;
                    *((UInt32*)outData) = isInput ? kAudioStreamTerminalTypeMicrophone : kAudioStreamTerminalTypeSpeaker;
                    *outDataSize = sizeof(UInt32);
                    return kAudioHardwareNoError;
                case kAudioStreamPropertyStartingChannel:
                    if (inDataSize < sizeof(UInt32)) return kAudioHardwareBadPropertySizeError;
                    *((UInt32*)outData) = 1;
                    *outDataSize = sizeof(UInt32);
                    return kAudioHardwareNoError;
                case kAudioStreamPropertyLatency:
                    if (inDataSize < sizeof(UInt32)) return kAudioHardwareBadPropertySizeError;
                    *((UInt32*)outData) = kLatencyFrames;
                    *outDataSize = sizeof(UInt32);
                    return kAudioHardwareNoError;
                case kAudioStreamPropertyVirtualFormat:
                case kAudioStreamPropertyPhysicalFormat:
                    if (inDataSize < sizeof(AudioStreamBasicDescription)) return kAudioHardwareBadPropertySizeError;
                    pthread_mutex_lock(&gStateMutex);
                    *((AudioStreamBasicDescription*)outData) = make_stream_asbd(gSampleRate);
                    pthread_mutex_unlock(&gStateMutex);
                    *outDataSize = sizeof(AudioStreamBasicDescription);
                    return kAudioHardwareNoError;
                case kAudioStreamPropertyAvailableVirtualFormats:
                case kAudioStreamPropertyAvailablePhysicalFormats: {
                    UInt32 count = inDataSize / sizeof(AudioStreamRangedDescription);
                    if (count > kNumSupportedSampleRates) count = (UInt32)kNumSupportedSampleRates;
                    AudioStreamRangedDescription* descs = (AudioStreamRangedDescription*)outData;
                    for (UInt32 i = 0; i < count; ++i) {
                        descs[i] = make_stream_ranged_desc(kSupportedSampleRates[i]);
                    }
                    *outDataSize = count * sizeof(AudioStreamRangedDescription);
                    return kAudioHardwareNoError;
                }
                default:
                    return kAudioHardwareUnknownPropertyError;
            }
        }

        case kObjectID_Volume_In_Master:
        case kObjectID_Volume_Out_Master: {
            Boolean isInput = (inObjectID == kObjectID_Volume_In_Master);
            Float32 curScalar = atomic_load_explicit(isInput ? &gInVolumeScalar : &gOutVolumeScalar, memory_order_relaxed);
            switch (inAddress->mSelector) {
                case kAudioObjectPropertyBaseClass:
                    if (inDataSize < sizeof(AudioClassID)) return kAudioHardwareBadPropertySizeError;
                    *((AudioClassID*)outData) = kAudioLevelControlClassID;
                    *outDataSize = sizeof(AudioClassID);
                    return kAudioHardwareNoError;
                case kAudioObjectPropertyClass:
                    if (inDataSize < sizeof(AudioClassID)) return kAudioHardwareBadPropertySizeError;
                    *((AudioClassID*)outData) = kAudioVolumeControlClassID;
                    *outDataSize = sizeof(AudioClassID);
                    return kAudioHardwareNoError;
                case kAudioObjectPropertyOwner:
                    if (inDataSize < sizeof(AudioObjectID)) return kAudioHardwareBadPropertySizeError;
                    *((AudioObjectID*)outData) = kObjectID_Device;
                    *outDataSize = sizeof(AudioObjectID);
                    return kAudioHardwareNoError;
                case kAudioObjectPropertyOwnedObjects:
                    *outDataSize = 0;
                    return kAudioHardwareNoError;
                case kAudioControlPropertyScope:
                    if (inDataSize < sizeof(UInt32)) return kAudioHardwareBadPropertySizeError;
                    *((UInt32*)outData) = isInput ? kAudioObjectPropertyScopeInput : kAudioObjectPropertyScopeOutput;
                    *outDataSize = sizeof(UInt32);
                    return kAudioHardwareNoError;
                case kAudioControlPropertyElement:
                    if (inDataSize < sizeof(UInt32)) return kAudioHardwareBadPropertySizeError;
                    *((UInt32*)outData) = kAudioObjectPropertyElementMain;
                    *outDataSize = sizeof(UInt32);
                    return kAudioHardwareNoError;
                case kAudioLevelControlPropertyScalarValue:
                    if (inDataSize < sizeof(Float32)) return kAudioHardwareBadPropertySizeError;
                    *((Float32*)outData) = curScalar;
                    *outDataSize = sizeof(Float32);
                    return kAudioHardwareNoError;
                case kAudioLevelControlPropertyDecibelValue:
                    if (inDataSize < sizeof(Float32)) return kAudioHardwareBadPropertySizeError;
                    *((Float32*)outData) = scalar_to_db(curScalar);
                    *outDataSize = sizeof(Float32);
                    return kAudioHardwareNoError;
                case kAudioLevelControlPropertyDecibelRange:
                    if (inDataSize < sizeof(AudioValueRange)) return kAudioHardwareBadPropertySizeError;
                    ((AudioValueRange*)outData)->mMinimum = kVolumeMinDB;
                    ((AudioValueRange*)outData)->mMaximum = kVolumeMaxDB;
                    *outDataSize = sizeof(AudioValueRange);
                    return kAudioHardwareNoError;
                case kAudioLevelControlPropertyConvertScalarToDecibels:
                    if (inDataSize < sizeof(Float32)) return kAudioHardwareBadPropertySizeError;
                    *((Float32*)outData) = scalar_to_db(*((Float32*)outData));
                    *outDataSize = sizeof(Float32);
                    return kAudioHardwareNoError;
                case kAudioLevelControlPropertyConvertDecibelsToScalar:
                    if (inDataSize < sizeof(Float32)) return kAudioHardwareBadPropertySizeError;
                    *((Float32*)outData) = db_to_scalar(*((Float32*)outData));
                    *outDataSize = sizeof(Float32);
                    return kAudioHardwareNoError;
                default:
                    return kAudioHardwareUnknownPropertyError;
            }
        }

        case kObjectID_Mute_In_Master:
        case kObjectID_Mute_Out_Master: {
            Boolean isInput = (inObjectID == kObjectID_Mute_In_Master);
            switch (inAddress->mSelector) {
                case kAudioObjectPropertyBaseClass:
                    if (inDataSize < sizeof(AudioClassID)) return kAudioHardwareBadPropertySizeError;
                    *((AudioClassID*)outData) = kAudioBooleanControlClassID;
                    *outDataSize = sizeof(AudioClassID);
                    return kAudioHardwareNoError;
                case kAudioObjectPropertyClass:
                    if (inDataSize < sizeof(AudioClassID)) return kAudioHardwareBadPropertySizeError;
                    *((AudioClassID*)outData) = kAudioMuteControlClassID;
                    *outDataSize = sizeof(AudioClassID);
                    return kAudioHardwareNoError;
                case kAudioObjectPropertyOwner:
                    if (inDataSize < sizeof(AudioObjectID)) return kAudioHardwareBadPropertySizeError;
                    *((AudioObjectID*)outData) = kObjectID_Device;
                    *outDataSize = sizeof(AudioObjectID);
                    return kAudioHardwareNoError;
                case kAudioObjectPropertyOwnedObjects:
                    *outDataSize = 0;
                    return kAudioHardwareNoError;
                case kAudioControlPropertyScope:
                    if (inDataSize < sizeof(UInt32)) return kAudioHardwareBadPropertySizeError;
                    *((UInt32*)outData) = isInput ? kAudioObjectPropertyScopeInput : kAudioObjectPropertyScopeOutput;
                    *outDataSize = sizeof(UInt32);
                    return kAudioHardwareNoError;
                case kAudioControlPropertyElement:
                    if (inDataSize < sizeof(UInt32)) return kAudioHardwareBadPropertySizeError;
                    *((UInt32*)outData) = kAudioObjectPropertyElementMain;
                    *outDataSize = sizeof(UInt32);
                    return kAudioHardwareNoError;
                case kAudioBooleanControlPropertyValue:
                    if (inDataSize < sizeof(UInt32)) return kAudioHardwareBadPropertySizeError;
                    *((UInt32*)outData) = atomic_load_explicit(isInput ? &gInMuted : &gOutMuted, memory_order_relaxed);
                    *outDataSize = sizeof(UInt32);
                    return kAudioHardwareNoError;
                default:
                    return kAudioHardwareUnknownPropertyError;
            }
        }

        default:
            return kAudioHardwareBadObjectError;
    }
}

static OSStatus PCDSP_SetPropertyData(
    AudioServerPlugInDriverRef inDriver,
    AudioObjectID inObjectID,
    pid_t inClientProcessID,
    const AudioObjectPropertyAddress* inAddress,
    UInt32 inQualifierDataSize,
    const void* inQualifierData,
    UInt32 inDataSize,
    const void* inData
) {
    (void)inClientProcessID; (void)inQualifierDataSize; (void)inQualifierData;
    if (inDriver != &gDriverInterfacePtr || inAddress == NULL || inData == NULL) {
        return kAudioHardwareIllegalOperationError;
    }

    if (inObjectID == kObjectID_Device && inAddress->mSelector == kAudioDevicePropertyNominalSampleRate) {
        if (inDataSize < sizeof(Float64)) return kAudioHardwareBadPropertySizeError;
        Float64 reqRate = *((const Float64*)inData);
        if (!is_supported_sample_rate(reqRate)) return kAudioDeviceUnsupportedFormatError;
        pthread_mutex_lock(&gStateMutex);
        Boolean changed = (fabs(reqRate - gSampleRate) >= 1.0);
        pthread_mutex_unlock(&gStateMutex);
        if (changed && gHost != NULL) {
            gHost->RequestDeviceConfigurationChange(gHost, kObjectID_Device, (UInt64)llround(reqRate), NULL);
        }
        return kAudioHardwareNoError;
    }

    if ((inObjectID == kObjectID_Stream_Input || inObjectID == kObjectID_Stream_Output) &&
        (inAddress->mSelector == kAudioStreamPropertyVirtualFormat ||
         inAddress->mSelector == kAudioStreamPropertyPhysicalFormat)) {
        if (inDataSize < sizeof(AudioStreamBasicDescription)) return kAudioHardwareBadPropertySizeError;
        const AudioStreamBasicDescription* req = (const AudioStreamBasicDescription*)inData;
        if (req->mFormatID != kAudioFormatLinearPCM || req->mChannelsPerFrame != kNumChannels ||
            !is_supported_sample_rate(req->mSampleRate)) {
            return kAudioDeviceUnsupportedFormatError;
        }
        pthread_mutex_lock(&gStateMutex);
        Boolean changed = (fabs(req->mSampleRate - gSampleRate) >= 1.0);
        pthread_mutex_unlock(&gStateMutex);
        if (changed && gHost != NULL) {
            gHost->RequestDeviceConfigurationChange(gHost, kObjectID_Device, (UInt64)llround(req->mSampleRate), NULL);
        }
        return kAudioHardwareNoError;
    }

    if (inObjectID == kObjectID_Volume_In_Master || inObjectID == kObjectID_Volume_Out_Master) {
        if (inDataSize < sizeof(Float32)) return kAudioHardwareBadPropertySizeError;
        Float32 scalar = 1.0f;
        if (inAddress->mSelector == kAudioLevelControlPropertyScalarValue) {
            scalar = *((const Float32*)inData);
        } else if (inAddress->mSelector == kAudioLevelControlPropertyDecibelValue) {
            scalar = db_to_scalar(*((const Float32*)inData));
        } else {
            return kAudioHardwareUnsupportedOperationError;
        }
        if (scalar < 0.0f) scalar = 0.0f;
        if (scalar > 1.0f) scalar = 1.0f;
        Boolean isInput = (inObjectID == kObjectID_Volume_In_Master);
        atomic_store_explicit(isInput ? &gInVolumeScalar : &gOutVolumeScalar, scalar, memory_order_relaxed);
        if (gHost != NULL) {
            AudioObjectPropertyAddress addrs[2] = {
                { kAudioLevelControlPropertyScalarValue,  kAudioObjectPropertyScopeGlobal, kAudioObjectPropertyElementMain },
                { kAudioLevelControlPropertyDecibelValue, kAudioObjectPropertyScopeGlobal, kAudioObjectPropertyElementMain },
            };
            gHost->PropertiesChanged(gHost, inObjectID, 2, addrs);
        }
        return kAudioHardwareNoError;
    }

    if ((inObjectID == kObjectID_Mute_In_Master || inObjectID == kObjectID_Mute_Out_Master) &&
        inAddress->mSelector == kAudioBooleanControlPropertyValue) {
        if (inDataSize < sizeof(UInt32)) return kAudioHardwareBadPropertySizeError;
        UInt32 muted = (*((const UInt32*)inData) != 0) ? 1U : 0U;
        Boolean isInput = (inObjectID == kObjectID_Mute_In_Master);
        atomic_store_explicit(isInput ? &gInMuted : &gOutMuted, muted, memory_order_relaxed);
        if (gHost != NULL) {
            AudioObjectPropertyAddress addr = {
                kAudioBooleanControlPropertyValue, kAudioObjectPropertyScopeGlobal, kAudioObjectPropertyElementMain
            };
            gHost->PropertiesChanged(gHost, inObjectID, 1, &addr);
        }
        return kAudioHardwareNoError;
    }

    return kAudioHardwareUnsupportedOperationError;
}

/* ============================================================================
 * Real-Time Lock-Free Audio IO & Loopback Engine
 * ============================================================================ */

static OSStatus PCDSP_StartIO(AudioServerPlugInDriverRef inDriver, AudioObjectID inDeviceObjectID, UInt32 inClientID) {
    (void)inClientID;
    if (inDriver != &gDriverInterfacePtr || inDeviceObjectID != kObjectID_Device) {
        return kAudioHardwareBadObjectError;
    }
    pthread_mutex_lock(&gStateMutex);
    pthread_mutex_lock(&gIOMutex);
    if (gIOClientCount == 0) {
        update_clock_ticks_per_frame(gSampleRate);
        gAnchorHostTime = mach_absolute_time();
        gNumberTimeStamps = 0;
        gPreviousTicks = 0.0;
        gTimeStampSeed += 1;
        memset(gRingBuffer, 0, sizeof(gRingBuffer));
        atomic_store_explicit(&gLastOutputEndSample, 0, memory_order_release);
        atomic_store_explicit(&gHasActiveWriter, 0, memory_order_release);
    }
    gIOClientCount += 1;
    pthread_mutex_unlock(&gIOMutex);
    pthread_mutex_unlock(&gStateMutex);
    return kAudioHardwareNoError;
}

static OSStatus PCDSP_StopIO(AudioServerPlugInDriverRef inDriver, AudioObjectID inDeviceObjectID, UInt32 inClientID) {
    (void)inClientID;
    if (inDriver != &gDriverInterfacePtr || inDeviceObjectID != kObjectID_Device) {
        return kAudioHardwareBadObjectError;
    }
    pthread_mutex_lock(&gStateMutex);
    pthread_mutex_lock(&gIOMutex);
    if (gIOClientCount > 0) {
        gIOClientCount -= 1;
    }
    if (gIOClientCount == 0) {
        memset(gRingBuffer, 0, sizeof(gRingBuffer));
        atomic_store_explicit(&gLastOutputEndSample, 0, memory_order_release);
        atomic_store_explicit(&gHasActiveWriter, 0, memory_order_release);
    }
    pthread_mutex_unlock(&gIOMutex);
    pthread_mutex_unlock(&gStateMutex);
    return kAudioHardwareNoError;
}

static OSStatus PCDSP_GetZeroTimeStamp(
    AudioServerPlugInDriverRef inDriver,
    AudioObjectID inDeviceObjectID,
    UInt32 inClientID,
    Float64* outSampleTime,
    UInt64* outHostTime,
    UInt64* outSeed
) {
    (void)inClientID;
    if (inDriver != &gDriverInterfacePtr || inDeviceObjectID != kObjectID_Device) {
        return kAudioHardwareBadObjectError;
    }

    pthread_mutex_lock(&gIOMutex);
    UInt64 now = mach_absolute_time();
    Float64 ticksPerPeriod = gHostTicksPerFrame * (Float64)kZeroTimeStampPeriod;
    if (ticksPerPeriod > 0.0 && now >= gAnchorHostTime) {
        UInt64 elapsed = now - gAnchorHostTime;
        UInt64 periods = (UInt64)((Float64)elapsed / ticksPerPeriod);
        if (periods > gNumberTimeStamps) {
            gNumberTimeStamps = periods;
            gPreviousTicks = (Float64)periods * ticksPerPeriod;
        }
    }
    *outSampleTime = (Float64)(gNumberTimeStamps * (UInt64)kZeroTimeStampPeriod);
    *outHostTime   = gAnchorHostTime + (UInt64)gPreviousTicks;
    *outSeed       = gTimeStampSeed;
    pthread_mutex_unlock(&gIOMutex);
    return kAudioHardwareNoError;
}

static OSStatus PCDSP_WillDoIOOperation(
    AudioServerPlugInDriverRef inDriver,
    AudioObjectID inDeviceObjectID,
    UInt32 inClientID,
    UInt32 inOperationID,
    Boolean* outWillDo,
    Boolean* outWillDoInPlace
) {
    (void)inClientID;
    if (inDriver != &gDriverInterfacePtr || inDeviceObjectID != kObjectID_Device) {
        return kAudioHardwareBadObjectError;
    }
    switch (inOperationID) {
        case kAudioServerPlugInIOOperationWriteMix:
        case kAudioServerPlugInIOOperationReadInput:
            *outWillDo = true;
            *outWillDoInPlace = true;
            break;
        default:
            *outWillDo = false;
            *outWillDoInPlace = true;
            break;
    }
    return kAudioHardwareNoError;
}

static OSStatus PCDSP_BeginIOOperation(
    AudioServerPlugInDriverRef inDriver,
    AudioObjectID inDeviceObjectID,
    UInt32 inClientID,
    UInt32 inOperationID,
    UInt32 inIOBufferFrameSize,
    const AudioServerPlugInIOCycleInfo* inIOCycleInfo
) {
    (void)inDriver; (void)inDeviceObjectID; (void)inClientID;
    (void)inOperationID; (void)inIOBufferFrameSize; (void)inIOCycleInfo;
    return kAudioHardwareNoError;
}

static OSStatus PCDSP_DoIOOperation(
    AudioServerPlugInDriverRef inDriver,
    AudioObjectID inDeviceObjectID,
    AudioObjectID inStreamObjectID,
    UInt32 inClientID,
    UInt32 inOperationID,
    UInt32 inIOBufferFrameSize,
    const AudioServerPlugInIOCycleInfo* inIOCycleInfo,
    void* ioMainBuffer,
    void* ioSecondaryBuffer
) {
    (void)inClientID; (void)ioSecondaryBuffer;
    if (inDriver != &gDriverInterfacePtr || inDeviceObjectID != kObjectID_Device) {
        return kAudioHardwareBadObjectError;
    }
    if (inStreamObjectID != kObjectID_Stream_Input && inStreamObjectID != kObjectID_Stream_Output) {
        return kAudioHardwareBadObjectError;
    }
    if (ioMainBuffer == NULL || inIOCycleInfo == NULL || inIOBufferFrameSize == 0) {
        return kAudioHardwareNoError;
    }

    Float32* buf = (Float32*)ioMainBuffer;
    UInt32 frames = inIOBufferFrameSize;
    if (frames > kRingBufferFrames) {
        frames = kRingBufferFrames;
    }

    if (inOperationID == kAudioServerPlugInIOOperationWriteMix) {
        Float64 outTime = inIOCycleInfo->mOutputTime.mSampleTime;
        uint64_t startSample = (outTime >= 0.0) ? (uint64_t)llround(outTime) : 0ULL;

        /* Single-writer gap zeroing: if writer paused and skipped forward, zero only the
         * skipped slots BEFORE writing new samples so ReadInput never races on gRingBuffer! */
        uint32_t hadWriter = atomic_load_explicit(&gHasActiveWriter, memory_order_relaxed);
        uint64_t prevEnd = atomic_load_explicit(&gLastOutputEndSample, memory_order_relaxed);
        if (hadWriter && startSample > prevEnd) {
            uint64_t gap = startSample - prevEnd;
            if (gap >= (uint64_t)kRingBufferFrames) {
                memset(gRingBuffer, 0, sizeof(gRingBuffer));
            } else {
                uint32_t gStart = (uint32_t)(prevEnd % kRingBufferFrames);
                uint32_t gFirst = kRingBufferFrames - gStart;
                if (gFirst > (uint32_t)gap) gFirst = (uint32_t)gap;
                uint32_t gSecond = (uint32_t)gap - gFirst;
                memset(&gRingBuffer[gStart * kNumChannels], 0, (size_t)gFirst * kNumChannels * sizeof(Float32));
                if (gSecond > 0) {
                    memset(&gRingBuffer[0], 0, (size_t)gSecond * kNumChannels * sizeof(Float32));
                }
            }
        }

        uint32_t ringStart = (uint32_t)(startSample % kRingBufferFrames);
        uint32_t firstPart = kRingBufferFrames - ringStart;
        if (firstPart > frames) firstPart = frames;
        uint32_t secondPart = frames - firstPart;

        Float32 outGain = atomic_load_explicit(&gOutMuted, memory_order_relaxed)
                              ? 0.0f
                              : scalar_to_linear_gain(atomic_load_explicit(&gOutVolumeScalar, memory_order_relaxed));

        if (outGain >= 0.9999f) {
            memcpy(&gRingBuffer[ringStart * kNumChannels], buf, (size_t)firstPart * kNumChannels * sizeof(Float32));
            if (secondPart > 0) {
                memcpy(&gRingBuffer[0], &buf[firstPart * kNumChannels], (size_t)secondPart * kNumChannels * sizeof(Float32));
            }
        } else if (outGain <= 0.0001f) {
            memset(&gRingBuffer[ringStart * kNumChannels], 0, (size_t)firstPart * kNumChannels * sizeof(Float32));
            if (secondPart > 0) {
                memset(&gRingBuffer[0], 0, (size_t)secondPart * kNumChannels * sizeof(Float32));
            }
        } else {
            for (UInt32 i = 0; i < firstPart * kNumChannels; ++i) {
                gRingBuffer[ringStart * kNumChannels + i] = buf[i] * outGain;
            }
            for (UInt32 i = 0; i < secondPart * kNumChannels; ++i) {
                gRingBuffer[i] = buf[firstPart * kNumChannels + i] * outGain;
            }
        }

        atomic_store_explicit(&gLastOutputEndSample, startSample + (uint64_t)frames, memory_order_release);
        atomic_store_explicit(&gHasActiveWriter, 1, memory_order_release);
    } else if (inOperationID == kAudioServerPlugInIOOperationReadInput) {
        Float64 inTime = inIOCycleInfo->mInputTime.mSampleTime;
        uint64_t startSample = (inTime >= 0.0) ? (uint64_t)llround(inTime) : 0ULL;
        uint32_t hasWriter = atomic_load_explicit(&gHasActiveWriter, memory_order_acquire);
        uint64_t lastWriteEnd = atomic_load_explicit(&gLastOutputEndSample, memory_order_acquire);
        uint32_t muted = atomic_load_explicit(&gInMuted, memory_order_relaxed) |
                         atomic_load_explicit(&gOutMuted, memory_order_relaxed);

        /* When no writer is active or playback has stopped past the read window, emit clean silence.
         * NEVER memset gRingBuffer from ReadInput (prevents concurrent Data Race with WriteMix!). */
        if (muted || !hasWriter || startSample >= lastWriteEnd ||
            (lastWriteEnd - startSample) > (uint64_t)kRingBufferFrames) {
            memset(buf, 0, (size_t)inIOBufferFrameSize * kNumChannels * sizeof(Float32));
            return kAudioHardwareNoError;
        }

        uint32_t ringStart = (uint32_t)(startSample % kRingBufferFrames);
        uint32_t firstPart = kRingBufferFrames - ringStart;
        if (firstPart > frames) firstPart = frames;
        uint32_t secondPart = frames - firstPart;

        Float32 inGain = scalar_to_linear_gain(atomic_load_explicit(&gInVolumeScalar, memory_order_relaxed));

        memcpy(buf, &gRingBuffer[ringStart * kNumChannels], (size_t)firstPart * kNumChannels * sizeof(Float32));
        if (secondPart > 0) {
            memcpy(&buf[firstPart * kNumChannels], &gRingBuffer[0], (size_t)secondPart * kNumChannels * sizeof(Float32));
        }

        if (inGain < 0.9999f) {
            for (UInt32 i = 0; i < frames * kNumChannels; ++i) {
                buf[i] *= inGain;
            }
        }
        /* Zero any frames beyond the latest written sample if reader buffer exceeds writer chunk */
        if (startSample + (uint64_t)frames > lastWriteEnd) {
            uint64_t validFrames = lastWriteEnd - startSample;
            if (validFrames < (uint64_t)inIOBufferFrameSize) {
                memset(&buf[validFrames * kNumChannels], 0,
                       (size_t)((uint64_t)inIOBufferFrameSize - validFrames) * kNumChannels * sizeof(Float32));
            }
        }
    }

    return kAudioHardwareNoError;
}

static OSStatus PCDSP_EndIOOperation(
    AudioServerPlugInDriverRef inDriver,
    AudioObjectID inDeviceObjectID,
    UInt32 inClientID,
    UInt32 inOperationID,
    UInt32 inIOBufferFrameSize,
    const AudioServerPlugInIOCycleInfo* inIOCycleInfo
) {
    (void)inDriver; (void)inDeviceObjectID; (void)inClientID;
    (void)inOperationID; (void)inIOBufferFrameSize; (void)inIOCycleInfo;
    return kAudioHardwareNoError;
}

/* ============================================================================
 * AudioServerPlugInDriverInterface Vtable
 * ============================================================================ */

static AudioServerPlugInDriverInterface gDriverInterface = {
    NULL,
    PCDSP_QueryInterface,
    PCDSP_AddRef,
    PCDSP_Release,
    PCDSP_Initialize,
    PCDSP_CreateDevice,
    PCDSP_DestroyDevice,
    PCDSP_AddDeviceClient,
    PCDSP_RemoveDeviceClient,
    PCDSP_PerformDeviceConfigurationChange,
    PCDSP_AbortDeviceConfigurationChange,
    PCDSP_HasProperty,
    PCDSP_IsPropertySettable,
    PCDSP_GetPropertyDataSize,
    PCDSP_GetPropertyData,
    PCDSP_SetPropertyData,
    PCDSP_StartIO,
    PCDSP_StopIO,
    PCDSP_GetZeroTimeStamp,
    PCDSP_WillDoIOOperation,
    PCDSP_BeginIOOperation,
    PCDSP_DoIOOperation,
    PCDSP_EndIOOperation,
};
