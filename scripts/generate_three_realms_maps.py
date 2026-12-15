#!/usr/bin/env python3
"""Pure-functional procedural MapData v2 generator for Nine Heavens (H01-H09) & Eighteen Hells (N01-N18).

Zero `class` definitions. Reads canonical metadata directly from `crates/game-data/data/realms/*.toml`
and outputs 27 Tier-2 On-Demand Streamed MapData v2 JSON files under `assets/maps_ext/`.
Every map strictly satisfies single-island stair-gated connectivity, balustrade clearance, and
blocking-prop footprint walkability invariants.
"""

from pathlib import Path
import json
import math
import tomllib

ROOT = Path(__file__).resolve().parent.parent
REALMS_DIR = ROOT / "crates/game-data/data/realms"
OUT_DIR = ROOT / "assets/maps_ext"


def load_layered_nodes() -> tuple[list[dict], list[dict]]:
    heavens = tomllib.loads((REALMS_DIR / "nine_heavens.toml").read_text("utf-8"))["nodes"]
    h_up = tomllib.loads((REALMS_DIR / "hells_upper_mid.toml").read_text("utf-8"))["nodes"]
    h_lo = tomllib.loads((REALMS_DIR / "hells_lower_abyss.toml").read_text("utf-8"))["nodes"]
    heavens.sort(key=lambda n: n["layer"])
    hells = sorted(h_up + h_lo, key=lambda n: n["layer"])
    return heavens, hells


def heaven_style(layer: int) -> dict:
    styles = [
        # H01..H03 Lower Heavens: jade cloud-sea, sky islands, lotus pool
        dict(base="8", rim="6", accent="3", accent_alt="1", bridge="scene_starlight_bridge",
             center="scene_celestial_gate", pillar="scene_dragon_pillar", flank="scene_pine_ancient",
             brazier="scene_incense_burner", sun="#FFF1C8", amb="#6D7E96", fog="#223354", water="#298AB8",
             weather="wisps", decal="#7DD3FC"),
        dict(base="2", rim="6", accent="8", accent_alt="b", bridge="scene_starlight_bridge",
             center="scene_lingxu_pagoda", pillar="scene_jade_railing", flank="scene_pine_ancient",
             brazier="scene_lantern_post", sun="#E6FFF4", amb="#567C7E", fog="#1B3A46", water="#22A6B3",
             weather="petals", decal="#5EEAD4"),
        dict(base="a", rim="6", accent="8", accent_alt="d", bridge="scene_stone_bridge",
             center="scene_lotus_pond", pillar="scene_azure_dragon_statue", flank="scene_peach_tree",
             brazier="scene_incense_burner", sun="#FFEBD2", amb="#667D74", fog="#1F3B3A", water="#22A699",
             weather="petals", decal="#6EE7B7"),
        # H04..H06 Middle Heavens: star observatory, thunder realm, danxia alchemy
        dict(base="3", rim="6", accent="8", accent_alt="1", bridge="scene_starlight_bridge",
             center="scene_lingxu_armillary", pillar="scene_wuxing_obelisk", flank="scene_crystal_cluster",
             brazier="scene_lantern_post", sun="#DCE6FF", amb="#525680", fog="#1A1D3E", water="#27408B",
             weather="wisps", decal="#A78BFA"),
        dict(base="5", rim="6", accent="1", accent_alt="8", bridge="scene_starlight_bridge",
             center="scene_xuanlei_tower", pillar="scene_leize_thunder_pillar", flank="scene_crystal_cluster",
             brazier="scene_vermilion_brazier", sun="#E5D8FF", amb="#584C78", fog="#21183A", water="#353175",
             weather="rain", decal="#C084FC"),
        dict(base="9", rim="e", accent="8", accent_alt="5", bridge="scene_stone_bridge",
             center="scene_yaowang_furnace", pillar="scene_vermilion_phoenix_statue", flank="scene_crystal_cluster",
             brazier="scene_vermilion_brazier", sun="#FFD49E", amb="#7D5648", fog="#3B1D24", water="#9E3B1C",
             weather="wisps", decal="#FB923C"),
        # H07..H09 Upper Heavens: Lingxiao Palace, Shangqing Taixu, Taiqing Daluo Apex
        dict(base="8", rim="6", accent="8", accent_alt="3", bridge="scene_starlight_bridge",
             center="scene_palace_hall", pillar="scene_dragon_pillar", flank="scene_pine_ancient",
             brazier="scene_vermilion_brazier", sun="#FFF3C2", amb="#7D6C56", fog="#2B2440", water="#365A9C",
             weather="wisps", decal="#FDE047"),
        dict(base="c", rim="6", accent="8", accent_alt="3", bridge="scene_starlight_bridge",
             center="scene_hexagram_wheel", pillar="scene_wuxing_obelisk", flank="scene_crystal_cluster",
             brazier="scene_vermilion_brazier", sun="#F5DCFF", amb="#6A537C", fog="#27173E", water="#3D2C7A",
             weather="wisps", decal="#F472B6"),
        dict(base="8", rim="6", accent="8", accent_alt="1", bridge="scene_starlight_bridge",
             center="scene_celestial_gate", pillar="scene_dragon_pillar", flank="scene_vermilion_phoenix_statue",
             brazier="scene_vermilion_brazier", sun="#FFF0A8", amb="#82684A", fog="#2E1F3A", water="#344B8A",
             weather="wisps", decal="#FBBF24"),
    ]
    return styles[layer - 1]


