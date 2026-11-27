//! Playing sounds: `IMedia` (BREW 2.0 on) and the older `ISoundPlayer`, over one model.
//!
//! A player holds the bytes the game gave it; `Play` decodes them (once per distinct sound),
//! starts a voice in the [`Mixer`](crate::audio::Mixer) and tells the game, through its
//! registered callback, that playback started — and later that it ended.
//!
//! **When a sound ends comes from the virtual clock, not from the mixer**, as in zeebx-emu:
//! games play the next effect, or loop the music, on the end notification, and they must get it
//! with the sound muted, in `brewx-headless`, and with a frontend that renders late. A format we
//! cannot decode yet plays in silence for [`SILENT_MS`], so the game's flow does not depend on
//! which decoders exist.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::rc::Rc;

use super::{ECLASSNOTSUPPORT, EFAILED, Halt, Machine, SUCCESS};
use crate::audio::{self, Format, Sound};
use crate::cpu::{CpuBackend, CpuError};

/// `AEECLSID_MULTIMEDIA` (`AEEClassIDs.h`): the media classes are small offsets from it —
/// MIDI `+1`, MP3 `+2`, QCP `+3`, PMD `+4`, MIDIOUTMSG `+5`, MMF `+8`, ADPCM `+0xa`, AAC `+0xb`,
/// IMELODY `+0xc`, AMR `+0xe`, PCM `+0x11`. `+0xd` is `IMediaUtil`, a factory, not a player.
const AEECLSID_MULTIMEDIA: u32 = 0x0100_5500;
const MEDIAUTIL_OFFSET: u32 = 0xd;
/// The highest offset of a player class in the SDK list (`AEECLSID_MEDIADLS`).
const LAST_PLAYER_OFFSET: u32 = 0x13;

/// `AEEMedia.h`: states, parameters, the play command and its statuses.
const MM_STATE_IDLE: u32 = 0;
const MM_STATE_READY: u32 = 2;
const MM_STATE_PLAY: u32 = 3;
const MM_STATE_PLAY_PAUSE: u32 = 5;
const MM_PARM_MEDIA_DATA: u32 = 1;
const MM_PARM_VOLUME: u32 = 4;
const MM_PARM_MUTE: u32 = 5;
const MM_PARM_PLAY_REPEAT: u32 = 11;
const MM_CMD_PLAY: u32 = 4;
const MM_STATUS_START: u32 = 1;
const MM_STATUS_DONE: u32 = 2;
/// `AEEMediaData.clsData`: a file name in the package, or bytes in memory.
const MMD_FILE_NAME: u32 = 0;
const MMD_BUFFER: u32 = 1;
/// `AEEMediaCmdNotify`: clsMedia, pIMedia, nCmd, nSubCmd, nStatus, pCmdData, dwSize.
const MEDIA_NOTIFY_LEN: u32 = 28;

/// `AEESoundPlayer.h`: `SDT_FILE`, `SDT_BUFFER`; the play callback and its statuses. The input
/// type is an `int8` on ARM, the rest of its word is padding (Brew2Droid found Asphalt 2 leaving
/// garbage there). Start is 1 and the end of a played sound 14, values cross-checked against
/// Brew2Droid's notes, since this header is not among those zeebx-core was built from.
const SDT_FILE: u32 = 1;
const SDT_BUFFER: u32 = 2;
const SOUNDPLAYER_PLAY_CB: u32 = 1;
const SOUNDPLAYER_STATUS_START: u32 = 1;
const SOUNDPLAYER_STATUS_DONE: u32 = 14;

/// `AEE_MAX_VOLUME`.
const MAX_VOLUME: u32 = 100;
/// How long a sound we cannot decode lasts. A guess, and labelled as one: zero would make a
/// game that loops its music on the end notification call `Play` every frame.
const SILENT_MS: u64 = 2_000;
/// Largest sound read from guest memory; larger sizes are garbage.
const MAX_SOUND_BYTES: u32 = 8 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Api {
    Media,
    SoundPlayer,
}

