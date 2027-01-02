//! Pure Replay 2D Pro engine: camera/viewport transforms, fight detection & auto-zoom director,
//! auto slow-mo, motion/telemetry queries, geometry/spacing analysis, XP timeline curve, and
//! world-anchored telestrator strokes. Re-exported from `crate::replay2d`.

use crate::replay2d::{
    alive_at, sample_at, CastTarget, ChatBubble, Death, HeroTrack, HeroicCast, MapPing, Replay2D,
};

/// Fallback map dimensions (tiles) when `meta.map_size` is absent or invalid.
pub const DEFAULT_MAP_SIZE: [f64; 2] = [220.0, 160.0];
/// Minimum camera zoom (full map visible).
pub const MIN_ZOOM: f64 = 1.0;
/// Maximum camera zoom.
pub const MAX_ZOOM: f64 = 12.0;
/// Movement speed threshold (tiles/sec) indicating a mounted hero.
pub const MOUNT_SPEED_THRESHOLD_TPS: f64 = 5.4;
/// Distance threshold (tiles) for same-team spacing links and isolated hero detection.
pub const SPACING_THRESHOLD_TILES: f64 = 12.0;

const FIGHT_CLUSTER_GAP_SEC: f64 = 14.0;
const FIGHT_LEAD_IN_SEC: f64 = 5.0;
const FIGHT_LEAD_OUT_SEC: f64 = 4.0;
const FIGHT_MIN_ZOOM: f64 = 2.0;
const FIGHT_MAX_ZOOM: f64 = 8.0;

const SLOWMO_MIN_FACTOR: f64 = 0.35;
const SLOWMO_LEAD_IN_SEC: f64 = 1.2;
const SLOWMO_CORE_BEFORE_SEC: f64 = 0.4;
const SLOWMO_CORE_AFTER_SEC: f64 = 0.8;
const SLOWMO_LEAD_OUT_SEC: f64 = 1.8;

/// Normalized 2D camera over `[0, 1] x [0, 1]` map space.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    /// Center X in normalized map coordinates (`0..=1`).
    pub cx: f64,
    /// Center Y in normalized map coordinates (`0..=1`).
    pub cy: f64,
    /// Zoom factor clamped to `MIN_ZOOM..=MAX_ZOOM` (`1.0..=12.0`).
    pub zoom: f64,
}

impl Default for Camera {
    fn default() -> Self {
        Camera {
            cx: 0.5,
            cy: 0.5,
            zoom: MIN_ZOOM,
        }
    }
}

impl Camera {
    /// Creates a clamped camera.
    #[must_use]
    pub fn new(cx: f64, cy: f64, zoom: f64) -> Self {
        let mut cam = Camera { cx, cy, zoom };
        cam.clamp();
        cam
    }

    /// Resets the camera to the full-map view `(0.5, 0.5, 1.0)`.
    pub fn reset(&mut self) {
        *self = Camera::default();
    }

    /// Clamps `zoom` to `1.0..=12.0` and keeps the visible viewport inside `[0, 1]`.
    pub fn clamp(&mut self) {
        if !self.zoom.is_finite() {
            self.zoom = MIN_ZOOM;
        }
        self.zoom = self.zoom.clamp(MIN_ZOOM, MAX_ZOOM);
        let half = 0.5 / self.zoom;
        if !self.cx.is_finite() {
            self.cx = 0.5;
        }
        if !self.cy.is_finite() {
            self.cy = 0.5;
        }
        self.cx = self.cx.clamp(half, 1.0 - half);
        self.cy = self.cy.clamp(half, 1.0 - half);
    }

    /// Visible viewport rectangle `(x0, y0, w, h)` in normalized `0..1` map space.
    #[must_use]
    pub fn viewport_rect(&self) -> (f64, f64, f64, f64) {
        let zoom = if self.zoom.is_finite() {
            self.zoom.clamp(MIN_ZOOM, MAX_ZOOM)
        } else {
            MIN_ZOOM
        };
        let half = 0.5 / zoom;
        let cx = if self.cx.is_finite() {
            self.cx.clamp(half, 1.0 - half)
        } else {
            0.5
        };
        let cy = if self.cy.is_finite() {
            self.cy.clamp(half, 1.0 - half)
        } else {
            0.5
        };
        let w = 1.0 / zoom;
        let h = 1.0 / zoom;
        (cx - half, cy - half, w, h)
    }

    /// Zooms to `next_zoom` while keeping the map point under viewport fraction `(anchor_nx, anchor_ny)`
    /// (`0..=1` across the visible canvas) anchored in place, then clamps to map bounds.
    pub fn zoom_at(&mut self, next_zoom: f64, anchor_nx: f64, anchor_ny: f64) {
        self.clamp();
        let next = if next_zoom.is_finite() {
            next_zoom.clamp(MIN_ZOOM, MAX_ZOOM)
        } else {
            return;
        };
        let ax = if anchor_nx.is_finite() {
            anchor_nx.clamp(0.0, 1.0)
        } else {
            0.5
        };
        let ay = if anchor_ny.is_finite() {
            anchor_ny.clamp(0.0, 1.0)
        } else {
            0.5
        };
        let mx = self.cx + (ax - 0.5) / self.zoom;
        let my = self.cy + (ay - 0.5) / self.zoom;
        self.zoom = next;
        self.cx = mx - (ax - 0.5) / next;
        self.cy = my - (ay - 0.5) / next;
        self.clamp();
    }

    /// Pans the camera by `(dx_norm, dy_norm)` measured as **fractions of the visible viewport**
    /// (e.g. `pan_by(0.1, 0.0)` moves the camera center right by `0.1 / zoom` in map space), then clamps.
    pub fn pan_by(&mut self, dx_norm: f64, dy_norm: f64) {
        self.clamp();
        if dx_norm.is_finite() {
            self.cx += dx_norm / self.zoom;
        }
        if dy_norm.is_finite() {
            self.cy += dy_norm / self.zoom;
        }
        self.clamp();
    }

