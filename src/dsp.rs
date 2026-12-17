//! Procesamiento de señal: gate, EQ (biquads), compresor, delay y reverb (Freeverb).

use crate::params::Settings;
use std::f64::consts::PI;

#[inline]
pub fn db_to_lin(db: f32) -> f32 {
    (db * 0.05 * std::f32::consts::LN_10).exp()
}

#[inline]
pub fn lin_to_db(x: f32) -> f32 {
    20.0 * x.max(1e-9).log10()
}

/// Evita números desnormalizados en lazos de realimentación (muy lentos en x86).
#[inline]
fn flush(x: f32) -> f32 {
    if x.abs() < 1e-15 {
        0.0
    } else {
        x
    }
}

/// Coeficiente de un filtro de un polo para una constante de tiempo en ms.
pub fn coef_ms(ms: f32, sr: f32) -> f32 {
    1.0 - (-1.0 / (ms.max(0.01) * 0.001 * sr)).exp()
}

/// Suavizado de parámetros para evitar "clics" al mover perillas.
pub struct Smoother {
    cur: f32,
    coef: f32,
}

impl Smoother {
    pub fn new(sr: f32, ms: f32, init: f32) -> Self {
        Self { cur: init, coef: coef_ms(ms, sr) }
    }
    #[inline]
    pub fn next(&mut self, target: f32) -> f32 {
        self.cur += (target - self.cur) * self.coef;
        self.cur
    }
}

// ---------------------------------------------------------------- Biquad / EQ

#[derive(Clone, Copy)]
pub enum FilterKind {
    HighPass,
    LowShelf,
    HighShelf,
    Peak,
}

#[derive(Clone, Copy, Default)]
pub struct Biquad {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    z1: f32,
    z2: f32,
}

impl Biquad {
    /// Fórmulas del "Audio EQ Cookbook" (R. Bristow-Johnson).
    pub fn set(&mut self, kind: FilterKind, sr: f32, freq: f32, q: f32, gain_db: f32) {
        let sr = sr as f64;
        let f = (freq as f64).clamp(10.0, sr * 0.45);
        let a = 10f64.powf(gain_db as f64 / 40.0);
        let w0 = 2.0 * PI * f / sr;
        let (s, c) = w0.sin_cos();
        let alpha = s / (2.0 * q as f64);
        let sa = 2.0 * a.sqrt() * alpha;
        let (b0, b1, b2, a0, a1, a2) = match kind {
            FilterKind::HighPass => (
                (1.0 + c) / 2.0,
                -(1.0 + c),
                (1.0 + c) / 2.0,
                1.0 + alpha,
                -2.0 * c,
                1.0 - alpha,
            ),
            FilterKind::Peak => (
                1.0 + alpha * a,
                -2.0 * c,
                1.0 - alpha * a,
                1.0 + alpha / a,
                -2.0 * c,
                1.0 - alpha / a,
            ),
            FilterKind::LowShelf => (
                a * ((a + 1.0) - (a - 1.0) * c + sa),
                2.0 * a * ((a - 1.0) - (a + 1.0) * c),
                a * ((a + 1.0) - (a - 1.0) * c - sa),
                (a + 1.0) + (a - 1.0) * c + sa,
                -2.0 * ((a - 1.0) + (a + 1.0) * c),
                (a + 1.0) + (a - 1.0) * c - sa,
            ),
            FilterKind::HighShelf => (
                a * ((a + 1.0) + (a - 1.0) * c + sa),
                -2.0 * a * ((a - 1.0) + (a + 1.0) * c),
                a * ((a + 1.0) + (a - 1.0) * c - sa),
                (a + 1.0) - (a - 1.0) * c + sa,
                2.0 * ((a - 1.0) - (a + 1.0) * c),
                (a + 1.0) - (a - 1.0) * c - sa,
            ),
        };
        self.b0 = (b0 / a0) as f32;
        self.b1 = (b1 / a0) as f32;
        self.b2 = (b2 / a0) as f32;
        self.a1 = (a1 / a0) as f32;
        self.a2 = (a2 / a0) as f32;
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.z1;
        self.z1 = flush(self.b1 * x - self.a1 * y + self.z2);
        self.z2 = flush(self.b2 * x - self.a2 * y);
        y
    }

