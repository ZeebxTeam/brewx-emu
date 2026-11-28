//! Qualcomm CMX (`cmid`, the Compact Media Format of IETF draft-atarius-cmf-00), wave profile.
//!
//! All 344 `cmid` sounds in `roms/` (both Orcs & Elves, Asphalt 3D, Massive Snowboarding, NFS
//! Undercover…) are the wave profile: no score, one track of timed events that carry QCELP or
//! IMA ADPCM packets on up to four channels. A sound can be split over several events, stored
//! once and replayed by reference, so the track is walked as a small program.
//!
//! The layout below was cross-checked against Brew2Droid's reading of the draft
//! (github.com/samsixx6/Brew2Droid, GPL-2.0-or-later); the code is this project's.
//!
//! ```text
//! "cmid" size:u32be  header_len:u16be type:u8 flags:u8 tracks:u8  {id[4] len:u16be data}*
//! "trac" len:u32be   {delta:u8 0xFF command:u8 ...}*
//! ```

use std::collections::HashMap;

use super::{Sound, qcelp, wav};

/// The output rate: QCELP's, and the lowest IMA rate; faster IMA is resampled down.
const RATE: u32 = 8000;
/// A sound longer than this is a broken track, not a jingle.
const MAX_SECONDS: usize = 120;
const MAX_EVENTS: usize = 16_384;
const CHANNELS: usize = 4;

/// The wave event and its codecs.
const CMD_WAVE: u8 = 0xf1;
const CODEC_QCELP: u8 = 4;
const CODEC_IMA: u8 = 5;
/// Wave modes: store the samples, play them (and store), or play what a key stored.
const MODE_STORE: u8 = 0;
const MODE_RECYCLE: u8 = 2;
/// One-byte commands.
const CMD_END: u8 = 0xdf;
const CMD_VOLUME: u8 = 0xe8;
const CMD_PAN: u8 = 0xe9;
const CMD_MASTER: u8 = 0xb0;

fn be16(b: &[u8], at: usize) -> Option<usize> {
    Some(usize::from(u16::from_be_bytes(b.get(at..at + 2)?.try_into().ok()?)))
}

fn be32(b: &[u8], at: usize) -> Option<usize> {
    Some(u32::from_be_bytes(b.get(at..at + 4)?.try_into().ok()?) as usize)
}

/// Samples a wave key stored, for later events that continue or replay them.
struct Stored {
    samples: Vec<f32>,
    rate: u32,
    codec: u8,
}

struct Placed {
    at: usize,
    channel: usize,
    samples: Vec<f32>,
    rate: u32,
}