    /// Frame-rate independent exponential smoothing toward `(target_cx, target_cy, target_zoom)`.
    /// Zoom interpolates in log-space for perceptually smooth scaling.
    pub fn ease_toward(
        &mut self,
        target_cx: f64,
        target_cy: f64,
        target_zoom: f64,
        dt_sec: f64,
        speed: f64,
    ) {
        self.clamp();
        if !dt_sec.is_finite() || dt_sec <= 0.0 || !speed.is_finite() || speed <= 0.0 {
            return;
        }
        let mut target = Camera::new(target_cx, target_cy, target_zoom);
        target.clamp();
        let k = 1.0 - (-speed * dt_sec).exp();
        self.cx += (target.cx - self.cx) * k;
        self.cy += (target.cy - self.cy) * k;
        let log_z = self.zoom.ln() + (target.zoom.ln() - self.zoom.ln()) * k;
        self.zoom = log_z.exp();
        if (self.cx - target.cx).abs() < 1e-5 {
            self.cx = target.cx;
        }
        if (self.cy - target.cy).abs() < 1e-5 {
            self.cy = target.cy;
        }
        if (self.zoom - target.zoom).abs() < 1e-4 {
            self.zoom = target.zoom;
        }
        self.clamp();
    }

    /// Converts canvas/screen coordinates `(sx, sy)` inside a `(vw, vh)` viewport to normalized map coordinates.
    #[must_use]
    pub fn screen_to_map(&self, sx: f64, sy: f64, vw: f64, vh: f64) -> (f64, f64) {
        if vw <= 0.0 || vh <= 0.0 || !vw.is_finite() || !vh.is_finite() {
            return (self.cx, self.cy);
        }
        let (x0, y0, w, h) = self.viewport_rect();
        (x0 + (sx / vw) * w, y0 + (sy / vh) * h)
    }

    /// Converts normalized map coordinates `(mx, my)` to canvas/screen coordinates inside a `(vw, vh)` viewport.
    #[must_use]
    pub fn map_to_screen(&self, mx: f64, my: f64, vw: f64, vh: f64) -> (f64, f64) {
        if vw <= 0.0 || vh <= 0.0 || !vw.is_finite() || !vh.is_finite() {
            return (0.0, 0.0);
        }
        let (x0, y0, w, h) = self.viewport_rect();
        (((mx - x0) / w) * vw, ((my - y0) / h) * vh)
    }

    /// Screen-space hero portrait radius smoothly scaled with zoom so `12×` stays crisp without crowding.
    #[must_use]
    pub fn hero_radius_screen(&self, base_r: f64) -> f64 {
        let zoom = if self.zoom.is_finite() {
            self.zoom.clamp(MIN_ZOOM, MAX_ZOOM)
        } else {
            MIN_ZOOM
        };
        base_r * (1.0 + 0.35 * zoom.ln())
    }
}

/// Detected teamfight window used by the fight list, timeline highlights, and auto-zoom director.
#[derive(Clone, Debug, PartialEq)]
pub struct FightWindow {
    pub start_t: f64,
    pub end_t: f64,
    pub peak_t: f64,
    pub cx: f64,
    pub cy: f64,
    pub blue_deaths: u32,
    pub red_deaths: u32,
    pub total_deaths: u32,
    pub recommended_zoom: f64,
}

impl FightWindow {
    /// Window length in seconds.
    #[must_use]
    pub fn duration(&self) -> f64 {
        (self.end_t - self.start_t).max(0.0)
    }

    /// Whether `t` falls within `[start_t, end_t]`.
    #[must_use]
    pub fn is_active(&self, t: f64) -> bool {
        t >= self.start_t && t <= self.end_t
    }

    /// Total kills scored by the given team (`0` = blue, `1` = red).
    #[must_use]
    pub fn team_kills(&self, team: i64) -> u32 {
        match team {
            0 => self.red_deaths,
            1 => self.blue_deaths,
            _ => 0,
        }
    }
}

struct FightAnchor {
    t: f64,
    x: f64,
    y: f64,
    victim_team: Option<i64>,
    is_death: bool,
}

/// Smooth playback speed multiplier that dips toward `0.35×` around death moments when `auto_slowmo` is enabled.
/// Never exceeds `base_speed`.
#[must_use]
pub fn effective_speed(base_speed: f64, t: f64, deaths: &[Death], auto_slowmo: bool) -> f64 {
    if !auto_slowmo || !base_speed.is_finite() || base_speed <= SLOWMO_MIN_FACTOR {
        return base_speed;
    }
    let mut best_factor = base_speed;
    let lo = deaths.partition_point(|d| d.t < t - SLOWMO_LEAD_OUT_SEC);
    let hi = deaths.partition_point(|d| d.t <= t + SLOWMO_LEAD_IN_SEC);
    for d in &deaths[lo..hi] {
        let dt = t - d.t;
        let factor = if !(-SLOWMO_LEAD_IN_SEC..=SLOWMO_LEAD_OUT_SEC).contains(&dt) {
            base_speed
        } else if dt <= -SLOWMO_CORE_BEFORE_SEC {
            let frac = (dt + SLOWMO_LEAD_IN_SEC) / (SLOWMO_LEAD_IN_SEC - SLOWMO_CORE_BEFORE_SEC);
            base_speed + (SLOWMO_MIN_FACTOR - base_speed) * frac.clamp(0.0, 1.0)
        } else if dt <= SLOWMO_CORE_AFTER_SEC {
            SLOWMO_MIN_FACTOR
        } else {
            let frac = (dt - SLOWMO_CORE_AFTER_SEC) / (SLOWMO_LEAD_OUT_SEC - SLOWMO_CORE_AFTER_SEC);
            SLOWMO_MIN_FACTOR + (base_speed - SLOWMO_MIN_FACTOR) * frac.clamp(0.0, 1.0)
        };
        if factor < best_factor {
            best_factor = factor;
        }
    }
    best_factor.min(base_speed)
}

