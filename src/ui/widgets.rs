//! Widgets dibujados a mano con estética de rack de estudio oscuro:
//! perillas con anillo LED, botones de encendido, medidores de segmentos, tornillos y paneles.

use eframe::egui::{
    self, pos2, vec2, Align2, Color32, CursorIcon, FontId, Id, Mesh, Painter, Pos2, Rect, Response, Sense, Shape,
    Stroke, Ui,
};
use std::f32::consts::PI;

pub const fn rgb(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

pub mod col {
    use super::rgb;
    use eframe::egui::Color32;
    pub const BG: Color32 = rgb(12, 14, 18);
    pub const TEXT: Color32 = rgb(230, 234, 240);
    pub const TEXT_DIM: Color32 = rgb(142, 150, 163);
    pub const TEXT_FAINT: Color32 = rgb(92, 100, 113);
    pub const OFF: Color32 = rgb(86, 93, 104);
    /// Turquesa de las pantallas y medidores.
    pub const TEAL: Color32 = rgb(70, 226, 210);

    pub const MASTER: Color32 = rgb(236, 238, 244);
    pub const GATE: Color32 = rgb(46, 214, 190);
    pub const EQ: Color32 = rgb(255, 186, 40);
    pub const COMP: Color32 = rgb(255, 110, 64);
    pub const DELAY: Color32 = rgb(80, 170, 255);
    pub const VERB: Color32 = rgb(176, 120, 255);
    pub const PLAYER: Color32 = rgb(90, 230, 150);

    pub const LED_GREEN: Color32 = rgb(60, 226, 120);
    pub const LED_YELLOW: Color32 = rgb(255, 210, 60);
    pub const LED_RED: Color32 = rgb(255, 72, 72);
}

// ---------------------------------------------------------------- utilidades de dibujo

pub fn gradient_v(p: &Painter, rect: Rect, top: Color32, bottom: Color32) {
    let mut mesh = Mesh::default();
    mesh.colored_vertex(rect.left_top(), top);
    mesh.colored_vertex(rect.right_top(), top);
    mesh.colored_vertex(rect.right_bottom(), bottom);
    mesh.colored_vertex(rect.left_bottom(), bottom);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    p.add(Shape::mesh(mesh));
}

/// Degradé horizontal en tres tramos (borde, centro, borde): da volumen a piezas cilíndricas.
pub fn gradient_h3(p: &Painter, rect: Rect, edge_l: Color32, mid: Color32, edge_r: Color32) {
    let mut mesh = Mesh::default();
    let xm = rect.center().x;
    for (x, c) in [(rect.left(), edge_l), (xm, mid), (rect.right(), edge_r)] {
        mesh.colored_vertex(pos2(x, rect.top()), c);
        mesh.colored_vertex(pos2(x, rect.bottom()), c);
    }
    for i in 0..2u32 {
        let k = i * 2;
        mesh.add_triangle(k, k + 1, k + 2);
        mesh.add_triangle(k + 1, k + 3, k + 2);
    }
    p.add(Shape::mesh(mesh));
}

/// Círculo con degradé vertical (luz arriba, sombra abajo).
pub fn circle_gradient(p: &Painter, c: Pos2, r: f32, top: Color32, bottom: Color32) {
    let mut mesh = Mesh::default();
    let lerp = |t: f32| {
        let t = t.clamp(0.0, 1.0);
        let m = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t) as u8;
        Color32::from_rgb(m(top.r(), bottom.r()), m(top.g(), bottom.g()), m(top.b(), bottom.b()))
    };
    mesh.colored_vertex(c, lerp(0.5));
    let n = 40;
    for i in 0..=n {
        let a = i as f32 / n as f32 * 2.0 * PI;
        let pt = c + vec2(a.cos(), a.sin()) * r;
        mesh.colored_vertex(pt, lerp((pt.y - (c.y - r)) / (2.0 * r)));
        if i > 0 {
            mesh.add_triangle(0, i, i + 1);
        }
    }
    p.add(Shape::mesh(mesh));
}

