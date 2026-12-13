//! End-to-End Integration & 3D Visual QA Gate for:
//! 1. Plain-white-robed Wanderer creation (`CreateWanderer`, NO sect lock at creation!)
//! 2. Gender switching (`Male` / `Female`), 6 Guofeng hairstyles & 3D face sculpting persistence
//! 3. In-game Four-Sect Initiation (`SelectSect`), AOI broadcast, talent unlock & appearance preservation
//! 4. Custom gender/hair/face staying 100% intact under 6-slot equipment & rendering cleanly to PNG!

use std::time::Duration;

use game_client::{
    compile_paperdoll_from_key, paperdoll_asset_key_with_appearance,
    ui::market_tryon::render_paperdoll_tryon_preview, AssetCatalog,
};
use game_data::{ClassId, EquipSlot, Grade};
use game_server::net::{GatewayConfig, RunningGateway, WsBinaryClient};
use shared_proto::{
    base_hero_asset_for_gender, default_appearance_for_gender, encode_appearance_code,
    CharSnapshot, ClientMsg, EntitySummary, EquippedAppearanceEntry, HeroAppearance, HeroGender,
    ServerMsg, TalentAllocation,
};

async fn recv_char_snap(ws: &mut WsBinaryClient) -> CharSnapshot {
    for _ in 0..24 {
        let msg = tokio::time::timeout(Duration::from_secs(5), ws.recv_msg())
            .await
            .expect("timeout waiting for CharSnapshot")
            .expect("ws recv");
        if let ServerMsg::CharSnapshot(snap) = msg {
            return *snap;
        }
    }
    panic!("expected CharSnapshot");
}

async fn recv_error(ws: &mut WsBinaryClient) -> String {
    for _ in 0..16 {
        let msg = tokio::time::timeout(Duration::from_secs(5), ws.recv_msg())
            .await
            .expect("timeout waiting for ServerMsg::Error")
            .expect("ws recv");
        if let ServerMsg::Error { message, .. } = msg {
            return message;
        }
    }
    panic!("expected ServerMsg::Error");
}

async fn recv_aoi_for_char(ws: &mut WsBinaryClient, target_id: u64) -> EntitySummary {
    for _ in 0..24 {
        let msg = tokio::time::timeout(Duration::from_secs(5), ws.recv_msg())
            .await
            .expect("timeout waiting for AoiSync/MapEntered")
            .expect("ws recv");
        match msg {
            ServerMsg::MapEntered { entities, .. } => {
                if let Some(e) = entities.into_iter().find(|e| e.char_id == target_id) {
                    return e;
                }
            }
            ServerMsg::AoiSync { entered, .. } => {
                if let Some(e) = entered.into_iter().find(|e| e.char_id == target_id) {
                    return e;
                }
            }
            _ => {}
        }
    }
    panic!("expected EntitySummary for char {target_id}");
}

