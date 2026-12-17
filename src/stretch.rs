//! Cambio de tono y de velocidad independientes para la pista de fondo.
//!
//! - Velocidad: phase vocoder con bloqueo de fase por picos ("identity phase locking", Laroche & Dolson),
//!   que reduce el sonido "metálico" típico del vocoder.
//! - Tono: se estira el tiempo por el factor del intervalo y se remuestrea (interpolación cúbica).

use rustfft::num_complex::Complex32;
use rustfft::FftPlanner;
use std::f32::consts::PI;

const N: usize = 4096;
const HS: usize = N / 4;

/// Estira `x` en el tiempo por `alpha` (>1 = más largo) sin cambiar la altura.
pub fn time_stretch(x: &[f32], alpha: f64) -> Vec<f32> {
    if (alpha - 1.0).abs() < 1e-6 {
        return x.to_vec();
    }
    let ha = HS as f64 / alpha;
    let out_len = (x.len() as f64 * alpha) as usize;
    let mut out = vec![0.0f32; out_len + 2 * N];
    let window: Vec<f32> = (0..N).map(|i| 0.5 - 0.5 * (2.0 * PI * i as f32 / N as f32).cos()).collect();

    let mut planner = FftPlanner::<f32>::new();
    let fft = planner.plan_fft_forward(N);
    let ifft = planner.plan_fft_inverse(N);
    let bins = N / 2 + 1;
    let mut buf = vec![Complex32::new(0.0, 0.0); N];
    let mut scratch = vec![Complex32::new(0.0, 0.0); fft.get_inplace_scratch_len().max(ifft.get_inplace_scratch_len())];
    let mut mag = vec![0.0f32; bins];
    let mut phase = vec![0.0f32; bins];
    let mut prev_phase = vec![0.0f32; bins];
    let mut synth = vec![0.0f32; bins];
    let mut peaks: Vec<usize> = Vec::with_capacity(bins / 2);
    let norm = 1.0 / (N as f32 * 1.5); // FFT sin normalizar + suma de ventanas Hann² con solapamiento 4

    let mut m = 0usize;
    let mut prev_pa = 0isize;
    loop {
        let pa = (m as f64 * ha).round() as isize;
        if pa as usize >= x.len() {
            break;
        }
        for i in 0..N {
            let v = x.get(pa as usize + i).copied().unwrap_or(0.0);
            buf[i] = Complex32::new(v * window[i], 0.0);
        }
        fft.process_with_scratch(&mut buf, &mut scratch);
        for k in 0..bins {
            mag[k] = buf[k].norm();
            phase[k] = buf[k].arg();
        }

        if m == 0 {
            synth.copy_from_slice(&phase);
        } else {
            let hop = (pa - prev_pa).max(1) as f32;
            let ratio = HS as f32 / hop;
            // Picos espectrales
            peaks.clear();
            for k in 1..bins - 1 {
                if mag[k] > mag[k - 1] && mag[k] >= mag[k + 1] && mag[k] > 1e-6 {
                    peaks.push(k);
                }
            }
            let advance = |k: usize, synth_prev: f32| {
                let omega = 2.0 * PI * k as f32 * hop / N as f32;
                let mut dphi = phase[k] - prev_phase[k] - omega;
                dphi -= 2.0 * PI * (dphi / (2.0 * PI)).round();
                synth_prev + (omega + dphi) * ratio
            };
            if peaks.is_empty() {
                for k in 0..bins {
                    synth[k] = advance(k, synth[k]);
                }
            } else {
                for &p in &peaks {
                    synth[p] = advance(p, synth[p]);
                }
                // Cada bin sigue la fase del pico de su región.
                let mut j = 0;
                for k in 0..bins {
                    while j + 1 < peaks.len() && k > (peaks[j] + peaks[j + 1]) / 2 {
                        j += 1;
                    }
                    let p = peaks[j];
                    if k != p {
                        synth[k] = synth[p] + (phase[k] - phase[p]);
                    }
                }
            }
        }
        prev_phase.copy_from_slice(&phase);
        prev_pa = pa;

        for k in 0..bins {
            buf[k] = Complex32::from_polar(mag[k], synth[k]);
        }
        for k in 1..N / 2 {
            buf[N - k] = buf[k].conj();
        }
        ifft.process_with_scratch(&mut buf, &mut scratch);
        let o = m * HS;
        for i in 0..N {
            out[o + i] += buf[i].re * window[i] * norm;
        }
        m += 1;
        // Mantener las fases acotadas para no perder precisión en canciones largas.
        if m % 64 == 0 {
            for s in synth.iter_mut() {
                *s = s.rem_euclid(2.0 * PI);
            }
        }
    }
    out.truncate(out_len);
    out
}

