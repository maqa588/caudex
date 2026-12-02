use anyhow::Result;
use caudex_core::{
    Asset, Attachment, Fidelity, Image, Object, Page, PageMetadata, Point, PressureWidth, Stroke,
    StrokePoint,
};
use onenote_parser::{
    contents::{
        Content, EmbeddedFile, FileDataStatus, Image as OneImage, Ink, Outline, OutlineItem,
        RichText,
    },
    page::{Page as OnePage, PageContent},
};
use time::format_description::well_known::Rfc3339;

const PX_PER_HALF_INCH: f64 = 48.0;
const PX_PER_INK_UNIT: f64 = 96.0 / 2_540.0;
const MAX_OUTLINE_DEPTH: usize = 64;

pub fn convert(source: &OnePage) -> Result<Page> {
    let mut page = Page {
        metadata: PageMetadata {
            source_id: source.link_target_id().to_owned(),
            title: source.title_text().unwrap_or("Untitled").to_owned(),
            level: source.level(),
            author: source.author().map(str::to_owned),
            created: source.created_time().format(&Rfc3339)?,
            modified: source.updated_time().format(&Rfc3339)?,
        },
        height: layout(source.height()),
        objects: Vec::new(),
        findings: Default::default(),
    };
    if source
        .ink_recognition()
        .is_some_and(|ocr| !ocr.lines().is_empty())
    {
        page.findings.add(
            Fidelity::Unsupported,
            "OneNote handwriting recognition data",
        );
    }
    if let Some(title) = source.title() {
        add_title(&mut page, title);
    }
    for item in source.contents() {
        match item {
            PageContent::Ink(ink) => add_ink(&mut page, ink, [0.0; 2]),
            PageContent::Image(image) => {
                add_image(&mut page, image, [0.0; 2]);
            }
            PageContent::EmbeddedFile(file) => add_attachment(&mut page, file),
            PageContent::Outline(outline) => {
                add_outline_at(&mut page, outline, outline_position(outline, [0.0; 2]));
            }
            PageContent::Unknown => page
                .findings
                .add(Fidelity::Unsupported, "Unknown OneNote page object"),
        }
    }
    Ok(page)
}

fn layout(value: Option<f32>) -> Option<f64> {
    value
        .filter(|value| value.is_finite() && *value > 0.0)
        .map(|value| f64::from(value) * PX_PER_HALF_INCH)
}

fn offset(value: Option<f32>) -> f64 {
    f64::from(value.unwrap_or_default()) * PX_PER_HALF_INCH
}

fn add_ink(page: &mut Page, ink: &Ink, parent: Point) {
    let origin = [
        parent[0] + offset(ink.offset_horizontal()),
        parent[1] + offset(ink.offset_vertical()),
    ];
    if !ink.child_groups().is_empty() {
        page.findings
            .add(Fidelity::Approximate, "Ink group editing relationship");
        for child in ink.child_groups() {
            add_ink(page, child, origin);
        }
    }
    for stroke in ink.ink_strokes() {
        let mut x = 0.0;
        let mut y = 0.0;
        let pressure = stroke.normal_pressure();
        let mut invalid_pressure = false;
        let points = stroke
            .path()
            .iter()
            .enumerate()
            .map(|(index, point)| {
                let raw_pressure = pressure
                    .and_then(|channel| channel.samples.get(index))
                    .copied();
                let pressure = pressure.zip(raw_pressure).and_then(|(channel, raw)| {
                    let min = i64::from(channel.minimum);
                    let max = i64::from(channel.maximum);
                    if min >= max {
                        invalid_pressure = true;
                        return None;
                    }
                    invalid_pressure |= !(min..=max).contains(&raw);
                    Some((raw.clamp(min, max) - min) as f64 / (max - min) as f64)
                });
                x += f64::from(point.x());
                y += f64::from(point.y());
                StrokePoint {
                    position: [
                        origin[0] + x * PX_PER_INK_UNIT,
                        origin[1] + y * PX_PER_INK_UNIT,
                    ],
                    pressure,
                    raw_pressure,
                    timestamp_ms: None,
                    tilt: None,
                }
            })
            .collect();
        if invalid_pressure {
            page.findings.add(Fidelity::Approximate, "Pressure above or below the source limits is clamped; invalid ranges use constant width");
        }
        if stroke.has_other_packet_dimensions() {
            page.findings.add(
                Fidelity::Unsupported,
                "Additional ink packet channel such as tilt or time",
            );
        }
        let width = f64::from(stroke.width().max(stroke.height())) * PX_PER_INK_UNIT;
        if stroke.pen_tip().unwrap_or_default() != 0
            || (stroke.width() - stroke.height()).abs() > 0.01
        {
            page.findings.add(
                Fidelity::Approximate,
                "Non-round OneNote pen tip approximated with a round stroke",
            );
        }
        let [r, g, b, _] = stroke.color().unwrap_or_default().to_le_bytes();
        let mut alpha = stroke.transparency().unwrap_or(255);
        if stroke
            .raster_operation()
            .is_some_and(|operation| operation != 13)
        {
            page.findings.add(
                Fidelity::Approximate,
                "OneNote raster operation approximated with alpha blending",
            );
            if stroke.raster_operation() == Some(9) && stroke.transparency().is_none() {
                alpha = 110;
            }
        }
        if alpha < 255 {
            page.findings.add(
                Fidelity::Approximate,
                "Translucent ink uses SpeedyNote alpha blending",
            );
        }
        page.objects.push(Object::Stroke(Stroke {
            points,
            thickness: width,
            ignore_pressure: stroke.ignores_pressure(),
            // Matches the width response in the aligned OneNote sample and the
            // compatible ink pressure mapping in WPF's StrokeNodeIterator.
            pressure_width: Some(PressureWidth {
                minimum_factor: 0.25,
                maximum_factor: 1.75,
            }),
            color: [r, g, b, alpha],
        }));
    }
    if ink.ink_strokes().is_empty() && ink.child_groups().is_empty() {
        page.findings
            .add(Fidelity::Unsupported, "Empty or unreadable ink container");
    }
}

