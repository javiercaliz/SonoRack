//! Ventana principal: un rack con unidades para cada efecto.

mod widgets;

use crate::audio::{self, Engine, Shared};
use crate::dsp::{configure_eq, db_to_lin, lin_to_db, Biquad};
use crate::params::{factory_presets, Preset, Settings};
use crate::recorder::{self, RecMode, Recording};
use crate::storage::{self, AppState};
use crate::track::{self, TrackData};
use crate::i18n::{self, tr};
use crate::tuner;
use eframe::egui::{
    self, pos2, vec2, Align, Align2, Color32, FontId, Id, Layout, Mesh, Painter, Pos2, Rect, RichText, Sense, Shape,
    Stroke, Ui, UiBuilder,
};
use std::collections::HashSet;
use std::sync::atomic::Ordering::*;
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};
use widgets::*;

const UNIT_H: f32 = 100.0;
const KNOB_STEP: f32 = 78.0;
const ZOOMS: [f32; 5] = [0.8, 0.9, 1.0, 1.1, 1.25];

fn decode_png(bytes: &[u8]) -> Option<image::RgbaImage> {
    image::load_from_memory_with_format(bytes, image::ImageFormat::Png).ok().map(|i| i.to_rgba8())
}

/// Ícono de la ventana y la barra de tareas.
pub fn window_icon() -> egui::IconData {
    match decode_png(include_bytes!("../../assets/icon-256.png")) {
        Some(img) => egui::IconData { width: img.width(), height: img.height(), rgba: img.into_raw() },
        None => egui::IconData::default(),
    }
}

/// Símbolo del logo (rack con onda) para el frente de la unidad principal.
fn logo_texture(ctx: &egui::Context) -> Option<egui::TextureHandle> {
    let img = decode_png(include_bytes!("../../assets/logo-symbol-alpha.png"))?;
    let size = [img.width() as usize, img.height() as usize];
    let ci = egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw());
    Some(ctx.load_texture("logo", ci, egui::TextureOptions::LINEAR))
}

mod accent {
    use super::rgb;
    use eframe::egui::Color32;
    pub const TUNER: Color32 = rgb(70, 226, 210);
    pub const DEESS: Color32 = rgb(170, 222, 90);
    pub const SAT: Color32 = rgb(250, 92, 122);
    pub const DBL: Color32 = rgb(255, 122, 214);
    pub const REC: Color32 = rgb(255, 72, 72);
}

#[derive(Clone, Copy)]
struct MeterBall {
    db: f32,
    peak: f32,
    hold: f32,
}

impl Default for MeterBall {
    fn default() -> Self {
        Self { db: -90.0, peak: -90.0, hold: 0.0 }
    }
}

impl MeterBall {
    fn feed(&mut self, lin: f32, dt: f32) {
        let nd = lin_to_db(lin);
        self.db = if nd > self.db { nd } else { (self.db - 32.0 * dt).max(-90.0) };
        if self.db >= self.peak {
            self.peak = self.db;
            self.hold = 1.2;
        } else if self.hold > 0.0 {
            self.hold -= dt;
        } else {
            self.peak = (self.peak - 24.0 * dt).max(-90.0);
        }
    }
}

pub struct App {
    shared: Arc<Shared>,
    logo: Option<egui::TextureHandle>,
    engine: Option<Engine>,
    engine_error: Option<String>,
    monitor: bool,
    input_channel: u32,
    settings: Settings,

    in_devices: Vec<String>,
    out_devices: Vec<String>,
    in_sel: Option<String>,
    out_sel: Option<String>,

    factory: Vec<Preset>,
    user: Vec<Preset>,
    preset_name: String,
    new_name: String,
    naming: bool,
    /// Resultado de exportar/importar (texto, es error, cuándo).
    preset_msg: Option<(String, bool, Instant)>,

    // Pista
    track_db: f32,
    orig: Option<Arc<TrackData>>,
    cur: Option<Arc<TrackData>>,
    track_rx: Option<mpsc::Receiver<Result<TrackData, String>>>,
    track_msg: Option<String>,
    semis: f32,
    speed: f32,
    applied: (i32, i32),
    knob_changed: Instant,
    render_rx: Option<(mpsc::Receiver<TrackData>, (i32, i32))>,
    loop_a: Option<f64>,
    loop_b: Option<f64>,
    loop_on: bool,

    // Grabación
    rec: Option<Recording>,
    rec_mode: RecMode,
    rec_msg: Option<(String, bool)>,

    // Afinador
    tuner_on: bool,
    tracker: tuner::PitchTracker,
    /// Centro vertical del gráfico del afinador (semitonos MIDI), sigue a la voz con suavidad.
    tuner_view: f32,

    // Vista
    folded: HashSet<String>,
    zoom: f32,

    m_in: MeterBall,
    m_l: MeterBall,
    m_r: MeterBall,
    gr: f32,
    dgr: f32,
    gate_open: bool,
    last_tap: Option<Instant>,
}

/// Cuantiza los controles de la pista: semitonos enteros y velocidad en pasos de 5 %.
fn quantize(semis: f32, speed: f32) -> (i32, i32) {
    (semis.round() as i32, (speed * 20.0).round() as i32)
}