/// Skillshot cast targets within `[t - window_sec, t]`. Assumes `targets` is sorted ascending by `t`.
#[must_use]
pub fn cast_targets_near(targets: &[CastTarget], t: f64, window_sec: f64) -> Vec<&CastTarget> {
    if window_sec <= 0.0 || !window_sec.is_finite() {
        return Vec::new();
    }
    let lo = targets.partition_point(|c| c.t < t - window_sec);
    let hi = targets.partition_point(|c| c.t <= t);
    targets[lo..hi].iter().collect()
}

/// Heroic (`R`) casts within `[t - window_sec, t]`. Assumes `casts` is sorted ascending by `t`.
#[must_use]
pub fn heroic_casts_near(casts: &[HeroicCast], t: f64, window_sec: f64) -> Vec<&HeroicCast> {
    if window_sec <= 0.0 || !window_sec.is_finite() {
        return Vec::new();
    }
    let lo = casts.partition_point(|c| c.t < t - window_sec);
    let hi = casts.partition_point(|c| c.t <= t);
    casts[lo..hi].iter().collect()
}

/// Map pings within `[t - window_sec, t]`. Assumes `pings` is sorted ascending by `t`.
#[must_use]
pub fn pings_near(pings: &[MapPing], t: f64, window_sec: f64) -> Vec<&MapPing> {
    if window_sec <= 0.0 || !window_sec.is_finite() {
        return Vec::new();
    }
    let lo = pings.partition_point(|p| p.t < t - window_sec);
    let hi = pings.partition_point(|p| p.t <= t);
    pings[lo..hi].iter().collect()
}

/// Chat bubbles within `[t - window_sec, t]`. Assumes `chat` is sorted ascending by `t`.
#[must_use]
pub fn chat_near(chat: &[ChatBubble], t: f64, window_sec: f64) -> Vec<&ChatBubble> {
    if window_sec <= 0.0 || !window_sec.is_finite() {
        return Vec::new();
    }
    let lo = chat.partition_point(|c| c.t < t - window_sec);
    let hi = chat.partition_point(|c| c.t <= t);
    chat[lo..hi].iter().collect()
}

/// Euclidean distance in map tiles between two normalized `0..1` coordinates.
#[must_use]
pub fn tile_distance(x1: f64, y1: f64, x2: f64, y2: f64, map_size: [f64; 2]) -> f64 {
    ((x2 - x1) * map_size[0]).hypot((y2 - y1) * map_size[1])
}

/// Converts a radius in map tiles into normalized `(rx, ry)` ellipse radii, handling non-square maps.
#[must_use]
pub fn tiles_to_norm_radius(tiles: f64, map_size: [f64; 2]) -> (f64, f64) {
    if !tiles.is_finite()
        || tiles <= 0.0
        || !map_size[0].is_finite()
        || !map_size[1].is_finite()
        || map_size[0] <= 0.0
        || map_size[1] <= 0.0
    {
        return (0.0, 0.0);
    }
    (tiles / map_size[0], tiles / map_size[1])
}

/// Same-team hero spacing snapshot at a single timestamp.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SpacingSnapshot {
    /// Pairs `(hero_idx_a, hero_idx_b, tile_dist)` of living same-team heroes closer than `SPACING_THRESHOLD_TILES`.
    pub links: Vec<(usize, usize, f64)>,
    /// Indices into `Replay2D::heroes` for living heroes whose nearest living ally is `>= SPACING_THRESHOLD_TILES` away.
    pub isolated: Vec<usize>,
}

/// Tool mode for the world-anchored telestrator.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StrokeTool {
    Pen,
    Arrow,
    Circle,
}

/// Annotation stroke stored in normalized `0..1` map space so it stays anchored during zoom and pan.
#[derive(Clone, Debug, PartialEq)]
pub struct WorldStroke {
    pub tool: StrokeTool,
    pub color: String,
    pub points: Vec<(f64, f64)>,
}

impl WorldStroke {
    /// Starts a new stroke at normalized map coordinate `start` (clamped to `0..=1`).
    #[must_use]
    pub fn new(tool: StrokeTool, color: impl Into<String>, start: (f64, f64)) -> Self {
        let clamped = (start.0.clamp(0.0, 1.0), start.1.clamp(0.0, 1.0));
        WorldStroke {
            tool,
            color: color.into(),
            points: vec![clamped],
        }
    }

    /// Appends or updates the stroke's tip point in normalized `0..=1` map space.
    pub fn push_point(&mut self, p: (f64, f64)) {
        if !p.0.is_finite() || !p.1.is_finite() {
            return;
        }
        let clamped = (p.0.clamp(0.0, 1.0), p.1.clamp(0.0, 1.0));
        match self.tool {
            StrokeTool::Pen => {
                if let Some(&last) = self.points.last() {
                    if (clamped.0 - last.0).hypot(clamped.1 - last.1) < 1e-4 {
                        return;
                    }
                }
                self.points.push(clamped);
            }
            StrokeTool::Arrow | StrokeTool::Circle => {
                if self.points.len() < 2 {
                    self.points.push(clamped);
                } else {
                    self.points[1] = clamped;
                }
            }
        }
    }

