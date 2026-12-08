//! Model test of the image store (ADR 0008 §3, implementation notes P3).
//!
//! `images_follow_the_model`: random sequences of preloads (data in every accepted format,
//! data URIs, bad base64, non-images, fetched urls through a fake network, failures,
//! missing / double sources, per-item `maxBytes`, keys in either case), clears (some keys /
//! all), invalid keys, restarts (a new `ImageStore` on the same folder) and crashes (a temp
//! file left behind, a file renamed in without its index entry) against a reference model
//! of the files and their write order. After every step: the call's result (per item: bytes
//! or error kind; whole call: rejected or not), the files on disk and their bytes, `read`,
//! the index order, total ≤ cap and no temp file.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use base64::Engine as _;
use proptest::prelude::*;
use proptest::test_runner::{Config, TestError, TestRunner};
use tauri_plugin_widgets::images::{ImageError, ImageItem, ImageStore, Preloaded};

fn cases(default: u32) -> u32 {
    std::env::var("PROPTEST_CASES")
        .ok()
        .and_then(|c| c.parse().ok())
        .unwrap_or(default)
}

/// Small enough that three or four images overflow it.
const CAP: u64 = 600;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Fmt {
    Png,
    Jpeg,
    Gif,
    Webp,
}

fn magic(f: Fmt) -> Vec<u8> {
    match f {
        Fmt::Png => b"\x89PNG\r\n\x1a\n".to_vec(),
        Fmt::Jpeg => vec![0xFF, 0xD8, 0xFF, 0xE0],
        Fmt::Gif => b"GIF89a".to_vec(),
        Fmt::Webp => b"RIFF\0\0\0\0WEBP".to_vec(),
    }
}

/// An image of format `f` with `len` filler bytes after its magic (`seed` varies them).
fn image(f: Fmt, len: u16, seed: u8) -> Vec<u8> {
    let mut b = magic(f);
    b.extend((0..len).map(|i| (i as u8).wrapping_mul(31).wrapping_add(seed)));
    b
}

#[derive(Clone, Debug)]
enum Key {
    /// `img{n}`, upper-cased when `.1` (the same image: keys fold case).
    Valid(u8, bool),
    /// Index into [`BAD_KEYS`].
    Bad(usize),
}

const BAD_KEYS: [&str; 12] = [
    "",
    ".hidden",
    "..",
    "a/b",
    "sp ace",
    "x123456789x123456789x123456789x123456789x123456789x123456789xxxxx",
    // Windows device names (any extension) and a trailing dot Windows drops.
    "con",
    "NUL.png",
    "aux",
    "com1",
    "LPT9.x",
    "img0.",
];

impl Key {
    fn text(&self) -> String {
        match self {
            Key::Valid(n, upper) if *upper => format!("IMG{n}"),
            Key::Valid(n, _) => format!("img{n}"),
            Key::Bad(i) => BAD_KEYS[*i].to_string(),
        }
    }
    fn folded(&self) -> Option<String> {
        match self {
            Key::Valid(n, _) => Some(format!("img{n}")),
            Key::Bad(_) => None,
        }
    }
}

#[derive(Clone, Debug)]
enum Src {
    /// base64 bytes (`uri`: as a `data:` URI).
    Data {
        fmt: Fmt,
        len: u16,
        seed: u8,
        uri: bool,
    },
    DataNotImage(u16),
    BadBase64,
    /// A url the fake network answers with these bytes.
    Url {
        fmt: Fmt,
        len: u16,
        seed: u8,
    },
    UrlNotImage(u16),
    UrlFails,
    /// No source at all.
    Nothing,
    /// `data` and `url` together.
    Both,
}

#[derive(Clone, Debug)]
struct Item {
    key: Key,
    src: Src,
    /// `maxBytes`: none, 0, 120, over the cap.
    max: Option<u64>,
}