fn set_fold(set: &mut HashSet<String>, code: &str, folded: bool) {
    if folded {
        set.insert(code.to_string());
    } else {
        set.remove(code);
    }
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        setup_style(&cc.egui_ctx);
        let st = storage::load_state();
        i18n::set(i18n::Lang::from_code(&st.lang).unwrap_or_else(i18n::system));
        let zoom = if ZOOMS.contains(&st.zoom) { st.zoom } else { 1.0 };
        cc.egui_ctx.set_zoom_factor(zoom);
        let (ins, outs) = audio::list_devices();
        let shared = Shared::new(st.settings);
        shared.in_channel.store(st.input_channel.min(2), Relaxed);
        Self {
            logo: logo_texture(&cc.egui_ctx),
            shared,
            engine: None,
            engine_error: None,
            monitor: false,
            input_channel: st.input_channel.min(2),
            settings: st.settings,
            in_devices: ins,
            out_devices: outs,
            in_sel: st.input,
            out_sel: st.output,
            factory: factory_presets(),
            user: storage::load_presets(),
            preset_name: st.preset,
            new_name: String::new(),
            naming: false,
            preset_msg: None,
            track_db: st.track_db,
            orig: None,
            cur: None,
            track_rx: None,
            track_msg: None,
            semis: 0.0,
            speed: 1.0,
            applied: (0, 20),
            knob_changed: Instant::now(),
            render_rx: None,
            loop_a: None,
            loop_b: None,
            loop_on: false,
            rec: None,
            rec_mode: st.rec_mode,
            rec_msg: None,
            tuner_on: st.tuner_on,
            tracker: tuner::PitchTracker::new(48000.0),
            tuner_view: 60.0,
            folded: st.folded.into_iter().collect(),
            zoom,
            m_in: MeterBall::default(),
            m_l: MeterBall::default(),
            m_r: MeterBall::default(),
            gr: 0.0,
            dgr: 0.0,
            gate_open: false,
            last_tap: None,
        }
    }

    // ------------------------------------------------------------ motor

    fn set_monitor(&mut self, on: bool) {
        self.stop_recording();
        self.engine = None;
        self.engine_error = None;
        self.monitor = false;
        if on {
            let (i, o) = audio::list_devices();
            self.in_devices = i;
            self.out_devices = o;
            match Engine::start(self.shared.clone(), self.in_sel.as_deref(), self.out_sel.as_deref(), true) {
                Ok(e) => {
                    self.engine = Some(e);
                    self.monitor = true;
                }
                Err(e) => self.engine_error = Some(e),
            }
        }
    }

    fn restart_if_running(&mut self) {
        if self.monitor {
            self.set_monitor(true);
        }
    }

    fn read_meters(&mut self, dt: f32) {
        let m = &self.shared.meters;
        self.m_in.feed(m.in_peak.take(), dt);
        self.m_l.feed(m.out_l.take(), dt);
        self.m_r.feed(m.out_r.take(), dt);
        let running = self.engine.is_some();
        let smooth = |cur: f32, new: f32| if new < cur { new } else { cur + (new - cur) * (dt * 6.0).min(1.0) };
        self.gr = smooth(self.gr, if running { m.gr_db.get() } else { 0.0 });
        self.dgr = smooth(self.dgr, if running { m.deess_gr_db.get() } else { 0.0 });
        self.gate_open = running && m.gate_open.load(Relaxed);
        if running && m.error.load(Relaxed) {
            self.stop_recording();
            self.engine = None;
            self.monitor = false;
            self.engine_error = Some(tr("Se perdió el dispositivo de audio. Revisá la conexión y encendé MONITOR.", "The audio device was lost. Check the connection and turn MONITOR on.").into());
        }
    }

    fn status_text(&self) -> (String, Color32) {
        if let Some(e) = &self.engine_error {
            return (e.clone(), col::LED_RED);
        }
        if let Some(engine) = &self.engine {
            let m = &self.shared.meters;
            let sr = m.sample_rate.load(Relaxed).max(1) as f32;
            let lat = (m.latency_frames.load(Relaxed) + m.in_block.load(Relaxed)) as f32 / sr * 1000.0;
            let x = m.xruns.load(Relaxed);
            let cuts = if x > 0 { format!(" · {} {x}", tr("cortes", "dropouts")) } else { String::new() };
            let desc = engine.describe();
            // En modo compartido (el dispositivo no admite exclusivo) la latencia es mayor: lo marcamos en amarillo.
            let color = if engine.exclusive() { col::TEAL } else { col::LED_YELLOW };
            (format!("{desc} · {:.1} kHz · ≈ {lat:.0} ms{cuts}", sr / 1000.0), color)
        } else {
            (tr("Monitor apagado · usá auriculares", "Monitor off · use headphones").into(), col::TEXT_FAINT)
        }
    }

    // ------------------------------------------------------------ presets

    fn preset_display(&self) -> String {
        match self.factory.iter().chain(self.user.iter()).find(|p| p.name == self.preset_name) {
            Some(p) if same_fx(&p.settings, &self.settings) => i18n::preset_label(&p.name).to_string(),
            Some(p) => format!("{} {}", i18n::preset_label(&p.name), tr("(modificado)", "(modified)")),
            None => tr("Personalizado", "Custom").into(),
        }
    }

    fn apply_preset(&mut self, p: Preset) {
        // La ganancia del micrófono y el volumen general no cambian con los presets.
        let mut s = p.settings;
        s.input_gain_db = self.settings.input_gain_db;
        s.master_db = self.settings.master_db;
        self.settings = s;
        self.preset_name = p.name;
    }

    fn save_preset(&mut self) {
        let mut name = self.new_name.trim().to_string();
        if name.is_empty() {
            return;
        }
        if self.factory.iter().any(|p| p.name == name) {
            name.push_str(tr(" (mío)", " (mine)"));
        }
        match self.user.iter_mut().find(|p| p.name == name) {
            Some(p) => p.settings = self.settings,
            None => self.user.push(Preset { name: name.clone(), settings: self.settings }),
        }
        storage::save_presets(&self.user);
        self.preset_name = name;
        self.new_name.clear();
        self.naming = false;
    }

    fn delete_preset(&mut self) {
        self.user.retain(|p| p.name != self.preset_name);
        storage::save_presets(&self.user);
        self.preset_name.clear();
    }

    /// Exporta el sonido actual o todos los presets del usuario a un archivo .srpreset.
    fn export_presets(&mut self, all: bool) {
        let (presets, file_name, title) = if all {
            (self.user.clone(), tr("Mis presets", "My presets").to_string(), tr("Exportar todos mis presets", "Export all my presets"))
        } else {
            let name = self.preset_display();
            (vec![Preset { name: name.clone(), settings: self.settings }], name, tr("Exportar este sonido", "Export this sound"))
        };
        let safe: String = file_name.chars().map(|c| if "<>:\"/\\|?*".contains(c) { '_' } else { c }).collect();
        let Some(path) = rfd::FileDialog::new()
            .set_title(title)
            .add_filter(tr("Preset de SonoRack", "SonoRack preset"), &[storage::PRESET_EXT])
            .set_file_name(format!("{safe}.{}", storage::PRESET_EXT))
            .save_file()
        else {
            return;
        };
        self.preset_msg = Some(match storage::export_presets(&path, &presets) {
            Ok(()) => {
                let n = presets.len();
                let what = if n == 1 { format!("«{}»", presets[0].name) } else { format!("{n} presets") };
                (format!("{} {what}", tr("Exportado", "Exported")), false, Instant::now())
            }
            Err(e) => (e, true, Instant::now()),
        });
    }

    /// Importa presets de un archivo: se suman a "Mis presets" y se carga el primero.
    fn import_presets(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .set_title(tr("Importar presets", "Import presets"))
            .add_filter(tr("Preset de SonoRack", "SonoRack preset"), &[storage::PRESET_EXT, "json"])
            .pick_file()
        else {
            return;
        };
        match storage::import_presets(&path) {
            Ok(list) => {
                let mut first = None;
                let n = list.len();
                for mut p in list {
                    let taken: Vec<String> = self.factory.iter().chain(self.user.iter()).map(|p| p.name.clone()).collect();
                    let taken: Vec<&str> = taken.iter().map(String::as_str).collect();
                    p.name = storage::unique_name(&p.name, &taken);
                    first.get_or_insert_with(|| p.clone());
                    self.user.push(p);
                }
                storage::save_presets(&self.user);
                let first = first.unwrap();
                let msg = if n == 1 { format!("{} «{}»", tr("Importado", "Imported"), first.name) } else { format!("{} {n} presets", tr("Importados", "Imported")) };
                self.apply_preset(first);
                self.preset_msg = Some((msg, false, Instant::now()));
            }
            Err(e) => self.preset_msg = Some((e, true, Instant::now())),
        }
    }

    // ------------------------------------------------------------ pista

    fn load_track(&mut self, ctx: &egui::Context) {
        let Some(path) = rfd::FileDialog::new()
            .set_title(tr("Elegí una pista de fondo", "Choose a backing track"))
            .add_filter("Audio", &["mp3", "wav", "flac", "ogg", "m4a", "aac"])
            .pick_file()
        else {
            return;
        };
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(track::load(&path));
            ctx.request_repaint();
        });
        self.shared.track.playing.store(false, Relaxed);
        self.track_rx = Some(rx);
        self.track_msg = None;
    }

    fn publish_track(&mut self, td: TrackData) {
        let td = Arc::new(td);
        let tr = &self.shared.track;
        *tr.slot.lock().unwrap() = Some(td.clone());
        tr.pos.store(td.start_frame.to_bits(), Relaxed);
        tr.gen.fetch_add(1, Release);
        self.cur = Some(td);
    }

    /// Posición actual en segundos del original.
    fn track_secs(&self) -> f64 {
        self.cur.as_ref().map(|t| t.orig_secs(self.shared.track.position())).unwrap_or(0.0)
    }

    fn seek_secs(&self, secs: f64) {
        if let Some(t) = &self.cur {
            self.shared.track.seek(t.frame_at(secs));
        }
    }

    fn poll_track(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.track_rx {
            let res = rx.try_recv();
            match res {
                Ok(Ok(td)) => {
                    let td = Arc::new(td);
                    self.orig = Some(td.clone());
                    self.applied = (0, 20);
                    self.render_rx = None;
                    self.loop_a = None;
                    self.loop_b = None;
                    self.loop_on = false;
                    self.publish_track(td.rendered(0.0, 1.0));
                    self.track_rx = None;
                }
                Ok(Err(e)) => {
                    self.track_msg = Some(e);
                    self.track_rx = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
                Err(mpsc::TryRecvError::Disconnected) => self.track_rx = None,
            }
        }

        // Versión procesada (tono / velocidad) lista
        if let Some((rx, target)) = &self.render_rx {
            if let Ok(mut td) = rx.try_recv() {
                let target = *target;
                td.start_frame = td.frame_at(self.track_secs());
                self.publish_track(td);
                self.applied = target;
                self.render_rx = None;
            }
        }

        // ¿Hay que procesar otra versión? Esperamos a que el usuario suelte la perilla.
        let want = quantize(self.semis, self.speed);
        if let Some(orig) = &self.orig {
            if self.render_rx.is_none() && want != self.applied && self.knob_changed.elapsed() > Duration::from_millis(350) {
                let (orig, ctx) = (orig.clone(), ctx.clone());
                let (tx, rx) = mpsc::channel();
                std::thread::spawn(move || {
                    let _ = tx.send(orig.rendered(want.0 as f32, want.1 as f64 / 20.0));
                    ctx.request_repaint();
                });
                self.render_rx = Some((rx, want));
            }
        }

        // Loop A-B
        let tr = &self.shared.track;
        let (a, b) = (self.loop_a.unwrap_or(0.0), self.loop_b.unwrap_or(0.0));
        tr.loop_a.store(a.to_bits(), Relaxed);
        tr.loop_b.store(b.to_bits(), Relaxed);
        tr.loop_on.store(self.loop_on && self.loop_a.is_some() && self.loop_b.is_some(), Relaxed);
    }

    // ------------------------------------------------------------ grabación

    fn toggle_recording(&mut self) {
        if self.rec.is_some() {
            self.stop_recording();
            return;
        }
        if self.engine.is_none() {
            self.rec_msg = Some((tr("Encendé MONITOR para grabar", "Turn MONITOR on to record").into(), true));
            return;
        }
        let sr = self.shared.meters.sample_rate.load(Relaxed);
        match Recording::start(self.shared.clone(), self.rec_mode, sr) {
            Ok(r) => {
                self.rec = Some(r);
                self.rec_msg = None;
            }
            Err(e) => self.rec_msg = Some((e, true)),
        }
    }

    fn stop_recording(&mut self) {
        if let Some(r) = self.rec.take() {
            self.rec_msg = Some(match r.finish() {
                Ok(files) => {
                    let names: Vec<String> = files
                        .iter()
                        .filter_map(|f| f.file_name().map(|n| n.to_string_lossy().to_string()))
                        .collect();
                    (format!("{} {}", tr("Guardado:", "Saved:"), names.join(" + ")), false)
                }
                Err(e) => (e, true),
            });
        }
    }

    // ------------------------------------------------------------ afinador

    fn update_tuner(&mut self, dt: f32) {
        let on = self.tuner_on && self.engine.is_some();
        self.shared.tuner_on.store(on, Relaxed);
        let sr = self.shared.meters.sample_rate.load(Relaxed) as f32;
        if !on || (sr > 0.0 && sr != self.tracker.sample_rate()) {
            while self.shared.tuner_ring.pop().is_some() {}
            self.tracker = tuner::PitchTracker::new(if sr > 0.0 { sr } else { 48000.0 });
            return;
        }
        let ring = &self.shared.tuner_ring;
        self.tracker.feed(std::iter::from_fn(|| ring.pop()));
        if let Some(c) = self.tracker.center() {
            let target = c.round();
            if (target - self.tuner_view).abs() > 12.0 {
                self.tuner_view = target;
            } else {
                self.tuner_view += (target - self.tuner_view) * (dt * 3.0).min(1.0);
            }
        }
    }
    // ------------------------------------------------------------ unidades

    fn header(&mut self, ui: &mut Ui) {
        let mut mon = self.monitor;
        let f = rack_unit(
            ui,
            132.0,
            col::MASTER,
            "SR-1000 · VOCAL PROCESSOR",
            if self.logo.is_some() { "" } else { "SonoRack" },
            24.0,
            Some((&mut mon, "MONITOR", "MONITOR OFF")),
            None,
        );
        if mon != self.monitor {
            self.set_monitor(mon);
        }
        // Logo: símbolo del rack con la onda y el nombre debajo
        if let Some(tex) = &self.logo {
            let p = ui.painter();
            let lr = Rect::from_min_size(f.face.min + vec2(17.0, 27.0), vec2(104.0, 104.0 * 108.0 / 360.0));
            p.rect_filled(lr.translate(vec2(0.0, 2.0)), 4.0, Color32::from_black_alpha(90));
            p.image(tex.id(), lr, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            let g = p.layout_no_wrap("Sono".into(), FontId::proportional(19.0), rgb(196, 200, 208));
            let x = f.face.left() + 17.0;
            let y = lr.bottom() + 5.0;
            let w = g.size().x;
            p.galley(pos2(x, y), g, Color32::WHITE);
            p.text(pos2(x + w, y), Align2::LEFT_TOP, "Rack", FontId::proportional(19.0), col::TEXT);
        }
        lang_selector(ui, pos2(f.content.right(), f.face.top() + 5.0));
        let c = f.content;
        let cy = f.face.center().y;

        // Dispositivos
        let block = Rect::from_min_size(pos2(c.left(), f.face.top() + 12.0), vec2(250.0, f.face.height() - 18.0));
        let mut child = ui.new_child(UiBuilder::new().max_rect(block).layout(Layout::top_down(Align::Min)));
        child.spacing_mut().item_spacing.y = 2.0;
        let mut restart = false;
        child.label(RichText::new(tr("ENTRADA · MICRÓFONO", "INPUT · MICROPHONE")).size(9.5).color(col::TEXT_DIM));
        child.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            restart |= device_combo(ui, "in_dev", 176.0, &mut self.in_sel, &self.in_devices);
            let ch = [tr("Canal 1", "Ch 1"), tr("Canal 2", "Ch 2"), "1 + 2"];
            egui::ComboBox::new("in_ch", "")
                .width(60.0)
                .selected_text(ch[self.input_channel as usize])
                .show_ui(ui, |ui| {
                    for (i, name) in ch.iter().enumerate() {
                        if ui.selectable_label(self.input_channel == i as u32, *name).clicked() {
                            self.input_channel = i as u32;
                            self.shared.in_channel.store(i as u32, Relaxed);
                            restart = true;
                        }
                    }
                })
                .response
                .on_hover_text(tr("Canal de la placa donde está conectado el micrófono", "Interface channel the microphone is plugged into"));
        });
        child.add_space(4.0);
        child.label(RichText::new(tr("SALIDA · AURICULARES", "OUTPUT · HEADPHONES")).size(9.5).color(col::TEXT_DIM));
        restart |= device_combo(&mut child, "out_dev", 244.0, &mut self.out_sel, &self.out_devices);
        child.add_space(4.0);
        let (txt, color) = self.status_text();
        child.label(RichText::new(txt).size(10.0).monospace().color(color));
        if restart {
            self.restart_if_running();
        }

        // Ganancia de entrada
        let gx = c.left() + 300.0;
        Knob::new(&mut self.settings.input_gain_db, -12.0, 36.0, 0.0, tr("GANANCIA", "GAIN"), fmt_db)
            .size(46.0)
            .show(ui, pos2(gx, cy + 2.0));

        // Medidores
        let p = ui.painter().clone();
        let mx = gx + 50.0;
        let mw = 180.0;
        let rows = [("IN", self.m_in), ("L", self.m_l), ("R", self.m_r)];
        for (i, (lab, mb)) in rows.iter().enumerate() {
            let y = cy - 32.0 + i as f32 * 17.0;
            p.text(pos2(mx, y + 3.5), Align2::LEFT_CENTER, *lab, FontId::monospace(9.5), col::TEXT_DIM);
            meter_h(&p, Rect::from_min_size(pos2(mx + 22.0, y), vec2(mw, 7.0)), mb.db, mb.peak);
        }
        let scale = Rect::from_min_size(pos2(mx + 22.0, 0.0), vec2(mw, 1.0));
        for db in [-48.0, -36.0, -24.0, -12.0, -6.0, 0.0] {
            p.text(
                pos2(meter_x(scale, db), cy + 22.0),
                Align2::CENTER_CENTER,
                format!("{}", db as i32),
                FontId::monospace(8.5),
                col::TEXT_FAINT,
            );
        }
        let clip = self.m_l.peak > -0.5 || self.m_r.peak > -0.5 || self.m_in.peak > -0.5;
        let lx = mx + mw + 42.0;
        led(&p, pos2(lx, cy - 12.0), clip, col::LED_RED);
        p.text(pos2(lx, cy + 2.0), Align2::CENTER_CENTER, "CLIP", FontId::monospace(9.0), col::TEXT_DIM);

        Knob::new(&mut self.settings.master_db, -60.0, 6.0, 0.0, "MASTER", fmt_db_off)
            .size(46.0)
            .show(ui, pos2(lx + 62.0, cy + 2.0));
    }

    fn presets_unit(&mut self, ui: &mut Ui) {
        let f = rack_unit(ui, 62.0, col::MASTER, "SR-PM", "PRESETS", 15.0, None, None);
        let c = f.content;
        let cy = f.face.center().y;
        let r = Rect::from_min_max(pos2(c.left(), cy - 12.0), pos2(c.right(), cy + 12.0));
        let mut child = ui.new_child(UiBuilder::new().max_rect(r).layout(Layout::left_to_right(Align::Center)));
        child.spacing_mut().item_spacing.x = 8.0;

        let mut chosen: Option<Preset> = None;
        let display = self.preset_display();
        egui::ComboBox::new("preset", "").width(176.0).selected_text(display).show_ui(&mut child, |ui| {
            ui.label(RichText::new(tr("DE FÁBRICA", "FACTORY")).size(9.5).color(col::TEXT_FAINT));
            for p in &self.factory {
                if ui.selectable_label(self.preset_name == p.name, i18n::preset_label(&p.name)).clicked() {
                    chosen = Some(p.clone());
                }
            }
            if !self.user.is_empty() {
                ui.separator();
                ui.label(RichText::new(tr("MIS PRESETS", "MY PRESETS")).size(9.5).color(col::TEXT_FAINT));
                for p in &self.user {
                    if ui.selectable_label(self.preset_name == p.name, &p.name).clicked() {
                        chosen = Some(p.clone());
                    }
                }
            }
        });
        if self.naming {
            let te = child.add(egui::TextEdit::singleline(&mut self.new_name).hint_text(tr("Nombre…", "Name…")).desired_width(120.0));
            te.request_focus();
            let enter = te.lost_focus() && child.input(|i| i.key_pressed(egui::Key::Enter));
            if child.add(flat_button("OK", 50.0)).clicked() || enter {
                self.save_preset();
            }
            if child.add(flat_button(tr("CANCELAR", "CANCEL"), 78.0)).clicked() || child.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.naming = false;
                self.new_name.clear();
            }
        } else {
            if child.add(flat_button(tr("GUARDAR", "SAVE"), 78.0)).clicked() {
                self.naming = true;
                self.new_name = match self.user.iter().find(|p| p.name == self.preset_name) {
                    Some(p) => p.name.clone(),
                    None => String::new(),
                };
            }
            let is_user = self.user.iter().any(|p| p.name == self.preset_name);
            if child.add_enabled(is_user, flat_button(tr("BORRAR", "DELETE"), 70.0)).clicked() {
                self.delete_preset();
            }
            let has_user = !self.user.is_empty();
            let mut export = None;
            egui::menu::menu_custom_button(&mut child, flat_button(tr("EXPORTAR…", "EXPORT…"), 86.0), |ui| {
                if ui.button(tr("Este sonido…", "This sound…")).on_hover_text(tr("Guarda el sonido actual en un archivo para compartirlo", "Saves the current sound to a file you can share")).clicked() {
                    export = Some(false);
                    ui.close_menu();
                }
                if ui
                    .add_enabled(has_user, egui::Button::new(tr("Todos mis presets…", "All my presets…")))
                    .on_hover_text(tr("Guarda todos tus presets en un solo archivo (copia de seguridad)", "Saves all your presets to a single file (backup)"))
                    .on_disabled_hover_text(tr("Todavía no guardaste presets propios", "You haven't saved any presets yet"))
                    .clicked()
                {
                    export = Some(true);
                    ui.close_menu();
                }
            });
            if let Some(all) = export {
                self.export_presets(all);
            }
            if child
                .add(flat_button(tr("IMPORTAR", "IMPORT"), 78.0))
                .on_hover_text(tr("Agrega presets desde un archivo .srpreset", "Adds presets from a .srpreset file"))
                .clicked()
            {
                self.import_presets();
            }
        }
        if let Some(p) = chosen {
            self.apply_preset(p);
        }
        if let Some((msg, err, at)) = &self.preset_msg {
            let age = at.elapsed().as_secs_f32();
            if age < 5.0 {
                let fade = (5.0 - age).min(1.0);
                let color = if *err { col::LED_YELLOW } else { col::LED_GREEN };
                ui.painter().text(
                    pos2(c.left() + 2.0, cy + 21.0),
                    Align2::LEFT_CENTER,
                    msg,
                    FontId::proportional(10.0),
                    color.gamma_multiply(fade),
                );
            } else {
                self.preset_msg = None;
            }
        }
        // Tamaño de la interfaz
        let zoom_r = Rect::from_min_size(pos2(f.face.right() - 66.0 - 120.0, cy - 12.0), vec2(104.0, 24.0));
        let zt = format!("{} {:.0}%", tr("TAMAÑO", "SIZE"), self.zoom * 100.0);
        let zr = pill(ui, zoom_r, self.zoom != 1.0, &zt, col::MASTER, Id::new("zoom"))
            .on_hover_text(tr("Cambia el tamaño de la interfaz (también con Ctrl + / Ctrl -)", "Changes the interface size (also Ctrl + / Ctrl -)"));
        if zr.clicked() {
            let i = ZOOMS.iter().position(|z| (*z - self.zoom).abs() < 0.01).unwrap_or(2);
            self.zoom = ZOOMS[(i + 1) % ZOOMS.len()];
            ui.ctx().set_zoom_factor(self.zoom);
        }
    }

    fn tuner_unit(&mut self, ui: &mut Ui) {
        let mut fd = self.folded.contains("SR-TU1");
        let f = rack_unit(ui, 136.0, accent::TUNER, "SR-TU1", tr("AFINADOR", "TUNER"), 17.0, Some((&mut self.tuner_on, tr("ACTIVO", "ON"), tr("APAGADO", "OFF"))), Some(&mut fd));
        set_fold(&mut self.folded, "SR-TU1", fd);
        if f.folded {
            return;
        }
        let scr = Rect::from_min_max(pos2(f.content.left(), f.face.top() + 12.0), pos2(f.content.right(), f.face.bottom() - 12.0));
        let hint = if !self.tuner_on {
            Some(tr("Afinador apagado", "Tuner off"))
        } else if self.engine.is_none() {
            Some(tr("Encendé MONITOR para usar el afinador", "Turn MONITOR on to use the tuner"))
        } else {
            None
        };
        tuner_display(ui.painter(), scr, &self.tracker, self.tuner_view, hint);
    }

    fn gate_unit(&mut self, ui: &mut Ui) {
        let mut fd = self.folded.contains("SR-NG1");
        let s = &mut self.settings;
        let f = rack_unit(ui, UNIT_H, col::GATE, "SR-NG1", "NOISE GATE", 17.0, Some((&mut s.gate_on, tr("ACTIVO", "ON"), "BYPASS")), Some(&mut fd));
        set_fold(&mut self.folded, "SR-NG1", fd);
        if f.folded {
            return;
        }
        let (on, cy, x0) = (s.gate_on, f.face.center().y, f.content.left() + 34.0);
        Knob::new(&mut s.gate_thresh_db, -80.0, -10.0, -50.0, tr("UMBRAL", "THRESHOLD"), fmt_db)
            .accent(col::GATE, on)
            .show(ui, pos2(x0, cy));
        Knob::new(&mut s.gate_release_ms, 10.0, 1000.0, 150.0, "RELEASE", fmt_ms)
            .log()
            .accent(col::GATE, on)
            .show(ui, pos2(x0 + KNOB_STEP, cy));

        let p = ui.painter();
        let lx = x0 + KNOB_STEP * 2.0 - 10.0;
        let open = on && self.gate_open;
        led(p, pos2(lx, cy - 10.0), open, col::GATE);
        p.text(
            pos2(lx + 12.0, cy - 10.0),
            Align2::LEFT_CENTER,
            if open { tr("ABIERTO", "OPEN") } else { tr("CERRADO", "CLOSED") },
            FontId::proportional(11.0),
            if open { col::GATE } else { col::TEXT_DIM },
        );
        p.text(
            pos2(lx - 4.0, cy + 12.0),
            Align2::LEFT_CENTER,
            tr("Silencia el ruido de fondo cuando no cantás", "Mutes background noise when you're not singing"),
            FontId::proportional(10.0),
            col::TEXT_FAINT,
        );
    }

    fn eq_unit(&mut self, ui: &mut Ui) {
        let mut fd = self.folded.contains("SR-EQ3");
        let s = &mut self.settings;
        let f = rack_unit(ui, UNIT_H, col::EQ, "SR-EQ3", tr("ECUALIZADOR", "EQUALIZER"), 17.0, Some((&mut s.eq_on, tr("ACTIVO", "ON"), "BYPASS")), Some(&mut fd));
        set_fold(&mut self.folded, "SR-EQ3", fd);
        if f.folded {
            return;
        }
        let (on, cy) = (s.eq_on, f.face.center().y);
        let accent = if on { col::EQ } else { col::OFF };

        let pr = Rect::from_min_size(pos2(f.content.left(), cy - 16.0), vec2(92.0, 24.0));
        if pill(ui, pr, s.eq_hpf, "LOW CUT", accent, Id::new("eq_hpf")).clicked() {
            s.eq_hpf = !s.eq_hpf;
        }
        ui.painter().text(
            pos2(pr.center().x, pr.bottom() + 12.0),
            Align2::CENTER_CENTER,
            tr("corta < 80 Hz", "cuts < 80 Hz"),
            FontId::proportional(9.5),
            col::TEXT_FAINT,
        );

        let x0 = pr.right() + 48.0;
        Knob::new(&mut s.eq_low_db, -12.0, 12.0, 0.0, tr("GRAVES", "LOW"), fmt_db).bipolar().accent(col::EQ, on).show(ui, pos2(x0, cy));
        Knob::new(&mut s.eq_mid_freq, 200.0, 6000.0, 1500.0, tr("FREC. MEDIOS", "MID FREQ"), fmt_hz)
            .log()
            .accent(col::EQ, on)
            .show(ui, pos2(x0 + KNOB_STEP, cy));
        Knob::new(&mut s.eq_mid_db, -12.0, 12.0, 0.0, tr("MEDIOS", "MID"), fmt_db)
            .bipolar()
            .accent(col::EQ, on)
            .show(ui, pos2(x0 + KNOB_STEP * 2.0, cy));
        Knob::new(&mut s.eq_high_db, -12.0, 12.0, 0.0, tr("AGUDOS", "HIGH"), fmt_db)
            .bipolar()
            .accent(col::EQ, on)
            .show(ui, pos2(x0 + KNOB_STEP * 3.0, cy));

        let sx = x0 + KNOB_STEP * 3.0 + 50.0;
        let scr = Rect::from_min_max(pos2(sx, cy - 32.0), pos2(f.content.right().max(sx + 120.0), cy + 32.0));
        eq_curve(ui.painter(), scr, s, on);
    }

    fn comp_unit(&mut self, ui: &mut Ui) {
        let mut fd = self.folded.contains("SR-CP2");
        let s = &mut self.settings;
        let f = rack_unit(ui, UNIT_H, col::COMP, "SR-CP2", tr("COMPRESOR", "COMPRESSOR"), 17.0, Some((&mut s.comp_on, tr("ACTIVO", "ON"), "BYPASS")), Some(&mut fd));
        set_fold(&mut self.folded, "SR-CP2", fd);
        if f.folded {
            return;
        }
        let (on, cy, x0) = (s.comp_on, f.face.center().y, f.content.left() + 34.0);
        let k = |i: f32| pos2(x0 + KNOB_STEP * i, cy);
        Knob::new(&mut s.comp_thresh_db, -50.0, 0.0, -18.0, tr("UMBRAL", "THRESHOLD"), fmt_db).accent(col::COMP, on).show(ui, k(0.0));
        Knob::new(&mut s.comp_ratio, 1.0, 20.0, 3.0, "RATIO", fmt_ratio).log().accent(col::COMP, on).show(ui, k(1.0));
        Knob::new(&mut s.comp_attack_ms, 0.3, 100.0, 8.0, tr("ATAQUE", "ATTACK"), fmt_ms).log().accent(col::COMP, on).show(ui, k(2.0));
        Knob::new(&mut s.comp_release_ms, 20.0, 1000.0, 120.0, "RELEASE", fmt_ms).log().accent(col::COMP, on).show(ui, k(3.0));
        Knob::new(&mut s.comp_makeup_db, 0.0, 24.0, 4.0, tr("GANANCIA", "GAIN"), fmt_db).accent(col::COMP, on).show(ui, k(4.0));
        let mx = x0 + KNOB_STEP * 4.0 + 52.0;
        gr_block(ui.painter(), pos2(mx, cy), (f.content.right() - mx).clamp(100.0, 200.0), if on { self.gr } else { 0.0 }, col::COMP, on);
    }

    fn deess_unit(&mut self, ui: &mut Ui) {
        let mut fd = self.folded.contains("SR-DS1");
        let s = &mut self.settings;
        let f = rack_unit(ui, UNIT_H, accent::DEESS, "SR-DS1", "DE-ESSER", 17.0, Some((&mut s.deess_on, tr("ACTIVO", "ON"), "BYPASS")), Some(&mut fd));
        set_fold(&mut self.folded, "SR-DS1", fd);
        if f.folded {
            return;
        }
        let (on, cy, x0) = (s.deess_on, f.face.center().y, f.content.left() + 34.0);
        let k = |i: f32| pos2(x0 + KNOB_STEP * i, cy);
        let a = accent::DEESS;
        Knob::new(&mut s.deess_freq, 3000.0, 10000.0, 6500.0, tr("FRECUENCIA", "FREQUENCY"), fmt_hz).log().accent(a, on).show(ui, k(0.0));
        Knob::new(&mut s.deess_thresh_db, -50.0, 0.0, -30.0, tr("UMBRAL", "THRESHOLD"), fmt_db).accent(a, on).show(ui, k(1.0));
        Knob::new(&mut s.deess_range_db, 0.0, 18.0, 8.0, tr("REDUCCIÓN", "RANGE"), fmt_db_max).accent(a, on).show(ui, k(2.0));
        let mx = x0 + KNOB_STEP * 2.0 + 52.0;
        let p = ui.painter();
        gr_block(p, pos2(mx, cy), (f.content.right() - mx).clamp(100.0, 200.0), if on { self.dgr } else { 0.0 }, a, on);
        let tx = mx + (f.content.right() - mx).clamp(100.0, 200.0) + 20.0;
        if tx + 120.0 < f.content.right() {
            p.text(pos2(tx, cy), Align2::LEFT_CENTER, tr("Suaviza las \"s\" y \"ch\"", "Tames harsh \"s\" and \"sh\" sounds"), FontId::proportional(10.0), col::TEXT_FAINT);
        }
    }

    fn sat_unit(&mut self, ui: &mut Ui) {
        let mut fd = self.folded.contains("SR-ST1");
        let s = &mut self.settings;
        let f = rack_unit(ui, UNIT_H, accent::SAT, "SR-ST1", tr("SATURACIÓN", "SATURATION"), 17.0, Some((&mut s.sat_on, tr("ACTIVO", "ON"), "BYPASS")), Some(&mut fd));
        set_fold(&mut self.folded, "SR-ST1", fd);
        if f.folded {
            return;
        }
        let (on, cy, x0) = (s.sat_on, f.face.center().y, f.content.left() + 34.0);
        Knob::new(&mut s.sat_drive, 0.0, 1.0, 0.3, tr("CALOR", "WARMTH"), fmt_pct).accent(accent::SAT, on).size(48.0).show(ui, pos2(x0 + 6.0, cy));
        let sx = x0 + 70.0;
        let scr = Rect::from_min_size(pos2(sx, cy - 32.0), vec2(150.0, 64.0));
        sat_curve(ui.painter(), scr, s.sat_drive, on);
        ui.painter().text(
            pos2(scr.right() + 20.0, cy),
            Align2::LEFT_CENTER,
            tr("Calidez de válvula y cinta: más presencia y cuerpo", "Tube and tape warmth: more presence and body"),
            FontId::proportional(10.0),
            col::TEXT_FAINT,
        );
    }

    fn dbl_unit(&mut self, ui: &mut Ui) {
        let mut fd = self.folded.contains("SR-DB2");
        let s = &mut self.settings;
        let f = rack_unit(ui, UNIT_H, accent::DBL, "SR-DB2", "DOUBLER", 17.0, Some((&mut s.dbl_on, tr("ACTIVO", "ON"), "BYPASS")), Some(&mut fd));
        set_fold(&mut self.folded, "SR-DB2", fd);
        if f.folded {
            return;
        }
        let (on, cy, x0) = (s.dbl_on, f.face.center().y, f.content.left() + 34.0);
        let k = |i: f32| pos2(x0 + KNOB_STEP * i, cy);
        let a = accent::DBL;
        Knob::new(&mut s.dbl_mix, 0.0, 1.0, 0.5, "MIX", fmt_pct).accent(a, on).show(ui, k(0.0));
        Knob::new(&mut s.dbl_width, 0.0, 1.0, 0.8, tr("ANCHO", "WIDTH"), fmt_pct).accent(a, on).show(ui, k(1.0));
        Knob::new(&mut s.dbl_motion, 0.0, 1.0, 0.3, tr("MOVIMIENTO", "MOTION"), fmt_pct).accent(a, on).show(ui, k(2.0));
        let sx = x0 + KNOB_STEP * 2.0 + 50.0;
        let scr = Rect::from_min_size(pos2(sx, cy - 32.0), vec2(150.0, 64.0));
        stereo_display(ui.painter(), scr, s.dbl_width, s.dbl_mix, on);
        ui.painter().text(
            pos2(scr.right() + 20.0, cy),
            Align2::LEFT_CENTER,
            tr("Poco movimiento: doble toma · mucho: chorus", "Low motion: double-tracking · high: chorus"),
            FontId::proportional(10.0),
            col::TEXT_FAINT,
        );
    }

    fn delay_unit(&mut self, ui: &mut Ui) {
        let mut fd = self.folded.contains("SR-DL4");
        let s = &mut self.settings;
        let f = rack_unit(ui, UNIT_H, col::DELAY, "SR-DL4", "DELAY", 17.0, Some((&mut s.delay_on, tr("ACTIVO", "ON"), "BYPASS")), Some(&mut fd));
        set_fold(&mut self.folded, "SR-DL4", fd);
        if f.folded {
            return;
        }
        let (on, cy, x0) = (s.delay_on, f.face.center().y, f.content.left() + 34.0);
        let k = |i: f32| pos2(x0 + KNOB_STEP * i, cy);
        Knob::new(&mut s.delay_time_ms, 20.0, 1500.0, 320.0, tr("TIEMPO", "TIME"), fmt_ms).log().accent(col::DELAY, on).show(ui, k(0.0));
        Knob::new(&mut s.delay_feedback, 0.0, 0.95, 0.3, tr("REPETICIONES", "FEEDBACK"), fmt_pct).accent(col::DELAY, on).show(ui, k(1.0));
        Knob::new(&mut s.delay_tone_hz, 800.0, 12000.0, 4500.0, tr("TONO", "TONE"), fmt_hz).log().accent(col::DELAY, on).show(ui, k(2.0));
        Knob::new(&mut s.delay_mix, 0.0, 1.0, 0.25, "MIX", fmt_pct).accent(col::DELAY, on).show(ui, k(3.0));

        let accent = if on { col::DELAY } else { col::OFF };
        let bx = x0 + KNOB_STEP * 3.0 + 50.0;
        let r1 = Rect::from_min_size(pos2(bx, cy - 28.0), vec2(108.0, 24.0));
        if pill(ui, r1, s.delay_pingpong, "PING-PONG", accent, Id::new("pingpong")).clicked() {
            s.delay_pingpong = !s.delay_pingpong;
        }
        let r2 = Rect::from_min_size(pos2(bx, cy + 4.0), vec2(108.0, 24.0));
        let flash = self.last_tap.is_some_and(|t| t.elapsed() < Duration::from_millis(120));
        if pill(ui, r2, flash, "TAP TEMPO", accent, Id::new("tap")).clicked() {
            let now = Instant::now();
            if let Some(t) = self.last_tap {
                let ms = now.duration_since(t).as_secs_f32() * 1000.0;
                if (20.0..=1500.0).contains(&ms) {
                    s.delay_time_ms = ms;
                }
            }
            self.last_tap = Some(now);
        }
        ui.painter().text(
            pos2(bx + 124.0, cy + 16.0),
            Align2::LEFT_CENTER,
            format!("{:.0} BPM", 60000.0 / s.delay_time_ms),
            FontId::monospace(11.0),
            if on { col::DELAY } else { col::TEXT_FAINT },
        );
    }

    fn reverb_unit(&mut self, ui: &mut Ui) {
        let mut fd = self.folded.contains("SR-RV7");
        let s = &mut self.settings;
        let f = rack_unit(ui, UNIT_H, col::VERB, "SR-RV7", "REVERB", 17.0, Some((&mut s.reverb_on, tr("ACTIVO", "ON"), "BYPASS")), Some(&mut fd));
        set_fold(&mut self.folded, "SR-RV7", fd);
        if f.folded {
            return;
        }
        let (on, cy, x0) = (s.reverb_on, f.face.center().y, f.content.left() + 34.0);
        let k = |i: f32| pos2(x0 + KNOB_STEP * i, cy);
        Knob::new(&mut s.reverb_size, 0.0, 1.0, 0.55, tr("TAMAÑO", "SIZE"), fmt_pct).accent(col::VERB, on).show(ui, k(0.0));
        Knob::new(&mut s.reverb_damp, 0.0, 1.0, 0.45, tr("OSCURIDAD", "DAMPING"), fmt_pct).accent(col::VERB, on).show(ui, k(1.0));
        Knob::new(&mut s.reverb_predelay_ms, 0.0, 150.0, 20.0, "PRE-DELAY", fmt_ms).accent(col::VERB, on).show(ui, k(2.0));
        Knob::new(&mut s.reverb_mix, 0.0, 1.0, 0.25, "MIX", fmt_pct).accent(col::VERB, on).show(ui, k(3.0));

        let sx = x0 + KNOB_STEP * 3.0 + 50.0;
        let scr = Rect::from_min_max(pos2(sx, cy - 32.0), pos2(f.content.right().max(sx + 120.0), cy + 32.0));
        reverb_display(ui.painter(), scr, s, on);
    }

    fn player_unit(&mut self, ui: &mut Ui) {
        let mut fd = self.folded.contains("SR-TP1");
        let f = rack_unit(ui, UNIT_H, col::PLAYER, "SR-TP1", tr("PISTA DE FONDO", "BACKING TRACK"), 17.0, None, Some(&mut fd));
        set_fold(&mut self.folded, "SR-TP1", fd);
        if f.folded {
            return;
        }
        let c = f.content;
        let cy = f.face.center().y;
        let p = ui.painter().clone();
        let playing = self.shared.track.playing.load(Relaxed);

        let lcd = Rect::from_min_size(pos2(c.left(), cy - 32.0), vec2(270.0, 64.0));
        screen(&p, lcd, col::PLAYER);
        let green = rgb(120, 255, 168);
        let dim = rgb(60, 150, 96);
        let dur = self.orig.as_ref().map(|t| t.frames as f64 / t.sample_rate as f64).unwrap_or(0.0);
        let (l1, l2) = if self.track_rx.is_some() {
            (tr("CARGANDO…", "LOADING…").to_string(), String::new())
        } else if let Some(orig) = &self.orig {
            let state = if self.render_rx.is_some() {
                tr("PROCESANDO…", "PROCESSING…")
            } else if playing && self.engine.is_none() {
                tr("encendé MONITOR", "turn MONITOR on")
            } else if playing {
                "PLAY"
            } else {
                tr("PAUSA", "PAUSED")
            };
            (truncate(&orig.name, 30), format!("{} / {}  {state}", mmss(self.track_secs()), mmss(dur)))
        } else if let Some(m) = &self.track_msg {
            ("ERROR".into(), truncate(m, 36))
        } else {
            (tr("SIN PISTA", "NO TRACK").into(), tr("Cargá un MP3, WAV, FLAC…", "Load an MP3, WAV, FLAC…").into())
        };
        p.text(lcd.left_top() + vec2(12.0, 15.0), Align2::LEFT_CENTER, l1, FontId::monospace(13.0), green);
        p.text(lcd.left_top() + vec2(12.0, 32.0), Align2::LEFT_CENTER, l2, FontId::monospace(10.5), dim);

        // Barra de progreso con marcas A-B
        let bar = Rect::from_min_size(pos2(lcd.left() + 12.0, lcd.bottom() - 14.0), vec2(lcd.width() - 24.0, 4.0));
        p.rect_filled(bar, 2.0, rgb(14, 40, 26));
        if self.orig.is_some() && dur > 0.0 {
            let xof = |secs: f64| bar.left() + bar.width() * (secs / dur).clamp(0.0, 1.0) as f32;
            if let (Some(a), Some(b)) = (self.loop_a, self.loop_b) {
                let lr = Rect::from_min_max(pos2(xof(a), bar.top() - 3.0), pos2(xof(b), bar.bottom() + 3.0));
                p.rect_filled(lr, 1.0, green.gamma_multiply(if self.loop_on { 0.25 } else { 0.1 }));
            }
            let fill = Rect::from_min_max(bar.min, pos2(xof(self.track_secs()), bar.bottom()));
            p.rect_filled(fill.expand(1.5), 3.0, green.gamma_multiply(0.2));
            p.rect_filled(fill, 2.0, green);
            for (m, t) in [(self.loop_a, "A"), (self.loop_b, "B")] {
                if let Some(secs) = m {
                    let x = xof(secs);
                    p.line_segment([pos2(x, bar.top() - 5.0), pos2(x, bar.bottom() + 2.0)], Stroke::new(1.5_f32, rgb(255, 230, 120)));
                    p.text(pos2(x, bar.top() - 10.0), Align2::CENTER_CENTER, t, FontId::monospace(9.0), rgb(255, 230, 120));
                }
            }
            let resp = ui.interact(bar.expand2(vec2(0.0, 7.0)), Id::new("seek"), Sense::click_and_drag());
            if resp.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if resp.clicked() || resp.dragged() {
                if let Some(pp) = resp.interact_pointer_pos() {
                    let fr = ((pp.x - bar.left()) / bar.width()).clamp(0.0, 1.0) as f64;
                    self.seek_secs(fr * dur);
                }
            }
        }

        // Transporte
        let bx = lcd.right() + 20.0;
        let b = |i: f32| Rect::from_min_size(pos2(bx + i * 44.0, cy - 30.0), vec2(38.0, 28.0));
        let ctx = ui.ctx().clone();
        if transport_button(ui, b(0.0), Icon::Load, false, col::PLAYER, Id::new("t_load")).on_hover_text(tr("Cargar pista", "Load track")).clicked() {
            self.load_track(&ctx);
        }
        let icon = if playing { Icon::Pause } else { Icon::Play };
        if transport_button(ui, b(1.0), icon, playing, col::PLAYER, Id::new("t_play")).clicked() && self.orig.is_some() {
            self.shared.track.playing.store(!playing, Relaxed);
        }
        if transport_button(ui, b(2.0), Icon::Stop, false, col::PLAYER, Id::new("t_stop")).clicked() {
            self.shared.track.playing.store(false, Relaxed);
            self.seek_secs(if self.loop_on { self.loop_a.unwrap_or(0.0) } else { 0.0 });
        }

        // Loop A-B
        let has = self.orig.is_some();
        let pr = |x: f32, w: f32| Rect::from_min_size(pos2(bx + x, cy + 8.0), vec2(w, 22.0));
        if pill(ui, pr(0.0, 34.0), self.loop_a.is_some(), "A", col::PLAYER, Id::new("loop_a"))
            .on_hover_text(tr("Marca el inicio del loop en la posición actual", "Sets the loop start at the current position"))
            .clicked()
            && has
        {
            let now = self.track_secs();
            self.loop_a = Some(now);
            if self.loop_b.is_some_and(|b| b <= now + 0.5) {
                self.loop_b = None;
            }
        }
        if pill(ui, pr(40.0, 34.0), self.loop_b.is_some(), "B", col::PLAYER, Id::new("loop_b"))
            .on_hover_text(tr("Marca el final del loop en la posición actual", "Sets the loop end at the current position"))
            .clicked()
            && has
        {
            let now = self.track_secs();
            if self.loop_a.is_some_and(|a| now > a + 0.5) {
                self.loop_b = Some(now);
                self.loop_on = true;
            }
        }
        let loop_ok = self.loop_a.is_some() && self.loop_b.is_some();
        if pill(ui, pr(80.0, 56.0), self.loop_on && loop_ok, "LOOP", col::PLAYER, Id::new("loop_on"))
            .on_hover_text(tr("Repetir el tramo A–B. Clic derecho: borrar las marcas", "Repeat the A–B section. Right-click: clear the marks"))
            .clicked()
            && loop_ok
        {
            self.loop_on = !self.loop_on;
        }
        if ui.interact(pr(80.0, 56.0), Id::new("loop_on"), Sense::click()).secondary_clicked() {
            self.loop_a = None;
            self.loop_b = None;
            self.loop_on = false;
        }

        // Tono, velocidad y volumen
        let kx = bx + 132.0 + 40.0;
        let (old_s, old_v) = (self.semis, self.speed);
        Knob::new(&mut self.semis, -6.0, 6.0, 0.0, tr("TONO", "PITCH"), fmt_semis).bipolar().accent(col::PLAYER, true).show(ui, pos2(kx, cy));
        Knob::new(&mut self.speed, 0.5, 1.5, 1.0, tr("VELOCIDAD", "SPEED"), fmt_speed).bipolar().accent(col::PLAYER, true).show(ui, pos2(kx + 70.0, cy));
        if old_s != self.semis || old_v != self.speed {
            self.knob_changed = Instant::now();
        }
        Knob::new(&mut self.track_db, -40.0, 6.0, -6.0, tr("VOLUMEN", "VOLUME"), fmt_db_off40)
            .accent(col::PLAYER, true)
            .show(ui, pos2(kx + 140.0, cy));
    }

    fn recorder_unit(&mut self, ui: &mut Ui) {
        let mut fd = self.folded.contains("SR-RC1");
        let f = rack_unit(ui, UNIT_H, accent::REC, "SR-RC1", tr("GRABADOR", "RECORDER"), 17.0, None, Some(&mut fd));
        set_fold(&mut self.folded, "SR-RC1", fd);
        if f.folded {
            return;
        }
        let c = f.content;
        let cy = f.face.center().y;
        let p = ui.painter().clone();
        let recording = self.rec.is_some();

        // Botón REC grande
        let br = Rect::from_center_size(pos2(c.left() + 26.0, cy - 6.0), vec2(48.0, 40.0));
        if transport_button(ui, br, Icon::Rec, recording, accent::REC, Id::new("rec"))
            .on_hover_text(tr("Empezar / terminar la grabación", "Start / stop recording"))
            .clicked()
        {
            self.toggle_recording();
        }
        p.text(pos2(br.center().x, cy + 26.0), Align2::CENTER_CENTER, if recording { tr("PARAR", "STOP") } else { "REC" }, FontId::proportional(9.5), col::TEXT_DIM);

        // Display
        let lcd = Rect::from_min_size(pos2(c.left() + 66.0, cy - 32.0), vec2(270.0, 64.0));
        screen(&p, lcd, accent::REC);
        let red = rgb(255, 110, 110);
        if let Some(r) = &self.rec {
            let t = r.elapsed().as_secs_f64();
            let blink = (t * 2.0) as i64 % 2 == 0;
            led(&p, pos2(lcd.left() + 16.0, lcd.top() + 16.0), blink, accent::REC);
            p.text(lcd.left_top() + vec2(28.0, 16.0), Align2::LEFT_CENTER, format!("{}  {}", tr("GRABANDO", "RECORDING"), mmss(t)), FontId::monospace(13.0), red);
            let name = r.files.first().and_then(|f| f.file_name()).map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            p.text(lcd.left_top() + vec2(12.0, 36.0), Align2::LEFT_CENTER, truncate(&name, 38), FontId::monospace(10.0), rgb(170, 90, 90));
            let dropped = self.shared.rec.dropped.load(Relaxed);
            if dropped > 0 {
                p.text(lcd.left_top() + vec2(12.0, 51.0), Align2::LEFT_CENTER, format!("{} {dropped}", tr("bloques perdidos:", "dropped blocks:")), FontId::monospace(9.0), col::LED_YELLOW);
            }
        } else {
            let (txt, err) = self.rec_msg.clone().unwrap_or((tr("Listo para grabar", "Ready to record").into(), false));
            p.text(lcd.left_top() + vec2(12.0, 16.0), Align2::LEFT_CENTER, "STANDBY", FontId::monospace(13.0), rgb(150, 70, 70));
            let lines = wrap(&txt, 38);
            for (i, l) in lines.iter().take(2).enumerate() {
                p.text(
                    lcd.left_top() + vec2(12.0, 34.0 + i as f32 * 13.0),
                    Align2::LEFT_CENTER,
                    l,
                    FontId::monospace(10.0),
                    if err { col::LED_YELLOW } else { rgb(200, 120, 120) },
                );
            }
        }

        // Modo de grabación (se elige antes de grabar)
        let mx = lcd.right() + 20.0;
        let modes = [(RecMode::Mix, tr("VOZ + PISTA", "VOICE + TRACK")), (RecMode::Voice, tr("SOLO VOZ", "VOICE ONLY")), (RecMode::Separate, tr("SEPARADOS", "SEPARATE"))];
        for (i, (m, t)) in modes.iter().enumerate() {
            let r = Rect::from_min_size(pos2(mx, cy - 34.0 + i as f32 * 23.0), vec2(116.0, 20.0));
            let tip = match m {
                RecMode::Mix => tr("Un archivo con tu voz y la pista, como lo escuchás", "One file with your voice and the track, as you hear it"),
                RecMode::Voice => tr("Un archivo sólo con tu voz procesada", "One file with just your processed voice"),
                RecMode::Separate => tr("Dos archivos: voz y pista, para mezclarlos después", "Two files, voice and track, to mix later"),
            };
            let accent = if recording { col::OFF } else { accent::REC };
            if pill(ui, r, self.rec_mode == *m, t, accent, Id::new(("recmode", i))).on_hover_text(tip).clicked() && !recording {
                self.rec_mode = *m;
            }
        }
        let fr = Rect::from_min_size(pos2(mx + 128.0, cy - 11.0), vec2(96.0, 22.0));
        if pill(ui, fr, false, tr("CARPETA", "FOLDER"), accent::REC, Id::new("rec_folder"))
            .on_hover_text(recorder::folder().display().to_string())
            .clicked()
        {
            let dir = recorder::folder();
            let _ = std::fs::create_dir_all(&dir);
            let _ = std::process::Command::new("explorer").arg(dir).spawn();
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let dt = ctx.input(|i| i.stable_dt).min(0.1);
        self.zoom = ctx.zoom_factor();
        self.poll_track(ctx);
        self.read_meters(dt);
        self.update_tuner(dt);

        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(col::BG).inner_margin(egui::Margin::same(14.0)))
            .show(ctx, |ui| {
                rack_rails(ui.painter(), ui.max_rect().expand2(vec2(0.0, 14.0)));
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 10.0;
                    self.header(ui);
                    self.presets_unit(ui);
                    self.tuner_unit(ui);
                    self.gate_unit(ui);
                    self.eq_unit(ui);
                    self.comp_unit(ui);
                    self.deess_unit(ui);
                    self.sat_unit(ui);
                    self.dbl_unit(ui);
                    self.delay_unit(ui);
                    self.reverb_unit(ui);
                    self.player_unit(ui);
                    self.recorder_unit(ui);
                    ui.add_space(8.0);
                });
            });

        if let Ok(mut s) = self.shared.settings.lock() {
            *s = self.settings;
        }
        let tg = if self.track_db <= -39.5 { 0.0 } else { db_to_lin(self.track_db) };
        self.shared.track.gain.set(tg);
        ctx.request_repaint_after(Duration::from_millis(16));
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.stop_recording();
        self.engine = None;
        let mut folded: Vec<String> = self.folded.iter().cloned().collect();
        folded.sort();
        storage::save_state(&AppState {
            settings: self.settings,
            input: self.in_sel.clone(),
            output: self.out_sel.clone(),
            track_db: self.track_db,
            preset: self.preset_name.clone(),
            input_channel: self.input_channel,
            tuner_on: self.tuner_on,
            folded,
            zoom: self.zoom,
            rec_mode: self.rec_mode,
            lang: i18n::current().code().into(),
        });
    }
}

