//! Motor de audio: streams WASAPI (vía cpal), buffer entre micrófono y salida, y la cadena de efectos.
//!
//! El micrófono y la salida pueden ser dispositivos distintos con relojes distintos. El callback de
//! entrada escribe en un buffer circular sin locks; el de salida lee de ahí con un remuestreador lineal
//! cuya velocidad se ajusta levemente según el nivel del buffer, para mantener la latencia baja y
//! estable sin cortes.

use crate::dsp::*;
use crate::params::{AtomicF32, Settings};
use crate::track::TrackData;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{BufferSize, BuildStreamError, FromSample, SampleFormat, SizedSample, Stream, StreamConfig};
use std::cell::UnsafeCell;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering::*};
use std::sync::{Arc, Mutex};

// ---------------------------------------------------------------- Buffer circular SPSC

pub struct Ring {
    buf: Box<[UnsafeCell<f32>]>,
    head: AtomicUsize,
    tail: AtomicUsize,
}

// Un solo productor (callback de entrada) y un solo consumidor (callback de salida).
unsafe impl Sync for Ring {}
unsafe impl Send for Ring {}

impl Ring {
    pub fn new(cap: usize) -> Self {
        Self {
            buf: (0..cap).map(|_| UnsafeCell::new(0.0)).collect(),
            head: AtomicUsize::new(0),
            tail: AtomicUsize::new(0),
        }
    }

    pub fn push(&self, v: f32) -> bool {
        let h = self.head.load(Relaxed);
        let t = self.tail.load(Acquire);
        if h.wrapping_sub(t) >= self.buf.len() {
            return false;
        }
        unsafe { *self.buf[h % self.buf.len()].get() = v };
        self.head.store(h.wrapping_add(1), Release);
        true
    }

    pub fn pop(&self) -> Option<f32> {
        let t = self.tail.load(Relaxed);
        let h = self.head.load(Acquire);
        if t == h {
            return None;
        }
        let v = unsafe { *self.buf[t % self.buf.len()].get() };
        self.tail.store(t.wrapping_add(1), Release);
        Some(v)
    }

    /// Espacio libre (lo usa el productor).
    pub fn free(&self) -> usize {
        self.buf.len() - self.head.load(Relaxed).wrapping_sub(self.tail.load(Acquire))
    }

    /// Solo debe llamarlo el consumidor.
    pub fn len(&self) -> usize {
        self.head.load(Acquire).wrapping_sub(self.tail.load(Relaxed))
    }
}

// ---------------------------------------------------------------- Estado compartido

#[derive(Default)]
pub struct Meters {
    pub in_peak: AtomicF32,
    pub out_l: AtomicF32,
    pub out_r: AtomicF32,
    pub gr_db: AtomicF32,
    pub deess_gr_db: AtomicF32,
    pub gate_open: AtomicBool,
    pub sample_rate: AtomicU32,
    pub in_block: AtomicU32,
    pub latency_frames: AtomicU32,
    pub xruns: AtomicU32,
    pub error: AtomicBool,
}

#[derive(Default)]
pub struct TrackShared {
    pub slot: Mutex<Option<Arc<TrackData>>>,
    pub gen: AtomicU32,
    pub playing: AtomicBool,
    /// Posición actual en frames de la pista (bits de un f64).
    pub pos: AtomicU64,
    pub seek_to: AtomicU64,
    pub seek_pending: AtomicBool,
    pub gain: AtomicF32,
    /// Loop A-B en segundos del original (bits de f64).
    pub loop_on: AtomicBool,
    pub loop_a: AtomicU64,
    pub loop_b: AtomicU64,
}

impl TrackShared {
    pub fn seek(&self, frame: f64) {
        self.seek_to.store(frame.to_bits(), Relaxed);
        self.seek_pending.store(true, Release);
        self.pos.store(frame.to_bits(), Relaxed);
    }
    pub fn position(&self) -> f64 {
        f64::from_bits(self.pos.load(Relaxed))
    }
}

pub struct RecShared {
    /// Frames [voz L, voz R, pista L, pista R].
    pub ring: Ring,
    pub on: AtomicBool,
    pub dropped: AtomicU32,
}

pub struct Shared {
    pub settings: Mutex<Settings>,
    pub meters: Meters,
    pub track: TrackShared,
    pub rec: RecShared,
    /// Muestras de la voz para el afinador (a la frecuencia de salida).
    pub tuner_ring: Ring,
    pub tuner_on: AtomicBool,
    /// Canal del micrófono: 0 = canal 1, 1 = canal 2, 2 = promedio 1+2.
    pub in_channel: AtomicU32,
}