    /// Whether the stroke has enough non-degenerate geometry to render.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        match self.tool {
            StrokeTool::Pen => self.points.len() >= 2,
            StrokeTool::Arrow | StrokeTool::Circle => {
                self.points.len() >= 2
                    && (self.points[1].0 - self.points[0].0)
                        .hypot(self.points[1].1 - self.points[0].1)
                        > 1e-4
            }
        }
    }
}

impl Replay2D {
    /// Map size in tiles, falling back to `DEFAULT_MAP_SIZE` when `meta.map_size` is missing or invalid.
    #[must_use]
    pub fn effective_map_size(&self) -> [f64; 2] {
        self.meta.map_size.unwrap_or(DEFAULT_MAP_SIZE)
    }

    fn player_team(&self, player_id: i64) -> Option<i64> {
        self.players
            .iter()
            .find(|p| p.player_id == player_id)
            .and_then(|p| p.team)
    }

    fn hero_by_player(&self, player_id: i64) -> Option<&HeroTrack> {
        self.heroes.iter().find(|h| h.player_id == player_id)
    }

    /// Clusters deaths and heroic casts into distinct teamfight windows with lead-in/out padding,
    /// centroid `(cx, cy)`, death counts, and spread-based recommended zoom clamped to `2.0..=8.0`.
    #[must_use]
    pub fn detect_fights(&self) -> Vec<FightWindow> {
        let mut anchors: Vec<FightAnchor> =
            Vec::with_capacity(self.deaths.len() + self.heroic_casts.len());
        for d in &self.deaths {
            if !d.t.is_finite() {
                continue;
            }
            let victim_team = d.victim_player_id.and_then(|pid| self.player_team(pid));
            anchors.push(FightAnchor {
                t: d.t,
                x: d.x.clamp(0.0, 1.0),
                y: d.y.clamp(0.0, 1.0),
                victim_team,
                is_death: true,
            });
        }
        for h in &self.heroic_casts {
            if !h.t.is_finite() {
                continue;
            }
            if let Some(track) = self.hero_by_player(h.player_id) {
                if let Some((x, y, true)) = sample_at(track, h.t) {
                    anchors.push(FightAnchor {
                        t: h.t,
                        x: x.clamp(0.0, 1.0),
                        y: y.clamp(0.0, 1.0),
                        victim_team: None,
                        is_death: false,
                    });
                }
            }
        }
        if anchors.is_empty() {
            return Vec::new();
        }
        anchors.sort_by(|a, b| a.t.total_cmp(&b.t));

        let max_t = if self.meta.duration_sec.is_finite() && self.meta.duration_sec > 0.0 {
            self.meta.duration_sec
        } else {
            f64::INFINITY
        };

        let mut fights = Vec::new();
        let mut start_idx = 0usize;
        while start_idx < anchors.len() {
            let mut end_idx = start_idx;
            while end_idx + 1 < anchors.len()
                && anchors[end_idx + 1].t - anchors[end_idx].t <= FIGHT_CLUSTER_GAP_SEC
            {
                end_idx += 1;
            }
            let cluster = &anchors[start_idx..=end_idx];
            let death_count = cluster.iter().filter(|a| a.is_death).count();
            let heroic_count = cluster.len() - death_count;
            if death_count >= 1 || heroic_count >= 2 {
                let raw_start = cluster[0].t;
                let raw_end = cluster[cluster.len() - 1].t;
                let start_t = (raw_start - FIGHT_LEAD_IN_SEC).max(0.0);
                let end_t = (raw_end + FIGHT_LEAD_OUT_SEC).min(max_t);

                let mut blue_deaths = 0u32;
                let mut red_deaths = 0u32;
                let mut sum_x = 0.0;
                let mut sum_y = 0.0;
                let mut w_count = 0.0;
                for a in cluster {
                    if a.is_death {
                        match a.victim_team {
                            Some(0) => blue_deaths += 1,
                            Some(1) => red_deaths += 1,
                            _ => {}
                        }
                    }
                    if death_count == 0 || a.is_death {
                        sum_x += a.x;
                        sum_y += a.y;
                        w_count += 1.0;
                    }
                }
                let cx = (sum_x / w_count).clamp(0.0, 1.0);
                let cy = (sum_y / w_count).clamp(0.0, 1.0);

                let mut peak_t = 0.5 * (raw_start + raw_end);
                let mut best_density = 0usize;
                for a in cluster {
                    if death_count > 0 && !a.is_death {
                        continue;
                    }
                    let density = cluster
                        .iter()
                        .filter(|b| (death_count == 0 || b.is_death) && (b.t - a.t).abs() <= 4.0)
                        .count();
                    if density > best_density {
                        best_density = density;
                        peak_t = a.t;
                    }
                }

                let mut spread = 0.0f64;
                for a in cluster {
                    let dist = (a.x - cx).abs().max((a.y - cy).abs());
                    if dist > spread {
                        spread = dist;
                    }
                }
                for hero in &self.heroes {
                    if let Some((hx, hy, true)) = sample_at(hero, peak_t) {
                        let dist = (hx - cx).abs().max((hy - cy).abs());
                        if dist <= 0.28 && dist > spread {
                            spread = dist;
                        }
                    }
                }
                let recommended_zoom =
                    (0.5 / (spread * 1.45).max(0.06)).clamp(FIGHT_MIN_ZOOM, FIGHT_MAX_ZOOM);

                fights.push(FightWindow {
                    start_t,
                    end_t,
                    peak_t,
                    cx,
                    cy,
                    blue_deaths,
                    red_deaths,
                    total_deaths: death_count as u32,
                    recommended_zoom,
                });
            }
            start_idx = end_idx + 1;
        }
        fights
    }

