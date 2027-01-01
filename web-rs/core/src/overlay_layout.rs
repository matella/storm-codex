//! Shared wire contract for the layout editor and OBS renderer.

pub mod simulation;
mod wire;
pub use wire::*;

use crate::json::j_str;
use serde_json::{Map, Value as J};

pub const GRID_CELL_PX: i32 = 24;

impl WidgetType {
    pub const ALL: [Self; 9] = [
        Self::Ticker,
        Self::Widget,
        Self::Queue,
        Self::Recap,
        Self::StreamPool,
        Self::PatchBanner,
        Self::RecordFlash,
        Self::Nemesis,
        Self::Goal,
    ];
}

fn j_i32(v: &J, key: &str) -> Option<i32> {
    v.get(key)
        .and_then(J::as_i64)
        .and_then(|n| i32::try_from(n).ok())
}

fn j_req_str(v: &J, key: &str) -> Option<String> {
    v.get(key).and_then(J::as_str).map(str::to_owned)
}

#[must_use]
pub fn parse_summary(v: &J) -> Option<OverlayLayoutSummary> {
    Some(OverlayLayoutSummary {
        // i18n-ignore
        id: j_req_str(v, "id")?,
        // i18n-ignore
        name: j_req_str(v, "name")?,
        // i18n-ignore
        created_at: j_req_str(v, "created_at")?,
        // i18n-ignore
        updated_at: j_req_str(v, "updated_at")?,
    })
}

#[must_use]
pub fn parse_summaries(v: &J) -> Option<Vec<OverlayLayoutSummary>> {
    v.as_array()?.iter().map(parse_summary).collect()
}

#[must_use]
pub fn parse_widget(v: &J) -> Option<WidgetInstance> {
    let outer = v.as_object()?;
    if outer.keys().any(|k| {
        !matches!(
            k.as_str(),
            // i18n-ignore
            "id" | "widget_type"
                | "grid_x" // i18n-ignore
                | "grid_y" // i18n-ignore
                | "grid_w" // i18n-ignore
                | "grid_h" // i18n-ignore
                | "z_order" // i18n-ignore
                | "settings" // i18n-ignore
        )
    }) {
        return None;
    }
    // i18n-ignore
    let id = j_req_str(v, "id")?;
    // i18n-ignore
    let grid_x = j_i32(v, "grid_x")?;
    // i18n-ignore
    let grid_y = j_i32(v, "grid_y")?;
    // i18n-ignore
    let grid_w = j_i32(v, "grid_w")?;
    // i18n-ignore
    let grid_h = j_i32(v, "grid_h")?;
    // i18n-ignore
    let z_order = j_i32(v, "z_order")?;
    // i18n-ignore
    let obj = v.get("settings")?.as_object()?;
    // i18n-ignore
    let settings = match j_str(v, "widget_type").as_str() {
        // i18n-ignore
        "widget" => {
            // i18n-ignore
            if obj.keys().any(|k| k != "me") {
                return None;
            }
            // i18n-ignore
            let me = match obj.get("me") {
                None => None,
                Some(val) => Some(PlayerName::try_from(val.as_str()?.to_owned()).ok()?),
            };
            WidgetSettings::Widget(WidgetOptions { me })
        }
        kind => {
            if !obj.is_empty() {
                return None;
            }
            match kind {
                // i18n-ignore
                "ticker" => WidgetSettings::Ticker {},
                // i18n-ignore
                "queue" => WidgetSettings::Queue {},
                // i18n-ignore
                "recap" => WidgetSettings::Recap {},
                // i18n-ignore
                "stream-pool" => WidgetSettings::StreamPool {},
                // i18n-ignore
                "patch-banner" => WidgetSettings::PatchBanner {},
                // i18n-ignore
                "record-flash" => WidgetSettings::RecordFlash {},
                // i18n-ignore
                "nemesis" => WidgetSettings::Nemesis {},
                // i18n-ignore
                "goal" => WidgetSettings::Goal {},
                _ => return None,
            }
        }
    };
    Some(WidgetInstance {
        id,
        placement: WidgetPlacement {
            grid_x,
            grid_y,
            grid_w,
            grid_h,
            z_order,
            settings,
        },
    })
}