#[tokio::test]
async fn wanderer_plain_creation_custom_face_and_in_game_select_sect_e2e() {
    let gw = RunningGateway::start(GatewayConfig::default())
        .await
        .expect("start gateway");

    // 1. Player A registers and creates a Female silver-haired plain-white-robe wanderer (NO class_id!)
    let mut ws_a = WsBinaryClient::connect(gw.local_addr).await.expect("ws a");
    ws_a.send_msg(&ClientMsg::Register {
        username: "wanderer_a".into(),
        password: "pass_wanderer_a".into(),
    })
    .await
    .unwrap();
    let _ = ws_a.recv_msg().await.unwrap(); // LoginOk

    let custom_female = HeroAppearance {
        gender: HeroGender::Female,
        hair_style: "flowing_long".into(),
        hair_color: "#D6DEEC".into(),
        skin_tone: "#FDE4D0".into(),
        face_shape: "slender".into(),
        eye_style: "bright".into(),
        eye_color: "#6D3B8E".into(),
        brow_style: "gentle".into(),
        mouth_style: "smile".into(),
        face_width_pct: 92,
        chin_length_pct: 104,
        eye_scale_pct: 114,
        eye_spacing_pct: 98,
        brow_tilt_pct: 94,
        lip_hue_idx: 2,
    };
    ws_a.send_msg(&ClientMsg::CreateWanderer {
        name: "白衣素雪".into(),
        appearance: custom_female.clone(),
    })
    .await
    .unwrap();
    let snap_a0 = recv_char_snap(&mut ws_a).await;
    assert!(!snap_a0.sect_chosen, "wanderer must enter game without a sect!");
    assert!(snap_a0.unlocked_skills.is_empty(), "wanderer must have 0 sect skills before choosing sect");
    assert!(snap_a0.equipment.is_empty(), "wanderer must spawn in plain white under-robe (0 outer gear)");
    assert_eq!(snap_a0.hero_asset_id, "hero_plain_female");
    assert_eq!(snap_a0.appearance, custom_female);

    // 2. Allocating sect talents before selecting a sect must be cleanly rejected
    ws_a.send_msg(&ClientMsg::AllocateTalents {
        allocations: vec![TalentAllocation {
            talent_id: "tj_single_focus".into(),
            rank: 1,
        }],
    })
    .await
    .unwrap();
    let err_msg = recv_error(&mut ws_a).await;
    assert!(err_msg.contains("仙门"), "expected helpful Chinese sect prompt, got: {err_msg}");

    // 3. Both Player A and Player B enter M01; Player B observes Player A's wanderer state & custom appearance
    ws_a.send_msg(&ClientMsg::EnterMap { map_id: "M01".into() })
        .await
        .unwrap();
    let _ = recv_aoi_for_char(&mut ws_a, snap_a0.char_id).await;

    let mut ws_b = WsBinaryClient::connect(gw.local_addr).await.expect("ws b");
    ws_b.send_msg(&ClientMsg::Register {
        username: "observer_b".into(),
        password: "pass_observer_b".into(),
    })
    .await
    .unwrap();
    let _ = ws_b.recv_msg().await.unwrap();
    ws_b.send_msg(&ClientMsg::CreateWanderer {
        name: "观道散人".into(),
        appearance: default_appearance_for_gender(HeroGender::Male),
    })
    .await
    .unwrap();
    let _snap_b = recv_char_snap(&mut ws_b).await;
    ws_b.send_msg(&ClientMsg::EnterMap { map_id: "M01".into() })
        .await
        .unwrap();
    let seen_a_before = recv_aoi_for_char(&mut ws_b, snap_a0.char_id).await;
    assert!(!seen_a_before.sect_chosen);
    assert_eq!(seen_a_before.hero_asset_id, "hero_plain_female");
    assert_eq!(seen_a_before.appearance, custom_female);

    // 4. Player A chooses 天剑阁 in-game via SelectSect!
    ws_a.send_msg(&ClientMsg::SelectSect {
        class_id: ClassId::Tianjian,
    })
    .await
    .unwrap();
    let snap_a1 = recv_char_snap(&mut ws_a).await;
    assert!(snap_a1.sect_chosen);
    assert_eq!(snap_a1.class_id, ClassId::Tianjian);
    assert_eq!(snap_a1.unlocked_skills.len(), 6, "joining sect unlocks all 6 core skills");
    assert_eq!(snap_a1.hero_asset_id, "hero_plain_female", "must keep chosen female body after joining sect");
    assert_eq!(snap_a1.appearance, custom_female, "must keep custom hair & face sculpting after joining sect");

    // 5. Player B receives live AOI update reflecting Player A's newly chosen sect & preserved appearance
    let seen_a_after = recv_aoi_for_char(&mut ws_b, snap_a0.char_id).await;
    assert!(seen_a_after.sect_chosen);
    assert_eq!(seen_a_after.class_id, ClassId::Tianjian);
    assert_eq!(seen_a_after.appearance, custom_female);

    // 6. Second SelectSect attempt must be cleanly rejected
    ws_a.send_msg(&ClientMsg::SelectSect {
        class_id: ClassId::Lingxu,
    })
    .await
    .unwrap();
    let dup_err = recv_error(&mut ws_a).await;
    assert!(dup_err.contains("已拜入仙门"), "got: {dup_err}");

    // 7. Re-login verifies full SQLite persistence of sect_chosen & custom appearance
    drop(ws_a);
    let mut ws_a2 = WsBinaryClient::connect(gw.local_addr).await.expect("ws a2");
    ws_a2
        .send_msg(&ClientMsg::Login {
            username: "wanderer_a".into(),
            password: "pass_wanderer_a".into(),
        })
        .await
        .unwrap();
    let _ = ws_a2.recv_msg().await.unwrap(); // LoginOk
    let snap_reloaded = recv_char_snap(&mut ws_a2).await;
    assert!(snap_reloaded.sect_chosen);
    assert_eq!(snap_reloaded.class_id, ClassId::Tianjian);
    assert_eq!(snap_reloaded.hero_asset_id, "hero_plain_female");
    assert_eq!(snap_reloaded.appearance, custom_female);
}