// ---------------------------------------------------------------- helpers

fn same_fx(a: &Settings, b: &Settings) -> bool {
    let mut a = *a;
    a.input_gain_db = b.input_gain_db;
    a.master_db = b.master_db;
    a == *b
}

fn truncate(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        s.to_string()
    } else {
        format!("{}…", s.chars().take(n - 1).collect::<String>())
    }
}

/// Parte un texto en líneas de hasta `n` caracteres (por palabras).
fn wrap(s: &str, n: usize) -> Vec<String> {
    let mut lines = vec![String::new()];
    for w in s.split(' ') {
        let cur = lines.last_mut().unwrap();
        if !cur.is_empty() && cur.chars().count() + 1 + w.chars().count() > n {
            lines.push(truncate(w, n));
        } else {
            if !cur.is_empty() {
                cur.push(' ');
            }
            cur.push_str(w);
        }
    }
    lines
}

/// Selector de idioma: banderas de Argentina (español) y Estados Unidos (inglés).
/// `right_top` es la esquina superior derecha del par de banderas.
fn lang_selector(ui: &mut Ui, right_top: Pos2) {
    let (w, h, gap) = (26.0, 17.0, 7.0);
    for (i, lang) in [i18n::Lang::Es, i18n::Lang::En].into_iter().enumerate() {
        let x = right_top.x - 2.0 * w - gap + i as f32 * (w + gap);
        let r = Rect::from_min_size(pos2(x, right_top.y), vec2(w, h));
        let name = if lang == i18n::Lang::Es { "Español" } else { "English" };
        let resp = ui.interact(r.expand(3.0), Id::new(("lang", i)), Sense::click()).on_hover_text(name);
        let active = i18n::current() == lang;
        let p = ui.painter();
        if active {
            p.rect_stroke(r.expand(2.5), 3.5, Stroke::new(1.5_f32, col::TEAL));
        }
        let alpha = if active { 1.0 } else if resp.hovered() { 0.8 } else { 0.38 };
        draw_flag(p, r, lang, alpha);
        if resp.clicked() && !active {
            i18n::set(lang);
        }
    }
}