pub fn arc_points(c: Pos2, r: f32, a0: f32, a1: f32) -> Vec<Pos2> {
    let n = ((a1 - a0).abs() * r / 2.5).ceil().max(2.0) as usize;
    (0..=n)
        .map(|i| {
            let a = a0 + (a1 - a0) * i as f32 / n as f32;
            c + vec2(a.cos(), a.sin()) * r
        })
        .collect()
}

/// Tornillo de rack sobre la oreja cromada.
pub fn screw(p: &Painter, c: Pos2) {
    p.circle_filled(c, 6.6, Color32::from_black_alpha(70));
    p.circle_filled(c + vec2(0.0, 0.8), 5.6, Color32::from_black_alpha(120));
    circle_gradient(p, c, 5.5, rgb(206, 210, 218), rgb(92, 97, 106));
    circle_gradient(p, c, 4.2, rgb(118, 123, 133), rgb(178, 183, 192));
    let d = 2.8;
    let s = Stroke::new(1.5_f32, rgb(40, 43, 50));
    p.line_segment([c + vec2(-d, -d), c + vec2(d, d)], s);
    p.line_segment([c + vec2(-d, d), c + vec2(d, -d)], s);
}

pub fn led(p: &Painter, c: Pos2, on: bool, color: Color32) {
    if on {
        p.circle_filled(c, 7.0, color.gamma_multiply(0.12));
        p.circle_filled(c, 4.8, color.gamma_multiply(0.3));
        p.circle_filled(c, 3.2, color);
        p.circle_filled(c + vec2(-0.8, -0.8), 1.1, Color32::from_white_alpha(170));
    } else {
        p.circle_filled(c, 3.4, rgb(12, 12, 14));
        p.circle_filled(c, 3.0, color.gamma_multiply(0.18));
    }
}

// ---------------------------------------------------------------- Unidad de rack

pub struct UnitFrame {
    pub face: Rect,
    pub content: Rect,
    /// La unidad está plegada: el llamador no debe dibujar controles.
    pub folded: bool,
}

pub const EAR_W: f32 = 30.0;
const LABEL_W: f32 = 172.0;
pub const FOLDED_H: f32 = 40.0;

/// Triángulo de plegado (▸ plegado, ▾ desplegado).
fn chevron(p: &Painter, c: Pos2, folded: bool, color: Color32) {
    let s = 4.0;
    let pts = if folded {
        vec![c + vec2(-s * 0.6, -s), c + vec2(s * 0.8, 0.0), c + vec2(-s * 0.6, s)]
    } else {
        vec![c + vec2(-s, -s * 0.6), c + vec2(s, -s * 0.6), c + vec2(0.0, s * 0.8)]
    };
    p.add(Shape::convex_polygon(pts, color, Stroke::NONE));
}