impl Shared {
    pub fn new(s: Settings) -> Arc<Self> {
        Arc::new(Self {
            settings: Mutex::new(s),
            meters: Meters::default(),
            track: TrackShared::default(),
            rec: RecShared { ring: Ring::new(192_000 * 4 * 4), on: AtomicBool::new(false), dropped: AtomicU32::new(0) },
            tuner_ring: Ring::new(32_768),
            tuner_on: AtomicBool::new(false),
            in_channel: AtomicU32::new(0),
        })
    }
}

/// Toma la muestra del canal elegido de un frame de entrada.
#[inline]
pub fn pick_channel(sel: u32, channels: usize, sample: impl Fn(usize) -> f32) -> f32 {
    match (sel, channels) {
        (_, 1) | (0, _) => sample(0),
        (1, _) => sample(1),
        _ => 0.5 * (sample(0) + sample(1)),
    }
}

// ---------------------------------------------------------------- Procesador (vive en el hilo de audio)

pub(crate) struct Processor {
    shared: Arc<Shared>,
    ring: Arc<Ring>,
    sr: f32,
    base_step: f64,
    step: f64,
    frac: f64,
    s0: f32,
    s1: f32,
    primed: bool,

    s: Settings,
    in_gain: Smoother,
    master: Smoother,

    gate: Gate,
    eq: [Biquad; 4],
    eq_key: [f32; 4],
    comp: Compressor,
    deess: DeEsser,
    sat: Saturator,
    dbl: Doubler,
    delay: Delay,
    reverb: Reverb,
    was_on: [bool; 8],

    track: Option<Arc<TrackData>>,
    track_gen: u32,
    tpos: f64,
}

impl Processor {
    pub(crate) fn new(shared: Arc<Shared>, ring: Arc<Ring>, in_rate: f32, sr: f32) -> Self {
        let s = *shared.settings.lock().unwrap();
        let base_step = in_rate as f64 / sr as f64;
        Self {
            shared,
            ring,
            sr,
            base_step,
            step: base_step,
            frac: 0.0,
            s0: 0.0,
            s1: 0.0,
            primed: false,
            s,
            in_gain: Smoother::new(sr, 20.0, db_to_lin(s.input_gain_db)),
            master: Smoother::new(sr, 20.0, 0.0),
            gate: Gate::new(sr),
            eq: [Biquad::default(); 4],
            eq_key: [f32::NAN; 4],
            comp: Compressor::default(),
            deess: DeEsser::new(sr),
            sat: Saturator::default(),
            dbl: Doubler::new(sr),
            delay: Delay::new(sr),
            reverb: Reverb::new(sr),
            was_on: [false; 8],
            track: None,
            track_gen: u32::MAX,
            tpos: 0.0,
        }
    }

    #[inline]
    fn next_input(&mut self, underrun: &mut bool) -> f32 {
        self.frac += self.step;
        while self.frac >= 1.0 {
            self.frac -= 1.0;
            self.s0 = self.s1;
            match self.ring.pop() {
                Some(v) => self.s1 = v,
                None => {
                    *underrun = true;
                    self.s1 = 0.0;
                }
            }
        }
        self.s0 + (self.s1 - self.s0) * self.frac as f32
    }