#[derive(Clone, Debug)]
enum Action {
    Preload(Vec<Item>),
    /// `keys: None` clears everything.
    Clear(Option<Vec<Key>>),
    Restart,
    /// A write interrupted before its rename: a temp file stays.
    CrashBeforeRename,
    /// A write interrupted after its rename, before the index: the file is there, unindexed.
    CrashAfterRename {
        n: u8,
        len: u16,
    },
}

fn fmt() -> impl Strategy<Value = Fmt> {
    prop_oneof![
        Just(Fmt::Png),
        Just(Fmt::Jpeg),
        Just(Fmt::Gif),
        Just(Fmt::Webp)
    ]
}

fn key() -> impl Strategy<Value = Key> {
    prop_oneof![
        8 => (0u8..5, any::<bool>()).prop_map(|(n, u)| Key::Valid(n, u)),
        1 => (0..BAD_KEYS.len()).prop_map(Key::Bad),
    ]
}

fn src() -> impl Strategy<Value = Src> {
    prop_oneof![
        6 => (fmt(), 0u16..260, any::<u8>(), any::<bool>())
            .prop_map(|(fmt, len, seed, uri)| Src::Data { fmt, len, seed, uri }),
        1 => (0u16..50).prop_map(Src::DataNotImage),
        1 => Just(Src::BadBase64),
        3 => (fmt(), 0u16..260, any::<u8>()).prop_map(|(fmt, len, seed)| Src::Url { fmt, len, seed }),
        1 => (0u16..50).prop_map(Src::UrlNotImage),
        1 => Just(Src::UrlFails),
        1 => Just(Src::Nothing),
        1 => Just(Src::Both),
    ]
}

fn item() -> impl Strategy<Value = Item> {
    (
        key(),
        src(),
        prop_oneof![4 => Just(None), 1 => Just(Some(0)), 1 => Just(Some(120)), 1 => Just(Some(CAP * 4))],
    )
        .prop_map(|(key, src, max)| Item { key, src, max })
}

fn action() -> impl Strategy<Value = Action> {
    prop_oneof![
        6 => prop::collection::vec(item(), 0..4).prop_map(Action::Preload),
        2 => prop::option::of(prop::collection::vec(key(), 0..3)).prop_map(Action::Clear),
        1 => Just(Action::Restart),
        1 => Just(Action::CrashBeforeRename),
        1 => (0u8..5, 0u16..260).prop_map(|(n, len)| Action::CrashAfterRename { n, len }),
    ]
}

fn url_bytes(src: &Src) -> Option<Result<Vec<u8>, ImageError>> {
    match src {
        Src::Url { fmt, len, seed } => Some(Ok(image(*fmt, *len, *seed))),
        Src::UrlNotImage(len) => Some(Ok(vec![b'<'; *len as usize])),
        Src::UrlFails => Some(Err(ImageError::FetchFailed)),
        _ => None,
    }
}

fn url_of(i: usize) -> String {
    format!("https://fake.test/{i}")
}

/// The request: `ImageItem`s plus what the fake network answers per url.
/// What the fake network answers per url.
type Net = BTreeMap<String, Result<Vec<u8>, ImageError>>;

fn request(items: &[Item]) -> (Vec<ImageItem>, Net) {
    let b64 = |b: &[u8]| base64::engine::general_purpose::STANDARD.encode(b);
    let mut net = BTreeMap::new();
    let out = items
        .iter()
        .enumerate()
        .map(|(i, it)| {
            let mut req = ImageItem {
                key: it.key.text(),
                max_bytes: it.max,
                ..Default::default()
            };
            match &it.src {
                Src::Data {
                    fmt,
                    len,
                    seed,
                    uri,
                } => {
                    let enc = b64(&image(*fmt, *len, *seed));
                    req.data = Some(if *uri {
                        format!("data:image/png;base64,{enc}")
                    } else {
                        enc
                    });
                }
                Src::DataNotImage(len) => req.data = Some(b64(&vec![b'<'; *len as usize])),
                Src::BadBase64 => req.data = Some("%%% not base64 %%%".into()),
                Src::Url { .. } | Src::UrlNotImage(_) | Src::UrlFails => {
                    req.url = Some(url_of(i));
                    net.insert(url_of(i), url_bytes(&it.src).unwrap());
                }
                Src::Nothing => {}
                Src::Both => {
                    req.data = Some(b64(&image(Fmt::Png, 1, 0)));
                    req.url = Some(url_of(i));
                }
            }
            req
        })
        .collect();
    (out, net)
}

