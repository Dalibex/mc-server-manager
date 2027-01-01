//! The menu of the hidden icon: the servers, their state and what the user can do with them.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

use mcsm_core::{ChatTexts, Control, Reason, Server, ServerState, Status, WorkError, WorkKind};
use serde::Deserialize;
use tauri::{
    AppHandle, Wry,
    image::Image,
    menu::{Menu, MenuBuilder, MenuItemBuilder, SubmenuBuilder},
};

/// Windows shows the pictures of a menu with this size.
const DOT: u32 = 16;
/// A menu with more servers does not fit in the screen of a small computer.
const MOST_SERVERS: usize = 20;

/// The interface translates them when it opens, so that the app does not need it later. `{name}`
/// is the name of a server.
#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrayTexts {
    /// While a server of the app is open.
    pub server_is_on: String,
    pub open: String,
    pub stop_and_quit: String,
    pub quit: String,
    #[cfg_attr(not(windows), expect(dead_code, reason = "only Windows waits"))]
    pub shutdown: String,
    pub start: String,
    pub save: String,
    pub back_up: String,
    pub stop: String,
    pub cancel: String,
    pub running: String,
    pub starting: String,
    pub stopping: String,
    pub stopped: String,
    pub unknown: String,
    pub opened_outside: String,
    pub backing_up: String,
    pub restoring: String,
    pub backed_up: String,
    pub backup_failed: String,
    pub restore_failed: String,
    pub saved: String,
    pub failed: String,
    pub closed_alone: String,
    pub docker_failed: String,
    pub ask_stop: String,
    pub ask_quit: String,
    /// What to add while a server closes to start again.
    pub ask_quit_restarting: String,
    /// The same while the app creates a server.
    pub ask_quit_creating: String,
    /// The same, with options that the user has not saved.
    pub ask_quit_unsaved: String,
    /// What the app writes in the chat before the restart of a task. `{minutes}` is the number.
    pub restart_in: String,
    pub restart_in_one: String,
    pub restart_waits: String,
    /// The text of each code of an error.
    pub errors: HashMap<String, String>,
}

/// What the user loses if the app ends now.
#[derive(Default, Clone, Copy)]
pub struct Losses {
    /// They save and stop.
    pub has_servers: bool,
    pub is_creating: bool,
    pub is_restarting: bool,
    pub has_drafts: bool,
}

impl TrayTexts {
    /// What to ask before the app ends, or nothing if it can end at once.
    pub fn quit_question(&self, losses: Losses) -> Option<String> {
        let questions = [
            (losses.has_servers, &self.ask_quit),
            (losses.is_creating, &self.ask_quit_creating),
            (losses.is_restarting, &self.ask_quit_restarting),
            (losses.has_drafts, &self.ask_quit_unsaved),
        ];
        let questions = questions.into_iter().filter(|(is_lost, _)| *is_lost);
        let texts: Vec<_> = questions.map(|(_, text)| text.as_str()).collect();
        (!texts.is_empty()).then(|| texts.join("\n\n"))
    }

    pub fn chat(self) -> ChatTexts {
        ChatTexts {
            restart_in: self.restart_in,
            restart_in_one: self.restart_in_one,
            restart_waits: self.restart_waits,
        }
    }

    /// Explains an error like the page does. Some come from the system, as text.
    pub fn explain(&self, error: &str) -> String {
        let code = error.strip_prefix("code:");
        let text = code.and_then(|code| self.errors.get(code)).cloned();
        text.unwrap_or_else(|| error.to_owned())
    }

    pub fn explain_work(&self, error: &WorkError) -> String {
        let shape = serde_json::to_value(error).unwrap_or_default();
        let text = self.explain(&format!(
            "code:{}",
            shape["code"].as_str().unwrap_or_default()
        ));
        match shape["detail"].as_str() {
            Some(detail) => format!("{text}: {}", self.explain(detail)),
            None => text,
        }
    }
}