    /// Llena `buf` (estéreo intercalado).
    pub(crate) fn process(&mut self, buf: &mut [f32]) {
        let frames = buf.len() / 2;
        if let Ok(g) = self.shared.settings.try_lock() {
            self.s = *g;
        }
        let s = self.s;
        let sr = self.sr;

        // Al activar un efecto se limpian sus buffers (sin "ecos viejos").
        let on = [s.gate_on, s.eq_on, s.comp_on, s.delay_on, s.reverb_on, s.deess_on, s.sat_on, s.dbl_on];
        let rising = |i: usize| on[i] && !self.was_on[i];
        if rising(0) {
            self.gate.reset();
        }
        if rising(1) {
            self.eq.iter_mut().for_each(Biquad::reset);
        }
        if rising(2) {
            self.comp.reset();
        }
        if rising(3) {
            self.delay.reset();
        }
        if rising(4) {
            self.reverb.reset();
        }
        if rising(5) {
            self.deess.reset();
        }
        if rising(6) {
            self.sat.reset();
        }
        if rising(7) {
            self.dbl.reset();
        }
        self.was_on = on;
        self.deess.set_freq(s.deess_freq);

        let key = [s.eq_low_db, s.eq_mid_freq, s.eq_mid_db, s.eq_high_db];
        if key != self.eq_key {
            configure_eq(&mut self.eq, &s, sr);
            self.eq_key = key;
        }

        let gate_th = db_to_lin(s.gate_thresh_db);
        let gate_rel = coef_ms(s.gate_release_ms, sr);
        let c_att = coef_ms(s.comp_attack_ms, sr);
        let c_rel = coef_ms(s.comp_release_ms, sr);
        let tone_c = 1.0 - (-2.0 * std::f32::consts::PI * s.delay_tone_hz / sr).exp();
        let in_g = db_to_lin(s.input_gain_db);
        let master_g = if s.master_db <= -59.5 { 0.0 } else { db_to_lin(s.master_db) };

        // ---- Pista de fondo
        let shared = self.shared.clone();
        let tr = &shared.track;
        let gen = tr.gen.load(Acquire);
        if gen != self.track_gen {
            if let Ok(slot) = tr.slot.try_lock() {
                self.track = slot.clone();
                self.track_gen = gen;
                self.tpos = self.track.as_ref().map(|t| t.start_frame).unwrap_or(0.0);
            }
        }
        if tr.seek_pending.swap(false, AcqRel) {
            self.tpos = f64::from_bits(tr.seek_to.load(Relaxed));
        }
        let playing = tr.playing.load(Relaxed) && self.track.is_some();
        let t_step = self.track.as_ref().map(|t| t.sample_rate as f64 / sr as f64).unwrap_or(1.0);
        let trk_g = tr.gain.get();
        // Loop A-B convertido a frames de la versión actual de la pista.
        let lp = match &self.track {
            Some(t) if tr.loop_on.load(Relaxed) => {
                let a = t.frame_at(f64::from_bits(tr.loop_a.load(Relaxed)));
                let b = t.frame_at(f64::from_bits(tr.loop_b.load(Relaxed)));
                (b > a + 1000.0).then_some((a, b))
            }
            _ => None,
        };

        // ---- Afinador y grabación (se deciden por bloque)
        let tuner = shared.tuner_on.load(Relaxed) && shared.tuner_ring.free() >= frames;
        let rec = shared.rec.on.load(Acquire);
        let rec = if rec && shared.rec.ring.free() < frames * 4 {
            shared.rec.dropped.fetch_add(1, Relaxed);
            false
        } else {
            rec
        };

        // ---- Sincronización micrófono -> salida
        let fill = self.ring.len() as f64;
        let in_block = self.shared.meters.in_block.load(Relaxed) as f64;
        let target = in_block.max(frames as f64 * self.base_step) * 1.5 + 32.0;
        if !self.primed {
            if fill >= target {
                self.primed = true;
                self.frac = 0.0;
            }
        } else {
            if fill > target * 4.0 + 4096.0 {
                // Se acumuló demasiado (p. ej. tras un tirón del sistema): descartamos el exceso.
                for _ in 0..(fill - target) as usize {
                    self.ring.pop();
                }
            }
            let err = ((fill - target) / target).clamp(-1.0, 1.0);
            self.step = self.base_step * (1.0 + err * 0.004);
        }
        self.shared
            .meters
            .latency_frames
            .store((target / self.base_step) as u32 + frames as u32, Relaxed);

        let mut underrun = false;
        let (mut in_pk, mut l_pk, mut r_pk, mut gr_min, mut dgr_min) = (0.0f32, 0.0f32, 0.0f32, 0.0f32, 0.0f32);

        for i in 0..frames {
            let mut x = if self.primed { self.next_input(&mut underrun) } else { 0.0 };
            x *= self.in_gain.next(in_g);
            in_pk = in_pk.max(x.abs());
            if tuner {
                shared.tuner_ring.push(x);
            }

            if s.gate_on {
                x = self.gate.process(x, gate_th, gate_rel);
            }
            if s.eq_on {
                if s.eq_hpf {
                    x = self.eq[0].process(x);
                }
                x = self.eq[1].process(x);
                x = self.eq[2].process(x);
                x = self.eq[3].process(x);
            }
            if s.comp_on {
                let gr = self.comp.process(x, s.comp_thresh_db, s.comp_ratio, c_att, c_rel);
                gr_min = gr_min.min(gr);
                x *= db_to_lin(gr + s.comp_makeup_db);
            }
            if s.deess_on {
                let (y, g) = self.deess.process(x, s.deess_thresh_db, s.deess_range_db);
                x = y;
                dgr_min = dgr_min.min(g);
            }
            if s.sat_on {
                x = self.sat.process(x, s.sat_drive, sr);
            }

            let (mut l, mut r) = (x, x);
            if s.dbl_on {
                let (a, b) = self.dbl.process(x, s.dbl_motion);
                let (near, far) = (0.5 + 0.5 * s.dbl_width, 0.5 - 0.5 * s.dbl_width);
                l += (a * near + b * far) * s.dbl_mix;
                r += (b * near + a * far) * s.dbl_mix;
            }
            if s.delay_on {
                let (dl, dr) =
                    self.delay.process((l + r) * 0.5, s.delay_time_ms, s.delay_feedback, tone_c, s.delay_pingpong);
                l += dl * s.delay_mix;
                r += dr * s.delay_mix;
            }
            if s.reverb_on {
                let (rl, rr) = self.reverb.process((l + r) * 0.5, s.reverb_size, s.reverb_damp, s.reverb_predelay_ms);
                l += rl * s.reverb_mix;
                r += rr * s.reverb_mix;
            }

            let (mut ta, mut tb) = (0.0, 0.0);
            if playing {
                if let Some(t) = &self.track {
                    let (a, b) = t.read(self.tpos);
                    ta = a * trk_g;
                    tb = b * trk_g;
                    self.tpos += t_step;
                    if let Some((la, lb)) = lp {
                        if self.tpos >= lb {
                            self.tpos = la;
                        }
                    }
                }
            }
            if rec {
                let q = &shared.rec.ring;
                q.push(l);
                q.push(r);
                q.push(ta);
                q.push(tb);
            }
            l += ta;
            r += tb;

            let m = self.master.next(master_g);
            l = (l * m).clamp(-1.0, 1.0);
            r = (r * m).clamp(-1.0, 1.0);
            l_pk = l_pk.max(l.abs());
            r_pk = r_pk.max(r.abs());
            buf[2 * i] = l;
            buf[2 * i + 1] = r;
        }

        if underrun {
            // Nos quedamos sin muestras del micrófono: re-llenamos el colchón.
            self.primed = false;
            self.shared.meters.xruns.fetch_add(1, Relaxed);
        }

        if let Some(t) = &self.track {
            if playing && self.tpos >= t.frames as f64 {
                self.tpos = 0.0;
                tr.playing.store(false, Relaxed);
            }
        }
        if playing {
            tr.pos.store(self.tpos.to_bits(), Relaxed);
        }

        let m = &self.shared.meters;
        m.in_peak.max(in_pk);
        m.out_l.max(l_pk);
        m.out_r.max(r_pk);
        m.gr_db.set(if s.comp_on { gr_min } else { 0.0 });
        m.deess_gr_db.set(if s.deess_on { dgr_min } else { 0.0 });
        m.gate_open.store(s.gate_on && self.gate.open, Relaxed);
    }
}

