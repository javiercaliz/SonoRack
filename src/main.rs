#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod audio;
mod dsp;
mod i18n;
mod lowlat;
mod params;
mod recorder;
mod storage;
mod stretch;
mod track;
mod tuner;
mod ui;

use eframe::egui;

fn main() -> eframe::Result<()> {
    if std::env::args().any(|a| a == "--probe") {
        probe();
        return Ok(());
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("SonoRack")
            .with_inner_size([1040.0, 900.0])
            .with_min_inner_size([1000.0, 480.0])
            .with_icon(ui::window_icon()),
        ..Default::default()
    };
    eframe::run_native("SonoRack", options, Box::new(|cc| Ok(Box::new(ui::App::new(cc)))))
}

/// Diagnóstico por consola (`cargo run -- --probe`): abre el audio unos segundos con la salida en
/// silencio e informa el modo, los períodos y la latencia obtenida.
fn probe() {
    use std::sync::atomic::Ordering::Relaxed;
    let st = storage::load_state();
    let mut s = st.settings;
    s.master_db = -60.0; // silencio: no se escucha el micrófono durante la prueba
    let shared = audio::Shared::new(s);
    shared.in_channel.store(std::env::var("VS_PROBE_CH").ok().and_then(|v| v.parse().ok()).unwrap_or(st.input_channel), Relaxed);
    for exclusive in [true, false] {
        println!("== exclusivo pedido: {exclusive}");
        match audio::Engine::start(shared.clone(), st.input.as_deref(), st.output.as_deref(), exclusive) {
            Ok(e) => {
                let secs = std::env::var("VS_PROBE_SECS").ok().and_then(|v| v.parse().ok()).unwrap_or(3);
                // VS_PROBE_REC=1: además graba (voz y pista por separado) y alimenta el afinador.
                let rec = std::env::var("VS_PROBE_REC").is_ok().then(|| {
                    shared.tuner_on.store(true, Relaxed);
                    std::thread::sleep(std::time::Duration::from_millis(300));
                    let sr = shared.meters.sample_rate.load(Relaxed);
                    recorder::Recording::start(shared.clone(), recorder::RecMode::Separate, sr)
                });
                std::thread::sleep(std::time::Duration::from_secs(secs));
                if let Some(rec) = rec {
                    let mut tuner_samples = 0usize;
                    while shared.tuner_ring.pop().is_some() {
                        tuner_samples += 1;
                    }
                    shared.tuner_on.store(false, Relaxed);
                    match rec.and_then(|r| r.finish()) {
                        Ok(files) => {
                            for f in files {
                                let info = hound::WavReader::open(&f).map(|r| (r.duration(), r.spec().sample_rate));
                                println!("grabado: {} -> {info:?}", f.display());
                                let _ = std::fs::remove_file(&f);
                            }
                        }
                        Err(e) => println!("error de grabación: {e}"),
                    }
                    println!(
                        "bloques perdidos {} · muestras para el afinador {tuner_samples}",
                        shared.rec.dropped.load(Relaxed)
                    );
                }
                let m = &shared.meters;
                let sr = m.sample_rate.load(Relaxed).max(1) as f32;
                let lat = (m.latency_frames.load(Relaxed) + m.in_block.load(Relaxed)) as f32 / sr * 1000.0;
                println!("modo: {}", e.describe());
                if let audio::Engine::Low(l) = &e {
                    println!("{}", l.details());
                }
                println!(
                    "latencia interna ≈ {lat:.1} ms · cortes {} · error {}",
                    m.xruns.load(Relaxed),
                    m.error.load(Relaxed)
                );
            }
            Err(e) => println!("error: {e}"),
        }
    }
}