    /// Computes target camera `(cx, cy, zoom)` for the auto-zoom director at time `t`.
    /// Follows `followed_player` when provided and visible; otherwise tracks the active fight
    /// centroid/zoom, returning to full map `(0.5, 0.5, 1.0)` during quiet periods.
    #[must_use]
    pub fn director_target(
        &self,
        t: f64,
        fights: &[FightWindow],
        followed_player: Option<i64>,
    ) -> (f64, f64, f64) {
        let active_fight = fights.iter().find(|f| f.is_active(t));
        if let Some(pid) = followed_player {
            if let Some(track) = self.hero_by_player(pid) {
                if let Some((x, y, _alive)) = sample_at(track, t) {
                    let zoom = active_fight
                        .map(|f| f.recommended_zoom.clamp(2.5, 6.0))
                        .unwrap_or(4.0);
                    return (x.clamp(0.0, 1.0), y.clamp(0.0, 1.0), zoom);
                }
            }
        }
        if let Some(fight) = active_fight {
            return (fight.cx, fight.cy, fight.recommended_zoom);
        }
        (0.5, 0.5, MIN_ZOOM)
    }

    /// Instantaneous velocity `(vx, vy, tiles_per_sec)` at `t` for a living hero.
    /// `vx`/`vy` are normalized map units per second; `tiles_per_sec` uses `effective_map_size()`.
    #[must_use]
    pub fn hero_velocity(&self, hero: &HeroTrack, t: f64) -> Option<(f64, f64, f64)> {
        let (_, _, alive) = sample_at(hero, t)?;
        if !alive {
            return None;
        }
        let dt = 0.25;
        let t0 = t - dt;
        let t1 = t + dt;
        let p0 = sample_at(hero, t0)?;
        let p1 = sample_at(hero, t1)?;
        let (ax, ay, ta) = if p0.2 {
            (p0.0, p0.1, t0)
        } else {
            let cur = sample_at(hero, t)?;
            (cur.0, cur.1, t)
        };
        let (bx, by, tb) = if p1.2 {
            (p1.0, p1.1, t1)
        } else {
            let cur = sample_at(hero, t)?;
            (cur.0, cur.1, t)
        };
        let span = tb - ta;
        if span <= 1e-6 {
            return Some((0.0, 0.0, 0.0));
        }
        let vx = (bx - ax) / span;
        let vy = (by - ay) / span;
        let [map_w, map_h] = self.effective_map_size();
        let tps = (vx * map_w).hypot(vy * map_h);
        Some((vx, vy, tps))
    }

    /// Hero trail points `(x, y, alpha_0_1)` over `[t - window_sec, t]`, strictly clipped to the
    /// hero's active life interval so trails never draw straight across death/respawn jumps.
    #[must_use]
    pub fn hero_trail(&self, hero: &HeroTrack, t: f64, window_sec: f64) -> Vec<(f64, f64, f64)> {
        if window_sec <= 0.0 || !window_sec.is_finite() || hero.samples.is_empty() {
            return Vec::new();
        }
        let Some(iv) = hero.life.iter().find(|iv| t >= iv.from && t <= iv.to) else {
            return Vec::new();
        };
        let window_start = t - window_sec;
        let start_t = window_start.max(iv.from);
        let mut pts = Vec::new();
        let alpha_at = |ts: f64| ((ts - window_start) / window_sec).clamp(0.0, 1.0);

        if let Some((x, y, _)) = sample_at(hero, start_t) {
            pts.push((x, y, alpha_at(start_t)));
        }
        let lo = hero.samples.partition_point(|s| s.t <= start_t);
        let hi = hero.samples.partition_point(|s| s.t < t);
        for s in &hero.samples[lo..hi] {
            if pts
                .last()
                .is_none_or(|&(lx, ly, _)| (s.x - lx).hypot(s.y - ly) > 1e-5)
            {
                pts.push((s.x, s.y, alpha_at(s.t)));
            }
        }
        if let Some((x, y, _)) = sample_at(hero, t) {
            if pts
                .last()
                .is_none_or(|&(lx, ly, _)| (x - lx).hypot(y - ly) > 1e-5)
            {
                pts.push((x, y, 1.0));
            }
        }
        pts
    }

    /// Move-click / extrapolated (`exact == false`) samples within `[t - window_sec, t]`, returning
    /// `(x, y, alpha_0_1)` where newest clicks have alpha `1.0`.
    #[must_use]
    pub fn move_clicks_near(
        &self,
        hero: &HeroTrack,
        t: f64,
        window_sec: f64,
    ) -> Vec<(f64, f64, f64)> {
        if window_sec <= 0.0 || !window_sec.is_finite() {
            return Vec::new();
        }
        let lo = hero.samples.partition_point(|s| s.t < t - window_sec);
        let hi = hero.samples.partition_point(|s| s.t <= t);
        let mut out = Vec::new();
        for s in &hero.samples[lo..hi] {
            if !s.exact {
                let alpha = (1.0 - (t - s.t) / window_sec).clamp(0.0, 1.0);
                out.push((s.x, s.y, alpha));
            }
        }
        out
    }

    /// Remaining seconds until respawn if `hero` is dead at `t` and has a future life interval.
    #[must_use]
    pub fn respawn_remaining(&self, hero: &HeroTrack, t: f64) -> Option<f64> {
        if alive_at(&hero.life, t) {
            return None;
        }
        hero.life
            .iter()
            .filter(|iv| iv.from > t)
            .map(|iv| iv.from - t)
            .min_by(f64::total_cmp)
            .map(|rem| rem.max(0.0))
    }

