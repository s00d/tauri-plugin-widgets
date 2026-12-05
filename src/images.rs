//! Image store (ADR 0008 §3, implementation notes P3): images written once into a folder the
//! widgets read, referenced from layouts by key (`image.asset`).

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Folder name of the store on every platform.
pub const DIR_NAME: &str = "widget-images";
/// Per-image limit when an item names none.
pub use crate::limits::DEFAULT_IMAGE_MAX_BYTES as DEFAULT_MAX_BYTES;
/// Cap on the files of one store folder.
pub use crate::limits::MAX_IMAGE_STORE_BYTES as MAX_TOTAL_BYTES;

/// Downloads a `url` item: `(url, max bytes)` → the body, at most `max` bytes.
pub type Fetch<'a> = dyn Fn(&str, u64) -> Result<Vec<u8>, ImageError> + 'a;

const INDEX: &str = ".index.json";
const TMP_PREFIX: &str = ".tmp-";

/// One `preloadImages` entry: exactly one of `url`, `data`, `svg`.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageItem {
    /// Store key (`[A-Za-z0-9_-][A-Za-z0-9._-]{0,63}`, case-insensitive).
    pub key: String,
    #[serde(default)]
    /// http(s) URL downloaded once.
    pub url: Option<String>,
    /// Base64 or a `data:` URI.
    #[serde(default)]
    pub data: Option<String>,
    /// SVG markup, rasterized to PNG (`rasterize` feature).
    #[serde(default)]
    pub svg: Option<String>,
    /// Largest accepted file (default [`DEFAULT_MAX_BYTES`], never above the cap).
    #[serde(default)]
    pub max_bytes: Option<u64>,
}

/// Why one item was not stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum ImageError {
    /// None or several of `url` / `data` / `svg`, undecodable base64 or SVG.
    InvalidSource,
    /// Not PNG, JPEG, GIF or WebP.
    NotAnImage,
    /// Over the item's `maxBytes`.
    TooLarge,
    /// The download failed.
    FetchFailed,
    /// SVG without the `rasterize` feature, `url` without a network feature.
    Unsupported,
    /// Writing the file failed.
    Io,
}

/// Result of one item: its stored size or its error.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preloaded {
    /// The key as stored (lowercase).
    pub key: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    /// Stored file size.
    pub bytes: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    /// Why the item was not stored.
    pub error: Option<ImageError>,
}

/// The file name of `key`: the key lowercased, or an error when it is not
/// `[A-Za-z0-9_-][A-Za-z0-9._-]{0,63}`, ends with `.` (Windows drops it: `a.` would be `a`)
/// or is a Windows device name ([`crate::group::is_windows_reserved`]: `con`, `nul.png`, …).
pub fn validate_key(key: &str) -> crate::Result<String> {
    let ok = (1..=64).contains(&key.len())
        && !key.starts_with('.')
        && !key.ends_with('.')
        && !crate::group::is_windows_reserved(key)
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'));
    if ok {
        Ok(key.to_ascii_lowercase())
    } else {
        Err(crate::Error::new(format!(
            "invalid image key {key:?}: 1-64 of A-Z a-z 0-9 . _ -, not starting or ending \
             with \".\", no Windows device name (con, nul, com1, …)"
        )))
    }
}

/// MIME type of an image every widget host decodes (PNG, JPEG, GIF, WebP), by magic bytes.
pub fn sniff(b: &[u8]) -> Option<&'static str> {
    if b.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if b.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("image/jpeg")
    } else if b.starts_with(b"GIF87a") || b.starts_with(b"GIF89a") {
        Some("image/gif")
    } else if b.len() >= 12 && &b[..4] == b"RIFF" && &b[8..12] == b"WEBP" {
        Some("image/webp")
    } else {
        None
    }
}

/// Bytes of a base64 string or `data:` URI.
fn decode_data(raw: &str) -> Option<Vec<u8>> {
    use base64::Engine as _;
    let raw = raw.trim();
    let b64 = match raw.strip_prefix("data:") {
        Some(rest) => rest.split_once(',')?.1,
        None => raw,
    };
    base64::engine::general_purpose::STANDARD
        .decode(b64)
        .or_else(|_| base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(b64))
        .ok()
}

