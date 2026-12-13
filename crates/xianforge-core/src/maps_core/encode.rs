//! `MapData` Value & compact-row JSON encoding.

use crate::core::data::Value;

use super::model::MapData;
use super::MAP_SCHEMA_VERSION;

impl MapData {
    pub fn to_value(&self) -> Value {
        let mut m = Value::empty_map();
        m.insert("schema_version", Value::Int(self.schema_version.max(MAP_SCHEMA_VERSION) as i64));
        m.insert("id", Value::Str(self.id.clone()));
        m.insert("name", Value::Str(self.name.clone()));
        m.insert("category", Value::Str("map".into()));
        m.insert("zone_type", Value::Str(self.zone_type.clone()));
        m.insert("bgm", Value::Str(self.bgm.clone()));
        m.insert("description", Value::Str(self.description.clone()));
        m.insert("width", Value::Int(self.width as i64));
        m.insert("height", Value::Int(self.height as i64));
        m.insert("tile_w", Value::Int(self.tile_w as i64));
        m.insert("tile_h", Value::Int(self.tile_h as i64));
        m.insert("atmosphere", self.atmosphere.to_value());
        m.insert(
            "tiles",
            Value::Seq(
                self.tiles
                    .iter()
                    .map(|row| Value::Seq(row.iter().map(|&c| Value::Int(c as i64)).collect()))
                    .collect(),
            ),
        );
        m.insert(
            "elevation",
            Value::Seq(
                self.elevation
                    .iter()
                    .map(|row| Value::Seq(row.iter().map(|&c| Value::Int(c as i64)).collect()))
                    .collect(),
            ),
        );
        m.insert(
            "walkable",
            Value::Seq(
                self.walkable
                    .iter()
                    .map(|row| Value::Seq(row.iter().map(|&c| Value::Int(c as i64)).collect()))
                    .collect(),
            ),
        );
        m.insert(
            "decals",
            Value::Seq(
                self.decals
                    .iter()
                    .map(|d| {
                        let mut dm = Value::empty_map();
                        dm.insert("x", Value::Float(((d.x as f64) * 100.0).round() / 100.0));
                        dm.insert("y", Value::Float(((d.y as f64) * 100.0).round() / 100.0));
                        dm.insert("kind", Value::Str(d.kind.clone()));
                        dm.insert("radius", Value::Float(((d.radius as f64) * 100.0).round() / 100.0));
                        if d.yaw_deg.abs() > 0.01 {
                            dm.insert("yaw_deg", Value::Float(((d.yaw_deg as f64) * 10.0).round() / 10.0));
                        }
                        dm.insert("color", Value::Str(d.color.clone()));
                        dm.insert("alpha", Value::Float(((d.alpha as f64) * 100.0).round() / 100.0));
                        dm
                    })
                    .collect(),
            ),
        );
        m.insert(
            "regions",
            Value::Seq(
                self.regions
                    .iter()
                    .map(|r| {
                        let mut rm = Value::empty_map();
                        rm.insert("name", Value::Str(r.name.clone()));
                        rm.insert("x", Value::Int(r.x as i64));
                        rm.insert("y", Value::Int(r.y as i64));
                        rm.insert("w", Value::Int(r.w as i64));
                        rm.insert("h", Value::Int(r.h as i64));
                        rm.insert("kind", Value::Str(r.kind.clone()));
                        rm
                    })
                    .collect(),
            ),
        );
        m.insert(
            "props",
            Value::Seq(
                self.props
                    .iter()
                    .map(|p| {
                        let mut pm = Value::empty_map();
                        pm.insert("x", Value::Int(p.x as i64));
                        pm.insert("y", Value::Int(p.y as i64));
                        pm.insert("asset_id", Value::Str(p.asset_id.clone()));
                        pm.insert("blocks", Value::Bool(p.blocks));
                        pm.insert("scale", Value::Float(((p.scale as f64) * 100.0).round() / 100.0));
                        if !p.label.is_empty() {
                            pm.insert("label", Value::Str(p.label.clone()));
                        }
                        if p.yaw_deg.abs() > 0.01 {
                            pm.insert("yaw_deg", Value::Float(((p.yaw_deg as f64) * 10.0).round() / 10.0));
                        }
                        if p.offset_x.abs() > 0.001 {
                            pm.insert("offset_x", Value::Float(((p.offset_x as f64) * 100.0).round() / 100.0));
                        }
                        if p.offset_y.abs() > 0.001 {
                            pm.insert("offset_y", Value::Float(((p.offset_y as f64) * 100.0).round() / 100.0));
                        }
                        if p.elevation_offset.abs() > 0.001 {
                            pm.insert("elevation_offset", Value::Float(((p.elevation_offset as f64) * 100.0).round() / 100.0));
                        }
                        if p.footprint != [1, 1] {
                            pm.insert(
                                "footprint",
                                Value::Seq(vec![Value::Int(p.footprint[0] as i64), Value::Int(p.footprint[1] as i64)]),
                            );
                        }
                        if !p.tint.is_empty() {
                            pm.insert("tint", Value::Str(p.tint.clone()));
                        }
                        if p.layer != "structure" && !p.layer.is_empty() {
                            pm.insert("layer", Value::Str(p.layer.clone()));
                        }
                        pm
                    })
                    .collect(),
            ),
        );
        m.insert(
            "markers",
            Value::Seq(
                self.markers
                    .iter()
                    .map(|mk| {
                        let mut mm = Value::empty_map();
                        mm.insert("x", Value::Int(mk.x as i64));
                        mm.insert("y", Value::Int(mk.y as i64));
                        mm.insert("kind", Value::Str(mk.kind.clone()));
                        mm.insert("label", Value::Str(mk.label.clone()));
                        if !mk.target_map.is_empty() {
                            mm.insert("target_map", Value::Str(mk.target_map.clone()));
                        }
                        if let Some(tx) = mk.target_x {
                            mm.insert("target_x", Value::Int(tx as i64));
                        }
                        if let Some(ty) = mk.target_y {
                            mm.insert("target_y", Value::Int(ty as i64));
                        }
                        if !mk.npc_role.is_empty() {
                            mm.insert("npc_role", Value::Str(mk.npc_role.clone()));
                        }
                        if mk.radius > 1 {
                            mm.insert("radius", Value::Int(mk.radius as i64));
                        }
                        mm
                    })
                    .collect(),
            ),
        );
        m
    }