/// Dibuja una unidad de rack (orejas con tornillos, frente cepillado, nombre y botón de encendido)
/// y devuelve el área libre para los controles. Con `fold`, un clic en el nombre la pliega.
#[allow(clippy::too_many_arguments)]
pub fn rack_unit(
    ui: &mut Ui,
    height: f32,
    accent: Color32,
    code: &str,
    name: &str,
    name_size: f32,
    power: Option<(&mut bool, &str, &str)>,
    fold: Option<&mut bool>,
) -> UnitFrame {
    let folded = fold.as_ref().is_some_and(|f| **f);
    let height = if folded { FOLDED_H } else { height };
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(w, height), Sense::hover());
    let p = ui.painter().clone();

    p.rect_filled(rect.translate(vec2(0.0, 5.0)), 4.0, Color32::from_black_alpha(110));

    let le = Rect::from_min_max(rect.min, pos2(rect.left() + EAR_W, rect.bottom()));
    let re = Rect::from_min_max(pos2(rect.right() - EAR_W, rect.top()), rect.max);
    for e in [le, re] {
        // oreja de aluminio cromado: brillo en el centro, sombra en los bordes
        gradient_h3(&p, e, rgb(118, 123, 132), rgb(206, 210, 217), rgb(104, 109, 118));
        gradient_v(&p, e, Color32::from_white_alpha(18), Color32::from_black_alpha(40));
        p.rect_stroke(e, 1.5, Stroke::new(1.0_f32, rgb(28, 31, 36)));
        p.line_segment([e.left_top() + vec2(1.0, 1.0), e.right_top() + vec2(-1.0, 1.0)], Stroke::new(1.0_f32, rgb(232, 235, 240)));
        if folded {
            screw(&p, e.center());
        } else {
            screw(&p, pos2(e.center().x, e.top() + 15.0));
            screw(&p, pos2(e.center().x, e.bottom() - 15.0));
        }
    }

    let face = Rect::from_min_max(pos2(le.right(), rect.top()), pos2(re.left(), rect.bottom()));
    // frente de acero azulado con textura cepillada
    gradient_v(&p, face, rgb(47, 52, 61), rgb(30, 34, 41));
    let mut y = face.top() + 2.0;
    let mut k = 0u32;
    while y < face.bottom() - 1.0 {
        let a = if k % 3 == 0 { 7 } else { 3 };
        p.line_segment([pos2(face.left(), y), pos2(face.right(), y)], Stroke::new(1.0_f32, Color32::from_white_alpha(a)));
        y += 2.0;
        k += 1;
    }
    p.line_segment([face.left_top(), face.right_top()], Stroke::new(1.0_f32, rgb(96, 104, 118)));
    p.line_segment(
        [face.left_top() + vec2(0.0, 1.0), face.right_top() + vec2(0.0, 1.0)],
        Stroke::new(1.0_f32, Color32::from_white_alpha(10)),
    );
    p.line_segment([face.left_bottom(), face.right_bottom()], Stroke::new(1.0_f32, rgb(10, 12, 15)));
    p.line_segment([le.right_top(), le.right_bottom()], Stroke::new(1.0_f32, rgb(14, 16, 20)));
    p.line_segment([re.left_top(), re.left_bottom()], Stroke::new(1.0_f32, rgb(14, 16, 20)));

    // franja de color de la unidad
    let stripe = Rect::from_min_size(face.min + vec2(0.0, 8.0), vec2(3.0, height - 16.0));
    p.rect_filled(stripe.expand(2.0), 2.0, accent.gamma_multiply(0.12));
    p.rect_filled(stripe, 1.0, accent);

    // Zona de título: clic para plegar/desplegar
    let has_fold = fold.is_some();
    let title_rect = if folded {
        Rect::from_min_max(face.min, pos2(face.left() + LABEL_W, face.bottom()))
    } else {
        Rect::from_min_max(face.min, pos2(face.left() + LABEL_W, face.top() + 50.0))
    };
    let mut title_hover = false;
    if let Some(f) = fold {
        let r = ui.interact(title_rect, Id::new(("fold", code)), Sense::click());
        title_hover = r.hovered();
        if r.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if r.on_hover_text(if *f { "Desplegar" } else { "Plegar" }).clicked() {
            *f = !*f;
        }
    }
    let chev_col = if title_hover { col::TEXT } else { col::TEXT_FAINT };

    if folded {
        let cy = face.center().y;
        chevron(&p, pos2(face.left() + 16.0, cy), true, chev_col);
        p.text(pos2(face.left() + 28.0, cy), Align2::LEFT_CENTER, name, FontId::proportional(14.0), col::TEXT);
    } else {
        let tx = if has_fold { 28.0 } else { 18.0 };
        if has_fold {
            chevron(&p, pos2(face.left() + 16.0, face.top() + 17.0), false, chev_col);
        }
        p.text(face.min + vec2(tx, 17.0), Align2::LEFT_CENTER, code, FontId::monospace(9.5), col::TEXT_FAINT);
        p.text(face.min + vec2(17.0, 17.0 + name_size + 2.0), Align2::LEFT_CENTER, name, FontId::proportional(name_size), col::TEXT);
    }

    if let Some((on, on_txt, off_txt)) = power {
        let (bc, size) = if folded {
            (pos2(face.left() + LABEL_W + 30.0, face.center().y), 20.0)
        } else {
            (pos2(face.left() + 31.0, face.bottom() - 24.0), 24.0)
        };
        let br = Rect::from_center_size(bc, vec2(size, size));
        power_button(ui, br, on, accent, Id::new(("power", code)));
        led(&p, pos2(br.right() + 13.0, bc.y), *on, accent);
        p.text(
            pos2(br.right() + 23.0, bc.y),
            Align2::LEFT_CENTER,
            if *on { on_txt } else { off_txt },
            FontId::proportional(10.0),
            if *on { accent } else { col::TEXT_FAINT },
        );
    }

    let dx = face.left() + LABEL_W;
    p.line_segment([pos2(dx, face.top() + 8.0), pos2(dx, face.bottom() - 8.0)], Stroke::new(1.0_f32, rgb(16, 18, 22)));
    p.line_segment(
        [pos2(dx + 1.0, face.top() + 8.0), pos2(dx + 1.0, face.bottom() - 8.0)],
        Stroke::new(1.0_f32, rgb(70, 77, 90)),
    );

    let vx = face.right() - 66.0;

    // Unidad plegada: ranuras y una onda grabadas en el metal, como un panel ciego.
    if folded {
        let cy = face.center().y;
        let x0 = dx + 150.0;
        let x1 = vx - 20.0;
        let engrave = |a: Pos2, b: Pos2| {
            p.line_segment([a, b], Stroke::new(1.2_f32, rgb(18, 20, 25)));
            p.line_segment([a + vec2(0.0, 1.0), b + vec2(0.0, 1.0)], Stroke::new(1.0_f32, rgb(66, 73, 86)));
        };
        if x1 - x0 > 240.0 {
            for dy in [-3.0, 3.0] {
                engrave(pos2(x0, cy + dy), pos2(x0 + 58.0, cy + dy));
                engrave(pos2(x1 - 150.0, cy + dy), pos2(x1, cy + dy));
            }
            let (wa, wb) = (x0 + 76.0, x1 - 168.0);
            let pts: Vec<Pos2> = (0..=((wb - wa) / 3.0) as usize)
                .map(|i| {
                    let x = wa + i as f32 * 3.0;
                    let t = (x - wa) / (wb - wa);
                    let env = (t * PI).sin();
                    pos2(x, cy + (x * 0.05).sin() * 3.5 * env)
                })
                .collect();
            p.add(Shape::line(pts.clone(), Stroke::new(1.4_f32, rgb(18, 20, 25))));
            p.add(Shape::line(pts.iter().map(|q| *q + vec2(0.0, 1.0)).collect(), Stroke::new(1.0_f32, rgb(62, 69, 82))));
        }
    }

    // rejillas de ventilación
    let n = ((height - 26.0) / 10.0).floor().clamp(1.0, 7.0) as usize;
    let vy0 = face.center().y - (n as f32 * 10.0) / 2.0 + 3.0;
    for i in 0..n {
        let r = Rect::from_min_size(pos2(vx, vy0 + i as f32 * 10.0), vec2(44.0, 4.0));
        p.rect_filled(r, 2.0, rgb(9, 10, 13));
        p.line_segment([r.left_bottom() + vec2(2.0, 1.0), r.right_bottom() + vec2(-2.0, 1.0)], Stroke::new(1.0_f32, rgb(74, 81, 95)));
    }

    UnitFrame { face, content: Rect::from_min_max(pos2(dx + 18.0, face.top()), pos2(vx - 16.0, face.bottom())), folded }
}

