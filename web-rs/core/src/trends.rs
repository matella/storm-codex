//! Trends page: one HotS build is one patch. Port of the logic of `web/src/pages/Trends.tsx`.

use crate::json::{j_opt_i64, j_opt_str};
use crate::players::PartySizeStat;
use serde_json::Value as J;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Trend {
    pub build: i64,
    pub games: i64,
    pub blue_wins: i64,
    pub avg_length: Option<f64>,
    pub first_seen: Option<String>,
    pub last_seen: Option<String>,
    pub my_games: i64,
    pub my_wins: i64,
}

impl Trend {
    fn from_json(v: &J) -> Trend {
        Trend {
            // i18n-ignore
            build: j_opt_i64(v, "build").unwrap_or(0),
            // i18n-ignore
            games: j_opt_i64(v, "games").unwrap_or(0),
            // i18n-ignore
            blue_wins: j_opt_i64(v, "blue_wins").unwrap_or(0),
            // i18n-ignore
            avg_length: v.get("avg_length").and_then(J::as_f64),
            // i18n-ignore
            first_seen: j_opt_str(v, "first_seen"),
            // i18n-ignore
            last_seen: j_opt_str(v, "last_seen"),
            // i18n-ignore
            my_games: j_opt_i64(v, "my_games").unwrap_or(0),
            // i18n-ignore
            my_wins: j_opt_i64(v, "my_wins").unwrap_or(0),
        }
    }

    #[must_use]
    pub fn list_from_json(v: &J) -> Vec<Trend> {
        v.as_array()
            .map(|a| a.iter().map(Trend::from_json).collect())
            .unwrap_or_default()
    }
}

/// Number of patches of the chart.
pub const CHART_PATCHES: usize = 24;

/// Chronological order for the chart (the API answers newest first): the last `CHART_PATCHES` builds.
pub fn chrono(all: &[Trend]) -> Vec<Trend> {
    let mut out = all.to_vec();
    out.sort_by_key(|t| t.build);
    let skip = out.len().saturating_sub(CHART_PATCHES);
    out.split_off(skip)
}

/// Patches with at least one game of the operator.
pub fn mine(all: &[Trend]) -> Vec<&Trend> {
    all.iter().filter(|t| t.my_games > 0).collect()
}

/// Best patch of the operator with 5+ games (the first one wins ties, in API order).
pub fn best_patch(all: &[Trend]) -> Option<&Trend> {
    let rate = |t: &Trend| t.my_wins as f64 / t.my_games as f64;
    let mut best: Option<&Trend> = None;
    for t in all.iter().filter(|t| t.my_games >= 5) {
        if best.is_none_or(|b| rate(t) > rate(b)) {
            best = Some(t);
        }
    }
    best
}

/// Height of a chart bar: `max(4, p) * 0.9` percent, 4 percent without a game.
pub fn bar_height(my_games: i64, p: i64) -> String {
    if my_games > 0 {
        format!("{}%", p.max(4) as f64 * 0.9)
    } else {
        "4%".into()
    }
}

/// One validated Storm League rank reading from `GET /api/rank/history`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RankPoint {
    pub id: i64,
    pub rank_name: Option<String>,
    pub total_points: Option<i64>,
    pub points_delta: Option<i64>,
    pub promotion_required: Option<i64>,
    pub read_at: String,
    pub match_id: Option<i64>,
    pub map: Option<String>,
    pub hero: Option<String>,
    pub win: Option<bool>,
    pub played_at: Option<String>,
}

