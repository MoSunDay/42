//! Natural Hair Silhouette Builder for Plain-Robe Heroes (`素白中衣` base body).
//!
//! Delegates to the modular sculpted Guofeng 3D hair engine (`actors::hair`) preserving
//! parted cranium volume, layered feathered bangs & cheek locks, sculpted buns/braids/cascades,
//! and simple plain cloth cords (ZERO metallic crowns, jeweled hairpins, or helmets until
//! a Helmet equipment piece is worn).

use std::collections::BTreeMap;

use crate::core::data::Value;
use crate::core::ir::AssetModel;

pub use super::hair::build_plain_natural_hair;

#[allow(dead_code)]
pub fn build_plain_natural_hair_compat(
    model: &mut AssetModel,
    head_c: [f32; 3],
    head_r: [f32; 3],
    palette: &BTreeMap<String, String>,
    appearance: &Value,
) {
    build_plain_natural_hair(model, head_c, head_r, palette, appearance);
}