impl Default for TrayTexts {
    fn default() -> Self {
        let text = str::to_owned;
        Self {
            server_is_on: text("MC Server Manager"),
            open: text("Open"),
            stop_and_quit: text("Save, stop and close"),
            quit: text("Close the app"),
            shutdown: text("Saving the worlds of Minecraft. Wait a moment."),
            start: text("Start"),
            save: text("Save the world"),
            back_up: text("Back up now"),
            stop: text("Save and stop"),
            cancel: text("Cancel"),
            running: text("Running"),
            starting: text("Starting"),
            stopping: text("Stopping"),
            stopped: text("Stopped"),
            unknown: text("Unknown"),
            opened_outside: text("Opened outside the app"),
            backing_up: text("Backing up"),
            restoring: text("Restoring a backup"),
            backed_up: text("The last backup is good"),
            backup_failed: text("The last backup failed"),
            restore_failed: text("The last restore failed"),
            saved: text("The world is saved"),
            failed: text("It did not work"),
            closed_alone: text("It closed by itself"),
            docker_failed: text("Docker could not do it"),
            ask_stop: text("Stop {name}? It saves the world first."),
            ask_quit: text("Close the app? It saves and stops its servers first."),
            ask_quit_restarting: text(
                "A server is restarting. If you close the app, it stays off.",
            ),
            ask_quit_creating: text(
                "A new server is on its way. If you close the app, it is not created.",
            ),
            ask_quit_unsaved: text("There are changes without saving, and they will be lost."),
            restart_in: text("The server restarts in {minutes} minutes."),
            restart_in_one: text("The server restarts in 1 minute."),
            restart_waits: text("If somebody is still playing, it waits."),
            errors: HashMap::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Start,
    Save,
    BackUp,
    Stop,
}

impl Action {
    const ALL: [(Self, &str); 4] = [
        (Self::Start, "start"),
        (Self::Save, "save"),
        (Self::BackUp, "backup"),
        (Self::Stop, "stop"),
    ];

    fn id(self, server: &Path) -> String {
        let name = Self::ALL.iter().find(|(action, _)| *action == self);
        let name = name.map_or("", |(_, name)| name);
        format!("{name}|{}", server.display())
    }

    /// The action and the server of an entry of the menu.
    pub fn of(id: &str) -> Option<(Self, PathBuf)> {
        let (name, server) = id.split_once('|')?;
        let (action, _) = Self::ALL.iter().find(|(_, known)| *known == name)?;
        Some((*action, server.into()))
    }

    fn text(self, texts: &TrayTexts) -> &str {
        match self {
            Self::Start => &texts.start,
            Self::Save => &texts.save,
            Self::BackUp => &texts.back_up,
            Self::Stop => &texts.stop,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Light {
    Green,
    Yellow,
    Gray,
    Red,
}

impl Light {
    /// The colors of the dark theme, which are also clear on a white menu.
    const fn color(self) -> [u8; 3] {
        match self {
            Self::Green => [0x16, 0xb8, 0x59],
            Self::Yellow => [0xf5, 0xa5, 0x24],
            Self::Gray => [0x8a, 0x94, 0xa3],
            Self::Red => [0xe5, 0x48, 0x4d],
        }
    }
}

/// What the menu shows for one server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    path: PathBuf,
    pub light: Light,
    title: String,
    actions: Vec<Action>,
    /// How the last work went, or why there is nothing to do.
    note: Option<String>,
    /// Something failed, and the user has to know it.
    has_failed: bool,
}

/// The servers with a failure go first, and then the open ones. `saved` has the servers whose world the user has just saved.
pub fn entries(
    servers: &[Server],
    states: &[ServerState],
    saved: &HashMap<PathBuf, bool>,
    texts: &TrayTexts,
) -> Vec<Entry> {
    let mut entries: Vec<_> = servers
        .iter()
        .zip(states)
        .map(|(server, state)| entry(server, state, saved.get(&server.path).copied(), texts))
        .collect();
    // The order of the servers of the same color stays
    entries.sort_by_key(|entry| (!entry.has_failed, entry.light));
    entries.truncate(MOST_SERVERS);
    entries
}

fn entry(server: &Server, state: &ServerState, saved: Option<bool>, texts: &TrayTexts) -> Entry {
    let can_talk = state.control != Control::None;
    let (light, name, mut actions) = match &state.status {
        Status::Running if can_talk => (
            Light::Green,
            &texts.running,
            vec![Action::Save, Action::BackUp, Action::Stop],
        ),
        Status::Running => (Light::Green, &texts.running, vec![]),
        Status::Starting if can_talk => (Light::Yellow, &texts.starting, vec![Action::Stop]),
        Status::Starting => (Light::Yellow, &texts.starting, vec![]),
        Status::Stopping(_) => (Light::Yellow, &texts.stopping, vec![]),
        Status::Stopped(_) => (
            Light::Red,
            &texts.stopped,
            vec![Action::Start, Action::BackUp],
        ),
        Status::Unknown(_) => (Light::Gray, &texts.unknown, vec![]),
    };
    // The app cannot reach the world in a volume of Docker
    if server.data.is_none() {
        actions.retain(|action| *action != Action::BackUp);
    }
    let result = state.result.as_ref();
    let failure = result.and_then(|result| Some((result.kind, result.error.as_ref()?)));
    let has_closed_alone = matches!(state.status, Status::Stopped(Some(Reason::Closed(_))));
    let has_failed = failure.is_some() || state.error.is_some() || has_closed_alone;
    let note = if let Some(work) = &state.work {
        actions.clear();
        Some(match work.kind {
            WorkKind::Restore => texts.restoring.clone(),
            WorkKind::Backup | WorkKind::AutomaticBackup => texts.backing_up.clone(),
        })
    } else if let Some((kind, error)) = failure {
        // It stays until the user reads it in the window
        Some(match (kind, error) {
            (_, WorkError::SavingIsOff(_)) => texts.explain("code:savingIsOff"),
            (WorkKind::Restore, _) => texts.restore_failed.clone(),
            _ => texts.backup_failed.clone(),
        })
    } else if state.error.is_some() {
        // The window has the text of Docker, which can be long
        Some(texts.docker_failed.clone())
    } else if has_closed_alone {
        Some(texts.closed_alone.clone())
    } else if state.status == Status::Running && !can_talk {
        Some(texts.opened_outside.clone())
    } else if let Some(is_good) = saved {
        let text = if is_good { &texts.saved } else { &texts.failed };
        Some(text.clone())
    } else {
        result
            .filter(|result| result.kind != WorkKind::Restore)
            .map(|_| texts.backed_up.clone())
    };
    Entry {
        path: server.path.clone(),
        light,
        title: format!("{} · {name}", server.name),
        actions,
        note,
        has_failed,
    }
}

/// The color of the icon of the app, while a server is open or changes.
pub fn main_light(entries: &[Entry]) -> Option<Light> {
    let light = entries.iter().map(|entry| entry.light).min();
    light.filter(|light| matches!(light, Light::Green | Light::Yellow))
}

/// The menu of the icon. `open`, `quit` and the ones of `Action::of` are its names.
pub fn menu(
    app: &AppHandle,
    entries: &[Entry],
    texts: &TrayTexts,
    has_servers: bool,
) -> tauri::Result<Menu<Wry>> {
    let mut menu = MenuBuilder::new(app);
    for entry in entries {
        let mut submenu =
            SubmenuBuilder::new(app, escape(&entry.title)).submenu_icon(dot(entry.light));
        for action in &entry.actions {
            submenu = submenu.text(action.id(&entry.path), action.text(texts));
        }
        if let Some(note) = &entry.note {
            if !entry.actions.is_empty() {
                submenu = submenu.separator();
            }
            let note = MenuItemBuilder::new(escape(note))
                .enabled(false)
                .build(app)?;
            submenu = submenu.item(&note);
        }
        menu = menu.item(&submenu.build()?);
    }
    if !entries.is_empty() {
        menu = menu.separator();
    }
    let quit = if has_servers {
        &texts.stop_and_quit
    } else {
        &texts.quit
    };
    menu.text("open", &texts.open).text("quit", quit).build()
}

/// In a menu, `&` marks the letter of the keyboard.
fn escape(text: &str) -> String {
    text.replace('&', "&&")
}

fn dot(light: Light) -> Image<'static> {
    let mut picture = vec![0; (DOT * DOT * 4) as usize];
    draw_circle(&mut picture, DOT, (8.0, 8.0), 5.0, light.color());
    Image::new_owned(picture, DOT, DOT)
}

/// The icon of the app, with a dot while a server is open or changes.
pub fn icon(base: &Image<'_>, light: Option<Light>) -> Image<'static> {
    let (width, height) = (base.width(), base.height());
    let mut picture = base.rgba().to_vec();
    if let Some(light) = light {
        #[expect(
            clippy::cast_precision_loss,
            reason = "an icon has some hundreds of pixels"
        )]
        let size = width.min(height) as f32;
        let center = (size * 0.74, size * 0.74);
        // The border separates the dot from the drawing
        draw_circle(&mut picture, width, center, size * 0.26, [0x16, 0x18, 0x1c]);
        draw_circle(&mut picture, width, center, size * 0.2, light.color());
    }
    Image::new_owned(picture, width, height)
}

/// Paints over a picture of four bytes for each pixel, with a smooth border.
fn draw_circle(picture: &mut [u8], width: u32, center: (f32, f32), radius: f32, color: [u8; 3]) {
    #[expect(
        clippy::cast_precision_loss,
        reason = "an icon has some hundreds of pixels"
    )]
    let middle = |position: usize| position as f32 + 0.5;
    for (index, pixel) in picture.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = (index % width as usize, index / width as usize);
        let distance = (middle(x) - center.0).hypot(middle(y) - center.1);
        let cover = (radius + 0.5 - distance).clamp(0.0, 1.0);
        if cover == 0.0 {
            continue;
        }
        let below = f32::from(pixel[3]) / 255.0 * (1.0 - cover);
        let total = cover + below;
        for (value, new) in pixel.iter_mut().zip(color) {
            let mixed = (f32::from(new) * cover + f32::from(*value) * below) / total;
            *value = to_byte(mixed);
        }
        pixel[3] = to_byte(total * 255.0);
    }
}

