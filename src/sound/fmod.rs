#![allow(non_camel_case_types)]
extern crate libc;
use libc::{c_char, c_int, c_uint, c_void};

pub type FMOD_STUDIO_SYSTEM = *mut c_void;
pub type FMOD_DSP = *mut c_void;
pub type FMOD_CHANNELGROUP = *mut c_void;
pub const FMOD_DSP_TYPE_LOWPASS: c_int = 3;
pub const FMOD_DSP_LOWPASS_CUTOFF: c_int = 0;
pub const FMOD_STUDIO_PLAYBACK_STOPPED: c_int = 2;
pub type FMOD_SYSTEM = *mut c_void;
pub const FMOD_STUDIO_EVENT_PROPERTY_CHANNELPRIORITY: c_int = 0;
pub type FMOD_STUDIO_BANK = *mut c_void;
pub type FMOD_STUDIO_EVENTDESCRIPTION = *mut c_void;
pub type FMOD_RESULT = c_int;
pub const FMOD_STUDIO_INIT_NORMAL: u32 = 0;
pub const FMOD_INIT_NORMAL: u32 = 0;
pub const FMOD_VERSION: u32 = 0x00020214;
pub type FMOD_STUDIO_EVENTINSTANCE = *mut libc::c_void;
// pub const FMOD_DEBUG_LEVEL_LOG: u32 = 0x00000001;

#[repr(C)]
pub enum FMOD_STUDIO_STOP_MODE {
    FMOD_STUDIO_STOP_IMMEDIATE = 1,
    // FMOD_STUDIO_STOP_ALLOWFADEOUT = 2,
}

#[repr(C)]
#[derive(Debug)]
pub struct FMOD_VECTOR {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

#[repr(C)]
#[derive(Debug)]
pub struct FMOD_3D_ATTRIBUTES {
    pub position: FMOD_VECTOR,
    pub velocity: FMOD_VECTOR,
    pub forward: FMOD_VECTOR,
    pub up: FMOD_VECTOR,
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
#[link(name = "fmod")]
extern "C" {
    pub fn FMOD_System_CreateDSPByType(
        core: FMOD_SYSTEM,
        kind: c_int,
        dsp: *mut FMOD_DSP,
    ) -> FMOD_RESULT;
    pub fn FMOD_ChannelGroup_AddDSP(
        group: FMOD_CHANNELGROUP,
        index: c_int,
        dsp: FMOD_DSP,
    ) -> FMOD_RESULT;
    pub fn FMOD_ChannelGroup_RemoveDSP(group: FMOD_CHANNELGROUP, dsp: FMOD_DSP) -> FMOD_RESULT;
    pub fn FMOD_DSP_SetParameterFloat(dsp: FMOD_DSP, index: c_int, value: f32) -> FMOD_RESULT;
    pub fn FMOD_DSP_Release(dsp: FMOD_DSP) -> FMOD_RESULT;
    pub fn FMOD_System_SetSoftwareChannels(system: FMOD_SYSTEM, channels: c_int) -> FMOD_RESULT;
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
#[link(name = "fmodstudio")]
extern "C" {
    pub fn FMOD_Studio_EventInstance_SetVolume(
        instance: FMOD_STUDIO_EVENTINSTANCE,
        gain: f32,
    ) -> FMOD_RESULT;
    pub fn FMOD_Studio_EventInstance_GetPlaybackState(
        instance: FMOD_STUDIO_EVENTINSTANCE,
        state: *mut c_int,
    ) -> FMOD_RESULT;
    pub fn FMOD_Studio_EventInstance_GetChannelGroup(
        instance: FMOD_STUDIO_EVENTINSTANCE,
        group: *mut FMOD_CHANNELGROUP,
    ) -> FMOD_RESULT;
    pub fn FMOD_Studio_System_GetCoreSystem(
        system: FMOD_STUDIO_SYSTEM,
        core: *mut FMOD_SYSTEM,
    ) -> FMOD_RESULT;

    pub fn FMOD_Studio_EventInstance_SetProperty(
        event: FMOD_STUDIO_EVENTINSTANCE,
        property: c_int,
        value: f32,
    ) -> FMOD_RESULT;

    // pub fn FMOD_Debug_Initialize(flags: u32, mode: u32, file: *const c_char) -> FMOD_RESULT;

    pub fn FMOD_Studio_System_Update(system: FMOD_STUDIO_SYSTEM) -> FMOD_RESULT;

    pub fn FMOD_Studio_System_Create(
        system: *mut FMOD_STUDIO_SYSTEM,
        headerversion: c_uint,
    ) -> FMOD_RESULT;

    pub fn FMOD_Studio_System_Initialize(
        system: FMOD_STUDIO_SYSTEM,
        maxchannels: libc::c_int,
        studioflags: libc::c_uint,
        studioextraflags: libc::c_uint,
        extradriverdata: *mut c_void,
    ) -> FMOD_RESULT;

    pub fn FMOD_Studio_System_LoadBankFile(
        system: FMOD_STUDIO_SYSTEM,
        filename: *const c_char,
        flags: c_int,
        bank: *mut FMOD_STUDIO_BANK,
    ) -> FMOD_RESULT;

    pub fn FMOD_Studio_System_GetEvent(
        system: FMOD_STUDIO_SYSTEM,
        path: *const c_char,
        event: *mut FMOD_STUDIO_EVENTDESCRIPTION,
    ) -> FMOD_RESULT;

    pub fn FMOD_Studio_EventDescription_CreateInstance(
        eventDescription: FMOD_STUDIO_EVENTDESCRIPTION,
        eventInstance: *mut FMOD_STUDIO_EVENTINSTANCE,
    ) -> FMOD_RESULT;

    pub fn FMOD_Studio_EventInstance_Start(eventInstance: FMOD_STUDIO_EVENTINSTANCE)
        -> FMOD_RESULT;

    pub fn FMOD_Studio_EventInstance_Release(
        eventInstance: FMOD_STUDIO_EVENTINSTANCE,
    ) -> FMOD_RESULT;

    pub fn FMOD_Studio_EventInstance_Stop(
        eventInstance: FMOD_STUDIO_EVENTINSTANCE,
        mode: FMOD_STUDIO_STOP_MODE,
    ) -> FMOD_RESULT;

    pub fn FMOD_Studio_EventInstance_SetParameterByName(
        event: FMOD_STUDIO_EVENTINSTANCE,
        name: *const c_char,
        value: f32,
        ignoreseekspeed: u8,
    ) -> FMOD_RESULT;

    pub fn FMOD_Studio_EventDescription_LoadSampleData(
        description: FMOD_STUDIO_EVENTDESCRIPTION,
    ) -> FMOD_RESULT;

    //
    // 3D stuff
    //
    pub fn FMOD_Studio_EventInstance_Set3DAttributes(
        event: FMOD_STUDIO_EVENTINSTANCE,
        attributes: *const FMOD_3D_ATTRIBUTES,
    ) -> FMOD_RESULT;

    pub fn FMOD_Studio_System_SetListenerAttributes(
        system: FMOD_STUDIO_SYSTEM,
        listener: c_int,
        attributes: *const FMOD_3D_ATTRIBUTES,
        attenuationposition: *const FMOD_VECTOR,
    ) -> FMOD_RESULT;

    // pub fn FMOD_Studio_EventDescription_GetInstanceCount(
    //     eventDescription: FMOD_STUDIO_EVENTDESCRIPTION,
    //     count: *mut libc::c_int,
    // ) -> FMOD_RESULT;
}