/// Why a CMX does not decode, for the report.
pub fn decode(data: &[u8]) -> Result<Sound, String> {
    if data.get(..4) != Some(b"cmid") {
        return Err("não é CMX".into());
    }
    let end = be32(data, 4).ok_or("CMX truncado")? + 8;
    let data = data.get(..end).ok_or("CMX truncado")?;
    let header_end = be16(data, 8).ok_or("CMX truncado")? + 10;
    match (data.get(10), data.get(12)) {
        (Some(2), Some(1)) => {}
        (Some(kind), _) => return Err(format!("CMX tipo {kind} (partitura) ainda não lido")),
        _ => return Err("CMX truncado".into()),
    }

    // Metadata chunks up to the end of the header; the track comes right after.
    let mut at = 13;
    while at + 6 <= header_end {
        at += 6 + be16(data, at + 4).ok_or("CMX truncado")?;
    }
    if data.get(at..at + 4) != Some(b"trac") {
        return Err("CMX sem trilha".into());
    }
    let len = be32(data, at + 4).ok_or("CMX truncado")?;
    let track = data.get(at + 8..at + 8 + len).ok_or("trilha CMX truncada")?;

    let mut stored: HashMap<u8, Stored> = HashMap::new();
    let mut decoders: HashMap<u8, qcelp::Decoder> = HashMap::new();
    let mut placed: Vec<Placed> = Vec::new();
    // Channel controls in time order: (sample, command, value).
    let mut controls: Vec<(usize, u8, u8)> = Vec::new();
    // Ticks are 10 ms until a tempo command says otherwise.
    let (mut now_us, mut tick_us) = (0f64, 10_000f64);
    let mut at = 0;
    let mut events = 0;
    let mut ended = false;
    while at < track.len() && !ended {
        events += 1;
        if events > MAX_EVENTS {
            return Err("CMX com eventos demais".into());
        }
        now_us += f64::from(track[at]) * tick_us;
        let when = (now_us * f64::from(RATE) / 1e6).round() as usize;
        if when > MAX_SECONDS * RATE as usize {
            return Err("CMX longo demais".into());
        }
        if track.get(at + 1) != Some(&0xff) {
            return Err("CMX com notas (partitura) ainda não lido".into());
        }
        let command = *track.get(at + 2).ok_or("CMX truncado")?;
        at += 3;
        if command == CMD_WAVE {
            let size = be16(track, at).ok_or("CMX truncado")?;
            let packet = track.get(at + 2..at + 2 + size).ok_or("CMX truncado")?;
            at += 2 + size;
            if packet.len() < 7 {
                return Err("evento de onda CMX curto".into());
            }
            let key = packet[0];
            let (mode, codec) = (packet[1] >> 6, packet[1] & 63);
            let continued = packet[6] & 1 != 0;
            let (samples, rate) = if mode == MODE_RECYCLE {
                let s = stored.get(&key).ok_or("CMX reusa uma onda que não guardou")?;
                (s.samples.clone(), s.rate)
            } else {
                let (samples, rate) = match codec {
                    CODEC_QCELP => {
                        if !continued {
                            decoders.insert(key, qcelp::Decoder::default());
                        }
                        let decoder = decoders.entry(key).or_default();
                        (decoder.decode_packets(&packet[7..]), qcelp::RATE)
                    }
                    CODEC_IMA => {
                        let info = be16(packet, 7).ok_or("CMX truncado")?;
                        let rate = *[8000, 16000, 32000]
                            .get(info >> 14)
                            .ok_or("taxa IMA reservada no CMX")?;
                        let block = info & 0xfff;
                        (wav::decode_ima_adpcm(&packet[9..], 1, block), rate)
                    }
                    _ => return Err(format!("codec {codec} no CMX")),
                };
                match stored.get_mut(&key) {
                    Some(s) if continued && s.codec == codec && s.rate == rate => {
                        s.samples.extend_from_slice(&samples)
                    }
                    _ => {
                        stored.insert(
                            key,
                            Stored {
                                samples: samples.clone(),
                                rate,
                                codec,
                            },
                        );
                    }
                }
                (samples, rate)
            };
            if mode != MODE_STORE {
                placed.push(Placed {
                    at: when,
                    channel: usize::from(key >> 6),
                    samples,
                    rate,
                });
            }
        } else {
            let value = *track.get(at).ok_or("CMX truncado")?;
            at += 1;
            match command {
                // Tempo: ticks per beat from the low nibble, beats per minute from the value.
                0xc0..=0xcf => {
                    let base = [6, 12, 24, 48, 96, 192, 384, 0, 15, 30, 60, 120, 240, 480, 960, 0]
                        [usize::from(command & 15)];
                    if base == 0 || value == 0 {
                        return Err("tempo inválido no CMX".into());
                    }
                    tick_us = 60e6 / (f64::from(base) * f64::from(value));
                }
                CMD_END => ended = true,
                CMD_VOLUME | CMD_PAN | CMD_MASTER => controls.push((when, command, value)),
                // Other controls do not change what is heard here.
                _ => {}
            }
        }
    }

    // Mix the channels, each placed sample resampled to the output rate.
    let length = placed
        .iter()
        .map(|p| p.at + p.samples.len() * RATE as usize / p.rate as usize)
        .max()
        .unwrap_or(0)
        .min(MAX_SECONDS * RATE as usize);
    let mut channels = vec![vec![0f32; length]; CHANNELS];
    for p in &placed {
        let step = f64::from(p.rate) / f64::from(RATE);
        let out = &mut channels[p.channel.min(CHANNELS - 1)];
        let count = p.samples.len() * RATE as usize / p.rate as usize;
        for i in 0..count {
            let Some(slot) = out.get_mut(p.at + i) else {
                break;
            };
            *slot += p.samples[((i as f64 * step) as usize).min(p.samples.len() - 1)];
        }
    }
    let (mut volume, mut pan, mut master) = ([1f32; CHANNELS], [32u8; CHANNELS], 1f32);
    let mut next = 0;
    let mut samples = vec![0f32; length * 2];
    for i in 0..length {
        while let Some(&(at, command, value)) = controls.get(next).filter(|c| c.0 <= i) {
            let ch = usize::from(value >> 6);
            match command {
                CMD_VOLUME => volume[ch] = f32::from(value & 63) / 63.0,
                CMD_PAN => pan[ch] = value & 63,
                _ => master = f32::from(value.min(127)) / 100.0,
            }
            let _ = at;
            next += 1;
        }
        for ch in 0..CHANNELS {
            let v = channels[ch][i] * volume[ch] * master;
            samples[i * 2] += v * (f32::from(63 - pan[ch]) / 31.0).min(1.0);
            samples[i * 2 + 1] += v * (f32::from(pan[ch]) / 32.0).min(1.0);
        }
    }
    for s in &mut samples {
        *s = s.clamp(-1.0, 1.0);
    }
    Ok(Sound::create(RATE, 2, samples))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A `cmid` with one metadata chunk and the given track.
    fn cmid(track: &[u8]) -> Vec<u8> {
        let mut header = b"wave\0\x01\x01".to_vec();
        let mut body = vec![0u8, 0, 2, 2, 1];
        body[..2].copy_from_slice(&((3 + header.len()) as u16).to_be_bytes());
        body.append(&mut header);
        body.extend(b"trac");
        body.extend((track.len() as u32).to_be_bytes());
        body.extend(track);
        let mut out = b"cmid".to_vec();
        out.extend((body.len() as u32).to_be_bytes());
        out.extend(body);
        out
    }

    #[test]
    fn plays_a_qcelp_wave_and_replays_it_by_key() {
        // Two blank-rate packets: 320 samples of decoded silence-ish noise floor.
        let payload = [0u8, 0];
        let mut wave = vec![0x00, (1 << 6) | CODEC_QCELP, 0, 0, 0, 0, 0];
        wave.extend(payload);
        let mut track = vec![0, 0xff, CMD_WAVE];
        track.extend((wave.len() as u16).to_be_bytes());
        track.extend(&wave);
        // 10 ticks later (100 ms), replay key 0.
        let recycle = [0x00, (MODE_RECYCLE << 6) | CODEC_QCELP, 0, 0, 0, 0, 0];
        track.extend([10, 0xff, CMD_WAVE]);
        track.extend((recycle.len() as u16).to_be_bytes());
        track.extend(recycle);
        track.extend([0, 0xff, CMD_END, 0]);
        let sound = decode(&cmid(&track)).unwrap();
        assert_eq!((sound.rate, sound.channels), (RATE, 2));
        // The replay starts at 800 samples and lasts 320.
        assert_eq!(sound.frames(), 800 + 320);
    }

    /// Decodes every `cmid` in `$BREWX_CMX_DIR` (extracted from `roms/`).
    #[test]
    #[ignore = "needs BREWX_CMX_DIR with real cmid files"]
    fn real_files_decode() {
        let dir = std::env::var("BREWX_CMX_DIR").expect("BREWX_CMX_DIR");
        let (mut ok, mut failed) = (0, std::collections::BTreeMap::<String, usize>::new());
        let mut seconds = 0.0;
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            match decode(&std::fs::read(entry.path()).unwrap()) {
                Ok(sound) => {
                    ok += 1;
                    seconds += sound.frames() as f64 / f64::from(sound.rate);
                    assert!((0..sound.n_samples()).all(|i| sound.read(i).is_finite()));
                }
                Err(e) => *failed.entry(e).or_default() += 1,
            }
        }
        println!("{ok} decoded ({seconds:.1} s), failed: {failed:?}");
        assert!(failed.is_empty());
    }

    #[test]
    fn a_score_is_refused_by_name() {
        let mut data = cmid(&[0, 0xff, CMD_END, 0]);
        data[10] = 1;
        assert!(decode(&data).unwrap_err().contains("partitura"));
    }
}