/// Postes del rack (detrás de las unidades).
pub fn rack_rails(p: &Painter, area: Rect) {
    for x in [area.left(), area.right() - EAR_W] {
        let r = Rect::from_min_max(pos2(x, area.top()), pos2(x + EAR_W, area.bottom()));
        gradient_h3(p, r, rgb(26, 29, 34), rgb(44, 48, 55), rgb(24, 27, 32));
        let mut y = r.top() + 6.0;
        while y < r.bottom() {
            p.rect_filled(Rect::from_center_size(pos2(r.center().x, y), vec2(7.0, 5.0)), 1.0, rgb(8, 9, 11));
            y += 16.0;
        }
    }
}

// ---------------------------------------------------------------- Perilla

pub type Fmt = fn(f32) -> String;

pub struct Knob<'a> {
    value: &'a mut f32,
    min: f32,
    max: f32,
    default: f32,
    log: bool,
    bipolar: bool,
    label: &'a str,
    fmt: Fmt,
    accent: Color32,
    active: bool,
    size: f32,
}

const A0: f32 = 0.75 * PI;
const SWEEP: f32 = 1.5 * PI;

impl<'a> Knob<'a> {
    pub fn new(value: &'a mut f32, min: f32, max: f32, default: f32, label: &'a str, fmt: Fmt) -> Self {
        Self { value, min, max, default, log: false, bipolar: false, label, fmt, accent: col::EQ, active: true, size: 42.0 }
    }
    pub fn log(mut self) -> Self {
        self.log = true;
        self
    }
    pub fn bipolar(mut self) -> Self {
        self.bipolar = true;
        self
    }
    pub fn accent(mut self, c: Color32, active: bool) -> Self {
        self.accent = c;
        self.active = active;
        self
    }
    pub fn size(mut self, s: f32) -> Self {
        self.size = s;
        self
    }