fn outline_position(outline: &Outline, base: Point) -> Point {
    [
        base[0] + offset(outline.offset_horizontal()),
        base[1] + offset(outline.offset_vertical()),
    ]
}

fn add_title(page: &mut Page, title: &onenote_parser::page::Title) {
    let mut origin = [
        offset(Some(title.offset_horizontal())),
        offset(Some(title.offset_vertical())),
    ];
    // A title with no explicit layout starts inside OneNote's title margin.
    if origin == [0.0; 2] {
        origin = [48.0, 24.0];
    }
    let mut bottom = origin[1];
    for (index, outline) in title.contents().iter().enumerate() {
        let mut position = outline_position(outline, origin);
        position[1] = position[1].max(bottom);
        if index > 0
            && let Some((date, time)) = title_date_time(outline)
        {
            let date_width = crate::text::estimated_width(date);
            let time_x = position[0] + date_width + 24.0;
            let date_height = add_text(page, date, position, date_width + 4.0);
            let time_height = add_text(page, time, [time_x, position[1]], 96.0);
            bottom = position[1] + date_height.max(time_height);
        } else {
            bottom = add_outline_at(page, outline, position);
        }
    }
}

fn title_date_time(outline: &Outline) -> Option<(&RichText, &RichText)> {
    let [OutlineItem::Element(date), OutlineItem::Element(time)] = outline.items() else {
        return None;
    };
    let ([Content::RichText(date)], [Content::RichText(time)]) = (date.contents(), time.contents())
    else {
        return None;
    };
    (date.text().contains(|ch: char| ch.is_ascii_digit()) && time.text().contains(':'))
        .then_some((date, time))
}

fn add_outline_at(page: &mut Page, outline: &Outline, mut position: Point) -> f64 {
    let width = layout(outline.layout_max_width())
        .unwrap_or(560.0)
        .clamp(32.0, 16_384.0);
    add_items(page, outline.items(), &mut position, width, 0);
    position[1]
}

fn add_items(
    page: &mut Page,
    items: &[OutlineItem],
    position: &mut Point,
    width: f64,
    depth: usize,
) {
    if depth >= MAX_OUTLINE_DEPTH {
        page.findings
            .add(Fidelity::Unsupported, "Outline nesting limit reached");
        return;
    }
    for item in items {
        match item {
            OutlineItem::Group(group) => {
                add_items(page, group.outlines(), position, width, depth + 1);
            }
            OutlineItem::Element(element) => {
                if !element.list_contents().is_empty() {
                    page.findings
                        .add(Fidelity::Approximate, "List markers and numbering");
                }
                for content in element.contents() {
                    position[1] += add_content(page, content, *position, width, depth + 1);
                }
                let indent = 20.0;
                let mut child_position = [position[0] + indent, position[1]];
                add_items(
                    page,
                    element.children(),
                    &mut child_position,
                    (width - indent).max(32.0),
                    depth + 1,
                );
                position[1] = child_position[1];
            }
        }
    }
}