fn draw_flag(p: &Painter, r: Rect, lang: i18n::Lang, alpha: f32) {
    let a = |c: Color32| c.gamma_multiply(alpha);
    let band = |y0: f32, hh: f32, c: Color32| {
        p.rect_filled(Rect::from_min_size(pos2(r.left(), y0), vec2(r.width(), hh)), 0.0, a(c));
    };
    match lang {
        i18n::Lang::Es => {
            // Argentina: celeste, blanco, celeste y el Sol de Mayo
            let hh = r.height() / 3.0;
            band(r.top(), hh, rgb(116, 172, 223));
            band(r.top() + hh, hh, Color32::WHITE);
            band(r.top() + 2.0 * hh, hh, rgb(116, 172, 223));
            p.circle_filled(r.center(), hh * 0.42, a(rgb(246, 180, 14)));
        }
        i18n::Lang::En => {
            // Estados Unidos: franjas rojas y blancas, cantón azul con estrellas
            let hh = r.height() / 7.0;
            for k in 0..7 {
                band(r.top() + k as f32 * hh, hh, if k % 2 == 0 { rgb(178, 34, 52) } else { Color32::WHITE });
            }
            let canton = Rect::from_min_size(r.min, vec2(r.width() * 0.44, hh * 4.0));
            p.rect_filled(canton, 0.0, a(rgb(60, 59, 110)));
            for (cx, cy) in [(0.2, 0.25), (0.5, 0.25), (0.8, 0.25), (0.35, 0.55), (0.65, 0.55), (0.2, 0.83), (0.5, 0.83), (0.8, 0.83)] {
                p.circle_filled(pos2(canton.left() + canton.width() * cx, canton.top() + canton.height() * cy), 0.6, a(Color32::WHITE));
            }
        }
    }
    p.rect_stroke(r, 1.0, Stroke::new(1.0_f32, Color32::from_black_alpha(150)));
}