/// http(s) GET of at most `max` bytes (ureq; desktop and iOS). Android downloads in Kotlin.
#[cfg(all(feature = "image-prefetch", not(target_os = "android")))]
pub fn http_fetch(url: &str, max: u64) -> Result<Vec<u8>, ImageError> {
    use std::io::Read as _;
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return Err(ImageError::InvalidSource);
    }
    let resp = ureq::get(url)
        .timeout(std::time::Duration::from_secs(10))
        .call()
        .map_err(|e| {
            log::warn!("widgets: image {url}: {e}");
            ImageError::FetchFailed
        })?;
    // A declared non-image (an HTML error page) is not read; untyped / octet-stream bodies
    // are sniffed like `data`. Same rule as the Android plugin's download.
    // Raw header: ureq's `content_type()` answers `text/plain` when there is none.
    let ct = resp
        .header("content-type")
        .unwrap_or("")
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    if !(ct.is_empty() || ct.starts_with("image/") || ct == "application/octet-stream") {
        return Err(ImageError::NotAnImage);
    }
    let mut buf = Vec::new();
    resp.into_reader()
        .take(max + 1)
        .read_to_end(&mut buf)
        .map_err(|_| ImageError::FetchFailed)?;
    if buf.len() as u64 > max {
        return Err(ImageError::TooLarge);
    }
    Ok(buf)
}

/// No network in this build: every `url` item is `unsupported`.
#[cfg(not(all(feature = "image-prefetch", not(target_os = "android"))))]
pub fn http_fetch(_url: &str, _max: u64) -> Result<Vec<u8>, ImageError> {
    Err(ImageError::Unsupported)
}

/// SVG markup → PNG at 3× its intrinsic size (`rasterize` feature).
fn svg_png(svg: &str) -> Result<Vec<u8>, ImageError> {
    #[cfg(feature = "rasterize")]
    {
        crate::rasterize::svg_to_png(svg, 3.0).map_err(|e| {
            log::warn!("widgets: svg image: {e}");
            ImageError::InvalidSource
        })
    }
    #[cfg(not(feature = "rasterize"))]
    {
        let _ = svg;
        Err(ImageError::Unsupported)
    }
}

/// The files of one store folder. Holds no memory state: everything is on disk, so a new
/// `ImageStore` on the same folder (an app restart) continues where the last one stopped.
/// One writer at a time: the plugin serializes its calls; readers open `<dir>/<key>` and
/// only ever see whole files (temp file + rename).
pub struct ImageStore {
    dir: PathBuf,
    cap: u64,
}

impl ImageStore {
    /// A store over `dir` (created on the first write) holding at most `cap` bytes.
    pub fn new(dir: impl Into<PathBuf>, cap: u64) -> Self {
        Self {
            dir: dir.into(),
            cap,
        }
    }

    /// The store folder.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// The bytes stored under `key` (any case); `None` for a missing or invalid key.
    pub fn read(&self, key: &str) -> Option<Vec<u8>> {
        std::fs::read(self.dir.join(validate_key(key).ok()?)).ok()
    }

    /// Store each item under its key, in order. An invalid key rejects the whole call before
    /// anything is written; any other problem is that item's [`ImageError`]. After each
    /// write the oldest other images are deleted until the folder fits the cap. `fetch`
    /// downloads a `url` item (`(url, max bytes)`).
    pub fn preload(&self, items: &[ImageItem], fetch: &Fetch<'_>) -> crate::Result<Vec<Preloaded>> {
        let mut order = self.reconcile()?;
        let keys = items
            .iter()
            .map(|i| validate_key(&i.key))
            .collect::<crate::Result<Vec<_>>>()?;
        let mut out = Vec::with_capacity(items.len());
        for (item, key) in items.iter().zip(keys) {
            let max = item.max_bytes.unwrap_or(DEFAULT_MAX_BYTES).min(self.cap);
            let stored = source_bytes(item, max, fetch).and_then(|bytes| {
                self.write_file(&key, &bytes).map_err(|e| {
                    log::warn!("widgets: image {key}: {e}");
                    ImageError::Io
                })?;
                order.retain(|k| *k != key);
                order.push(key.clone());
                self.evict(&mut order, Some(&key));
                self.write_index(&order).map_err(|_| ImageError::Io)?;
                Ok(bytes.len() as u64)
            });
            let (bytes, error) = match stored {
                Ok(n) => (Some(n), None),
                Err(e) => (None, Some(e)),
            };
            out.push(Preloaded { key, bytes, error });
        }
        Ok(out)
    }

