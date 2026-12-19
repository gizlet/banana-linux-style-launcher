//! Background audio etiquette (`/run/gizlet/app.sock`), BananaOS MIT pixel UI SFX,
//! and an optional original 8-bit chiptune handheld menu BGM synthesized on demand.

use raylib_sys as rl;
use serde::{Deserialize, Serialize};
use std::ffi::CString;
use std::io::{BufRead, BufReader};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum SoundPref {
    #[default]
    Auto,
    On,
    Off,
}

impl SoundPref {
    pub fn next(self) -> Self {
        match self {
            Self::Auto => Self::On,
            Self::On => Self::Off,
            Self::Off => Self::Auto,
        }
    }

    pub fn is_enabled(self, profile_ui_sounds: bool) -> bool {
        match self {
            Self::Auto => profile_ui_sounds,
            Self::On => true,
            Self::Off => false,
        }
    }
}

/// Watches `/run/gizlet/app.sock` for `other-audio on/off` so the launcher lowers
/// its own SFX and pauses optional menu BGM while a background media app plays.
#[derive(Clone, Default)]
pub struct OtherAudio(Arc<AtomicBool>);

impl OtherAudio {
    pub fn start() -> Self {
        let other = Self::default();
        let flag = other.0.clone();
        let path = std::env::var_os("GIZLET_APP_SOCKET")
            .filter(|p| !p.is_empty())
            .map_or_else(|| PathBuf::from("/run/gizlet/app.sock"), PathBuf::from);
        std::thread::spawn(move || {
            let Ok(stream) = UnixStream::connect(path) else {
                return;
            };
            for line in BufReader::new(stream).lines() {
                match line.as_deref() {
                    Ok("other-audio on") => flag.store(true, Ordering::Relaxed),
                    Ok("other-audio off") => flag.store(false, Ordering::Relaxed),
                    Ok(_) => {}
                    Err(_) => break,
                }
            }
        });
        other
    }

    pub fn playing(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cue {
    Scroll,
    Select,
    Back,
    Fav,
    Insert,
    Notify,
    Ready,
}

impl Cue {
    fn filename(self) -> &'static str {
        match self {
            Self::Scroll => "scroll.wav",
            Self::Select => "select.wav",
            Self::Back => "back.wav",
            Self::Fav => "fav.wav",
            Self::Insert => "insert.wav",
            Self::Notify => "notify.wav",
            Self::Ready => "ready.wav",
        }
    }
}

pub struct SoundBank {
    ready: bool,
    scroll: Option<rl::Sound>,
    select: Option<rl::Sound>,
    back: Option<rl::Sound>,
    fav: Option<rl::Sound>,
    insert: Option<rl::Sound>,
    notify: Option<rl::Sound>,
    ready_sfx: Option<rl::Sound>,
    /// Keep the in-memory WAV buffer alive as long as `bgm_music` streams from it.
    bgm_wav: Option<Vec<u8>>,
    bgm_music: Option<rl::Music>,
    bgm_playing: bool,
}

impl SoundBank {
    pub fn load(sounds_dir: &Path, enabled: bool) -> Self {
        if !enabled {
            return Self::silent();
        }
        unsafe {
            rl::InitAudioDevice();
            if !rl::IsAudioDeviceReady() {
                return Self::silent();
            }
        }
        let load = |cue: Cue| -> Option<rl::Sound> {
            let path = sounds_dir.join(cue.filename());
            let cpath = CString::new(path.to_string_lossy().as_bytes()).ok()?;
            let s = unsafe { rl::LoadSound(cpath.as_ptr()) };
            (s.frameCount > 0).then_some(s)
        };
        Self {
            ready: true,
            scroll: load(Cue::Scroll),
            select: load(Cue::Select),
            back: load(Cue::Back),
            fav: load(Cue::Fav),
            insert: load(Cue::Insert),
            notify: load(Cue::Notify),
            ready_sfx: load(Cue::Ready),
            bgm_wav: None,
            bgm_music: None,
            bgm_playing: false,
        }
    }

    pub fn silent() -> Self {
        Self {
            ready: false,
            scroll: None,
            select: None,
            back: None,
            fav: None,
            insert: None,
            notify: None,
            ready_sfx: None,
            bgm_wav: None,
            bgm_music: None,
            bgm_playing: false,
        }
    }

