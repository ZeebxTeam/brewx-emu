//! Sound: decoding the formats games ship and mixing the voices that play at once.
//!
//! The library never touches the host's audio device. A frontend asks [`Mixer::render`] for
//! samples at its own rate and sends them wherever it likes; `brewx-headless` writes them to a
//! WAVE file, the Qt interface to the sound card.
//!
//! `midi` and `wav` come from zeebx-emu (same authors, same license), trimmed of its threaded
//! synthesis path. Their comments keep the Zeebo titles they cite: those are where the numbers
//! were measured.

pub mod cmx;
pub mod midi;
pub mod qcelp;
pub mod wav;

use std::rc::Rc;

pub use wav::Sound;

/// The format of a sound, by its first bytes. What the handsets of `roms/` ship, most common
/// first: standard MIDI, Qualcomm's QCELP voice (`RIFF`/`QLCM`), Yamaha SMAF (`MMMD`), the
/// `cmid` of Qualcomm's CMX, WAVE.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Midi,
    Wave,
    Qcp,
    Smaf,
    Cmx,
    Mp3,
    Unknown,
}

impl Format {
    pub fn sniff(data: &[u8]) -> Self {
        match data {
            [b'M', b'T', b'h', b'd', ..] => Self::Midi,
            [
                b'R',
                b'I',
                b'F',
                b'F',
                _,
                _,
                _,
                _,
                b'W',
                b'A',
                b'V',
                b'E',
                ..,
            ] => Self::Wave,
            [
                b'R',
                b'I',
                b'F',
                b'F',
                _,
                _,
                _,
                _,
                b'Q',
                b'L',
                b'C',
                b'M',
                ..,
            ] => Self::Qcp,
            [b'M', b'M', b'M', b'D', ..] => Self::Smaf,
            [b'c', b'm', b'i', b'd', ..] => Self::Cmx,
            [b'I', b'D', b'3', ..] | [0xff, 0xe0..=0xff, ..] => Self::Mp3,
            _ => Self::Unknown,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Midi => "MIDI",
            Self::Wave => "WAVE",
            Self::Qcp => "QCP",
            Self::Smaf => "SMAF",
            Self::Cmx => "CMX",
            Self::Mp3 => "MP3",
            Self::Unknown => "desconhecido",
        }
    }

    /// How long a sound in this format is, read from the container, for the stream-delivered
    /// buffers that come without a size (`ISOUNDPLAYER_Set` with `SDT_BUFFER`).
    pub fn declared_size(data: &[u8]) -> Option<usize> {
        let be = |at: usize| Some(u32::from_be_bytes(data.get(at..at + 4)?.try_into().ok()?));
        let le = |at: usize| Some(u32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?));
        let size = match Self::sniff(data) {
            Self::Wave | Self::Qcp => le(4)? as usize + 8,
            Self::Smaf | Self::Cmx => be(4)? as usize + 8,
            // A MIDI is a header chunk and as many `MTrk` chunks as it declares.
            Self::Midi => {
                let tracks = u16::from_be_bytes(data.get(10..12)?.try_into().ok()?);
                let mut at = 8 + be(4)? as usize;
                for _ in 0..tracks {
                    at += 8 + be(at + 4)? as usize;
                }
                at
            }
            Self::Mp3 | Self::Unknown => return None,
        };
        Some(size)
    }
}

/// Decodes `data` into samples, or `None` when the format is not one we read yet.
pub fn decode(data: &[u8]) -> Option<Sound> {
    match Format::sniff(data) {
        Format::Midi => midi::decode(data),
        Format::Wave => wav::parse(data).ok(),
        Format::Qcp => qcelp::decode_qcp(data),
        Format::Cmx => cmx::decode(data).ok(),
        _ => None,
    }
}

/// One sound playing.
struct Voice {
    /// The object that plays it (`ISoundPlayer`, `IMedia`): stopping that object stops it.
    owner: u32,
    sound: Rc<Sound>,
    /// Position in the sound's own frames, fractional because the rates differ.
    position: f64,
    gain: f32,
    /// Plays forever when `None`; otherwise how many more times after this one.
    repeats_left: Option<u32>,
    paused: bool,
}

/// The voices playing now. Single-threaded on purpose: the machine is, and a frontend that
/// plays on another thread copies samples out (see `brewx-qt`).
#[derive(Default)]
pub struct Mixer {
    voices: Vec<Voice>,
}

/// Mixed voices are summed; past this many the oldest is dropped. Handsets mixed a handful.
const MAX_VOICES: usize = 16;

impl Mixer {
    /// Starts `sound` for `owner`, replacing whatever that owner was playing. `times` is how
    /// many times to play it, 0 for forever.
    pub fn play(&mut self, owner: u32, sound: Rc<Sound>, gain: f32, times: u32) {
        self.stop(owner);
        if self.voices.len() >= MAX_VOICES {
            self.voices.remove(0);
        }
        self.voices.push(Voice {
            owner,
            sound,
            position: 0.0,
            gain,
            repeats_left: times.checked_sub(1),
            paused: false,
        });
    }