    /// Arrastrar en vertical cambia el valor (Shift = ajuste fino), la rueda también,
    /// y doble clic vuelve al valor por defecto.
    pub fn show(self, ui: &mut Ui, center: Pos2) -> Response {
        let size = self.size;
        let rect = Rect::from_center_size(center, vec2(size + 22.0, size + 36.0));
        let id = Id::new(("knob", &*self.value as *const f32 as usize));
        let mut resp = ui.interact(rect, id, Sense::click_and_drag());

        let (min, max, log) = (self.min, self.max, self.log);
        let to_norm = |v: f32| if log { (v / min).ln() / (max / min).ln() } else { (v - min) / (max - min) };
        let from_norm = |n: f32| if log { min * (max / min).powf(n) } else { min + n * (max - min) };

        let old = *self.value;
        let mut n = to_norm(old).clamp(0.0, 1.0);
        if resp.dragged() {
            let k = if ui.input(|i| i.modifiers.shift) { 0.0012 } else { 0.005 };
            n = (n - resp.drag_delta().y * k).clamp(0.0, 1.0);
            *self.value = from_norm(n);
        }
        if resp.hovered() {
            let sd = ui.input(|i| i.smooth_scroll_delta.y);
            if sd != 0.0 {
                n = (n + sd * 0.0015).clamp(0.0, 1.0);
                *self.value = from_norm(n);
                ui.input_mut(|i| i.smooth_scroll_delta = egui::Vec2::ZERO);
            }
        }
        if resp.double_clicked() {
            *self.value = self.default;
            n = to_norm(self.default).clamp(0.0, 1.0);
        }
        if *self.value != old {
            resp.mark_changed();
        }
        let hot = resp.hovered() || resp.dragged();
        if hot {
            ui.ctx().set_cursor_icon(CursorIcon::ResizeVertical);
        }

        // ---- dibujo
        let p = ui.painter();
        let c = pos2(rect.center().x, rect.top() + 4.0 + size * 0.5);
        let r = size * 0.5;
        let accent = if self.active { self.accent } else { col::OFF };

        // marcas de escala
        for i in 0..=10 {
            let a = A0 + SWEEP * i as f32 / 10.0;
            let d = vec2(a.cos(), a.sin());
            p.line_segment([c + d * (r + 3.5), c + d * (r + 6.0)], Stroke::new(1.0_f32, rgb(84, 92, 106)));
        }
        // canal del anillo
        p.add(Shape::line(arc_points(c, r, A0, A0 + SWEEP), Stroke::new(4.5_f32, rgb(14, 16, 20))));
        let (na, nb) = if self.bipolar { (n.min(0.5), n.max(0.5)) } else { (0.0, n) };
        if nb - na > 0.003 {
            let pts = arc_points(c, r, A0 + SWEEP * na, A0 + SWEEP * nb);
            if self.active {
                p.add(Shape::line(pts.clone(), Stroke::new(10.0_f32, accent.gamma_multiply(0.16))));
            }
            p.add(Shape::line(pts, Stroke::new(3.5_f32, accent)));
        }

        // cuerpo: tapa de aluminio cepillado con borde oscuro
        let br = r - 6.5;
        p.circle_filled(c + vec2(0.0, 3.0), br + 1.5, Color32::from_black_alpha(150));
        circle_gradient(p, c, br + 1.0, rgb(70, 76, 87), rgb(18, 20, 25));
        let (top, bottom) = if self.active {
            (rgb(226, 230, 236), rgb(116, 122, 132))
        } else {
            (rgb(150, 155, 164), rgb(82, 87, 96))
        };
        circle_gradient(p, c, br - 1.5, top, bottom);
        // cepillado concéntrico y brillo
        for (k, rr) in [0.25f32, 0.42, 0.58, 0.74, 0.88].iter().enumerate() {
            let col = if k % 2 == 0 { Color32::from_white_alpha(22) } else { Color32::from_black_alpha(16) };
            p.circle_stroke(c, (br - 1.5) * rr, Stroke::new(1.0_f32, col));
        }
        p.add(Shape::line(arc_points(c, br - 2.5, PI * 1.1, PI * 1.9), Stroke::new(1.2_f32, Color32::from_white_alpha(90))));
        if hot {
            p.circle_stroke(c, br + 1.0, Stroke::new(1.2_f32, accent.gamma_multiply(0.7)));
        }

        // indicador grabado
        let a = A0 + SWEEP * n;
        let d = vec2(a.cos(), a.sin());
        p.line_segment([c + d * (br * 0.25), c + d * (br - 3.5)], Stroke::new(2.6_f32, rgb(28, 31, 37)));

        let ty = c.y + r + 10.0;
        p.text(pos2(c.x, ty), Align2::CENTER_CENTER, self.label, FontId::proportional(10.5), col::TEXT_DIM);
        p.text(
            pos2(c.x, ty + 13.0),
            Align2::CENTER_CENTER,
            (self.fmt)(*self.value),
            FontId::monospace(10.0),
            if hot { accent } else { col::TEXT_FAINT },
        );
        resp.on_hover_text_at_pointer("Arrastrá arriba/abajo · Shift: ajuste fino · Doble clic: valor inicial")
    }
}