    pub fn play(&self, cue: Cue, enabled: bool, other_audio: bool) {
        if !self.ready || !enabled {
            return;
        }
        let sound = match cue {
            Cue::Scroll => self.scroll,
            Cue::Select => self.select,
            Cue::Back => self.back,
            Cue::Fav => self.fav,
            Cue::Insert => self.insert,
            Cue::Notify => self.notify,
            Cue::Ready => self.ready_sfx,
        };
        if let Some(s) = sound {
            unsafe {
                rl::SetSoundVolume(s, if other_audio { 0.25 } else { 0.65 });
                rl::PlaySound(s);
            }
        }
    }

    /// Updates optional 8-bit menu BGM, lazily synthesizing on first enable and
    /// automatically pausing whenever another app plays background audio.
    pub fn update_bgm(&mut self, want_bgm: bool, other_audio: bool) {
        if !self.ready {
            return;
        }
        let should_play = want_bgm && !other_audio;
        if should_play && self.bgm_music.is_none() {
            let wav = synthesize_menu_bgm_wav();
            let music = unsafe {
                let mut m =
                    rl::LoadMusicStreamFromMemory(c".wav".as_ptr(), wav.as_ptr(), wav.len() as i32);
                m.looping = true;
                m
            };
            if music.frameCount > 0 {
                self.bgm_wav = Some(wav);
                self.bgm_music = Some(music);
            }
        }
        let Some(music) = self.bgm_music else {
            return;
        };
        unsafe {
            if should_play {
                if !self.bgm_playing {
                    rl::SetMusicVolume(music, 0.22);
                    rl::PlayMusicStream(music);
                    self.bgm_playing = true;
                }
                rl::UpdateMusicStream(music);
            } else if self.bgm_playing {
                rl::PauseMusicStream(music);
                self.bgm_playing = false;
            }
        }
    }