#[derive(Debug, Clone)]
pub(super) struct Player {
    api: Api,
    /// The registered callback and its user pointer.
    notify: (u32, u32),
    source: Option<Rc<[u8]>>,
    state: u32,
    volume: u32,
    muted: bool,
    /// How many times to play; 0 is forever (`MM_PARM_PLAY_REPEAT`).
    repeat: u32,
    /// Bumped by every `Play` and `Stop`: a notification of an earlier one is dropped.
    generation: u64,
    /// Guest memory for the `AEEMediaCmdNotify` handed to `IMedia` callbacks.
    block: u32,
}

impl Player {
    fn new(api: Api) -> Self {
        Self {
            api,
            notify: (0, 0),
            source: None,
            state: MM_STATE_IDLE,
            volume: MAX_VOLUME,
            muted: false,
            repeat: 1,
            generation: 0,
            block: 0,
        }
    }

    fn gain(&self) -> f32 {
        if self.muted {
            0.0
        } else {
            self.volume.min(MAX_VOLUME) as f32 / MAX_VOLUME as f32
        }
    }
}

/// A pending notification, delivered by the timer queue at its virtual time.
#[derive(Debug, Clone, Copy)]
pub(super) struct SoundEvent {
    owner: u32,
    generation: u64,
    done: bool,
}

/// Whether `clsid` is one of the media player classes.
pub(super) fn is_player_class(clsid: u32) -> bool {
    clsid
        .checked_sub(AEECLSID_MULTIMEDIA)
        .is_some_and(|offset| offset <= LAST_PLAYER_OFFSET && offset != MEDIAUTIL_OFFSET)
}

impl Machine {
    /// Interleaved stereo 16-bit samples at `rate` for the sounds playing now. The frontend
    /// calls this as its device needs data; it does not move the game's clock.
    pub fn render_audio(&mut self, out: &mut [i16], rate: u32) {
        self.mixer.render(out, rate);
    }

    fn player(&mut self, this: u32, api: Api) -> &mut Player {
        self.players.entry(this).or_insert_with(|| Player::new(api))
    }

    pub(super) fn media_method(&mut self, name: &str) -> Result<Option<u32>, Halt> {
        let this = self.arg(0)?;
        self.player(this, Api::Media);
        let value = match name {
            // void RegisterNotify(IMedia *, PFNMEDIANOTIFY pfn, void *pUser)
            "RegisterNotify" => {
                let notify = (self.arg(1)?, self.arg(2)?);
                self.player(this, Api::Media).notify = notify;
                SUCCESS
            }
            // int SetMediaParm(IMedia *, int nParmID, int32 p1, int32 p2)
            "SetMediaParm" => {
                let (parm, p1) = (self.arg(1)?, self.arg(2)?);
                match parm {
                    MM_PARM_MEDIA_DATA => {
                        let source = self.media_data(p1)?;
                        let found = source.is_some();
                        self.set_source(this, source);
                        if found { SUCCESS } else { EFAILED }
                    }
                    MM_PARM_VOLUME => {
                        let player = self.player(this, Api::Media);
                        player.volume = p1.min(MAX_VOLUME);
                        let gain = player.gain();
                        self.mixer.set_gain(this, gain);
                        SUCCESS
                    }
                    MM_PARM_MUTE => {
                        let player = self.player(this, Api::Media);
                        player.muted = p1 != 0;
                        let gain = player.gain();
                        self.mixer.set_gain(this, gain);
                        SUCCESS
                    }
                    MM_PARM_PLAY_REPEAT => {
                        self.player(this, Api::Media).repeat = p1;
                        SUCCESS
                    }
                    // The other parameters do not change what is heard; refusing them would
                    // make a game give up on playing.
                    _ => SUCCESS,
                }
            }
            // int GetMediaParm(IMedia *, int nParmID, int32 *pP1, int32 *pP2)
            "GetMediaParm" => {
                let player = self.player(this, Api::Media).clone();
                let value = match self.arg(1)? {
                    MM_PARM_VOLUME => player.volume,
                    MM_PARM_MUTE => u32::from(player.muted),
                    MM_PARM_PLAY_REPEAT => player.repeat,
                    _ => 0,
                };
                self.write_out(self.arg(2)?, value)?;
                self.write_out(self.arg(3)?, 0)?;
                SUCCESS
            }
            "Play" => self.play(this)?,
            "Stop" => self.stop_sound(this),
            "Pause" | "Resume" => self.pause(this, name == "Pause"),
            "Seek" => SUCCESS,
            // int GetState(IMedia *, boolean *pbStateChanging): nothing is ever halfway through
            // a change here.
            "GetState" => {
                let changing = self.arg(1)?;
                if changing != 0 {
                    self.cpu.write_mem(changing, &[0])?;
                }
                self.player(this, Api::Media).state
            }
            // Milliseconds, as zeebx-emu answers: a game that draws a progress bar divides by it.
            "GetTotalTime" => self.length_ms(this).unwrap_or(0) as u32,
            "QueryInterface" => {
                self.write_out(self.arg(2)?, 0)?;
                ECLASSNOTSUPPORT
            }
            "Release" => {
                self.forget_player(this);
                0
            }
            _ => return Ok(None),
        };
        Ok(Some(value))
    }

