#![forbid(unsafe_code)]

mod assets;
mod tiles;

use std::collections::BTreeMap;

use anyhow::{Result, ensure};
use caudex_core::{
    BundleSink, Color, Counts, Fidelity, Findings, Object, Page, PageReport, Point, PressureWidth,
    StrokePoint, TextAlignment, TextBlock, TextEmphasis,
};
use serde::Serialize;
use serde_json::{Value, json};
use uuid::Uuid;

use assets::Assets;
use tiles::{TILE_SIZE, TileCoord};

const MAX_COORD: f64 = 8_000_000.0;
const MAX_STROKE_WIDTH: f64 = 128.0;
const MAX_LAYERS: usize = 128;
const MAX_TILES: usize = 16_384;
const GRID_SPACING: u32 = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Edgeless,
    Paged,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Paper {
    Light,
    DarkGrid,
}

struct Background {
    name: &'static str,
    page_type: u8,
    color: &'static str,
    grid_color: &'static str,
}

impl Paper {
    fn background(self) -> Background {
        match self {
            Self::Light => Background {
                name: "None",
                page_type: 0,
                color: "#ffffffff",
                grid_color: "#c8c8c8",
            },
            Self::DarkGrid => Background {
                name: "grid",
                page_type: 3,
                color: "#ff2b2b2b",
                grid_color: "#404040",
            },
        }
    }

    fn foreground(self, color: Color) -> Color {
        match (self, color) {
            (Self::DarkGrid, [0, 0, 0, a]) => [255, 255, 255, a],
            (_, color) => color,
        }
    }
}

pub fn write_document(
    name: &str,
    pages: Vec<Page>,
    mode: Mode,
    sink: &mut dyn BundleSink,
) -> Result<Vec<PageReport>> {
    write_document_with_paper(name, pages, mode, Paper::Light, sink)
}

pub fn write_document_with_paper(
    name: &str,
    pages: Vec<Page>,
    mode: Mode,
    paper: Paper,
    sink: &mut dyn BundleSink,
) -> Result<Vec<PageReport>> {
    ensure!(
        !pages.is_empty(),
        "a SpeedyNote document needs at least one page"
    );
    ensure!(
        mode == Mode::Paged || pages.len() == 1,
        "an edgeless document maps to a single source page"
    );

    let mut identity = format!("{mode:?}\0{name}");
    if paper == Paper::DarkGrid {
        identity.push_str("\0paper=dark-grid");
    }
    for page in &pages {
        identity.push('\0');
        identity.push_str(&page.metadata.source_id);
    }
    let document_id = id(Uuid::NAMESPACE_OID, &identity);
    let background = paper.background();
    let mut manifest = manifest(name, &pages, mode, document_id, &background);
    let mut assets = Assets::new(sink);
    let mut reports = Vec::with_capacity(pages.len());
    let mut order = Vec::new();
    let mut dimensions = BTreeMap::new();

    for (index, page) in pages.into_iter().enumerate() {
        let page_id = id(document_id, &format!("page:{index}"));
        let (mut content, report) = encode_page(page, page_id, mode, paper, &mut assets)?;
        match mode {
            Mode::Edgeless => {
                let mut index = Vec::with_capacity(content.tiles.len());
                for ((x, y), tile) in content.tiles {
                    let filename = format!("{x},{y}");
                    write_json(
                        assets.sink,
                        &format!("tiles/{filename}.json"),
                        &json!({
                            "coord_x": x,
                            "coord_y": y,
                            "layers": tile.edgeless_layers(&content.layers),
                            "objects": tile.objects,
                        }),
                    )?;
                    index.push(filename);
                }
                manifest["layers"] = json!(content.layers);
                manifest["tile_size"] = json!(TILE_SIZE as i32);
                manifest["active_layer_index"] = json!(0);
                manifest["tile_index"] = json!(index);
                // SpeedyNote restores this as the viewport center, not its corner.
                let start = if content.bounds.min[0].is_finite() {
                    [
                        content.bounds.min[0]
                            + (content.bounds.max[0] - content.bounds.min[0]).min(440.0) / 2.0,
                        content.bounds.min[1]
                            + (content.bounds.max[1] - content.bounds.min[1]).min(320.0) / 2.0,
                    ]
                } else {
                    [0.0; 2]
                };
                manifest["last_position"] = json!({"x": start[0], "y": start[1]});
                manifest["position_history"] = json!([]);
            }
            Mode::Paged => {
                let uuid = page_id.to_string();
                let container = content.tiles.remove(&(0, 0)).unwrap_or_default();
                let [width, height] = content.size;
                write_json(
                    assets.sink,
                    &format!("pages/{uuid}.json"),
                    &json!({
                        "uuid": uuid, "pageIndex": index, "width": width, "height": height,
                        "backgroundType": background.page_type,
                        "backgroundColor": background.color,
                        "gridColor": background.grid_color,
                        "gridSpacing": GRID_SPACING, "lineSpacing": GRID_SPACING,
                        "pdfPageNumber": -1,
                        "isBookmarked": true, "bookmarkLabel": report.metadata.title,
                        "activeLayerIndex": 0, "layers": container.paged_layers(&content.layers),
                        "objects": container.objects,
                    }),
                )?;
                dimensions.insert(uuid.clone(), json!({"width": width, "height": height}));
                order.push(uuid);
            }
        }
        reports.push(report);
    }

    if mode == Mode::Paged {
        manifest["page_metadata"] = json!(dimensions);
        manifest["page_order"] = json!(order);
    }
    write_json(assets.sink, "document.json", &manifest)?;
    Ok(reports)
}

