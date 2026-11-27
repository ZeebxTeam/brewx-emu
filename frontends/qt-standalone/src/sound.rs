//! The host's sound card, through `cpal`.
//!
//! The machine runs on the Qt thread and `cpal` calls back on its own, so they meet in a queue:
//! each tick renders the sound of the time the game just advanced and appends it; the device
//! takes from the front. Too much queued is latency, so the queue is trimmed; too little is
//! silence, never a stall.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

use brewx::machine::Machine;

/// The most sound kept ahead of the device, in milliseconds.
const MAX_QUEUED_MS: u64 = 150;

pub struct SoundOut {
    queue: Arc<Mutex<VecDeque<i16>>>,
    rate: u32,
    /// Sample frames owed by earlier ticks, in thousandths: ticks are milliseconds, and the
    /// rate rarely divides evenly.
    owed: u64,
    _stream: cpal::Stream,
}

impl SoundOut {
    /// The default output device, or `None` when there is none (or it refuses): the game then
    /// runs muted.
    pub fn open() -> Option<Self> {
        let device = cpal::default_host().default_output_device()?;
        let config = device.default_output_config().ok()?;
        let rate = config.sample_rate().0;
        let channels = usize::from(config.channels());
        let queue = Arc::new(Mutex::new(VecDeque::<i16>::new()));
        let source = Arc::clone(&queue);
        // Our samples are stereo; extra device channels get silence, a mono device the left.
        let fill = move |out: &mut [f32]| {
            let mut queue = source.lock().unwrap_or_else(|e| e.into_inner());
            for frame in out.chunks_mut(channels) {
                let (l, r) = match (queue.pop_front(), queue.pop_front()) {
                    (Some(l), Some(r)) => (l, r),
                    _ => (0, 0),
                };
                for (i, s) in frame.iter_mut().enumerate() {
                    *s = match i {
                        0 => f32::from(l) / 32768.0,
                        1 => f32::from(r) / 32768.0,
                        _ => 0.0,
                    };
                }
            }
        };
        let stream = match config.sample_format() {
            cpal::SampleFormat::F32 => device.build_output_stream(
                &config.into(),
                move |out: &mut [f32], _| fill(out),
                |_| {},
                None,
            ),
            cpal::SampleFormat::I16 => {
                let mut wide = Vec::new();
                device.build_output_stream(
                    &config.into(),
                    move |out: &mut [i16], _| {
                        wide.resize(out.len(), 0.0);
                        fill(&mut wide);
                        for (o, w) in out.iter_mut().zip(&wide) {
                            *o = (w * 32767.0) as i16;
                        }
                    },
                    |_| {},
                    None,
                )
            }
            _ => return None,
        }
        .ok()?;
        stream.play().ok()?;
        Some(Self {
            queue,
            rate,
            owed: 0,
            _stream: stream,
        })
    }

    /// Renders the sound of `elapsed_ms` of game time and queues it for the device.
    pub fn feed(&mut self, machine: &mut Machine, elapsed_ms: u64) {
        self.owed += elapsed_ms * u64::from(self.rate);
        let frames = (self.owed / 1000) as usize;
        self.owed %= 1000;
        if frames == 0 {
            return;
        }
        let mut samples = vec![0i16; frames * 2];
        machine.render_audio(&mut samples, self.rate);
        let mut queue = self.queue.lock().unwrap_or_else(|e| e.into_inner());
        queue.extend(samples);
        let max = (MAX_QUEUED_MS * u64::from(self.rate) / 1000) as usize * 2;
        if queue.len() > max {
            let excess = queue.len() - max;
            queue.drain(..excess);
        }
    }

    /// Drops what is queued: a new game must not start with the old one's sound.
    pub fn clear(&mut self) {
        self.queue.lock().unwrap_or_else(|e| e.into_inner()).clear();
        self.owed = 0;
    }
}
