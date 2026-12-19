//! Background audio etiquette (`/run/gizlet/app.sock`) and BananaOS MIT pixel UI SFX.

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
/// its own audio while a background media app plays.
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

    pub fn unload(&mut self) {
        if !self.ready {
            return;
        }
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