    pub(super) fn sound_player_method(&mut self, name: &str) -> Result<Option<u32>, Halt> {
        let this = self.arg(0)?;
        self.player(this, Api::SoundPlayer);
        let value = match name {
            // void RegisterNotify(ISoundPlayer *, PFNSOUNDPLAYERSTATUS pfn, void *pUser)
            "RegisterNotify" => {
                let notify = (self.arg(1)?, self.arg(2)?);
                self.player(this, Api::SoundPlayer).notify = notify;
                SUCCESS
            }
            // void Set(ISoundPlayer *, AEESoundPlayerInput t, void *pData): no size, so a
            // buffer is measured by its own container.
            "Set" => {
                let (input, data) = (self.arg(1)? & 0xff, self.arg(2)?);
                let source = self.sound_player_data(input, data, 0)?;
                self.set_source(this, source);
                SUCCESS
            }
            // int SetInfo(ISoundPlayer *, AEESoundPlayerInfo *): { eInput; pData; dwSize }.
            "SetInfo" => {
                let info = self.arg(1)?;
                if info == 0 {
                    return Ok(Some(EFAILED));
                }
                let mut input = [0u8; 1];
                self.cpu.read_mem(info, &mut input)?;
                let (data, size) = (self.cpu.read_u32(info + 4)?, self.cpu.read_u32(info + 8)?);
                let source = self.sound_player_data(u32::from(input[0]), data, size)?;
                let found = source.is_some();
                self.set_source(this, source);
                if found { SUCCESS } else { EFAILED }
            }
            "Play" => self.play(this)?,
            "Stop" => self.stop_sound(this),
            "Pause" | "Resume" => self.pause(this, name == "Pause"),
            // void SetVolume(ISoundPlayer *, uint16 wVolume)
            "SetVolume" => {
                let volume = (self.arg(1)? & 0xffff).min(MAX_VOLUME);
                self.player(this, Api::SoundPlayer).volume = volume;
                let gain = self.players[&this].gain();
                self.mixer.set_gain(this, gain);
                SUCCESS
            }
            "SetSoundDevice" | "SetTempo" | "SetTune" | "Rewind" | "FastForward" => SUCCESS,
            "Release" => {
                self.forget_player(this);
                0
            }
            _ => return Ok(None),
        };
        Ok(Some(value))
    }

    /// The bytes behind an `AEEMediaData`: `{ AEECLSID clsData; void *pData; uint32 dwSize }`.
    fn media_data(&mut self, ptr: u32) -> Result<Option<Rc<[u8]>>, Halt> {
        if ptr == 0 {
            return Ok(None);
        }
        let (class, data, size) = (
            self.cpu.read_u32(ptr)?,
            self.cpu.read_u32(ptr + 4)?,
            self.cpu.read_u32(ptr + 8)?,
        );
        Ok(match class {
            MMD_FILE_NAME => self.sound_file(data)?,
            MMD_BUFFER => self.sound_buffer(data, size)?,
            _ => {
                self.missing(format!("dados de mídia da classe {class:#x}"));
                None
            }
        })
    }