    pub fn reset(&mut self) {
        self.z1 = 0.0;
        self.z2 = 0.0;
    }

    /// Respuesta en magnitud (dB) a una frecuencia: se usa para dibujar la curva del EQ.
    pub fn magnitude_db(&self, f: f32, sr: f32) -> f32 {
        let w = 2.0 * PI * f as f64 / sr as f64;
        let (s1, c1) = w.sin_cos();
        let (s2, c2) = (2.0 * w).sin_cos();
        let (b0, b1, b2) = (self.b0 as f64, self.b1 as f64, self.b2 as f64);
        let (a1, a2) = (self.a1 as f64, self.a2 as f64);
        let nr = b0 + b1 * c1 + b2 * c2;
        let ni = -(b1 * s1 + b2 * s2);
        let dr = 1.0 + a1 * c1 + a2 * c2;
        let di = -(a1 * s1 + a2 * s2);
        (10.0 * ((nr * nr + ni * ni) / (dr * dr + di * di)).log10()) as f32
    }
}

pub const EQ_HPF_HZ: f32 = 80.0;
pub const EQ_LOW_HZ: f32 = 160.0;
pub const EQ_HIGH_HZ: f32 = 7500.0;
pub const EQ_MID_Q: f32 = 0.9;

/// [low-cut, graves, medios, agudos]
pub fn configure_eq(b: &mut [Biquad; 4], s: &Settings, sr: f32) {
    b[0].set(FilterKind::HighPass, sr, EQ_HPF_HZ, 0.707, 0.0);
    b[1].set(FilterKind::LowShelf, sr, EQ_LOW_HZ, 0.707, s.eq_low_db);
    b[2].set(FilterKind::Peak, sr, s.eq_mid_freq, EQ_MID_Q, s.eq_mid_db);
    b[3].set(FilterKind::HighShelf, sr, EQ_HIGH_HZ, 0.707, s.eq_high_db);
}

// ---------------------------------------------------------------- Noise gate

pub struct Gate {
    env: f32,
    gain: f32,
    hold: u32,
    hold_len: u32,
    env_decay: f32,
    att: f32,
    pub open: bool,
}

impl Gate {
    pub fn new(sr: f32) -> Self {
        Self {
            env: 0.0,
            gain: 0.0,
            hold: 0,
            hold_len: (0.05 * sr) as u32,
            env_decay: (-1.0 / (0.005 * sr)).exp(),
            att: coef_ms(0.5, sr),
            open: false,
        }
    }

    pub fn reset(&mut self) {
        self.env = 0.0;
        self.gain = 0.0;
        self.hold = 0;
        self.open = false;
    }

    #[inline]
    pub fn process(&mut self, x: f32, thresh: f32, release_coef: f32) -> f32 {
        let a = x.abs();
        self.env = if a > self.env { a } else { self.env * self.env_decay };
        // Histéresis: abre en el umbral, cierra un poco por debajo, con un "hold" de 50 ms.
        if self.env > thresh {
            self.open = true;
            self.hold = self.hold_len;
        } else if self.env < thresh * 0.6 {
            if self.hold > 0 {
                self.hold -= 1;
            } else {
                self.open = false;
            }
        }
        let target = if self.open { 1.0 } else { 0.0 };
        let c = if target > self.gain { self.att } else { release_coef };
        self.gain += (target - self.gain) * c;
        x * self.gain
    }
}

// ---------------------------------------------------------------- Compresor

/// Compresor "feed-forward" con rodilla suave de 6 dB. Devuelve la reducción de ganancia en dB (<= 0).
#[derive(Default)]
pub struct Compressor {
    gr: f32,
}

