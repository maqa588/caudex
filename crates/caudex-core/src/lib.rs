#![forbid(unsafe_code)]

use std::{collections::BTreeMap, io::Read, ops::Range};

use serde::Serialize;

pub type Point = [f64; 2];
pub type Color = [u8; 4];

/// Coordinates use logical pixels at 96 DPI, relative to the page's top left.
/// The source adapter resolves transforms before adding objects to a page.
pub struct Section {
    pub hierarchy: Vec<String>,
    pub pages: Vec<Page>,
}

pub struct Page {
    pub metadata: PageMetadata,
    pub height: Option<f64>,
    pub objects: Vec<Object>,
    pub findings: Findings,
}

#[derive(Clone, Serialize)]
pub struct PageMetadata {
    pub source_id: String,
    pub title: String,
    pub level: i32,
    pub author: Option<String>,
    pub created: String,
    pub modified: String,
}

pub enum Object {
    Stroke(Stroke),
    Image(Image),
    Text(TextBlock),
    Attachment(Attachment),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StrokePoint {
    pub position: Point,
    pub pressure: Option<f64>,
    pub raw_pressure: Option<i64>,
    pub timestamp_ms: Option<i64>,
    pub tilt: Option<Point>,
}

pub struct Stroke {
    pub points: Vec<StrokePoint>,
    pub thickness: f64,
    pub ignore_pressure: bool,
    pub pressure_width: Option<PressureWidth>,
    pub color: Color,
}

/// Linear width multipliers at normalized pressure 0 and 1.
pub struct PressureWidth {
    pub minimum_factor: f64,
    pub maximum_factor: f64,
}

pub struct Asset {
    pub name: String,
    pub length: u64,
    pub data: Box<dyn Read>,
}

pub struct Image {
    pub asset: Asset,
    pub fallback: Option<Asset>,
    pub position: Point,
    pub width: Option<f64>,
    pub height: Option<f64>,
    pub background: bool,
}

pub struct TextBlock {
    pub position: Point,
    pub size: Point,
    pub text: String,
    pub font: Option<String>,
    pub font_size: f64,
    pub color: Color,
    pub align: TextAlignment,
    pub spans: Vec<TextSpan>,
}

#[derive(Clone, Copy, Default)]
pub enum TextAlignment {
    #[default]
    Left,
    Center,
    Right,
}

/// Byte range in the block's UTF-8 text with additional inline formatting.
pub struct TextSpan {
    pub range: Range<usize>,
    pub emphasis: TextEmphasis,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct TextEmphasis {
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strikethrough: bool,
    pub superscript: bool,
    pub subscript: bool,
    pub highlight: Option<Color>,
}

pub struct Attachment {
    pub asset: Asset,
}

/// A reader emits sections as they become available. Consumers can serialize
/// and release previous sections before the next input file is opened.
pub trait DocumentReader<Input> {
    fn read(
        &self,
        input: Input,
        visit: &mut dyn FnMut(ReadEvent) -> anyhow::Result<()>,
    ) -> anyhow::Result<()>;
}

pub enum ReadEvent {
    Section(Section),
    Finding(String),
}

/// Each path is a relative UTF-8 member of the target document.
pub trait BundleSink {
    fn write(&mut self, path: &str, content: &mut dyn Read) -> anyhow::Result<()>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Fidelity {
    Approximate,
    Unsupported,
}

#[derive(Default)]
pub struct Findings(BTreeMap<(Fidelity, String), usize>);

impl Findings {
    pub fn add(&mut self, fidelity: Fidelity, message: impl Into<String>) {
        *self.0.entry((fidelity, message.into())).or_default() += 1;
    }

    pub fn into_report(self) -> Vec<Finding> {
        self.0
            .into_iter()
            .map(|((fidelity, message), count)| Finding {
                fidelity,
                message,
                count,
            })
            .collect()
    }
}

#[derive(Serialize)]
pub struct Finding {
    pub fidelity: Fidelity,
    pub message: String,
    pub count: usize,
}

#[derive(Default, Serialize)]
pub struct Counts {
    pub strokes: usize,
    pub points: usize,
    pub points_with_pressure: usize,
    pub native_strokes: usize,
    pub images: usize,
    pub text_blocks: usize,
    pub attachments: usize,
    pub attachment_files: Vec<RecoveredAttachment>,
}

#[derive(Serialize)]
pub struct RecoveredAttachment {
    pub original_name: String,
    pub path: String,
}

#[derive(Serialize)]
pub struct PageReport {
    pub metadata: PageMetadata,
    pub counts: Counts,
    pub findings: Vec<Finding>,
}

#[derive(Serialize)]
pub struct DocumentReport {
    pub hierarchy: Vec<String>,
    pub output: Option<String>,
    pub pages: Vec<PageReport>,
}

#[derive(Default, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ReportStatus {
    #[default]
    Inspection,
    Converted,
    Rejected,
}

#[derive(Default, Serialize)]
pub struct Report {
    pub status: ReportStatus,
    pub documents: Vec<DocumentReport>,
    pub input_findings: Vec<String>,
}

impl Report {
    pub fn has_losses(&self) -> bool {
        !self.input_findings.is_empty()
            || self
                .documents
                .iter()
                .flat_map(|doc| &doc.pages)
                .any(|page| !page.findings.is_empty())
    }
}

/// A portable path component. An ordinal or generated identifier should be
/// prepended by callers that need uniqueness on case-insensitive filesystems.
pub fn safe_name(name: &str) -> String {
    let mut result: String = name
        .chars()
        .map(|ch| {
            if ch.is_control() || matches!(ch, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
            {
                '_'
            } else {
                ch
            }
        })
        .scan(0, |bytes, ch| {
            *bytes += ch.len_utf8();
            (*bytes <= 96).then_some(ch)
        })
        .collect();
    let trimmed = result.trim_matches([' ', '.']);
    if trimmed.is_empty() {
        return "Untitled".into();
    }
    if trimmed.len() != result.len() {
        result = trimmed.to_owned();
    }
    result
}