fn mmss(secs: f64) -> String {
    let s = secs.max(0.0) as u64;
    format!("{:02}:{:02}", s / 60, s % 60)
}

fn fmt_semis(v: f32) -> String {
    match v.round() as i32 {
        0 => tr("original", "original").into(),
        n => format!("{n:+} {}", tr("semit.", "st")),
    }
}

fn fmt_speed(v: f32) -> String {
    format!("{:.0}%", (v * 20.0).round() * 5.0)
}

fn fmt_db_max(v: f32) -> String {
    format!("{} {v:.0} dB", tr("máx", "max"))
}

fn flat_button(t: &str, w: f32) -> egui::Button<'static> {
    egui::Button::new(RichText::new(t.to_string()).size(11.0).color(col::TEXT))
        .fill(rgb(52, 57, 67))
        .min_size(vec2(w, 22.0))
}

fn device_combo(ui: &mut Ui, id: &str, width: f32, sel: &mut Option<String>, list: &[String]) -> bool {
    let mut changed = false;
    let text = sel.clone().unwrap_or_else(|| tr("Predeterminado de Windows", "Windows default").into());
    let chars = (width / 6.8) as usize;
    egui::ComboBox::new(id, "").width(width).selected_text(truncate(&text, chars)).show_ui(ui, |ui| {
        if ui.selectable_label(sel.is_none(), tr("Predeterminado de Windows", "Windows default")).clicked() {
            *sel = None;
            changed = true;
        }
        for d in list {
            if ui.selectable_label(sel.as_deref() == Some(d.as_str()), d).clicked() {
                *sel = Some(d.clone());
                changed = true;
            }
        }
    });
    changed
}