impl Compressor {
    pub fn reset(&mut self) {
        self.gr = 0.0;
    }

    #[inline]
    pub fn process(&mut self, x: f32, thresh_db: f32, ratio: f32, att: f32, rel: f32) -> f32 {
        const KNEE: f32 = 6.0;
        let over = lin_to_db(x.abs()) - thresh_db;
        let slope = 1.0 / ratio - 1.0;
        let target = if 2.0 * over < -KNEE {
            0.0
        } else if 2.0 * over.abs() <= KNEE {
            slope * (over + KNEE * 0.5).powi(2) / (2.0 * KNEE)
        } else {
            slope * over
        };
        let c = if target < self.gr { att } else { rel };
        self.gr += (target - self.gr) * c;
        self.gr
    }
}

// ---------------------------------------------------------------- Delay estéreo

pub struct Delay {
    bl: Vec<f32>,
    br: Vec<f32>,
    w: usize,
    d: f32,
    lpl: f32,
    lpr: f32,
    sr: f32,
}

#[inline]
fn soft_clip(x: f32) -> f32 {
    let a = x.abs();
    if a < 0.8 {
        x
    } else {
        x.signum() * (0.8 + (a - 0.8).tanh() * 0.2)
    }
}

#[inline]
fn read_frac(buf: &[f32], w: usize, d: f32) -> f32 {
    let len = buf.len();
    let mut pos = w as f32 - d;
    if pos < 0.0 {
        pos += len as f32;
    }
    let i0 = pos as usize;
    let fr = pos - i0 as f32;
    let i0 = i0 % len;
    let i1 = (i0 + 1) % len;
    buf[i0] + (buf[i1] - buf[i0]) * fr
}

impl Delay {
    pub fn new(sr: f32) -> Self {
        let len = (sr * 2.0) as usize + 8;
        Self { bl: vec![0.0; len], br: vec![0.0; len], w: 0, d: -1.0, lpl: 0.0, lpr: 0.0, sr }
    }

    pub fn reset(&mut self) {
        self.bl.fill(0.0);
        self.br.fill(0.0);
        self.lpl = 0.0;
        self.lpr = 0.0;
    }

    /// Devuelve la señal húmeda (L, R).
    #[inline]
    pub fn process(&mut self, x: f32, time_ms: f32, fb: f32, tone_coef: f32, pingpong: bool) -> (f32, f32) {
        let len = self.bl.len();
        let target = (time_ms * 0.001 * self.sr).clamp(1.0, (len - 4) as f32);
        if self.d < 0.0 {
            self.d = target;
        }
        // El tiempo se desliza suave (como una cinta) en vez de saltar.
        self.d += (target - self.d) * 0.0004;
        let rl = read_frac(&self.bl, self.w, self.d);
        let rr = read_frac(&self.br, self.w, self.d);
        self.lpl = flush(self.lpl + (rl - self.lpl) * tone_coef);
        self.lpr = flush(self.lpr + (rr - self.lpr) * tone_coef);
        let (wl, wr) = if pingpong {
            (x + self.lpr * fb, self.lpl * fb)
        } else {
            (x + self.lpl * fb, x + self.lpr * fb)
        };
        self.bl[self.w] = soft_clip(wl);
        self.br[self.w] = soft_clip(wr);
        self.w = (self.w + 1) % len;
        (rl, rr)
    }
}

// ---------------------------------------------------------------- Reverb (Freeverb)

struct Comb {
    buf: Vec<f32>,
    i: usize,
    store: f32,
}

impl Comb {
    fn new(len: usize) -> Self {
        Self { buf: vec![0.0; len.max(1)], i: 0, store: 0.0 }
    }
    #[inline]
    fn process(&mut self, x: f32, fb: f32, d1: f32, d2: f32) -> f32 {
        let out = self.buf[self.i];
        self.store = flush(out * d2 + self.store * d1);
        self.buf[self.i] = x + self.store * fb;
        self.i += 1;
        if self.i == self.buf.len() {
            self.i = 0;
        }
        out
    }
}