fn add_content(
    page: &mut Page,
    content: &Content,
    position: Point,
    width: f64,
    depth: usize,
) -> f64 {
    if depth >= MAX_OUTLINE_DEPTH {
        page.findings
            .add(Fidelity::Unsupported, "Outline nesting limit reached");
        return 0.0;
    }
    match content {
        Content::RichText(text) => add_text(page, text, position, width),
        Content::Image(image) => add_image(page, image, position),
        Content::EmbeddedFile(file) => {
            add_attachment(page, file);
            0.0
        }
        Content::Ink(ink) => {
            page.findings.add(
                Fidelity::Approximate,
                "Outline ink positioned using estimated paragraph layout",
            );
            add_ink(page, ink, position);
            0.0
        }
        Content::Table(table) => {
            page.findings
                .add(Fidelity::Approximate, "Table grid and cell styles");
            let cell_width = (width / f64::from(table.cols().max(1))).max(32.0);
            let mut y = position[1];
            for row in table.contents() {
                let mut end = y + 20.0;
                for (index, cell) in row.contents().iter().enumerate() {
                    let mut origin = [position[0] + index as f64 * cell_width, y];
                    for element in cell.contents() {
                        for content in element.contents() {
                            origin[1] += add_content(page, content, origin, cell_width, depth + 1);
                        }
                        add_items(page, element.children(), &mut origin, cell_width, depth + 1);
                    }
                    end = end.max(origin[1]);
                }
                y = end;
            }
            y - position[1]
        }
        Content::Unknown => {
            page.findings
                .add(Fidelity::Unsupported, "Unknown OneNote outline object");
            0.0
        }
    }
}

fn add_text(page: &mut Page, text: &RichText, position: Point, width: f64) -> f64 {
    use onenote_parser::contents::EmbeddedObject;

    if !text.hyperlinks().is_empty() {
        page.findings.add(
            Fidelity::Unsupported,
            "Text hyperlink or internal page link",
        );
    }
    if !text.math_inline_objects().is_empty() {
        page.findings
            .add(Fidelity::Unsupported, "Inline equation structure");
    }
    if !text.note_tags().is_empty() {
        page.findings
            .add(Fidelity::Unsupported, "OneNote text tags");
    }
    for object in text.embedded_objects() {
        if let EmbeddedObject::Ink(embedded) = object {
            page.findings.add(
                Fidelity::Approximate,
                "Inline ink kept as strokes with estimated placement",
            );
            add_ink(page, embedded.ink(), position);
        }
    }
    crate::text::add_paragraph(page, text, position, width)
}

fn add_image(page: &mut Page, image: &OneImage, origin: Point) -> f64 {
    if image.hyperlink_url().is_some()
        || !image.embeds().is_empty()
        || !image.note_tags().is_empty()
    {
        page.findings.add(
            Fidelity::Unsupported,
            "Image link, interactive embed or tag",
        );
    }
    if image.text().is_some() || image.alt_text().is_some() {
        page.findings.add(
            Fidelity::Unsupported,
            "Image OCR text or alternative description",
        );
    }
    if image.displayed_page_number().is_some() {
        page.findings.add(
            Fidelity::Approximate,
            "Printed page kept as image without its PDF page association",
        );
    }
    let name = image.image_filename().unwrap_or("OneNote image").to_owned();
    let primary = match (image.data_status(), image.read()) {
        (FileDataStatus::Available, Some(data)) => Some(Asset {
            name: name.clone(),
            length: image.size().unwrap_or_default(),
            data,
        }),
        _ => None,
    };
    let fallback = image
        .web_picture()
        .filter(|picture| picture.data_status() == FileDataStatus::Available)
        .map(|picture| Asset {
            name,
            length: picture.size(),
            data: picture.read(),
        });
    let (asset, fallback) = match (primary, fallback) {
        (Some(asset), fallback) => (asset, fallback),
        (None, Some(asset)) => {
            page.findings.add(
                Fidelity::Approximate,
                "Image recovered using its web preview",
            );
            (asset, None)
        }
        (None, None) => {
            page.findings
                .add(Fidelity::Unsupported, "Missing or invalid image payload");
            return 0.0;
        }
    };
    let width = layout(image.layout_max_width()).or_else(|| layout(image.picture_width()));
    let height = layout(image.layout_max_height()).or_else(|| layout(image.picture_height()));
    page.objects.push(Object::Image(Image {
        asset,
        fallback,
        position: [
            origin[0] + offset(image.offset_horizontal()),
            origin[1] + offset(image.offset_vertical()),
        ],
        width,
        height,
        background: image.is_background(),
    }));
    height.unwrap_or(0.0)
}

fn add_attachment(page: &mut Page, file: &EmbeddedFile) {
    if file.data_status() != FileDataStatus::Available {
        page.findings.add(
            Fidelity::Unsupported,
            format!("Missing or invalid attachment: {}", file.filename()),
        );
        return;
    }
    page.objects.push(Object::Attachment(Attachment {
        asset: Asset {
            name: file.filename().to_owned(),
            length: file.size(),
            data: file.read(),
        },
    }));
}