#[must_use]
pub fn parse_widgets(v: &J) -> Option<Vec<WidgetInstance>> {
    v.as_array()?.iter().map(parse_widget).collect()
}

#[must_use]
pub fn parse_layout(v: &J) -> Option<OverlayLayout> {
    let summary = parse_summary(v)?;
    // i18n-ignore
    let widgets = parse_widgets(v.get("widgets")?)?;
    Some(OverlayLayout { summary, widgets })
}

fn placement_to_map(p: &WidgetPlacement) -> Map<String, J> {
    let (kind, settings) = match &p.settings {
        // i18n-ignore
        WidgetSettings::Ticker {} => ("ticker", Map::new()),
        WidgetSettings::Widget(opts) => {
            let mut m = Map::new();
            if let Some(me) = &opts.me {
                // i18n-ignore
                m.insert("me".into(), J::String(me.clone().into()));
            }
            // i18n-ignore
            ("widget", m)
        }
        // i18n-ignore
        WidgetSettings::Queue {} => ("queue", Map::new()),
        // i18n-ignore
        WidgetSettings::Recap {} => ("recap", Map::new()),
        // i18n-ignore
        WidgetSettings::StreamPool {} => ("stream-pool", Map::new()),
        // i18n-ignore
        WidgetSettings::PatchBanner {} => ("patch-banner", Map::new()),
        // i18n-ignore
        WidgetSettings::RecordFlash {} => ("record-flash", Map::new()),
        // i18n-ignore
        WidgetSettings::Nemesis {} => ("nemesis", Map::new()),
        // i18n-ignore
        WidgetSettings::Goal {} => ("goal", Map::new()),
    };
    let mut m = Map::new();
    // i18n-ignore
    m.insert("widget_type".into(), J::String(kind.into()));
    // i18n-ignore
    m.insert("grid_x".into(), J::from(p.grid_x));
    // i18n-ignore
    m.insert("grid_y".into(), J::from(p.grid_y));
    // i18n-ignore
    m.insert("grid_w".into(), J::from(p.grid_w));
    // i18n-ignore
    m.insert("grid_h".into(), J::from(p.grid_h));
    // i18n-ignore
    m.insert("z_order".into(), J::from(p.z_order));
    // i18n-ignore
    m.insert("settings".into(), J::Object(settings));
    m
}

/// Manual JSON encoding avoids instantiating `serde`'s `FlatMapSerializer` in WASM bundles.
#[must_use]
pub fn save_layout_json(data: &SaveOverlayLayout) -> String {
    let widgets: Vec<J> = data
        .widgets
        .iter()
        .map(|p| J::Object(placement_to_map(p)))
        .collect();
    let mut m = Map::new();
    // i18n-ignore
    m.insert("name".into(), J::String(data.name.clone()));
    // i18n-ignore
    m.insert("widgets".into(), J::Array(widgets));
    J::Object(m).to_string()
}

/// Manual JSON encoding for the builder preview `postMessage` payload.
#[must_use]
pub fn preview_json(kind: &str, version: u8, widgets: &[WidgetInstance]) -> String {
    let items: Vec<J> = widgets
        .iter()
        .map(|w| {
            let mut m = placement_to_map(&w.placement);
            // i18n-ignore
            m.insert("id".into(), J::String(w.id.clone()));
            J::Object(m)
        })
        .collect();
    let mut m = Map::new();
    // i18n-ignore
    m.insert("type".into(), J::String(kind.into()));
    // i18n-ignore
    m.insert("version".into(), J::from(version));
    // i18n-ignore
    m.insert("widgets".into(), J::Array(items));
    J::Object(m).to_string()
}
