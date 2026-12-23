//! Android OpenSL ES real-time PCM output driving `crate::audio::AudioMixer`.

#![allow(non_camel_case_types, non_snake_case, dead_code)]

use std::ffi::c_void;
use std::ptr;
use std::sync::{Arc, Mutex};

use crate::audio::{AudioMixer, SoundEvent};

const SL_RESULT_SUCCESS: u32 = 0;
const SL_PLAYSTATE_PAUSED: u32 = 2;
const SL_PLAYSTATE_PLAYING: u32 = 3;
const SL_DATALOCATOR_OUTPUTMIX: u32 = 0x0000_0004;
const SL_DATALOCATOR_ANDROIDSIMPLEBUFFERQUEUE: u32 = 0x8000_07BD;
const SL_DATAFORMAT_PCM: u32 = 0x0000_0002;
const SL_PCMSAMPLEFORMAT_FIXED_16: u32 = 0x0010;
const SL_BYTEORDER_LITTLEENDIAN: u32 = 0x0000_0002;
const SL_SPEAKER_FRONT_CENTER: u32 = 0x0000_0004;
const SL_SAMPLINGRATE_22_05: u32 = 22_050_000;

const BUF_FRAMES: usize = 512;
const NUM_BUFS: usize = 2;

type SLresult = u32;
type SLuint32 = u32;
type SLboolean = u32;
type SLInterfaceID = *const c_void;

#[repr(C)]
struct SLDataLocator_OutputMix {
    locator_type: SLuint32,
    output_mix: *const *const SLObjectItf_,
}

#[repr(C)]
struct SLDataLocator_AndroidSimpleBufferQueue {
    locator_type: SLuint32,
    num_buffers: SLuint32,
}

#[repr(C)]
struct SLDataFormat_PCM {
    format_type: SLuint32,
    num_channels: SLuint32,
    samples_per_sec: SLuint32,
    bits_per_sample: SLuint32,
    container_size: SLuint32,
    channel_mask: SLuint32,
    endianness: SLuint32,
}

#[repr(C)]
struct SLDataSource {
    locator: *mut c_void,
    format: *mut c_void,
}

#[repr(C)]
struct SLDataSink {
    locator: *mut c_void,
    format: *mut c_void,
}

#[repr(C)]
struct SLObjectItf_ {
    Realize: unsafe extern "C" fn(*const *const SLObjectItf_, SLboolean) -> SLresult,
    Resume: unsafe extern "C" fn(*const *const SLObjectItf_, SLboolean) -> SLresult,
    GetState: unsafe extern "C" fn(*const *const SLObjectItf_, *mut SLuint32) -> SLresult,
    GetInterface: unsafe extern "C" fn(
        *const *const SLObjectItf_,
        SLInterfaceID,
        *mut *mut c_void,
    ) -> SLresult,
    RegisterCallback: *const c_void,
    AbortAsyncOperation: *const c_void,
    Destroy: unsafe extern "C" fn(*const *const SLObjectItf_),
    SetPriority: *const c_void,
    GetPriority: *const c_void,
    SetLossOfControlInterfaces: *const c_void,
}

#[repr(C)]
struct SLEngineItf_ {
    CreateLEDDevice: *const c_void,
    CreateVibraDevice: *const c_void,
    CreateAudioPlayer: unsafe extern "C" fn(
        *const *const SLEngineItf_,
        *mut *const *const SLObjectItf_,
        *mut SLDataSource,
        *mut SLDataSink,
        SLuint32,
        *const SLInterfaceID,
        *const SLboolean,
    ) -> SLresult,
    CreateAudioRecorder: *const c_void,
    CreateMidiPlayer: *const c_void,
    CreateListener: *const c_void,
    Create3DGroup: *const c_void,
    CreateOutputMix: unsafe extern "C" fn(
        *const *const SLEngineItf_,
        *mut *const *const SLObjectItf_,
        SLuint32,
        *const SLInterfaceID,
        *const SLboolean,
    ) -> SLresult,
}

#[repr(C)]
struct SLPlayItf_ {
    SetPlayState: unsafe extern "C" fn(*const *const SLPlayItf_, SLuint32) -> SLresult,
    GetPlayState: *const c_void,
    GetDuration: *const c_void,
    GetPosition: *const c_void,
    RegisterCallback: *const c_void,
    SetCallbackEventsMask: *const c_void,
    GetCallbackEventsMask: *const c_void,
    SetMarkerPosition: *const c_void,
    ClearMarkerPosition: *const c_void,
    GetMarkerPosition: *const c_void,
    SetPositionUpdatePeriod: *const c_void,
    GetPositionUpdatePeriod: *const c_void,
}

type slAndroidSimpleBufferQueueCallback =
    Option<unsafe extern "C" fn(*const *const SLAndroidSimpleBufferQueueItf_, *mut c_void)>;