    /// Format as readable compact-row JSON (each grid row on a single line, ultra gzip-friendly!).
    pub fn to_pretty_compact_json(&self) -> String {
        let esc = |s: &str| Value::Str(s.to_string()).to_json_compact();
        let grid_str = |g: &[Vec<u8>]| -> String {
            g.iter()
                .map(|row| {
                    let s: String = row
                        .iter()
                        .map(|&v| std::char::from_digit((v & 0x0f) as u32, 16).unwrap_or('0'))
                        .collect();
                    format!("    \"{s}\"")
                })
                .collect::<Vec<_>>()
                .join(",\n")
        };
        let decals_str: Vec<String> = self
            .decals
            .iter()
            .map(|d| {
                format!(
                    "    {{\"x\":{:.2},\"y\":{:.2},\"kind\":{},\"radius\":{:.2},\"yaw_deg\":{:.1},\"color\":{},\"alpha\":{:.2}}}",
                    d.x,
                    d.y,
                    esc(&d.kind),
                    d.radius,
                    d.yaw_deg,
                    esc(&d.color),
                    d.alpha
                )
            })
            .collect();
        let regions_str: Vec<String> = self
            .regions
            .iter()
            .map(|r| {
                format!(
                    "    {{\"name\":{},\"x\":{},\"y\":{},\"w\":{},\"h\":{},\"kind\":{}}}",
                    esc(&r.name),
                    r.x,
                    r.y,
                    r.w,
                    r.h,
                    esc(&r.kind)
                )
            })
            .collect();
        let props_str: Vec<String> = self
            .props
            .iter()
            .map(|p| {
                let mut fields = vec![
                    format!("\"x\":{}", p.x),
                    format!("\"y\":{}", p.y),
                    format!("\"asset_id\":{}", esc(&p.asset_id)),
                    format!("\"blocks\":{}", p.blocks),
                    format!("\"scale\":{:.2}", p.scale),
                    format!("\"label\":{}", esc(&p.label)),
                ];
                if p.yaw_deg.abs() > 0.01 {
                    fields.push(format!("\"yaw_deg\":{:.1}", p.yaw_deg));
                }
                if p.offset_x.abs() > 0.001 {
                    fields.push(format!("\"offset_x\":{:.2}", p.offset_x));
                }
                if p.offset_y.abs() > 0.001 {
                    fields.push(format!("\"offset_y\":{:.2}", p.offset_y));
                }
                if p.elevation_offset.abs() > 0.001 {
                    fields.push(format!("\"elevation_offset\":{:.2}", p.elevation_offset));
                }
                if p.footprint != [1, 1] {
                    fields.push(format!("\"footprint\":[{},{}]", p.footprint[0], p.footprint[1]));
                }
                if !p.tint.is_empty() {
                    fields.push(format!("\"tint\":{}", esc(&p.tint)));
                }
                if p.layer != "structure" && !p.layer.is_empty() {
                    fields.push(format!("\"layer\":{}", esc(&p.layer)));
                }
                format!("    {{{}}}", fields.join(","))
            })
            .collect();
        let markers_str: Vec<String> = self
            .markers
            .iter()
            .map(|mk| {
                let mut fields = vec![
                    format!("\"x\":{}", mk.x),
                    format!("\"y\":{}", mk.y),
                    format!("\"kind\":{}", esc(&mk.kind)),
                    format!("\"label\":{}", esc(&mk.label)),
                    format!("\"target_map\":{}", esc(&mk.target_map)),
                ];
                if let Some(tx) = mk.target_x {
                    fields.push(format!("\"target_x\":{tx}"));
                }
                if let Some(ty) = mk.target_y {
                    fields.push(format!("\"target_y\":{ty}"));
                }
                if !mk.npc_role.is_empty() {
                    fields.push(format!("\"npc_role\":{}", esc(&mk.npc_role)));
                }
                if mk.radius > 1 {
                    fields.push(format!("\"radius\":{}", mk.radius));
                }
                format!("    {{{}}}", fields.join(","))
            })
            .collect();
        format!(
            "{{\n  \"schema_version\": {},\n  \"id\": {},\n  \"name\": {},\n  \"category\": \"map\",\n  \"zone_type\": {},\n  \"bgm\": {},\n  \"description\": {},\n  \"width\": {},\n  \"height\": {},\n  \"tile_w\": {},\n  \"tile_h\": {},\n  \"atmosphere\": {},\n  \"tiles\": [\n{}\n  ],\n  \"elevation\": [\n{}\n  ],\n  \"walkable\": [\n{}\n  ],\n  \"decals\": [\n{}\n  ],\n  \"regions\": [\n{}\n  ],\n  \"props\": [\n{}\n  ],\n  \"markers\": [\n{}\n  ]\n}}\n",
            self.schema_version.max(MAP_SCHEMA_VERSION),
            esc(&self.id),
            esc(&self.name),
            esc(&self.zone_type),
            esc(&self.bgm),
            esc(&self.description),
            self.width,
            self.height,
            self.tile_w,
            self.tile_h,
            self.atmosphere.to_value().to_json_compact(),
            grid_str(&self.tiles),
            grid_str(&self.elevation),
            grid_str(&self.walkable),
            decals_str.join(",\n"),
            regions_str.join(",\n"),
            props_str.join(",\n"),
            markers_str.join(",\n"),
        )
    }
}
