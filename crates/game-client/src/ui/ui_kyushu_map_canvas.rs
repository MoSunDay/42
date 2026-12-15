//! Backward-compatible facade for the 20x-Detail Kyushu Mountain & River Scroll Map Canvas.
//!
//! Full Three-Realms cartography implementation (`九州凡尘` / `九重天` / `十八层地狱`)
//! lives in [`crate::ui::world_map`].

use game_data::{GameData, MapSpec, RealmPlane};

use crate::ui::world_map::canvas_realms::paint_realm_map_canvas;
use crate::ui::world_map::{MapModalTab, WorldMapViewState};

/// Render the upgraded 20x-detail Kyushu Scroll Map Canvas.
/// Returns `Some((map_id, double_clicked))` when a territory landmark is clicked.
pub fn paint_kyushu_map_canvas(
    ui: &mut egui::Ui,
    size: egui::Vec2,
    _maps: &[MapSpec],
    active_map_id: &str,
    selected_map_id: &str,
) -> Option<(String, bool)> {
    let data = GameData::load_embedded().ok()?;
    let mut view = WorldMapViewState {
        active_tab: MapModalTab::Kyushu,
        selected_map_id: selected_map_id.to_string(),
        ..Default::default()
    };
    let ev = paint_realm_map_canvas(
        ui,
        size,
        RealmPlane::MortalKyushu,
        &data.realm_atlas,
        active_map_id,
        &mut view,
    );
    if let Some(id) = ev.teleport_map_id {
        Some((id, true))
    } else {
        ev.selected_map_id.map(|id| (id, false))
    }
}
