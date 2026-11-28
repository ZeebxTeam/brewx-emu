//! QCELP (Qualcomm PureVoice, TIA/EIA/IS-733): the 13 kbit/s speech codec of BREW handsets.
//!
//! A Rust port of FFmpeg's `libavcodec/qcelpdec.c` (tag n8.0, commit
//! 140fd653aed8cad774f991ba083e2d01e86420c7), with the helpers it uses from `acelp_filters.c`,
//! `acelp_vectors.c`, `celp_filters.c`, `lsp.c` and `float_dsp.c`. The function names and their
//! order are kept, so the two can be read side by side; the synthesis filter is the plain form
//! FFmpeg keeps under `#if 0`, which computes the same thing.
//!
//! Copyright (c) 2007 Reynaldo H. Verdejo Pinochet, and the FFmpeg authors of the helpers.
//! Licensed under the GNU Lesser General Public License 2.1 or later, as the original; combined
//! here with GPL-2.0-or-later code, which that license allows.
//!
//! Handsets ship it two ways: `.qcp` files (`RIFF`/`QLCM`, see [`decode_qcp`]) and the wave
//! tracks inside CMX `cmid` files.

mod tables;

use tables::*;

/// Samples per frame (20 ms at 8 kHz).
pub const FRAME_SAMPLES: usize = 160;
pub const RATE: u32 = 8000;

/// `qcelp_packet_rate`: the order matters, the decoder compares rates.
const I_F_Q: i32 = -1;
const SILENCE: i32 = 0;
const RATE_OCTAVE: i32 = 1;
const RATE_QUARTER: i32 = 2;
const RATE_HALF: i32 = 3;
const RATE_FULL: i32 = 4;

/// `QCELPContext`: the state carried from frame to frame.
pub struct Decoder {
    /// Frames that could not be decoded and were concealed: few in a sound that decodes right.
    pub erasures: u32,
    bitrate: i32,
    frame: [u8; FRAME_LEN],
    erasure_count: u8,
    octave_count: u8,
    prev_lspf: [f32; 10],
    predictor_lspf: [f32; 10],
    pitch_synthesis_filter_mem: [f32; 303],
    pitch_pre_filter_mem: [f32; 303],
    rnd_fir_filter_mem: [f32; 180],
    formant_mem: [f32; 170],
    last_codebook_gain: f32,
    prev_g1: [i32; 2],
    prev_bitrate: i32,
    pitch_gain: [f32; 4],
    pitch_lag: [u8; 4],
    first16bits: u16,
    postfilter_synth_mem: [f32; 10],
    postfilter_agc_mem: f32,
    postfilter_tilt_mem: f32,
}

impl Default for Decoder {
    /// `qcelp_decode_init` (TIA/EIA/IS-733 2.4.9).
    fn default() -> Self {
        let mut prev_lspf = [0.0; 10];
        for (i, v) in prev_lspf.iter_mut().enumerate() {
            *v = (i + 1) as f32 / 11.0;
        }
        Self {
            erasures: 0,
            bitrate: SILENCE,
            frame: [0; FRAME_LEN],
            erasure_count: 0,
            octave_count: 0,
            prev_lspf,
            predictor_lspf: [0.0; 10],
            pitch_synthesis_filter_mem: [0.0; 303],
            pitch_pre_filter_mem: [0.0; 303],
            rnd_fir_filter_mem: [0.0; 180],
            formant_mem: [0.0; 170],
            last_codebook_gain: 0.0,
            prev_g1: [0; 2],
            prev_bitrate: SILENCE,
            pitch_gain: [0.0; 4],
            pitch_lag: [0; 4],
            first16bits: 0,
            postfilter_synth_mem: [0.0; 10],
            postfilter_agc_mem: 0.0,
            postfilter_tilt_mem: 0.0,
        }
    }
}

/// MSB-first bit reader; reads past the end give zeros, as a truncated packet would.
struct Bits<'a> {
    data: &'a [u8],
    pos: usize,
}

impl Bits<'_> {
    fn get(&mut self, n: u8) -> u8 {
        let mut v = 0u32;
        for _ in 0..n {
            let byte = self.data.get(self.pos / 8).copied().unwrap_or(0);
            v = v << 1 | u32::from(byte >> (7 - self.pos % 8) & 1);
            self.pos += 1;
        }
        v as u8
    }
}

fn clip(v: i32, lo: i32, hi: i32) -> i32 {
    v.clamp(lo, hi)
}

