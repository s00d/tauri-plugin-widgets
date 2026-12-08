//! Widget secrets (ADR 0008 §4): values the app stores once (`setWidgetSecret`) and the
//! widget's `source` fetch sends in a header (`{{secret.<name>}}`). Write-only from
//! JavaScript; never in the widget store, receipts, trace, events, logs or error texts.
//!
//! - [`validate_name`](crate::secrets::validate_name) / [`validate_value`](crate::secrets::validate_value): the limits, checked before any storage call
//!   on every platform.
//! - [`fill_source_request`](crate::secrets::fill_source_request): the one fill rule (also in Swift `TauriSecrets.request` and
//!   Kotlin `Secrets.request`, shared corpus `tests/fixtures/validate/secret-*.json`).
//! - `SecretStore` (desktop): where the host keeps them — Keychain on macOS, DPAPI on
//!   Windows, a 0600 file on Linux. iOS and Android store them natively.

use serde_json::Value;

use crate::resolve::{interpolate, source_request, ResolveContext, SourceRequest};

/// Longest secret name.
pub use crate::limits::MAX_SECRET_NAME_LEN as MAX_NAME_LEN;
/// Largest secret value in UTF-8 bytes.
pub use crate::limits::MAX_SECRET_VALUE_BYTES as MAX_VALUE_BYTES;
/// Opening of a secret reference in a header template.
pub const TOKEN_OPEN: &str = "{{secret.";
/// Where the Apple and Android hosts keep `plugins.widgets.secretHosts` for the extension /
/// worker that fetches (a JSON array): the Keychain account beside the group's secrets, the
/// key in the Android secrets prefs. Not a valid secret name, so no `setWidgetSecret` can
/// write it.
pub const HOSTS_ITEM: &str = ".secretHosts";

/// A secret name: `[A-Za-z0-9_]{1,64}`. The error never repeats the name (a value pasted
/// into the wrong argument must not come back in an error text).
pub fn validate_name(name: &str) -> crate::Result<&str> {
    let ok = !name.is_empty()
        && name.len() <= MAX_NAME_LEN
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
    if ok {
        Ok(name)
    } else {
        Err(crate::Error::new(
            "invalid-secret-name: a secret name is 1-64 of A-Z a-z 0-9 _",
        ))
    }
}

/// A secret value: 1..=4096 UTF-8 bytes without control characters (below 0x20, or 0x7F):
/// it goes into an HTTP header, where CR / LF would start another one, and NUL ends a C
/// string on the native bridges.
pub fn validate_value(value: &str) -> crate::Result<&str> {
    if value.is_empty() || value.len() > MAX_VALUE_BYTES || value.chars().any(is_control) {
        return Err(crate::Error::new(
            "invalid-secret-value: a secret value is 1-4096 bytes without control characters",
        ));
    }
    Ok(value)
}

/// Below 0x20, or 0x7F: never in a header name or value the fetchers send.
fn is_control(c: char) -> bool {
    c < ' ' || c == '\u{7f}'
}

/// The host of a source url as every port reads it (Swift `TauriSecrets.sourceHost`,
/// Kotlin `Secrets.sourceHost`): the authority after `://` up to `/ ? #`, without the
/// port, lowercased; `None` with a backslash anywhere in the url, user info (`@`) or any
/// character but ASCII letters, digits, `.` and `-` in the host (so no two parsers can read
/// two hosts out of it: one stops at `listed\`, another takes `listed\@` for user info).
pub fn source_host(url: &str) -> Option<String> {
    if url.contains('\\') {
        return None;
    }
    let (_, rest) = url.split_once("://")?;
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    if authority.contains('@') {
        return None;
    }
    let host = authority.split(':').next().unwrap_or_default();
    let ok = !host.is_empty()
        && host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-');
    ok.then(|| host.to_ascii_lowercase())
}

/// Whether `hosts` (`plugins.widgets.secretHosts`) lists `host`: an exact name, or
/// `*.domain` for any subdomain of it (not the domain itself). Case-insensitive.
pub fn host_listed(host: &str, hosts: &[String]) -> bool {
    hosts.iter().any(|raw| {
        let e = raw.trim().to_ascii_lowercase();
        match e.strip_prefix('*') {
            Some(suffix) if suffix.starts_with('.') => {
                suffix.len() > 1 && host.len() > suffix.len() && host.ends_with(suffix)
            }
            _ => !e.is_empty() && host == e,
        }
    })
}