#[derive(Default, Debug)]
struct Model {
    files: BTreeMap<String, Vec<u8>>,
    /// Oldest → newest write.
    order: Vec<String>,
    /// Files renamed in without an index entry.
    unindexed: BTreeSet<String>,
}

impl Model {
    fn total(&self) -> u64 {
        self.files.values().map(|b| b.len() as u64).sum()
    }

    fn evict(&mut self, keep: Option<&str>) {
        while self.total() > CAP {
            let Some(pos) = self.order.iter().position(|k| Some(k.as_str()) != keep) else {
                break;
            };
            let k = self.order.remove(pos);
            self.files.remove(&k);
        }
    }

    /// Every call starts here: unindexed files count as oldest (by name), then the cap.
    fn reconcile(&mut self) {
        let mut front: Vec<String> = std::mem::take(&mut self.unindexed).into_iter().collect();
        self.order.retain(|k| !front.contains(k));
        front.append(&mut self.order);
        self.order = front;
        self.evict(None);
    }

    fn preload(&mut self, items: &[Item]) -> Result<Vec<Preloaded>, ()> {
        self.reconcile();
        if items.iter().any(|i| i.key.folded().is_none()) {
            return Err(());
        }
        let mut out = Vec::new();
        for it in items {
            let key = it.key.folded().unwrap();
            let max = it
                .max
                .unwrap_or(tauri_plugin_widgets::images::DEFAULT_MAX_BYTES)
                .min(CAP);
            let bytes = match &it.src {
                Src::Data { fmt, len, seed, .. } => Ok(image(*fmt, *len, *seed)),
                Src::DataNotImage(len) => Ok(vec![b'<'; *len as usize]),
                Src::BadBase64 | Src::Nothing | Src::Both => Err(ImageError::InvalidSource),
                other => url_bytes(other).unwrap(),
            };
            let res = bytes.and_then(|b| {
                if b.len() as u64 > max {
                    Err(ImageError::TooLarge)
                } else if b.first() == Some(&b'<') || b.is_empty() {
                    Err(ImageError::NotAnImage)
                } else {
                    Ok(b)
                }
            });
            out.push(match res {
                Ok(b) => {
                    let n = b.len() as u64;
                    self.files.insert(key.clone(), b);
                    self.order.retain(|k| *k != key);
                    self.order.push(key.clone());
                    self.evict(Some(&key));
                    Preloaded {
                        key: key.clone(),
                        bytes: Some(n),
                        error: None,
                    }
                }
                Err(e) => Preloaded {
                    key: key.clone(),
                    bytes: None,
                    error: Some(e),
                },
            });
        }
        Ok(out)
    }

    fn clear(&mut self, keys: &Option<Vec<Key>>) -> Result<usize, ()> {
        self.reconcile();
        let keys: Vec<String> = match keys {
            None => self.order.clone(),
            Some(ks) => {
                if ks.iter().any(|k| k.folded().is_none()) {
                    return Err(());
                }
                ks.iter().filter_map(Key::folded).collect()
            }
        };
        let mut n = 0;
        for k in keys {
            if self.files.remove(&k).is_some() {
                self.order.retain(|o| *o != k);
                n += 1;
            }
        }
        Ok(n)
    }
}

fn disk_files(dir: &Path) -> (BTreeMap<String, Vec<u8>>, Vec<String>) {
    let mut files = BTreeMap::new();
    let mut dot = Vec::new();
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            dot.push(name);
        } else {
            files.insert(name, std::fs::read(e.path()).unwrap());
        }
    }
    (files, dot)
}

fn index(dir: &Path) -> Vec<String> {
    std::fs::read_to_string(dir.join(".index.json"))
        .map(|s| serde_json::from_str(&s).unwrap())
        .unwrap_or_default()
}