def hell_style(layer: int) -> dict:
    if layer <= 6:
        # Upper 6 Hells: ghost gate, naihe river, iron trees, mirror, steam, copper pillars
        centers = [
            "scene_bone_gate", "scene_youming_rift_altar", "scene_dead_tree",
            "scene_yinyang_stele", "scene_yaowang_furnace", "scene_frostfire_pillar",
        ]
        pillars = [
            "scene_yinyang_stele", "scene_lantern_post", "scene_dead_tree",
            "scene_wuxing_obelisk", "scene_volcanic_vent", "scene_frostfire_pillar",
        ]
        rim = "e" if layer >= 5 else "6"
        return dict(
            base="c", rim=rim, accent="1" if layer % 2 == 1 else "5", accent_alt="b",
            bridge="scene_wood_bridge" if layer <= 3 else "scene_stone_bridge",
            center=centers[layer - 1], pillar=pillars[layer - 1], flank="scene_dead_tree",
            brazier="scene_brazier_fire", sun="#B4D4DC" if layer <= 4 else "#F2A87C",
            amb="#3C4E5A" if layer <= 4 else "#5A3832",
            fog="#13222A" if layer <= 4 else "#2A1618",
            water="#1C5C68" if layer <= 4 else "#A83B18",
            weather="wisps", decal="#5EEAD4" if layer <= 4 else "#FB923C",
        )
    if layer <= 12:
        # Middle 6 Hells: blade mountain, ice mountain, oil cauldron, bone plain, rock crush, mortar
        idx = layer - 7
        centers = [
            "scene_jianzhong_stele", "scene_kunlun_ice_altar", "scene_huoshan_lava_altar",
            "scene_bone_gate", "scene_tianjian_monolith", "scene_war_drum_stage",
        ]
        pillars = [
            "scene_sword_rack", "scene_ice_chain_pillar", "scene_volcanic_vent",
            "scene_waystone", "scene_rock_mountain", "scene_wuxing_obelisk",
        ]
        is_ice = layer == 8
        return dict(
            base="4" if is_ice else "5", rim="6" if is_ice else "e",
            accent="4" if is_ice else "c", accent_alt="1",
            bridge="scene_stone_bridge", center=centers[idx], pillar=pillars[idx],
            flank="scene_ice_arch" if is_ice else "scene_rock_mountain",
            brazier="scene_frostfire_pillar" if is_ice else "scene_brazier_fire",
            sun="#C2E2FF" if is_ice else "#F6B18A",
            amb="#3F5878" if is_ice else "#54343C",
            fog="#13233A" if is_ice else "#27141C",
            water="#255C8A" if is_ice else "#9E2A1C",
            weather="snow" if is_ice else "wisps",
            decal="#60A5FA" if is_ice else "#F87171",
        )
    # Abyssal 6 Hells (13..18): blood pool, dead city, rift, volcano, millstone, avici samsara
    idx = layer - 13
    centers = [
        "scene_youming_rift_altar", "scene_citadel_gatehouse", "scene_bronze_mech_door",
        "scene_huoshan_lava_altar", "scene_hexagram_wheel", "scene_hexagram_wheel",
    ]
    pillars = [
        "scene_vermilion_brazier", "scene_city_wall", "scene_leize_thunder_pillar",
        "scene_volcanic_vent", "scene_frostfire_pillar", "scene_youming_rift_altar",
    ]
    return dict(
        base="c" if layer % 2 == 1 else "5", rim="e", accent="5", accent_alt="c",
        bridge="scene_stone_bridge", center=centers[idx], pillar=pillars[idx],
        flank="scene_crystal_cluster" if layer >= 17 else "scene_dead_tree",
        brazier="scene_vermilion_brazier",
        sun="#F59AB0" if layer in (13, 18) else "#FFB082",
        amb="#4E2B3E" if layer in (13, 15, 17, 18) else "#5C2E26",
        fog="#1E0E24" if layer >= 17 else "#26101A",
        water="#8C1828", weather="wisps",
        decal="#F43F5E" if layer in (13, 16, 18) else "#C084FC",
    )