/// What [`fill_source_request`] built.
#[derive(Clone, PartialEq)]
pub enum Filled {
    /// Send this. `with_secret`: a header carries a secret (follow no redirects).
    Request {
        /// The request with secrets in its header values. Never log it.
        request: SourceRequest,
        /// Whether a header value carries a secret.
        with_secret: bool,
    },
    /// No valid `source`, a refused host, or a secret reference outside the headers.
    NoRequest,
    /// A referenced secret is not stored: no request, the cache stays.
    SecretMissing,
    /// A header names a secret but the source host is not in `plugins.widgets.secretHosts`:
    /// no request, no secret read, the cache stays.
    SecretHostNotAllowed,
}

/// Error kind of [`Filled::SecretHostNotAllowed`] (fetch error, receipt, desktop refresh).
pub const SECRET_HOST_NOT_ALLOWED: &str = "secret-host-not-allowed";

impl std::fmt::Debug for Filled {
    /// Without header values: they may hold secrets.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Filled::Request {
                request,
                with_secret,
            } => f
                .debug_struct("Request")
                .field("url", &request.url)
                .field("method", &request.method)
                .field("headers", &request.headers.len())
                .field("with_secret", with_secret)
                .finish(),
            Filled::NoRequest => f.write_str("NoRequest"),
            Filled::SecretMissing => f.write_str("SecretMissing"),
            Filled::SecretHostNotAllowed => f.write_str("SecretHostNotAllowed"),
        }
    }
}

/// The `source` request with secrets filled in:
/// 1. the raw `source.url` or `source.body` names a secret → [`Filled::NoRequest`];
/// 2. else [`source_request`], but each header value is split at its literal
///    `{{secret.NAME}}` tokens: the pieces between them are interpolated as before, the
///    tokens become the stored values — so a value interpolated into a header (e.g. an
///    `{{instance}}` that reads `{{secret.x}}`) is never taken for a reference, and a
///    secret value is never interpolated;
/// 3. at the first token, the url's [`source_host`] must be listed in `hosts` (the app's
///    `plugins.widgets.secretHosts`, see [`host_listed`]), else
///    [`Filled::SecretHostNotAllowed`] before any lookup — an empty list sends no secret;
/// 4. a referenced name that fails [`validate_name`] (never looked up), or a secret
///    `lookup` does not know → [`Filled::SecretMissing`];
/// 5. a filled header name or value with a control character → [`Filled::NoRequest`].
pub fn fill_source_request(
    config: &Value,
    ctx: &ResolveContext<'_>,
    hosts: &[String],
    mut lookup: impl FnMut(&str) -> Option<String>,
) -> Filled {
    let Some(src) = config.get("source") else {
        return Filled::NoRequest;
    };
    let names_secret = |k: &str| {
        src.get(k)
            .and_then(Value::as_str)
            .is_some_and(|s| s.contains(TOKEN_OPEN))
    };
    if names_secret("url") || names_secret("body") {
        return Filled::NoRequest;
    }
    let Some(mut request) = source_request(config, ctx) else {
        return Filled::NoRequest;
    };
    let mut with_secret = false;
    let mut headers = Vec::new();
    let raw = src.get("headers").and_then(Value::as_object);
    for (k, v) in raw.into_iter().flatten() {
        let Some(template) = v.as_str() else { continue };
        let mut out = String::new();
        let mut rest = template;
        while let Some(i) = rest.find(TOKEN_OPEN) {
            let after = &rest[i + TOKEN_OPEN.len()..];
            let Some(j) = after.find("}}") else { break };
            out.push_str(&interpolate(config, ctx, &rest[..i]));
            if !with_secret && !source_host(&request.url).is_some_and(|h| host_listed(&h, hosts)) {
                return Filled::SecretHostNotAllowed;
            }
            let name = after[..j].trim();
            match validate_name(name).ok().and_then(|_| lookup(name)) {
                Some(value) => out.push_str(&value),
                None => return Filled::SecretMissing,
            }
            with_secret = true;
            rest = &after[j + 2..];
        }
        out.push_str(&interpolate(config, ctx, rest));
        headers.push((k.clone(), out));
    }
    if headers
        .iter()
        .any(|(k, v)| k.chars().chain(v.chars()).any(is_control))
    {
        return Filled::NoRequest;
    }
    request.headers = headers;
    Filled::Request {
        request,
        with_secret,
    }
}