impl RankPoint {
    fn from_json(v: &J) -> RankPoint {
        RankPoint {
            // i18n-ignore
            id: v.get("id").and_then(J::as_i64).unwrap_or(0),
            // i18n-ignore
            rank_name: j_opt_str(v, "rank_name"),
            // i18n-ignore
            total_points: j_opt_i64(v, "total_points"),
            // i18n-ignore
            points_delta: j_opt_i64(v, "points_delta"),
            // i18n-ignore
            promotion_required: j_opt_i64(v, "promotion_required"),
            read_at: v
                // i18n-ignore
                .get("read_at")
                .and_then(J::as_str)
                .unwrap_or_default()
                .to_owned(),
            // i18n-ignore
            match_id: j_opt_i64(v, "match_id"),
            // i18n-ignore
            map: j_opt_str(v, "map"),
            // i18n-ignore
            hero: j_opt_str(v, "hero"),
            // i18n-ignore
            win: v.get("win").and_then(J::as_bool),
            // i18n-ignore
            played_at: j_opt_str(v, "played_at"),
        }
    }
}

/// Chronological Storm League rank history from `GET /api/rank/history`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RankHistory {
    pub entries: Vec<RankPoint>,
}

impl RankHistory {
    #[must_use]
    pub fn from_json(v: &J) -> RankHistory {
        RankHistory {
            entries: v
                // i18n-ignore
                .get("entries")
                .and_then(J::as_array)
                .map(|arr| arr.iter().map(RankPoint::from_json).collect())
                .unwrap_or_default(),
        }
    }
}

/// One plotted point in the SVG rank progression chart.
#[derive(Clone, Debug, PartialEq)]
pub struct RankPlotPoint {
    pub x: f64,
    pub y: f64,
    pub entry: RankPoint,
}

/// Precomputed SVG coordinates and vertical axis bounds for Storm League rank progression.
#[derive(Clone, Debug, PartialEq)]
pub struct RankChart {
    pub min_pts: i64,
    pub mid_pts: i64,
    pub max_pts: i64,
    pub polyline: String,
    pub points: Vec<RankPlotPoint>,
}

/// Computes SVG plot coordinates for chronological `RankPoint` readings that carry `total_points`.
/// Returns `None` when no reading has a numeric point value.
pub fn rank_chart_geometry(
    entries: &[RankPoint],
    width: f64,
    height: f64,
    pad_left: f64,
    pad_right: f64,
    pad_y: f64,
) -> Option<RankChart> {
    let valid: Vec<&RankPoint> = entries
        .iter()
        .filter(|e| e.total_points.is_some())
        .collect();
    if valid.is_empty() {
        return None;
    }
    let raw_min = valid
        .iter()
        .filter_map(|e| e.total_points)
        .min()
        .unwrap_or(0);
    let raw_max = valid
        .iter()
        .filter_map(|e| e.total_points)
        .max()
        .unwrap_or(raw_min);
    let (min_pts, max_pts) = if raw_min == raw_max {
        (raw_min - 250, raw_max + 250)
    } else {
        let margin = ((raw_max - raw_min) as f64 * 0.1).round() as i64;
        let margin = margin.max(50);
        (raw_min - margin, raw_max + margin)
    };
    let mid_pts = (min_pts + max_pts) / 2;
    let plot_w = (width - pad_left - pad_right).max(1.0);
    let plot_h = (height - 2.0 * pad_y).max(1.0);
    let span = (max_pts - min_pts).max(1) as f64;
    let n = valid.len();

    let points: Vec<RankPlotPoint> = valid
        .into_iter()
        .enumerate()
        .map(|(i, e)| {
            let x = if n == 1 {
                pad_left + plot_w / 2.0
            } else {
                pad_left + plot_w * (i as f64 / (n - 1) as f64)
            };
            let pts = e.total_points.unwrap_or(min_pts) as f64;
            let y = pad_y + plot_h * (1.0 - (pts - min_pts as f64) / span);
            RankPlotPoint {
                x: (x * 10.0).round() / 10.0,
                y: (y * 10.0).round() / 10.0,
                entry: e.clone(),
            }
        })
        .collect();

    let polyline = points
        .iter()
        .map(|p| format!("{:.1},{:.1}", p.x, p.y))
        .collect::<Vec<_>>()
        .join(" ");

    Some(RankChart {
        min_pts,
        mid_pts,
        max_pts,
        polyline,
        points,
    })
}