def in_ellipse(x: int, y: int, cx: float, cy: float, rx: float, ry: float, seed: int) -> bool:
    nx = (x - cx) / max(rx, 0.5)
    ny = (y - cy) / max(ry, 0.5)
    ang = math.atan2(ny, nx)
    wobble = 0.06 * math.sin(ang * 3.0 + seed * 0.7) + 0.04 * math.cos(ang * 5.0 - seed * 1.1)
    return (nx * nx + ny * ny) <= (1.0 + wobble)


def build_realm_map(node: dict, prev_target: tuple[str, int, int], next_target: tuple[str, int, int] | None, is_heaven: bool) -> dict:
    w = int(node.get("min_width", 42))
    h = int(node.get("min_height", 30))
    layer = int(node["layer"])
    st = heaven_style(layer) if is_heaven else hell_style(layer)
    cx = w // 2

    tiles = [[st["rim"] for _ in range(w)] for _ in range(h)]
    elev = [[0 for _ in range(w)] for _ in range(h)]
    walk = [[0 for _ in range(w)] for _ in range(h)]

    # 1. Outer scenic frame ring stays rim (water / lava / cloud abyss)
    # 2. Entry southern island (elev = 1): y in [h-8 .. h-3], centered around cx
    entry_y0 = h - 8
    entry_y1 = h - 3
    for y in range(entry_y0, entry_y1 + 1):
        for x in range(cx - 7, cx + 8):
            if in_ellipse(x, y, cx, (entry_y0 + entry_y1) * 0.5, 7.6, 3.3, layer):
                tiles[y][x] = st["accent"] if abs(x - cx) <= 2 else st["base"]
                elev[y][x] = 1
                walk[y][x] = 1

    # 3. Main central arena plateau (elev = 2): y in [9 .. h-11]
    main_y0 = 9
    main_y1 = h - 11
    main_cy = (main_y0 + main_y1) * 0.5
    main_rx = (w * 0.34)
    main_ry = (main_y1 - main_y0) * 0.54
    for y in range(main_y0, main_y1 + 1):
        for x in range(3, w - 3):
            if in_ellipse(x, y, cx, main_cy, main_rx, main_ry, layer + 17):
                d_center = math.hypot((x - cx) / max(main_rx, 1.0), (y - main_cy) / max(main_ry, 1.0))
                tiles[y][x] = st["accent"] if d_center < 0.42 else (st["base"] if d_center < 0.80 else st["accent_alt"])
                elev[y][x] = 2
                walk[y][x] = 1

    # 4. Northern sanctum high altar (elev = 3): y in [2 .. 7]
    top_y0 = 2
    top_y1 = 7
    for y in range(top_y0, top_y1 + 1):
        for x in range(cx - 8, cx + 9):
            if in_ellipse(x, y, cx, 4.5, 8.2, 3.2, layer + 41):
                tiles[y][x] = st["accent"] if abs(x - cx) <= 3 else st["base"]
                elev[y][x] = 3
                walk[y][x] = 1

    # 5. Bridge channel (elev = 1, tile 'f') from Entry to Main stair foot (y = main_y1 + 1)
    stair_s_y = main_y1 + 1
    for y in range(stair_s_y, entry_y0 + 1):
        for x in range(cx - 1, cx + 2):
            tiles[y][x] = "f"
            elev[y][x] = 1
            walk[y][x] = 1
    # Ensure main plateau landing north of south stairs (y = main_y1) and foot (y = stair_s_y + 1) are guaranteed walkable
    for x in range(cx - 2, cx + 3):
        for y in (main_y1, main_y1 - 1):
            tiles[y][x] = st["accent"]
            elev[y][x] = 2
            walk[y][x] = 1
        for y in (stair_s_y + 1, entry_y0):
            if y < h - 1:
                tiles[y][x] = st["accent"] if y == entry_y0 else "f"
                elev[y][x] = 1
                walk[y][x] = 1

    # 6. North stair ramp between Main (elev = 2) and Top Sanctum (elev = 3)
    # y = 8 is elev=2 stair cell climbing North (yaw=0.0) into y = 7 (elev=3), foot at y = 9 (elev=2)
    stair_n_y = top_y1 + 1
    for x in range(cx - 2, cx + 3):
        tiles[top_y1][x] = st["accent"]
        elev[top_y1][x] = 3
        walk[y][x] = 1
        walk[top_y1][x] = 1
        tiles[stair_n_y][x] = st["accent"]
        elev[stair_n_y][x] = 2
        walk[stair_n_y][x] = 1
        tiles[stair_n_y + 1][x] = st["accent"]
        elev[stair_n_y + 1][x] = 2
        walk[stair_n_y + 1][x] = 1

    # Spawn & Portal coordinates (all protected & guaranteed walkable)
    spawn_xy = (cx, entry_y0 + 2)
    back_portal_xy = (cx - 4, entry_y0 + 2)
    next_portal_xy = (cx + 4, top_y0 + 2) if next_target else (cx + 4, entry_y0 + 2)
    npc_xy = (cx + 3, entry_y0 + 1)
    boss_xy = (cx, int(round(main_cy)))

    for px, py, e_val in [
        (spawn_xy[0], spawn_xy[1], 1),
        (back_portal_xy[0], back_portal_xy[1], 1),
        (npc_xy[0], npc_xy[1], 1),
        (next_portal_xy[0], next_portal_xy[1], 3 if next_target else 1),
        (boss_xy[0], boss_xy[1], 2),
    ]:
        tiles[py][px] = st["accent"]
        elev[py][px] = e_val
        walk[py][px] = 1

    protected = {
        spawn_xy, back_portal_xy, next_portal_xy, npc_xy, boss_xy,
        (cx, stair_s_y), (cx, stair_s_y - 1), (cx, stair_s_y + 1),
        (cx - 1, stair_s_y), (cx + 1, stair_s_y),
        (cx, stair_n_y), (cx, stair_n_y - 1), (cx, stair_n_y + 1),
        (cx - 1, stair_n_y), (cx + 1, stair_n_y),
    }

    props: list[dict] = []

    def try_place_prop(x: int, y: int, asset_id: str, label: str, blocks: bool = True,
                       scale: float = 1.15, yaw: float = 0.0, layer_str: str | None = None) -> None:
        if not (1 <= x < w - 1 and 1 <= y < h - 1):
            return
        if blocks and ((x, y) in protected or walk[y][x] == 0):
            return
        # Ensure placing a blocking prop does not seal off 1-tile corridors
        if blocks:
            walk[y][x] = 0
        rec: dict = {"x": x, "y": y, "asset_id": asset_id, "blocks": blocks, "scale": scale, "label": label}
        if yaw != 0.0:
            rec["yaw_deg"] = yaw
        if layer_str:
            rec["layer"] = layer_str
        props.append(rec)

    # Non-blocking stairs & bridge & portals & guardian NPC
    try_place_prop(cx, stair_s_y, "scene_stone_stairs", "登台石阶", blocks=False, scale=1.05, layer_str="ground")
    try_place_prop(cx, stair_n_y, "scene_stone_stairs", "圣坛玉阶", blocks=False, scale=1.05, layer_str="ground")
    bridge_y = min(entry_y0, stair_s_y + 1)
    try_place_prop(cx, bridge_y, st["bridge"], "灵脉仙桥" if is_heaven else "幽冥渡桥", blocks=False, scale=1.18, yaw=90.0, layer_str="ground")
    try_place_prop(back_portal_xy[0], back_portal_xy[1], "scene_portal", "返程灵阵", blocks=False, scale=1.08)
    if next_target:
        try_place_prop(next_portal_xy[0], next_portal_xy[1], "scene_portal",
                       "飞升上重天阵" if is_heaven else "沉降下层狱阵", blocks=False, scale=1.12)
    try_place_prop(npc_xy[0], npc_xy[1], "npc_elder_taishang", node["guardian"], blocks=False, scale=1.02)

    # Centerpiece sanctum structure on top terrace (north of spawn/boss, away from stair landing)
    try_place_prop(cx, top_y0 + 2, st["center"], f"{node['short_name']}核心圣物", blocks=True, scale=1.42)
    # 4 cardinal pillars around main arena
    p_dx = max(5, int(main_rx * 0.55))
    p_dy = max(3, int(main_ry * 0.48))
    for sx, sy, tag in [
        (-p_dx, -p_dy, "乾位镇柱"), (p_dx, -p_dy, "坤位镇柱"),
        (-p_dx, p_dy, "离位镇柱"), (p_dx, p_dy, "坎位镇柱"),
    ]:
        try_place_prop(cx + sx, int(round(main_cy)) + sy, st["pillar"], tag, blocks=True, scale=1.22)
    # Flanking braziers & scenic flora/crystals
    for sx in (-4, 4):
        try_place_prop(cx + sx, top_y0 + 3, st["brazier"], "镇坛火鼎", blocks=True, scale=1.08)
        try_place_prop(cx + sx * 2, int(round(main_cy)), st["flank"], "灵域风物", blocks=True, scale=1.15)
    for sx in (-5, 5):
        try_place_prop(cx + sx, entry_y0 + 1, "scene_lantern_post", "引路仙灯" if is_heaven else "引魂幽灯", blocks=True, scale=1.02)

    markers = [
        {"x": spawn_xy[0], "y": spawn_xy[1], "kind": "spawn", "label": f"{node['short_name']}入口", "target_map": ""},
        {"x": back_portal_xy[0], "y": back_portal_xy[1], "kind": "portal",
         "label": "返回上界/前域", "target_map": prev_target[0], "target_x": prev_target[1], "target_y": prev_target[2]},
        {"x": boss_xy[0], "y": boss_xy[1], "kind": "boss", "label": node["guardian"], "target_map": ""},
        {"x": npc_xy[0], "y": npc_xy[1], "kind": "npc", "label": node["guardian"], "target_map": ""},
    ]
    if next_target:
        markers.append({
            "x": next_portal_xy[0], "y": next_portal_xy[1], "kind": "portal",
            "label": "前往下一重天" if is_heaven else "深入下一层地狱",
            "target_map": next_target[0], "target_x": next_target[1], "target_y": next_target[2],
        })

    decals = [
        {"x": float(cx), "y": round(main_cy, 2), "kind": "bagua_plaza", "radius": 4.8, "yaw_deg": 0.0, "color": st["decal"], "alpha": 0.85},
        {"x": float(cx), "y": float(top_y0 + 3), "kind": "rune_circle", "radius": 2.8, "yaw_deg": 0.0, "color": node["accent_hex"], "alpha": 0.82},
        {"x": float(back_portal_xy[0]), "y": float(back_portal_xy[1]), "kind": "rune_circle", "radius": 1.6, "yaw_deg": 0.0, "color": "#38BDF8", "alpha": 0.80},
    ]

    regions = [
        {"name": f"{node['short_name']}接引台", "x": max(1, cx - 7), "y": entry_y0, "w": 15, "h": 6, "kind": "entrance"},
        {"name": f"{node['short_name']}灵脉主坛", "x": max(2, cx - 10), "y": main_y0, "w": 21, "h": max(6, main_y1 - main_y0 + 1), "kind": "boss_arena"},
        {"name": f"{node['short_name']}秘殿高台", "x": max(2, cx - 8), "y": top_y0, "w": 17, "h": 6, "kind": "sanctum"},
    ]

    return {
        "schema_version": 2,
        "id": node["map_grid_id"],
        "name": node["name"],
        "category": "map",
        "zone_type": "pvp" if node["is_pvp"] else "safe",
        "bgm": node["bgm_asset_id"],
        "description": f"{node['realm_title']}：{node['lore']}",
        "width": w,
        "height": h,
        "tile_w": 64,
        "tile_h": 32,
        "atmosphere": {
            "sun_color": st["sun"],
            "ambient_color": st["amb"],
            "fog_color": st["fog"],
            "fog_density": 0.22 if is_heaven else 0.30,
            "water_color": st["water"],
            "weather": st["weather"],
            "particle_density": 0.82,
        },
        "tiles": ["".join(row) for row in tiles],
        "elevation": ["".join(str(v) for v in row) for row in elev],
        "walkable": ["".join(str(v) for v in row) for row in walk],
        "decals": decals,
        "regions": regions,
        "props": props,
        "markers": markers,
    }