/// Medidor de reducción de ganancia con escala y valor.
fn gr_block(p: &Painter, at: Pos2, w: f32, gr: f32, accent: Color32, on: bool) {
    let (mx, cy) = (at.x, at.y);
    p.text(pos2(mx, cy - 22.0), Align2::LEFT_CENTER, tr("REDUCCIÓN DE GANANCIA", "GAIN REDUCTION"), FontId::proportional(9.5), col::TEXT_DIM);
    gr_meter(p, Rect::from_min_size(pos2(mx, cy - 10.0), vec2(w, 9.0)), gr, if on { accent } else { col::OFF });
    for db in [0, 6, 12, 18, 24] {
        let x = mx + w * db as f32 / 24.0;
        p.text(pos2(x, cy + 10.0), Align2::CENTER_CENTER, format!("{db}"), FontId::monospace(8.5), col::TEXT_FAINT);
    }
    p.text(pos2(mx, cy + 26.0), Align2::LEFT_CENTER, format!("{gr:.1} dB"), FontId::monospace(10.0), if on { accent } else { col::TEXT_FAINT });
}

/// Color según el desvío: verde afinado, amarillo cerca, rojo lejos.
fn tune_color(cents: f32) -> Color32 {
    let c = cents.abs();
    if c < 5.0 {
        col::LED_GREEN
    } else if c < 15.0 {
        col::LED_YELLOW
    } else {
        col::LED_RED
    }
}