/// Whether a `source.headers` value of `config` names secret `name` (`{{secret.NAME}}`,
/// spaces inside the braces ignored): the placements a set / delete of it fetches again.
pub fn names_secret(config: &Value, name: &str) -> bool {
    let Some(headers) = config.pointer("/source/headers").and_then(Value::as_object) else {
        return false;
    };
    headers.values().filter_map(Value::as_str).any(|mut rest| {
        while let Some(i) = rest.find(TOKEN_OPEN) {
            let after = &rest[i + TOKEN_OPEN.len()..];
            let Some(j) = after.find("}}") else { break };
            if after[..j].trim() == name {
                return true;
            }
            rest = &after[j + 2..];
        }
        false
    })
}

#[cfg(desktop)]
pub(crate) use store::SecretStore;

#[cfg(desktop)]
mod store {
    use std::collections::BTreeMap;
    use std::path::PathBuf;
    use std::sync::Mutex;

    type Map = BTreeMap<String, BTreeMap<String, String>>;

    /// The host's secrets. One instance per plugin (`Widget`); every call holds its lock,
    /// so a read-modify-write of the file never interleaves with another.
    pub(crate) struct SecretStore {
        backend: Backend,
        lock: Mutex<()>,
    }

    enum Backend {
        /// `{"<group>": {"<name>": value}}`, written as temp file (mode 0600) + rename.
        File { path: PathBuf, codec: Codec },
        /// macOS: the Keychain, through the Swift bridge.
        #[cfg(target_os = "macos")]
        Keychain,
        /// No place to keep them (no app data dir).
        #[cfg(not(target_os = "macos"))]
        None,
    }

    #[derive(Clone, Copy)]
    enum Codec {
        /// Linux (documented as not encrypted at rest), the macOS test stand-in.
        #[cfg(not(windows))]
        Plain,
        /// Windows: DPAPI, current user.
        #[cfg(windows)]
        Dpapi,
    }

    impl SecretStore {
        /// macOS: `file` (tests) or the Keychain. Windows: DPAPI file in `app_data`.
        /// Linux: 0600 file in `app_data`.
        pub(crate) fn new(app_data: Option<PathBuf>, file: Option<PathBuf>) -> Self {
            #[cfg(target_os = "macos")]
            let backend = match file {
                Some(path) => Backend::File {
                    path,
                    codec: Codec::Plain,
                },
                None => Backend::Keychain,
            };
            #[cfg(windows)]
            let backend = {
                let _ = file;
                match app_data {
                    Some(d) => Backend::File {
                        path: d.join("widget-secrets.bin"),
                        codec: Codec::Dpapi,
                    },
                    None => Backend::None,
                }
            };
            #[cfg(not(any(target_os = "macos", windows)))]
            let backend = {
                let _ = file;
                match app_data {
                    Some(d) => Backend::File {
                        path: d.join("widget-secrets.json"),
                        codec: Codec::Plain,
                    },
                    None => Backend::None,
                }
            };
            #[cfg(target_os = "macos")]
            let _ = app_data;
            Self {
                backend,
                lock: Mutex::new(()),
            }
        }

        pub(crate) fn set(&self, group: &str, name: &str, value: &str) -> crate::Result<()> {
            let _one = self.lock.lock().unwrap_or_else(|e| e.into_inner());
            match &self.backend {
                Backend::File { path, codec } => {
                    let mut map = read(path, *codec)?;
                    map.entry(group.to_string())
                        .or_default()
                        .insert(name.to_string(), value.to_string());
                    write(path, *codec, &map)
                }
                #[cfg(target_os = "macos")]
                Backend::Keychain => keychain::set(group, name, value),
                #[cfg(not(target_os = "macos"))]
                Backend::None => Err(unsupported()),
            }
        }

        pub(crate) fn delete(&self, group: &str, name: &str) -> crate::Result<bool> {
            let _one = self.lock.lock().unwrap_or_else(|e| e.into_inner());
            match &self.backend {
                Backend::File { path, codec } => {
                    let mut map = read(path, *codec)?;
                    let removed = map.get_mut(group).and_then(|g| g.remove(name)).is_some();
                    if removed {
                        map.retain(|_, g| !g.is_empty());
                        write(path, *codec, &map)?;
                    }
                    Ok(removed)
                }
                #[cfg(target_os = "macos")]
                Backend::Keychain => keychain::delete(group, name),
                #[cfg(not(target_os = "macos"))]
                Backend::None => Err(unsupported()),
            }
        }