#[repr(C)]
struct SLAndroidSimpleBufferQueueItf_ {
    Enqueue: unsafe extern "C" fn(
        *const *const SLAndroidSimpleBufferQueueItf_,
        *const c_void,
        SLuint32,
    ) -> SLresult,
    Clear: *const c_void,
    GetState: *const c_void,
    RegisterCallback: unsafe extern "C" fn(
        *const *const SLAndroidSimpleBufferQueueItf_,
        slAndroidSimpleBufferQueueCallback,
        *mut c_void,
    ) -> SLresult,
}

#[link(name = "OpenSLES")]
extern "C" {
    fn slCreateEngine(
        engine: *mut *const *const SLObjectItf_,
        num_options: SLuint32,
        engine_options: *const c_void,
        num_interfaces: SLuint32,
        interface_ids: *const SLInterfaceID,
        interface_required: *const SLboolean,
    ) -> SLresult;
    static SL_IID_ENGINE: SLInterfaceID;
    static SL_IID_PLAY: SLInterfaceID;
    static SL_IID_BUFFERQUEUE: SLInterfaceID;
}

struct QueueCtx {
    mixer: Arc<Mutex<AudioMixer>>,
    buffers: [[i16; BUF_FRAMES]; NUM_BUFS],
    next: usize,
}

unsafe extern "C" fn buffer_callback(
    bq: *const *const SLAndroidSimpleBufferQueueItf_,
    context: *mut c_void,
) {
    if context.is_null() || bq.is_null() {
        return;
    }
    let ctx = &mut *(context as *mut QueueCtx);
    let idx = ctx.next;
    ctx.next = (ctx.next + 1) % NUM_BUFS;
    if let Ok(mut mixer) = ctx.mixer.lock() {
        mixer.render_i16(&mut ctx.buffers[idx]);
    } else {
        ctx.buffers[idx].fill(0);
    }
    let _ = ((**bq).Enqueue)(
        bq,
        ctx.buffers[idx].as_ptr() as *const c_void,
        (BUF_FRAMES * 2) as SLuint32,
    );
}

pub struct AudioPlayer {
    engine_obj: *const *const SLObjectItf_,
    mix_obj: *const *const SLObjectItf_,
    player_obj: *const *const SLObjectItf_,
    play_itf: *const *const SLPlayItf_,
    mixer: Arc<Mutex<AudioMixer>>,
    ctx: *mut QueueCtx,
}

unsafe impl Send for AudioPlayer {}