/// Pantalla del afinador: nota, gráfico de altura en el tiempo y medidor de cents.
fn tuner_display(p: &Painter, rect: Rect, tr: &tuner::PitchTracker, view: f32, hint: Option<&str>) {
    screen(p, rect, accent::TUNER);
    let reading = if hint.is_none() { tr.reading() } else { None };
    let lane_col = rgb(90, 110, 130);

    // ---- Nota (izquierda)
    let nb = Rect::from_min_size(rect.min + vec2(8.0, 8.0), vec2(96.0, rect.height() - 16.0));
    match reading {
        Some(r) => {
            let color = if r.live { tune_color(r.cents) } else { col::TEXT_FAINT };
            if r.in_tune && r.live {
                p.rect_filled(nb, 6.0, col::LED_GREEN.gamma_multiply(0.12));
                p.rect_stroke(nb, 6.0, Stroke::new(1.5_f32, col::LED_GREEN.gamma_multiply(0.7)));
            }
            let (sol, letter, oct) = tuner::note_name(r.note);
            let (name, alt) = if i18n::english() { (letter, "") } else { (sol, letter) };
            let cy = nb.center().y - 8.0;
            let size = if name.len() > 3 { 26.0 } else { 32.0 };
            let g = p.layout_no_wrap(name.to_string(), FontId::proportional(size), color);
            let gw = g.size().x + 12.0;
            let x0 = nb.center().x - gw / 2.0;
            p.galley(pos2(x0, cy - g.size().y / 2.0), g, color);
            p.text(pos2(x0 + gw - 10.0, cy + 8.0), Align2::LEFT_CENTER, format!("{oct}"), FontId::proportional(14.0), color);
            let sub = if r.in_tune && r.live {
                i18n::tr("AFINADO", "IN TUNE").to_string()
            } else if alt.is_empty() {
                String::new()
            } else {
                format!("{alt}{oct}")
            };
            p.text(
                pos2(nb.center().x, nb.bottom() - 12.0),
                Align2::CENTER_CENTER,
                sub,
                FontId::monospace(9.5),
                if r.in_tune && r.live { col::LED_GREEN } else { col::TEXT_DIM },
            );
        }
        None => {
            p.text(nb.center() - vec2(0.0, 8.0), Align2::CENTER_CENTER, "—", FontId::proportional(32.0), col::OFF);
        }
    }

    // ---- Medidor de cents (derecha): centro del vibrato + franja de oscilación
    let mr = Rect::from_min_max(pos2(rect.right() - 186.0, rect.top() + 8.0), pos2(rect.right() - 10.0, rect.bottom() - 8.0));
    let bar_y = mr.top() + 44.0;
    let xof = |c: f32| mr.left() + 8.0 + (c.clamp(-50.0, 50.0) + 50.0) / 100.0 * (mr.width() - 16.0);
    p.rect_filled(
        Rect::from_min_max(pos2(xof(-5.0), bar_y - 14.0), pos2(xof(5.0), bar_y + 6.0)),
        2.0,
        col::LED_GREEN.gamma_multiply(if reading.is_some_and(|r| r.in_tune && r.live) { 0.3 } else { 0.08 }),
    );
    for c in (-50..=50).step_by(10) {
        let x = xof(c as f32);
        let h = if c == 0 { 14.0 } else if c % 50 == 0 { 9.0 } else { 5.0 };
        p.line_segment([pos2(x, bar_y), pos2(x, bar_y - h)], Stroke::new(if c == 0 { 2.0_f32 } else { 1.0 }, lane_col));
    }
    for (c, t) in [(-50.0, "-50"), (0.0, "0"), (50.0, "+50")] {
        p.text(pos2(xof(c), bar_y + 12.0), Align2::CENTER_CENTER, t, FontId::monospace(8.5), lane_col);
    }
    if let Some(r) = reading {
        let color = if r.live { tune_color(r.cents) } else { col::TEXT_FAINT };
        // franja: cuánto oscila la voz (vibrato)
        let band = Rect::from_min_max(pos2(xof(r.lo), bar_y - 12.0), pos2(xof(r.hi).max(xof(r.lo) + 2.0), bar_y + 4.0));
        p.rect_filled(band, 3.0, color.gamma_multiply(0.18));
        let x = xof(r.cents);
        p.line_segment([pos2(x, bar_y + 6.0), pos2(x, bar_y - 18.0)], Stroke::new(8.0_f32, color.gamma_multiply(0.2)));
        p.line_segment([pos2(x, bar_y + 6.0), pos2(x, bar_y - 18.0)], Stroke::new(2.5_f32, color));
        let verdict = if r.cents < -5.0 {
            i18n::tr("BAJO", "FLAT")
        } else if r.cents > 5.0 {
            i18n::tr("ALTO", "SHARP")
        } else {
            i18n::tr("JUSTO", "IN TUNE")
        };
        p.text(pos2(mr.left() + 8.0, mr.top() + 10.0), Align2::LEFT_CENTER, format!("{:+.0} ¢", r.cents.round() + 0.0).replace("+0 ", "0 ").replace("-0 ", "0 "), FontId::monospace(15.0), color);
        p.text(pos2(mr.right() - 8.0, mr.top() + 10.0), Align2::RIGHT_CENTER, verdict, FontId::proportional(11.0), color);
        p.text(
            pos2(mr.center().x, mr.bottom() - 8.0),
            Align2::CENTER_CENTER,
            format!("{:.1} Hz · vibrato ±{:.0} ¢", r.freq, (r.hi - r.lo) / 2.0),
            FontId::monospace(9.0),
            col::TEXT_DIM,
        );
    }

    // ---- Gráfico de altura en el tiempo (centro)
    let gr = Rect::from_min_max(pos2(nb.right() + 10.0, rect.top() + 8.0), pos2(mr.left() - 12.0, rect.bottom() - 8.0));
    p.rect_filled(gr, 3.0, Color32::from_black_alpha(28));
    let span = 7.0; // semitonos visibles
    let px = gr.height() / span;
    let yof = |m: f32| gr.center().y - (m - view) * px;
    let gp = p.with_clip_rect(gr);
    let cur = reading.map(|r| r.note);
    let lo = (view - span / 2.0).floor() as i32;
    let hi = (view + span / 2.0).ceil() as i32;
    for n in lo..=hi {
        let y = yof(n as f32);
        let black = matches!(n.rem_euclid(12), 1 | 3 | 6 | 8 | 10);
        let band = Rect::from_min_max(pos2(gr.left(), y - px / 2.0), pos2(gr.right(), y + px / 2.0));
        if Some(n) == cur {
            gp.rect_filled(band, 0.0, accent::TUNER.gamma_multiply(0.08));
        } else if black {
            gp.rect_filled(band, 0.0, Color32::from_black_alpha(50));
        }
        gp.line_segment([pos2(gr.left() + 30.0, y), pos2(gr.right(), y)], Stroke::new(1.0_f32, rgb(32, 40, 50)));
        let (sol, letter, oct) = tuner::note_name(n);
        let name = if i18n::english() { letter } else { sol };
        gp.text(
            pos2(gr.left() + 5.0, y),
            Align2::LEFT_CENTER,
            format!("{name}{oct}"),
            FontId::monospace(8.5),
            if Some(n) == cur { accent::TUNER } else { rgb(70, 86, 104) },
        );
    }
    // marcas de segundos
    let now = tr.t;
    let x_of_t = |t: f64| gr.right() - ((now - t) / tuner::HISTORY_SECS) as f32 * (gr.width() - 30.0);
    for s in 1..5 {
        let x = x_of_t(now - s as f64);
        gp.line_segment([pos2(x, gr.top()), pos2(x, gr.bottom())], Stroke::new(1.0_f32, Color32::from_white_alpha(6)));
    }
    // trazo: verde donde el centro del vibrato está a menos de 10 cents de una nota
    if hint.is_none() {
        let mut prev: Option<(Pos2, f32)> = None;
        let mut avg: Option<f32> = None;
        for (t, m) in &tr.history {
            match m {
                Some(m) => {
                    let pt = pos2(x_of_t(*t), yof(*m));
                    let a = match avg {
                        Some(a) if (m - a).abs() < 0.8 => a + (m - a) * 0.07,
                        _ => *m,
                    };
                    avg = Some(a);
                    let dev = (a - a.round()).abs() * 100.0;
                    if let Some((pp, _)) = prev {
                        let c = if dev < 10.0 { col::LED_GREEN } else { rgb(150, 172, 198) };
                        gp.line_segment([pp, pt], Stroke::new(5.0_f32, c.gamma_multiply(0.12)));
                        gp.line_segment([pp, pt], Stroke::new(2.0_f32, c));
                    }
                    prev = Some((pt, dev));
                }
                None => {
                    prev = None;
                    avg = None;
                }
            }
        }
        if let Some((pt, _)) = prev {
            gp.circle_filled(pt, 3.5, col::TEXT);
        }
    }
    if let Some(h) = hint {
        p.text(gr.center(), Align2::CENTER_CENTER, h, FontId::proportional(11.0), col::TEXT_FAINT);
    } else if tr.history.iter().all(|(_, m)| m.is_none()) {
        p.text(gr.center(), Align2::CENTER_CENTER, i18n::tr("Cantá una nota sostenida…", "Sing a sustained note…"), FontId::proportional(11.0), col::TEXT_FAINT);
    }
}

