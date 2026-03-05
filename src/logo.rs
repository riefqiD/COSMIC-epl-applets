use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

use cosmic::widget::image::Handle;
use image::{DynamicImage, imageops::FilterType};
use thiserror::Error;

pub type LogoHandle = Handle;

const LOGO_DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(10);
const DEFAULT_LOGO_SIZE: u32 = 64;

#[derive(Debug, Error, Clone)]
pub enum LogoError {
    #[error("logo network error: {0}")]
    Network(String),
    #[error("invalid image format")]
    InvalidImage,
    #[error("svg render failed")]
    SvgRender,
}

#[derive(Debug, Clone)]
struct CachedLogo {
    handle: LogoHandle,
    expires_at: Instant,
}

#[derive(Default)]
pub struct LogoCache {
    entries: HashMap<String, CachedLogo>,
    ttl: Duration,
}

impl LogoCache {
    pub fn new(ttl: Duration) -> Self {
        Self {
            entries: HashMap::new(),
            ttl,
        }
    }

    pub fn get_logo_cached(&self, url: &str) -> Option<LogoHandle> {
        self.entries
            .get(url)
            .filter(|entry| entry.expires_at > Instant::now())
            .map(|entry| entry.handle.clone())
    }

    pub fn insert_logo(&mut self, url: String, handle: LogoHandle) {
        self.entries.insert(
            url,
            CachedLogo {
                handle,
                expires_at: Instant::now() + self.ttl,
            },
        );
    }

    pub fn prune_expired(&mut self) {
        let now = Instant::now();
        self.entries.retain(|_, entry| entry.expires_at > now);
    }
}

pub async fn fetch_logo(url: String) -> Result<LogoHandle, LogoError> {
    let client = reqwest::Client::builder()
        .timeout(LOGO_DOWNLOAD_TIMEOUT)
        .build()
        .map_err(|e| LogoError::Network(e.to_string()))?;

    let response = client
        .get(&url)
        .send()
        .await
        .map_err(|e| LogoError::Network(e.to_string()))?;

    if !response.status().is_success() {
        return Err(LogoError::Network(format!(
            "status {}",
            response.status().as_u16()
        )));
    }

    let bytes = response
        .bytes()
        .await
        .map_err(|e| LogoError::Network(e.to_string()))?;

    decode_logo_from_bytes(&bytes, &url, DEFAULT_LOGO_SIZE)
}

fn decode_logo_from_bytes(
    bytes: &[u8],
    url_hint: &str,
    target_size: u32,
) -> Result<LogoHandle, LogoError> {
    let is_svg = looks_like_svg(bytes) || url_hint.ends_with(".svg");
    if is_svg {
        return decode_svg(bytes, target_size);
    }

    let image = image::load_from_memory(bytes).map_err(|_| LogoError::InvalidImage)?;
    Ok(dynamic_to_handle(image, target_size))
}

fn decode_svg(bytes: &[u8], target_size: u32) -> Result<LogoHandle, LogoError> {
    let opts = usvg::Options::default();
    let tree = usvg::Tree::from_data(bytes, &opts).map_err(|_| LogoError::SvgRender)?;

    let width = tree.size().width().max(1.0);
    let height = tree.size().height().max(1.0);

    let mut pixmap =
        tiny_skia::Pixmap::new(target_size, target_size).ok_or(LogoError::SvgRender)?;

    let scale = (target_size as f32 / width).min(target_size as f32 / height);
    let tx = (target_size as f32 - width * scale) / 2.0;
    let ty = (target_size as f32 - height * scale) / 2.0;

    let transform = tiny_skia::Transform::from_scale(scale, scale).post_translate(tx, ty);
    resvg::render(&tree, transform, &mut pixmap.as_mut());

    Ok(LogoHandle::from_rgba(
        pixmap.width(),
        pixmap.height(),
        pixmap.data().to_vec(),
    ))
}

fn dynamic_to_handle(image: DynamicImage, target_size: u32) -> LogoHandle {
    let rgba = image
        .resize(target_size, target_size, FilterType::Lanczos3)
        .to_rgba8();
    LogoHandle::from_rgba(rgba.width(), rgba.height(), rgba.into_raw())
}

fn looks_like_svg(bytes: &[u8]) -> bool {
    let sniff = String::from_utf8_lossy(bytes);
    let header = sniff.trim_start();
    header.starts_with("<svg") || header.starts_with("<?xml") && header.contains("<svg")
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::ImageFormat;
    use std::io::Cursor;

    #[test]
    fn png_decode_works() {
        let img = image::RgbaImage::from_pixel(4, 4, image::Rgba([255, 0, 0, 255]));
        let mut bytes = Vec::new();
        DynamicImage::ImageRgba8(img)
            .write_to(&mut Cursor::new(&mut bytes), ImageFormat::Png)
            .expect("png encoded");

        let decoded = decode_logo_from_bytes(&bytes, "https://example.com/logo.png", 32);
        assert!(decoded.is_ok());
    }

    #[test]
    fn svg_decode_works() {
        let svg = br#"<svg xmlns='http://www.w3.org/2000/svg' width='32' height='32'><rect width='32' height='32' fill='blue'/></svg>"#;
        let decoded = decode_logo_from_bytes(svg, "https://example.com/logo.svg", 32);
        assert!(decoded.is_ok());
    }

    #[test]
    fn invalid_data_fails() {
        let bad = b"not-an-image";
        let decoded = decode_logo_from_bytes(bad, "https://example.com/logo.png", 32);
        assert!(decoded.is_err());
    }
}