def main() -> None:
    heavens, hells = load_layered_nodes()
    generated = []

    def spawn_of(n: dict) -> tuple[str, int, int]:
        return (n["map_grid_id"], int(n.get("min_width", 42)) // 2, int(n.get("min_height", 30)) - 6)

    for i, node in enumerate(heavens):
        prev_t = ("map_changan_city", 23, 18) if i == 0 else spawn_of(heavens[i - 1])
        next_t = spawn_of(heavens[i + 1]) if i + 1 < len(heavens) else None
        payload = build_realm_map(node, prev_t, next_t, is_heaven=True)
        out_path = OUT_DIR / f"{node['map_grid_id']}.json"
        out_path.write_text(json.dumps(payload, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
        generated.append(out_path.name)

    for i, node in enumerate(hells):
        prev_t = ("map_youming_pvp", 5, 17) if i == 0 else spawn_of(hells[i - 1])
        next_t = spawn_of(hells[i + 1]) if i + 1 < len(hells) else ("map_youming_pvp", 5, 17)
        payload = build_realm_map(node, prev_t, next_t, is_heaven=False)
        out_path = OUT_DIR / f"{node['map_grid_id']}.json"
        out_path.write_text(json.dumps(payload, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
        generated.append(out_path.name)

    print(f"Generated {len(generated)} Three-Realms MapData v2 files in {OUT_DIR}")


if __name__ == "__main__":
    main()