    /// Delete `keys` (all images when `None`); returns how many files went. An invalid key
    /// rejects the call before anything is deleted.
    pub fn clear(&self, keys: Option<&[String]>) -> crate::Result<usize> {
        let mut order = self.reconcile()?;
        let keys = match keys {
            None => order.clone(),
            Some(ks) => ks
                .iter()
                .map(|k| validate_key(k))
                .collect::<crate::Result<Vec<_>>>()?,
        };
        let mut removed = 0;
        for k in keys {
            if std::fs::remove_file(self.dir.join(&k)).is_ok() {
                removed += 1;
            }
            order.retain(|o| *o != k);
        }
        if removed > 0 {
            self.write_index(&order)?;
        }
        Ok(removed)
    }

    /// Start of every call: drop temp files of an interrupted write, rebuild the write order
    /// (files missing from the index are the oldest, by name), fit the cap.
    fn reconcile(&self) -> crate::Result<Vec<String>> {
        let mut files = Vec::new();
        for e in std::fs::read_dir(&self.dir).into_iter().flatten().flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if name.starts_with(TMP_PREFIX) {
                let _ = std::fs::remove_file(e.path());
            } else if !name.starts_with('.') && e.path().is_file() {
                files.push(name);
            }
        }
        files.sort();
        let indexed: Vec<String> = std::fs::read_to_string(self.dir.join(INDEX))
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        let mut order: Vec<String> = files
            .iter()
            .filter(|f| !indexed.contains(f))
            .cloned()
            .collect();
        order.extend(indexed.iter().filter(|k| files.contains(k)).cloned());
        self.evict(&mut order, None);
        if order != indexed {
            self.write_index(&order)?;
        }
        Ok(order)
    }

    /// Delete the oldest images other than `keep` while the folder is over the cap.
    fn evict(&self, order: &mut Vec<String>, keep: Option<&str>) {
        let size = |k: &str| {
            std::fs::metadata(self.dir.join(k))
                .map(|m| m.len())
                .unwrap_or(0)
        };
        let mut total: u64 = order.iter().map(|k| size(k)).sum();
        while total > self.cap {
            let Some(pos) = order.iter().position(|k| Some(k.as_str()) != keep) else {
                break;
            };
            let k = order.remove(pos);
            total -= size(&k);
            let _ = std::fs::remove_file(self.dir.join(&k));
        }
    }

    fn write_index(&self, order: &[String]) -> crate::Result<()> {
        self.write_file(INDEX, &serde_json::to_vec(order)?)?;
        Ok(())
    }

    /// Temp file in the folder + rename (ADR 0011 I4).
    fn write_file(&self, name: &str, bytes: &[u8]) -> std::io::Result<()> {
        std::fs::create_dir_all(&self.dir)?;
        let tmp = self.dir.join(format!("{TMP_PREFIX}{name}"));
        std::fs::write(&tmp, bytes)?;
        std::fs::rename(&tmp, self.dir.join(name)).inspect_err(|_| {
            let _ = std::fs::remove_file(&tmp);
        })
    }
}

/// The item's bytes, decoded, rasterized or fetched, then checked against `max` and for an
/// image format.
fn source_bytes(item: &ImageItem, max: u64, fetch: &Fetch<'_>) -> Result<Vec<u8>, ImageError> {
    let bytes = match (&item.url, &item.data, &item.svg) {
        (Some(url), None, None) => fetch(url.trim(), max)?,
        (None, Some(data), None) => decode_data(data).ok_or(ImageError::InvalidSource)?,
        (None, None, Some(svg)) => svg_png(svg)?,
        _ => return Err(ImageError::InvalidSource),
    };
    if bytes.len() as u64 > max {
        return Err(ImageError::TooLarge);
    }
    sniff(&bytes).ok_or(ImageError::NotAnImage)?;
    Ok(bytes)
}

/// Widgets Board: an image whose `asset` names a stored image gets its bytes as `data`
/// (a `data:` URI), because the provider reads only the card (read order bundled → store →
/// data → url; the Board has no bundle).
pub fn inline_store_images(config: &mut crate::models::WidgetConfig, store: &ImageStore) {
    use crate::models::WidgetElement;
    use base64::Engine as _;
    fn walk(el: &mut WidgetElement, store: &ImageStore) {
        if let WidgetElement::Image(img) = el {
            let stored = img.asset.as_deref().and_then(|k| store.read(k));
            if let Some((bytes, mime)) = stored.and_then(|b| sniff(&b).map(|m| (b, m))) {
                let b64 = base64::engine::general_purpose::STANDARD.encode(&bytes);
                img.data = Some(format!("data:{mime};base64,{b64}"));
            }
        }
        for c in el.children_mut() {
            walk(c, store);
        }
    }
    for el in config.layouts_mut() {
        walk(el, store);
    }
}