fn sat_curve(p: &Painter, rect: Rect, drive: f32, on: bool) {
    screen(p, rect, accent::SAT);
    let inner = rect.shrink(8.0);
    let accent = if on { accent::SAT } else { col::OFF };
    let c = inner.center();
    p.line_segment([pos2(inner.left(), c.y), pos2(inner.right(), c.y)], Stroke::new(1.0_f32, rgb(40, 26, 30)));
    p.line_segment([pos2(c.x, inner.top()), pos2(c.x, inner.bottom())], Stroke::new(1.0_f32, rgb(40, 26, 30)));
    p.line_segment([inner.left_bottom(), inner.right_top()], Stroke::new(1.0_f32, rgb(52, 34, 40)));
    let g = db_to_lin(drive * 24.0);
    let bias: f32 = 0.3;
    let shape = |v: f32| (v * g + bias).tanh() - bias.tanh();
    let norm = 0.25 / shape(0.25);
    let pts: Vec<Pos2> = (0..=60)
        .map(|i| {
            let x = -1.0 + 2.0 * i as f32 / 60.0;
            let y = (shape(x) * norm).clamp(-1.2, 1.2) / 1.2;
            pos2(c.x + x * inner.width() * 0.5, c.y - y * inner.height() * 0.5)
        })
        .collect();
    p.add(Shape::line(pts.clone(), Stroke::new(5.0_f32, accent.gamma_multiply(0.16))));
    p.add(Shape::line(pts, Stroke::new(1.7_f32, accent)));
}

fn stereo_display(p: &Painter, rect: Rect, width: f32, mix: f32, on: bool) {
    screen(p, rect, accent::DBL);
    let accent = if on { accent::DBL } else { col::OFF };
    let c = rect.center();
    p.text(pos2(rect.left() + 10.0, rect.top() + 10.0), Align2::LEFT_CENTER, "L", FontId::monospace(9.0), col::TEXT_FAINT);
    p.text(pos2(rect.right() - 10.0, rect.top() + 10.0), Align2::RIGHT_CENTER, "R", FontId::monospace(9.0), col::TEXT_FAINT);
    // Voz original en el centro y las dos copias abiertas según el ancho.
    let spread = width * (rect.width() * 0.5 - 22.0);
    let r_main = 9.0;
    p.circle_filled(c, r_main, col::TEXT.gamma_multiply(0.85));
    let rc = 5.0 + 7.0 * mix;
    for dir in [-1.0, 1.0] {
        let pc = pos2(c.x + dir * spread, c.y);
        p.circle_filled(pc, rc + 4.0, accent.gamma_multiply(0.15));
        p.circle_filled(pc, rc, accent.gamma_multiply(0.5 + 0.5 * mix));
    }
}

fn eq_curve(p: &Painter, rect: Rect, s: &Settings, on: bool) {
    screen(p, rect, col::EQ);
    let inner = rect.shrink2(vec2(6.0, 6.0));
    let ymap = |db: f32| inner.center().y - (db / 18.0).clamp(-1.0, 1.0) * inner.height() * 0.5;
    let xmap = |f: f32| inner.left() + (f / 20.0).ln() / 1000f32.ln() * inner.width();
    for db in [-12.0, 0.0, 12.0] {
        let y = ymap(db);
        let c = if db == 0.0 { rgb(52, 46, 30) } else { rgb(30, 28, 22) };
        p.line_segment([pos2(inner.left(), y), pos2(inner.right(), y)], Stroke::new(1.0_f32, c));
    }
    for (f, t) in [(100.0, "100"), (1000.0, "1k"), (10000.0, "10k")] {
        let x = xmap(f);
        p.line_segment([pos2(x, inner.top()), pos2(x, inner.bottom())], Stroke::new(1.0_f32, rgb(30, 28, 22)));
        p.text(pos2(x + 3.0, inner.bottom() - 4.0), Align2::LEFT_CENTER, t, FontId::monospace(8.0), rgb(110, 92, 50));
    }

    let mut bank = [Biquad::default(); 4];
    configure_eq(&mut bank, s, 48000.0);
    let n = 96;
    let pts: Vec<_> = (0..=n)
        .map(|i| {
            let t = i as f32 / n as f32;
            let f = 20.0 * 1000f32.powf(t);
            let mut db = 0.0;
            if on {
                if s.eq_hpf {
                    db += bank[0].magnitude_db(f, 48000.0);
                }
                db += bank[1..].iter().map(|b| b.magnitude_db(f, 48000.0)).sum::<f32>();
            }
            pos2(inner.left() + t * inner.width(), ymap(db))
        })
        .collect();
    let accent = if on { col::EQ } else { col::OFF };

    let zero = ymap(0.0);
    let mut mesh = Mesh::default();
    let fill = accent.gamma_multiply(0.13);
    for (i, pt) in pts.iter().enumerate() {
        mesh.colored_vertex(*pt, fill);
        mesh.colored_vertex(pos2(pt.x, zero), fill);
        if i > 0 {
            let k = (2 * i) as u32;
            mesh.add_triangle(k - 2, k - 1, k);
            mesh.add_triangle(k - 1, k + 1, k);
        }
    }
    p.add(Shape::mesh(mesh));
    p.add(Shape::line(pts.clone(), Stroke::new(5.0_f32, accent.gamma_multiply(0.16))));
    p.add(Shape::line(pts, Stroke::new(1.7_f32, accent)));
}

fn reverb_display(p: &Painter, rect: Rect, s: &Settings, on: bool) {
    screen(p, rect, col::VERB);
    let accent = if on { col::VERB } else { col::OFF };
    let inner = rect.shrink2(vec2(10.0, 8.0));
    // Respuesta al impulso estilizada: pre-delay, reflexiones tempranas y cola.
    let total_s = 0.3 + s.reverb_size * 3.2;
    let pre_x = inner.left() + (s.reverb_predelay_ms / 1000.0 / total_s) * inner.width();
    p.line_segment([pos2(inner.left(), inner.bottom()), pos2(pre_x, inner.bottom())], Stroke::new(1.0_f32, accent.gamma_multiply(0.4)));
    let n = 56;
    let w = (inner.right() - pre_x) / n as f32;
    let decay = 1.6 + (1.0 - s.reverb_size) * 4.5;
    let level = 0.55 + 0.45 * s.reverb_mix.min(1.0);
    for i in 0..n {
        let t = i as f32 / n as f32;
        let jitter = ((i * 7919) % 13) as f32 / 13.0;
        let amp = (-decay * t).exp() * (0.6 + 0.4 * jitter) * level;
        let h = amp * inner.height();
        let x = pre_x + i as f32 * w;
        let shade = 1.0 - s.reverb_damp * t * 0.9;
        p.rect_filled(
            Rect::from_min_max(pos2(x, inner.bottom() - h), pos2(x + (w - 1.0).max(1.0), inner.bottom())),
            0.0,
            accent.gamma_multiply(0.25 + 0.75 * shade),
        );
    }
    p.text(
        pos2(rect.right() - 8.0, rect.top() + 9.0),
        Align2::RIGHT_CENTER,
        format!("~{:.1} s", total_s),
        FontId::monospace(9.0),
        accent.gamma_multiply(0.8),
    );
}

fn setup_style(ctx: &egui::Context) {
    let mut v = egui::Visuals::dark();
    v.panel_fill = col::BG;
    v.window_fill = rgb(30, 34, 41);
    v.extreme_bg_color = rgb(10, 12, 15);
    v.faint_bg_color = rgb(26, 29, 35);
    {
        let w = &mut v.widgets;
        for wv in [&mut w.noninteractive, &mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] {
            wv.rounding = egui::Rounding::same(3.0);
        }
        w.inactive.weak_bg_fill = rgb(20, 23, 28);
        w.inactive.bg_fill = rgb(20, 23, 28);
        w.inactive.bg_stroke = Stroke::new(1.0_f32, rgb(72, 80, 93));
        w.inactive.fg_stroke = Stroke::new(1.0_f32, rgb(210, 213, 220));
        w.hovered.weak_bg_fill = rgb(34, 38, 46);
        w.hovered.bg_fill = rgb(34, 38, 46);
        w.hovered.bg_stroke = Stroke::new(1.0_f32, rgb(120, 130, 148));
        w.active.weak_bg_fill = rgb(42, 47, 56);
        w.open.weak_bg_fill = rgb(34, 38, 46);
    }
    v.selection.bg_fill = rgb(46, 92, 96);
    v.selection.stroke = Stroke::new(1.0_f32, rgb(240, 240, 245));
    ctx.set_visuals(v);
}