struct Allpass {
    buf: Vec<f32>,
    i: usize,
}

impl Allpass {
    fn new(len: usize) -> Self {
        Self { buf: vec![0.0; len.max(1)], i: 0 }
    }
    #[inline]
    fn process(&mut self, x: f32) -> f32 {
        let b = self.buf[self.i];
        self.buf[self.i] = flush(x + b * 0.5);
        self.i += 1;
        if self.i == self.buf.len() {
            self.i = 0;
        }
        b - x
    }
}

pub struct Reverb {
    cl: Vec<Comb>,
    cr: Vec<Comb>,
    al: Vec<Allpass>,
    ar: Vec<Allpass>,
    pre: Vec<f32>,
    pw: usize,
    hp: Biquad,
    sr: f32,
}

const COMB_TUNING: [usize; 8] = [1116, 1188, 1277, 1356, 1422, 1491, 1557, 1617];
const ALLPASS_TUNING: [usize; 4] = [556, 441, 341, 225];
const STEREO_SPREAD: usize = 23;

impl Reverb {
    pub fn new(sr: f32) -> Self {
        let k = sr / 44100.0;
        let sc = |n: usize| (n as f32 * k) as usize;
        let mut hp = Biquad::default();
        hp.set(FilterKind::HighPass, sr, 180.0, 0.707, 0.0);
        Self {
            cl: COMB_TUNING.iter().map(|&n| Comb::new(sc(n))).collect(),
            cr: COMB_TUNING.iter().map(|&n| Comb::new(sc(n + STEREO_SPREAD))).collect(),
            al: ALLPASS_TUNING.iter().map(|&n| Allpass::new(sc(n))).collect(),
            ar: ALLPASS_TUNING.iter().map(|&n| Allpass::new(sc(n + STEREO_SPREAD))).collect(),
            pre: vec![0.0; (sr * 0.25) as usize + 2],
            pw: 0,
            hp,
            sr,
        }
    }

    pub fn reset(&mut self) {
        for c in self.cl.iter_mut().chain(self.cr.iter_mut()) {
            c.buf.fill(0.0);
            c.store = 0.0;
        }
        for a in self.al.iter_mut().chain(self.ar.iter_mut()) {
            a.buf.fill(0.0);
        }
        self.pre.fill(0.0);
        self.hp.reset();
    }

    /// Devuelve la señal húmeda (L, R).
    #[inline]
    pub fn process(&mut self, x: f32, size: f32, damp: f32, predelay_ms: f32) -> (f32, f32) {
        let fb = size * 0.28 + 0.7;
        let d1 = damp * 0.4;
        let d2 = 1.0 - d1;

        let len = self.pre.len();
        let pd = ((predelay_ms * 0.001 * self.sr) as usize).min(len - 1);
        self.pre[self.pw] = x;
        let xin = self.pre[(self.pw + len - pd) % len];
        self.pw = (self.pw + 1) % len;
        let xin = self.hp.process(xin) * 0.015;

        let mut l = 0.0;
        let mut r = 0.0;
        for c in &mut self.cl {
            l += c.process(xin, fb, d1, d2);
        }
        for c in &mut self.cr {
            r += c.process(xin, fb, d1, d2);
        }
        for a in &mut self.al {
            l = a.process(l);
        }
        for a in &mut self.ar {
            r = a.process(r);
        }
        (l * 3.0, r * 3.0)
    }
}

// ---------------------------------------------------------------- De-esser

/// Detecta las sibilancias con un filtro pasa-altos y, cuando superan el umbral, baja sólo
/// la parte aguda de la señal (división de bandas complementaria: grave + agudo = original).
pub struct DeEsser {
    det: Biquad,
    split: f32,
    low: f32,
    env: f32,
    gr: f32,
    freq: f32,
    env_att: f32,
    env_rel: f32,
    gr_att: f32,
    gr_rel: f32,
    sr: f32,
}