// ---------------------------------------------------------------- Streams

fn build_input<T>(dev: &cpal::Device, cfg: &StreamConfig, ring: Arc<Ring>, shared: Arc<Shared>) -> Result<Stream, BuildStreamError>
where
    T: SizedSample,
    f32: FromSample<T>,
{
    let ch = cfg.channels as usize;
    let err_shared = shared.clone();
    dev.build_input_stream(
        cfg,
        move |data: &[T], _: &cpal::InputCallbackInfo| {
            let sel = shared.in_channel.load(Relaxed);
            for f in data.chunks_exact(ch) {
                ring.push(pick_channel(sel, ch, |i| f[i].to_sample::<f32>()));
            }
            shared.meters.in_block.store((data.len() / ch) as u32, Relaxed);
        },
        move |e| {
            eprintln!("Error de entrada: {e}");
            err_shared.meters.error.store(true, Relaxed);
        },
        None,
    )
}

fn build_output<T>(dev: &cpal::Device, cfg: &StreamConfig, mut proc: Processor) -> Result<Stream, BuildStreamError>
where
    T: SizedSample + FromSample<f32>,
{
    let ch = cfg.channels as usize;
    let err_shared = proc.shared.clone();
    let mut scratch = vec![0.0f32; 16384];
    dev.build_output_stream(
        cfg,
        move |data: &mut [T], _: &cpal::OutputCallbackInfo| {
            let frames = data.len() / ch;
            if scratch.len() < frames * 2 {
                scratch.resize(frames * 2, 0.0);
            }
            proc.process(&mut scratch[..frames * 2]);
            for (i, f) in data.chunks_exact_mut(ch).enumerate() {
                let (l, r) = (scratch[2 * i], scratch[2 * i + 1]);
                if ch == 1 {
                    f[0] = T::from_sample((l + r) * 0.5);
                } else {
                    f[0] = T::from_sample(l);
                    f[1] = T::from_sample(r);
                    for x in &mut f[2..] {
                        *x = T::EQUILIBRIUM;
                    }
                }
            }
        },
        move |e| {
            eprintln!("Error de salida: {e}");
            err_shared.meters.error.store(true, Relaxed);
        },
        None,
    )
}