// ---------------------------------------------------------------- Botones

pub fn power_button(ui: &mut Ui, rect: Rect, on: &mut bool, accent: Color32, id: Id) -> Response {
    let resp = ui.interact(rect, id, Sense::click());
    if resp.clicked() {
        *on = !*on;
    }
    let p = ui.painter();
    let c = rect.center();
    let r = rect.width() * 0.5;
    if *on {
        p.circle_filled(c, r + 4.0, accent.gamma_multiply(0.1));
    }
    p.circle_filled(c + vec2(0.0, 2.0), r, Color32::from_black_alpha(150));
    circle_gradient(p, c, r, rgb(110, 117, 130), rgb(34, 38, 45));
    let hv = if resp.hovered() { 10 } else { 0 };
    circle_gradient(p, c, r - 2.0, rgb(52 + hv, 57 + hv, 66 + hv), rgb(24, 27, 32));
    if *on {
        p.circle_stroke(c, r - 0.5, Stroke::new(1.0_f32, accent.gamma_multiply(0.6)));
    }
    let ic = if *on { accent } else { rgb(110, 117, 130) };
    let ir = r * 0.42;
    p.add(Shape::line(arc_points(c, ir, -PI * 0.5 + 0.75, PI * 1.5 - 0.75), Stroke::new(1.7_f32, ic)));
    p.line_segment([c + vec2(0.0, -ir - 1.5), c + vec2(0.0, -ir * 0.1)], Stroke::new(1.7_f32, ic));
    resp
}

/// Botón pequeño con LED (interruptor o pulsador).
pub fn pill(ui: &mut Ui, rect: Rect, lit: bool, text: &str, accent: Color32, id: Id) -> Response {
    let resp = ui.interact(rect, id, Sense::click());
    let p = ui.painter();
    p.rect_filled(rect.translate(vec2(0.0, 2.0)), 3.0, Color32::from_black_alpha(130));
    gradient_v(
        p,
        rect.shrink(0.5),
        if resp.hovered() { rgb(66, 72, 83) } else { rgb(56, 61, 71) },
        rgb(34, 38, 45),
    );
    p.rect_stroke(rect, 3.0, Stroke::new(1.0_f32, rgb(16, 18, 22)));
    p.line_segment([rect.left_top() + vec2(3.0, 1.0), rect.right_top() + vec2(-3.0, 1.0)], Stroke::new(1.0_f32, rgb(104, 112, 128)));
    led(p, pos2(rect.left() + 11.0, rect.center().y), lit, accent);
    p.text(
        pos2(rect.left() + 21.0, rect.center().y),
        Align2::LEFT_CENTER,
        text,
        FontId::proportional(10.5),
        if lit { col::TEXT } else { col::TEXT_DIM },
    );
    resp
}

