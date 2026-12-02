use caudex_core::{
    Color, Fidelity, Object, Page, Point, TextAlignment, TextBlock, TextEmphasis, TextSpan,
};
use onenote_parser::{
    contents::{ParagraphStyling, RichText},
    property::{common::ColorRef, rich_text::ParagraphAlignment},
};

// SpeedyNote adds this padding inside its current text boxes.
const TEXTBOX_PADDING: f64 = 6.0;

pub fn add_paragraph(page: &mut Page, source: &RichText, position: Point, width: f64) -> f64 {
    let (text, spans) = styled_text(source);
    let styles = source.text_run_formatting();
    let base = source.paragraph_style();
    let font = styles
        .iter()
        .find_map(ParagraphStyling::font)
        .or_else(|| base.font());
    let font_size = font_size(source);
    let cjk_font = font.is_some_and(|name| {
        let name = name.to_ascii_lowercase();
        name.contains("yahei")
            || name.contains("pingfang")
            || name.contains("simsun")
            || name.chars().any(is_cjk)
    });
    // The source usually leaves line layout automatic. CJK fonts reserve
    // taller line boxes, including for empty paragraphs in a CJK font.
    let line_height = if cjk_font || text.chars().any(is_cjk) {
        (font_size * 1.67).ceil()
    } else {
        (font_size * 1.25).ceil()
    };
    let line_height = line_height.max(spacing(
        source
            .paragraph_line_spacing_exact()
            .or_else(|| base.paragraph_line_spacing_exact()),
    ));
    let before = spacing(Some(source.paragraph_space_before()));
    let after = spacing(Some(source.paragraph_space_after()));
    let lines = text
        .split('\n')
        .map(|line| (line_width(line, font_size) / width).ceil().max(1.0))
        .sum::<f64>();
    let advance = line_height * lines;
    if text.trim().is_empty() {
        return before + advance + after;
    }

    let first_run_color = styles.iter().find_map(ParagraphStyling::font_color);
    let color =
        manual_color(first_run_color.or_else(|| base.font_color())).unwrap_or([0, 0, 0, 255]);
    if styles
        .iter()
        .filter_map(ParagraphStyling::font_color)
        .any(|value| Some(value) != first_run_color)
    {
        page.findings.add(
            Fidelity::Approximate,
            "Mixed text colors reduced to one color per paragraph",
        );
    }
    let first_run_size = styles.iter().find_map(ParagraphStyling::font_size);
    if styles
        .iter()
        .filter_map(ParagraphStyling::font_size)
        .any(|value| Some(value) != first_run_size)
    {
        page.findings.add(
            Fidelity::Approximate,
            "Mixed font sizes reduced to one size per paragraph",
        );
    }
    // Align the glyphs with the source anchor, accounting for native box inset
    // and the difference between the source line box and Qt's painted glyphs.
    let [mut x, mut y] = position;
    y += before;
    if x >= TEXTBOX_PADDING {
        x -= TEXTBOX_PADDING;
    }
    if y >= 4.0 {
        y -= 4.0;
    }
    page.findings.add(
        Fidelity::Approximate,
        "Editable textbox with estimated line wrapping and spacing",
    );
    page.objects.push(Object::Text(TextBlock {
        position: [x, y],
        size: [
            width + 2.0 * TEXTBOX_PADDING,
            advance + 2.0 * TEXTBOX_PADDING,
        ],
        text,
        font: font.map(str::to_owned),
        font_size,
        color,
        spans,
        align: match source.paragraph_alignment() {
            ParagraphAlignment::Center => TextAlignment::Center,
            ParagraphAlignment::Right => TextAlignment::Right,
            _ => TextAlignment::Left,
        },
    }));
    before + advance + after
}

pub fn estimated_width(text: &RichText) -> f64 {
    line_width(text.text(), font_size(text))
}

fn font_size(source: &RichText) -> f64 {
    let half_points = source
        .text_run_formatting()
        .iter()
        .find_map(ParagraphStyling::font_size)
        .or_else(|| source.paragraph_style().font_size())
        .unwrap_or(22);
    // 72 points per inch, 96 logical pixels per inch, two half-points per point.
    (f64::from(half_points) * 2.0 / 3.0).clamp(4.0, 192.0)
}

fn line_width(line: &str, font_size: f64) -> f64 {
    line.chars()
        .map(|ch| match ch {
            '\t' => 2.0,
            ' ' => 0.32,
            _ if ch.is_ascii() => 0.57,
            _ => 1.0,
        })
        .sum::<f64>()
        * font_size
}

fn is_cjk(ch: char) -> bool {
    matches!(ch, '\u{3000}'..='\u{9fff}' | '\u{ac00}'..='\u{d7af}' | '\u{20000}'..='\u{3134f}')
}

fn spacing(value: Option<f32>) -> f64 {
    f64::from(value.filter(|n| n.is_finite() && *n >= 0.0).unwrap_or(0.0)) * 48.0
}

fn manual_color(color: Option<ColorRef>) -> Option<Color> {
    match color {
        Some(ColorRef::Manual { r, g, b }) => Some([r, g, b, 255]),
        _ => None,
    }
}

fn styled_text(source: &RichText) -> (String, Vec<TextSpan>) {
    let mut text = String::with_capacity(source.text().len());
    let mut spans = Vec::<TextSpan>::new();
    let mut chars = source.text().chars().peekable();
    let mut units = 0u32;
    let base = source.paragraph_style();
    let styles = source.text_run_formatting();
    for (index, style) in styles.iter().chain(std::iter::once(base)).enumerate() {
        let end = source
            .text_run_indices()
            .get(index)
            .copied()
            .unwrap_or(u32::MAX);
        let start = text.len();
        while let Some(&ch) = chars.peek() {
            let next = units.saturating_add(ch.len_utf16() as u32);
            if next > end {
                break;
            }
            chars.next();
            units = next;
            if ch != '\u{fffc}' && !style.hidden() {
                text.push(if ch == '\u{b}' { '\n' } else { ch });
            }
        }
        let emphasis = TextEmphasis {
            bold: style.bold() || base.bold(),
            italic: style.italic() || base.italic(),
            underline: style.underline() || base.underline(),
            strikethrough: style.strikethrough() || base.strikethrough(),
            superscript: style.superscript() || base.superscript(),
            subscript: style.subscript() || base.subscript(),
            highlight: manual_color(style.highlight().or_else(|| base.highlight())),
        };
        if start < text.len() && emphasis != TextEmphasis::default() {
            if let Some(previous) = spans
                .last_mut()
                .filter(|span| span.range.end == start && span.emphasis == emphasis)
            {
                previous.range.end = text.len();
            } else {
                spans.push(TextSpan {
                    range: start..text.len(),
                    emphasis,
                });
            }
        }
        if chars.peek().is_none() {
            break;
        }
    }
    (text, spans)
}
