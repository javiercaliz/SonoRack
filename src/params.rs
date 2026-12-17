//! Parámetros del procesador, presets de fábrica y utilidades atómicas.

use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicU32, Ordering};

/// f32 atómico (guardado como bits en un AtomicU32) para comunicar GUI <-> audio sin locks.
#[derive(Default)]
pub struct AtomicF32(AtomicU32);

impl AtomicF32 {
    pub fn get(&self) -> f32 {
        f32::from_bits(self.0.load(Ordering::Relaxed))
    }
    pub fn set(&self, v: f32) {
        self.0.store(v.to_bits(), Ordering::Relaxed)
    }
    /// Lee el valor y lo deja en 0 (para picos de medidores).
    pub fn take(&self) -> f32 {
        f32::from_bits(self.0.swap(0, Ordering::Relaxed))
    }
    /// Guarda el máximo entre el valor actual y `v`.
    pub fn max(&self, v: f32) {
        if v > self.get() {
            self.set(v)
        }
    }
}

/// Todos los controles de la cadena de efectos. Es `Copy` para pasarlo barato al hilo de audio.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Settings {
    pub input_gain_db: f32,
    pub master_db: f32,

    pub gate_on: bool,
    pub gate_thresh_db: f32,
    pub gate_release_ms: f32,

    pub eq_on: bool,
    pub eq_hpf: bool,
    pub eq_low_db: f32,
    pub eq_mid_freq: f32,
    pub eq_mid_db: f32,
    pub eq_high_db: f32,

    pub comp_on: bool,
    pub comp_thresh_db: f32,
    pub comp_ratio: f32,
    pub comp_attack_ms: f32,
    pub comp_release_ms: f32,
    pub comp_makeup_db: f32,

    pub deess_on: bool,
    pub deess_freq: f32,
    pub deess_thresh_db: f32,
    pub deess_range_db: f32,

    pub sat_on: bool,
    pub sat_drive: f32,

    pub dbl_on: bool,
    pub dbl_mix: f32,
    pub dbl_width: f32,
    pub dbl_motion: f32,

    pub delay_on: bool,
    pub delay_time_ms: f32,
    pub delay_feedback: f32,
    pub delay_tone_hz: f32,
    pub delay_mix: f32,
    pub delay_pingpong: bool,

    pub reverb_on: bool,
    pub reverb_size: f32,
    pub reverb_damp: f32,
    pub reverb_predelay_ms: f32,
    pub reverb_mix: f32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            input_gain_db: 0.0,
            master_db: 0.0,

            gate_on: true,
            gate_thresh_db: -50.0,
            gate_release_ms: 150.0,

            eq_on: true,
            eq_hpf: true,
            eq_low_db: 0.0,
            eq_mid_freq: 1500.0,
            eq_mid_db: 0.0,
            eq_high_db: 2.0,

            comp_on: true,
            comp_thresh_db: -18.0,
            comp_ratio: 3.0,
            comp_attack_ms: 8.0,
            comp_release_ms: 120.0,
            comp_makeup_db: 4.0,

            deess_on: false,
            deess_freq: 6500.0,
            deess_thresh_db: -30.0,
            deess_range_db: 8.0,

            sat_on: false,
            sat_drive: 0.3,

            dbl_on: false,
            dbl_mix: 0.5,
            dbl_width: 0.8,
            dbl_motion: 0.3,

            delay_on: false,
            delay_time_ms: 320.0,
            delay_feedback: 0.3,
            delay_tone_hz: 4500.0,
            delay_mix: 0.25,
            delay_pingpong: false,

            reverb_on: true,
            reverb_size: 0.55,
            reverb_damp: 0.45,
            reverb_predelay_ms: 20.0,
            reverb_mix: 0.25,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Preset {
    pub name: String,
    pub settings: Settings,
}

pub fn factory_presets() -> Vec<Preset> {
    let d = Settings::default();
    let p = |name: &str, settings: Settings| Preset { name: name.to_string(), settings };
    vec![
        p("Natural", d),
        p(
            "Balada",
            Settings {
                eq_low_db: -1.0,
                eq_high_db: 3.0,
                comp_thresh_db: -20.0,
                comp_ratio: 3.0,
                delay_on: true,
                delay_time_ms: 420.0,
                delay_feedback: 0.28,
                delay_tone_hz: 3500.0,
                delay_mix: 0.18,
                delay_pingpong: true,
                deess_on: true,
                dbl_on: true,
                dbl_mix: 0.3,
                dbl_width: 0.7,
                dbl_motion: 0.2,
                reverb_size: 0.78,
                reverb_damp: 0.35,
                reverb_predelay_ms: 40.0,
                reverb_mix: 0.38,
                ..d
            },
        ),
        p(
            "Rock",
            Settings {
                gate_thresh_db: -45.0,
                eq_low_db: 1.0,
                eq_mid_freq: 2500.0,
                eq_mid_db: 3.0,
                eq_high_db: 2.0,
                comp_thresh_db: -24.0,
                comp_ratio: 6.0,
                comp_attack_ms: 3.0,
                comp_release_ms: 80.0,
                comp_makeup_db: 8.0,
                deess_on: true,
                deess_thresh_db: -28.0,
                sat_on: true,
                sat_drive: 0.4,
                delay_on: true,
                delay_time_ms: 110.0,
                delay_feedback: 0.1,
                delay_tone_hz: 3000.0,
                delay_mix: 0.22,
                reverb_size: 0.35,
                reverb_mix: 0.15,
                ..d
            },
        ),
        p(
            "Radio",
            Settings {
                eq_low_db: -6.0,
                eq_mid_freq: 1800.0,
                eq_mid_db: 6.0,
                eq_high_db: -4.0,
                comp_thresh_db: -28.0,
                comp_ratio: 10.0,
                comp_attack_ms: 1.0,
                comp_release_ms: 60.0,
                comp_makeup_db: 10.0,
                deess_on: true,
                sat_on: true,
                sat_drive: 0.5,
                delay_on: false,
                reverb_on: false,
                ..d
            },
        ),
        p(
            "Catedral",
            Settings {
                comp_ratio: 2.5,
                reverb_size: 0.97,
                reverb_damp: 0.2,
                reverb_predelay_ms: 60.0,
                reverb_mix: 0.55,
                ..d
            },
        ),
        p(
            "Eco espacial",
            Settings {
                delay_on: true,
                delay_time_ms: 600.0,
                delay_feedback: 0.6,
                delay_tone_hz: 2500.0,
                delay_mix: 0.45,
                delay_pingpong: true,
                dbl_on: true,
                dbl_motion: 0.6,
                reverb_size: 0.8,
                reverb_mix: 0.35,
                ..d
            },
        ),
        p(
            "Pop brillante",
            Settings {
                eq_low_db: -1.0,
                eq_mid_freq: 3000.0,
                eq_mid_db: 1.5,
                eq_high_db: 4.0,
                comp_thresh_db: -22.0,
                comp_ratio: 4.0,
                comp_makeup_db: 6.0,
                deess_on: true,
                deess_thresh_db: -32.0,
                dbl_on: true,
                dbl_mix: 0.3,
                delay_on: true,
                delay_time_ms: 250.0,
                delay_feedback: 0.2,
                delay_mix: 0.12,
                reverb_size: 0.5,
                reverb_mix: 0.2,
                ..d
            },
        ),
        p(
            "Sin efectos",
            Settings {
                gate_on: false,
                eq_on: false,
                comp_on: false,
                deess_on: false,
                sat_on: false,
                dbl_on: false,
                delay_on: false,
                reverb_on: false,
                ..d
            },
        ),
    ]
}