#[derive(Clone, Copy)]
pub enum Icon {
    Rec,
    Load,
    Play,
    Pause,
    Stop,
}

pub fn transport_button(ui: &mut Ui, rect: Rect, icon: Icon, lit: bool, accent: Color32, id: Id) -> Response {
    let resp = ui.interact(rect, id, Sense::click());
    let p = ui.painter();
    let pressed = resp.is_pointer_button_down_on();
    let r = if pressed { rect.translate(vec2(0.0, 1.0)) } else { rect };
    p.rect_filled(rect.translate(vec2(0.0, 3.0)), 4.0, Color32::from_black_alpha(150));
    gradient_v(p, r, if resp.hovered() { rgb(74, 80, 92) } else { rgb(62, 68, 79) }, rgb(34, 38, 45));
    p.rect_stroke(r, 4.0, Stroke::new(1.0_f32, rgb(16, 18, 22)));
    p.line_segment([r.left_top() + vec2(4.0, 1.0), r.right_top() + vec2(-4.0, 1.0)], Stroke::new(1.0_f32, rgb(118, 126, 142)));
    let c = r.center();
    let col = if lit { accent } else { rgb(210, 212, 220) };
    let s = 6.0;
    match icon {
        Icon::Play => {
            p.add(Shape::convex_polygon(
                vec![c + vec2(-s * 0.7, -s), c + vec2(s, 0.0), c + vec2(-s * 0.7, s)],
                col,
                Stroke::NONE,
            ));
        }
        Icon::Pause => {
            p.rect_filled(Rect::from_center_size(c + vec2(-3.5, 0.0), vec2(4.0, 2.0 * s)), 1.0, col);
            p.rect_filled(Rect::from_center_size(c + vec2(3.5, 0.0), vec2(4.0, 2.0 * s)), 1.0, col);
        }
        Icon::Rec => {
            let c2 = if lit { col::LED_RED } else { rgb(200, 60, 60) };
            if lit {
                p.circle_filled(c, s + 4.0, col::LED_RED.gamma_multiply(0.2));
            }
            p.circle_filled(c, s, c2);
        }
        Icon::Stop => {
            p.rect_filled(Rect::from_center_size(c, vec2(1.7 * s, 1.7 * s)), 1.5, col);
        }
        Icon::Load => {
            p.add(Shape::convex_polygon(
                vec![c + vec2(0.0, -s - 1.0), c + vec2(s, 1.0), c + vec2(-s, 1.0)],
                col,
                Stroke::NONE,
            ));
            p.rect_filled(Rect::from_center_size(c + vec2(0.0, s - 0.5), vec2(2.0 * s, 2.5)), 1.0, col);
        }
    }
    if lit {
        led(p, pos2(r.right() - 6.0, r.top() + 6.0), true, accent);
    }
    resp
}

// ---------------------------------------------------------------- Medidores

pub const METER_LO: f32 = -48.0;
pub const METER_HI: f32 = 3.0;

pub fn meter_x(rect: Rect, db: f32) -> f32 {
    rect.left() + ((db - METER_LO) / (METER_HI - METER_LO)).clamp(0.0, 1.0) * rect.width()
}

/// Medidor horizontal de LEDs (verde / amarillo / rojo) con retención de pico.
pub fn meter_h(p: &Painter, rect: Rect, db: f32, peak_db: f32) {
    const N: usize = 34;
    let gap = 2.0;
    let seg_w = (rect.width() - gap * (N - 1) as f32) / N as f32;
    p.rect_filled(rect.expand(2.0), 2.0, rgb(8, 11, 13));
    let lit = (((db - METER_LO) / (METER_HI - METER_LO)).clamp(0.0, 1.0) * N as f32).round() as usize;
    let pk = (((peak_db - METER_LO) / (METER_HI - METER_LO)).clamp(0.0, 1.0) * N as f32).round() as usize;
    for i in 0..N {
        let seg_db = METER_LO + (METER_HI - METER_LO) * (i as f32 + 0.5) / N as f32;
        let base = if seg_db > -3.0 {
            col::LED_RED
        } else if seg_db > -12.0 {
            col::LED_YELLOW
        } else {
            col::TEAL
        };
        let x = rect.left() + i as f32 * (seg_w + gap);
        let r = Rect::from_min_size(pos2(x, rect.top()), vec2(seg_w, rect.height()));
        let on = i < lit || (pk > 0 && i == pk - 1);
        if on {
            p.rect_filled(r.expand(1.5), 2.0, base.gamma_multiply(0.18));
            p.rect_filled(r, 1.0, base);
        } else {
            p.rect_filled(r, 1.0, base.gamma_multiply(0.1));
        }
    }
}