    fn sound_player_data(
        &mut self,
        input: u32,
        data: u32,
        size: u32,
    ) -> Result<Option<Rc<[u8]>>, Halt> {
        Ok(match input {
            SDT_FILE => self.sound_file(data)?,
            SDT_BUFFER => self.sound_buffer(data, size)?,
            _ => None,
        })
    }

    fn sound_file(&mut self, name_ptr: u32) -> Result<Option<Rc<[u8]>>, Halt> {
        if name_ptr == 0 {
            return Ok(None);
        }
        let name = String::from_utf8_lossy(&self.cstr(name_ptr)?).into_owned();
        match self.vfs.resolve(&name).and_then(|p| std::fs::read(p).ok()) {
            Some(bytes) => Ok(Some(bytes.into())),
            None => {
                self.missing(name);
                Ok(None)
            }
        }
    }

    /// A sound in guest memory. Without a size (or with one larger than the container says),
    /// the container decides.
    fn sound_buffer(&mut self, ptr: u32, size: u32) -> Result<Option<Rc<[u8]>>, Halt> {
        if ptr == 0 {
            return Ok(None);
        }
        let measured = self.guest_sound_size(ptr)?;
        let size = match (size, measured) {
            (0, Some(m)) => m,
            (s, Some(m)) if m < s => m,
            (0, None) => {
                self.missing("som em memória sem tamanho, em formato desconhecido".into());
                return Ok(None);
            }
            (s, _) => s,
        };
        if size == 0 || size > MAX_SOUND_BYTES {
            return Ok(None);
        }
        let mut bytes = vec![0u8; size as usize];
        self.cpu.read_mem(ptr, &mut bytes)?;
        Ok(Some(bytes.into()))
    }

    /// How many bytes the sound at `ptr` declares. A MIDI is walked chunk by chunk in guest
    /// memory, since its length is the sum of its tracks.
    fn guest_sound_size(&self, ptr: u32) -> Result<Option<u32>, CpuError> {
        let mut head = [0u8; 14];
        self.cpu.read_mem(ptr, &mut head)?;
        if Format::sniff(&head) != Format::Midi {
            return Ok(Format::declared_size(&head).map(|s| s as u32));
        }
        let tracks = u16::from_be_bytes([head[10], head[11]]);
        let mut at = 8 + u32::from_be_bytes([head[4], head[5], head[6], head[7]]);
        for _ in 0..tracks {
            let mut chunk = [0u8; 8];
            self.cpu.read_mem(ptr + at, &mut chunk)?;
            at += 8 + u32::from_be_bytes([chunk[4], chunk[5], chunk[6], chunk[7]]);
            if at > MAX_SOUND_BYTES {
                return Ok(None);
            }
        }
        Ok(Some(at))
    }

    fn set_source(&mut self, this: u32, source: Option<Rc<[u8]>>) {
        self.stop_sound(this);
        let player = self.players.get_mut(&this).expect("created by the caller");
        player.state = if source.is_some() {
            MM_STATE_READY
        } else {
            MM_STATE_IDLE
        };
        player.source = source;
    }

    /// The decoded sound of a player, once per distinct sound: games replay the same effect
    /// over and over, and synthesizing a MIDI takes a while.
    fn decoded(&mut self, this: u32) -> Option<Rc<Sound>> {
        let source = self.players.get(&this)?.source.clone()?;
        let mut hasher = DefaultHasher::new();
        source.hash(&mut hasher);
        let key = hasher.finish();
        if let Some(cached) = self.sounds.get(&key) {
            return cached.clone();
        }
        let sound = audio::decode(&source).map(Rc::new);
        if sound.is_none() {
            let format = Format::sniff(&source);
            self.missing(format!(
                "som em formato {} (toca em silêncio)",
                format.name()
            ));
        }
        self.sounds.insert(key, sound.clone());
        sound
    }

    fn length_ms(&mut self, this: u32) -> Option<u64> {
        self.players.get(&this)?.source.as_ref()?;
        Some(match self.decoded(this) {
            Some(s) => s.frames() as u64 * 1000 / u64::from(s.rate.max(1)),
            None => SILENT_MS,
        })
    }

