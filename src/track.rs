//! Decodificación de la pista de fondo (MP3, WAV, FLAC, OGG, M4A) con symphonia.

use std::path::Path;
use std::sync::Arc;
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::DecoderOptions;
use symphonia::core::errors::Error;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

pub struct TrackData {
    /// Muestras estéreo intercaladas (L, R, L, R...).
    pub samples: Arc<Vec<f32>>,
    pub sample_rate: u32,
    pub frames: usize,
    pub name: String,
    /// Velocidad respecto del original (1.0 = original). Un frame de esta versión equivale a
    /// `speed` frames del original.
    pub speed: f64,
    /// Frame (de esta versión) donde arranca la reproducción al cargarla.
    pub start_frame: f64,
}

impl TrackData {
    /// Lee un frame en una posición fraccionaria (interpolación lineal).
    #[inline]
    pub fn read(&self, pos: f64) -> (f32, f32) {
        let pos = pos.max(0.0);
        let i = pos as usize;
        if i + 1 >= self.frames {
            return (0.0, 0.0);
        }
        let fr = (pos - i as f64) as f32;
        let a = 2 * i;
        let s = &self.samples[..];
        (s[a] + (s[a + 2] - s[a]) * fr, s[a + 1] + (s[a + 3] - s[a + 1]) * fr)
    }

    /// Segundos del original que corresponden a un frame de esta versión.
    pub fn orig_secs(&self, frame: f64) -> f64 {
        frame * self.speed / self.sample_rate as f64
    }

    /// Frame de esta versión que corresponde a un tiempo del original.
    pub fn frame_at(&self, orig_secs: f64) -> f64 {
        orig_secs * self.sample_rate as f64 / self.speed
    }

    /// Versión con otro tono y otra velocidad (proceso pesado: llamar fuera del hilo de audio).
    pub fn rendered(&self, semitones: f32, speed: f64) -> TrackData {
        let samples = if semitones == 0.0 && (speed - 1.0).abs() < 1e-6 {
            self.samples.clone()
        } else {
            Arc::new(crate::stretch::process_stereo(&self.samples, semitones, speed))
        };
        TrackData {
            frames: samples.len() / 2,
            samples,
            sample_rate: self.sample_rate,
            name: self.name.clone(),
            speed,
            start_frame: 0.0,
        }
    }
}

pub fn load(path: &Path) -> Result<TrackData, String> {
    let file = std::fs::File::open(path).map_err(|e| format!("{}: {e}", crate::i18n::tr("No se pudo abrir", "Could not open")))?;
    let mss = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }
    let probed = symphonia::default::get_probe()
        .format(&hint, mss, &FormatOptions::default(), &MetadataOptions::default())
        .map_err(|_| crate::i18n::tr("Formato de audio no reconocido", "Unrecognized audio format").to_string())?;
    let mut format = probed.format;

    let (track_id, params) = {
        let t = format.default_track().ok_or(crate::i18n::tr("El archivo no tiene audio", "The file has no audio"))?;
        (t.id, t.codec_params.clone())
    };
    let sample_rate = params.sample_rate.unwrap_or(44100);
    let mut decoder = symphonia::default::get_codecs()
        .make(&params, &DecoderOptions::default())
        .map_err(|_| crate::i18n::tr("Códec no soportado", "Unsupported codec").to_string())?;

    let mut samples: Vec<f32> = Vec::new();
    loop {
        let packet = match format.next_packet() {
            Ok(p) => p,
            Err(Error::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(Error::ResetRequired) => break,
            Err(e) => return Err(format!("{}: {e}", crate::i18n::tr("Error leyendo el archivo", "Error reading the file"))),
        };
        if packet.track_id() != track_id {
            continue;
        }
        match decoder.decode(&packet) {
            Ok(decoded) => {
                let spec = *decoded.spec();
                let ch = spec.channels.count().max(1);
                let mut sb = SampleBuffer::<f32>::new(decoded.capacity() as u64, spec);
                sb.copy_interleaved_ref(decoded);
                for frame in sb.samples().chunks_exact(ch) {
                    let l = frame[0];
                    let r = if ch > 1 { frame[1] } else { l };
                    samples.push(l);
                    samples.push(r);
                }
            }
            Err(Error::DecodeError(_)) => continue,
            Err(e) => return Err(format!("{}: {e}", crate::i18n::tr("Error decodificando", "Decoding error"))),
        }
    }
    if samples.is_empty() {
        return Err(crate::i18n::tr("El archivo está vacío", "The file is empty").into());
    }
    let name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("pista")
        .to_string();
    Ok(TrackData { frames: samples.len() / 2, samples: Arc::new(samples), sample_rate, name, speed: 1.0, start_frame: 0.0 })
}
