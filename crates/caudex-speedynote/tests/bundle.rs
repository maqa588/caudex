use std::{
    collections::BTreeMap,
    io::{Cursor, Read},
};

use anyhow::Result;
use caudex_core::{
    Asset, Attachment, BundleSink, Image, Object, Page, PageMetadata, PressureWidth, Stroke,
    StrokePoint, TextBlock, TextEmphasis, TextSpan,
};
use caudex_speedynote::{Mode, Paper, write_document, write_document_with_paper};
use image::{DynamicImage, ImageFormat};
use serde_json::Value;

#[derive(Default)]
struct MemoryBundle(BTreeMap<String, Vec<u8>>);

impl BundleSink for MemoryBundle {
    fn write(&mut self, path: &str, content: &mut dyn Read) -> Result<()> {
        let mut bytes = Vec::new();
        content.read_to_end(&mut bytes)?;
        assert!(self.0.insert(path.into(), bytes).is_none());
        Ok(())
    }
}

impl MemoryBundle {
    fn json(&self, path: &str) -> Result<Value> {
        Ok(serde_json::from_slice(&self.0[path])?)
    }
}

fn point(x: f64, y: f64, pressure: Option<f64>) -> StrokePoint {
    StrokePoint {
        position: [x, y],
        pressure,
        raw_pressure: None,
        timestamp_ms: None,
        tilt: None,
    }
}

fn stroke(points: Vec<StrokePoint>) -> Object {
    Object::Stroke(Stroke {
        points,
        thickness: 17.0,
        ignore_pressure: false,
        pressure_width: None,
        color: [255, 230, 40, 127],
    })
}

fn page() -> Page {
    Page {
        metadata: PageMetadata {
            source_id: "source-page".into(),
            title: "試験 – 笔记".into(),
            level: 2,
            author: None,
            created: "2026-01-01T09:00:00Z".into(),
            modified: "2026-01-02T09:00:00Z".into(),
        },
        height: Some(1100.0),
        objects: Vec::new(),
        findings: Default::default(),
    }
}

#[test]
fn native_independent_segments_and_rgba_pressure() -> Result<()> {
    let mut page = page();
    page.objects.push(stroke(vec![
        point(-10.0, 100.0, Some(0.2)),
        point(1025.0, 100.0, Some(0.8)),
    ]));
    page.objects.push(stroke(vec![
        point(400.0, 100.0, None),
        point(350.0, 115.0, None),
    ]));
    let mut bundle = MemoryBundle::default();
    let report = write_document("试验", vec![page], Mode::Edgeless, &mut bundle)?;

    assert_eq!(report[0].counts.strokes, 2);
    assert_eq!(report[0].counts.native_strokes, 4);
    assert_eq!(report[0].counts.points_with_pressure, 2);

    let manifest = bundle.json("document.json")?;
    assert_eq!(
        manifest["tile_index"],
        serde_json::json!(["-1,0", "0,0", "1,0"])
    );
    let center = bundle.json("tiles/0,0.json")?;
    let left = bundle.json("tiles/-1,0.json")?;
    let right = bundle.json("tiles/1,0.json")?;
    let layer = &center["layers"][0];
    let a = &left["layers"][0]["strokes"][0];
    let b = &layer["strokes"][0];
    let c = &right["layers"][0]["strokes"][0];
    assert_eq!(layer["id"], manifest["layers"][0]["id"]);
    assert_eq!(a["color"], "#7fffe628");
    assert_eq!(a["thickness"], 17.0);
    assert_eq!(a["points"][1]["x"], 1024.0);
    assert_eq!(b["points"][0]["x"], 0.0);
    assert_eq!(a["points"][1]["p"], b["points"][0]["p"]);
    assert_eq!(b["points"][1]["p"], c["points"][0]["p"]);
    assert!(layer["strokes"][1]["points"][0].get("p").is_none());
    assert_ne!(a["id"], b["id"]);
    Ok(())
}

#[test]
fn one_note_pressure_preserves_width_and_constant_width_fallbacks() -> Result<()> {
    let mut page = page();
    let pen = |y, pressures: Vec<Option<f64>>, ignore_pressure| {
        Object::Stroke(Stroke {
            points: pressures
                .into_iter()
                .enumerate()
                .map(|(index, pressure)| point(40.0 + index as f64, y, pressure))
                .collect(),
            thickness: 4.0,
            ignore_pressure,
            pressure_width: Some(PressureWidth {
                minimum_factor: 0.25,
                maximum_factor: 1.75,
            }),
            color: [231, 18, 37, 255],
        })
    };
    page.objects.push(pen(
        10.0,
        vec![Some(0.0), Some(0.5), Some(1.0), None],
        false,
    ));
    page.objects
        .push(pen(20.0, vec![Some(0.0), Some(1.0)], true));
    page.objects.push(pen(30.0, vec![None], false));

    let mut bundle = MemoryBundle::default();
    let report = write_document("笔迹", vec![page], Mode::Paged, &mut bundle)?;
    assert_eq!(report[0].counts.points_with_pressure, 5);
    let manifest = bundle.json("document.json")?;
    let page_id = manifest["page_order"][0].as_str().unwrap_or_default();
    let data = bundle.json(&format!("pages/{page_id}.json"))?;
    let strokes = &data["layers"][0]["strokes"];
    assert_eq!(strokes[0]["color"], "#ffe71225");
    assert_eq!(strokes[0]["thickness"], 7.0);
    for (index, expected_width) in [1.0, 4.0, 7.0, 4.0].into_iter().enumerate() {
        let p = strokes[0]["points"][index]["p"]
            .as_f64()
            .expect("width encoded in pressure");
        assert!((7.0 * p - expected_width).abs() < 1.0e-9);
    }
    for index in [1, 2] {
        assert_eq!(strokes[index]["thickness"], 4.0);
        assert!(strokes[index]["points"][0].get("p").is_none());
    }
    Ok(())
}