fn manifest(name: &str, pages: &[Page], mode: Mode, id: Uuid, background: &Background) -> Value {
    let first = &pages[0].metadata;
    let created = pages
        .iter()
        .map(|p| p.metadata.created.as_str())
        .min()
        .unwrap_or(&first.created);
    let modified = pages
        .iter()
        .map(|p| p.metadata.modified.as_str())
        .max()
        .unwrap_or(&first.modified);
    json!({
        "bundle_format_version": 3,
        "notebook_id": id.to_string(),
        "name": name,
        "author": first.author.as_deref().unwrap_or_default(),
        "created": created,
        "last_modified": modified,
        "mode": match mode { Mode::Edgeless => "edgeless", Mode::Paged => "paged" },
        "pdf_path": "",
        "last_accessed_page": 0,
        "default_background": {
            "type": background.name,
            "color": background.color,
            "grid_color": background.grid_color,
            "grid_spacing": GRID_SPACING,
            "line_spacing": GRID_SPACING,
            "page_width": 816,
            "page_height": 1056,
        }
    })
}

struct EncodedPage {
    layers: Vec<Layer>,
    tiles: BTreeMap<TileCoord, Container>,
    bounds: Bounds,
    size: Point,
}

struct Bounds {
    min: Point,
    max: Point,
}

impl Default for Bounds {
    fn default() -> Self {
        Self {
            min: [f64::INFINITY; 2],
            max: [f64::NEG_INFINITY; 2],
        }
    }
}

impl Bounds {
    fn include(&mut self, position: Point, size: Point) {
        for axis in 0..2 {
            self.min[axis] = self.min[axis].min(position[axis]);
            self.max[axis] = self.max[axis].max(position[axis] + size[axis]);
        }
    }
}

#[derive(Serialize)]
struct Layer {
    id: String,
    name: String,
    visible: bool,
    opacity: f64,
    locked: bool,
}

impl Layer {
    fn new(page: Uuid, index: usize) -> Self {
        Self {
            id: id(page, &format!("layer:{index}")).to_string(),
            name: if index == 0 {
                "OneNote ink".into()
            } else {
                format!("OneNote ink {}", index + 1)
            },
            visible: true,
            opacity: 1.0,
            locked: false,
        }
    }
}

#[derive(Default)]
struct Container {
    ink: BTreeMap<usize, Vec<NativeStroke>>,
    objects: Vec<Value>,
}

impl Container {
    fn edgeless_layers(&self, layers: &[Layer]) -> Vec<Value> {
        self.ink
            .iter()
            .map(|(&index, strokes)| json!({"id": layers[index].id, "strokes": strokes}))
            .collect()
    }

    fn paged_layers(&self, layers: &[Layer]) -> Vec<Value> {
        layers
            .iter()
            .enumerate()
            .map(|(index, layer)| {
                json!({
                    "id": layer.id, "name": layer.name, "visible": layer.visible,
                    "opacity": layer.opacity, "locked": layer.locked,
                    "strokes": self.ink.get(&index).map_or(&[][..], Vec::as_slice),
                })
            })
            .collect()
    }