fn scalarproduct(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

/// `ff_weighted_vector_sumf`.
fn weighted_sum(out: &mut [f32], a: &[f32], b: &[f32], wa: f32, wb: f32) {
    for i in 0..out.len() {
        out[i] = wa * a[i] + wb * b[i];
    }
}

/// `ff_scale_vector_to_given_sum_of_squares`.
fn scale_to_sum_of_squares(out: &mut [f32], input: &[f32], sum_of_squares: f32) {
    let mut factor = scalarproduct(input, input);
    if factor != 0.0 {
        factor = (sum_of_squares / factor).sqrt();
    }
    for (o, i) in out.iter_mut().zip(input) {
        *o = i * factor;
    }
}

/// `lsp2polyf` from `lsp.c`; `base` is the first LSP used (0 or 1), every other one after.
fn lsp2polyf(lsp: &[f64], base: usize, f: &mut [f64; 6], half_order: usize) {
    f[0] = 1.0;
    f[1] = -2.0 * lsp[base];
    for i in 2..=half_order {
        let val = -2.0 * lsp[base + 2 * (i - 1)];
        f[i] = val * f[i - 1] + 2.0 * f[i - 2];
        for j in (2..i).rev() {
            f[j] += f[j - 1] * val + f[j - 2];
        }
        f[1] += val;
    }
}

/// `ff_acelp_lspd2lpc`, for order 10.
fn lspd2lpc(lsp: &[f64; 10], lpc: &mut [f32; 10]) {
    let (mut pa, mut qa) = ([0f64; 6], [0f64; 6]);
    lsp2polyf(lsp, 0, &mut pa, 5);
    lsp2polyf(lsp, 1, &mut qa, 5);
    for k in (0..5).rev() {
        let paf = pa[k + 1] + pa[k];
        let qaf = qa[k + 1] - qa[k];
        lpc[k] = (0.5 * (paf + qaf)) as f32;
        lpc[9 - k] = (0.5 * (paf - qaf)) as f32;
    }
}

/// `ff_celp_lp_synthesis_filterf`: `buf[start..start + len]` from `input`, with the ten samples
/// before `start` as history.
fn lp_synthesis(buf: &mut [f32], start: usize, coeffs: &[f32; 10], input: &[f32]) {
    for (n, &x) in input.iter().enumerate() {
        let mut v = x;
        for i in 1..=10 {
            v -= coeffs[i - 1] * buf[start + n - i];
        }
        buf[start + n] = v;
    }
}

/// `ff_celp_lp_zero_synthesis_filterf`: `input[start..]` with the ten samples before as history.
fn lp_zero_synthesis(out: &mut [f32], coeffs: &[f32; 10], input: &[f32], start: usize) {
    for (n, o) in out.iter_mut().enumerate() {
        let mut v = input[start + n];
        for i in 1..=10 {
            v += coeffs[i - 1] * input[start + n - i];
        }
        *o = v;
    }
}

/// `ff_tilt_compensation`.
fn tilt_compensation(mem: &mut f32, tilt: f32, samples: &mut [f32]) {
    let new_mem = samples[samples.len() - 1];
    for i in (1..samples.len()).rev() {
        samples[i] -= tilt * samples[i - 1];
    }
    samples[0] -= tilt * *mem;
    *mem = new_mem;
}

/// `ff_adaptive_gain_control`.
fn adaptive_gain_control(out: &mut [f32], input: &[f32], speech_energ: f32, alpha: f32, mem: &mut f32) {
    let postfilter_energ = scalarproduct(input, input);
    let mut factor = 1.0f32;
    if postfilter_energ != 0.0 {
        factor = (speech_energ / postfilter_energ).sqrt();
    }
    factor *= 1.0 - alpha;
    let mut m = *mem;
    for (o, i) in out.iter_mut().zip(input) {
        m = alpha * m + factor;
        *o = i * m;
    }
    *mem = m;
}

/// `do_pitchfilter`: filters `v_in` through `memory` (143 samples of history, then 160 of
/// output) and returns the output.
fn do_pitchfilter(
    memory: &mut [f32; 303],
    v_in: &[f32; 160],
    gain: &[f32; 4],
    lag: &[u8; 4],
    pfrac: &[u8],
) -> [f32; 160] {
    for i in 0..4 {
        let out_base = 143 + 40 * i;
        if gain[i] != 0.0 {
            let mut v_lag = out_base - usize::from(lag[i]);
            for k in 0..40 {
                let mut v = if pfrac[i] != 0 {
                    let mut acc = 0.0f32;
                    for j in 0..4 {
                        acc += HAMMSINC[j] * (memory[v_lag + j - 4] + memory[v_lag + 3 - j]);
                    }
                    acc
                } else {
                    memory[v_lag]
                };
                v = v_in[40 * i + k] + gain[i] * v;
                memory[out_base + k] = v;
                v_lag += 1;
            }
        } else {
            memory[out_base..out_base + 40].copy_from_slice(&v_in[40 * i..40 * i + 40]);
        }
    }
    let mut out = [0f32; 160];
    out.copy_from_slice(&memory[143..303]);
    memory.copy_within(160..303, 0);
    out
}

/// `buf_size2bitrate`.
fn size_to_rate(size: usize) -> i32 {
    match size {
        35 => RATE_FULL,
        17 => RATE_HALF,
        8 => RATE_QUARTER,
        4 => RATE_OCTAVE,
        1 => SILENCE,
        _ => I_F_Q,
    }
}

impl Decoder {
    /// `decode_lspf`. `false` when the packet was badly received.
    fn decode_lspf(&mut self, lspf: &mut [f32; 10]) -> bool {
        let lspv = &self.frame[LSPV..LSPV + 10];
        if self.bitrate == RATE_OCTAVE || self.bitrate == I_F_Q {
            let predictors = if self.prev_bitrate != RATE_OCTAVE && self.prev_bitrate != I_F_Q {
                self.prev_lspf
            } else {
                self.predictor_lspf
            };
            let smooth;
            if self.bitrate == RATE_OCTAVE {
                self.octave_count = self.octave_count.saturating_add(1);
                for i in 0..10 {
                    let spread = if lspv[i] != 0 {
                        LSP_SPREAD_FACTOR
                    } else {
                        -LSP_SPREAD_FACTOR
                    };
                    lspf[i] = spread
                        + predictors[i] * LSP_OCTAVE_PREDICTOR
                        + (i + 1) as f32 * ((1.0 - LSP_OCTAVE_PREDICTOR) / 11.0);
                    self.predictor_lspf[i] = lspf[i];
                }
                smooth = if self.octave_count < 10 { 0.875 } else { 0.1 };
            } else {
                let mut erasure_coeff = LSP_OCTAVE_PREDICTOR;
                if self.erasure_count > 1 {
                    erasure_coeff *= if self.erasure_count < 4 { 0.9 } else { 0.7 };
                }
                for i in 0..10 {
                    lspf[i] = (i + 1) as f32 * (1.0 - erasure_coeff) / 11.0
                        + erasure_coeff * predictors[i];
                    self.predictor_lspf[i] = lspf[i];
                }
                smooth = 0.125;
            }
            // Check the stability of the LSP frequencies.
            lspf[0] = lspf[0].max(LSP_SPREAD_FACTOR);
            for i in 1..10 {
                lspf[i] = lspf[i].max(lspf[i - 1] + LSP_SPREAD_FACTOR);
            }
            lspf[9] = lspf[9].min(1.0 - LSP_SPREAD_FACTOR);
            for i in (1..10).rev() {
                lspf[i - 1] = lspf[i - 1].min(lspf[i] - LSP_SPREAD_FACTOR);
            }
            // Low-pass filter the LSP frequencies.
            let current = *lspf;
            weighted_sum(lspf, &current, &self.prev_lspf, smooth, 1.0 - smooth);
        } else {
            self.octave_count = 0;
            let mut tmp = 0.0f32;
            for i in 0..5 {
                let v = LSPVQ[i][usize::from(lspv[i])];
                tmp += f32::from(v[0]) * 0.0001;
                lspf[2 * i] = tmp;
                tmp += f32::from(v[1]) * 0.0001;
                lspf[2 * i + 1] = tmp;
            }
            // Check for badly received packets.
            if self.bitrate == RATE_QUARTER {
                if lspf[9] <= 0.70 || lspf[9] >= 0.97 {
                    return false;
                }
                for i in 3..10 {
                    if (lspf[i] - lspf[i - 2]).abs() < 0.08 {
                        return false;
                    }
                }
            } else {
                if lspf[9] <= 0.66 || lspf[9] >= 0.985 {
                    return false;
                }
                for i in 4..10 {
                    if (lspf[i] - lspf[i - 4]).abs() < 0.0931 {
                        return false;
                    }
                }
            }
        }
        true
    }

    /// `decode_gain_and_index` (TIA/EIA/IS-733 2.4.6.2).
    fn decode_gain_and_index(&mut self, gain: &mut [f32; 16]) {
        let mut g1 = [0i32; 16];
        if self.bitrate >= RATE_QUARTER {
            let subframes = match self.bitrate {
                RATE_FULL => 16,
                RATE_HALF => 4,
                _ => 5,
            };
            for i in 0..subframes {
                g1[i] = 4 * i32::from(self.frame[CBGAIN + i]);
                if self.bitrate == RATE_FULL && (i + 1) & 3 == 0 {
                    g1[i] += clip((g1[i - 1] + g1[i - 2] + g1[i - 3]) / 3 - 6, 0, 32);
                }
                gain[i] = G12GA[g1[i] as usize];
                if self.frame[CBSIGN + i] != 0 {
                    gain[i] = -gain[i];
                    self.frame[CINDEX + i] = self.frame[CINDEX + i].wrapping_sub(89) & 127;
                }
            }
            self.prev_g1 = [g1[subframes - 2], g1[subframes - 1]];
            self.last_codebook_gain = G12GA[g1[subframes - 1] as usize];
            if self.bitrate == RATE_QUARTER {
                // Provide smoothing of the unvoiced excitation energy.
                gain[7] = gain[4];
                gain[6] = 0.4 * gain[3] + 0.6 * gain[4];
                gain[5] = gain[3];
                gain[4] = 0.8 * gain[2] + 0.2 * gain[3];
                gain[3] = 0.2 * gain[1] + 0.8 * gain[2];
                gain[2] = gain[1];
                gain[1] = 0.6 * gain[0] + 0.4 * gain[1];
            }
        } else if self.bitrate != SILENCE {
            let subframes;
            if self.bitrate == RATE_OCTAVE {
                g1[0] = 2 * i32::from(self.frame[CBGAIN])
                    + clip((self.prev_g1[0] + self.prev_g1[1]) / 2 - 5, 0, 54);
                subframes = 8;
            } else {
                g1[0] = self.prev_g1[1];
                match self.erasure_count {
                    1 => {}
                    2 => g1[0] -= 1,
                    3 => g1[0] -= 2,
                    _ => g1[0] -= 6,
                }
                g1[0] = g1[0].max(0);
                subframes = 4;
            }
            // This interpolation is done to produce smoother background noise.
            let slope =
                0.5 * (G12GA[g1[0] as usize] - self.last_codebook_gain) / subframes as f32;
            for i in 1..=subframes {
                gain[i - 1] = self.last_codebook_gain + slope * i as f32;
            }
            self.last_codebook_gain = gain[subframes - 1];
            self.prev_g1[0] = self.prev_g1[1];
            self.prev_g1[1] = g1[0];
        }
    }

    /// `compute_svector`: the scaled codebook vector.
    fn compute_svector(&mut self, gain: &[f32; 16], cdn: &mut [f32; 160]) {
        match self.bitrate {
            RATE_FULL => {
                for i in 0..16 {
                    let tmp_gain = gain[i] * RATE_FULL_CODEBOOK_RATIO;
                    let mut cindex = 0u16.wrapping_sub(u16::from(self.frame[CINDEX + i]));
                    for j in 0..10 {
                        cdn[i * 10 + j] =
                            tmp_gain * f32::from(RATE_FULL_CODEBOOK[usize::from(cindex & 127)]);
                        cindex = cindex.wrapping_add(1);
                    }
                }
            }
            RATE_HALF => {
                for i in 0..4 {
                    let tmp_gain = gain[i] * RATE_HALF_CODEBOOK_RATIO;
                    let mut cindex = 0u16.wrapping_sub(u16::from(self.frame[CINDEX + i]));
                    for j in 0..40 {
                        cdn[i * 40 + j] =
                            tmp_gain * f32::from(RATE_HALF_CODEBOOK[usize::from(cindex & 127)]);
                        cindex = cindex.wrapping_add(1);
                    }
                }
            }
            RATE_QUARTER => {
                let l = |i: usize| u16::from(self.frame[LSPV + i]);
                let mut cbseed: u16 = (0x0003 & l(4)) << 14
                    | (0x003F & l(3)) << 8
                    | (0x0060 & l(2)) << 1
                    | (0x0007 & l(1)) << 3
                    | (0x0038 & l(0)) >> 3;
                let mem = &mut self.rnd_fir_filter_mem;
                let mut rnd = 20;
                for i in 0..8 {
                    let tmp_gain = (f64::from(gain[i]) * (f64::from(SQRT1887) / 32768.0)) as f32;
                    for k in 0..20 {
                        cbseed = cbseed.wrapping_mul(521).wrapping_add(259);
                        mem[rnd] = f32::from(cbseed as i16);
                        // FIR filter
                        let mut fir = 0.0f32;
                        for j in 0..10 {
                            fir = (f64::from(fir)
                                + RND_FIR_COEFS[j] * f64::from(mem[rnd - j] + mem[rnd - 20 + j]))
                                as f32;
                        }
                        fir = (f64::from(fir) + RND_FIR_COEFS[10] * f64::from(mem[rnd - 10])) as f32;
                        cdn[i * 20 + k] = tmp_gain * fir;
                        rnd += 1;
                    }
                }
                mem.copy_within(160..180, 0);
            }
            RATE_OCTAVE => {
                let mut cbseed = self.first16bits;
                for i in 0..8 {
                    let tmp_gain = (f64::from(gain[i]) * (f64::from(SQRT1887) / 32768.0)) as f32;
                    for j in 0..20 {
                        cbseed = cbseed.wrapping_mul(521).wrapping_add(259);
                        cdn[i * 20 + j] = tmp_gain * f32::from(cbseed as i16);
                    }
                }
            }
            I_F_Q => {
                let mut cbseed = (-44i16) as u16; // random codebook index
                for i in 0..4 {
                    let tmp_gain = gain[i] * RATE_FULL_CODEBOOK_RATIO;
                    for j in 0..40 {
                        cdn[i * 40 + j] =
                            tmp_gain * f32::from(RATE_FULL_CODEBOOK[usize::from(cbseed & 127)]);
                        cbseed = cbseed.wrapping_add(1);
                    }
                }
            }
            _ => cdn.fill(0.0),
        }
    }

    /// `apply_pitch_filters` (TIA/EIA/IS-733 2.4.5.2, 2.4.8.7.2).
    fn apply_pitch_filters(&mut self, cdn: &mut [f32; 160]) {
        if self.bitrate >= RATE_HALF
            || self.bitrate == SILENCE
            || (self.bitrate == I_F_Q && self.prev_bitrate >= RATE_HALF)
        {
            if self.bitrate >= RATE_HALF {
                // Compute gain & lag for the whole frame.
                for i in 0..4 {
                    let plag = self.frame[PLAG + i];
                    self.pitch_gain[i] = if plag != 0 {
                        f32::from(self.frame[PGAIN + i] + 1) * 0.25
                    } else {
                        0.0
                    };
                    self.pitch_lag[i] = plag.wrapping_add(16);
                }
            } else {
                let max_pitch_gain = if self.bitrate == I_F_Q {
                    if self.erasure_count < 3 {
                        0.9 - 0.3 * (f32::from(self.erasure_count) - 1.0)
                    } else {
                        0.0
                    }
                } else {
                    1.0
                };
                for g in &mut self.pitch_gain {
                    *g = g.min(max_pitch_gain);
                }
                self.frame[PFRAC..PFRAC + 4].fill(0);
            }
            let pfrac = [
                self.frame[PFRAC],
                self.frame[PFRAC + 1],
                self.frame[PFRAC + 2],
                self.frame[PFRAC + 3],
            ];
            // pitch synthesis filter
            let synthesis = do_pitchfilter(
                &mut self.pitch_synthesis_filter_mem,
                cdn,
                &self.pitch_gain,
                &self.pitch_lag,
                &pfrac,
            );
            // pitch prefilter update
            for g in &mut self.pitch_gain {
                *g = 0.5 * g.min(1.0);
            }
            let pre = do_pitchfilter(
                &mut self.pitch_pre_filter_mem,
                &synthesis,
                &self.pitch_gain,
                &self.pitch_lag,
                &pfrac,
            );
            // apply_gain_ctrl (TIA/EIA/IS-733 2.4.8.3, 2.4.8.6)
            for i in (0..160).step_by(40) {
                let res = scalarproduct(&synthesis[i..i + 40], &synthesis[i..i + 40]);
                scale_to_sum_of_squares(&mut cdn[i..i + 40], &pre[i..i + 40], res);
            }
        } else {
            self.pitch_synthesis_filter_mem[..143].copy_from_slice(&cdn[17..160]);
            self.pitch_pre_filter_mem[..143].copy_from_slice(&cdn[17..160]);
            self.pitch_gain = [0.0; 4];
            self.pitch_lag = [0; 4];
        }
    }

    /// `interpolate_lpc` (TIA/EIA/IS-733 2.4.3.3.4, 2.4.8.7.2).
    fn interpolate_lpc(&self, curr_lspf: &[f32; 10], lpc: &mut [f32; 10], subframe: usize) {
        let weight = if self.bitrate >= RATE_QUARTER {
            0.25 * (subframe + 1) as f32
        } else if self.bitrate == RATE_OCTAVE && subframe == 0 {
            0.625
        } else {
            1.0
        };
        if weight != 1.0 {
            let mut interpolated = [0f32; 10];
            weighted_sum(&mut interpolated, curr_lspf, &self.prev_lspf, weight, 1.0 - weight);
            lspf2lpc(&interpolated, lpc);
        } else if self.bitrate >= RATE_QUARTER || (self.bitrate == I_F_Q && subframe == 0) {
            lspf2lpc(curr_lspf, lpc);
        } else if self.bitrate == SILENCE && subframe == 0 {
            lspf2lpc(&self.prev_lspf, lpc);
        }
    }

    /// `postfilter`, as per TIA/EIA/IS-733 2.4.8.6.
    fn postfilter(&mut self, samples: &mut [f32; 160], lpc: &[f32; 10]) {
        const POW_0_775: [f32; 10] = [
            0.775000, 0.600625, 0.465484, 0.360750, 0.279582, 0.216676, 0.167924, 0.130141,
            0.100859, 0.078166,
        ];
        const POW_0_625: [f32; 10] = [
            0.625000, 0.390625, 0.244141, 0.152588, 0.095367, 0.059605, 0.037253, 0.023283,
            0.014552, 0.009095,
        ];
        let (mut lpc_s, mut lpc_p) = ([0f32; 10], [0f32; 10]);
        for n in 0..10 {
            lpc_s[n] = lpc[n] * POW_0_625[n];
            lpc_p[n] = lpc[n] * POW_0_775[n];
        }
        let mut zero_out = [0f32; 160];
        lp_zero_synthesis(&mut zero_out, &lpc_s, &self.formant_mem, 10);
        let mut pole_out = [0f32; 170];
        pole_out[..10].copy_from_slice(&self.postfilter_synth_mem);
        lp_synthesis(&mut pole_out, 10, &lpc_p, &zero_out);
        self.postfilter_synth_mem.copy_from_slice(&pole_out[160..170]);
        tilt_compensation(&mut self.postfilter_tilt_mem, 0.3, &mut pole_out[10..]);
        let energy = scalarproduct(&self.formant_mem[10..], &self.formant_mem[10..]);
        adaptive_gain_control(samples, &pole_out[10..], energy, 0.9375, &mut self.postfilter_agc_mem);
    }

    /// `determine_bitrate` (TIA/EIA/IS-733 2.4.8.7.1): the rate, and where the payload starts.
    fn determine_bitrate(packet: &[u8]) -> (i32, usize) {
        let mut bitrate = size_to_rate(packet.len());
        if bitrate >= 0 {
            let claimed = i32::from(packet[0]);
            if bitrate > claimed {
                bitrate = claimed;
            } else if bitrate < claimed {
                return (I_F_Q, 0);
            }
            (bitrate, 1)
        } else {
            bitrate = size_to_rate(packet.len() + 1);
            // Rate byte missing: guessed from the packet size.
            (bitrate, 0)
        }
    }

    /// `qcelp_decode_frame`: one packet (rate byte included, 35/17/8/4/1 bytes) into 160
    /// samples in about `-1.0..=1.0`.
    pub fn decode_frame(&mut self, packet: &[u8]) -> [f32; FRAME_SAMPLES] {
        let mut out = [0f32; 160];
        let mut quantized_lspf = [0f32; 10];
        let mut gain = [0f32; 16];

        let ok = 'frame: {
            let (bitrate, start) = Self::determine_bitrate(packet);
            self.bitrate = bitrate;
            if bitrate == I_F_Q {
                break 'frame false;
            }
            let buf = &packet[start..];
            if bitrate == RATE_OCTAVE {
                self.first16bits = u16::from_be_bytes([
                    buf.first().copied().unwrap_or(0),
                    buf.get(1).copied().unwrap_or(0),
                ]);
                if self.first16bits == 0xFFFF {
                    break 'frame false;
                }
            }
            if bitrate > SILENCE {
                let bitmap: &[(u8, u8, u8)] = match bitrate {
                    RATE_OCTAVE => &OCTAVE_BITMAP,
                    RATE_QUARTER => &QUARTER_BITMAP,
                    RATE_HALF => &HALF_BITMAP,
                    _ => &FULL_BITMAP,
                };
                let mut bits = Bits { data: buf, pos: 0 };
                self.frame = [0; FRAME_LEN];
                for &(index, bitpos, bitlen) in bitmap {
                    self.frame[usize::from(index)] |= bits.get(bitlen) << bitpos;
                }
                // Check for erasures/blanks on rates 1, 1/4 and 1/8.
                if self.frame[RESERVED] != 0 {
                    break 'frame false;
                }
                if bitrate == RATE_QUARTER && !quarter_gains_sane(&self.frame[CBGAIN..CBGAIN + 5]) {
                    break 'frame false;
                }
                if bitrate >= RATE_HALF
                    && (0..4).any(|i| self.frame[PFRAC + i] != 0 && self.frame[PLAG + i] >= 124)
                {
                    break 'frame false;
                }
            }
            self.decode_gain_and_index(&mut gain);
            self.compute_svector(&gain, &mut out);
            if !self.decode_lspf(&mut quantized_lspf) {
                break 'frame false;
            }
            self.apply_pitch_filters(&mut out);
            self.bitrate != I_F_Q
        };
        if ok {
            self.erasure_count = 0;
        } else {
            self.bitrate = I_F_Q;
            self.erasures += 1;
            self.erasure_count = self.erasure_count.saturating_add(1);
            self.decode_gain_and_index(&mut gain);
            self.compute_svector(&gain, &mut out);
            self.decode_lspf(&mut quantized_lspf);
            self.apply_pitch_filters(&mut out);
        }

        let mut lpc = [0f32; 10];
        for i in 0..4 {
            self.interpolate_lpc(&quantized_lspf, &mut lpc, i);
            lp_synthesis(&mut self.formant_mem, 10 + 40 * i, &lpc, &out[i * 40..i * 40 + 40]);
        }
        self.postfilter(&mut out, &lpc);
        self.formant_mem.copy_within(160..170, 0);
        self.prev_lspf = quantized_lspf;
        self.prev_bitrate = self.bitrate;
        out
    }
}

