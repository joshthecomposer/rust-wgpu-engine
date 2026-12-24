use super::fmod::*;
use std::{collections::HashMap, ptr::null_mut};

#[derive(Default)]
pub(super) struct Filters {
    attached: HashMap<FMOD_STUDIO_EVENTINSTANCE, FMOD_DSP>,
    shots: Vec<(FMOD_STUDIO_EVENTINSTANCE, f32)>,
}

pub(super) fn set_gain(instance: FMOD_STUDIO_EVENTINSTANCE, amount: f32) {
    unsafe {
        FMOD_Studio_EventInstance_SetVolume(instance, 1.0 - 0.8 * amount);
    }
}

impl Filters {
    pub fn track(&mut self, instance: FMOD_STUDIO_EVENTINSTANCE, amount: f32) {
        self.shots.push((instance, amount));
    }

    // Studio builds channel groups asynchronously. Keep blocked one-shots alive
    // until playback ends, retrying attachment once the mixer has a group.
    pub fn poll(&mut self, system: FMOD_STUDIO_SYSTEM) {
        let mut shots = std::mem::take(&mut self.shots);
        shots.retain(|&(instance, amount)| unsafe {
            let mut state = 0;
            if FMOD_Studio_EventInstance_GetPlaybackState(instance, &mut state) != 0
                || state == FMOD_STUDIO_PLAYBACK_STOPPED
            {
                self.remove(instance);
                FMOD_Studio_EventInstance_Release(instance);
                return false;
            }
            if !self.attached.contains_key(&instance) {
                self.low_pass(system, instance, amount);
            }
            true
        });
        self.shots = shots;
    }

    pub fn update(
        &mut self,
        system: FMOD_STUDIO_SYSTEM,
        instance: FMOD_STUDIO_EVENTINSTANCE,
        amount: f32,
    ) {
        if amount < 0.001 {
            set_gain(instance, 0.0);
            self.remove(instance);
        } else {
            set_gain(instance, amount);
            self.low_pass(system, instance, amount);
        }
    }

    fn low_pass(
        &mut self,
        system: FMOD_STUDIO_SYSTEM,
        instance: FMOD_STUDIO_EVENTINSTANCE,
        amount: f32,
    ) {
        let cutoff = 20000.0 * 0.04_f32.powf(amount);
        unsafe {
            if let Some(&dsp) = self.attached.get(&instance) {
                FMOD_DSP_SetParameterFloat(dsp, FMOD_DSP_LOWPASS_CUTOFF, cutoff);
                return;
            }
            let mut group = null_mut();
            let mut core = null_mut();
            let mut dsp = null_mut();
            if FMOD_Studio_EventInstance_GetChannelGroup(instance, &mut group) != 0
                || group.is_null()
                || FMOD_Studio_System_GetCoreSystem(system, &mut core) != 0
                || FMOD_System_CreateDSPByType(core, FMOD_DSP_TYPE_LOWPASS, &mut dsp) != 0
            {
                return;
            }
            if FMOD_DSP_SetParameterFloat(dsp, FMOD_DSP_LOWPASS_CUTOFF, cutoff) != 0
                || FMOD_ChannelGroup_AddDSP(group, 0, dsp) != 0
            {
                FMOD_DSP_Release(dsp);
                return;
            }
            self.attached.insert(instance, dsp);
        }
    }

    pub fn remove(&mut self, instance: FMOD_STUDIO_EVENTINSTANCE) {
        if let Some(dsp) = self.attached.remove(&instance) {
            unsafe {
                let mut group = null_mut();
                if FMOD_Studio_EventInstance_GetChannelGroup(instance, &mut group) == 0
                    && !group.is_null()
                {
                    FMOD_ChannelGroup_RemoveDSP(group, dsp);
                }
                FMOD_DSP_Release(dsp);
            }
        }
    }

    pub fn stop_all(&mut self) {
        while let Some((instance, _)) = self.shots.pop() {
            self.remove(instance);
            unsafe {
                FMOD_Studio_EventInstance_Stop(
                    instance,
                    FMOD_STUDIO_STOP_MODE::FMOD_STUDIO_STOP_IMMEDIATE,
                );
                FMOD_Studio_EventInstance_Release(instance);
            }
        }
    }
}
