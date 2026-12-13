//! Cross-platform (`Native + wasm32`) Pure-Functional Chat Item Links (`[[kind:grade:id:name]]`).
//!
//! Zero XSS / bracket injection risks: strict token whitelist validation + interactive `egui 0.36`
//! TianGan-colored clickable seals opening the unified [`PinnedItemInspect`] modal.

use game_data::{GameData, Grade};

use crate::ui::ui_item_tooltip::PinnedItemInspect;
use crate::ui::ui_theme::{grade_color, grade_seal_bg};

/// Validated clickable item link parsed out of a chat message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedChatItemLink {
    pub kind: String,
    pub grade: Grade,
    pub id: String,
    pub name: String,
}

/// Segment produced by splitting a chat message into safe plain text and interactive item links.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChatMessageSegment {
    Plain(String),
    Link(ParsedChatItemLink),
}

fn parse_grade_token(raw: &str) -> Option<Grade> {
    match raw {
        "Wu" | "wu" | "戊" => Some(Grade::Wu),
        "Ding" | "ding" | "丁" => Some(Grade::Ding),
        "Bing" | "bing" | "丙" => Some(Grade::Bing),
        "Yi" | "yi" | "乙" => Some(Grade::Yi),
        "Jia" | "jia" | "甲" => Some(Grade::Jia),
        _ => None,
    }
}

fn is_valid_kind(kind: &str) -> bool {
    matches!(kind, "item" | "eq" | "pet" | "art")
}

fn is_safe_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn sanitize_display_name(raw: &str) -> String {
    raw.chars()
        .filter(|&c| !c.is_control() && c != '[' && c != ']' && c != '<' && c != '>' && c != ':')
        .take(48)
        .collect::<String>()
        .trim()
        .to_string()
}

/// Pure formatter: produce a canonical, safe chat link token `[[kind:Grade:id:name]]`.
pub fn format_chat_item_link(kind: &str, grade: Grade, id: &str, name: &str) -> String {
    let safe_kind = if is_valid_kind(kind) { kind } else { "item" };
    let safe_id: String = id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .take(64)
        .collect();
    let safe_name = sanitize_display_name(name);
    let shown = if safe_name.is_empty() { safe_id.as_str() } else { safe_name.as_str() };
    format!("[[{safe_kind}:{grade:?}:{safe_id}:{shown}]]")
}

/// Pure parser: split `raw` into validated [`ChatMessageSegment`]s without panicking on malformed input.
pub fn parse_chat_item_links(raw: &str) -> Vec<ChatMessageSegment> {
    let mut out = Vec::new();
    let mut cursor = 0usize;
    while let Some(rel_start) = raw[cursor..].find("[[") {
        let start = cursor + rel_start;
        let inner_start = start + 2;
        let Some(rel_end) = raw[inner_start..].find("]]") else {
            break;
        };
        let end = inner_start + rel_end;
        let inner = &raw[inner_start..end];
        if let Some(link) = parse_single_link_token(inner) {
            if start > cursor {
                out.push(ChatMessageSegment::Plain(raw[cursor..start].to_string()));
            }
            out.push(ChatMessageSegment::Link(link));
            cursor = end + 2;
        } else {
            // Treat malformed/untrusted token strictly as plain text (zero injection!)
            out.push(ChatMessageSegment::Plain(raw[cursor..inner_start].to_string()));
            cursor = inner_start;
        }
    }
    if cursor < raw.len() {
        out.push(ChatMessageSegment::Plain(raw[cursor..].to_string()));
    }
    if out.is_empty() && !raw.is_empty() {
        out.push(ChatMessageSegment::Plain(raw.to_string()));
    }
    out
}

fn parse_single_link_token(inner: &str) -> Option<ParsedChatItemLink> {
    let mut parts = inner.splitn(4, ':');
    let kind = parts.next()?.trim();
    let grade_str = parts.next()?.trim();
    let id = parts.next()?.trim();
    let name_raw = parts.next()?.trim();
    if !is_valid_kind(kind) || !is_safe_id(id) {
        return None;
    }
    let grade = parse_grade_token(grade_str)?;
    let name = sanitize_display_name(name_raw);
    if name.is_empty() {
        return None;
    }
    Some(ParsedChatItemLink {
        kind: kind.to_string(),
        grade,
        id: id.to_string(),
        name,
    })
}

/// Resolve a clicked [`ParsedChatItemLink`] into a [`PinnedItemInspect`] backed by `ItemCatalog`.
pub fn resolve_link_to_inspect(link: &ParsedChatItemLink, data: &GameData) -> Option<PinnedItemInspect> {
    let def = data.items.resolve(&link.id)?;
    Some(PinnedItemInspect {
        item_def_id: def.id.as_str().to_string(),
        grade_override: Some(link.grade),
        bound_override: None,
        item_uid: None,
        show_canonical_id: false,
    })
}

/// Render a chat line containing optional `[[kind:grade:id:name]]` clickable seals inside `egui`.
/// Returns `Some(link)` if the player clicked an item link during this frame.
pub fn render_chat_line_with_links(
    ui: &mut egui::Ui,
    raw_message: &str,
    data: &GameData,
) -> Option<ParsedChatItemLink> {
    let segments = parse_chat_item_links(raw_message);
    let mut clicked = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 3.0;
        for seg in segments {
            match seg {
                ChatMessageSegment::Plain(txt) => {
                    ui.label(txt);
                }
                ChatMessageSegment::Link(link) => {
                    let fg = grade_color(link.grade);
                    let bg = grade_seal_bg(link.grade);
                    let label = format!("[{}·{}]", link.grade.zh_name(), link.name);
                    let btn = egui::Button::new(egui::RichText::new(label).color(fg).strong())
                        .fill(bg)
                        .stroke(egui::Stroke::new(1.0, fg))
                        .corner_radius(egui::CornerRadius::same(4));
                    let resp = ui.add(btn);
                    if let Some(def) = data.items.resolve(&link.id) {
                        resp.clone().on_hover_text(format!("{} — 点击查看详情", def.description));
                    }
                    if resp.clicked() {
                        clicked = Some(link);
                    }
                }
            }
        }
    });
    clicked
}