    pub fn stop(&mut self, owner: u32) {
        self.voices.retain(|v| v.owner != owner);
    }

    pub fn set_paused(&mut self, owner: u32, paused: bool) {
        for v in self.voices.iter_mut().filter(|v| v.owner == owner) {
            v.paused = paused;
        }
    }

    pub fn set_gain(&mut self, owner: u32, gain: f32) {
        for v in self.voices.iter_mut().filter(|v| v.owner == owner) {
            v.gain = gain;
        }
    }

    pub fn is_playing(&self, owner: u32) -> bool {
        self.voices.iter().any(|v| v.owner == owner)
    }

    /// Mixes into `out`, interleaved stereo 16-bit at `rate`, overwriting it. Mono sounds go
    /// to both sides; the sum is clipped.
    pub fn render(&mut self, out: &mut [i16], rate: u32) {
        let mut mix = vec![0f32; out.len()];
        for voice in &mut self.voices {
            if voice.paused {
                continue;
            }
            let sound = Rc::clone(&voice.sound);
            let channels = usize::from(sound.channels.max(1));
            let frames = sound.frames();
            if frames == 0 {
                voice.repeats_left = Some(0);
                voice.position = 0.0;
                continue;
            }
            let step = f64::from(sound.rate) / f64::from(rate.max(1));
            for frame in mix.as_chunks_mut::<2>().0 {
                let mut at = voice.position as usize;
                if at >= frames {
                    match voice.repeats_left {
                        Some(0) => break,
                        Some(n) => voice.repeats_left = Some(n - 1),
                        None => {}
                    }
                    voice.position -= frames as f64;
                    at = voice.position as usize;
                }
                let left = sound.read(at * channels);
                let right = if channels > 1 {
                    sound.read(at * channels + 1)
                } else {
                    left
                };
                frame[0] += left * voice.gain;
                frame[1] += right * voice.gain;
                voice.position += step;
            }
        }
        self.voices.retain(|v| {
            v.paused || v.repeats_left != Some(0) || (v.position as usize) < v.sound.frames()
        });
        for (o, m) in out.iter_mut().zip(mix) {
            *o = (m.clamp(-1.0, 1.0) * 32767.0) as i16;
        }
    }
}

/// Interleaved stereo 16-bit samples as a WAVE file, for `brewx-headless --audio`.
pub fn wave_file(samples: &[i16], rate: u32) -> Vec<u8> {
    let data_len = (samples.len() * 2) as u32;
    let mut out = Vec::with_capacity(44 + samples.len() * 2);
    out.extend(b"RIFF");
    out.extend((36 + data_len).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16u32.to_le_bytes());
    out.extend(1u16.to_le_bytes());
    out.extend(2u16.to_le_bytes());
    out.extend(rate.to_le_bytes());
    out.extend((rate * 4).to_le_bytes());
    out.extend(4u16.to_le_bytes());
    out.extend(16u16.to_le_bytes());
    out.extend(b"data");
    out.extend(data_len.to_le_bytes());
    for s in samples {
        out.extend(s.to_le_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_come_from_the_container() {
        let mut wave = b"RIFF\x10\0\0\0WAVE".to_vec();
        wave.resize(24, 0);
        assert_eq!(Format::sniff(&wave), Format::Wave);
        assert_eq!(Format::declared_size(&wave), Some(24));
        let mut midi = b"MThd\0\0\0\x06\0\x01\0\x02\0\x60".to_vec();
        midi.extend(b"MTrk\0\0\0\x04\0\xff\x2f\0");
        midi.extend(b"MTrk\0\0\0\x00");
        assert_eq!(Format::declared_size(&midi), Some(midi.len()));
        assert_eq!(Format::sniff(b"MMMD\0\0\0\x02xx"), Format::Smaf);
        assert_eq!(Format::declared_size(b"MMMD\0\0\0\x02xx"), Some(10));
    }

    #[test]
    fn mixer_resamples_repeats_and_ends() {
        let sound = Rc::new(Sound::create(1000, 1, vec![0.5; 10]));
        let mut mixer = Mixer::default();
        mixer.play(7, Rc::clone(&sound), 1.0, 2);
        // 10 frames at 1 kHz, played twice, at 2 kHz: 40 output frames.
        let mut out = vec![0i16; 2 * 50];
        mixer.render(&mut out, 2000);
        assert!(out[..80].iter().all(|&s| s == 16383));
        assert!(out[80..].iter().all(|&s| s == 0));
        assert!(!mixer.is_playing(7));

        mixer.play(7, sound, 1.0, 0);
        mixer.render(&mut out, 2000);
        assert!(mixer.is_playing(7), "forever keeps playing");
        mixer.stop(7);
        assert!(!mixer.is_playing(7));
    }
}