impl DeEsser {
    pub fn new(sr: f32) -> Self {
        let mut d = Self {
            det: Biquad::default(),
            split: 0.0,
            low: 0.0,
            env: 0.0,
            gr: 0.0,
            freq: 0.0,
            env_att: coef_ms(0.3, sr),
            env_rel: coef_ms(40.0, sr),
            gr_att: coef_ms(0.5, sr),
            gr_rel: coef_ms(60.0, sr),
            sr,
        };
        d.set_freq(6500.0);
        d
    }

    pub fn set_freq(&mut self, f: f32) {
        if f != self.freq {
            self.freq = f;
            self.det.set(FilterKind::HighPass, self.sr, f, 0.707, 0.0);
            self.split = 1.0 - (-2.0 * std::f32::consts::PI * (f * 0.8) / self.sr).exp();
        }
    }

    pub fn reset(&mut self) {
        self.det.reset();
        self.low = 0.0;
        self.env = 0.0;
        self.gr = 0.0;
    }

    /// Devuelve (salida, reducción en dB).
    #[inline]
    pub fn process(&mut self, x: f32, thresh_db: f32, range_db: f32) -> (f32, f32) {
        let s = self.det.process(x).abs();
        let c = if s > self.env { self.env_att } else { self.env_rel };
        self.env = flush(self.env + (s - self.env) * c);
        let over = lin_to_db(self.env) - thresh_db;
        let target = if over > 0.0 { -(over * 0.75).min(range_db) } else { 0.0 };
        let c = if target < self.gr { self.gr_att } else { self.gr_rel };
        self.gr += (target - self.gr) * c;
        self.low = flush(self.low + (x - self.low) * self.split);
        let high = x - self.low;
        (self.low + high * db_to_lin(self.gr), self.gr)
    }
}

// ---------------------------------------------------------------- Saturación

/// Saturación asimétrica tipo válvula (armónicos pares) con un leve redondeo de agudos tipo cinta.
#[derive(Default)]
pub struct Saturator {
    lp: f32,
    dc_x: f32,
    dc_y: f32,
}

impl Saturator {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    #[inline]
    pub fn process(&mut self, x: f32, drive: f32, sr: f32) -> f32 {
        const BIAS: f32 = 0.3;
        let g = db_to_lin(drive * 24.0);
        let shape = |v: f32| (v * g + BIAS).tanh() - BIAS.tanh();
        // Compensación: una señal a -12 dBFS sale aproximadamente al mismo nivel.
        let norm = 0.25 / shape(0.25);
        let y = shape(x) * norm;
        let cutoff = 18000.0 - drive * 9000.0;
        let c = 1.0 - (-2.0 * std::f32::consts::PI * cutoff / sr).exp();
        self.lp = flush(self.lp + (y - self.lp) * c);
        // Bloqueo de continua (la asimetría genera DC).
        let out = self.lp - self.dc_x + 0.9995 * self.dc_y;
        self.dc_x = self.lp;
        self.dc_y = flush(out);
        out
    }
}

// ---------------------------------------------------------------- Doubler / chorus

/// Dos copias de la voz con retardos cortos que se mueven lentamente, abiertas a izquierda y derecha.
pub struct Doubler {
    buf: Vec<f32>,
    w: usize,
    pa: f32,
    pb: f32,
    sr: f32,
}

impl Doubler {
    pub fn new(sr: f32) -> Self {
        Self { buf: vec![0.0; (sr * 0.08) as usize + 4], w: 0, pa: 0.0, pb: 1.7, sr }
    }

    pub fn reset(&mut self) {
        self.buf.fill(0.0);
    }

