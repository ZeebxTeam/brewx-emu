//! `IMedia` without sound: the object, its state machine and nothing audible.
//!
//! Games create a media object for their music as they start a level and call through it
//! without checking the result — Orcs & Elves did with `0x01005504` and jumped to address zero.
//! Until there is audio, a sound plays in silence: `Play` moves to the playing state and the
//! game carries on.

use super::{ECLASSNOTSUPPORT, Halt, Machine, SUCCESS};
use crate::cpu::CpuBackend;

/// `AEECLSID_MULTIMEDIA` (`AEEClassIDs.h`): the media classes are small offsets from it —
/// MIDI `+1`, MP3 `+2`, QCP `+3`, PMD `+4`, MIDIOUTMSG `+5`, MMF `+8`, ADPCM `+0xa`, AAC `+0xb`,
/// IMELODY `+0xc`, AMR `+0xe`, PCM `+0x11`. `+0xd` is `IMediaUtil`, a factory, not a player.
const AEECLSID_MULTIMEDIA: u32 = 0x0100_5500;
const MEDIAUTIL_OFFSET: u32 = 0xd;
/// The highest offset of a player class in the SDK list (`AEECLSID_MEDIADLS`).
const LAST_PLAYER_OFFSET: u32 = 0x13;

/// `AEEMedia.h`: `MM_STATE_IDLE`, `READY`, `PLAY`, ..., `PLAY_PAUSE`.
const MM_STATE_IDLE: u32 = 0;
const MM_STATE_READY: u32 = 2;
const MM_STATE_PLAY: u32 = 3;
const MM_STATE_PLAY_PAUSE: u32 = 5;
const MM_PARM_MEDIA_DATA: u32 = 1;

/// Whether `clsid` is one of the media player classes.
pub(super) fn is_player_class(clsid: u32) -> bool {
    clsid
        .checked_sub(AEECLSID_MULTIMEDIA)
        .is_some_and(|offset| offset <= LAST_PLAYER_OFFSET && offset != MEDIAUTIL_OFFSET)
}

impl Machine {
    pub(super) fn media_method(&mut self, name: &str) -> Result<Option<u32>, Halt> {
        let this = self.arg(0)?;
        let state = self.media.get(&this).copied().unwrap_or(MM_STATE_IDLE);
        let next = match name {
            "SetMediaParm" if self.arg(1)? == MM_PARM_MEDIA_DATA => MM_STATE_READY,
            "Play" => MM_STATE_PLAY,
            "Stop" => MM_STATE_READY,
            "Pause" if state == MM_STATE_PLAY => MM_STATE_PLAY_PAUSE,
            "Resume" if state == MM_STATE_PLAY_PAUSE => MM_STATE_PLAY,
            // int GetState(IMedia *, boolean *pbStateChanging): the state is the return value;
            // here nothing is ever halfway through a change.
            "GetState" => {
                let changing = self.arg(1)?;
                if changing != 0 {
                    self.cpu.write_mem(changing, &[0])?;
                }
                return Ok(Some(state));
            }
            // int GetMediaParm(IMedia *, int nParmID, int32 *pP1, int32 *pP2): nothing stored
            // yet, so the outputs are zero rather than left as whatever the game had there.
            "GetMediaParm" => {
                self.write_out(self.arg(2)?, 0)?;
                self.write_out(self.arg(3)?, 0)?;
                return Ok(Some(SUCCESS));
            }
            "RegisterNotify" | "SetMediaParm" | "Pause" | "Resume" | "Seek" => {
                return Ok(Some(SUCCESS));
            }
            "QueryInterface" => {
                self.write_out(self.arg(2)?, 0)?;
                return Ok(Some(ECLASSNOTSUPPORT));
            }
            "Release" => {
                self.media.remove(&this);
                return Ok(Some(0));
            }
            _ => return Ok(None),
        };
        self.media.insert(this, next);
        Ok(Some(SUCCESS))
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
