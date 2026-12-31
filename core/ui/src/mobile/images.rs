use super::*;
use image::{
    ExtendedColorType, ImageEncoder, RgbaImage,
    codecs::png::{CompressionType, FilterType, PngEncoder},
    imageops::{FilterType as Scale, resize},
};

pub(super) fn download(name: &str, bytes: &[u8]) -> Outcome {
    if bytes.len() > 4 * 1024 * 1024 {
        return Err(Failure::Invalid);
    }
    Ok(Response::Json(
        json!({"status":"applied","message":t!("mobile.applied"),"download":{"name":name,"data":mobile::encode(bytes)}}),
    ))
}
pub(super) fn frames(images: Vec<RgbaImage>, ms: u32) -> Outcome {
    if images.is_empty() || images.len() > 32 {
        return Err(Failure::Invalid);
    }
    let budget = 5500 * 1024 / images.len();
    let mut encoded = Vec::with_capacity(images.len());
    for mut img in images {
        if img.width() == 0 || img.height() == 0 {
            return Err(Failure::Invalid);
        }
        loop {
            let mut bytes = Vec::new();
            PngEncoder::new_with_quality(&mut bytes, CompressionType::Fast, FilterType::NoFilter)
                .write_image(
                    img.as_raw(),
                    img.width(),
                    img.height(),
                    ExtendedColorType::Rgba8,
                )
                .map_err(|_| Failure::Unavailable)?;
            if bytes.len() <= budget {
                encoded.push(mobile::encode(&bytes));

                break;
            }
            img = resize(
                &img,
                (img.width() / 2).max(1),
                (img.height() / 2).max(1),
                Scale::Triangle,
            );
        }
    }
    Ok(Response::Json(json!({"frames":encoded,"ms":ms})))
}