    /// Devuelve las dos voces (A, B).
    #[inline]
    pub fn process(&mut self, x: f32, motion: f32) -> (f32, f32) {
        let len = self.buf.len();
        self.buf[self.w] = x;
        let tau = 2.0 * std::f32::consts::PI / self.sr;
        self.pa = (self.pa + tau * (0.19 + motion * 1.3)) % (2.0 * std::f32::consts::PI);
        self.pb = (self.pb + tau * (0.26 + motion * 1.7)) % (2.0 * std::f32::consts::PI);
        let depth = 0.3 + motion * 4.5;
        let ms = self.sr * 0.001;
        let da = (13.0 + depth * self.pa.sin()) * ms;
        let db = (21.0 + depth * self.pb.sin()) * ms;
        let a = read_frac(&self.buf, self.w, da);
        let b = read_frac(&self.buf, self.w, db);
        self.w = (self.w + 1) % len;
        (a, b)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f32 = 48000.0;

    #[test]
    fn eq_plano_es_neutro_y_low_cut_atenua() {
        let mut b = [Biquad::default(); 4];
        configure_eq(&mut b, &Settings { eq_low_db: 0.0, eq_mid_db: 0.0, eq_high_db: 0.0, ..Settings::default() }, SR);
        for f in [100.0, 1000.0, 10000.0] {
            let db: f32 = b[1..].iter().map(|x| x.magnitude_db(f, SR)).sum();
            assert!(db.abs() < 0.01, "EQ plano en {f} Hz da {db} dB");
        }
        assert!(b[0].magnitude_db(30.0, SR) < -12.0);
        assert!(b[0].magnitude_db(1000.0, SR).abs() < 0.1);
    }

    #[test]
    fn compresor_reduce_por_encima_del_umbral() {
        let mut c = Compressor::default();
        let (att, rel) = (coef_ms(1.0, SR), coef_ms(100.0, SR));
        let mut gr = 0.0;
        for _ in 0..(SR as usize / 2) {
            gr = c.process(1.0, -20.0, 4.0, att, rel); // 0 dBFS, 20 dB sobre el umbral
        }
        // 20 dB sobre el umbral con ratio 4:1 -> -15 dB
        assert!((gr + 15.0).abs() < 0.5, "GR = {gr}");
        let mut c = Compressor::default();
        assert_eq!(c.process(0.01, -20.0, 4.0, att, rel), 0.0); // -40 dBFS: sin compresión
    }

    #[test]
    fn gate_cierra_con_silencio_y_abre_con_voz() {
        let mut g = Gate::new(SR);
        let (th, rel) = (db_to_lin(-50.0), coef_ms(50.0, SR));
        for _ in 0..4800 {
            g.process(0.5, th, rel);
        }
        assert!(g.open);
        let mut y = 1.0;
        for _ in 0..(SR as usize) {
            y = g.process(0.0001, th, rel); // -80 dBFS de ruido
        }
        assert!(!g.open && y.abs() < 1e-6);
    }

    #[test]
    fn delay_repite_en_el_tiempo_correcto() {
        let mut d = Delay::new(SR);
        let mut first = None;
        for i in 0..(SR as usize) {
            let x = if i == 0 { 1.0 } else { 0.0 };
            let (l, _) = d.process(x, 250.0, 0.0, 1.0, false);
            if first.is_none() && l.abs() > 0.5 {
                first = Some(i);
            }
        }
        assert_eq!(first, Some((0.25 * SR) as usize));
    }

    #[test]
    fn reverb_es_estable_y_decae() {
        let mut r = Reverb::new(SR);
        let mut peak_late = 0.0f32;
        for i in 0..(SR as usize * 8) {
            let x = if i < 480 { 0.8 } else { 0.0 };
            let (l, rr) = r.process(x, 1.0, 0.2, 20.0);
            assert!(l.is_finite() && rr.is_finite());
            if i > SR as usize * 7 {
                peak_late = peak_late.max(l.abs()).max(rr.abs());
            }
        }
        assert!(peak_late < 0.05, "la cola no decae: {peak_late}");
    }
}
