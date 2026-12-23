//! Small, safe Markdown subset for OSV descriptions.

use eframe::egui;
use egui::text::{LayoutJob, TextFormat};

use crate::theme;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Block {
    Heading(String),
    Paragraph(String),
    Bullet(String),
    Code(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Segment {
    Text(String),
    Strong(String),
    Code(String),
}

pub(super) fn blocks(markdown: &str) -> Vec<Block> {
    let mut out = Vec::new();
    let mut paragraph = String::new();
    let mut code: Option<Vec<String>> = None;
    for line in markdown.lines() {
        let trimmed = line.trim();
        if let Some(lines) = &mut code {
            if trimmed.starts_with("```") {
                out.push(Block::Code(lines.join("\n")));
                code = None;
            } else {
                lines.push(line.to_owned());
            }
            continue;
        }
        if trimmed.starts_with("```") {
            flush_paragraph(&mut out, &mut paragraph);
            code = Some(Vec::new());
            continue;
        }
        if trimmed.is_empty() {
            flush_paragraph(&mut out, &mut paragraph);
            continue;
        }
        let hashes = trimmed.chars().take_while(|ch| *ch == '#').count();
        if (1..=6).contains(&hashes) && trimmed[hashes..].starts_with(char::is_whitespace) {
            flush_paragraph(&mut out, &mut paragraph);
            out.push(Block::Heading(trimmed[hashes..].trim().to_owned()));
            continue;
        }
        if let Some(item) = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
        {
            flush_paragraph(&mut out, &mut paragraph);
            out.push(Block::Bullet(item.trim().to_owned()));
            continue;
        }
        if !paragraph.is_empty() {
            paragraph.push(' ');
        }
        paragraph.push_str(trimmed);
    }
    flush_paragraph(&mut out, &mut paragraph);
    if let Some(lines) = code {
        out.push(Block::Code(lines.join("\n")));
    }
    out
}

fn flush_paragraph(out: &mut Vec<Block>, paragraph: &mut String) {
    if !paragraph.is_empty() {
        out.push(Block::Paragraph(std::mem::take(paragraph)));
    }
}

pub(super) fn inline_segments(text: &str) -> Vec<Segment> {
    let mut out = Vec::new();
    let mut plain = 0;
    let mut cursor = 0;
    while cursor < text.len() {
        let rest = &text[cursor..];
        let (marker, strong) = if rest.starts_with('`') {
            ("`", false)
        } else if rest.starts_with("**") {
            ("**", true)
        } else {
            cursor += rest.chars().next().map_or(1, char::len_utf8);
            continue;
        };
        let content = cursor + marker.len();
        let Some(end) = text[content..].find(marker).map(|end| content + end) else {
            break;
        };
        push_text(&mut out, &text[plain..cursor]);
        let value = &text[content..end];
        if !value.is_empty() {
            if strong {
                out.push(Segment::Strong(value.to_owned()));
            } else {
                out.push(Segment::Code(value.to_owned()));
            }
        }
        cursor = end + marker.len();
        plain = cursor;
    }
    push_text(&mut out, &text[plain..]);
    out
}

fn push_text(out: &mut Vec<Segment>, text: &str) {
    if !text.is_empty() {
        out.push(Segment::Text(text.to_owned()));
    }
}

pub(super) fn show(ui: &mut egui::Ui, markdown: &str) {
    for block in blocks(markdown) {
        match block {
            Block::Heading(text) => {
                ui.add_space(theme::MD);
                ui.label(
                    egui::RichText::new(text)
                        .strong()
                        .size(16.0)
                        .color(theme::accent()),
                );
                ui.add_space(theme::XS);
            }
            Block::Paragraph(text) => inline(ui, &text),
            Block::Bullet(text) => {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("•").color(theme::accent()));
                    inline(ui, &text);
                });
            }
            Block::Code(text) => {
                ui.add_space(theme::SM);
                egui::Frame::default()
                    .fill(theme::chrome())
                    .corner_radius(egui::CornerRadius::same(theme::RADIUS))
                    .inner_margin(egui::Margin::same(theme::MD as i8))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.add(egui::Label::new(egui::RichText::new(text).monospace()).wrap());
                    });
                ui.add_space(theme::SM);
            }
        }
    }
}

fn inline(ui: &mut egui::Ui, text: &str) {
    let mut job = LayoutJob::default();
    for segment in inline_segments(text) {
        let (text, strong, code) = match segment {
            Segment::Text(text) => (text, false, false),
            Segment::Strong(text) => (text, true, false),
            Segment::Code(text) => (text, false, true),
        };
        let format = TextFormat {
            font_id: if code {
                egui::FontId::monospace(13.5)
            } else {
                egui::FontId::proportional(15.0)
            },
            color: if strong {
                ui.visuals().strong_text_color()
            } else {
                ui.visuals().text_color()
            },
            background: if code {
                theme::chrome()
            } else {
                egui::Color32::TRANSPARENT
            },
            ..TextFormat::default()
        };
        job.append(&text, 0.0, format);
    }
    ui.add(egui::Label::new(job).wrap());
    ui.add_space(theme::XS);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markdown_becomes_structured_blocks_instead_of_raw_markers() {
        let parsed = blocks(
            "### Summary\n\nParsing `semver` **carefully**.\ncontinues here.\n\n- First\n- Second\n\n```rust\nfn check() {}\n```",
        );
        assert_eq!(
            parsed,
            vec![
                Block::Heading("Summary".into()),
                Block::Paragraph("Parsing `semver` **carefully**. continues here.".into()),
                Block::Bullet("First".into()),
                Block::Bullet("Second".into()),
                Block::Code("fn check() {}".into()),
            ]
        );
        assert!(parsed.iter().all(|block| match block {
            Block::Heading(text) | Block::Paragraph(text) => !text.starts_with("###"),
            _ => true,
        }));
    }

    #[test]
    fn inline_code_and_bold_are_separate_from_plain_text() {
        assert_eq!(
            inline_segments("Use `semver` **now**, please."),
            vec![
                Segment::Text("Use ".into()),
                Segment::Code("semver".into()),
                Segment::Text(" ".into()),
                Segment::Strong("now".into()),
                Segment::Text(", please.".into()),
            ]
        );
    }

    #[test]
    fn unmatched_markers_and_blank_input_do_not_create_empty_blocks() {
        assert!(blocks("\n\n").is_empty());
        assert_eq!(
            inline_segments("An unmatched ` marker"),
            vec![Segment::Text("An unmatched ` marker".into())]
        );
    }
}
