use std::{
    collections::HashSet,
    fs::File,
    io::{self, BufReader, Read, Seek, Write},
};

use anyhow::Result;
use caudex_core::{
    Asset, BundleSink, Counts, Fidelity, Findings, Image, Point, RecoveredAttachment, safe_name,
};
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::{MAX_COORD, object_valid};

const MAX_IMAGE_BYTES: u64 = 64 * 1024 * 1024;
const MAX_ATTACHMENT_BYTES: u64 = 256 * 1024 * 1024;

pub struct Assets<'a> {
    pub sink: &'a mut dyn BundleSink,
    image_hashes: HashSet<String>,
}

impl<'a> Assets<'a> {
    pub fn new(sink: &'a mut dyn BundleSink) -> Self {
        Self {
            sink,
            image_hashes: HashSet::new(),
        }
    }

    pub fn attachment(
        &mut self,
        id: &str,
        asset: Asset,
        counts: &mut Counts,
        findings: &mut Findings,
    ) -> Result<()> {
        counts.attachments += 1;
        if let Some(file) = spool(asset.data, asset.length, MAX_ATTACHMENT_BYTES)? {
            self.recover(id, &asset.name, file, counts)?;
            findings.add(
                Fidelity::Approximate,
                "Attachment bytes recovered in bundle assets; source attachment widget unavailable",
            );
        } else {
            findings.add(
                Fidelity::Unsupported,
                format!("Attachment too large or incomplete: {}", asset.name),
            );
        }
        Ok(())
    }

    fn recover(&mut self, id: &str, name: &str, mut file: File, counts: &mut Counts) -> Result<()> {
        file.rewind()?;
        let path = format!("assets/attachments/{id}-{}", safe_name(name));
        self.sink.write(&path, &mut file)?;
        counts.attachment_files.push(RecoveredAttachment {
            original_name: name.to_owned(),
            path,
        });
        Ok(())
    }

    pub fn image(
        &mut self,
        id: &str,
        image: Image,
        counts: &mut Counts,
        findings: &mut Findings,
    ) -> Result<Option<(Point, Value)>> {
        counts.images += 1;
        let mut primary = spool(image.asset.data, image.asset.length, MAX_IMAGE_BYTES)?;
        let decoded = primary.as_ref().map(dimensions).transpose()?.flatten();
        let mut candidate = decoded.and_then(|decoded| primary.take().map(|file| (decoded, file)));
        if let Some(original) = primary {
            self.recover(id, &image.asset.name, original, counts)?;
            findings.add(
                Fidelity::Approximate,
                "Non-renderable original image bytes recovered in bundle assets",
            );
        }
        if candidate.is_none()
            && let Some(fallback) = image.fallback
        {
            let preview = spool(fallback.data, fallback.length, MAX_IMAGE_BYTES)?;
            candidate = preview
                .as_ref()
                .map(dimensions)
                .transpose()?
                .flatten()
                .zip(preview);
            if candidate.is_some() {
                findings.add(
                    Fidelity::Approximate,
                    "Image rendered using the OneNote web preview",
                );
            }
        }
        let Some(((format, pixels), mut file)) = candidate else {
            findings.add(
                Fidelity::Unsupported,
                format!(
                    "Image format, size or payload unsupported: {}",
                    image.asset.name
                ),
            );
            return Ok(None);
        };

        let aspect = pixels[0] / pixels[1];
        let size = match (image.width, image.height) {
            (Some(w), Some(h)) => [w, h],
            (Some(w), None) => [w, w / aspect],
            (None, Some(h)) => [h * aspect, h],
            (None, None) => pixels,
        };
        if !object_valid(image.position, size) || size.iter().any(|&n| n > MAX_COORD / 4.0) {
            findings.add(
                Fidelity::Unsupported,
                format!(
                    "Image outside supported coordinate range: {}",
                    image.asset.name
                ),
            );
            if decoded.is_some() {
                self.recover(id, &image.asset.name, file, counts)?;
            }
            return Ok(None);
        }
        if image.width.is_none() && image.height.is_none() {
            findings.add(
                Fidelity::Approximate,
                "Image layout size inferred from pixel dimensions",
            );
        }

        file.rewind()?;
        let mut digest = Sha256::new();
        io::copy(&mut file, &mut digest)?;
        let hash = format!("{:x}", digest.finalize());
        let filename = format!("{hash}.{format}");
        if self.image_hashes.insert(filename.clone()) {
            file.rewind()?;
            self.sink
                .write(&format!("assets/images/{filename}"), &mut file)?;
        }
        Ok(Some((
            size,
            json!({
                "id": id,
                "type": "image",
                "imagePath": filename,
                "imageHash": hash,
                "maintainAspectRatio": ((size[0] / size[1]) / aspect - 1.0).abs() < 0.01,
                "originalAspectRatio": aspect
            }),
        )))
    }
}

fn spool(mut source: Box<dyn Read>, length: u64, limit: u64) -> Result<Option<File>> {
    if length > limit {
        return Ok(None);
    }
    let mut file = tempfile::tempfile()?;
    let copied = match io::copy(&mut source.by_ref().take(length + 1), &mut file) {
        Ok(copied) => copied,
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::UnexpectedEof | io::ErrorKind::InvalidData
            ) =>
        {
            return Ok(None);
        }
        Err(error) => return Err(error.into()),
    };
    if copied != length {
        return Ok(None);
    }
    file.flush()?;
    file.rewind()?;
    Ok(Some(file))
}

fn dimensions(mut file: &File) -> Result<Option<(&'static str, Point)>> {
    file.rewind()?;
    let mut reader = ImageReader::new(BufReader::new(file)).with_guessed_format()?;
    let format = match reader.format() {
        Some(ImageFormat::Png) => "png",
        Some(ImageFormat::Jpeg) => "jpg",
        Some(ImageFormat::Gif) => "gif",
        Some(ImageFormat::Bmp) => "bmp",
        Some(ImageFormat::WebP) => "webp",
        _ => return Ok(None),
    };

    let mut limits = Limits::default();
    limits.max_image_width = Some(16_384);
    limits.max_image_height = Some(16_384);
    limits.max_alloc = Some(128 * 1024 * 1024);
    reader.limits(limits);
    let Ok(decoder) = reader.into_decoder() else {
        return Ok(None);
    };
    if decoder.total_bytes() > 128 * 1024 * 1024 {
        return Ok(None);
    }
    let Ok(image) = DynamicImage::from_decoder(decoder) else {
        return Ok(None);
    };
    Ok(Some((
        format,
        [f64::from(image.width()), f64::from(image.height())],
    )))
}