    fn translate(&mut self, delta: Point) {
        for point in self
            .ink
            .values_mut()
            .flatten()
            .flat_map(|stroke| &mut stroke.points)
        {
            point.x += delta[0];
            point.y += delta[1];
        }
        for object in &mut self.objects {
            object["x"] = json!(object["x"].as_f64().unwrap_or_default() + delta[0]);
            object["y"] = json!(object["y"].as_f64().unwrap_or_default() + delta[1]);
        }
    }
}

#[derive(Serialize)]
struct NativeStroke {
    id: String,
    color: String,
    thickness: f64,
    points: Vec<NativePoint>,
}

#[derive(Serialize)]
struct NativePoint {
    x: f64,
    y: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    p: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    t: Option<i64>,
}

fn encode_page(
    mut page: Page,
    page_id: Uuid,
    mode: Mode,
    paper: Paper,
    assets: &mut Assets<'_>,
) -> Result<(EncodedPage, PageReport)> {
    let mut tiles: BTreeMap<TileCoord, Container> = BTreeMap::new();
    let mut layers = vec![Layer::new(page_id, 0)];
    let mut layer = 0;
    let mut stroke_seen = false;
    let mut needs_layer = false;
    let mut bounds = Bounds::default();
    let mut counts = Counts::default();
    let findings = &mut page.findings;

    for (index, object) in page.objects.into_iter().enumerate() {
        let object_id = id(page_id, &format!("object:{index}"));
        let (position, size, mut data, background) = match object {
            Object::Stroke(stroke) => {
                counts.strokes += 1;
                counts.points += stroke.points.len();
                counts.points_with_pressure += stroke
                    .points
                    .iter()
                    .filter(|point| point.pressure.is_some())
                    .count();
                if stroke.points.is_empty()
                    || !stroke.points.iter().all(|point| valid(point.position))
                {
                    findings.add(
                        Fidelity::Unsupported,
                        format!(
                            "Ink stroke {} has no points or exceeds the coordinate range",
                            index + 1
                        ),
                    );
                    continue;
                }

                let width = match stroke.thickness {
                    width if width.is_finite() && width > 0.0 => width,
                    _ => {
                        findings.add(
                            Fidelity::Approximate,
                            "Invalid source stroke width replaced by 1.0",
                        );
                        1.0
                    }
                };
                if stroke.ignore_pressure
                    && stroke.points.iter().any(|point| point.pressure.is_some())
                {
                    findings.add(
                        Fidelity::Approximate,
                        "Brush ignored source pressure; target renders constant width",
                    );
                }
                let mut points = stroke.points;
                if stroke.ignore_pressure {
                    for point in &mut points {
                        point.pressure = None;
                    }
                }
                let thickness =
                    encode_pressure_width(&mut points, width, stroke.pressure_width, findings)?;
                if needs_layer {
                    if layers.len() < MAX_LAYERS {
                        layer = layers.len();
                        layers.push(Layer::new(page_id, layer));
                    } else {
                        findings.add(
                            Fidelity::Approximate,
                            "Mixed drawing order exceeds the layer limit",
                        );
                    }
                    needs_layer = false;
                }
                stroke_seen = true;
                for point in &points {
                    let radius = thickness / 2.0;
                    bounds.include(
                        [point.position[0] - radius, point.position[1] - radius],
                        [thickness; 2],
                    );
                }

                let segments = match mode {
                    Mode::Edgeless => tiles::split(&points)?,
                    Mode::Paged => vec![tiles::Segment {
                        tile: (0, 0),
                        points,
                    }],
                };
                if segments.len() > 1 {
                    findings.add(
                        Fidelity::Approximate,
                        "Cross-tile stroke stored as independently editable native segments",
                    );
                }
                let color = argb(paper.foreground(stroke.color));
                for (segment_index, segment) in segments.into_iter().enumerate() {
                    let origin = tiles::origin(segment.tile);
                    let native = NativeStroke {
                        id: id(object_id, &format!("segment:{segment_index}")).to_string(),
                        color: color.clone(),
                        thickness,
                        points: segment
                            .points
                            .iter()
                            .map(|point| native_point(point, origin))
                            .collect(),
                    };
                    tiles
                        .entry(segment.tile)
                        .or_default()
                        .ink
                        .entry(layer)
                        .or_default()
                        .push(native);
                    counts.native_strokes += 1;
                }
                ensure!(
                    tiles.len() <= MAX_TILES,
                    "page exceeds {MAX_TILES} occupied tiles"
                );
                continue;
            }
            Object::Attachment(attachment) => {
                assets.attachment(
                    &object_id.to_string(),
                    attachment.asset,
                    &mut counts,
                    findings,
                )?;
                continue;
            }
            Object::Image(image) => {
                let position = image.position;
                let background = image.background;
                let Some((size, value)) =
                    assets.image(&object_id.to_string(), image, &mut counts, findings)?
                else {
                    continue;
                };
                (position, size, value, background)
            }
            Object::Text(text) => {
                counts.text_blocks += 1;
                if !object_valid(text.position, text.size) {
                    findings.add(
                        Fidelity::Unsupported,
                        "Text box outside the supported coordinate range",
                    );
                    continue;
                }
                (
                    text.position,
                    text.size,
                    json!({
                        "id": object_id.to_string(), "type": "textbox",
                        "text": styled_markdown(&text, paper),
                        "fontFamily": text.font.as_deref().map(|font| match font {
                            "微软雅黑" => "Microsoft YaHei",
                            font => font,
                        }).unwrap_or_default(),
                        "fontSize": text.font_size,
                        "alignment": match text.align {
                            TextAlignment::Left => "left",
                            TextAlignment::Center => "center",
                            TextAlignment::Right => "right",
                        },
                        "fontColor": argb(paper.foreground(text.color)),
                        "backgroundColor": "#00ffffff",
                        "showBorder": false, "textLayoutVersion": 1,
                    }),
                    false,
                )
            }
        };
        let tile = if mode == Mode::Edgeless {
            tiles::coord(position)
        } else {
            (0, 0)
        };
        let origin = tiles::origin(tile);
        let affinity = if !background && stroke_seen {
            needs_layer = true;
            layer as i32
        } else {
            -1
        };
        data["x"] = json!(position[0] - origin[0]);
        data["y"] = json!(position[1] - origin[1]);
        data["width"] = json!(size[0]);
        data["height"] = json!(size[1]);
        data["zOrder"] = json!(index);
        data["layerAffinity"] = json!(affinity);
        data["rotation"] = json!(0);
        data["locked"] = json!(false);
        data["visible"] = json!(true);
        bounds.include(position, size);
        tiles.entry(tile).or_default().objects.push(data);
        ensure!(
            tiles.len() <= MAX_TILES,
            "page exceeds {MAX_TILES} occupied tiles"
        );
    }

    let mut size = [0.0; 2];
    if mode == Mode::Paged {
        let delta = bounds.min.map(|value| -value.min(0.0));
        if delta != [0.0, 0.0] {
            if let Some(container) = tiles.get_mut(&(0, 0)) {
                container.translate(delta);
            }
            findings.add(
                Fidelity::Approximate,
                "Paged canvas translated to include negative coordinates",
            );
        }
        let source_height = page
            .height
            .filter(|value| *value <= MAX_COORD)
            .unwrap_or(1056.0);
        size = [
            (bounds.max[0] + delta[0] + 16.0).max(816.0),
            (bounds.max[1] + delta[1] + 16.0).max(source_height),
        ];
        findings.add(
            Fidelity::Approximate,
            "Paged canvas width inferred from content and default paper size",
        );
    }
    let report = PageReport {
        metadata: page.metadata,
        counts,
        findings: page.findings.into_report(),
    };
    Ok((
        EncodedPage {
            tiles,
            layers,
            bounds,
            size,
        },
        report,
    ))
}

