//! Grabación a WAV (24 bits). El hilo de audio deja frames [voz L, voz R, pista L, pista R] en un
//! buffer sin locks; este hilo los vacía y escribe los archivos.

use crate::audio::Shared;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering::*};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Default)]
pub enum RecMode {
    /// Voz + pista en un archivo (lo que escuchás).
    #[default]
    Mix,
    /// Sólo la voz con efectos.
    Voice,
    /// Dos archivos: voz y pista.
    Separate,
}

pub fn folder() -> PathBuf {
    dirs::audio_dir().or_else(dirs::home_dir).unwrap_or_else(|| PathBuf::from(".")).join("SonoRack")
}

fn timestamp() -> String {
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    format!("{:04}-{:02}-{:02} {:02}.{:02}.{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond)
}

type Writer = hound::WavWriter<std::io::BufWriter<std::fs::File>>;

pub struct Recording {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<Result<(), String>>>,
    started: Instant,
    pub files: Vec<PathBuf>,
    shared: Arc<Shared>,
}

impl Recording {
    pub fn start(shared: Arc<Shared>, mode: RecMode, sample_rate: u32) -> Result<Self, String> {
        let dir = folder();
        std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", crate::i18n::tr("No se pudo crear la carpeta", "Could not create the folder")))?;
        let base = format!("{} {}", crate::i18n::tr("Toma", "Take"), timestamp());
        let voice = crate::i18n::tr("voz", "voice");
        let names: Vec<String> = match mode {
            RecMode::Mix => vec![format!("{base}.wav")],
            RecMode::Voice => vec![format!("{base} ({}).wav", voice)],
            RecMode::Separate => vec![format!("{base} ({}).wav", voice), format!("{base} ({}).wav", crate::i18n::tr("pista", "track"))],
        };
        let files: Vec<PathBuf> = names.iter().map(|n| dir.join(n)).collect();
        let spec = hound::WavSpec { channels: 2, sample_rate, bits_per_sample: 24, sample_format: hound::SampleFormat::Int };
        let mut writers: Vec<Writer> = Vec::new();
        for f in &files {
            writers.push(hound::WavWriter::create(f, spec).map_err(|e| format!("{}: {e}", crate::i18n::tr("No se pudo crear el archivo", "Could not create the file")))?);
        }

        // Descartar restos de una toma anterior y empezar.
        let rec = &shared.rec;
        while rec.ring.pop().is_some() {}
        rec.dropped.store(0, Relaxed);
        rec.on.store(true, Release);

        let stop = Arc::new(AtomicBool::new(false));
        let thread = {
            let (shared, stop) = (shared.clone(), stop.clone());
            std::thread::Builder::new()
                .name("sr-grabacion".into())
                .spawn(move || writer_loop(shared, stop, mode, writers))
                .map_err(|e| e.to_string())?
        };
        Ok(Self { stop, thread: Some(thread), started: Instant::now(), files, shared })
    }

    pub fn elapsed(&self) -> Duration {
        self.started.elapsed()
    }

    /// Termina la toma y cierra los archivos.
    pub fn finish(mut self) -> Result<Vec<PathBuf>, String> {
        self.close()?;
        Ok(std::mem::take(&mut self.files))
    }

    fn close(&mut self) -> Result<(), String> {
        self.shared.rec.on.store(false, Release);
        self.stop.store(true, Release);
        match self.thread.take() {
            Some(t) => t.join().map_err(|_| crate::i18n::tr("El grabador se detuvo inesperadamente", "The recorder stopped unexpectedly").to_string())?,
            None => Ok(()),
        }
    }
}

impl Drop for Recording {
    fn drop(&mut self) {
        let _ = self.close();
    }
}

#[inline]
fn to24(x: f32) -> i32 {
    (x.clamp(-1.0, 1.0) * 8_388_607.0) as i32
}

fn writer_loop(shared: Arc<Shared>, stop: Arc<AtomicBool>, mode: RecMode, mut writers: Vec<Writer>) -> Result<(), String> {
    let ring = &shared.rec.ring;
    let err = |e: hound::Error| format!("{}: {e}", crate::i18n::tr("Error al escribir", "Write error"));
    let mut stopping_since: Option<Instant> = None;
    loop {
        while ring.len() >= 4 {
            let mut f = [0.0f32; 4];
            for v in &mut f {
                *v = ring.pop().unwrap_or(0.0);
            }
            let [vl, vr, tl, tr] = f;
            match mode {
                RecMode::Mix => {
                    writers[0].write_sample(to24(vl + tl)).map_err(err)?;
                    writers[0].write_sample(to24(vr + tr)).map_err(err)?;
                }
                RecMode::Voice => {
                    writers[0].write_sample(to24(vl)).map_err(err)?;
                    writers[0].write_sample(to24(vr)).map_err(err)?;
                }
                RecMode::Separate => {
                    writers[0].write_sample(to24(vl)).map_err(err)?;
                    writers[0].write_sample(to24(vr)).map_err(err)?;
                    writers[1].write_sample(to24(tl)).map_err(err)?;
                    writers[1].write_sample(to24(tr)).map_err(err)?;
                }
            }
        }
        if stop.load(Acquire) {
            // El hilo de audio puede estar terminando un bloque: esperamos un instante y vaciamos.
            match stopping_since {
                None => stopping_since = Some(Instant::now()),
                Some(t) if t.elapsed() > Duration::from_millis(80) => break,
                _ => {}
            }
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    for w in writers {
        w.finalize().map_err(err)?;
    }
    Ok(())
}
