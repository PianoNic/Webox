//! Microphone mute and deafen, as Discord's self panel has them: one state for the self panel, the call window, the dock
//! and the mute shortcut. Mute toggles the microphone. Deafen ("full mute") silences the speaker output and mutes the
//! microphone; undeafening brings the microphone back to what it was before. Unmuting while deafened undeafens too. Both
//! are kept in the settings (`voice_muted`, `voice_deafened`, `voice_muted_before_deafen`), so a call starts muted or deafened,
//! and a running call follows at once (`CallReq::Mute`, `CallReq::Volume`).
use super::*;

/// The voice state.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Voice { pub muted: bool, pub deafened: bool, pub muted_before_deafen: bool }

impl Voice {
    pub(crate) fn load(s: &serde_json::Value) -> Voice {
        let b = |k: &str| s[k].as_bool().unwrap_or(false);
        let deafened = b("voice_deafened");
        Voice { muted: b("voice_muted") || deafened, deafened, muted_before_deafen: b("voice_muted_before_deafen") }
    }
    pub(crate) fn store(&self, s: &mut serde_json::Value) {
        s["voice_muted"] = self.muted.into(); s["voice_deafened"] = self.deafened.into(); s["voice_muted_before_deafen"] = self.muted_before_deafen.into();
    }
    /// The microphone button: mute or unmute; unmuting while deafened also undeafens.
    pub(crate) fn toggle_mute(self) -> Voice {
        if self.deafened { Voice::default() } else { Voice { muted: !self.muted, ..self } }
    }
    /// The headphones button: deafen (the microphone muted too, its state remembered) or undeafen (the microphone as before).
    pub(crate) fn toggle_deafen(self) -> Voice {
        if self.deafened { Voice { muted: self.muted_before_deafen, deafened: false, muted_before_deafen: false } }
        else { Voice { muted: true, deafened: true, muted_before_deafen: self.muted } }
    }
    /// The playback volume a call uses: silent while deafened.
    pub(crate) fn volume(&self, chosen: f32) -> f32 { if self.deafened { 0.0 } else { chosen } }
}

impl App {
    /// The voice state (the microphone as the call has it, deafen from the settings).
    pub(crate) fn voice(&self) -> Voice {
        let saved = Voice::load(&self.settings);
        Voice { muted: self.call.muted, ..saved }
    }

    /// Makes `v` the voice state: saved, applied to a running call, with the theme's mute / unmute sound outside a call (a
    /// call plays its own cue).
    pub(crate) fn set_voice(&mut self, v: Voice) {
        let before = self.voice();
        if v == before { return }
        v.store(&mut self.settings);
        if self.shot.is_none() { system::save_settings(&self.cfg, &self.settings); }
        self.call.muted = v.muted;
        let live = self.call.cur.as_ref().is_some_and(|c| c.ended_at.is_none());
        let volume = v.volume(self.choice().volume);
        if let Some(c) = &self.client {
            if v.muted != before.muted { c.req(Req::Call(CallReq::Mute(v.muted))); }
            if v.deafened != before.deafened && live { c.req(Req::Call(CallReq::Volume(volume))); }
        }
        if !live && v.muted != before.muted && self.shot.is_none() && !self.call.sample {
            let p = self.prefs();
            if p.call_sounds { if let Some(pcm) = sounds::for_event(if v.muted { "call.muted" } else { "call.unmuted" }, "") { let out = self.choice().output; self.play_pcm_once(&pcm, &out, false, p.ringer_volume); } }
        }
    }
    pub(crate) fn toggle_mic_mute(&mut self) { let v = self.voice().toggle_mute(); self.set_voice(v); }
    pub(crate) fn toggle_deafen(&mut self) { let v = self.voice().toggle_deafen(); self.set_voice(v); }

    /// The device choice a call starts with: the saved one, silent while deafened. Also tells the cloud thread the
    /// microphone's state first, so the call is joined muted when it should be.
    pub(crate) fn call_choice(&mut self) -> Choice {
        let v = self.voice();
        if let Some(c) = &self.client { c.req(Req::Call(CallReq::Mute(v.muted))); }
        let mut c = self.choice();
        c.volume = v.volume(c.volume);
        c
    }

    /// After a call: the microphone as saved (someone may have muted us in the call).
    pub(crate) fn voice_after_call(&mut self) { self.call.muted = Voice::load(&self.settings).muted; }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deafen_mutes_and_undeafen_restores_the_microphone() {
        let open = Voice::default();
        let deaf = open.toggle_deafen();
        assert_eq!((deaf.muted, deaf.deafened), (true, true));
        assert_eq!(deaf.toggle_deafen(), open, "undeafen: the microphone open again");
        let muted = open.toggle_mute();
        assert!(muted.muted && !muted.deafened);
        assert_eq!(muted.toggle_deafen().toggle_deafen(), muted, "muted before: still muted after");
        // Unmuting while deafened undeafens too (Discord).
        assert_eq!(muted.toggle_deafen().toggle_mute(), open);
        assert_eq!(deaf.volume(0.8), 0.0);
        assert_eq!(open.volume(0.8), 0.8);
    }

    #[test]
    fn the_voice_state_is_kept_in_the_settings() {
        let mut s = serde_json::json!({});
        let v = Voice::default().toggle_mute().toggle_deafen();
        v.store(&mut s);
        assert_eq!(Voice::load(&s), v);
        assert_eq!(Voice::load(&serde_json::json!({})), Voice::default());
        // A deafened state always has the microphone muted.
        assert!(Voice::load(&serde_json::json!({"voice_deafened": true})).muted);
    }
}
