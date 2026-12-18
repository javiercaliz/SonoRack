//! Backend WASAPI de baja latencia.
//!
//! Prueba, en este orden, para el micrófono y para la salida por separado:
//! 1. Modo **exclusivo** con el período mínimo del dispositivo (~1–3 ms en placas USB).
//! 2. Modo compartido de **baja latencia** (IAudioClient3, Windows 10+), si el driver lo permite.
//! 3. Modo compartido normal (período de 10 ms).
//!
//! Cada dirección corre en su propio hilo con prioridad "Pro Audio" (MMCSS).

use crate::audio::{pick_channel, Processor, Ring, Shared};
use std::sync::atomic::{AtomicBool, Ordering::*};
use std::sync::{mpsc, Arc};
use std::thread::JoinHandle;
use std::time::Duration;
use wasapi::*;
type WasapiRes<T> = Result<T, WasapiError>;
use windows::Win32::Media::Audio::AUDCLNT_E_BUFFER_SIZE_NOT_ALIGNED;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Exclusive,
    SharedLow,
    Shared,
}

impl Mode {
    pub fn label(self) -> &'static str {
        match self {
            Mode::Exclusive => crate::i18n::tr("Exclusivo", "Exclusive"),
            Mode::SharedLow => crate::i18n::tr("Compartido rápido", "Fast shared"),
            Mode::Shared => crate::i18n::tr("Compartido", "Shared"),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum SFmt {
    F32,
    I32,
    I24,
    I16,
}

impl SFmt {
    fn bytes(self) -> usize {
        match self {
            SFmt::F32 | SFmt::I32 => 4,
            SFmt::I24 => 3,
            SFmt::I16 => 2,
        }
    }

    fn from_wave(f: &WaveFormat) -> Option<Self> {
        let st = f.get_subformat().ok()?;
        Some(match (st, f.get_bitspersample()) {
            (SampleType::Float, 32) => SFmt::F32,
            (SampleType::Int, 32) => SFmt::I32,
            (SampleType::Int, 24) => SFmt::I24,
            (SampleType::Int, 16) => SFmt::I16,
            _ => return None,
        })
    }

    #[inline]
    fn read(self, b: &[u8]) -> f32 {
        match self {
            SFmt::F32 => f32::from_le_bytes([b[0], b[1], b[2], b[3]]),
            SFmt::I32 => i32::from_le_bytes([b[0], b[1], b[2], b[3]]) as f32 / 2_147_483_648.0,
            SFmt::I24 => i32::from_le_bytes([0, b[0], b[1], b[2]]) as f32 / 2_147_483_648.0,
            SFmt::I16 => i16::from_le_bytes([b[0], b[1]]) as f32 / 32_768.0,
        }
    }

    #[inline]
    fn write(self, x: f32, b: &mut [u8]) {
        let x = x.clamp(-1.0, 1.0);
        match self {
            SFmt::F32 => b[..4].copy_from_slice(&x.to_le_bytes()),
            SFmt::I32 => b[..4].copy_from_slice(&((x as f64 * 2_147_483_647.0) as i32).to_le_bytes()),
            SFmt::I24 => b[..3].copy_from_slice(&((x * 8_388_607.0) as i32).to_le_bytes()[..3]),
            SFmt::I16 => b[..2].copy_from_slice(&((x * 32_767.0) as i16).to_le_bytes()),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct StreamInfo {
    pub mode: Mode,
    pub rate: u32,
    pub channels: usize,
    pub period_frames: u32,
    fmt: SFmt,
    block_align: usize,
}

impl StreamInfo {
    pub fn period_ms(&self) -> f32 {
        self.period_frames as f32 / self.rate as f32 * 1000.0
    }
}

// ---------------------------------------------------------------- apertura de dispositivos

fn find_device(dir: Direction, name: Option<&str>) -> WasapiRes<Device> {
    let en = DeviceEnumerator::new()?;
    if let Some(n) = name {
        if let Ok(d) = en.get_device_collection(dir).and_then(|c| c.get_device_with_name(n)) {
            return Ok(d);
        }
    }
    en.get_default_device(dir)
}

const CANDIDATES: [(usize, usize, SampleType, SFmt); 5] = [
    (32, 32, SampleType::Float, SFmt::F32),
    (32, 24, SampleType::Int, SFmt::I32),
    (32, 32, SampleType::Int, SFmt::I32),
    (24, 24, SampleType::Int, SFmt::I24),
    (16, 16, SampleType::Int, SFmt::I16),
];

fn try_exclusive(dev: &Device, dir: Direction, stereo_in: bool) -> WasapiRes<(AudioClient, StreamInfo)> {
    let mut client = dev.get_iaudioclient()?;
    let dev_fmt = dev.get_device_format().ok();
    let dev_rate = dev_fmt.as_ref().map(|f| f.get_samplespersec() as usize).unwrap_or(48000);
    let dev_ch = dev_fmt.as_ref().map(|f| f.get_nchannels() as usize).unwrap_or(2);
    let mut rates = vec![dev_rate];
    for r in [48000, 44100, 96000] {
        if !rates.contains(&r) {
            rates.push(r);
        }
    }
    let chans: Vec<usize> = match dir {
        Direction::Capture if stereo_in => vec![2, dev_ch, 1],
        Direction::Capture => vec![1, 2, dev_ch],
        _ => vec![2, dev_ch, 1],
    };

    let mut found = None;
    'search: for &rate in &rates {
        for &ch in &chans {
            for (sb, vb, st, sf) in CANDIDATES {
                let want = WaveFormat::new(sb, vb, st, rate, ch, None);
                if let Ok(fmt) = client.is_supported_exclusive_with_quirks(&want) {
                    found = Some((fmt, sf, rate, ch));
                    break 'search;
                }
            }
        }
    }
    let (fmt, sf, rate, ch) = found.ok_or(WasapiError::UnsupportedFormat)?;

    let (_, min_period) = client.get_device_period()?;
    let period = client.calculate_aligned_period_near(min_period, None, &fmt)?;
    match client.initialize_client(&fmt, dir, StreamMode::EventsExclusive { period_hns: period }, None) {
        Ok(()) => {}
        Err(WasapiError::Windows(e)) if e.code() == AUDCLNT_E_BUFFER_SIZE_NOT_ALIGNED => {
            // Procedimiento documentado por Microsoft: pedir el tamaño alineado y reintentar.
            let frames = client.get_buffer_size()?;
            let aligned = calculate_period_100ns(frames as i64, rate as i64);
            client = dev.get_iaudioclient()?;
            client.initialize_client(&fmt, dir, StreamMode::EventsExclusive { period_hns: aligned }, None)?;
        }
        Err(e) => return Err(e),
    }
    let frames = client.get_buffer_size()?;
    let info = StreamInfo {
        mode: Mode::Exclusive,
        rate: rate as u32,
        channels: ch,
        period_frames: frames,
        fmt: sf,
        block_align: fmt.get_blockalign() as usize,
    };
    Ok((client, info))
}

fn shared_info(fmt: &WaveFormat, mode: Mode, period_frames: u32) -> WasapiRes<StreamInfo> {
    Ok(StreamInfo {
        mode,
        rate: fmt.get_samplespersec(),
        channels: fmt.get_nchannels() as usize,
        period_frames,
        fmt: SFmt::from_wave(fmt).ok_or(WasapiError::UnsupportedFormat)?,
        block_align: fmt.get_blockalign() as usize,
    })
}

fn try_shared_low(dev: &Device) -> WasapiRes<(AudioClient, StreamInfo)> {
    let mut client = dev.get_iaudioclient()?;
    let fmt = client.get_mixformat()?;
    let per = client.get_shared_mode_engine_period(&fmt)?;
    if per.min >= per.default {
        return Err(WasapiError::UnsupportedFormat); // el driver no ofrece períodos menores
    }
    let info = shared_info(&fmt, Mode::SharedLow, per.min)?;
    client.initialize_shared_audio_stream(&fmt, TimingMode::Events, per.min)?;
    Ok((client, info))
}

fn try_shared(dev: &Device, dir: Direction) -> WasapiRes<(AudioClient, StreamInfo)> {
    let mut client = dev.get_iaudioclient()?;
    let fmt = client.get_mixformat()?;
    let (def, _) = client.get_device_period()?;
    let period = (def as f64 * fmt.get_samplespersec() as f64 / 1e7) as u32;
    let info = shared_info(&fmt, Mode::Shared, period)?;
    client.initialize_client(&fmt, dir, StreamMode::EventsShared { autoconvert: false, buffer_duration_hns: 0 }, None)?;
    Ok((client, info))
}

fn open(dir: Direction, name: Option<&str>, exclusive: bool, stereo_in: bool) -> Result<(AudioClient, StreamInfo), String> {
    let dev = find_device(dir, name).map_err(|e| e.to_string())?;
    if exclusive {
        match try_exclusive(&dev, dir, stereo_in) {
            Ok(r) => return Ok(r),
            Err(e) => eprintln!("Exclusivo no disponible ({dir:?}): {e}"),
        }
    }
    match try_shared_low(&dev) {
        Ok(r) => return Ok(r),
        Err(e) => eprintln!("Compartido rápido no disponible ({dir:?}): {e}"),
    }
    try_shared(&dev, dir).map_err(|e| e.to_string())
}

/// Prioridad "Pro Audio" del planificador multimedia de Windows (MMCSS).
fn boost_thread() {
    let mut idx = 0u32;
    unsafe {
        let _ = windows::Win32::System::Threading::AvSetMmThreadCharacteristicsW(windows::core::w!("Pro Audio"), &mut idx);
    }
}

// ---------------------------------------------------------------- hilos

fn capture_thread(
    name: Option<String>,
    exclusive: bool,
    ring: Arc<Ring>,
    shared: Arc<Shared>,
    stop: Arc<AtomicBool>,
    tx: mpsc::Sender<Result<StreamInfo, String>>,
) {
    let _ = initialize_mta();
    boost_thread();
    let stereo_in = shared.in_channel.load(Relaxed) != 0;
    let (client, info) = match open(Direction::Capture, name.as_deref(), exclusive, stereo_in) {
        Ok(v) => v,
        Err(e) => {
            let _ = tx.send(Err(format!("{}: {e}", crate::i18n::tr("Micrófono", "Microphone"))));
            return;
        }
    };
    let run = || -> WasapiRes<()> {
        let h = client.set_get_eventhandle()?;
        let cap = client.get_audiocaptureclient()?;
        let mut buf = vec![0u8; (client.get_buffer_size()? as usize).max(4800) * info.block_align * 2];
        client.start_stream()?;
        let _ = tx.send(Ok(info));
        let ss = info.fmt.bytes();
        let mut timeouts = 0;
        while !stop.load(Relaxed) {
            if h.wait_for_event(100).is_err() {
                timeouts += 1;
                if timeouts > 20 {
                    return Err(WasapiError::EventTimeout);
                }
                continue;
            }
            timeouts = 0;
            loop {
                let (n, _) = cap.read_from_device(&mut buf)?;
                if n == 0 {
                    break;
                }
                let sel = shared.in_channel.load(Relaxed);
                for fr in buf[..n as usize * info.block_align].chunks_exact(info.block_align) {
                    ring.push(pick_channel(sel, info.channels, |i| info.fmt.read(&fr[i * ss..(i + 1) * ss])));
                }
                shared.meters.in_block.store(n, Relaxed);
                if info.mode == Mode::Exclusive {
                    break;
                }
            }
        }
        client.stop_stream()?;
        Ok(())
    };
    if let Err(e) = run() {
        eprintln!("Error de captura: {e}");
        shared.meters.error.store(true, Relaxed);
        let _ = tx.send(Err(format!("{}: {e}", crate::i18n::tr("Micrófono", "Microphone"))));
    }
}

fn render_thread(
    name: Option<String>,
    exclusive: bool,
    ring: Arc<Ring>,
    shared: Arc<Shared>,
    stop: Arc<AtomicBool>,
    in_rate: u32,
    tx: mpsc::Sender<Result<StreamInfo, String>>,
) {
    let _ = initialize_mta();
    boost_thread();
    let (client, info) = match open(Direction::Render, name.as_deref(), exclusive, false) {
        Ok(v) => v,
        Err(e) => {
            let _ = tx.send(Err(format!("{}: {e}", crate::i18n::tr("Salida", "Output"))));
            return;
        }
    };
    let run = || -> WasapiRes<()> {
        let h = client.set_get_eventhandle()?;
        let rc = client.get_audiorenderclient()?;
        let buffer_frames = client.get_buffer_size()? as usize;
        let ba = info.block_align;
        let ss = info.fmt.bytes();
        let mut proc = Processor::new(shared.clone(), ring, in_rate as f32, info.rate as f32);
        let mut scratch = vec![0f32; buffer_frames * 2];
        let mut bytes = vec![0u8; buffer_frames * ba];

        // En modo compartido mantenemos sólo ~2 períodos en cola (no el buffer entero).
        let queued_target = if info.mode == Mode::Exclusive {
            buffer_frames
        } else {
            (2 * info.period_frames as usize).clamp(1, buffer_frames)
        };
        let pre = client.get_available_space_in_frames()? as usize;
        let pre = pre.min(queued_target);
        rc.write_to_device(&bytes[..pre * ba], None)?;
        client.start_stream()?;
        let _ = tx.send(Ok(info));

        let mut timeouts = 0;
        while !stop.load(Relaxed) {
            if h.wait_for_event(100).is_err() {
                timeouts += 1;
                if timeouts > 20 {
                    return Err(WasapiError::EventTimeout);
                }
                continue;
            }
            timeouts = 0;
            let avail = client.get_available_space_in_frames()? as usize;
            let n = if info.mode == Mode::Exclusive {
                avail
            } else {
                let padding = buffer_frames - avail;
                queued_target.saturating_sub(padding).min(avail)
            };
            if n == 0 {
                continue;
            }
            proc.process(&mut scratch[..n * 2]);
            for (i, fr) in bytes[..n * ba].chunks_exact_mut(ba).enumerate() {
                let (l, r) = (scratch[2 * i], scratch[2 * i + 1]);
                if info.channels == 1 {
                    info.fmt.write((l + r) * 0.5, &mut fr[..ss]);
                } else {
                    info.fmt.write(l, &mut fr[..ss]);
                    info.fmt.write(r, &mut fr[ss..2 * ss]);
                    fr[2 * ss..].fill(0);
                }
            }
            rc.write_to_device(&bytes[..n * ba], None)?;
        }
        client.stop_stream()?;
        Ok(())
    };
    if let Err(e) = run() {
        eprintln!("Error de salida: {e}");
        shared.meters.error.store(true, Relaxed);
        let _ = tx.send(Err(format!("{}: {e}", crate::i18n::tr("Salida", "Output"))));
    }
}

pub struct LowLatencyEngine {
    stop: Arc<AtomicBool>,
    threads: Vec<JoinHandle<()>>,
    pub input: StreamInfo,
    pub output: StreamInfo,
}

impl LowLatencyEngine {
    pub fn start(shared: Arc<Shared>, input: Option<&str>, output: Option<&str>, exclusive: bool) -> Result<Self, String> {
        let stop = Arc::new(AtomicBool::new(false));
        let ring = Arc::new(Ring::new(192_000));
        let timeout = Duration::from_secs(5);

        let (tx, rx) = mpsc::channel();
        let th_in = {
            let (name, ring, shared, stop) = (input.map(String::from), ring.clone(), shared.clone(), stop.clone());
            std::thread::Builder::new()
                .name("sr-captura".into())
                .spawn(move || capture_thread(name, exclusive, ring, shared, stop, tx))
                .map_err(|e| e.to_string())?
        };
        let in_info = match rx.recv_timeout(timeout) {
            Ok(Ok(i)) => i,
            other => {
                stop.store(true, Relaxed);
                let _ = th_in.join();
                return Err(match other {
                    Ok(Err(e)) => e,
                    _ => crate::i18n::tr("El micrófono no respondió", "The microphone did not respond").into(),
                });
            }
        };

        let (tx, rx) = mpsc::channel();
        let th_out = {
            let (name, shared, stop) = (output.map(String::from), shared.clone(), stop.clone());
            std::thread::Builder::new()
                .name("sr-salida".into())
                .spawn(move || render_thread(name, exclusive, ring, shared, stop, in_info.rate, tx))
                .map_err(|e| e.to_string())?
        };
        let out_info = match rx.recv_timeout(timeout) {
            Ok(Ok(i)) => i,
            other => {
                stop.store(true, Relaxed);
                let _ = th_in.join();
                let _ = th_out.join();
                return Err(match other {
                    Ok(Err(e)) => e,
                    _ => crate::i18n::tr("La salida de audio no respondió", "The audio output did not respond").into(),
                });
            }
        };
        shared.meters.sample_rate.store(out_info.rate, Relaxed);
        Ok(Self { stop, threads: vec![th_in, th_out], input: in_info, output: out_info })
    }

    pub fn details(&self) -> String {
        let f = |s: &StreamInfo| {
            format!("{:?} {} Hz {} ch {:?}, período {} frames ({:.2} ms)", s.mode, s.rate, s.channels, s.fmt, s.period_frames, s.period_ms())
        };
        format!("mic: {}\nsalida: {}", f(&self.input), f(&self.output))
    }

    pub fn describe(&self) -> String {
        let (i, o) = (self.input, self.output);
        if i.mode == o.mode {
            i.mode.label().to_string()
        } else {
            format!("Mic {} / {} {}", i.mode.label(), crate::i18n::tr("Salida", "Output"), o.mode.label())
        }
    }
}

impl Drop for LowLatencyEngine {
    fn drop(&mut self) {
        self.stop.store(true, Relaxed);
        for t in self.threads.drain(..) {
            let _ = t.join();
        }
    }
}
