//! Plain, non-generic Canvas 2D renderer for Replay 2D Pro: 1x-12x crisp zoom (2-layer offscreen
//! cache at 1x, direct GPU-cropped native minimap at >1x), distinct structures and unit kinds,
//! velocity/mount halos, cast vectors, pings, chat bubbles, kill/assist arcs, tactical overlays
//! (trails, range rings, spacing, fog-of-war, ruler), world-anchored telestrator, corner minimap
//! PiP, broadcast HUD bar, and the interactive timeline canvas.

use leptos::{wasm_bindgen::JsCast, web_sys};
use storm_web_core::replay2d::{
    cast_flash, cast_targets_near, chat_near, deaths_near, fmt_clock, heroic_casts_near,
    minions_near, pings_near, sample_at, solve_similarity, tile_distance, tiles_to_norm_radius,
    Anchor, Camera, FightWindow, Replay2D as Model, StrokeTool, WorldStroke,
    MOUNT_SPEED_THRESHOLD_TPS,
};

pub const HERO_R: f64 = 10.0;
const TALENT_MARKER_WINDOW_SEC: f64 = 3.0;
const HUD_BAR_H: f64 = 26.0;
const PIP_MAX_SIDE: f64 = 116.0;
const PIP_PAD: f64 = 10.0;
const ZOOM_CACHE_THRESHOLD: f64 = 1.01;
const PIP_ZOOM_THRESHOLD: f64 = 1.15;

/// Background image of the viewer: in-game minimap first, painted battleground art second.
pub struct Bg {
    pub img: web_sys::HtmlImageElement,
    pub slug: String,
    pub minimap: bool,
}