        /// macOS: hand the app's `secretHosts` to the widget extension (Keychain item
        /// [`super::HOSTS_ITEM`] of `group`; removed when empty, so the extension sends no
        /// secret). The other backends need nothing: their host fetches itself.
        pub(crate) fn publish_hosts(&self, group: &str, hosts: &[String]) {
            #[cfg(target_os = "macos")]
            if let Backend::Keychain = self.backend {
                let _one = self.lock.lock().unwrap_or_else(|e| e.into_inner());
                let done = if hosts.is_empty() {
                    keychain::delete(group, super::HOSTS_ITEM).map(drop)
                } else {
                    let list = serde_json::to_string(hosts).unwrap_or_default();
                    keychain::set(group, super::HOSTS_ITEM, &list)
                };
                if let Err(e) = done {
                    log::debug!("widgets: secret hosts not stored for the extension: {e}");
                }
            }
            let _ = (group, hosts);
        }

        /// The value, for the fetch that sends it only.
        pub(crate) fn get(&self, group: &str, name: &str) -> Option<String> {
            let _one = self.lock.lock().unwrap_or_else(|e| e.into_inner());
            match &self.backend {
                Backend::File { path, codec } => read(path, *codec)
                    .ok()?
                    .get(group)
                    .and_then(|g| g.get(name).cloned()),
                #[cfg(target_os = "macos")]
                Backend::Keychain => keychain::get(group, name),
                #[cfg(not(target_os = "macos"))]
                Backend::None => None,
            }
        }
    }

    #[cfg(not(target_os = "macos"))]
    fn unsupported() -> crate::Error {
        crate::Error::Unsupported("widget secrets: no app data directory".into())
    }

    fn io(what: &str, e: impl std::fmt::Display) -> crate::Error {
        // The file name and the OS error only: never content.
        crate::Error::Io(format!("widget secrets: {what}: {e}"))
    }