/// Intenta un buffer chico (256 muestras) y si el driver no lo acepta usa el predeterminado.
fn with_fallback(
    cfg: &StreamConfig,
    build: impl Fn(&StreamConfig) -> Result<Stream, BuildStreamError>,
) -> Result<Stream, BuildStreamError> {
    let mut c = cfg.clone();
    c.buffer_size = BufferSize::Fixed(256);
    match build(&c) {
        Ok(s) => Ok(s),
        Err(_) => {
            c.buffer_size = BufferSize::Default;
            build(&c)
        }
    }
}

pub fn list_devices() -> (Vec<String>, Vec<String>) {
    let host = cpal::default_host();
    let ins = host
        .input_devices()
        .map(|it| it.filter_map(|d| d.name().ok()).collect())
        .unwrap_or_default();
    let outs = host
        .output_devices()
        .map(|it| it.filter_map(|d| d.name().ok()).collect())
        .unwrap_or_default();
    (ins, outs)
}

/// Motor activo: el backend WASAPI propio (baja latencia) o, si falla, cpal.
pub enum Engine {
    Low(crate::lowlat::LowLatencyEngine),
    Compat(#[allow(dead_code)] CompatEngine),
}

impl Engine {
    pub fn start(shared: Arc<Shared>, input: Option<&str>, output: Option<&str>, exclusive: bool) -> Result<Self, String> {
        shared.meters.error.store(false, Relaxed);
        shared.meters.xruns.store(0, Relaxed);
        shared.meters.in_block.store(0, Relaxed);
        match crate::lowlat::LowLatencyEngine::start(shared.clone(), input, output, exclusive) {
            Ok(e) => Ok(Engine::Low(e)),
            Err(e) => {
                eprintln!("Backend de baja latencia falló ({e}); uso el modo compatible.");
                shared.meters.error.store(false, Relaxed);
                CompatEngine::start(shared, input, output).map(Engine::Compat)
            }
        }
    }

    /// Entrada y salida en modo exclusivo (la latencia más baja).
    pub fn exclusive(&self) -> bool {
        matches!(self, Engine::Low(e) if e.input.mode == crate::lowlat::Mode::Exclusive && e.output.mode == crate::lowlat::Mode::Exclusive)
    }