fn literal_markdown(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    append_text(&mut escaped, text, false);
    escaped
}

fn append_text(output: &mut String, text: &str, html_span: bool) {
    use std::fmt::Write;

    let mut previous = '\n';
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '\t' => output.push_str("&#160;&#160;&#160;&#160;"),
            ' ' if matches!(previous, '\n' | ' ' | '\t') || chars.peek() == Some(&' ') => {
                output.push_str("&#160;");
            }
            ch if ch.is_ascii_punctuation() && html_span => {
                let _ = write!(output, "&#{};", u32::from(ch));
            }
            ch if ch.is_ascii_punctuation() => {
                output.push('\\');
                output.push(ch);
            }
            ch => output.push(ch),
        }
        previous = ch;
    }
}

fn styled_markdown(text: &TextBlock, paper: Paper) -> String {
    use std::fmt::Write;

    let mut output = String::new();
    let mut cursor = 0;
    for span in &text.spans {
        let (Some(prefix), Some(value)) = (
            text.text.get(cursor..span.range.start),
            text.text.get(span.range.clone()),
        ) else {
            return literal_markdown(&text.text);
        };
        if !prefix.is_empty() {
            append_text(&mut output, prefix, false);
        }
        let TextEmphasis {
            bold,
            italic,
            underline,
            strikethrough,
            superscript,
            subscript,
            highlight,
        } = span.emphasis;
        if let Some([mut r, mut g, mut b, _]) = highlight {
            if paper == Paper::DarkGrid {
                // A reduced highlight lightness keeps the light ink legible.
                r /= 3;
                g /= 3;
                b /= 3;
            }
            let _ = write!(
                output,
                "<span style=\"background-color:#{r:02x}{g:02x}{b:02x}\">"
            );
        }
        let tags = [
            (bold, "strong"),
            (italic, "em"),
            (underline, "u"),
            (strikethrough, "s"),
            (superscript, "sup"),
            (subscript, "sub"),
        ];
        for (_, tag) in tags.iter().filter(|(enabled, _)| *enabled) {
            let _ = write!(output, "<{tag}>");
        }
        append_text(&mut output, value, true);
        for (_, tag) in tags.iter().rev().filter(|(enabled, _)| *enabled) {
            let _ = write!(output, "</{tag}>");
        }
        if highlight.is_some() {
            output.push_str("</span>");
        }
        cursor = span.range.end;
    }
    append_text(&mut output, &text.text[cursor..], false);
    output
}