    /// `(blue_level, red_level)` at timestamp `t` (both start at `1`).
    #[must_use]
    pub fn team_levels_at(&self, t: f64) -> (u8, u8) {
        let mut blue = 1u8;
        let mut red = 1u8;
        for tick in &self.levels {
            if tick.t <= t {
                let lvl = tick.level.clamp(1, 30) as u8;
                match tick.team {
                    0 => blue = blue.max(lvl),
                    1 => red = red.max(lvl),
                    _ => {}
                }
            }
        }
        (blue, red)
    }

    /// `(blue_alive, red_alive)` counts at timestamp `t`.
    #[must_use]
    pub fn alive_counts_at(&self, t: f64) -> (u8, u8) {
        let mut blue = 0u8;
        let mut red = 0u8;
        for hero in &self.heroes {
            if let Some((_, _, true)) = sample_at(hero, t) {
                match self.player_team(hero.player_id) {
                    Some(0) => blue = blue.saturating_add(1),
                    Some(1) => red = red.saturating_add(1),
                    _ => {}
                }
            }
        }
        (blue, red)
    }

    /// Computes same-team proximity links (`< 12.0` tiles) and isolated living heroes
    /// (nearest living ally `>= 12.0` tiles away) at timestamp `t`.
    #[must_use]
    pub fn spacing_analysis(&self, t: f64) -> SpacingSnapshot {
        let map_size = self.effective_map_size();
        let mut living: Vec<(usize, i64, f64, f64)> = Vec::new();
        for (idx, hero) in self.heroes.iter().enumerate() {
            if let (Some(team), Some((x, y, true))) =
                (self.player_team(hero.player_id), sample_at(hero, t))
            {
                living.push((idx, team, x, y));
            }
        }

        let mut links = Vec::new();
        let mut isolated = Vec::new();
        for &(idx_a, team_a, ax, ay) in &living {
            let mut nearest_ally: Option<f64> = None;
            for &(idx_b, team_b, bx, by) in &living {
                if idx_a == idx_b || team_a != team_b {
                    continue;
                }
                let dist = tile_distance(ax, ay, bx, by, map_size);
                if nearest_ally.is_none_or(|n| dist < n) {
                    nearest_ally = Some(dist);
                }
                if idx_a < idx_b && dist < SPACING_THRESHOLD_TILES {
                    links.push((idx_a, idx_b, dist));
                }
            }
            if let Some(nearest) = nearest_ally {
                if nearest >= SPACING_THRESHOLD_TILES {
                    isolated.push(idx_a);
                }
            }
        }
        SpacingSnapshot { links, isolated }
    }

