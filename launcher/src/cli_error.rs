//! The window a failing `horizon-launcher <subcommand>` shows when no terminal can show it:
//! Steam starts a shortcut (and every launch in Game Mode) without one, so an error that only
//! went to stderr looked like "it closed at once, saying nothing". The message, the log file it
//! was appended to, and the way on: open the launcher, or close.

use crate::theme::{self, Theme};
use crate::titlebar;
use gpui::{
    div, prelude::*, px, relative, size, App, Bounds, Context, Div, FocusHandle, KeyDownEvent,
    Render, Window, WindowBounds, WindowOptions,
};
use horizon_launcher::backend::Settings;
use horizon_launcher::i18n::{self, tr, trf};
use std::path::{Path, PathBuf};

/// What a failed command has to say, and where it was written.
pub struct Failure {
    pub message: String,
    /// `logs/cli.log` in the launcher's data folder, when it could be written.
    pub log: Option<PathBuf>,
}

/// Whether Steam started this, the launch whose terminal nobody can see: the variables Steam sets
/// for every game and shortcut it starts, or the Game Mode session.
///
/// "No terminal" alone is not enough: a pipe or a redirected file (`… 2> log`, what scripts,
/// services and the launcher's own tests use) is not a terminal either, and a window there would
/// greet every script that captured an error.
pub fn steam_launch() -> bool {
    ["SteamGameId", "SteamAppId"]
        .iter()
        .any(|name| std::env::var(name).is_ok_and(|value| !value.is_empty()))
        || horizon_launcher::account::game_mode_here()
}

/// The failure for `message`, with it appended to `logs/cli.log` under `home` (the launcher's
/// data folder, which `HORIZON_LAUNCHER_HOME` names).
pub fn failure(home: &Path, message: String) -> Failure {
    let log = log_failure(home, chrono::Local::now(), &message).ok();
    Failure { message, log }
}

/// Appends one timestamped line for a failed command to `home/logs/cli.log`, and returns the
/// file. A failure to write is not one to report in place of the first.
pub fn log_failure(
    home: &Path,
    at: chrono::DateTime<chrono::Local>,
    message: &str,
) -> Result<PathBuf, String> {
    use std::io::Write;
    let dir = home.join("logs");
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let path = dir.join("cli.log");
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    // One line per failure whatever the message holds, so the file stays readable.
    let line = format!(
        "{} error: {}\n",
        at.format("%Y-%m-%d %H:%M:%S"),
        message.replace('\n', " ")
    );
    file.write_all(line.as_bytes())
        .map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(path)
}

/// Opens the window in place of the launcher's.
pub fn open(failure: Failure, cx: &mut App) {
    let bounds = Bounds::centered(None, size(px(560.), px(340.)), cx);
    cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(420.), px(260.))),
            titlebar: Some(titlebar::options()),
            #[cfg(target_os = "linux")]
            window_decorations: Some(gpui::WindowDecorations::Client),
            app_id: Some("horizon-launcher".into()),
            ..Default::default()
        },
        |window, cx| cx.new(|cx| Said::new(failure, window, cx)),
    )
    .expect("window");
    cx.on_window_closed(|cx, _| cx.quit()).detach();
    cx.activate(true);
}

struct Said {
    message: String,
    log: Option<PathBuf>,
    theme: Theme,
    focus: FocusHandle,
    /// Why the launcher couldn't be opened, said where the buttons tried.
    note: Option<String>,
}

impl Said {
    fn new(failure: Failure, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let settings = Settings::load();
        i18n::set(settings.language());
        titlebar::apply_appearance(window, settings.appearance);
        let theme =
            Theme::for_appearance(settings.appearance, settings.accent, window.appearance())
                .with_glass(settings.glass_tint(), settings.glass_blur());
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        Self {
            message: failure.message,
            log: failure.log,
            theme,
            focus,
            note: None,
        }
    }

    /// Starts the launcher's window in a process of its own, and lets this one go. From an
    /// AppImage, the file itself: this binary sits in its mount, which goes when this process
    /// does.
    fn open_launcher(&mut self, cx: &mut App) {
        use horizon_launcher::backend;
        let exe = backend::appimage_path().unwrap_or_else(|| backend::exe_path().to_path_buf());
        let started = std::process::Command::new(exe)
            .spawn()
            .map_err(|e| e.to_string());
        match started {
            Ok(_) => cx.quit(),
            Err(e) => {
                self.note = Some(trf("Couldn't open the launcher: {error}", &[("error", &e)]))
            }
        }
    }
}

impl Render for Said {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let title = div()
            .font_family(theme::DISPLAY_FONT)
            .text_size(px(20.))
            .text_color(t.ink)
            .child(tr("Horizon couldn't start"));
        let message = div()
            .text_size(px(14.))
            .line_height(px(21.))
            .text_color(t.ink_soft)
            .child(self.message.clone());
        let log: Option<Div> = self.log.as_ref().map(|log| {
            div()
                .text_size(px(12.5))
                .line_height(px(18.))
                .text_color(t.muted)
                .child(trf(
                    "The error was written to {path}",
                    &[("path", &log.display().to_string())],
                ))
        });
        let note = self.note.as_ref().map(|note| {
            div()
                .text_size(px(13.))
                .text_color(t.danger)
                .child(note.clone())
        });
        let open = crate::glass_ui::button(
            "cli-error-open".into(),
            tr("Open launcher").into(),
            crate::Kind::Primary,
            &t,
        )
        .on_click(cx.listener(|this, _: &gpui::ClickEvent, _, cx| {
            this.open_launcher(cx);
            cx.notify();
        }));
        let close = crate::glass_ui::button(
            "cli-error-close".into(),
            tr("Close").into(),
            crate::Kind::Secondary,
            &t,
        )
        .on_click(cx.listener(|_, _: &gpui::ClickEvent, _, cx| cx.quit()));
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(t.page)
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                match event.keystroke.key.as_str() {
                    "enter" => this.open_launcher(cx),
                    "escape" => cx.quit(),
                    _ => {}
                }
            }))
            .child(
                div()
                    .w(px(520.))
                    .max_w(relative(0.92))
                    .flex()
                    .flex_col()
                    .gap(px(16.))
                    .p(px(24.))
                    .rounded(px(16.))
                    .bg(t.surface)
                    .border_1()
                    .border_color(t.rule)
                    .child(title)
                    .child(message)
                    .children(log)
                    .children(note)
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap(px(10.))
                            .child(close)
                            .child(open),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn a_failure_is_appended_to_the_log_with_its_time() {
        let home = std::env::temp_dir().join(format!("hz-cli-log-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        let at = chrono::Local
            .with_ymd_and_hms(2026, 12, 5, 14, 3, 22)
            .unwrap();
        let path = log_failure(&home, at, "the keyring didn't answer").unwrap();
        assert_eq!(path, home.join("logs").join("cli.log"));
        log_failure(&home, at, "a second failure\nover two lines").unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert_eq!(
            text,
            "2026-12-05 14:03:22 error: the keyring didn't answer\n\
             2026-12-05 14:03:22 error: a second failure over two lines\n"
        );
        let _ = std::fs::remove_dir_all(&home);
    }
}
