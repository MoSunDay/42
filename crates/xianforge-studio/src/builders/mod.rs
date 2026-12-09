pub mod external;
pub use xianforge_core::builders::{
    append_extra_parts, apply_model_edits, compile_procedural_blueprint,
};

use crate::core::data::Value;
use crate::core::ir::AssetModel;

pub fn compile_blueprint(bp: &Value) -> Result<AssetModel, String> {
    let cat = bp.get_str("category", "").to_lowercase();
    if cat == "external" {
        let mut model = external::build_external_asset(bp)?;
        apply_model_edits(&mut model, bp);
        return Ok(model);
    }
    compile_procedural_blueprint(bp)
}