/// Remuestrea leyendo `x` a velocidad `step` (interpolación cúbica de Hermite).
pub fn resample(x: &[f32], step: f64) -> Vec<f32> {
    if (step - 1.0).abs() < 1e-6 {
        return x.to_vec();
    }
    let n = (x.len() as f64 / step) as usize;
    let at = |i: isize| x.get(i.max(0) as usize).copied().unwrap_or(0.0);
    (0..n)
        .map(|j| {
            let pos = j as f64 * step;
            let i = pos.floor() as isize;
            let t = (pos - i as f64) as f32;
            let (y0, y1, y2, y3) = (at(i - 1), at(i), at(i + 1), at(i + 2));
            let c1 = 0.5 * (y2 - y0);
            let c2 = y0 - 2.5 * y1 + 2.0 * y2 - 0.5 * y3;
            let c3 = 0.5 * (y3 - y0) + 1.5 * (y1 - y2);
            ((c3 * t + c2) * t + c1) * t + y1
        })
        .collect()
}

/// Cambia tono (semitonos) y velocidad (1.0 = original) de una señal estéreo intercalada.
pub fn process_stereo(input: &[f32], semitones: f32, tempo: f64) -> Vec<f32> {
    let pitch = 2f64.powf(semitones as f64 / 12.0);
    let alpha = pitch / tempo;
    let frames = input.len() / 2;
    let left: Vec<f32> = (0..frames).map(|i| input[2 * i]).collect();
    let right: Vec<f32> = (0..frames).map(|i| input[2 * i + 1]).collect();
    let run = |ch: Vec<f32>| resample(&time_stretch(&ch, alpha), pitch);
    let (l, r) = std::thread::scope(|s| {
        let hl = s.spawn(|| run(left));
        let r = run(right);
        (hl.join().unwrap(), r)
    });
    let n = l.len().min(r.len());
    let mut out = Vec::with_capacity(n * 2);
    for i in 0..n {
        out.push(l[i]);
        out.push(r[i]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(f: f32, sr: f32, n: usize) -> Vec<f32> {
        (0..n).map(|i| 0.5 * (2.0 * PI * f * i as f32 / sr).sin()).collect()
    }

    fn est_freq(x: &[f32], sr: f32) -> f32 {
        // Cruces por cero en la parte central (lejos de los bordes)
        let a = &x[x.len() / 4..3 * x.len() / 4];
        let crossings = a.windows(2).filter(|w| w[0] <= 0.0 && w[1] > 0.0).count();
        crossings as f32 * sr / a.len() as f32
    }

    #[test]
    fn velocidad_cambia_duracion_no_tono() {
        let x = sine(440.0, 44100.0, 44100 * 2);
        let y = time_stretch(&x, 1.25);
        assert_eq!(y.len(), (x.len() as f64 * 1.25) as usize);
        let f = est_freq(&y, 44100.0);
        assert!((f - 440.0).abs() < 4.0, "frecuencia {f}");
        let rms = (y[y.len() / 4..3 * y.len() / 4].iter().map(|v| v * v).sum::<f32>() / (y.len() / 2) as f32).sqrt();
        assert!((rms - 0.3536).abs() < 0.05, "nivel {rms}");
    }

    #[test]
    fn tono_cambia_altura_no_duracion() {
        let mut st = Vec::new();
        for v in sine(440.0, 44100.0, 44100 * 2) {
            st.push(v);
            st.push(v);
        }
        let y = process_stereo(&st, 2.0, 1.0);
        let frames = y.len() / 2;
        assert!((frames as i64 - 88200).abs() < 200, "duración {frames}");
        let l: Vec<f32> = (0..frames).map(|i| y[2 * i]).collect();
        let f = est_freq(&l, 44100.0);
        let want = 440.0 * 2f32.powf(2.0 / 12.0);
        assert!((f - want).abs() < 5.0, "frecuencia {f}, esperada {want}");
    }
}
