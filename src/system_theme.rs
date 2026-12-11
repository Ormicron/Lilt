//! Follow the desktop's light/dark preference.
//!
//! Two independent sources feed one de-duplicating slot, so a running app
//! switches the moment the user flips the theme and still follows a desktop
//! whose settings portal stays quiet:
//!
//! * the freedesktop portal (`org.freedesktop.portal.Settings` →
//!   `org.freedesktop.appearance` `color-scheme`): the initial `Read` plus the
//!   `SettingChanged` signal;
//! * `gsettings`, polled every 3 s (GSettings has no change signal on the bus).
//!
//! The portal stores its values as variants *inside* the variant it returns,
//! so GNOME answers `v v u` (`<<uint32 1>>` for dark). The value is unwrapped
//! layer by layer before it is decoded — a decoder that only accepted the flat
//! `uint32` silently dropped both the initial value and every signal.

use std::sync::atomic::{AtomicI8, Ordering};
use std::sync::mpsc::Sender;
use std::time::Duration;

use zbus::zvariant::{OwnedValue, Value};

use crate::model::AppCommand;

const APPEARANCE: &str = "org.freedesktop.appearance";
const COLOR_SCHEME: &str = "color-scheme";

/// Last mode handed to the UI: `-1` nothing yet, `0` light, `1` dark. Both
/// sources share it, so neither ever repeats the other's value.
static LAST: AtomicI8 = AtomicI8::new(-1);

/// The settings portal. Typed proxy so `Read(s, s) -> v` is serialised as two
/// arguments rather than one struct.
#[zbus::proxy(
    interface = "org.freedesktop.portal.Settings",
    default_service = "org.freedesktop.portal.Desktop",
    default_path = "/org/freedesktop/portal/desktop"
)]
trait PortalSettings {
    fn read(&self, namespace: &str, key: &str) -> zbus::Result<OwnedValue>;

    #[zbus(signal)]
    fn setting_changed(
        &self,
        namespace: String,
        key: String,
        value: OwnedValue,
    ) -> zbus::Result<()>;
}

/// Spawn both watchers. They run for the life of the app.
pub fn spawn(cmd_tx: Sender<AppCommand>) {
    spawn_watcher("lilt-theme-portal", cmd_tx.clone(), portal_loop);
    spawn_watcher("lilt-theme-poll", cmd_tx, poll_loop);
}

fn spawn_watcher(name: &str, cmd_tx: Sender<AppCommand>, entry: fn(Sender<AppCommand>)) {
    std::thread::Builder::new()
        .name(name.into())
        .spawn(move || entry(cmd_tx))
        .ok();
}

/// Portal: report the current scheme, then block on `SettingChanged`.
fn portal_loop(cmd_tx: Sender<AppCommand>) {
    if let Err(err) = portal_watch(&cmd_tx) {
        eprintln!("Lilt: settings portal unusable ({err:#}); gsettings polling carries on");
    }
}

/// Returns `Ok(())` when the command channel closed: the app is shutting down.
fn portal_watch(cmd_tx: &Sender<AppCommand>) -> zbus::Result<()> {
    let conn = zbus::blocking::Connection::session()?;
    let proxy = PortalSettingsProxyBlocking::new(&conn)?;

    match proxy.read(APPEARANCE, COLOR_SCHEME) {
        Ok(value) => match scheme_from_value(&value) {
            Some(dark) => {
                if !publish(cmd_tx, dark) {
                    return Ok(());
                }
            }
            None => eprintln!(
                "Lilt: portal has no color-scheme preference ({value:?}); gsettings decides"
            ),
        },
        Err(err) => eprintln!("Lilt: portal Read failed ({err:#}); gsettings decides"),
    }

    for signal in proxy.receive_setting_changed()? {
        let Ok(args) = signal.args() else { continue };
        if args.namespace.as_str() != APPEARANCE || args.key.as_str() != COLOR_SCHEME {
            continue;
        }
        let Some(dark) = scheme_from_value(&args.value) else {
            continue;
        };
        if !publish(cmd_tx, dark) {
            return Ok(());
        }
    }
    Ok(())
}

/// Fallback: poll `gsettings`, which GNOME and most GTK desktops update when
/// the theme changes.
fn poll_loop(cmd_tx: Sender<AppCommand>) {
    loop {
        if let Some(dark) = gsettings_dark()
            && !publish(&cmd_tx, dark)
        {
            return;
        }
        std::thread::sleep(Duration::from_secs(3));
    }
}

/// Hand a mode to the UI unless it is already the current one. `false` means
/// the command channel closed: the app is shutting down.
fn publish(cmd_tx: &Sender<AppCommand>, dark: bool) -> bool {
    let mode = i8::from(dark);
    if LAST.swap(mode, Ordering::Relaxed) == mode {
        return true;
    }
    eprintln!("Lilt: theme -> {}", if dark { "dark" } else { "light" });
    cmd_tx.send(AppCommand::SetColorScheme(dark)).is_ok()
}

/// `color-scheme`: 0 = no preference, 1 = prefer dark, 2 = prefer light.
///
/// The portal wraps the stored value in a variant of its own, so GNOME replies
/// `<<uint32 1>>`; unwrap every layer before decoding. Anything that is not a
/// preference (including the portal's "no preference") stays `None`.
fn scheme_from_value(value: &OwnedValue) -> Option<bool> {
    let mut value: &Value = value;
    while let Value::Value(inner) = value {
        value = inner;
    }
    match u32::try_from(value).ok()? {
        1 => Some(true),
        2 => Some(false),
        _ => None,
    }
}

/// `gsettings get org.gnome.desktop.interface color-scheme` prints
/// `'prefer-dark'`, `'prefer-light'` or `'default'`. `default` is no
/// preference at all, not light: the portal owns that call.
fn scheme_from_gsettings(text: &str) -> Option<bool> {
    let text = text.to_lowercase();
    if text.contains("prefer-dark") {
        Some(true)
    } else if text.contains("prefer-light") {
        Some(false)
    } else {
        None
    }
}

fn gsettings_dark() -> Option<bool> {
    let out = std::process::Command::new("gsettings")
        .args(["get", "org.gnome.desktop.interface", "color-scheme"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    scheme_from_gsettings(&String::from_utf8_lossy(&out.stdout))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn owned(value: Value<'static>) -> OwnedValue {
        value.try_to_owned().unwrap()
    }

    #[test]
    fn portal_color_scheme_codes() {
        assert_eq!(scheme_from_value(&owned(Value::from(1u32))), Some(true));
        assert_eq!(scheme_from_value(&owned(Value::from(2u32))), Some(false));
        assert_eq!(scheme_from_value(&owned(Value::from(0u32))), None);
    }

    /// GNOME answers `Read` with `v v u` (`<<uint32 1>>`).
    #[test]
    fn portal_color_scheme_wrapped_in_a_variant() {
        let wrapped = |code: u32| owned(Value::Value(Box::new(Value::from(code))));
        assert_eq!(scheme_from_value(&wrapped(1)), Some(true));
        assert_eq!(scheme_from_value(&wrapped(2)), Some(false));
        assert_eq!(scheme_from_value(&wrapped(0)), None);
    }

    #[test]
    fn gsettings_color_scheme_text() {
        assert_eq!(scheme_from_gsettings("'prefer-dark'\n"), Some(true));
        assert_eq!(scheme_from_gsettings("'prefer-light'\n"), Some(false));
        assert_eq!(scheme_from_gsettings("'default'\n"), None);
    }
}