fn to_byte(value: f32) -> u8 {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "the limits are the ones of a byte"
    )]
    let byte = value.round().clamp(0.0, 255.0) as u8;
    byte
}

#[cfg(test)]
mod tests {
    use mcsm_core::{Loader, Runtime, WorkResult, WorkState};

    use super::*;

    fn server(name: &str) -> Server {
        Server {
            name: name.into(),
            path: name.into(),
            runtime: Runtime::Native,
            loader: Loader::Vanilla,
            minecraft_version: None,
            port: None,
            listens: Default::default(),
            container: None,
            service: None,
            data: Some(name.into()),
            problem: None,
            log4shell: Default::default(),
        }
    }

    fn state(status: Status, control: Control) -> ServerState {
        ServerState {
            status,
            port: None,
            control,
            players: None,
            usage: None,
            delays: None,
            visits: Vec::new(),
            saving_is_off: false,
            error: None,
            work: None,
            result: None,
            will_start: false,
            recovered: None,
        }
    }

    fn only(server: &Server, state: ServerState) -> Entry {
        let states = [state];
        let texts = TrayTexts::default();
        entries(
            std::slice::from_ref(server),
            &states,
            &HashMap::new(),
            &texts,
        )
        .remove(0)
    }

    #[test]
    fn the_open_servers_go_first() {
        let servers = ["a", "b", "c", "d"].map(server);
        let states = [
            state(Status::Stopped(None), Control::None),
            state(Status::Starting, Control::Console),
            state(Status::Stopped(None), Control::None),
            state(Status::Running, Control::Console),
        ];
        let entries = entries(&servers, &states, &HashMap::new(), &TrayTexts::default());
        let titles: Vec<_> = entries.iter().map(|entry| entry.title.as_str()).collect();
        assert_eq!(
            titles,
            ["d · Running", "b · Starting", "a · Stopped", "c · Stopped"]
        );
    }