#[derive(PartialEq, Eq)]
pub struct HeroStyle {
    pub team: usize,
    pub initials: Option<String>,
    pub icon_url: Option<String>,
    pub ring_color: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FogMode {
    Off,
    Blue,
    Red,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum CamMode {
    Free,
    Director,
    Follow,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DrawTool {
    Off,
    Pen,
    Arrow,
    Circle,
    Ruler,
}

#[derive(Clone, Copy, PartialEq)]
pub struct Overlays {
    pub minions: bool,
    pub trails_sec: f64,
    pub ranges: bool,
    pub spacing: bool,
    pub fog: FogMode,
    pub pings: bool,
    pub chat: bool,
    pub vectors: bool,
    pub pip: bool,
    pub auto_slowmo: bool,
}

impl Default for Overlays {
    fn default() -> Self {
        Self {
            minions: false,
            trails_sec: 0.0,
            ranges: false,
            spacing: false,
            fog: FogMode::Off,
            pings: true,
            chat: true,
            vectors: false,
            pip: true,
            auto_slowmo: false,
        }
    }
}

pub type AnchorKey = Option<([u64; 2], [u64; 2], Option<u64>)>;
type BgKey = (String, bool, u32, u32, u32);
type StructKey = (AnchorKey, u32, u32);

pub fn anchor_key(a: Option<&Anchor>) -> AnchorKey {
    a.map(|a| {
        (
            [a.blue[0].to_bits(), a.blue[1].to_bits()],
            [a.red[0].to_bits(), a.red[1].to_bits()],
            a.vscale.map(f64::to_bits),
        )
    })
}

/// Transform between raw game coordinates `[0, 1]` (y up) and normalized minimap space `[0, 1]` (y down).
#[derive(Clone, Copy)]
pub enum Projection {
    Default,
    Similarity {
        a: f64,
        b: f64,
        c: f64,
        d: f64,
        e: f64,
        f: f64,
        vs: f64,
        scale: f64,
    },
}

impl Projection {
    #[inline]
    pub fn map_norm(self, gx: f64, gy: f64) -> (f64, f64) {
        match self {
            Self::Default => (gx, 1.0 - gy),
            Self::Similarity {
                a,
                b,
                c,
                d,
                e,
                f,
                vs,
                ..
            } => {
                let vy = 0.5 + vs * (1.0 - gy - 0.5);
                (a * gx + c * vy + e, b * gx + d * vy + f)
            }
        }
    }

    #[inline]
    pub fn unmap_norm(self, fx: f64, fy: f64) -> (f64, f64) {
        match self {
            Self::Default => (fx, 1.0 - fy),
            Self::Similarity { a, b, e, f, vs, .. } => {
                let det = a * a + b * b;
                if det <= 1e-12 || vs.abs() <= 1e-6 {
                    return (fx, 1.0 - fy);
                }
                let dx = fx - e;
                let dy = fy - f;
                let gx = (a * dx + b * dy) / det;
                let vy = (-b * dx + a * dy) / det;
                let gy = 1.0 - (0.5 + (vy - 0.5) / vs);
                (gx, gy)
            }
        }
    }

    #[inline]
    fn scale_factor(self) -> f64 {
        match self {
            Self::Default => 1.0,
            Self::Similarity { scale, .. } => scale,
        }
    }
}

pub fn compute_projection(data: &Model, bg: Option<&Bg>, anchor: Option<&Anchor>) -> Projection {
    if bg.is_some() {
        let core = |team| {
            data.structures
                .iter()
                // i18n-ignore
                .find(|st| st.kind == "core" && st.team == team)
        };
        if let (Some(cal), Some(blue), Some(red)) = (anchor, core(0), core(1)) {
            let vs = cal.vscale.unwrap_or(1.0);
            let vy = |gy: f64| 0.5 + vs * (1.0 - gy - 0.5);
            let [a, b, c, d, e, f] = solve_similarity(
                (blue.x, vy(blue.y)),
                (red.x, vy(red.y)),
                (cal.blue[0], cal.blue[1]),
                (cal.red[0], cal.red[1]),
            );
            let scale = (a * a + b * b).sqrt();
            return Projection::Similarity {
                a,
                b,
                c,
                d,
                e,
                f,
                vs,
                scale: if scale.is_finite() && scale > 1e-4 {
                    scale
                } else {
                    1.0
                },
            };
        }
    }
    Projection::Default
}

struct CachedLayer {
    canvas: web_sys::HtmlCanvasElement,
    ctx: web_sys::CanvasRenderingContext2d,
}

impl CachedLayer {
    fn new(bw: u32, bh: u32) -> Option<Self> {
        let doc = web_sys::window()?.document()?;
        let canvas: web_sys::HtmlCanvasElement = doc
            // i18n-ignore
            .create_element("canvas")
            .ok()?
            .dyn_into()
            .ok()?;
        canvas.set_width(bw.max(1));
        canvas.set_height(bh.max(1));
        let ctx = canvas
            // i18n-ignore
            .get_context("2d")
            .ok()
            .flatten()
            .and_then(|c| c.dyn_into::<web_sys::CanvasRenderingContext2d>().ok())?;
        Some(Self { canvas, ctx })
    }

    fn ensure_size(&self, bw: u32, bh: u32) {
        let bw = bw.max(1);
        let bh = bh.max(1);
        if self.canvas.width() != bw {
            self.canvas.set_width(bw);
        }
        if self.canvas.height() != bh {
            self.canvas.set_height(bh);
        }
    }
}

#[derive(Default)]
pub struct RenderCache {
    main_canvas: Option<web_sys::HtmlCanvasElement>,
    main_ctx: Option<web_sys::CanvasRenderingContext2d>,
    bg_layer: Option<CachedLayer>,
    bg_key: Option<BgKey>,
    struct_layer: Option<CachedLayer>,
    struct_key: Option<StructKey>,
    fog_layer: Option<CachedLayer>,
    destroyed_mask: Vec<u64>,
    scratch_mask: Vec<u64>,
    proj_key: Option<AnchorKey>,
    projection: Option<Projection>,
    dash_solid: Option<js_sys::Array>,
    dash_4_4: Option<js_sys::Array>,
}

impl RenderCache {
    pub fn main_context(
        &mut self,
        canvas: &web_sys::HtmlCanvasElement,
    ) -> Option<web_sys::CanvasRenderingContext2d> {
        let matches = self
            .main_canvas
            .as_ref()
            .is_some_and(|prev| prev.is_same_node(Some(canvas)));
        if !matches || self.main_ctx.is_none() {
            let ctx = canvas
                // i18n-ignore
                .get_context("2d")
                .ok()
                .flatten()
                .and_then(|c| c.dyn_into::<web_sys::CanvasRenderingContext2d>().ok())?;
            self.main_canvas = Some(canvas.clone());
            self.main_ctx = Some(ctx);
        }
        self.main_ctx.clone()
    }

    pub fn get_projection(
        &mut self,
        data: &Model,
        bg: Option<&Bg>,
        anchor: Option<&Anchor>,
    ) -> Projection {
        let ak = anchor_key(bg.and(anchor));
        if self.proj_key == Some(ak) {
            if let Some(p) = self.projection {
                return p;
            }
        }
        let p = compute_projection(data, bg, anchor);
        self.proj_key = Some(ak);
        self.projection = Some(p);
        p
    }

    fn dashes(&mut self) -> (js_sys::Array, js_sys::Array) {
        let solid = self
            .dash_solid
            .get_or_insert_with(js_sys::Array::new)
            .clone();
        let d4 = self
            .dash_4_4
            .get_or_insert_with(|| {
                let a = js_sys::Array::new();
                a.push(&4.0.into());
                a.push(&4.0.into());
                a
            })
            .clone();
        (solid, d4)
    }
}

#[derive(Clone, Copy)]
pub struct PipRect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

pub fn pip_rect(lw: f64, lh: f64, zoom: f64, pip_enabled: bool) -> Option<PipRect> {
    if !pip_enabled || zoom <= PIP_ZOOM_THRESHOLD || lw < 240.0 || lh < 180.0 {
        return None;
    }
    let aspect = (lw / lh.max(1.0)).clamp(0.6, 2.0);
    let (w, h) = if aspect >= 1.0 {
        (PIP_MAX_SIDE, (PIP_MAX_SIDE / aspect).round())
    } else {
        ((PIP_MAX_SIDE * aspect).round(), PIP_MAX_SIDE)
    };
    Some(PipRect {
        x: lw - w - PIP_PAD,
        y: lh - h - PIP_PAD,
        w,
        h,
    })
}

pub fn pip_hit_test(rect: PipRect, lx: f64, ly: f64) -> Option<(f64, f64)> {
    if lx >= rect.x && lx <= rect.x + rect.w && ly >= rect.y && ly <= rect.y + rect.h {
        Some((
            ((lx - rect.x) / rect.w).clamp(0.0, 1.0),
            ((ly - rect.y) / rect.h).clamp(0.0, 1.0),
        ))
    } else {
        None
    }
}

pub type RulerLine = ((f64, f64), (f64, f64));

pub struct DrawState<'a> {
    pub data: &'a Model,
    pub t: f64,
    pub bg: Option<&'a Bg>,
    pub bg_gen: u32,
    pub anchor: Option<Anchor>,
    pub camera: Camera,
    pub followed_player: Option<i64>,
    pub overlays: Overlays,
    pub in_fight: bool,
    pub team_color: &'a [String; 2],
    pub neutral_color: &'a str,
    pub hero_styles: &'a [HeroStyle],
    pub strokes: &'a [WorldStroke],
    pub active_stroke: Option<&'a WorldStroke>,
    pub ruler: Option<RulerLine>,
    pub icon_lookup: fn(&str) -> Option<web_sys::HtmlImageElement>,
}

/// Hit-tests living or dead hero portraits in logical viewport space `pt = (lx, ly)`.
pub fn hit_test_hero(
    data: &Model,
    proj: Projection,
    camera: Camera,
    t: f64,
    view: (f64, f64),
    pt: (f64, f64),
) -> Option<i64> {
    let (lw, lh) = view;
    let (lx, ly) = pt;
    let r = camera.hero_radius_screen(HERO_R) + 5.0;
    let r2 = r * r;
    let mut best: Option<(i64, f64)> = None;
    for track in &data.heroes {
        let Some((gx, gy, _)) = sample_at(track, t) else {
            continue;
        };
        let (fx, fy) = proj.map_norm(gx, gy);
        let (sx, sy) = camera.map_to_screen(fx, fy, lw, lh);
        let d2 = (lx - sx) * (lx - sx) + (ly - sy) * (ly - sy);
        if d2 <= r2 && best.is_none_or(|(_, bd)| d2 < bd) {
            best = Some((track.player_id, d2));
        }
    }
    best.map(|(pid, _)| pid)
}

#[inline]
fn circle(ctx: &web_sys::CanvasRenderingContext2d, cx: f64, cy: f64, r: f64) {
    ctx.begin_path();
    let _ = ctx.arc(cx, cy, r, 0.0, std::f64::consts::TAU);
}

#[inline]
fn cross(ctx: &web_sys::CanvasRenderingContext2d, cx: f64, cy: f64, s: f64) {
    ctx.move_to(cx - s, cy - s);
    ctx.line_to(cx + s, cy + s);
    ctx.move_to(cx + s, cy - s);
    ctx.line_to(cx - s, cy + s);
}

#[inline]
fn diamond(ctx: &web_sys::CanvasRenderingContext2d, cx: f64, cy: f64, r: f64) {
    ctx.begin_path();
    ctx.move_to(cx, cy - r);
    ctx.line_to(cx + r, cy);
    ctx.line_to(cx, cy + r);
    ctx.line_to(cx - r, cy);
    ctx.close_path();
}

#[inline]
fn offscreen(sx: f64, sy: f64, lw: f64, lh: f64, pad: f64) -> bool {
    sx < -pad || sx > lw + pad || sy < -pad || sy > lh + pad
}

#[inline]
fn is_talent_tier(lvl: u8) -> bool {
    matches!(lvl, 4 | 7 | 10 | 13 | 16 | 20)
}

fn rounded_rect(ctx: &web_sys::CanvasRenderingContext2d, x: f64, y: f64, w: f64, h: f64, r: f64) {
    let r = r.min(w * 0.5).min(h * 0.5);
    ctx.begin_path();
    ctx.move_to(x + r, y);
    ctx.line_to(x + w - r, y);
    let _ = ctx.arc_to(x + w, y, x + w, y + r, r);
    ctx.line_to(x + w, y + h - r);
    let _ = ctx.arc_to(x + w, y + h, x + w - r, y + h, r);
    ctx.line_to(x + r, y + h);
    let _ = ctx.arc_to(x, y + h, x, y + h - r, r);
    ctx.line_to(x, y + r);
    let _ = ctx.arc_to(x, y, x + r, y, r);
    ctx.close_path();
}

fn draw_structure_shape(
    ctx: &web_sys::CanvasRenderingContext2d,
    kind: &str,
    cx: f64,
    cy: f64,
    scale: f64,
    color: &str,
    destroyed: bool,
) {
    // i18n-ignore
    if kind == "other" {
        return;
    }
    // i18n-ignore
    let is_well = kind.contains("well") || kind.contains("fountain");
    let fill = if destroyed {
        // i18n-ignore
        "#4d505e"
    } else if is_well {
        // i18n-ignore
        "#3ec4b6"
    } else {
        color
    };
    ctx.set_fill_style_str(fill);
    // i18n-ignore
    ctx.set_stroke_style_str(if destroyed { "#9aa0b4" } else { "#0b0c11" });
    ctx.set_line_width(1.0);

    // i18n-ignore
    if kind == "core" {
        let r = 8.5 * scale;
        ctx.begin_path();
        for i in 0..6 {
            let ang = std::f64::consts::FRAC_PI_6 + (i as f64) * std::f64::consts::TAU / 6.0;
            let px = cx + ang.cos() * r;
            let py = cy + ang.sin() * r;
            if i == 0 {
                ctx.move_to(px, py);
            } else {
                ctx.line_to(px, py);
            }
        }
        ctx.close_path();
        ctx.fill();
        ctx.stroke();
        if !destroyed {
            circle(ctx, cx, cy, r * 0.42);
            // i18n-ignore
            ctx.set_stroke_style_str("#ffffff");
            ctx.set_line_width(1.2);
            ctx.stroke();
        }
    // i18n-ignore
    } else if kind.contains("fort") || kind.contains("keep") {
        let s = 8.0 * scale;
        ctx.fill_rect(cx - s * 0.5, cy - s * 0.5, s, s);
        ctx.stroke_rect(cx - s * 0.5, cy - s * 0.5, s, s);
    // i18n-ignore
    } else if kind.contains("tower") {
        let r = 3.6 * scale;
        circle(ctx, cx, cy, r);
        ctx.fill();
        ctx.stroke();
    // i18n-ignore
    } else if kind.contains("gate") {
        diamond(ctx, cx, cy, 3.8 * scale);
        ctx.fill();
        ctx.stroke();
    } else if is_well {
        let r = 3.2 * scale;
        circle(ctx, cx, cy, r);
        ctx.fill();
        // i18n-ignore
        ctx.set_stroke_style_str("#0b2421");
        ctx.set_line_width(1.1);
        ctx.begin_path();
        ctx.move_to(cx - r * 0.55, cy);
        ctx.line_to(cx + r * 0.55, cy);
        ctx.move_to(cx, cy - r * 0.55);
        ctx.line_to(cx, cy + r * 0.55);
        ctx.stroke();
    // i18n-ignore
    } else if kind.contains("wall") {
        let s = 4.0 * scale;
        ctx.fill_rect(cx - s * 0.5, cy - s * 0.5, s, s);
    } else {
        let s = 5.0 * scale;
        ctx.fill_rect(cx - s * 0.5, cy - s * 0.5, s, s);
    }

    if destroyed {
        // i18n-ignore
        ctx.set_stroke_style_str("#e8eaf2");
        ctx.set_line_width(1.2);
        ctx.begin_path();
        // i18n-ignore
        let xs = if kind == "core" { 6.5 } else { 3.8 } * scale;
        cross(ctx, cx, cy, xs);
        ctx.stroke();
    }
}

fn draw_stroke(
    ctx: &web_sys::CanvasRenderingContext2d,
    stroke: &WorldStroke,
    camera: Camera,
    lw: f64,
    lh: f64,
) {
    if !stroke.is_valid() {
        return;
    }
    ctx.set_stroke_style_str(&stroke.color);
    ctx.set_fill_style_str(&stroke.color);
    ctx.set_line_width(2.6);
    // i18n-ignore
    ctx.set_line_cap("round");
    // i18n-ignore
    ctx.set_line_join("round");
    match stroke.tool {
        StrokeTool::Pen => {
            ctx.begin_path();
            for (i, &(fx, fy)) in stroke.points.iter().enumerate() {
                let (sx, sy) = camera.map_to_screen(fx, fy, lw, lh);
                if i == 0 {
                    ctx.move_to(sx, sy);
                } else {
                    ctx.line_to(sx, sy);
                }
            }
            ctx.stroke();
        }
        StrokeTool::Arrow => {
            let (x0, y0) = camera.map_to_screen(stroke.points[0].0, stroke.points[0].1, lw, lh);
            let (x1, y1) = camera.map_to_screen(stroke.points[1].0, stroke.points[1].1, lw, lh);
            ctx.begin_path();
            ctx.move_to(x0, y0);
            ctx.line_to(x1, y1);
            ctx.stroke();
            let ang = (y1 - y0).atan2(x1 - x0);
            let head = 11.0;
            ctx.begin_path();
            ctx.move_to(x1, y1);
            ctx.line_to(
                x1 - head * (ang - 0.48).cos(),
                y1 - head * (ang - 0.48).sin(),
            );
            ctx.line_to(
                x1 - head * (ang + 0.48).cos(),
                y1 - head * (ang + 0.48).sin(),
            );
            ctx.close_path();
            ctx.fill();
        }
        StrokeTool::Circle => {
            let (x0, y0) = camera.map_to_screen(stroke.points[0].0, stroke.points[0].1, lw, lh);
            let (x1, y1) = camera.map_to_screen(stroke.points[1].0, stroke.points[1].1, lw, lh);
            let r = (x1 - x0).hypot(y1 - y0);
            circle(ctx, x0, y0, r);
            ctx.stroke();
        }
    }
}

fn truncate_chars(text: &str, max: usize) -> String {
    let mut chars = text.chars();
    let out: String = chars.by_ref().take(max).collect();
    if chars.next().is_some() {
        // i18n-ignore
        format!("{out}…")
    } else {
        out
    }
}

fn draw_fog(
    ctx: &web_sys::CanvasRenderingContext2d,
    cache: &mut RenderCache,
    s: &DrawState,
    proj: Projection,
    backing: (u32, u32),
    view: (f64, f64),
) {
    let (bw, bh) = backing;
    let (lw, lh) = view;
    let fog_team: i64 = match s.overlays.fog {
        FogMode::Off => return,
        FogMode::Blue => 0,
        FogMode::Red => 1,
    };
    let fw = (bw / 2).max(1);
    let fh = (bh / 2).max(1);
    if cache.fog_layer.is_none() {
        cache.fog_layer = CachedLayer::new(fw, fh);
    }
    let Some(layer) = cache.fog_layer.as_ref() else {
        return;
    };
    layer.ensure_size(fw, fh);
    let fctx = &layer.ctx;
    let fsx = f64::from(fw) / lw.max(1.0);
    let fsy = f64::from(fh) / lh.max(1.0);
    let _ = fctx.set_transform(1.0, 0.0, 0.0, 1.0, 0.0, 0.0);
    fctx.clear_rect(0.0, 0.0, f64::from(fw), f64::from(fh));
    // i18n-ignore
    fctx.set_fill_style_str("rgba(5, 7, 14, 0.56)");
    fctx.fill_rect(0.0, 0.0, f64::from(fw), f64::from(fh));
    // i18n-ignore
    let _ = fctx.set_global_composite_operation("destination-out");
    let _ = fctx.set_transform(fsx, 0.0, 0.0, fsy, 0.0, 0.0);

    let map_size = s.data.effective_map_size();
    let zoom = s.camera.zoom;
    let pscale = proj.scale_factor();
    let radius_px = |tiles: f64| -> (f64, f64) {
        let (rx, ry) = tiles_to_norm_radius(tiles, map_size);
        (rx * pscale * lw * zoom, ry * pscale * lh * zoom)
    };
    let punch = |gx: f64, gy: f64, tiles: f64| {
        let (fx, fy) = proj.map_norm(gx, gy);
        let (sx, sy) = s.camera.map_to_screen(fx, fy, lw, lh);
        let (rx, ry) = radius_px(tiles);
        if offscreen(sx, sy, lw, lh, rx.max(ry) + 8.0) {
            return;
        }
        fctx.begin_path();
        let _ = fctx.ellipse(
            sx,
            sy,
            rx.max(4.0),
            ry.max(4.0),
            0.0,
            0.0,
            std::f64::consts::TAU,
        );
        fctx.fill();
    };

    // i18n-ignore
    fctx.set_fill_style_str("#000");
    for (idx, track) in s.data.heroes.iter().enumerate() {
        if s.hero_styles[idx].team as i64 != fog_team {
            continue;
        }
        if let Some((gx, gy, true)) = sample_at(track, s.t) {
            punch(gx, gy, 11.0);
        }
    }
    for st in &s.data.structures {
        // i18n-ignore
        if st.team != fog_team || st.kind == "other" || st.destroyed_at.is_some_and(|d| s.t >= d) {
            continue;
        }
        // i18n-ignore
        let tiles = if st.kind == "core" || st.kind.contains("fort") || st.kind.contains("keep") {
            10.0
        } else {
            8.0
        };
        punch(st.x, st.y, tiles);
    }
    for m in minions_near(&s.data.minions, s.t) {
        if m.team == fog_team {
            punch(m.x, m.y, 6.0);
        }
    }
    // i18n-ignore
    let _ = fctx.set_global_composite_operation("source-over");

    let _ = ctx.set_transform(1.0, 0.0, 0.0, 1.0, 0.0, 0.0);
    let _ = ctx.draw_image_with_html_canvas_element_and_dw_and_dh(
        &layer.canvas,
        0.0,
        0.0,
        f64::from(bw),
        f64::from(bh),
    );
}

fn draw_pip(
    ctx: &web_sys::CanvasRenderingContext2d,
    s: &DrawState,
    proj: Projection,
    lw: f64,
    lh: f64,
) {
    let Some(rect) = pip_rect(lw, lh, s.camera.zoom, s.overlays.pip) else {
        return;
    };
    ctx.save();
    rounded_rect(ctx, rect.x, rect.y, rect.w, rect.h, 6.0);
    // i18n-ignore
    ctx.set_fill_style_str("rgba(8, 10, 16, 0.88)");
    ctx.fill();
    ctx.clip();
    if let Some(bg) = s.bg {
        let _ = ctx.draw_image_with_html_image_element_and_dw_and_dh(
            &bg.img, rect.x, rect.y, rect.w, rect.h,
        );
        // i18n-ignore
        ctx.set_fill_style_str("rgba(8, 10, 16, 0.25)");
        ctx.fill_rect(rect.x, rect.y, rect.w, rect.h);
    }
    for (idx, track) in s.data.heroes.iter().enumerate() {
        let Some((gx, gy, alive)) = sample_at(track, s.t) else {
            continue;
        };
        if !alive {
            continue;
        }
        let (fx, fy) = proj.map_norm(gx, gy);
        let px = rect.x + fx * rect.w;
        let py = rect.y + fy * rect.h;
        circle(ctx, px, py, 2.8);
        ctx.set_fill_style_str(&s.team_color[s.hero_styles[idx].team]);
        ctx.fill();
    }
    let (vx0, vy0, vw, vh) = s.camera.viewport_rect();
    // i18n-ignore
    ctx.set_stroke_style_str("#ffffff");
    ctx.set_line_width(1.4);
    ctx.stroke_rect(
        rect.x + vx0 * rect.w,
        rect.y + vy0 * rect.h,
        vw * rect.w,
        vh * rect.h,
    );
    ctx.restore();

    rounded_rect(ctx, rect.x, rect.y, rect.w, rect.h, 6.0);
    // i18n-ignore
    ctx.set_stroke_style_str("rgba(255, 255, 255, 0.28)");
    ctx.set_line_width(1.0);
    ctx.stroke();
}

fn draw_hud(ctx: &web_sys::CanvasRenderingContext2d, s: &DrawState, lw: f64) {
    let (b_lv, r_lv) = s.data.team_levels_at(s.t);
    let (b_alive, r_alive) = s.data.alive_counts_at(s.t);
    let pad = 8.0;
    let bar_w = (lw - pad * 2.0).min(360.0);
    let bar_x = (lw - bar_w) * 0.5;
    let bar_y = 6.0;

    rounded_rect(ctx, bar_x, bar_y, bar_w, HUD_BAR_H, 13.0);
    // i18n-ignore
    ctx.set_fill_style_str("rgba(10, 12, 20, 0.78)");
    ctx.fill();
    // i18n-ignore
    ctx.set_stroke_style_str("rgba(255, 255, 255, 0.14)");
    ctx.set_line_width(1.0);
    ctx.stroke();

    let cy = bar_y + HUD_BAR_H * 0.5 + 0.5;
    // i18n-ignore
    ctx.set_text_baseline("middle");

    // Blue level pill
    let b_txt = format!("{b_lv}");
    let r_txt = format!("{r_lv}");
    if is_talent_tier(b_lv) {
        rounded_rect(ctx, bar_x + 8.0, bar_y + 4.0, 42.0, HUD_BAR_H - 8.0, 9.0);
        // i18n-ignore
        ctx.set_stroke_style_str("rgba(245, 197, 66, 0.85)");
        ctx.set_line_width(1.2);
        ctx.stroke();
    }
    if is_talent_tier(r_lv) {
        rounded_rect(
            ctx,
            bar_x + bar_w - 50.0,
            bar_y + 4.0,
            42.0,
            HUD_BAR_H - 8.0,
            9.0,
        );
        // i18n-ignore
        ctx.set_stroke_style_str("rgba(245, 197, 66, 0.85)");
        ctx.set_line_width(1.2);
        ctx.stroke();
    }

    // i18n-ignore
    ctx.set_font("bold 11px JetBrains Mono, Consolas, monospace");
    // i18n-ignore
    ctx.set_text_align("center");
    ctx.set_fill_style_str(if is_talent_tier(b_lv) {
        // i18n-ignore
        "#f5c542"
    } else {
        s.team_color[0].as_str()
    });
    // i18n-ignore
    let _ = ctx.fill_text(&format!("LV {b_txt}"), bar_x + 29.0, cy);
    ctx.set_fill_style_str(if is_talent_tier(r_lv) {
        // i18n-ignore
        "#f5c542"
    } else {
        s.team_color[1].as_str()
    });
    // i18n-ignore
    let _ = ctx.fill_text(&format!("LV {r_txt}"), bar_x + bar_w - 29.0, cy);

    // Alive counts
    ctx.set_fill_style_str(&s.team_color[0]);
    let _ = ctx.fill_text(&format!("{b_alive}"), bar_x + 68.0, cy);
    ctx.set_fill_style_str(&s.team_color[1]);
    let _ = ctx.fill_text(&format!("{r_alive}"), bar_x + bar_w - 68.0, cy);

    // Center clock
    // i18n-ignore
    ctx.set_fill_style_str("#e8eaf2");
    // i18n-ignore
    ctx.set_font("bold 12px JetBrains Mono, Consolas, monospace");
    let _ = ctx.fill_text(&fmt_clock(s.t), bar_x + bar_w * 0.5, cy);

    // Fight indicator dot
    if s.in_fight {
        circle(ctx, bar_x + bar_w * 0.5 - 32.0, cy - 0.5, 4.0);
        // i18n-ignore
        ctx.set_fill_style_str("#ff8c42");
        ctx.fill();
    }

    // Zoom badge on right corner when zoomed in
    if s.camera.zoom > 1.02 {
        let ztxt = format!("{:.1}×", s.camera.zoom);
        let bw_pill = 44.0;
        let bx = lw - bw_pill - 8.0;
        if bx > bar_x + bar_w + 6.0 {
            rounded_rect(ctx, bx, bar_y + 2.0, bw_pill, HUD_BAR_H - 4.0, 11.0);
            // i18n-ignore
            ctx.set_fill_style_str("rgba(10, 12, 20, 0.80)");
            ctx.fill();
            // i18n-ignore
            ctx.set_stroke_style_str("rgba(245, 197, 66, 0.55)");
            ctx.set_line_width(1.0);
            ctx.stroke();
            // i18n-ignore
            ctx.set_fill_style_str("#f5c542");
            // i18n-ignore
            ctx.set_font("bold 10px JetBrains Mono, Consolas, monospace");
            let _ = ctx.fill_text(&ztxt, bx + bw_pill * 0.5, cy);
        }
    }
}

/// Renders one complete Replay 2D Pro frame onto `ctx`.
pub fn draw_frame(
    ctx: &web_sys::CanvasRenderingContext2d,
    cache: &mut RenderCache,
    bw: u32,
    bh: u32,
    lw: f64,
    lh: f64,
    s: &DrawState,
) {
    let bw_f = f64::from(bw);
    let bh_f = f64::from(bh);
    let sx = bw_f / lw.max(1.0);
    let sy = bh_f / lh.max(1.0);
    let t = s.t;
    let cam = s.camera;
    let zoomed = cam.zoom > ZOOM_CACHE_THRESHOLD;
    let proj = cache.get_projection(s.data, s.bg, s.anchor.as_ref());
    let (dash_solid, dash_4_4) = cache.dashes();
    let ak = anchor_key(s.bg.and(s.anchor.as_ref()));
    let map_size = s.data.effective_map_size();
    let pscale = proj.scale_factor();

    let project_screen = |gx: f64, gy: f64| -> (f64, f64) {
        let (fx, fy) = proj.map_norm(gx, gy);
        cam.map_to_screen(fx, fy, lw, lh)
    };

    // Clear canvas at identity transform.
    let _ = ctx.set_transform(1.0, 0.0, 0.0, 1.0, 0.0, 0.0);
    ctx.clear_rect(0.0, 0.0, bw_f, bh_f);

    // 1. Background: 2-layer offscreen cache at 1x, crisp GPU-cropped native image when zoomed.
    if let Some(bg) = s.bg {
        if !zoomed {
            let bkey = (bg.slug.clone(), bg.minimap, s.bg_gen, bw, bh);
            if cache.bg_key.as_ref() != Some(&bkey) || cache.bg_layer.is_none() {
                if cache.bg_layer.is_none() {
                    cache.bg_layer = CachedLayer::new(bw, bh);
                }
                if let Some(layer) = cache.bg_layer.as_ref() {
                    layer.ensure_size(bw, bh);
                    let _ = layer.ctx.set_transform(1.0, 0.0, 0.0, 1.0, 0.0, 0.0);
                    layer.ctx.clear_rect(0.0, 0.0, bw_f, bh_f);
                    let _ = layer.ctx.draw_image_with_html_image_element_and_dw_and_dh(
                        &bg.img, 0.0, 0.0, bw_f, bh_f,
                    );
                    // i18n-ignore
                    layer.ctx.set_fill_style_str("rgba(12,14,22,0.30)");
                    layer.ctx.fill_rect(0.0, 0.0, bw_f, bh_f);
                    cache.bg_key = Some(bkey);
                }
            }
            if let Some(layer) = cache.bg_layer.as_ref() {
                let _ = ctx.draw_image_with_html_canvas_element(&layer.canvas, 0.0, 0.0);
            }
        } else {
            let nat_w = f64::from(bg.img.natural_width());
            let nat_h = f64::from(bg.img.natural_height());
            if nat_w > 0.0 && nat_h > 0.0 {
                let (vx0, vy0, vw, vh) = cam.viewport_rect();
                let _ = ctx
                    .draw_image_with_html_image_element_and_sw_and_sh_and_dx_and_dy_and_dw_and_dh(
                        &bg.img,
                        vx0 * nat_w,
                        vy0 * nat_h,
                        vw * nat_w,
                        vh * nat_h,
                        0.0,
                        0.0,
                        bw_f,
                        bh_f,
                    );
                // i18n-ignore
                ctx.set_fill_style_str("rgba(12,14,22,0.26)");
                ctx.fill_rect(0.0, 0.0, bw_f, bh_f);
            }
        }
    } else {
        cache.bg_key = None;
    }

    let _ = ctx.set_transform(sx, 0.0, 0.0, sy, 0.0, 0.0);
    let icon_scale = (1.0 + 0.25 * cam.zoom.ln()).clamp(1.0, 1.75);

    // 2. Structure aggro range rings (8.5 tiles for towers/forts/keeps).
    if s.overlays.ranges {
        let (rx, ry) = tiles_to_norm_radius(8.5, map_size);
        let rpx = rx * pscale * lw * cam.zoom;
        let rpy = ry * pscale * lh * cam.zoom;
        ctx.set_line_width(1.1);
        let _ = ctx.set_line_dash(&dash_4_4);
        for st in &s.data.structures {
            if st.destroyed_at.is_some_and(|d| t >= d) {
                continue;
            }
            // i18n-ignore
            if !st.kind.contains("tower") && !st.kind.contains("fort") && !st.kind.contains("keep")
            {
                continue;
            }
            let (cx, cy) = project_screen(st.x, st.y);
            if offscreen(cx, cy, lw, lh, rpx.max(rpy) + 4.0) {
                continue;
            }
            ctx.begin_path();
            let _ = ctx.ellipse(
                cx,
                cy,
                rpx.max(2.0),
                rpy.max(2.0),
                0.0,
                0.0,
                std::f64::consts::TAU,
            );
            ctx.set_stroke_style_str(if st.team == 1 {
                // i18n-ignore
                "rgba(240, 149, 149, 0.34)"
            } else {
                // i18n-ignore
                "rgba(133, 183, 235, 0.34)"
            });
            ctx.stroke();
        }
        let _ = ctx.set_line_dash(&dash_solid);
    }

    // 3. Minions / Bosses / Mercs / Summons.
    if s.overlays.minions {
        let mut lane_pts: [Vec<(f64, f64)>; 3] = [Vec::new(), Vec::new(), Vec::new()];
        let sq = 3.8 * icon_scale;
        let half = sq * 0.5;
        ctx.set_global_alpha(0.68);
        for m in minions_near(&s.data.minions, t) {
            let (cx, cy) = project_screen(m.x, m.y);
            if offscreen(cx, cy, lw, lh, 16.0) {
                continue;
            }
            match m.kind.as_str() {
                // i18n-ignore
                "boss" => {
                    diamond(ctx, cx, cy, 6.2 * icon_scale);
                    // i18n-ignore
                    ctx.set_fill_style_str("#d99a26");
                    ctx.fill();
                    // i18n-ignore
                    ctx.set_stroke_style_str("#fff3c4");
                    ctx.set_line_width(1.4);
                    ctx.stroke();
                }
                // i18n-ignore
                "merc" => {
                    let r = 4.6 * icon_scale;
                    ctx.begin_path();
                    ctx.move_to(cx, cy - r);
                    ctx.line_to(cx + r * 0.9, cy + r * 0.75);
                    ctx.line_to(cx - r * 0.9, cy + r * 0.75);
                    ctx.close_path();
                    ctx.set_fill_style_str(if m.team == 0 {
                        s.team_color[0].as_str()
                    } else if m.team == 1 {
                        s.team_color[1].as_str()
                    } else {
                        // i18n-ignore
                        "#f5a623"
                    });
                    ctx.fill();
                    // i18n-ignore
                    ctx.set_stroke_style_str("#f5c542");
                    ctx.set_line_width(1.0);
                    ctx.stroke();
                }
                // i18n-ignore
                "summon" => {
                    diamond(ctx, cx, cy, 3.2 * icon_scale);
                    let bucket = if m.team == 0 {
                        s.team_color[0].as_str()
                    } else if m.team == 1 {
                        s.team_color[1].as_str()
                    } else {
                        s.neutral_color
                    };
                    ctx.set_fill_style_str(bucket);
                    ctx.fill();
                    // i18n-ignore
                    ctx.set_stroke_style_str("#e8eaf2");
                    ctx.set_line_width(0.8);
                    ctx.stroke();
                }
                _ => {
                    let bucket = match m.team {
                        0 => 0,
                        1 => 1,
                        _ => 2,
                    };
                    lane_pts[bucket].push((cx, cy));
                }
            }
        }
        let colors = [
            s.team_color[0].as_str(),
            s.team_color[1].as_str(),
            s.neutral_color,
        ];
        ctx.set_global_alpha(0.55);
        for (bucket, coords) in lane_pts.iter().enumerate() {
            if coords.is_empty() {
                continue;
            }
            ctx.begin_path();
            for &(cx, cy) in coords {
                ctx.rect(cx - half, cy - half, sq, sq);
            }
            ctx.set_fill_style_str(colors[bucket]);
            ctx.fill();
        }
        ctx.set_global_alpha(1.0);
    }

    // 4. Structures: cached offscreen layer at 1x, crisp vector shapes when zoomed.
    if !zoomed {
        cache.scratch_mask.clear();
        cache
            .scratch_mask
            .resize(s.data.structures.len().div_ceil(64), 0);
        for (i, st) in s.data.structures.iter().enumerate() {
            // i18n-ignore
            if st.kind == "other" {
                continue;
            }
            if st.destroyed_at.is_some_and(|d| t >= d) {
                cache.scratch_mask[i / 64] |= 1u64 << (i % 64);
            }
        }
        let skey: StructKey = (ak, bw, bh);
        let struct_dirty = cache.struct_layer.is_none()
            || cache.struct_key != Some(skey)
            || cache.destroyed_mask != cache.scratch_mask;
        if struct_dirty {
            if cache.struct_layer.is_none() {
                cache.struct_layer = CachedLayer::new(bw, bh);
            }
            if let Some(layer) = cache.struct_layer.as_ref() {
                layer.ensure_size(bw, bh);
                let lctx = &layer.ctx;
                let _ = lctx.set_transform(sx, 0.0, 0.0, sy, 0.0, 0.0);
                lctx.clear_rect(0.0, 0.0, lw, lh);
                for (i, st) in s.data.structures.iter().enumerate() {
                    let (fx, fy) = proj.map_norm(st.x, st.y);
                    let (cx, cy) = (fx * lw, fy * lh);
                    let destroyed = (cache.scratch_mask[i / 64] & (1u64 << (i % 64))) != 0;
                    draw_structure_shape(
                        lctx,
                        &st.kind,
                        cx,
                        cy,
                        1.0,
                        &s.team_color[usize::from(st.team == 1)],
                        destroyed,
                    );
                }
                cache.struct_key = Some(skey);
                cache.destroyed_mask.clear();
                cache.destroyed_mask.extend_from_slice(&cache.scratch_mask);
            }
        }
        if let Some(layer) = cache.struct_layer.as_ref() {
            let _ = ctx.set_transform(1.0, 0.0, 0.0, 1.0, 0.0, 0.0);
            let _ = ctx.draw_image_with_html_canvas_element(&layer.canvas, 0.0, 0.0);
            let _ = ctx.set_transform(sx, 0.0, 0.0, sy, 0.0, 0.0);
        }
    } else {
        for st in &s.data.structures {
            // i18n-ignore
            if st.kind == "other" {
                continue;
            }
            let (cx, cy) = project_screen(st.x, st.y);
            if offscreen(cx, cy, lw, lh, 24.0) {
                continue;
            }
            let destroyed = st.destroyed_at.is_some_and(|d| t >= d);
            draw_structure_shape(
                ctx,
                &st.kind,
                cx,
                cy,
                icon_scale,
                &s.team_color[usize::from(st.team == 1)],
                destroyed,
            );
        }
    }

    // 5. Spacing / Isolation overlay.
    if s.overlays.spacing {
        let snap = s.data.spacing_analysis(t);
        ctx.set_line_width(1.2);
        let _ = ctx.set_line_dash(&dash_4_4);
        ctx.set_global_alpha(0.45);
        for &(ia, ib, _dist) in &snap.links {
            let (Some(a), Some(b)) = (
                sample_at(&s.data.heroes[ia], t),
                sample_at(&s.data.heroes[ib], t),
            ) else {
                continue;
            };
            let (ax, ay) = project_screen(a.0, a.1);
            let (bx, by) = project_screen(b.0, b.1);
            ctx.begin_path();
            ctx.move_to(ax, ay);
            ctx.line_to(bx, by);
            ctx.set_stroke_style_str(&s.team_color[s.hero_styles[ia].team]);
            ctx.stroke();
        }
        let _ = ctx.set_line_dash(&dash_solid);
        ctx.set_global_alpha(0.9);
        let iso_r = cam.hero_radius_screen(HERO_R) + 7.0;
        for &idx in &snap.isolated {
            if let Some((gx, gy, true)) = sample_at(&s.data.heroes[idx], t) {
                let (cx, cy) = project_screen(gx, gy);
                if offscreen(cx, cy, lw, lh, iso_r + 6.0) {
                    continue;
                }
                circle(ctx, cx, cy, iso_r);
                // i18n-ignore
                ctx.set_stroke_style_str("#ff9f43");
                ctx.set_line_width(2.0);
                ctx.stroke();
            }
        }
        ctx.set_global_alpha(1.0);
    }

    // 6. Hero motion trails (strictly clipped to active life interval).
    if s.overlays.trails_sec > 0.0 {
        ctx.set_line_width(2.0);
        // i18n-ignore
        ctx.set_line_cap("round");
        for (idx, track) in s.data.heroes.iter().enumerate() {
            let pts = s.data.hero_trail(track, t, s.overlays.trails_sec);
            if pts.len() < 2 {
                continue;
            }
            let dim_mul = if s.followed_player.is_some_and(|p| p != track.player_id) {
                0.35
            } else {
                0.78
            };
            ctx.set_stroke_style_str(&s.team_color[s.hero_styles[idx].team]);
            for pair in pts.windows(2) {
                let (ax, ay) = project_screen(pair[0].0, pair[0].1);
                let (bx, by) = project_screen(pair[1].0, pair[1].1);
                if offscreen(ax, ay, lw, lh, 40.0) && offscreen(bx, by, lw, lh, 40.0) {
                    continue;
                }
                ctx.set_global_alpha(pair[1].2 * dim_mul);
                ctx.begin_path();
                ctx.move_to(ax, ay);
                ctx.line_to(bx, by);
                ctx.stroke();
            }
        }
        ctx.set_global_alpha(1.0);
    }

    // 7. Team Vision Fog-of-War mask.
    if s.overlays.fog != FogMode::Off {
        draw_fog(ctx, cache, s, proj, (bw, bh), (lw, lh));
        let _ = ctx.set_transform(sx, 0.0, 0.0, sy, 0.0, 0.0);
    }

    // 8. Move-click ghosts for followed/spotlighted hero.
    if let Some(pid) = s.followed_player {
        if let Some(track) = s.data.heroes.iter().find(|h| h.player_id == pid) {
            for (gx, gy, alpha) in s.data.move_clicks_near(track, t, 4.0) {
                let (cx, cy) = project_screen(gx, gy);
                if offscreen(cx, cy, lw, lh, 12.0) {
                    continue;
                }
                ctx.set_global_alpha(alpha * 0.65);
                circle(ctx, cx, cy, 4.5);
                // i18n-ignore
                ctx.set_stroke_style_str("#7ef0d6");
                ctx.set_line_width(1.2);
                ctx.stroke();
            }
            ctx.set_global_alpha(1.0);
        }
    }

    // 9. Skillshot cast target vectors.
    if s.overlays.vectors {
        for ct in cast_targets_near(&s.data.cast_targets, t, 1.5) {
            let Some((hidx, track)) = s
                .data
                .heroes
                .iter()
                .enumerate()
                .find(|(_, h)| h.player_id == ct.player_id)
            else {
                continue;
            };
            let Some((hx, hy, _)) = sample_at(track, ct.t) else {
                continue;
            };
            let alpha = (1.0 - (t - ct.t) / 1.5).clamp(0.0, 1.0);
            let (ax, ay) = project_screen(hx, hy);
            let (bx, by) = project_screen(ct.tx, ct.ty);
            if offscreen(ax, ay, lw, lh, 60.0) && offscreen(bx, by, lw, lh, 60.0) {
                continue;
            }
            ctx.set_global_alpha(alpha * 0.8);
            ctx.set_stroke_style_str(if ct.heroic {
                // i18n-ignore
                "#f5c542"
            } else {
                s.team_color[s.hero_styles[hidx].team].as_str()
            });
            ctx.set_line_width(if ct.heroic { 2.2 } else { 1.3 });
            ctx.begin_path();
            ctx.move_to(ax, ay);
            ctx.line_to(bx, by);
            ctx.stroke();
            circle(ctx, bx, by, if ct.heroic { 3.5 } else { 2.2 });
            ctx.set_fill_style_str(if ct.heroic {
                // i18n-ignore
                "#f5c542"
            } else {
                s.team_color[s.hero_styles[hidx].team].as_str()
            });
            ctx.fill();
        }
        ctx.set_global_alpha(1.0);
    }

    // 10. Heroes (portraits, facing chevron, mount halo, heroic R pulse, respawn countdown).
    let hero_r = cam.hero_radius_screen(HERO_R);
    let active_heroics = heroic_casts_near(&s.data.heroic_casts, t, 1.2);
    for (idx, track) in s.data.heroes.iter().enumerate() {
        let Some((gx, gy, alive)) = sample_at(track, t) else {
            continue;
        };
        let (cx, cy) = project_screen(gx, gy);
        if offscreen(cx, cy, lw, lh, hero_r + 24.0) {
            continue;
        }
        let style = &s.hero_styles[idx];
        let is_followed = s.followed_player == Some(track.player_id);
        let dimmed = s.followed_player.is_some() && !is_followed;
        let base_alpha = if alive {
            if dimmed {
                0.45
            } else {
                1.0
            }
        } else if dimmed {
            0.22
        } else {
            0.42
        };
        ctx.set_global_alpha(base_alpha);

        // Velocity chevron & mount halo
        if alive {
            if let Some((vx, vy, tps)) = s.data.hero_velocity(track, t) {
                if tps >= MOUNT_SPEED_THRESHOLD_TPS {
                    circle(ctx, cx, cy, hero_r + 6.0);
                    // i18n-ignore
                    ctx.set_stroke_style_str("rgba(245, 224, 140, 0.78)");
                    ctx.set_line_width(1.6);
                    ctx.stroke();
                }
                if tps >= 0.4 {
                    let (fx0, fy0) = proj.map_norm(gx, gy);
                    let (fx1, fy1) = proj.map_norm(gx + vx * 0.1, gy + vy * 0.1);
                    let ang = (fy1 - fy0).atan2(fx1 - fx0);
                    let tip = hero_r + 8.5;
                    let base = hero_r + 3.5;
                    ctx.begin_path();
                    ctx.move_to(cx + tip * ang.cos(), cy + tip * ang.sin());
                    ctx.line_to(
                        cx + base * (ang - 0.36).cos(),
                        cy + base * (ang - 0.36).sin(),
                    );
                    ctx.line_to(
                        cx + base * (ang + 0.36).cos(),
                        cy + base * (ang + 0.36).sin(),
                    );
                    ctx.close_path();
                    ctx.set_fill_style_str(&s.team_color[style.team]);
                    ctx.fill();
                }
            }
        }

        // Spotlight ring
        if is_followed {
            circle(ctx, cx, cy, hero_r + 6.5);
            // i18n-ignore
            ctx.set_stroke_style_str("#ffffff");
            ctx.set_line_width(2.0);
            ctx.stroke();
        }

        // Heroic R expanding gold ring pulse (~1.2s)
        for hc in &active_heroics {
            if hc.player_id == track.player_id {
                let frac = ((t - hc.t) / 1.2).clamp(0.0, 1.0);
                let pulse_r = hero_r + 4.0 + frac * 22.0;
                ctx.set_global_alpha((1.0 - frac) * 0.95);
                circle(ctx, cx, cy, pulse_r);
                // i18n-ignore
                ctx.set_stroke_style_str("#f5c542");
                ctx.set_line_width(3.0 * (1.0 - frac * 0.5));
                ctx.stroke();
                ctx.set_global_alpha(base_alpha);
            }
        }

        // Team ring
        circle(ctx, cx, cy, hero_r + 2.8);
        ctx.set_line_width(2.0);
        ctx.set_stroke_style_str(&s.team_color[style.team]);
        ctx.stroke();

        // Clipped portrait or initials fallback
        let mut drew = false;
        if let Some(url) = style.icon_url.as_deref() {
            if let Some(img) = (s.icon_lookup)(url) {
                ctx.save();
                circle(ctx, cx, cy, hero_r);
                ctx.clip();
                let _ = ctx.draw_image_with_html_image_element_and_dw_and_dh(
                    &img,
                    cx - hero_r,
                    cy - hero_r,
                    hero_r * 2.0,
                    hero_r * 2.0,
                );
                ctx.restore();
                drew = true;
            }
        }
        if !drew {
            circle(ctx, cx, cy, hero_r);
            ctx.set_fill_style_str(&s.team_color[style.team]);
            ctx.fill();
            if let Some(ini) = style.initials.as_deref() {
                // i18n-ignore
                ctx.set_fill_style_str("#0b0c11");
                // i18n-ignore
                ctx.set_font("bold 8px sans-serif");
                // i18n-ignore
                ctx.set_text_align("center");
                // i18n-ignore
                ctx.set_text_baseline("middle");
                let _ = ctx.fill_text(ini, cx, cy);
            }
        }

        // Universe ring
        circle(ctx, cx, cy, hero_r);
        ctx.set_line_width(1.4);
        ctx.set_stroke_style_str(&style.ring_color);
        ctx.stroke();

        // Regular ability cast flash (~0.6s)
        let flash = cast_flash(&track.casts, t);
        if flash > 0.0 {
            circle(ctx, cx, cy, hero_r + 5.0);
            ctx.set_line_width(2.0);
            // i18n-ignore
            ctx.set_stroke_style_str(&format!("rgba(255, 255, 255, {flash})"));
            ctx.stroke();
        }

        // Dead cross + respawn countdown
        if !alive {
            // i18n-ignore
            ctx.set_stroke_style_str("#e8eaf2");
            ctx.set_line_width(1.5);
            ctx.begin_path();
            cross(ctx, cx, cy, 4.5);
            ctx.stroke();
            if let Some(rem) = s.data.respawn_remaining(track, t) {
                let sec = rem.ceil().max(0.0) as u32;
                // i18n-ignore
                let txt = format!("{sec}s");
                ctx.set_global_alpha(0.92);
                rounded_rect(ctx, cx - 12.0, cy + hero_r + 2.0, 24.0, 12.0, 4.0);
                // i18n-ignore
                ctx.set_fill_style_str("rgba(10, 12, 20, 0.85)");
                ctx.fill();
                // i18n-ignore
                ctx.set_fill_style_str("#f7c1c1");
                // i18n-ignore
                ctx.set_font("bold 8.5px JetBrains Mono, Consolas, monospace");
                // i18n-ignore
                ctx.set_text_align("center");
                // i18n-ignore
                ctx.set_text_baseline("middle");
                let _ = ctx.fill_text(&txt, cx, cy + hero_r + 8.5);
                ctx.set_global_alpha(base_alpha);
            }
        }

        // Recent talent pick badge (0..=3s)
        if track
            .talents
            .iter()
            .any(|tp| (0.0..=TALENT_MARKER_WINDOW_SEC).contains(&(t - tp.t)))
        {
            let (bx, by) = (cx + hero_r + 2.0, cy - hero_r - 2.0);
            circle(ctx, bx, by, 5.8);
            // i18n-ignore
            ctx.set_fill_style_str("#f5c542");
            ctx.fill();
            // i18n-ignore
            ctx.set_stroke_style_str("#1a1500");
            ctx.set_line_width(1.0);
            ctx.stroke();
            // i18n-ignore
            ctx.set_fill_style_str("#1a1500");
            // i18n-ignore
            ctx.set_font("bold 8px sans-serif");
            // i18n-ignore
            ctx.set_text_align("center");
            // i18n-ignore
            ctx.set_text_baseline("middle");
            let _ = ctx.fill_text("↑", bx, by + 0.5);
        }
    }
    ctx.set_global_alpha(1.0);

    // 11. Death markers & kill/assist arcs (2.5s window).
    for d in deaths_near(&s.data.deaths, t) {
        let (vx, vy) = project_screen(d.x, d.y);
        let dt = t - d.t;
        if dt <= 2.5 {
            let alpha = (1.0 - dt / 2.5).clamp(0.0, 1.0);
            let draw_arc = |pid: i64, killer: bool| {
                let Some((hidx, track)) = s
                    .data
                    .heroes
                    .iter()
                    .enumerate()
                    .find(|(_, h)| h.player_id == pid)
                else {
                    return;
                };
                let Some((px, py, _)) = sample_at(track, d.t) else {
                    return;
                };
                let (ax, ay) = project_screen(px, py);
                let mx = 0.5 * (ax + vx);
                let my = 0.5 * (ay + vy) - 22.0;
                ctx.set_global_alpha(alpha * if killer { 0.92 } else { 0.55 });
                ctx.set_stroke_style_str(&s.team_color[s.hero_styles[hidx].team]);
                ctx.set_line_width(if killer { 2.3 } else { 1.3 });
                let _ = ctx.set_line_dash(if killer { &dash_solid } else { &dash_4_4 });
                ctx.begin_path();
                ctx.move_to(ax, ay);
                ctx.quadratic_curve_to(mx, my, vx, vy);
                ctx.stroke();
            };
            if let Some(kpid) = d.killer_player_id {
                draw_arc(kpid, true);
            }
            for &apid in &d.assist_player_ids {
                draw_arc(apid, false);
            }
            let _ = ctx.set_line_dash(&dash_solid);
            ctx.set_global_alpha(1.0);
        }
        if !offscreen(vx, vy, lw, lh, 12.0) {
            ctx.set_stroke_style_str(&s.team_color[1]);
            ctx.set_line_width(2.0);
            ctx.begin_path();
            cross(ctx, vx, vy, 6.0);
            ctx.stroke();
        }
    }

    // 12. Map pings (3s animated concentric ripple).
    if s.overlays.pings {
        for p in pings_near(&s.data.pings, t, 3.0) {
            let (px, py) = project_screen(p.x, p.y);
            if offscreen(px, py, lw, lh, 40.0) {
                continue;
            }
            let frac = ((t - p.t) / 3.0).clamp(0.0, 1.0);
            let r1 = 6.0 + frac * 26.0;
            let r2 = 3.0 + (frac * 1.6).min(1.0) * 16.0;
            let col = if p.team == 1 {
                s.team_color[1].as_str()
            } else {
                s.team_color[0].as_str()
            };
            ctx.set_stroke_style_str(col);
            ctx.set_global_alpha((1.0 - frac) * 0.9);
            ctx.set_line_width(2.0);
            circle(ctx, px, py, r1);
            ctx.stroke();
            ctx.set_line_width(1.2);
            circle(ctx, px, py, r2);
            ctx.stroke();
            circle(ctx, px, py, 2.8);
            ctx.set_fill_style_str(col);
            ctx.fill();
        }
        ctx.set_global_alpha(1.0);
    }

    // 13. Timed chat bubbles (4s pill anchored near speaker).
    if s.overlays.chat {
        // i18n-ignore
        ctx.set_font("10px Figtree, Segoe UI, sans-serif");
        // i18n-ignore
        ctx.set_text_align("center");
        // i18n-ignore
        ctx.set_text_baseline("middle");
        for cb in chat_near(&s.data.chat, t, 4.0) {
            let Some(track) = s.data.heroes.iter().find(|h| h.player_id == cb.player_id) else {
                continue;
            };
            let Some((gx, gy, _)) = sample_at(track, t) else {
                continue;
            };
            let (hx, hy) = project_screen(gx, gy);
            let label = truncate_chars(&cb.text, 30);
            let tw = ctx.measure_text(&label).map(|m| m.width()).unwrap_or(60.0);
            let pw = (tw + 14.0).clamp(32.0, 210.0);
            let ph = 18.0;
            let bx = (hx - pw * 0.5).clamp(4.0, (lw - pw - 4.0).max(4.0));
            let by = (hy - hero_r - ph - 8.0).clamp(HUD_BAR_H + 10.0, (lh - ph - 4.0).max(4.0));
            let alpha = ((4.0 - (t - cb.t)) * 1.4).clamp(0.0, 0.95);
            ctx.set_global_alpha(alpha);
            rounded_rect(ctx, bx, by, pw, ph, 9.0);
            // i18n-ignore
            ctx.set_fill_style_str("rgba(12, 14, 24, 0.88)");
            ctx.fill();
            ctx.set_stroke_style_str(if cb.team == 1 {
                s.team_color[1].as_str()
            } else {
                s.team_color[0].as_str()
            });
            ctx.set_line_width(1.2);
            ctx.stroke();
            // i18n-ignore
            ctx.set_fill_style_str("#e8eaf2");
            let _ = ctx.fill_text(&label, bx + pw * 0.5, by + ph * 0.5 + 0.5);
        }
        ctx.set_global_alpha(1.0);
    }

    // 14. World-anchored telestrator strokes.
    for st in s.strokes {
        draw_stroke(ctx, st, cam, lw, lh);
    }
    if let Some(active) = s.active_stroke {
        draw_stroke(ctx, active, cam, lw, lh);
    }

    // 15. Distance / Range Ruler (live tiles readout + 5.5 / 7 / 11 tile rings).
    if let Some((p0, p1)) = s.ruler {
        let (x0, y0) = cam.map_to_screen(p0.0, p0.1, lw, lh);
        let (x1, y1) = cam.map_to_screen(p1.0, p1.1, lw, lh);
        let _ = ctx.set_line_dash(&dash_4_4);
        ctx.set_line_width(1.0);
        // i18n-ignore
        ctx.set_stroke_style_str("rgba(245, 197, 66, 0.42)");
        for ref_tiles in [5.5_f64, 7.0, 11.0] {
            let (rx, ry) = tiles_to_norm_radius(ref_tiles, map_size);
            let rpx = rx * pscale * lw * cam.zoom;
            let rpy = ry * pscale * lh * cam.zoom;
            ctx.begin_path();
            let _ = ctx.ellipse(
                x0,
                y0,
                rpx.max(2.0),
                rpy.max(2.0),
                0.0,
                0.0,
                std::f64::consts::TAU,
            );
            ctx.stroke();
        }
        let _ = ctx.set_line_dash(&dash_solid);
        // i18n-ignore
        ctx.set_stroke_style_str("#f5c542");
        ctx.set_line_width(2.0);
        ctx.begin_path();
        ctx.move_to(x0, y0);
        ctx.line_to(x1, y1);
        ctx.stroke();
        let (g0x, g0y) = proj.unmap_norm(p0.0, p0.1);
        let (g1x, g1y) = proj.unmap_norm(p1.0, p1.1);
        let tiles = tile_distance(g0x, g0y, g1x, g1y, map_size);
        // i18n-ignore
        let label = format!("{tiles:.1} t");
        let mx = 0.5 * (x0 + x1);
        let my = 0.5 * (y0 + y1) - 12.0;
        rounded_rect(ctx, mx - 24.0, my - 9.0, 48.0, 18.0, 9.0);
        // i18n-ignore
        ctx.set_fill_style_str("rgba(10, 12, 20, 0.90)");
        ctx.fill();
        // i18n-ignore
        ctx.set_stroke_style_str("#f5c542");
        ctx.set_line_width(1.0);
        ctx.stroke();
        // i18n-ignore
        ctx.set_fill_style_str("#f5c542");
        // i18n-ignore
        ctx.set_font("bold 10px JetBrains Mono, Consolas, monospace");
        // i18n-ignore
        ctx.set_text_align("center");
        // i18n-ignore
        ctx.set_text_baseline("middle");
        let _ = ctx.fill_text(&label, mx, my + 0.5);
    }

    // 16. Interactive corner minimap PiP.
    draw_pip(ctx, s, proj, lw, lh);

    // 17. Broadcast HUD bar (baked onto canvas so WebM exports include it).
    draw_hud(ctx, s, lw);
}

/// Renders the compact pro interactive timeline (XP sparkline, fight bands, death ticks,
/// objective diamonds, Lv 10/20 milestones, A-B loop bracket, playhead).
pub fn draw_timeline(
    ctx: &web_sys::CanvasRenderingContext2d,
    data: &Model,
    fights: &[FightWindow],
    xp_pts: &[(f64, f64)],
    ab_loop: Option<(f64, f64)>,
    t: f64,
    backing: (u32, u32),
) {
    let (bw, bh) = backing;
    let w = f64::from(bw);
    let h = f64::from(bh);
    let dur = data.meta.duration_sec.max(1.0);
    let _ = ctx.set_transform(1.0, 0.0, 0.0, 1.0, 0.0, 0.0);
    ctx.clear_rect(0.0, 0.0, w, h);

    // Track base
    // i18n-ignore
    ctx.set_fill_style_str("#0f121d");
    ctx.fill_rect(0.0, 0.0, w, h);

    // Fight highlight bands
    // i18n-ignore
    ctx.set_fill_style_str("rgba(255, 140, 66, 0.24)");
    for f in fights {
        let x0 = (f.start_t / dur).clamp(0.0, 1.0) * w;
        let x1 = (f.end_t / dur).clamp(0.0, 1.0) * w;
        ctx.fill_rect(x0, 0.0, (x1 - x0).max(2.0), h);
    }

    // Midline
    let mid = h * 0.5;
    // i18n-ignore
    ctx.set_stroke_style_str("rgba(255, 255, 255, 0.12)");
    ctx.set_line_width(1.0);
    ctx.begin_path();
    ctx.move_to(0.0, mid);
    ctx.line_to(w, mid);
    ctx.stroke();

    // XP / level advantage sparkline
    if xp_pts.len() >= 2 {
        let max_diff = xp_pts.iter().map(|(_, d)| d.abs()).fold(2.0_f64, f64::max);
        let y_of = |d: f64| mid - (d / max_diff).clamp(-1.0, 1.0) * (h * 0.36);

        ctx.begin_path();
        ctx.move_to(xp_pts[0].0 * w, mid);
        for &(frac, diff) in xp_pts {
            ctx.line_to(frac * w, y_of(diff));
        }
        ctx.line_to(xp_pts[xp_pts.len() - 1].0 * w, mid);
        ctx.close_path();
        // i18n-ignore
        ctx.set_fill_style_str("rgba(133, 183, 235, 0.20)");
        ctx.fill();

        ctx.begin_path();
        for (i, &(frac, diff)) in xp_pts.iter().enumerate() {
            let px = frac * w;
            let py = y_of(diff);
            if i == 0 {
                ctx.move_to(px, py);
            } else {
                ctx.line_to(px, py);
            }
        }
        // i18n-ignore
        ctx.set_stroke_style_str("#afa9ec");
        ctx.set_line_width(1.5);
        ctx.stroke();
    }

    // Lv 10 / Lv 20 gold milestones
    // i18n-ignore
    ctx.set_stroke_style_str("rgba(245, 197, 66, 0.75)");
    ctx.set_line_width(1.4);
    for lv in &data.levels {
        if lv.level == 10 || lv.level == 20 {
            let x = (lv.t / dur).clamp(0.0, 1.0) * w;
            ctx.begin_path();
            ctx.move_to(x, 0.0);
            ctx.line_to(x, h);
            ctx.stroke();
        }
    }

    // Objective cyan diamonds
    // i18n-ignore
    ctx.set_fill_style_str("#4dd0e1");
    for o in &data.objectives {
        let x = (o.t / dur).clamp(0.0, 1.0) * w;
        diamond(ctx, x, h * 0.22, 4.0);
        ctx.fill();
    }

    // Red death ticks
    // i18n-ignore
    ctx.set_fill_style_str("rgba(226, 75, 74, 0.85)");
    for d in &data.deaths {
        let x = (d.t / dur).clamp(0.0, 1.0) * w;
        ctx.fill_rect(x - 1.0, h - 10.0, 2.0, 10.0);
    }

    // A-B loop bracket
    if let Some((a, b)) = ab_loop {
        if a < b {
            let xa = (a / dur).clamp(0.0, 1.0) * w;
            let xb = (b / dur).clamp(0.0, 1.0) * w;
            // i18n-ignore
            ctx.set_fill_style_str("rgba(93, 202, 165, 0.16)");
            ctx.fill_rect(xa, 0.0, (xb - xa).max(2.0), h);
            // i18n-ignore
            ctx.set_stroke_style_str("#5dcaa5");
            ctx.set_line_width(2.5);
            ctx.begin_path();
            ctx.move_to(xa, 0.0);
            ctx.line_to(xa, h);
            ctx.move_to(xb, 0.0);
            ctx.line_to(xb, h);
            ctx.stroke();
        }
    }

    // Playhead
    let px = (t / dur).clamp(0.0, 1.0) * w;
    // i18n-ignore
    ctx.set_stroke_style_str("#ffffff");
    ctx.set_line_width(2.0);
    ctx.begin_path();
    ctx.move_to(px, 0.0);
    ctx.line_to(px, h);
    ctx.stroke();
    // i18n-ignore
    ctx.set_fill_style_str("#ffffff");
    ctx.begin_path();
    ctx.move_to(px - 5.0, 0.0);
    ctx.line_to(px + 5.0, 0.0);
    ctx.line_to(px, 6.0);
    ctx.close_path();
    ctx.fill();
}