    pub fn describe(&self) -> String {
        match self {
            Engine::Low(e) => e.describe(),
            Engine::Compat(_) => crate::i18n::tr("Compatible", "Compatibility").into(),
        }
    }
}

pub struct CompatEngine {
    _input: Stream,
    _output: Stream,
}

impl CompatEngine {
    pub fn start(shared: Arc<Shared>, input: Option<&str>, output: Option<&str>) -> Result<Self, String> {
        let host = cpal::default_host();
        let by_name = |d: &cpal::Device, n: &str| d.name().map(|x| x == n).unwrap_or(false);

        let in_dev = input
            .and_then(|n| host.input_devices().ok().and_then(|mut it| it.find(|d| by_name(d, n))))
            .or_else(|| host.default_input_device())
            .ok_or(crate::i18n::tr("No se encontró ningún micrófono", "No microphone found"))?;
        let out_dev = output
            .and_then(|n| host.output_devices().ok().and_then(|mut it| it.find(|d| by_name(d, n))))
            .or_else(|| host.default_output_device())
            .ok_or(crate::i18n::tr("No se encontró ninguna salida de audio", "No audio output found"))?;

        let in_sc = in_dev.default_input_config().map_err(|e| format!("{}: {e}", crate::i18n::tr("Micrófono", "Microphone")))?;
        let out_sc = out_dev.default_output_config().map_err(|e| format!("{}: {e}", crate::i18n::tr("Salida", "Output")))?;
        let (in_fmt, out_fmt) = (in_sc.sample_format(), out_sc.sample_format());
        let (in_cfg, out_cfg) = (in_sc.config(), out_sc.config());
        let in_rate = in_cfg.sample_rate.0 as f32;
        let out_rate = out_cfg.sample_rate.0 as f32;

        let ring = Arc::new(Ring::new((in_rate as usize).max(48000) * 2));
        let m = &shared.meters;
        m.error.store(false, Relaxed);
        m.xruns.store(0, Relaxed);
        m.in_block.store(0, Relaxed);
        m.sample_rate.store(out_cfg.sample_rate.0, Relaxed);

        let output = with_fallback(&out_cfg, |c| {
            let p = Processor::new(shared.clone(), ring.clone(), in_rate, out_rate);
            match out_fmt {
                SampleFormat::F32 => build_output::<f32>(&out_dev, c, p),
                SampleFormat::I16 => build_output::<i16>(&out_dev, c, p),
                SampleFormat::I32 => build_output::<i32>(&out_dev, c, p),
                SampleFormat::U16 => build_output::<u16>(&out_dev, c, p),
                _ => Err(BuildStreamError::StreamConfigNotSupported),
            }
        })
        .map_err(|e| format!("{}: {e}", crate::i18n::tr("Salida", "Output")))?;

        let input = with_fallback(&in_cfg, |c| match in_fmt {
            SampleFormat::F32 => build_input::<f32>(&in_dev, c, ring.clone(), shared.clone()),
            SampleFormat::I16 => build_input::<i16>(&in_dev, c, ring.clone(), shared.clone()),
            SampleFormat::I32 => build_input::<i32>(&in_dev, c, ring.clone(), shared.clone()),
            SampleFormat::U16 => build_input::<u16>(&in_dev, c, ring.clone(), shared.clone()),
            _ => Err(BuildStreamError::StreamConfigNotSupported),
        })
        .map_err(|e| format!("{}: {e}", crate::i18n::tr("Micrófono", "Microphone")))?;

        output.play().map_err(|e| format!("{}: {e}", crate::i18n::tr("Salida", "Output")))?;
        input.play().map_err(|e| format!("{}: {e}", crate::i18n::tr("Micrófono", "Microphone")))?;
        Ok(Self { _input: input, _output: output })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Simula un micrófono a 48 kHz (bloques de 480) y una salida a 44.1 kHz (bloques de 441) con
    /// un pequeño desvío de reloj, y verifica que no haya cortes y que la latencia quede acotada.
    #[test]
    fn sincronizacion_sin_cortes_y_latencia_estable() {
        let shared = Shared::new(Settings::default());
        let ring = Arc::new(Ring::new(96000));
        let mut p = Processor::new(shared.clone(), ring.clone(), 48000.0, 44100.0);
        let mut out = vec![0.0f32; 441 * 2];
        let in_rate = 48000.0 * 1.0007; // reloj del micrófono 0.07 % más rápido
        let (mut t_in, mut t_out, mut phase) = (0.0f64, 0.0f64, 0.0f32);
        let mut max_fill = 0;
        for _ in 0..(20 * 100) {
            // 20 s de audio en pasos de 10 ms
            while t_in <= t_out {
                for _ in 0..480 {
                    phase += 0.05;
                    ring.push(phase.sin() * 0.3);
                }
                shared.meters.in_block.store(480, Relaxed);
                t_in += 480.0 / in_rate;
            }
            p.process(&mut out);
            t_out += 441.0 / 44100.0;
            max_fill = max_fill.max(ring.len());
        }
        let xruns = shared.meters.xruns.load(Relaxed);
        let lat_ms = shared.meters.latency_frames.load(Relaxed) as f32 / 44.1;
        assert!(xruns <= 1, "cortes: {xruns}");
        assert!(max_fill < 4096, "el buffer creció demasiado: {max_fill}");
        assert!(lat_ms < 40.0, "latencia {lat_ms} ms");
        assert!(out.iter().any(|x| x.abs() > 0.01), "no sale audio");
    }
}