/// Party/stack size win-rate breakdown from `GET /api/party-stats`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PartyStats {
    pub party_sizes: Vec<PartySizeStat>,
}

impl PartyStats {
    #[must_use]
    pub fn from_json(v: &J) -> PartyStats {
        PartyStats {
            party_sizes: v
                // i18n-ignore
                .get("party_sizes")
                .and_then(J::as_array)
                .map(|arr| arr.iter().map(PartySizeStat::from_json).collect())
                .unwrap_or_default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(build: i64, my_games: i64, my_wins: i64) -> Trend {
        Trend {
            build,
            my_games,
            my_wins,
            ..Default::default()
        }
    }

    #[test]
    fn the_chart_keeps_the_last_builds_in_order() {
        let all: Vec<Trend> = (1..=30).rev().map(|b| t(b, 0, 0)).collect();
        let c = chrono(&all);
        assert_eq!(c.len(), CHART_PATCHES);
        assert_eq!((c[0].build, c[CHART_PATCHES - 1].build), (7, 30));
        assert_eq!(chrono(&[t(2, 0, 0), t(1, 0, 0)])[0].build, 1);
    }

    #[test]
    fn the_best_patch_needs_five_games() {
        let all = [t(3, 4, 4), t(2, 10, 6), t(1, 5, 4)];
        assert_eq!(best_patch(&all).map(|b| b.build), Some(1));
        assert_eq!(best_patch(&[t(1, 4, 4)]), None);
        assert_eq!(mine(&[t(1, 0, 0), t(2, 1, 1)]).len(), 1);
    }

    #[test]
    fn bar_heights_print_like_javascript() {
        assert_eq!(bar_height(10, 70), "63%");
        assert_eq!(bar_height(10, 55), "49.5%");
        assert_eq!(bar_height(10, 0), "3.6%");
        assert_eq!(bar_height(0, 0), "4%");
    }

    #[test]
    fn rank_history_and_party_stats_parse_and_plot() {
        let hist = RankHistory::from_json(&serde_json::json!({
            "entries": [
                {
                    "id": 1, "rank_name": "Gold 2", "total_points": 1200, "points_delta": null,
                    "read_at": "2026-04-01T10:00:00Z", "map": "Sky Temple", "hero": "Valla", "win": true
                },
                {
                    "id": 2, "rank_name": "Gold 2", "total_points": 1400, "points_delta": 200,
                    "read_at": "2026-04-01T11:00:00Z", "map": "Cursed Hollow", "hero": "Muradin", "win": true
                },
                {
                    "id": 3, "rank_name": null, "total_points": null, "read_at": "2026-04-01T12:00:00Z"
                }
            ]
        }));
        assert_eq!(hist.entries.len(), 3);
        let chart = rank_chart_geometry(&hist.entries, 720.0, 220.0, 56.0, 20.0, 20.0).unwrap();
        assert_eq!(chart.points.len(), 2);
        assert!(chart.points[1].y < chart.points[0].y);
        assert_eq!(chart.points[0].x, 56.0);
        assert_eq!(chart.points[1].x, 700.0);
        assert!(rank_chart_geometry(&[], 720.0, 220.0, 56.0, 20.0, 20.0).is_none());

        let single =
            rank_chart_geometry(&hist.entries[..1], 720.0, 220.0, 56.0, 20.0, 20.0).unwrap();
        assert_eq!(single.points.len(), 1);
        assert_eq!(single.points[0].x, 378.0);

        let ps = PartyStats::from_json(&serde_json::json!({
            "party_sizes": [
                { "party_size": 1, "games": 20, "wins": 11, "win_rate": 55.0 },
                { "party_size": 5, "games": 8, "wins": 6, "win_rate": 75.0 }
            ]
        }));
        assert_eq!(ps.party_sizes.len(), 2);
        assert_eq!(ps.party_sizes[1].win_rate, 75.0);
    }
}