#[test]
fn dark_grid_uses_native_paper_and_recolors_only_black_foreground() -> Result<()> {
    for mode in [Mode::Paged, Mode::Edgeless] {
        let mut page = page();
        page.objects.push(Object::Stroke(Stroke {
            points: vec![point(40.0, 60.0, Some(0.5))],
            thickness: 4.0,
            ignore_pressure: false,
            pressure_width: None,
            color: [0, 0, 0, 127],
        }));
        page.objects.push(stroke(vec![point(60.0, 60.0, None)]));
        page.objects.push(Object::Text(TextBlock {
            position: [20.0, 20.0],
            size: [200.0, 50.0],
            text: "  标题<&".into(),
            font: None,
            font_size: 14.0,
            align: Default::default(),
            spans: vec![TextSpan {
                range: 2.."  标题<&".len(),
                emphasis: TextEmphasis {
                    bold: true,
                    highlight: Some([255, 255, 0, 255]),
                    ..Default::default()
                },
            }],
            color: [0, 0, 0, 255],
        }));

        let mut bundle = MemoryBundle::default();
        write_document_with_paper("Note", vec![page], mode, Paper::DarkGrid, &mut bundle)?;
        let manifest = bundle.json("document.json")?;
        let background = &manifest["default_background"];
        assert_eq!(background["type"], "grid");
        assert_eq!(background["color"], "#ff2b2b2b");
        assert_eq!(background["grid_color"], "#404040");
        assert_eq!(background["grid_spacing"], 32);

        let container = match mode {
            Mode::Paged => {
                let page_id = manifest["page_order"][0].as_str().unwrap_or_default();
                let data = bundle.json(&format!("pages/{page_id}.json"))?;
                assert_eq!(data["backgroundType"], 3);
                assert_eq!(data["backgroundColor"], background["color"]);
                assert_eq!(data["gridColor"], background["grid_color"]);
                assert_eq!(data["gridSpacing"], background["grid_spacing"]);
                data
            }
            Mode::Edgeless => {
                // Edgeless tiles get their paper from the document manifest.
                let data = bundle.json("tiles/0,0.json")?;
                assert!(data.get("backgroundType").is_none());
                data
            }
        };
        let strokes = &container["layers"][0]["strokes"];
        assert_eq!(strokes[0]["color"], "#7fffffff");
        assert_eq!(strokes[0]["thickness"], 4.0);
        assert_eq!(strokes[0]["points"][0]["p"], 0.5);
        assert_eq!(strokes[1]["color"], "#7fffe628");
        assert_eq!(container["objects"].as_array().unwrap().len(), 1);
        assert_eq!(container["objects"][0]["type"], "textbox");
        assert_eq!(container["objects"][0]["fontColor"], "#ffffffff");
        assert_eq!(
            container["objects"][0]["text"],
            "&#160;&#160;<span style=\"background-color:#555500\"><strong>标题&#60;&#38;</strong></span>"
        );
        assert!(bundle.0.keys().all(|path| path.ends_with(".json")));
    }
    Ok(())
}

#[test]
fn paged_images_text_attachments_and_drawing_order() -> Result<()> {
    let mut page = page();
    let mut encoded = Cursor::new(Vec::<u8>::new());
    DynamicImage::new_rgb8(3, 2).write_to(&mut encoded, ImageFormat::Png)?;
    let png = encoded.into_inner();
    let pdf = b"%PDF-1.4\n%%EOF\n";

    page.objects.push(stroke(vec![point(20.0, 30.0, None)]));
    page.objects.push(Object::Image(Image {
        asset: Asset {
            name: "图像.png".into(),
            length: png.len() as u64,
            data: Box::new(Cursor::new(png.clone())),
        },
        fallback: None,
        position: [20.0, 30.0],
        width: Some(150.0),
        height: None,
        background: false,
    }));
    page.objects
        .push(stroke(vec![point(20.0, 30.0, Some(0.5))]));
    page.objects.push(Object::Text(TextBlock {
        position: [1.0, 1.0],
        size: [200.0, 32.0],
        text: "日文 / 中文 *".into(),
        font: None,
        font_size: 11.0,
        align: Default::default(),
        spans: Vec::new(),
        color: [0, 0, 0, 255],
    }));
    page.objects.push(Object::Attachment(Attachment {
        asset: Asset {
            name: "../原稿.pdf".into(),
            length: pdf.len() as u64,
            data: Box::new(Cursor::new(pdf)),
        },
    }));
    let mut bundle = MemoryBundle::default();
    let reported = write_document("末", vec![page], Mode::Paged, &mut bundle)?;
    let manifest = bundle.json("document.json")?;
    let page_id = manifest["page_order"][0].as_str().unwrap_or_default();
    let page = bundle.json(&format!("pages/{page_id}.json"))?;
    assert_eq!(page["height"], 1100.0);
    assert_eq!(page["layers"].as_array().map(Vec::len), Some(2));
    let image = &page["objects"][0];
    let text = &page["objects"][1];
    assert_eq!(image["layerAffinity"], 0);
    assert_eq!(image["height"], 100.0);
    assert_eq!(text["layerAffinity"], 1);
    assert_eq!(text["text"], "日文 \\/ 中文 \\*");
    let path = image["imagePath"].as_str().unwrap_or_default();
    assert_eq!(bundle.0[&format!("assets/images/{path}")], png);
    let attachments = &reported[0].counts.attachment_files;
    assert_eq!(attachments.len(), 1);
    assert_eq!(bundle.0[&attachments[0].path], pdf);
    Ok(())
}