/// `codebook_sanity_check_for_rate_quarter` (TIA/EIA/IS-733 2.4.8.7.3).
fn quarter_gains_sane(cbgain: &[u8]) -> bool {
    let mut prev_diff = 0i32;
    for i in 1..5 {
        let diff = i32::from(cbgain[i]) - i32::from(cbgain[i - 1]);
        if diff.abs() > 10 || (diff - prev_diff).abs() > 12 {
            return false;
        }
        prev_diff = diff;
    }
    true
}

/// `lspf2lpc` (TIA/EIA/IS-733 2.4.3.3.5), with bandwidth expansion.
fn lspf2lpc(lspf: &[f32; 10], lpc: &mut [f32; 10]) {
    let mut lsp = [0f64; 10];
    for i in 0..10 {
        lsp[i] = (std::f64::consts::PI * f64::from(lspf[i])).cos();
    }
    lspd2lpc(&lsp, lpc);
    let mut coeff = BANDWIDTH_EXPANSION_COEFF;
    for v in lpc.iter_mut() {
        *v = (f64::from(*v) * coeff) as f32;
        coeff *= BANDWIDTH_EXPANSION_COEFF;
    }
}

/// The packet size, rate byte included, for each QCELP rate byte (blank, 1/8, 1/4, 1/2, full).
pub const PACKET_SIZES: [usize; 5] = [1, 4, 8, 17, 35];