impl AudioPlayer {
    pub fn new() -> Option<Self> {
        unsafe {
            let mut engine_obj: *const *const SLObjectItf_ = ptr::null();
            if slCreateEngine(&mut engine_obj, 0, ptr::null(), 0, ptr::null(), ptr::null())
                != SL_RESULT_SUCCESS
                || engine_obj.is_null()
            {
                return None;
            }
            if ((**engine_obj).Realize)(engine_obj, 0) != SL_RESULT_SUCCESS {
                ((**engine_obj).Destroy)(engine_obj);
                return None;
            }
            let mut engine_ptr: *mut c_void = ptr::null_mut();
            if ((**engine_obj).GetInterface)(engine_obj, SL_IID_ENGINE, &mut engine_ptr)
                != SL_RESULT_SUCCESS
                || engine_ptr.is_null()
            {
                ((**engine_obj).Destroy)(engine_obj);
                return None;
            }
            let engine_itf = engine_ptr as *const *const SLEngineItf_;

            let mut mix_obj: *const *const SLObjectItf_ = ptr::null();
            if ((**engine_itf).CreateOutputMix)(engine_itf, &mut mix_obj, 0, ptr::null(), ptr::null())
                != SL_RESULT_SUCCESS
                || mix_obj.is_null()
            {
                ((**engine_obj).Destroy)(engine_obj);
                return None;
            }
            if ((**mix_obj).Realize)(mix_obj, 0) != SL_RESULT_SUCCESS {
                ((**mix_obj).Destroy)(mix_obj);
                ((**engine_obj).Destroy)(engine_obj);
                return None;
            }

            let mut loc_bq = SLDataLocator_AndroidSimpleBufferQueue {
                locator_type: SL_DATALOCATOR_ANDROIDSIMPLEBUFFERQUEUE,
                num_buffers: NUM_BUFS as SLuint32,
            };
            let mut fmt_pcm = SLDataFormat_PCM {
                format_type: SL_DATAFORMAT_PCM,
                num_channels: 1,
                samples_per_sec: SL_SAMPLINGRATE_22_05,
                bits_per_sample: SL_PCMSAMPLEFORMAT_FIXED_16,
                container_size: SL_PCMSAMPLEFORMAT_FIXED_16,
                channel_mask: SL_SPEAKER_FRONT_CENTER,
                endianness: SL_BYTEORDER_LITTLEENDIAN,
            };
            let mut src = SLDataSource {
                locator: &mut loc_bq as *mut _ as *mut c_void,
                format: &mut fmt_pcm as *mut _ as *mut c_void,
            };
            let mut loc_mix = SLDataLocator_OutputMix {
                locator_type: SL_DATALOCATOR_OUTPUTMIX,
                output_mix: mix_obj,
            };
            let mut sink = SLDataSink {
                locator: &mut loc_mix as *mut _ as *mut c_void,
                format: ptr::null_mut(),
            };
            let ids = [SL_IID_BUFFERQUEUE];
            let req = [1u32];

            let mut player_obj: *const *const SLObjectItf_ = ptr::null();
            if ((**engine_itf).CreateAudioPlayer)(
                engine_itf,
                &mut player_obj,
                &mut src,
                &mut sink,
                1,
                ids.as_ptr(),
                req.as_ptr(),
            ) != SL_RESULT_SUCCESS
                || player_obj.is_null()
            {
                ((**mix_obj).Destroy)(mix_obj);
                ((**engine_obj).Destroy)(engine_obj);
                return None;
            }
            if ((**player_obj).Realize)(player_obj, 0) != SL_RESULT_SUCCESS {
                ((**player_obj).Destroy)(player_obj);
                ((**mix_obj).Destroy)(mix_obj);
                ((**engine_obj).Destroy)(engine_obj);
                return None;
            }

            let mut play_ptr: *mut c_void = ptr::null_mut();
            let mut bq_ptr: *mut c_void = ptr::null_mut();
            if ((**player_obj).GetInterface)(player_obj, SL_IID_PLAY, &mut play_ptr)
                != SL_RESULT_SUCCESS
                || ((**player_obj).GetInterface)(player_obj, SL_IID_BUFFERQUEUE, &mut bq_ptr)
                    != SL_RESULT_SUCCESS
                || play_ptr.is_null()
                || bq_ptr.is_null()
            {
                ((**player_obj).Destroy)(player_obj);
                ((**mix_obj).Destroy)(mix_obj);
                ((**engine_obj).Destroy)(engine_obj);
                return None;
            }
            let play_itf = play_ptr as *const *const SLPlayItf_;
            let bq_itf = bq_ptr as *const *const SLAndroidSimpleBufferQueueItf_;

            let mixer = Arc::new(Mutex::new(AudioMixer::new()));
            let ctx = Box::into_raw(Box::new(QueueCtx {
                mixer: Arc::clone(&mixer),
                buffers: [[0i16; BUF_FRAMES]; NUM_BUFS],
                next: 0,
            }));

            let _ = ((**bq_itf).RegisterCallback)(
                bq_itf,
                Some(buffer_callback),
                ctx as *mut c_void,
            );
            let _ = ((**play_itf).SetPlayState)(play_itf, SL_PLAYSTATE_PLAYING);

            // Prime both ping-pong buffers with silence
            for i in 0..NUM_BUFS {
                let _ = ((**bq_itf).Enqueue)(
                    bq_itf,
                    (*ctx).buffers[i].as_ptr() as *const c_void,
                    (BUF_FRAMES * 2) as SLuint32,
                );
            }

            Some(Self {
                engine_obj,
                mix_obj,
                player_obj,
                play_itf,
                mixer,
                ctx,
            })
        }
    }

    pub fn play(&self, event: SoundEvent) {
        if let Ok(mut m) = self.mixer.lock() {
            m.play(event);
        }
    }

    pub fn set_settings(&self, settings: crate::config::AudioSettings) {
        if let Ok(mut m) = self.mixer.lock() {
            m.set_settings(settings);
        }
    }

    pub fn set_ambient_enabled(&self, enabled: bool) {
        if let Ok(mut m) = self.mixer.lock() {
            m.set_ambient_enabled(enabled);
        }
    }

    pub fn pause(&self, paused: bool) {
        unsafe {
            let state = if paused { SL_PLAYSTATE_PAUSED } else { SL_PLAYSTATE_PLAYING };
            let _ = ((**self.play_itf).SetPlayState)(self.play_itf, state);
        }
    }
}

impl Drop for AudioPlayer {
    fn drop(&mut self) {
        unsafe {
            let _ = ((**self.play_itf).SetPlayState)(self.play_itf, SL_PLAYSTATE_PAUSED);
            ((**self.player_obj).Destroy)(self.player_obj);
            ((**self.mix_obj).Destroy)(self.mix_obj);
            ((**self.engine_obj).Destroy)(self.engine_obj);
            if !self.ctx.is_null() {
                drop(Box::from_raw(self.ctx));
            }
        }
    }
}