    pub fn unload(&mut self) {
        if !self.ready {
            return;
        }
        if let Some(music) = self.bgm_music.take() {
            unsafe {
                rl::StopMusicStream(music);
                rl::UnloadMusicStream(music);
            }
        }
        self.bgm_wav = None;
        self.bgm_playing = false;
        for slot in [
            &mut self.scroll,
            &mut self.select,
            &mut self.back,
            &mut self.fav,
            &mut self.insert,
            &mut self.notify,
            &mut self.ready_sfx,
        ] {
            if let Some(s) = slot.take() {
                unsafe { rl::UnloadSound(s) };
            }
        }
        unsafe { rl::CloseAudioDevice() };
        self.ready = false;
    }
}

fn midi_hz(note: i32) -> f32 {
    440.0 * 2.0_f32.powf((note - 69) as f32 / 12.0)
}

fn triangle_wave(phase: f32) -> f32 {
    let p = phase.fract();
    if p < 0.25 {
        p * 4.0
    } else if p < 0.75 {
        2.0 - p * 4.0
    } else {
        p * 4.0 - 4.0
    }
}

fn soft_pulse(phase: f32, duty: f32) -> f32 {
    // Band-softened pulse (pulse + gentle sine blend) so handheld speakers sound warm, never harsh.
    let p = phase.fract();
    let sq = if p < duty { 0.85 } else { -0.85 };
    let sn = (p * std::f32::consts::TAU).sin();
    sq * 0.55 + sn * 0.45
}

/// Synthesizes an original, cozy 8-bar retro handheld chiptune menu loop as a 22.05 kHz
/// mono 16-bit PCM RIFF/WAVE byte buffer (0 bytes on disk, seamless loop boundary).
pub fn synthesize_menu_bgm_wav() -> Vec<u8> {
    const SAMPLE_RATE: usize = 22_050;
    const STEP_SAMPLES: usize = 3_062; // ~108 BPM eighth-note grid (0.1388s per step)
    const STEPS: usize = 64; // 8 bars * 8 eighth-notes (~8.89s seamless loop)
    let total_samples = STEP_SAMPLES * STEPS;

    // Sunny BananaOS Cmaj7 -> Am7 -> Fmaj7 -> G6 progression (two relaxed 4-bar phrases)
    // Bass root notes (MIDI) per half-bar (16 entries -> 4 steps each)
    const BASS: [i32; 16] = [
        48, 48, 45, 45, 41, 41, 43, 43, // C3, A2, F2, G2
        48, 48, 45, 45, 41, 43, 48, 43, // C3, A2, F2->G2, C3->G2 turnaround
    ];
    // Warm chord arpeggio tones (MIDI) per bar (8 bars * 4 notes)
    const ARPS: [[i32; 4]; 8] = [
        [60, 64, 67, 71], // Cmaj7
        [57, 60, 64, 67], // Am7
        [53, 57, 60, 64], // Fmaj7
        [55, 59, 62, 64], // G6
        [60, 64, 67, 72], // C add8
        [57, 60, 64, 69], // Am
        [53, 57, 60, 62], // F6
        [55, 59, 62, 67], // G
    ];
    // Cozy pentatonic melody (0 = rest)
    const LEAD: [i32; 64] = [
        76, 0, 79, 0, 76, 74, 72, 0, // bar 1
        72, 0, 76, 0, 74, 0, 72, 0, // bar 2
        69, 0, 72, 0, 76, 74, 72, 0, // bar 3
        74, 0, 79, 0, 76, 0, 74, 0, // bar 4
        76, 0, 79, 81, 79, 0, 76, 0, // bar 5
        72, 74, 76, 0, 74, 0, 72, 0, // bar 6
        69, 0, 72, 74, 76, 0, 74, 0, // bar 7
        72, 0, 74, 0, 72, 0, 0, 0, // bar 8
    ];

    let data_bytes = total_samples * 2;
    let mut wav = Vec::with_capacity(44 + data_bytes);
    // Standard 44-byte PCM WAV header
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&((36 + data_bytes) as u32).to_le_bytes());
    wav.extend_from_slice(b"WAVE");
    wav.extend_from_slice(b"fmt ");
    wav.extend_from_slice(&16u32.to_le_bytes()); // PCM chunk size
    wav.extend_from_slice(&1u16.to_le_bytes()); // PCM format
    wav.extend_from_slice(&1u16.to_le_bytes()); // mono
    wav.extend_from_slice(&(SAMPLE_RATE as u32).to_le_bytes());
    wav.extend_from_slice(&((SAMPLE_RATE * 2) as u32).to_le_bytes()); // byte rate
    wav.extend_from_slice(&2u16.to_le_bytes()); // block align
    wav.extend_from_slice(&16u16.to_le_bytes()); // bits per sample
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&(data_bytes as u32).to_le_bytes());

    let mut bass_phase = 0.0f32;
    let mut arp_phase = 0.0f32;
    let mut lead_phase = 0.0f32;
    let sr = SAMPLE_RATE as f32;

    for i in 0..total_samples {
        let step = i / STEP_SAMPLES;
        let in_step = (i % STEP_SAMPLES) as f32 / STEP_SAMPLES as f32;
        let bar = step / 8;

        // 1. Warm triangle bass (gentle decay each quarter-note pair)
        let bass_note = BASS[step / 4];
        let in_bass = (i % (STEP_SAMPLES * 2)) as f32 / (STEP_SAMPLES * 2) as f32;
        let bass_env = (1.0 - in_bass * 0.55).max(0.15) * (in_bass * 24.0).min(1.0);
        bass_phase += midi_hz(bass_note) / sr;
        let bass_sig = triangle_wave(bass_phase) * 0.34 * bass_env;

        // 2. Soft chord arpeggio pluck
        let arp_note = ARPS[bar][step % 4];
        let arp_env = (-in_step * 4.5).exp() * (in_step * 28.0).min(1.0);
        arp_phase += midi_hz(arp_note) / sr;
        let arp_sig = soft_pulse(arp_phase, 0.25) * 0.14 * arp_env;

        // 3. Cozy pulse lead melody
        let lead_note = LEAD[step];
        let lead_sig = if lead_note > 0 {
            let env = (-in_step * 2.8).exp() * (in_step * 32.0).min(1.0);
            lead_phase += midi_hz(lead_note) / sr;
            soft_pulse(lead_phase, 0.35) * 0.22 * env
        } else {
            0.0
        };

        // Tiny crossfade at loop endpoints so repeat is completely click-free
        let loop_fade = if i < 256 {
            i as f32 / 256.0
        } else if total_samples - i < 256 {
            (total_samples - i) as f32 / 256.0
        } else {
            1.0
        };
        let mix = ((bass_sig + arp_sig + lead_sig) * loop_fade).clamp(-0.92, 0.92);
        let pcm = (mix * 28_000.0) as i16;
        wav.extend_from_slice(&pcm.to_le_bytes());
    }
    wav
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn synthesizes_valid_wav_bgm_loop() {
        let wav = synthesize_menu_bgm_wav();
        assert!(wav.len() > 44);
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(&wav[8..12], b"WAVE");
        assert_eq!(&wav[36..40], b"data");
        let mut peak: i16 = 0;
        for &chunk in wav[44..].as_chunks::<2>().0 {
            let s = i16::from_le_bytes(chunk);
            peak = peak.max(s.saturating_abs());
        }
        assert!(peak > 5_000, "BGM should have audible signal");
        assert!(peak <= 28_500, "BGM must stay safely below clipping");
    }
}