    #[test]
    fn a_failure_goes_first_and_says_what_happened() {
        let servers = ["a", "b", "c"].map(server);
        let mut docker = state(Status::Stopped(None), Control::None);
        docker.error = Some("port is already allocated".into());
        let closed = Status::Stopped(Some(Reason::Closed("lines".into())));
        let states = [
            state(Status::Running, Control::Console),
            docker,
            state(closed, Control::None),
        ];
        // The user saved its world before it closed
        let saved = HashMap::from([(PathBuf::from("c"), true)]);
        let entries = entries(&servers, &states, &saved, &TrayTexts::default());
        let notes: Vec<_> = entries
            .iter()
            .map(|entry| (entry.path.to_str().unwrap(), entry.note.as_deref()))
            .collect();
        assert_eq!(
            notes,
            [
                ("b", Some("Docker could not do it")),
                ("c", Some("It closed by itself")),
                ("a", None)
            ]
        );
        assert_eq!(main_light(&entries), Some(Light::Green));
        assert_eq!(main_light(&entries[..2]), None);
    }

    #[test]
    fn offers_only_what_the_app_can_do() {
        let one = server("one");
        let actions = |status, control| only(&one, state(status, control)).actions;
        assert_eq!(
            actions(Status::Running, Control::Rcon),
            [Action::Save, Action::BackUp, Action::Stop]
        );
        assert_eq!(actions(Status::Running, Control::None), []);
        assert_eq!(actions(Status::Starting, Control::Console), [Action::Stop]);
        assert_eq!(
            actions(Status::Stopped(None), Control::None),
            [Action::Start, Action::BackUp]
        );

        let mut in_volume = one.clone();
        in_volume.data = None;
        let entry = only(&in_volume, state(Status::Stopped(None), Control::None));
        assert_eq!(entry.actions, [Action::Start]);

        // Nothing else while a backup goes on
        let mut busy = state(Status::Running, Control::Console);
        busy.work = Some(WorkState {
            kind: WorkKind::Backup,
            stage: None,
            percent: 0,
        });
        let entry = only(&one, busy);
        assert_eq!(
            (entry.actions, entry.note.as_deref()),
            (vec![], Some("Backing up"))
        );
    }