fn run_case(steps: &[Action]) -> Result<(), String> {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("widget-images");
    let mut store = ImageStore::new(&dir, CAP);
    let mut m = Model::default();
    // A crash's debris stays until the next preload / clear cleans it up.
    let mut debris = false;
    for (i, a) in steps.iter().enumerate() {
        let what = format!("step {i} {a:?}");
        match a {
            Action::Preload(items) => {
                let (req, net) = request(items);
                let fetch = |url: &str, _max: u64| net.get(url).cloned().unwrap();
                let got = store.preload(&req, &fetch).map_err(|_| ());
                debris = false;
                let want = m.preload(items);
                if got != want {
                    return Err(format!("{what}: got {got:?}, model {want:?}"));
                }
            }
            Action::Clear(keys) => {
                let ks: Option<Vec<String>> =
                    keys.as_ref().map(|k| k.iter().map(Key::text).collect());
                let got = store.clear(ks.as_deref()).map_err(|_| ());
                debris = false;
                let want = m.clear(keys);
                if got != want {
                    return Err(format!("{what}: got {got:?}, model {want:?}"));
                }
            }
            Action::Restart => store = ImageStore::new(&dir, CAP),
            Action::CrashBeforeRename => {
                std::fs::create_dir_all(&dir).unwrap();
                std::fs::write(dir.join(format!(".tmp-crash{i}")), b"half").unwrap();
                debris = true;
            }
            Action::CrashAfterRename { n, len } => {
                std::fs::create_dir_all(&dir).unwrap();
                let key = format!("img{n}");
                let bytes = image(Fmt::Png, *len, *n);
                std::fs::write(dir.join(&key), &bytes).unwrap();
                if !m.order.contains(&key) {
                    m.unindexed.insert(key.clone());
                }
                m.files.insert(key, bytes);
                debris = true;
            }
        }
        let (files, dot) = disk_files(&dir);
        if files != m.files {
            return Err(format!(
                "{what}: files {:?}, model {:?}",
                files.keys().collect::<Vec<_>>(),
                m.files.keys().collect::<Vec<_>>()
            ));
        }
        for n in 0..5 {
            let k = format!("img{n}");
            if store.read(&k) != m.files.get(&k).cloned()
                || store.read(&k.to_uppercase()) != m.files.get(&k).cloned()
            {
                return Err(format!("{what}: read {k} differs"));
            }
        }
        if store.read("../widget-images/img0").is_some() || store.read(".index.json").is_some() {
            return Err(format!("{what}: read outside the keys"));
        }
        if debris {
            continue;
        }
        if dot.iter().any(|d| d != ".index.json") {
            return Err(format!("{what}: leftover {dot:?}"));
        }
        if m.total() > CAP {
            return Err(format!("{what}: total {} over the cap", m.total()));
        }
        if index(&dir) != m.order {
            return Err(format!(
                "{what}: index {:?}, model {:?}",
                index(&dir),
                m.order
            ));
        }
    }
    Ok(())
}

/// Given an empty store folder with a small cap and a fake network,
/// When random preloads, clears, restarts and crashes run,
/// Then every result, the files and their bytes, `read`, the write order index, the cap and
/// the absence of temp files follow the model: invalid keys reject the whole call, each item
/// stores its bytes or fails with its own kind, the oldest other images are evicted to fit,
/// unindexed files count as oldest, case-folded keys name one image.
#[test]
fn images_follow_the_model() {
    let mut runner = TestRunner::new(Config {
        cases: cases(256),
        failure_persistence: None,
        ..Config::default()
    });
    let result = runner.run(&prop::collection::vec(action(), 1..24), |steps| {
        run_case(&steps).map_err(proptest::test_runner::TestCaseError::fail)
    });
    match result {
        Ok(()) => {}
        Err(TestError::Fail(why, steps)) => panic!("{why}\nminimal scenario:\n{steps:#?}"),
        Err(e) => panic!("{e}"),
    }
}