    fn play(&mut self, this: u32) -> Result<u32, Halt> {
        let Some(length) = self.length_ms(this) else {
            return Ok(EFAILED);
        };
        let sound = self.decoded(this);
        let player = self.players.get_mut(&this).expect("checked by length_ms");
        player.generation += 1;
        player.state = MM_STATE_PLAY;
        // `ISoundPlayer` has no repeat: games loop it themselves on the end notification.
        let times = match player.api {
            Api::Media => player.repeat,
            Api::SoundPlayer => 1,
        };
        let (gain, generation) = (player.gain(), player.generation);
        match sound {
            Some(sound) => self.mixer.play(this, sound, gain, times),
            None => self.mixer.stop(this),
        }
        let event = |done| SoundEvent {
            owner: this,
            generation,
            done,
        };
        self.schedule_sound(0, event(false));
        if times != 0 {
            self.schedule_sound(length * u64::from(times), event(true));
        }
        Ok(SUCCESS)
    }

    fn stop_sound(&mut self, this: u32) -> u32 {
        self.mixer.stop(this);
        if let Some(player) = self.players.get_mut(&this) {
            player.generation += 1;
            if player.state != MM_STATE_IDLE {
                player.state = MM_STATE_READY;
            }
        }
        SUCCESS
    }

    fn pause(&mut self, this: u32, pause: bool) -> u32 {
        let Some(player) = self.players.get_mut(&this) else {
            return EFAILED;
        };
        match (pause, player.state) {
            (true, MM_STATE_PLAY) => player.state = MM_STATE_PLAY_PAUSE,
            (false, MM_STATE_PLAY_PAUSE) => player.state = MM_STATE_PLAY,
            _ => return SUCCESS,
        }
        self.mixer.set_paused(this, pause);
        SUCCESS
    }

    fn forget_player(&mut self, this: u32) {
        self.mixer.stop(this);
        if let Some(player) = self.players.remove(&this)
            && player.block != 0
        {
            self.heap.free(player.block);
        }
    }

    /// Delivers a start or end notification, unless the player stopped or played again since.
    pub(super) fn deliver_sound(&mut self, event: SoundEvent) -> Result<(), Halt> {
        let Some(player) = self.players.get_mut(&event.owner) else {
            return Ok(());
        };
        if player.generation != event.generation {
            return Ok(());
        }
        if event.done {
            player.state = MM_STATE_READY;
        }
        let ((func, user), api) = (player.notify, player.api);
        if func == 0 {
            return Ok(());
        }
        match api {
            Api::SoundPlayer => {
                let status = if event.done {
                    SOUNDPLAYER_STATUS_DONE
                } else {
                    SOUNDPLAYER_STATUS_START
                };
                self.call_nested(func, &[user, SOUNDPLAYER_PLAY_CB, status, 0])?;
            }
            Api::Media => {
                let block = match player.block {
                    0 => {
                        let block = self.heap.alloc(MEDIA_NOTIFY_LEN).unwrap_or(0);
                        if let Some(p) = self.players.get_mut(&event.owner) {
                            p.block = block;
                        }
                        block
                    }
                    b => b,
                };
                if block == 0 {
                    return Ok(());
                }
                let status = if event.done {
                    MM_STATUS_DONE
                } else {
                    MM_STATUS_START
                };
                // Written at delivery, not when queued: a start and an end queued together
                // would otherwise both read as the end.
                let fields = [0, event.owner, MM_CMD_PLAY, 0, status, 0, 0];
                let bytes: Vec<u8> = fields.iter().flat_map(|v| v.to_le_bytes()).collect();
                self.cpu.write_mem(block, &bytes)?;
                self.call_nested(func, &[user, block])?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::is_player_class;

    #[test]
    fn player_classes_exclude_the_factory() {
        assert!(is_player_class(0x0100_5501));
        assert!(is_player_class(0x0100_5504));
        assert!(!is_player_class(0x0100_550d));
        assert!(!is_player_class(0x0100_5514));
        assert!(!is_player_class(0x0100_1001));
    }
}