    fn read(path: &PathBuf, codec: Codec) -> crate::Result<Map> {
        let bytes = match std::fs::read(path) {
            Ok(b) => b,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Map::new()),
            Err(e) => return Err(io("read", e)),
        };
        let plain = match codec {
            #[cfg(not(windows))]
            Codec::Plain => bytes,
            #[cfg(windows)]
            Codec::Dpapi => dpapi::unprotect(&bytes)?,
        };
        serde_json::from_slice(&plain).map_err(|_| io("read", "not a secrets file"))
    }

    fn write(path: &PathBuf, codec: Codec, map: &Map) -> crate::Result<()> {
        let dir = path.parent().ok_or_else(|| io("write", "no directory"))?;
        std::fs::create_dir_all(dir).map_err(|e| io("write", e))?;
        let plain = serde_json::to_vec(map).map_err(|e| io("write", e))?;
        let bytes = match codec {
            #[cfg(not(windows))]
            Codec::Plain => plain,
            #[cfg(windows)]
            Codec::Dpapi => dpapi::protect(&plain)?,
        };
        let tmp = dir.join(format!(".widget-secrets-{}.tmp", std::process::id()));
        let _ = std::fs::remove_file(&tmp);
        let mut opts = std::fs::OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
        let result = (|| {
            use std::io::Write;
            let mut f = opts.open(&tmp)?;
            f.write_all(&bytes)?;
            f.sync_all()?;
            std::fs::rename(&tmp, path)
        })();
        if result.is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
        result.map_err(|e| io("write", e))
    }

    #[cfg(windows)]
    mod dpapi {
        use std::ffi::c_void;

        #[repr(C)]
        struct Blob {
            len: u32,
            data: *mut u8,
        }

        #[link(name = "crypt32")]
        unsafe extern "system" {
            fn CryptProtectData(
                data_in: *const Blob,
                descr: *const u16,
                entropy: *const Blob,
                reserved: *mut c_void,
                prompt: *mut c_void,
                flags: u32,
                data_out: *mut Blob,
            ) -> i32;
            fn CryptUnprotectData(
                data_in: *const Blob,
                descr: *mut *mut u16,
                entropy: *const Blob,
                reserved: *mut c_void,
                prompt: *mut c_void,
                flags: u32,
                data_out: *mut Blob,
            ) -> i32;
        }

        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn LocalFree(mem: *mut c_void) -> *mut c_void;
        }

        const UI_FORBIDDEN: u32 = 0x1;
        /// Ties the blobs to this use (another DPAPI consumer of the user cannot be fed one).
        const ENTROPY: &[u8] = b"tauri-plugin-widgets secrets v1";

        fn blob(b: &[u8]) -> Blob {
            Blob {
                len: b.len() as u32,
                data: b.as_ptr() as *mut u8,
            }
        }

        fn run(input: &[u8], protect: bool) -> crate::Result<Vec<u8>> {
            let data_in = blob(input);
            let entropy = blob(ENTROPY);
            let mut out = Blob {
                len: 0,
                data: std::ptr::null_mut(),
            };
            // SAFETY: the input blobs point at live slices for the call; on success the
            // output buffer is LocalAlloc'd by DPAPI, copied, wiped and freed here.
            let ok = unsafe {
                if protect {
                    CryptProtectData(
                        &data_in,
                        std::ptr::null(),
                        &entropy,
                        std::ptr::null_mut(),
                        std::ptr::null_mut(),
                        UI_FORBIDDEN,
                        &mut out,
                    )
                } else {
                    CryptUnprotectData(
                        &data_in,
                        std::ptr::null_mut(),
                        &entropy,
                        std::ptr::null_mut(),
                        std::ptr::null_mut(),
                        UI_FORBIDDEN,
                        &mut out,
                    )
                }
            };
            if ok == 0 || out.data.is_null() {
                return Err(super::io("dpapi", std::io::Error::last_os_error()));
            }
            // SAFETY: DPAPI returned `len` valid bytes at `data`.
            let bytes = unsafe {
                let s = std::slice::from_raw_parts_mut(out.data, out.len as usize);
                let v = s.to_vec();
                s.fill(0);
                LocalFree(out.data as *mut c_void);
                v
            };
            Ok(bytes)
        }

        pub(super) fn protect(plain: &[u8]) -> crate::Result<Vec<u8>> {
            run(plain, true)
        }

        pub(super) fn unprotect(blob: &[u8]) -> crate::Result<Vec<u8>> {
            run(blob, false)
        }
    }

    #[cfg(target_os = "macos")]
    mod keychain {
        use std::ffi::{c_char, CStr, CString};

        unsafe extern "C" {
            fn macos_widget_secret_set(
                group: *const c_char,
                name: *const c_char,
                value: *const c_char,
            ) -> i32;
            fn macos_widget_secret_delete(group: *const c_char, name: *const c_char) -> i32;
            fn macos_widget_secret_get(
                group: *const c_char,
                name: *const c_char,
                status: *mut i32,
            ) -> *mut c_char;
            fn macos_widget_free_secret(ptr: *mut c_char);
        }

        const OK: i32 = 0;
        const NOT_FOUND: i32 = -25300; // errSecItemNotFound
        const MISSING_ENTITLEMENT: i32 = -34018; // errSecMissingEntitlement

        fn c(s: &str) -> crate::Result<CString> {
            CString::new(s).map_err(|_| crate::Error::new("invalid-secret-value: NUL byte"))
        }

        fn status_error(status: i32) -> crate::Error {
            if status == MISSING_ENTITLEMENT {
                crate::Error::Unsupported(
                    "widget secrets need the App Group in a Team ID-signed build (the Keychain \
                     refuses an ad-hoc or unsigned app: errSecMissingEntitlement)"
                        .into(),
                )
            } else {
                crate::Error::Io(format!("widget secrets: Keychain status {status}"))
            }
        }

        pub(super) fn set(group: &str, name: &str, value: &str) -> crate::Result<()> {
            let (g, n, v) = (c(group)?, c(name)?, c(value)?);
            // SAFETY: NUL-terminated strings alive for the call.
            let status = unsafe { macos_widget_secret_set(g.as_ptr(), n.as_ptr(), v.as_ptr()) };
            if status == OK {
                Ok(())
            } else {
                Err(status_error(status))
            }
        }

        pub(super) fn delete(group: &str, name: &str) -> crate::Result<bool> {
            let (g, n) = (c(group)?, c(name)?);
            // SAFETY: as above.
            match unsafe { macos_widget_secret_delete(g.as_ptr(), n.as_ptr()) } {
                OK => Ok(true),
                NOT_FOUND => Ok(false),
                s => Err(status_error(s)),
            }
        }

        pub(super) fn get(group: &str, name: &str) -> Option<String> {
            let (g, n) = (c(group).ok()?, c(name).ok()?);
            let mut status = 0i32;
            // SAFETY: as above; a non-null result is a strdup'd string the bridge wipes and
            // frees in `macos_widget_free_secret`.
            unsafe {
                let p = macos_widget_secret_get(g.as_ptr(), n.as_ptr(), &mut status);
                if p.is_null() {
                    if status != OK && status != NOT_FOUND {
                        log::warn!("widgets: Keychain read failed (status {status})");
                    }
                    return None;
                }
                let v = CStr::from_ptr(p).to_str().ok().map(String::from);
                macos_widget_free_secret(p);
                v
            }
        }
    }
}