#[test]
fn render_char_creator_gender_hair_face_and_geared_qa_sheet() {
    let catalog = AssetCatalog::load_embedded().expect("embedded catalog");

    let male_default = default_appearance_for_gender(HeroGender::Male);
    let female_default = default_appearance_for_gender(HeroGender::Female);
    let female_silver_buns = HeroAppearance {
        gender: HeroGender::Female,
        hair_style: "twin_buns".into(),
        hair_color: "#D6DEEC".into(),
        skin_tone: "#FDE4D0".into(),
        face_shape: "round".into(),
        eye_style: "bright".into(),
        eye_color: "#2A7A62".into(),
        brow_style: "gentle".into(),
        mouth_style: "smile".into(),
        face_width_pct: 108,
        chin_length_pct: 94,
        eye_scale_pct: 118,
        eye_spacing_pct: 102,
        brow_tilt_pct: 92,
        lip_hue_idx: 1,
    };
    let male_noble_bronze = HeroAppearance {
        gender: HeroGender::Male,
        hair_style: "noble_knot".into(),
        hair_color: "#1F3C64".into(),
        skin_tone: "#D79E76".into(),
        face_shape: "heroic".into(),
        eye_style: "sharp".into(),
        eye_color: "#8F4A2B".into(),
        brow_style: "stern".into(),
        mouth_style: "serious".into(),
        face_width_pct: 106,
        chin_length_pct: 106,
        eye_scale_pct: 92,
        eye_spacing_pct: 96,
        brow_tilt_pct: 122,
        lip_hue_idx: 0,
    };
    let female_crimson_braid = HeroAppearance {
        gender: HeroGender::Female,
        hair_style: "side_braid".into(),
        hair_color: "#6E2C3E".into(),
        skin_tone: "#FBD6B9".into(),
        face_shape: "slender".into(),
        eye_style: "gentle".into(),
        eye_color: "#B8353B".into(),
        brow_style: "gentle".into(),
        mouth_style: "smile".into(),
        face_width_pct: 92,
        chin_length_pct: 104,
        eye_scale_pct: 110,
        eye_spacing_pct: 100,
        brow_tilt_pct: 90,
        lip_hue_idx: 2,
    };
    let qingyun_6pc = vec![
        EquippedAppearanceEntry { slot: EquipSlot::Armor, appearance_id: "app_armor_qingyun_robe".into(), grade: Grade::Jia, burn_active: true },
        EquippedAppearanceEntry { slot: EquipSlot::Helmet, appearance_id: "app_helmet_qingyun_crown".into(), grade: Grade::Jia, burn_active: true },
        EquippedAppearanceEntry { slot: EquipSlot::Weapon, appearance_id: "app_weapon_qingfeng_sword".into(), grade: Grade::Jia, burn_active: true },
        EquippedAppearanceEntry { slot: EquipSlot::Belt, appearance_id: "app_belt_qingyun_sash".into(), grade: Grade::Jia, burn_active: true },
        EquippedAppearanceEntry { slot: EquipSlot::Boots, appearance_id: "app_boots_qingyun_cloud".into(), grade: Grade::Jia, burn_active: true },
        EquippedAppearanceEntry { slot: EquipSlot::Necklace, appearance_id: "app_neck_qingyun_ribbon".into(), grade: Grade::Jia, burn_active: true },
    ];

    let cases: [(&HeroAppearance, &[EquippedAppearanceEntry]); 6] = [
        (&male_default, &[]),
        (&female_default, &[]),
        (&female_silver_buns, &[]),
        (&male_noble_bronze, &[]),
        (&female_crimson_braid, &[]),
        (&female_silver_buns, &qingyun_6pc),
    ];

    // Verify every case compiles via paperdoll_cache key AND renders cleanly
    let (tw, th) = (220u32, 280u32);
    let pad = 12u32;
    let out_w = pad + 6 * (tw + pad);
    let out_h = th + pad * 2;
    let mut sheet = vec![18u8; (out_w * out_h * 4) as usize];
    for px in sheet.as_chunks_mut::<4>().0 {
        px[0] = 14; px[1] = 18; px[2] = 28; px[3] = 255;
    }

    for (idx, (app, gear)) in cases.iter().enumerate() {
        let base_id = base_hero_asset_for_gender(app.gender);
        let key = paperdoll_asset_key_with_appearance(base_id, Some(app), gear);
        let (model, mesh) = compile_paperdoll_from_key(&catalog, &key)
            .unwrap_or_else(|e| panic!("case {idx} compile failed: {e}"));
        assert!(mesh.opaque_vertices.len() > 200 && model.parts.len() >= 15);

        let encoded_id = format!("{base_id}@{}", encode_appearance_code(app));
        let tile = render_paperdoll_tryon_preview(&catalog, &encoded_id, gear, 18.0, tw, th)
            .expect("render tile");
        let ox = pad + (idx as u32) * (tw + pad);
        let oy = pad;
        for y in 0..th {
            for x in 0..tw {
                let si = ((y * tw + x) * 4) as usize;
                let di = (((oy + y) * out_w + (ox + x)) * 4) as usize;
                sheet[di..di + 4].copy_from_slice(&tile.data[si..si + 4]);
            }
        }
    }

    let out_path = "/home/m/.gemini/antigravity-cli/brain/27679ebf-bad4-4bd0-9e43-f3e0611de38e/scratch/char_creator_visual_qa.png";
    let mut img = xianforge_core::RgbaImage::new(out_w, out_h);
    img.data = sheet;
    let png = encode_rgba_to_png(&img);
    std::fs::write(out_path, png).expect("write qa sheet");
}