    /// Normalized `(t_frac, level_diff)` sparkline points (`blue_level - red_level`) across the match.
    #[must_use]
    pub fn xp_timeline_points(&self, samples: usize) -> Vec<(f64, f64)> {
        if samples == 0 {
            return Vec::new();
        }
        if samples == 1 {
            let (b, r) = self.team_levels_at(0.0);
            return vec![(0.0, f64::from(b) - f64::from(r))];
        }
        let dur = if self.meta.duration_sec.is_finite() && self.meta.duration_sec > 0.0 {
            self.meta.duration_sec
        } else {
            0.0
        };
        let denom = (samples - 1) as f64;
        (0..samples)
            .map(|i| {
                let frac = i as f64 / denom;
                let (b, r) = self.team_levels_at(frac * dur);
                (frac, f64::from(b) - f64::from(r))
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::replay2d::{Interval, LevelTick, Meta, PlayerMeta, Sample};

    fn demo_replay() -> Replay2D {
        Replay2D {
            meta: Meta {
                map_name: "Cursed Hollow".to_owned(),
                map_size: Some([200.0, 200.0]),
                duration_sec: 600.0,
            },
            players: vec![
                PlayerMeta {
                    player_id: 1,
                    team: Some(0),
                    ..Default::default()
                },
                PlayerMeta {
                    player_id: 2,
                    team: Some(0),
                    ..Default::default()
                },
                PlayerMeta {
                    player_id: 6,
                    team: Some(1),
                    ..Default::default()
                },
                PlayerMeta {
                    player_id: 7,
                    team: Some(1),
                    ..Default::default()
                },
            ],
            heroes: vec![
                HeroTrack {
                    player_id: 1,
                    samples: vec![
                        Sample {
                            t: 0.0,
                            x: 0.2,
                            y: 0.5,
                            exact: true,
                        },
                        Sample {
                            t: 10.0,
                            x: 0.5,
                            y: 0.5,
                            exact: false,
                        },
                        Sample {
                            t: 20.0,
                            x: 0.1,
                            y: 0.1,
                            exact: true,
                        },
                        Sample {
                            t: 30.0,
                            x: 0.2,
                            y: 0.1,
                            exact: true,
                        },
                    ],
                    life: vec![
                        Interval {
                            from: 0.0,
                            to: 10.0,
                        },
                        Interval {
                            from: 20.0,
                            to: 600.0,
                        },
                    ],
                    ..Default::default()
                },
                HeroTrack {
                    player_id: 2,
                    samples: vec![
                        Sample {
                            t: 0.0,
                            x: 0.23,
                            y: 0.5,
                            exact: true,
                        },
                        Sample {
                            t: 30.0,
                            x: 0.23,
                            y: 0.5,
                            exact: true,
                        },
                    ],
                    life: vec![Interval {
                        from: 0.0,
                        to: 600.0,
                    }],
                    ..Default::default()
                },
                HeroTrack {
                    player_id: 6,
                    samples: vec![
                        Sample {
                            t: 0.0,
                            x: 0.52,
                            y: 0.52,
                            exact: true,
                        },
                        Sample {
                            t: 300.0,
                            x: 0.52,
                            y: 0.52,
                            exact: true,
                        },
                    ],
                    life: vec![Interval {
                        from: 0.0,
                        to: 600.0,
                    }],
                    ..Default::default()
                },
                HeroTrack {
                    player_id: 7,
                    samples: vec![
                        Sample {
                            t: 0.0,
                            x: 0.85,
                            y: 0.85,
                            exact: true,
                        },
                        Sample {
                            t: 300.0,
                            x: 0.85,
                            y: 0.85,
                            exact: true,
                        },
                    ],
                    life: vec![Interval {
                        from: 0.0,
                        to: 600.0,
                    }],
                    ..Default::default()
                },
            ],
            deaths: vec![
                Death {
                    t: 100.0,
                    x: 0.50,
                    y: 0.50,
                    victim_player_id: Some(6),
                    killer_player_id: Some(1),
                    assist_player_ids: vec![2],
                },
                Death {
                    t: 105.0,
                    x: 0.55,
                    y: 0.52,
                    victim_player_id: Some(1),
                    killer_player_id: Some(7),
                    assist_player_ids: vec![],
                },
                Death {
                    t: 300.0,
                    x: 0.30,
                    y: 0.40,
                    victim_player_id: Some(7),
                    killer_player_id: Some(2),
                    assist_player_ids: vec![],
                },
            ],
            levels: vec![
                LevelTick {
                    t: 60.0,
                    team: 0,
                    level: 4,
                },
                LevelTick {
                    t: 90.0,
                    team: 1,
                    level: 3,
                },
                LevelTick {
                    t: 200.0,
                    team: 0,
                    level: 10,
                },
                LevelTick {
                    t: 250.0,
                    team: 1,
                    level: 10,
                },
            ],
            heroic_casts: vec![
                HeroicCast {
                    t: 102.0,
                    player_id: 2,
                },
                HeroicCast {
                    t: 450.0,
                    player_id: 6,
                },
                HeroicCast {
                    t: 452.0,
                    player_id: 7,
                },
            ],
            cast_targets: vec![CastTarget {
                t: 101.0,
                player_id: 1,
                tx: 0.55,
                ty: 0.55,
                heroic: true,
            }],
            pings: vec![MapPing {
                t: 99.0,
                player_id: 1,
                team: 0,
                x: 0.5,
                y: 0.5,
                kind: "assist".to_owned(),
            }],
            chat: vec![ChatBubble {
                t: 98.0,
                player_id: 2,
                team: 0,
                text: "go!".to_owned(),
            }],
            ..Default::default()
        }
    }

    #[test]
    fn camera_clamps_zooms_to_cursor_pans_and_round_trips() {
        let mut cam = Camera::default();
        assert_eq!(cam.viewport_rect(), (0.0, 0.0, 1.0, 1.0));

        // Zoom anchored at (0.75, 0.25) keeps that map point pinned under the cursor.
        let (mx_before, my_before) = cam.screen_to_map(600.0, 100.0, 800.0, 400.0);
        cam.zoom_at(4.0, 0.75, 0.25);
        let (mx_after, my_after) = cam.screen_to_map(600.0, 100.0, 800.0, 400.0);
        assert!((mx_before - mx_after).abs() < 1e-9);
        assert!((my_before - my_after).abs() < 1e-9);

        // Round-trip on non-square viewport.
        let (sx, sy) = cam.map_to_screen(mx_after, my_after, 800.0, 400.0);
        assert!((sx - 600.0).abs() < 1e-9);
        assert!((sy - 100.0).abs() < 1e-9);

        // Pan clamps to [0, 1] viewport bounds.
        cam.pan_by(10.0, -10.0);
        let (x0, y0, w, _h) = cam.viewport_rect();
        assert!((x0 + w - 1.0).abs() < 1e-9);
        assert!(y0.abs() < 1e-9);

        // Zoom clamps to 1..=12.
        cam.zoom_at(99.0, 0.5, 0.5);
        assert_eq!(cam.zoom, MAX_ZOOM);
        cam.zoom_at(0.1, 0.5, 0.5);
        assert_eq!(cam.zoom, MIN_ZOOM);
        assert_eq!(cam.cx, 0.5);
        assert_eq!(cam.cy, 0.5);

        // Ease moves monotonically toward target.
        let mut ease = Camera::default();
        ease.ease_toward(0.7, 0.3, 4.0, 0.1, 5.0);
        assert!(ease.zoom > 1.0 && ease.zoom < 4.0);
        assert!(ease.cx > 0.5 && ease.cy < 0.5);
        for _ in 0..100 {
            ease.ease_toward(0.7, 0.3, 4.0, 0.1, 5.0);
        }
        assert!((ease.zoom - 4.0).abs() < 1e-3);
        assert!((ease.cx - 0.7).abs() < 1e-3);

        // Hero radius scales gently from 1x to 12x.
        let r1 = Camera::new(0.5, 0.5, 1.0).hero_radius_screen(10.0);
        let r12 = Camera::new(0.5, 0.5, 12.0).hero_radius_screen(10.0);
        assert_eq!(r1, 10.0);
        assert!(r12 > r1 && r12 < 20.0);
    }

    #[test]
    fn fight_detection_and_director_target() {
        let data = demo_replay();
        let fights = data.detect_fights();
        assert_eq!(fights.len(), 3);

        // First fight clusters deaths at 100 and 105 + heroic at 102.
        assert_eq!(fights[0].start_t, 95.0);
        assert_eq!(fights[0].end_t, 109.0);
        assert_eq!(fights[0].blue_deaths, 1);
        assert_eq!(fights[0].red_deaths, 1);
        assert_eq!(fights[0].total_deaths, 2);
        assert!((2.0..=8.0).contains(&fights[0].recommended_zoom));

        // Second fight is solo death at 300.
        assert_eq!(fights[1].total_deaths, 1);
        assert_eq!(fights[1].red_deaths, 1);

        // Third fight is 2 heroic casts with 0 deaths.
        assert_eq!(fights[2].total_deaths, 0);
        assert!(fights[2].is_active(451.0));

        // Director tracks active fight, quiet full map, and followed player.
        assert_eq!(data.director_target(50.0, &fights, None), (0.5, 0.5, 1.0));
        let (fcx, fcy, fz) = data.director_target(102.0, &fights, None);
        assert!((fcx - fights[0].cx).abs() < 1e-9);
        assert!((fcy - fights[0].cy).abs() < 1e-9);
        assert_eq!(fz, fights[0].recommended_zoom);

        let (px, py, pz) = data.director_target(5.0, &fights, Some(2));
        assert!((px - 0.23).abs() < 1e-9 && (py - 0.5).abs() < 1e-9);
        assert_eq!(pz, 4.0);
    }

    #[test]
    fn auto_slowmo_dips_smoothly_and_never_exceeds_base() {
        let deaths = vec![Death {
            t: 10.0,
            ..Default::default()
        }];
        assert_eq!(effective_speed(2.0, 10.0, &deaths, false), 2.0);
        assert_eq!(effective_speed(2.0, 5.0, &deaths, true), 2.0);
        assert_eq!(effective_speed(2.0, 10.0, &deaths, true), SLOWMO_MIN_FACTOR);
        let lead = effective_speed(2.0, 9.2, &deaths, true);
        assert!(lead > SLOWMO_MIN_FACTOR && lead < 2.0);
        assert_eq!(effective_speed(0.25, 10.0, &deaths, true), 0.25);
    }

    #[test]
    fn velocity_trail_respawn_move_clicks_levels_alive_and_queries() {
        let data = demo_replay();
        let h1 = &data.heroes[0];

        // Moving 0.3 in x over 10s on 200-tile map = 6.0 tiles/s (mounted!).
        let (vx, vy, tps) = data.hero_velocity(h1, 5.0).unwrap();
        assert!((vx - 0.03).abs() < 1e-9);
        assert!(vy.abs() < 1e-9);
        assert!((tps - 6.0).abs() < 1e-6);
        assert!(tps >= MOUNT_SPEED_THRESHOLD_TPS);
        assert_eq!(data.hero_velocity(h1, 15.0), None);

        // Trail breaks strictly at respawn interval [20, 600].
        assert!(data.hero_trail(h1, 15.0, 10.0).is_empty());
        let trail = data.hero_trail(h1, 25.0, 10.0);
        assert!(!trail.is_empty());
        assert!((trail[0].0 - 0.1).abs() < 1e-9); // starts at respawn (0.1, 0.1), never jumps from (0.5, 0.5)
        assert!((trail.last().unwrap().2 - 1.0).abs() < 1e-9);

        // Respawn countdown while dead.
        assert_eq!(data.respawn_remaining(h1, 5.0), None);
        assert_eq!(data.respawn_remaining(h1, 14.0), Some(6.0));

        // Move clicks (`exact == false`).
        let clicks = data.move_clicks_near(h1, 12.0, 5.0);
        assert_eq!(clicks.len(), 1);
        assert!((clicks[0].2 - 0.6).abs() < 1e-9);

        // Team levels and alive counts.
        assert_eq!(data.team_levels_at(0.0), (1, 1));
        assert_eq!(data.team_levels_at(70.0), (4, 1));
        assert_eq!(data.team_levels_at(120.0), (4, 3));
        assert_eq!(data.alive_counts_at(5.0), (2, 2));
        assert_eq!(data.alive_counts_at(15.0), (1, 2));

        // Telemetry window queries.
        assert_eq!(cast_targets_near(&data.cast_targets, 102.0, 3.0).len(), 1);
        assert_eq!(heroic_casts_near(&data.heroic_casts, 103.0, 3.0).len(), 1);
        assert_eq!(pings_near(&data.pings, 100.0, 5.0).len(), 1);
        assert_eq!(chat_near(&data.chat, 100.0, 5.0).len(), 1);
    }

    #[test]
    fn geometry_spacing_xp_curve_and_telestrator() {
        let data = demo_replay();
        // Blue heroes at t=0: (0.2, 0.5) and (0.23, 0.5) => 6 tiles apart (< 12 => linked).
        // Red heroes at t=0: (0.52, 0.52) and (0.85, 0.85) => ~93 tiles apart (>= 12 => isolated).
        let snap = data.spacing_analysis(0.0);
        assert_eq!(snap.links.len(), 1);
        assert_eq!((snap.links[0].0, snap.links[0].1), (0, 1));
        assert!((snap.links[0].2 - 6.0).abs() < 1e-6);
        assert_eq!(snap.isolated, vec![2, 3]);

        // Non-square tile radius.
        let (rx, ry) = tiles_to_norm_radius(20.0, [200.0, 100.0]);
        assert!((rx - 0.1).abs() < 1e-9);
        assert!((ry - 0.2).abs() < 1e-9);

        // XP sparkline.
        let xp = data.xp_timeline_points(3);
        assert_eq!(xp.len(), 3);
        assert_eq!(xp[0], (0.0, 0.0));
        assert_eq!(xp[1], (0.5, 0.0));
        assert_eq!(xp[2], (1.0, 0.0));

        // Telestrator validation.
        let mut arrow = WorldStroke::new(StrokeTool::Arrow, "#ff0000", (0.2, 0.3));
        assert!(!arrow.is_valid());
        arrow.push_point((0.6, 0.7));
        arrow.push_point((0.8, 0.9));
        assert_eq!(arrow.points.len(), 2);
        assert_eq!(arrow.points[1], (0.8, 0.9));
        assert!(arrow.is_valid());
    }
}