    #[test]
    fn says_how_the_last_backup_went() {
        let one = server("one");
        let note = |error| {
            let mut state = state(Status::Stopped(None), Control::None);
            state.result = Some(WorkResult {
                kind: WorkKind::Backup,
                error,
                time: 0,
            });
            only(&one, state).note.unwrap()
        };
        assert_eq!(note(None), "The last backup is good");
        assert_eq!(note(Some(WorkError::DiskFull)), "The last backup failed");
        // The server does not save by itself, and only the user can correct it
        let is_off = note(Some(WorkError::SavingIsOff("timeout".into())));
        assert_eq!(is_off, "code:savingIsOff");
    }

    #[test]
    fn explains_an_error_with_the_texts_of_the_page() {
        let mut texts = TrayTexts::default();
        for (code, text) in [("cannotSave", "Not saved"), ("timeout", "No answer")] {
            texts.errors.insert(code.into(), text.into());
        }
        let not_saved = WorkError::CannotSave("code:timeout".into());
        assert_eq!(texts.explain_work(&not_saved), "Not saved: No answer");
        assert_eq!(texts.explain("code:timeout"), "No answer");
        assert_eq!(texts.explain("access denied"), "access denied");
    }

    #[test]
    fn an_entry_of_the_menu_names_its_action_and_its_server() {
        let path = Path::new(r"C:\servers\a|b");
        for (action, _) in Action::ALL {
            assert_eq!(Action::of(&action.id(path)), Some((action, path.into())));
        }
        assert_eq!(Action::of("open"), None);
        assert_eq!(Action::of("delete|C:\\servers"), None);
    }

    #[test]
    fn paints_a_dot_over_the_icon() {
        let base = Image::new_owned(vec![255; 32 * 32 * 4], 32, 32);
        assert_eq!(icon(&base, None).rgba(), base.rgba());
        let painted = icon(&base, Some(Light::Green));
        let pixel = |x: usize, y: usize| painted.rgba()[(y * 32 + x) * 4..][..4].to_vec();
        assert_eq!(pixel(0, 0), [255; 4]);
        assert_eq!(pixel(23, 23), [0x16, 0xb8, 0x59, 255]);
    }

    #[test]
    fn asks_about_everything_that_the_user_would_lose() {
        let texts = TrayTexts::default();
        assert_eq!(texts.quit_question(Losses::default()), None);
        let creating = Losses {
            is_creating: true,
            ..Default::default()
        };
        assert_eq!(
            texts.quit_question(creating),
            Some(texts.ask_quit_creating.clone())
        );
        let both = Losses {
            is_restarting: true,
            ..creating
        };
        assert_eq!(
            texts.quit_question(both),
            Some(format!(
                "{}\n\n{}",
                texts.ask_quit_creating, texts.ask_quit_restarting
            ))
        );
    }
}