fn encode_pressure_width(
    points: &mut [StrokePoint],
    width: f64,
    curve: Option<PressureWidth>,
    findings: &mut Findings,
) -> Result<f64> {
    let curve = curve.filter(|_| {
        points
            .iter()
            .any(|p| p.pressure.is_some_and(f64::is_finite))
    });
    if let Some(curve) = &curve {
        ensure!(
            curve.maximum_factor.is_finite()
                && curve.minimum_factor > 0.0
                && curve.minimum_factor <= curve.maximum_factor,
            "invalid stroke pressure width range"
        );
    }
    // SpeedyNote renders baseThickness × p and interpolates p within [0, 1].
    // Leave room for the strongest points and encode their actual widths.
    let maximum_factor = curve
        .as_ref()
        .map_or(1.0, |curve| curve.maximum_factor.max(1.0));
    let required_width = width * maximum_factor;
    let native_width = required_width.min(MAX_STROKE_WIDTH);
    if required_width > MAX_STROKE_WIDTH {
        findings.add(
            Fidelity::Approximate,
            "Stroke width limited to 128 canvas units",
        );
    }
    if let Some(curve) = curve {
        let span = curve.maximum_factor - curve.minimum_factor;
        for point in points {
            let factor = point.pressure.filter(|p| p.is_finite()).map_or(1.0, |p| {
                span.mul_add(p.clamp(0.0, 1.0), curve.minimum_factor)
            });
            point.pressure = Some((width * factor / native_width).min(1.0));
        }
    }
    Ok(native_width)
}

fn native_point(point: &StrokePoint, origin: Point) -> NativePoint {
    NativePoint {
        x: point.position[0] - origin[0],
        y: point.position[1] - origin[1],
        p: point
            .pressure
            .filter(|value| value.is_finite())
            .map(|value| value.clamp(0.0, 1.0)),
        t: point.timestamp_ms,
    }
}

fn id(namespace: Uuid, name: &str) -> Uuid {
    Uuid::new_v5(&namespace, name.as_bytes())
}

fn argb([r, g, b, a]: Color) -> String {
    format!("#{a:02x}{r:02x}{g:02x}{b:02x}")
}

fn valid(point: Point) -> bool {
    point.iter().all(|value| value.abs() <= MAX_COORD)
}

fn object_valid(position: Point, size: Point) -> bool {
    valid(position)
        && valid([position[0] + size[0], position[1] + size[1]])
        && size.iter().all(|&value| value > 0.0)
}

fn write_json(sink: &mut dyn BundleSink, path: &str, value: &Value) -> Result<()> {
    let data = serde_json::to_vec(value)?;
    sink.write(path, &mut data.as_slice())
}
