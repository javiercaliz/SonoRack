//! Afinador: detección de la frecuencia fundamental de la voz con el algoritmo YIN
//! (de Cheveigné & Kawahara, 2002).

pub const NOTE_NAMES: [&str; 12] = ["DO", "DO#", "RE", "RE#", "MI", "FA", "FA#", "SOL", "SOL#", "LA", "LA#", "SI"];
pub const NOTE_LETTERS: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];

#[cfg(test)]
pub const WINDOW: usize = 4096;
const MIN_HZ: f32 = 65.0;
const MAX_HZ: f32 = 1100.0;

/// Devuelve la frecuencia detectada, o `None` si no hay una nota clara (silencio, ruido, consonantes).
#[cfg_attr(not(test), allow(dead_code))]
pub fn detect(x: &[f32], sr: f32) -> Option<f32> {
    analyze(x, sr).map(|(f, _)| f)
}

/// Como [`detect`], pero también devuelve la aperiodicidad (0 = tono puro, más alto = menos confiable).
pub fn analyze(x: &[f32], sr: f32) -> Option<(f32, f32)> {
    let w = x.len() / 2;
    let tau_min = (sr / MAX_HZ) as usize;
    let tau_max = ((sr / MIN_HZ) as usize).min(w - 1);
    if tau_max <= tau_min + 2 {
        return None;
    }
    let rms = (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt();
    if rms < 0.003 {
        return None; // ~ -50 dBFS: silencio
    }

    // Función diferencia y su versión normalizada acumulativa.
    let mut d = vec![0.0f32; tau_max + 1];
    for (tau, dv) in d.iter_mut().enumerate().skip(1) {
        let mut s = 0.0;
        for j in 0..w {
            let diff = x[j] - x[j + tau];
            s += diff * diff;
        }
        *dv = s;
    }
    let mut cmnd = vec![1.0f32; tau_max + 1];
    let mut running = 0.0;
    for tau in 1..=tau_max {
        running += d[tau];
        cmnd[tau] = if running > 0.0 { d[tau] * tau as f32 / running } else { 1.0 };
    }

    // Primer mínimo por debajo del umbral.
    const THRESH: f32 = 0.15;
    let mut tau = tau_min;
    let mut found = None;
    while tau < tau_max {
        if cmnd[tau] < THRESH {
            while tau + 1 < tau_max && cmnd[tau + 1] < cmnd[tau] {
                tau += 1;
            }
            found = Some(tau);
            break;
        }
        tau += 1;
    }
    let tau = found?;

    // Interpolación parabólica para precisión por debajo de una muestra.
    let (a, b, c) = (cmnd[tau - 1], cmnd[tau], cmnd[tau + 1]);
    let den = a + c - 2.0 * b;
    let shift = if den.abs() > 1e-9 { 0.5 * (a - c) / den } else { 0.0 };
    Some((sr / (tau as f32 + shift.clamp(-1.0, 1.0)), b.max(0.0)))
}

/// Nota MIDI más cercana y desvío en cents (-50..+50).
#[cfg_attr(not(test), allow(dead_code))]
pub fn to_note(freq: f32) -> (i32, f32) {
    let midi = 69.0 + 12.0 * (freq / 440.0).log2();
    let n = midi.round();
    (n as i32, (midi - n) * 100.0)
}

pub fn note_name(midi: i32) -> (&'static str, &'static str, i32) {
    let i = midi.rem_euclid(12) as usize;
    (NOTE_NAMES[i], NOTE_LETTERS[i], midi.div_euclid(12) - 1)
}

// ---------------------------------------------------------------- Seguimiento estable para la voz

use std::collections::VecDeque;

/// Segundos de historia que guarda el gráfico.
pub const HISTORY_SECS: f64 = 5.0;
/// Ventana y salto del análisis, en muestras ya decimadas (~24 kHz: 85 ms y 10,7 ms).
const WIN: usize = 2048;
const HOP: usize = 256;
/// Lecturas con más aperiodicidad que esto se descartan (consonantes, aire, ruido).
const MAX_APERIODICITY: f32 = 0.2;
/// Lecturas para la mediana: elimina saltos de octava y transitorios aislados.
const MEDIAN_N: usize = 5;
/// Ventana del centro y la amplitud del vibrato (~2 ciclos de un vibrato típico de 5–6 Hz).
const BAND_SECS: f64 = 0.35;
/// Cuánto se muestra la última nota después de dejar de cantar.
const HOLD_SECS: f32 = 0.6;

#[derive(Clone, Copy, Debug)]
pub struct Reading {
    /// Nota mostrada (con histéresis: no salta en el borde entre dos notas).
    pub note: i32,
    /// Centro del vibrato respecto a la nota, en cents.
    pub cents: f32,
    /// Extremos de la oscilación reciente, en cents.
    pub lo: f32,
    pub hi: f32,
    pub freq: f32,
    /// Sostenido dentro de ±5 cents durante al menos 0,3 s.
    pub in_tune: bool,
    /// Hay voz ahora (si no, es la última nota que se sostiene unos instantes).
    pub live: bool,
}

pub struct PitchTracker {
    sr: f32,
    factor: usize,
    acc: f32,
    acc_n: usize,
    buf: VecDeque<f32>,
    pending: usize,
    /// Tiempo de análisis (segundos desde el inicio).
    pub t: f64,
    raws: VecDeque<f32>,
    since_valid: f32,
    center: Option<f32>,
    band: VecDeque<(f64, f32)>,
    note: Option<i32>,
    cand_time: f32,
    tune_time: f32,
    /// (tiempo, altura en semitonos MIDI) de los últimos segundos; `None` = silencio.
    pub history: VecDeque<(f64, Option<f32>)>,
}

fn median(v: &VecDeque<f32>) -> f32 {
    let mut s: Vec<f32> = v.iter().copied().collect();
    s.sort_by(|a, b| a.total_cmp(b));
    s[s.len() / 2]
}

pub fn midi_to_hz(m: f32) -> f32 {
    440.0 * 2f32.powf((m - 69.0) / 12.0)
}

impl PitchTracker {
    pub fn new(sr: f32) -> Self {
        let factor = if sr >= 64000.0 { 4 } else if sr >= 32000.0 { 2 } else { 1 };
        Self {
            sr,
            factor,
            acc: 0.0,
            acc_n: 0,
            buf: VecDeque::with_capacity(WIN + HOP),
            pending: 0,
            t: 0.0,
            raws: VecDeque::new(),
            since_valid: 1e3,
            center: None,
            band: VecDeque::new(),
            note: None,
            cand_time: 0.0,
            tune_time: 0.0,
            history: VecDeque::new(),
        }
    }

    pub fn sample_rate(&self) -> f32 {
        self.sr
    }

    /// Alimenta muestras de la voz (a `sr`). Analiza cada ~10 ms.
    pub fn feed(&mut self, x: impl IntoIterator<Item = f32>) {
        let dsr = self.sr / self.factor as f32;
        for v in x {
            // Decimación simple (promedio) hasta ~24 kHz: sobra para la voz y cuesta 4 veces menos.
            self.acc += v;
            self.acc_n += 1;
            if self.acc_n < self.factor {
                continue;
            }
            let d = self.acc / self.factor as f32;
            self.acc = 0.0;
            self.acc_n = 0;
            self.buf.push_back(d);
            if self.buf.len() > WIN {
                self.buf.pop_front();
            }
            self.pending += 1;
            if self.pending >= HOP && self.buf.len() == WIN {
                self.pending = 0;
                let w: Vec<f32> = self.buf.iter().copied().collect();
                let raw = analyze(&w, dsr)
                    .filter(|(_, ap)| *ap < MAX_APERIODICITY)
                    .map(|(f, _)| 69.0 + 12.0 * (f / 440.0).log2());
                self.step(raw, HOP as f32 / dsr);
            }
        }
    }

    /// Un paso de seguimiento con la lectura cruda (en semitonos MIDI) ya filtrada por confianza.
    pub fn step(&mut self, raw: Option<f32>, dt: f32) {
        self.t += dt as f64;
        match raw {
            Some(m) => {
                self.since_valid = 0.0;
                self.raws.push_back(m);
                if self.raws.len() > MEDIAN_N {
                    self.raws.pop_front();
                }
            }
            None => {
                self.since_valid += dt;
                if self.since_valid > 0.12 {
                    self.raws.clear();
                }
            }
        }
        let med = (self.raws.len() >= 3 && self.since_valid < 0.05).then(|| median(&self.raws));

        if let Some(m) = med {
            // Una nota nueva (salto grande) reinicia el promedio.
            if self.center.is_none_or(|c| (m - c).abs() >= 0.8) {
                self.band.clear();
                self.note = None;
            }
            self.band.push_back((self.t, m));
            while self.band.front().is_some_and(|(t, _)| self.t - t > BAND_SECS) {
                self.band.pop_front();
            }
            // Centro del vibrato: promedio de ~2 ciclos (cancela la oscilación sin retrasar la lectura).
            let c = self.band.iter().map(|(_, v)| v).sum::<f32>() / self.band.len() as f32;
            self.center = Some(c);

            // Nota con histéresis
            let cand = c.round() as i32;
            match self.note {
                None => self.note = Some(cand),
                Some(n) if cand != n => {
                    let off = (c - n as f32).abs();
                    if off > 0.7 {
                        self.note = Some(cand);
                        self.cand_time = 0.0;
                    } else if off > 0.56 {
                        self.cand_time += dt;
                        if self.cand_time > 0.15 {
                            self.note = Some(cand);
                            self.cand_time = 0.0;
                        }
                    } else {
                        self.cand_time = 0.0;
                    }
                }
                _ => self.cand_time = 0.0,
            }

            let cents = (c - self.note.unwrap() as f32) * 100.0;
            if cents.abs() < 5.0 {
                self.tune_time += dt;
            } else if cents.abs() > 8.0 {
                self.tune_time = 0.0;
            }
        } else if self.since_valid > HOLD_SECS {
            self.center = None;
            self.note = None;
            self.band.clear();
            self.tune_time = 0.0;
        }

        self.history.push_back((self.t, med));
        while self.history.front().is_some_and(|(t, _)| self.t - t > HISTORY_SECS) {
            self.history.pop_front();
        }
    }

    pub fn reading(&self) -> Option<Reading> {
        let (c, n) = (self.center?, self.note?);
        let nf = n as f32;
        let (mut lo, mut hi) = (c, c);
        for (_, m) in &self.band {
            lo = lo.min(*m);
            hi = hi.max(*m);
        }
        Some(Reading {
            note: n,
            cents: (c - nf) * 100.0,
            lo: (lo - nf) * 100.0,
            hi: (hi - nf) * 100.0,
            freq: midi_to_hz(c),
            in_tune: self.tune_time >= 0.3,
            live: self.since_valid < 0.1,
        })
    }

    /// Altura de la última lectura válida (para centrar el gráfico).
    pub fn center(&self) -> Option<f32> {
        self.center
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vibrato_estable_y_afinado() {
        // LA3 (220 Hz) con vibrato de ±30 cents a 5,5 Hz durante 2 s, a 48 kHz.
        let sr = 48000.0;
        let mut tr = PitchTracker::new(sr);
        let mut phase = 0.0f32;
        let mut changes = 0;
        let mut last = None;
        for i in 0..(2 * 48000) {
            let t = i as f32 / sr;
            let f = 220.0 * 2f32.powf(0.30 * (2.0 * std::f32::consts::PI * 5.5 * t).sin() / 12.0);
            phase += 2.0 * std::f32::consts::PI * f / sr;
            tr.feed([0.3 * phase.sin() + 0.15 * (2.0 * phase).sin()]);
            if i % 480 == 0 {
                let n = tr.reading().map(|r| r.note);
                if n.is_some() && n != last {
                    changes += 1;
                    last = n;
                }
            }
        }
        let r = tr.reading().expect("sin lectura");
        assert_eq!(note_name(r.note), ("LA", "A", 3));
        assert!(r.cents.abs() < 3.0, "centro {} cents", r.cents);
        assert!(r.hi - r.lo > 35.0, "banda {}..{}", r.lo, r.hi);
        assert!(r.in_tune);
        assert_eq!(changes, 1, "la nota cambió {changes} veces");
    }

    #[test]
    fn saltos_de_octava_aislados_se_ignoran() {
        let mut tr = PitchTracker::new(48000.0);
        for i in 0..200 {
            let raw = if i % 7 == 3 { 72.0 } else { 60.0 };
            tr.step(Some(raw), 0.01);
            if i > 5 {
                let r = tr.reading().unwrap();
                assert_eq!(r.note, 60);
                assert!(r.cents.abs() < 1.0);
            }
        }
    }

    #[test]
    fn en_el_borde_entre_notas_no_titila() {
        let mut tr = PitchTracker::new(48000.0);
        tr.step(Some(60.3), 0.01);
        let mut notes = std::collections::HashSet::new();
        for i in 0..400 {
            let raw = 60.5 + 0.03 * if i % 2 == 0 { 1.0 } else { -1.0 } + 0.02 * (i as f32 * 0.07).sin();
            tr.step(Some(raw), 0.01);
            if let Some(r) = tr.reading() {
                notes.insert(r.note);
            }
        }
        assert_eq!(notes.len(), 1, "notas mostradas: {notes:?}");
    }

    #[test]
    fn cambio_de_nota_real_es_rapido() {
        let mut tr = PitchTracker::new(48000.0);
        for _ in 0..50 {
            tr.step(Some(60.0), 0.01);
        }
        let mut steps = 0;
        while tr.reading().unwrap().note != 64 {
            tr.step(Some(64.0), 0.01);
            steps += 1;
            assert!(steps < 10, "tardó demasiado");
        }
    }

    fn voice_like(freq: f32, sr: f32) -> Vec<f32> {
        (0..WINDOW)
            .map(|i| {
                let t = i as f32 / sr;
                let w = 2.0 * std::f32::consts::PI * freq * t;
                0.3 * w.sin() + 0.2 * (2.0 * w).sin() + 0.1 * (3.0 * w).sin()
            })
            .collect()
    }

    #[test]
    fn detecta_notas_de_voz() {
        for f in [82.4, 196.0, 261.63, 440.0, 659.3, 880.0] {
            let got = detect(&voice_like(f, 48000.0), 48000.0).expect("sin detección");
            let cents = 1200.0 * (got / f).log2();
            assert!(cents.abs() < 3.0, "{f} Hz -> {got} Hz ({cents} cents)");
        }
    }

    #[test]
    fn nombres_de_notas() {
        let (n, c) = to_note(440.0);
        assert_eq!(note_name(n), ("LA", "A", 4));
        assert!(c.abs() < 0.01);
        let (n, c) = to_note(261.63);
        assert_eq!(note_name(n).0, "DO");
        assert!(c.abs() < 1.0);
    }

    #[test]
    fn silencio_no_detecta() {
        assert!(detect(&vec![0.0; WINDOW], 48000.0).is_none());
    }
}