/// Medidor de reducción de ganancia del compresor (0 a -24 dB).
pub fn gr_meter(p: &Painter, rect: Rect, gr_db: f32, accent: Color32) {
    const N: usize = 24;
    let gap = 2.0;
    let seg_w = (rect.width() - gap * (N - 1) as f32) / N as f32;
    p.rect_filled(rect.expand(2.0), 2.0, rgb(6, 6, 8));
    let lit = ((-gr_db / 24.0).clamp(0.0, 1.0) * N as f32).round() as usize;
    for i in 0..N {
        let x = rect.left() + i as f32 * (seg_w + gap);
        let r = Rect::from_min_size(pos2(x, rect.top()), vec2(seg_w, rect.height()));
        if i < lit {
            p.rect_filled(r.expand(1.5), 2.0, accent.gamma_multiply(0.18));
            p.rect_filled(r, 1.0, accent);
        } else {
            p.rect_filled(r, 1.0, accent.gamma_multiply(0.1));
        }
    }
}

/// Pantalla de vidrio oscuro con borde de metal hundido (curvas, afinador, displays).
pub fn screen(p: &Painter, rect: Rect, tint: Color32) {
    // bisel: sombra arriba, luz abajo (hundido en el panel)
    p.rect_filled(rect.expand(3.0), 6.0, rgb(18, 20, 25));
    p.line_segment(
        [rect.left_bottom() + vec2(2.0, 3.0), rect.right_bottom() + vec2(-2.0, 3.0)],
        Stroke::new(1.0_f32, rgb(82, 90, 104)),
    );
    p.rect_filled(rect.expand(1.0), 4.5, rgb(62, 70, 82));
    p.rect_filled(rect, 4.0, rgb(6, 11, 13));
    gradient_v(p, rect.shrink(1.0), tint.gamma_multiply(0.09), rgb(5, 9, 11));
    let mut y = rect.top() + 2.0;
    while y < rect.bottom() - 1.0 {
        p.line_segment([pos2(rect.left() + 1.0, y), pos2(rect.right() - 1.0, y)], Stroke::new(1.0_f32, Color32::from_black_alpha(45)));
        y += 3.0;
    }
    // reflejo del vidrio en la mitad superior
    let gloss = Rect::from_min_max(rect.min + vec2(2.0, 2.0), pos2(rect.right() - 2.0, rect.center().y));
    gradient_v(p, gloss, Color32::from_white_alpha(9), Color32::TRANSPARENT);
}

// ---------------------------------------------------------------- formatos

pub fn fmt_db(v: f32) -> String {
    format!("{v:+.1} dB")
}
pub fn fmt_db_off(v: f32) -> String {
    if v <= -59.5 {
        "OFF".into()
    } else {
        format!("{v:+.1} dB")
    }
}
pub fn fmt_db_off40(v: f32) -> String {
    if v <= -39.5 {
        "OFF".into()
    } else {
        format!("{v:+.1} dB")
    }
}
pub fn fmt_ms(v: f32) -> String {
    if v >= 1000.0 {
        format!("{:.2} s", v / 1000.0)
    } else if v < 10.0 {
        format!("{v:.1} ms")
    } else {
        format!("{v:.0} ms")
    }
}
pub fn fmt_hz(v: f32) -> String {
    if v >= 1000.0 {
        format!("{:.1} kHz", v / 1000.0)
    } else {
        format!("{v:.0} Hz")
    }
}
pub fn fmt_pct(v: f32) -> String {
    format!("{:.0}%", v * 100.0)
}
pub fn fmt_ratio(v: f32) -> String {
    format!("{v:.1}:1")
}