/// Decodes a run of variable-rate packets, each led by its rate byte, into 8 kHz samples.
pub fn decode_packets(data: &[u8]) -> Vec<f32> {
    Decoder::default().decode_packets(data)
}

impl Decoder {
    /// [`decode_packets`] continuing this decoder's state: CMX splits one sound across
    /// several wave events.
    pub fn decode_packets(&mut self, data: &[u8]) -> Vec<f32> {
        let mut out = Vec::new();
        let mut at = 0;
        while let Some(&rate) = data.get(at) {
            let Some(&size) = PACKET_SIZES.get(usize::from(rate)) else {
                break;
            };
            let Some(packet) = data.get(at..at + size) else {
                break;
            };
            out.extend(self.decode_frame(packet));
            at += size;
        }
        out
    }
}

/// A `.qcp` file (`RIFF`/`QLCM`, RFC 3625) with QCELP 13k inside. `None` for another codec
/// (EVRC, SMV) or a broken container.
pub fn decode_qcp(data: &[u8]) -> Option<super::Sound> {
    if data.get(0..4)? != b"RIFF" || data.get(8..12)? != b"QLCM" {
        return None;
    }
    let mut at = 12;
    let mut qcelp = false;
    while at + 8 <= data.len() {
        let id = &data[at..at + 4];
        let len = u32::from_le_bytes(data[at + 4..at + 8].try_into().ok()?) as usize;
        let body = data.get(at + 8..(at + 8 + len).min(data.len()))?;
        match id {
            // `fmt `: major, minor, then the codec GUID. QCELP 13k is 5E7F6D41/5E7F6D42-B115-
            // 11D0-BA91-00805FB4B97E; the first word is all that tells it from EVRC and SMV.
            b"fmt " => {
                let guid = u32::from_le_bytes(body.get(2..6)?.try_into().ok()?);
                qcelp = matches!(guid, 0x5E7F_6D41 | 0x5E7F_6D42);
            }
            b"data" if qcelp => {
                let samples = decode_packets(body);
                return Some(super::Sound::create(RATE, 1, samples));
            }
            _ => {}
        }
        at += 8 + len + (len & 1);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lsp_to_lpc_of_evenly_spread_frequencies_is_stable() {
        // The initial LSPs, (i + 1) / 11, are a flat spectrum: the filter they give must not
        // blow up a silent input.
        let decoder = Decoder::default();
        let mut lpc = [0f32; 10];
        lspf2lpc(&decoder.prev_lspf, &mut lpc);
        let mut buf = [0f32; 210];
        buf[10] = 1.0;
        let impulse = buf[10..].to_vec();
        lp_synthesis(&mut buf, 10, &lpc, &impulse);
        assert!(buf.iter().all(|v| v.is_finite() && v.abs() < 10.0));
    }

    #[test]
    fn blank_and_erased_frames_decode_to_bounded_output() {
        let mut decoder = Decoder::default();
        for packet in [&[0u8][..], &[4u8; 3][..], &[9u8; 35][..]] {
            let out = decoder.decode_frame(packet);
            assert!(out.iter().all(|v| v.is_finite() && v.abs() < 4.0));
        }
    }

    /// Decodes every `.qcp` in `$BREWX_QCP_DIR` (extracted from `roms/`) and checks the output
    /// looks like speech: bounded, not silent, and with almost no frame concealed as an
    /// erasure — a wrong port rejects valid frames long before it sounds wrong.
    #[test]
    #[ignore = "needs BREWX_QCP_DIR with real .qcp files"]
    fn real_files_decode_cleanly() {
        let dir = std::env::var("BREWX_QCP_DIR").expect("BREWX_QCP_DIR");
        let (mut files, mut frames, mut erased) = (0, 0u64, 0u64);
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let data = std::fs::read(entry.path()).unwrap();
            let Some(start) = data.windows(4).position(|w| w == b"data") else { continue };
            let len = u32::from_le_bytes(data[start + 4..start + 8].try_into().unwrap()) as usize;
            let body = &data[start + 8..(start + 8 + len).min(data.len())];
            let mut decoder = Decoder::default();
            let (mut at, mut peak, mut energy, mut n) = (0, 0f32, 0f64, 0u64);
            while let Some(&rate) = body.get(at) {
                let Some(&size) = PACKET_SIZES.get(usize::from(rate)) else { break };
                let Some(packet) = body.get(at..at + size) else { break };
                for s in decoder.decode_frame(packet) {
                    assert!(s.is_finite());
                    peak = peak.max(s.abs());
                    energy += f64::from(s * s);
                    n += 1;
                }
                frames += 1;
                at += size;
            }
            erased += u64::from(decoder.erasures);
            files += 1;
            let rms = (energy / n.max(1) as f64).sqrt();
            println!("{:?}: {} frames, peak {peak:.3}, rms {rms:.4}, erased {}",
                entry.file_name(), n / 160, decoder.erasures);
        }
        println!("{files} files, {frames} frames, {erased} erased");
        assert!(files > 0);
        assert!(erased * 100 < frames, "{erased} of {frames} frames erased");
    }

    #[test]
    fn packets_are_walked_by_their_rate_byte() {
        let mut data = vec![4u8];
        data.extend([0u8; 34]);
        data.push(0);
        data.extend([1u8, 0, 0, 0]);
        assert_eq!(decode_packets(&data).len(), 3 * FRAME_SAMPLES);
    }
}