fn encode_rgba_to_png(img: &xianforge_core::RgbaImage) -> Vec<u8> {
    // Minimal uncompressed zlib PNG encoder (pure functional, zero extra crate deps in test)
    fn crc32(bytes: &[u8]) -> u32 {
        let mut c = 0xFFFF_FFFFu32;
        for &b in bytes {
            c ^= u32::from(b);
            for _ in 0..8 {
                c = if (c & 1) != 0 { (c >> 1) ^ 0xEDB8_8320 } else { c >> 1 };
            }
        }
        !c
    }
    fn adler32(bytes: &[u8]) -> u32 {
        let (mut a, mut b) = (1u32, 0u32);
        for &x in bytes {
            a = (a + u32::from(x)) % 65521;
            b = (b + a) % 65521;
        }
        (b << 16) | a
    }
    fn chunk(out: &mut Vec<u8>, tag: &[u8; 4], data: &[u8]) {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        let start = out.len();
        out.extend_from_slice(tag);
        out.extend_from_slice(data);
        let crc = crc32(&out[start..]);
        out.extend_from_slice(&crc.to_be_bytes());
    }
    let mut raw = Vec::with_capacity((img.height as usize) * (1 + (img.width as usize) * 4));
    let stride = (img.width as usize) * 4;
    for y in 0..(img.height as usize) {
        raw.push(0);
        raw.extend_from_slice(&img.data[y * stride..(y + 1) * stride]);
    }
    let mut zlib = vec![0x78, 0x01];
    for (i, blk) in raw.chunks(65535).enumerate() {
        let last = (i + 1) * 65535 >= raw.len();
        zlib.push(if last { 1 } else { 0 });
        let len = blk.len() as u16;
        zlib.extend_from_slice(&len.to_le_bytes());
        zlib.extend_from_slice(&(!len).to_le_bytes());
        zlib.extend_from_slice(blk);
    }
    zlib.extend_from_slice(&adler32(&raw).to_be_bytes());

    let mut out = vec![137, 80, 78, 71, 13, 10, 26, 10];
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&img.width.to_be_bytes());
    ihdr.extend_from_slice(&img.height.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &ihdr);
    chunk(&mut out, b"IDAT", &zlib);
    chunk(&mut out, b"IEND", &[]);
    out
}
