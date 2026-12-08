//! App Group / widget group identifier validation.
//!
//! Fail-closed at the Tauri command boundary so path joins (macOS Containers,
//! Linux store files) never see traversal characters.

use crate::error::{Error, Result};

/// Validate a widget `group` string before any store / transport work.
///
/// - Non-empty
/// - Charset: ASCII alphanumeric, `.`, `_`, `-` only
/// - Rejects `.` / `..` (path-segment traps)
/// - On iOS: must start with `group.` and have a non-trap suffix
/// - On macOS: `group.<suffix>` or `<TEAMID>.<suffix>` (10 upper-case letters / digits). A
///   Team-ID group belongs to the app itself on macOS: no "access data from other apps"
///   checks, which `group.` ids get there (they stall file access and prompt)
pub fn validate_group(group: &str) -> Result<&str> {
    if group.is_empty() {
        return Err(Error::new("group must not be empty"));
    }
    if !group
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
    {
        return Err(Error::new("group contains invalid characters"));
    }
    if group == "." || group == ".." || is_windows_reserved(group) {
        return Err(Error::new("group is not a valid identifier"));
    }
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    {
        let Some(rest) = app_group_suffix(group) else {
            return Err(Error::new(if cfg!(target_os = "macos") {
                "group must be an App Group id: 'group.<id>' or '<TEAMID>.<id>'"
            } else {
                "group must be an App Group id starting with 'group.'"
            }));
        };
        if rest.is_empty() || rest == "." || rest == ".." {
            return Err(Error::new("group App Group suffix is invalid"));
        }
    }
    Ok(group)
}

/// Whether `name`, used as a file name, is a Windows device name: `con`, `prn`, `aux`,
/// `nul`, `com0`–`com9` or `lpt0`–`lpt9` (any case) before the first `.` — Windows opens the
/// device, not a file, whatever the extension. Group store files (`<group>.json`) and image
/// keys refuse it on every OS, so a store behaves the same everywhere.
pub fn is_windows_reserved(name: &str) -> bool {
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    match stem.as_bytes() {
        b"con" | b"prn" | b"aux" | b"nul" => true,
        [a, b, c, d] => (&[*a, *b, *c] == b"com" || &[*a, *b, *c] == b"lpt") && d.is_ascii_digit(),
        _ => false,
    }
}

/// The part after the App Group prefix: `group.` (iOS, macOS) or a Team ID `ABCDE12345.`
/// (macOS only); `None` when the id has neither.
pub fn app_group_suffix(group: &str) -> Option<&str> {
    if let Some(rest) = group.strip_prefix("group.") {
        return Some(rest);
    }
    let (team, rest) = group.split_once('.')?;
    let team_id = team.len() == 10
        && team
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit());
    (cfg!(target_os = "macos") && team_id).then_some(rest)
}

/// Validate a `widgetId`: it becomes the `config:{widgetId}` store key, which native
/// stores sanitize differently, so only a safe charset is accepted.
pub fn validate_widget_id(widget_id: &str) -> Result<&str> {
    if widget_id.is_empty()
        || !widget_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
    {
        return Err(Error::new(format!(
            "widgetId \"{widget_id}\" must be non-empty and use only letters, digits, '.', '_' or '-'"
        )));
    }
    Ok(widget_id)
}

/// Validate an optional placement id (same charset as a widget id; empty means none).
pub fn validate_instance_id(instance: Option<&str>) -> Result<Option<&str>> {
    match instance.map(str::trim).filter(|s| !s.is_empty()) {
        None => Ok(None),
        Some(i)
            if i.chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-')) =>
        {
            Ok(Some(i))
        }
        Some(i) => Err(Error::new(format!(
            "instance \"{i}\" must use only letters, digits, '.', '_' or '-'"
        ))),
    }
}

/// Group for a command: the requested one (validated) or `default`, the app's
/// `plugins.widgets.appGroup` (`Widget::resolve_group`; `None`: the app configured no group).
///
/// On Apple the host process is entitled to exactly one App Group and every transport
/// is built for it, so another group is rejected instead of silently writing into the
/// configured group's store.
pub fn resolve_group_with(requested: Option<&str>, default: Option<&str>) -> Result<String> {
    let requested = requested.map(str::trim).filter(|s| !s.is_empty());
    let Some(group) = requested.or(default) else {
        return Err(Error::new(
            "no widget group: pass `group` or set plugins.widgets.appGroup in tauri.conf.json",
        ));
    };
    validate_group(group)?;
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    if let Some(default) = default {
        if group != default {
            return Err(Error::new(format!(
                "group \"{group}\" does not match plugins.widgets.appGroup \"{default}\"; \
                 an Apple app has one App Group, omit `group` or pass \"{default}\""
            )));
        }
    }
    Ok(group.to_string())
}
