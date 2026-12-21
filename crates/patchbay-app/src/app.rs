use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use std::sync::Arc;
use std::time::Duration;

use chrono::{DateTime, Utc};
use iced::widget::row;
use iced::{Element, Task};
use patchbay_core::config::commands_file::{self, SharedCommand};
use patchbay_core::config::ssh_config::{self, SshHost};
use patchbay_core::config::{AuthMethod, CommandTemplate, Config, ConfigStore, Server};
use patchbay_core::exec::{
    ExecEvent, JobId, RunRequest, RunStatus, run_job, run_on_server, test_connection,
};
use patchbay_core::history::{self, HistoryStore, JobRecord, JobSummary, ServerRecord};
use patchbay_core::ssh::{KnownHosts, OutputLine, SessionPool};
use patchbay_core::update::Install;
use patchbay_core::{SecretKind, SecretStore};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::forms::{CommandForm, ServerForm, SettingsForm, TestState};
use crate::message::{CommandFormMsg, Message, NewSecrets, ServerFormMsg, SettingsMsg};
use crate::terminal::TerminalText;
use crate::update::{self, Available, CheckState, Phase};
use crate::views;

/// Output lines kept per server; older lines are dropped to keep the UI fast.
const MAX_LINES: usize = 5_000;
/// Lines allowed above [`MAX_LINES`] before trimming.
const TRIM_CHUNK: usize = 500;

/// Whole GUI state (Elm architecture: state -> view, message -> update).
#[derive(Default)]
pub struct App {
    pub config: Config,
    pub focused: Option<Uuid>,
    pub selected: HashSet<Uuid>,
    pub error: Option<String>,
    pub store: Option<ConfigStore>,
    pub known_hosts: Option<KnownHosts>,
    /// Passwords / passphrases: memory + OS keyring.
    pub secrets: Arc<SecretStore>,
    /// Open SSH connections, reused between commands.
    pub pool: Arc<SessionPool>,
    pub history: Option<HistoryStore>,
    /// Short success message (e.g. "Exported to …").
    pub notice: Option<String>,
    /// Light/dark mode of the OS (for the "Follow system" theme).
    pub system_mode: iced::theme::Mode,
    /// Server search in the sidebar.
    pub search: String,
    pub job: Option<JobView>,
    pub dialog: Option<Dialog>,
    /// Host-key / password prompts raised by a running job, shown one after another.
    pub prompts: VecDeque<Dialog>,
    /// The user scrolled the terminal away from the bottom: stop following new output.
    pub output_paused: bool,
    /// Last terminal viewport (offset from top, content height), to tell a user
    /// scroll apart from content that grew.
    pub terminal_viewport: Option<(f32, f32)>,
    /// Open terminal context menu: its top-left corner in window coordinates.
    pub terminal_menu: Option<iced::Point>,
    /// Collapse the "Other commands" section (commands for other tags).
    pub hide_other_commands: bool,
    /// How this copy was installed (decides which package an update downloads).
    pub install: Install,
    /// A newer version, once a check found one.
    pub available: Option<Box<Available>>,
    /// "Check now" in the settings.
    pub update_check: CheckState,
}

/// Terminal scroll position: offset from the top, content and viewport height.
#[derive(Debug, Clone, Copy)]
pub struct TerminalView {
    pub offset: f32,
    pub content: f32,
    pub height: f32,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Follow {
    Keep,
    Pause,
    Resume,
}

/// Decides how a terminal scroll changes "follow the output".
/// `prev` is the last (offset, content height); `paused` the current state.
pub fn follow_after_scroll(prev: Option<(f32, f32)>, now: TerminalView, paused: bool) -> Follow {
    let max = (now.content - now.height).max(0.0);
    if max - now.offset <= 4.0 {
        // Back at the bottom (by the user, or still there while following).
        return if paused { Follow::Resume } else { Follow::Keep };
    }
    // Only a changed offset with unchanged content is the user scrolling. Content that
    // grew alone leaves the offset as it was (or at the end, while following).
    let user_scrolled = prev.is_some_and(|(offset, content)| {
        (offset - now.offset).abs() > 0.5 && (content - now.content).abs() < 0.5
    });
    if user_scrolled && !paused {
        Follow::Pause
    } else {
        Follow::Keep
    }
}

/// Id of the output terminal's scrollable.
pub fn terminal_id() -> iced::widget::Id {
    iced::widget::Id::new("terminal")
}

/// The job shown in the output pane: one command on one or more servers.
pub struct JobView {
    pub id: JobId,
    pub started_at: DateTime<Utc>,
    pub command: Uuid,
    /// Snapshot of the command, so the view stays right if it is edited or deleted.
    pub command_name: String,
    pub script: String,
    pub sudo: bool,
    /// Servers in display order.
    pub servers: Vec<Uuid>,
    /// Name and host of each server at the time the job ran.
    pub labels: HashMap<Uuid, (String, String)>,
    pub runs: HashMap<Uuid, ServerRun>,
    pub tab: Tab,
    pub cancel: CancellationToken,
    /// Loaded from history: nothing runs, nothing is saved again.
    pub from_history: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Summary,
    Server(Uuid),
}

#[derive(Default)]
pub struct ServerRun {
    pub phase: RunPhase,
    pub lines: Vec<OutputLine>,
    pub dropped: usize,
    /// The same lines as selectable text for the terminal view.
    pub text: TerminalText,
}

impl ServerRun {
    fn push(&mut self, line: OutputLine) {
        self.text.push(&line);
        self.lines.push(line);
        // Trim in chunks: rebuilding the text drops the selection, so not per line.
        if self.lines.len() > MAX_LINES + TRIM_CHUNK {
            let excess = self.lines.len() - MAX_LINES;
            self.lines.drain(..excess);
            self.dropped += excess;
            self.text = TerminalText::from_lines(&self.lines);
        }
    }
}

#[derive(Default)]
pub enum RunPhase {
    #[default]
    Queued,
    Connecting,
    Running,
    Done(RunStatus, Duration),
}

impl RunPhase {
    pub fn is_done(&self) -> bool {
        matches!(self, RunPhase::Done(..))
    }
}

impl JobView {
    pub fn label(&self, server: Uuid) -> &str {
        self.labels
            .get(&server)
            .map_or("?", |(name, _)| name.as_str())
    }

    pub fn to_record(&self) -> JobRecord {
        JobRecord {
            id: self.id,
            started_at: self.started_at,
            command_id: self.command,
            command_name: self.command_name.clone(),
            script: self.script.clone(),
            sudo: self.sudo,
            servers: self
                .servers
                .iter()
                .map(|id| {
                    let run = &self.runs[id];
                    let (name, host) = self.labels.get(id).cloned().unwrap_or_default();
                    let (status, duration) = match &run.phase {
                        RunPhase::Done(s, d) => (Some(s.clone()), *d),
                        _ => (None, Duration::ZERO),
                    };
                    ServerRecord {
                        id: *id,
                        name,
                        host,
                        status,
                        duration,
                        dropped: run.dropped,
                        output: run.lines.clone(),
                    }
                })
                .collect(),
        }
    }

    pub fn from_record(r: JobRecord) -> Self {
        let cancel = CancellationToken::new();
        cancel.cancel();
        let servers: Vec<Uuid> = r.servers.iter().map(|s| s.id).collect();
        Self {
            id: r.id,
            started_at: r.started_at,
            command: r.command_id,
            command_name: r.command_name,
            script: r.script,
            sudo: r.sudo,
            tab: match servers.as_slice() {
                [one] => Tab::Server(*one),
                _ => Tab::Summary,
            },
            labels: r
                .servers
                .iter()
                .map(|s| (s.id, (s.name.clone(), s.host.clone())))
                .collect(),
            runs: r
                .servers
                .into_iter()
                .map(|s| {
                    let phase = match s.status {
                        Some(st) => RunPhase::Done(st, s.duration),
                        None => RunPhase::Done(
                            RunStatus::Failed {
                                error: "did not finish".into(),
                            },
                            s.duration,
                        ),
                    };
                    (
                        s.id,
                        ServerRun {
                            phase,
                            text: TerminalText::from_lines(&s.output),
                            lines: s.output,
                            dropped: s.dropped,
                        },
                    )
                })
                .collect(),
            servers,
            cancel,
            from_history: true,
        }
    }

    pub fn is_active(&self) -> bool {
        self.runs.values().any(|r| !r.phase.is_done())
    }

    pub fn is_broadcast(&self) -> bool {
        self.servers.len() > 1
    }

    /// Servers whose run ended in anything but success.
    pub fn unsuccessful(&self) -> Vec<Uuid> {
        self.servers
            .iter()
            .copied()
            .filter(|s| {
                matches!(&self.runs[s].phase, RunPhase::Done(st, _) if *st != RunStatus::Success)
            })
            .collect()
    }
}

pub enum Dialog {
    Confirm {
        command: Uuid,
        servers: Vec<Uuid>,
        /// Selected servers the command does not apply to (tags).
        skipped: Vec<Uuid>,
    },
    ConfirmCancel,
    HostKey {
        server: Uuid,
        fingerprint: String,
        key: String,
    },
    Secret {
        server: Uuid,
        kind: SecretKind,
        input: String,
        retry: bool,
        remember: bool,
    },
    ServerForm(Box<ServerForm>),
    CommandForm(Box<CommandForm>),
    History(Vec<JobSummary>),
    Import(Vec<ImportRow>),
    /// Commands from a JSON file, to pick which to import.
    ImportCommands(Vec<CommandImportRow>),
    Settings(Box<SettingsForm>),
    /// New version: notes, "Update now" (state in [`App::available`]).
    Update,
    /// What changed up to the running version.
    Changelog(Vec<crate::update::Notes>),
}

/// A command from an imported file.
pub struct CommandImportRow {
    pub command: SharedCommand,
    pub selected: bool,
    /// Why it can't be imported (already there, twice in the file).
    pub blocked: Option<String>,
}

/// Rows for the import dialog: commands already in the list (or repeated in the file)
/// are shown but can't be selected.
pub fn command_import_rows(
    existing: &[CommandTemplate],
    commands: Vec<SharedCommand>,
) -> Vec<CommandImportRow> {
    let mut earlier: Vec<CommandTemplate> = vec![];
    commands
        .into_iter()
        .map(|command| {
            let blocked = command.conflict(existing).or_else(|| {
                command
                    .conflict(&earlier)
                    .map(|_| "twice in the file".to_string())
            });
            if blocked.is_none() {
                earlier.push(command.clone().into_template());
            }
            CommandImportRow {
                selected: blocked.is_none(),
                blocked,
                command,
            }
        })
        .collect()
}

/// A host from ~/.ssh/config in the import dialog.
pub struct ImportRow {
    pub host: SshHost,
    pub selected: bool,
    /// Why it can't be imported (already added, needs a jump host).
    pub blocked: Option<String>,
}

impl App {
    pub fn new() -> (Self, Task<Message>) {
        let mut app = Self {
            install: Install::detect(),
            ..Self::default()
        };
        let store = match ConfigStore::default_location() {
            Ok(store) => store,
            Err(e) => {
                app.error = Some(e.to_string());
                return (app, Task::none());
            }
        };
        app.known_hosts = Some(KnownHosts::next_to(store.path()));
        app.store = Some(store.clone());
        match HistoryStore::default_location(store.path()) {
            Ok(h) => app.history = Some(h),
            Err(e) => tracing::warn!(error = %e, "no history location"),
        }
        let load = Task::perform(
            async move { store.load().await.map_err(|e| e.to_string()) },
            Message::ConfigLoaded,
        );
        let mode = iced::system::theme().map(Message::SystemTheme);
        #[cfg(feature = "screenshot")]
        if crate::dev::enabled() {
            return (app, Task::batch([load, mode, crate::dev::start()]));
        }
        (app, Task::batch([load, mode]))
    }

    pub fn server(&self, id: Uuid) -> Option<&Server> {
        self.config.servers.iter().find(|s| s.id == id)
    }

    pub fn server_name(&self, id: Uuid) -> &str {
        self.server(id).map_or("?", |s| s.name.as_str())
    }

    pub fn command(&self, id: Uuid) -> Option<&CommandTemplate> {
        self.config.commands.iter().find(|c| c.id == id)
    }

    /// All tags used by any server, sorted.
    pub fn tags(&self) -> BTreeSet<&str> {
        self.config
            .servers
            .iter()
            .flat_map(|s| s.tags.iter().map(String::as_str))
            .collect()
    }

    /// The server run shown in the terminal (a server tab is open).
    pub fn shown_run(&self) -> Option<&ServerRun> {
        let job = self.job.as_ref()?;
        match job.tab {
            Tab::Server(id) => job.runs.get(&id),
            Tab::Summary => None,
        }
    }

    pub fn is_busy(&self) -> bool {
        self.job.as_ref().is_some_and(JobView::is_active)
    }

    /// Servers a command will run on: the checked ones, or else the focused one.
    pub fn targets(&self) -> Vec<&Server> {
        if self.selected.is_empty() {
            self.focused
                .and_then(|id| self.server(id))
                .into_iter()
                .collect()
        } else {
            self.config
                .servers
                .iter()
                .filter(|s| self.selected.contains(&s.id))
                .collect()
        }
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::ConfigLoaded(Ok(config)) => {
                self.focused = config.servers.first().map(|s| s.id);
                let check = config.settings.check_updates;
                self.config = config;
                #[cfg(feature = "screenshot")]
                if crate::dev::enabled() {
                    return Task::none();
                }
                if check {
                    return update::check(self.install.clone(), false);
                }
            }
            Message::ConfigLoaded(Err(e)) => self.error = Some(e),
            Message::ConfigSaved(Ok(())) => {}
            Message::ConfigSaved(Err(e)) => {
                self.error = Some(format!("Could not save config: {e}"))
            }
            Message::SelectTag(tag) => {
                let ids: Vec<Uuid> = self
                    .config
                    .servers
                    .iter()
                    .filter(|s| s.tags.contains(&tag))
                    .map(|s| s.id)
                    .collect();
                if ids.iter().all(|id| self.selected.contains(id)) {
                    for id in ids {
                        self.selected.remove(&id);
                    }
                } else {
                    self.selected.extend(ids);
                }
            }
            Message::EditServer(id) => {
                // Saving to the keyring is opt-in.
                let remember = false;
                let form = match id.and_then(|id| self.server(id)) {
                    Some(s) => ServerForm::edit(s, remember),
                    None => ServerForm::new(remember),
                };
                self.dialog = Some(Dialog::ServerForm(Box::new(form)));
            }
            Message::EditCommand(id) => {
                let form = match id.and_then(|id| self.command(id)) {
                    Some(c) => CommandForm::edit(c),
                    None => CommandForm::new(),
                };
                self.dialog = Some(Dialog::CommandForm(Box::new(form)));
            }
            Message::ServerForm(msg) => return self.on_server_form(msg),
            Message::PoolTick => {
                let evicted = self.pool.evict_idle();
                if evicted > 0 {
                    tracing::debug!(evicted, "closed idle connections");
                }
            }
            Message::HistorySaved(Err(e)) => {
                tracing::warn!(error = %e, "could not save history");
            }
            Message::HistorySaved(Ok(())) => {}
            Message::ShowHistory => {
                let Some(history) = self.history.clone() else {
                    return Task::none();
                };
                return Task::perform(
                    async move { history.list().await.map_err(|e| e.to_string()) },
                    Message::HistoryLoaded,
                );
            }
            Message::HistoryLoaded(Ok(list)) => self.dialog = Some(Dialog::History(list)),
            Message::HistoryLoaded(Err(e)) => self.error = Some(format!("History: {e}")),
            Message::OpenHistory(path) => {
                self.dialog = None;
                return Task::perform(
                    async move { history::load(&path).await.map_err(|e| e.to_string()) },
                    Message::HistoryOpened,
                );
            }
            Message::HistoryOpened(Ok(record)) => {
                if self.is_busy() {
                    self.error = Some("Wait until the running command has finished.".into());
                } else {
                    self.notice = None;
                    self.job = Some(JobView::from_record(record));
                    return self.follow_output();
                }
            }
            Message::HistoryOpened(Err(e)) => self.error = Some(format!("History: {e}")),
            Message::CopyOutput => {
                self.terminal_menu = None;
                if let Some(text) = self.output_text() {
                    self.notice = Some("Output copied to the clipboard.".into());
                    return iced::clipboard::write(text);
                }
            }
            Message::ExportOutput => {
                let Some(job) = &self.job else {
                    return Task::none();
                };
                let text = job.to_record().to_text();
                let name = format!(
                    "patchbay-{}-{}.txt",
                    job.started_at
                        .with_timezone(&chrono::Local)
                        .format("%Y%m%d-%H%M%S"),
                    slug(&job.command_name)
                );
                return Task::perform(
                    async move {
                        let Some(file) = rfd::AsyncFileDialog::new()
                            .set_file_name(name)
                            .add_filter("Text", &["txt"])
                            .save_file()
                            .await
                        else {
                            return Ok(None);
                        };
                        let path = file.path().to_path_buf();
                        tokio::fs::write(&path, text)
                            .await
                            .map_err(|e| e.to_string())?;
                        Ok(Some(path))
                    },
                    Message::Exported,
                );
            }
            Message::Exported(Ok(Some(path))) => {
                self.notice = Some(format!("Exported to {}", path.display()));
            }
            Message::Exported(Ok(None)) => {}
            Message::Exported(Err(e)) => self.error = Some(format!("Export failed: {e}")),
            Message::ImportSshConfig => {
                let Some(path) =
                    directories::BaseDirs::new().map(|d| d.home_dir().join(".ssh").join("config"))
                else {
                    return Task::none();
                };
                return Task::perform(
                    async move {
                        ssh_config::read(&path)
                            .await
                            .map_err(|e| format!("{}: {e}", path.display()))
                    },
                    Message::SshConfigLoaded,
                );
            }
            Message::SshConfigLoaded(Ok(hosts)) => {
                let rows = hosts.into_iter().map(|h| self.import_row(h)).collect();
                self.dialog = Some(Dialog::Import(rows));
            }
            Message::SshConfigLoaded(Err(e)) => self.error = Some(format!("Import: {e}")),
            Message::ImportToggle(i, on) => {
                if let Some(Dialog::Import(rows)) = &mut self.dialog
                    && let Some(row) = rows.get_mut(i)
                    && row.blocked.is_none()
                {
                    row.selected = on;
                }
            }
            Message::ExportCommands => {
                if self.config.commands.is_empty() {
                    return Task::none();
                }
                let json = commands_file::export(&self.config.commands);
                let name = format!(
                    "patchbay-commands-{}.json",
                    chrono::Local::now().format("%Y%m%d")
                );
                return Task::perform(
                    async move {
                        let Some(file) = rfd::AsyncFileDialog::new()
                            .set_title("Export commands")
                            .set_file_name(name)
                            .add_filter("JSON", &["json"])
                            .save_file()
                            .await
                        else {
                            return Ok(None);
                        };
                        let path = file.path().to_path_buf();
                        tokio::fs::write(&path, json)
                            .await
                            .map_err(|e| e.to_string())?;
                        Ok(Some(path))
                    },
                    Message::Exported,
                );
            }
            Message::ImportCommands => {
                return Task::perform(
                    async {
                        let Some(file) = rfd::AsyncFileDialog::new()
                            .set_title("Import commands")
                            .add_filter("JSON", &["json"])
                            .pick_file()
                            .await
                        else {
                            return Ok(None);
                        };
                        let path = file.path().to_path_buf();
                        let json = tokio::fs::read_to_string(&path)
                            .await
                            .map_err(|e| format!("{}: {e}", path.display()))?;
                        commands_file::parse(&json)
                            .map(Some)
                            .map_err(|e| format!("{}: {e}", path.display()))
                    },
                    Message::CommandsFileLoaded,
                );
            }
            Message::CommandsFileLoaded(Ok(Some(commands))) => {
                let rows = command_import_rows(&self.config.commands, commands);
                self.dialog = Some(Dialog::ImportCommands(rows));
            }
            Message::CommandsFileLoaded(Ok(None)) => {}
            Message::CommandsFileLoaded(Err(e)) => {
                self.error = Some(format!("Import failed: {e}"));
            }
            Message::CommandImportToggle(i, on) => {
                if let Some(Dialog::ImportCommands(rows)) = &mut self.dialog
                    && let Some(row) = rows.get_mut(i)
                    && row.blocked.is_none()
                {
                    row.selected = on;
                }
            }
            Message::CommandImportAll(on) => {
                if let Some(Dialog::ImportCommands(rows)) = &mut self.dialog {
                    for row in rows.iter_mut().filter(|r| r.blocked.is_none()) {
                        row.selected = on;
                    }
                }
            }
            Message::CommandImportConfirm => {
                if let Some(Dialog::ImportCommands(rows)) = self.dialog.take() {
                    let mut added = 0;
                    for row in rows
                        .into_iter()
                        .filter(|r| r.selected && r.blocked.is_none())
                    {
                        self.config.commands.push(row.command.into_template());
                        added += 1;
                    }
                    self.notice = Some(match added {
                        1 => "Imported 1 command.".to_string(),
                        n => format!("Imported {n} commands."),
                    });
                    return Task::batch([self.save_config(), self.next_prompt()]);
                }
            }
            Message::ImportConfirm => {
                if let Some(Dialog::Import(rows)) = self.dialog.take() {
                    let user = default_user();
                    for row in rows
                        .into_iter()
                        .filter(|r| r.selected && r.blocked.is_none())
                    {
                        let h = row.host;
                        self.config.servers.push(Server {
                            id: Uuid::new_v4(),
                            name: h.alias,
                            host: h.hostname,
                            port: h.port.unwrap_or(22),
                            user: h.user.unwrap_or_else(|| user.clone()),
                            auth: match h.identity_file {
                                Some(path) => AuthMethod::KeyFile { path },
                                None => AuthMethod::Agent,
                            },
                            tags: vec![],
                        });
                    }
                    if self.focused.is_none() {
                        self.focused = self.config.servers.first().map(|s| s.id);
                    }
                    return Task::batch([self.save_config(), self.next_prompt()]);
                }
            }
            Message::Shortcut(shortcut) => return self.on_shortcut(shortcut),
            Message::Search(q) => self.search = q,
            Message::SystemTheme(mode) => self.system_mode = mode,
            Message::OpenSettings => {
                self.dialog = Some(Dialog::Settings(Box::new(SettingsForm::new(&self.config))));
            }
            Message::Settings(msg) => return self.on_settings(msg),
            Message::UpdateChecked { manual, result } => {
                return self.on_update_checked(manual, result);
            }
            Message::CheckForUpdates => {
                self.update_check = CheckState::Checking;
                return update::check(self.install.clone(), true);
            }
            Message::ShowChangelog => {
                if self.dialog.is_none() {
                    self.dialog = Some(Dialog::Changelog(update::changelog()));
                }
            }
            Message::ShowUpdate => {
                if matches!(self.dialog, Some(Dialog::Changelog(_))) {
                    self.dialog = None;
                }
                if self.available.is_some() && self.dialog.is_none() {
                    self.dialog = Some(Dialog::Update);
                }
            }
            Message::InstallUpdate => {
                let busy = self.is_busy();
                let Some(a) = self.available.as_deref_mut() else {
                    return Task::none();
                };
                if a.in_progress() || busy {
                    return Task::none();
                }
                if a.update.asset.is_none() {
                    let page = a.update.page.clone();
                    return self.update(Message::OpenUrl(page));
                }
                a.phase = Phase::Downloading {
                    done: 0,
                    total: None,
                };
                return update::download(a.update.clone(), &self.install);
            }
            Message::UpdateProgress((done, total)) => {
                if let Some(a) = self.available.as_deref_mut()
                    && matches!(a.phase, Phase::Downloading { .. })
                {
                    a.phase = Phase::Downloading { done, total };
                }
            }
            Message::UpdateDownloaded(result) => {
                let Some(a) = self.available.as_deref_mut() else {
                    return Task::none();
                };
                match result {
                    Ok(package) => {
                        a.phase = Phase::Installing;
                        // Show the dialog again: polkit/UAC may ask for a password.
                        if self.dialog.is_none() {
                            self.dialog = Some(Dialog::Update);
                        }
                        return update::install(self.install.clone(), package);
                    }
                    Err(e) => a.phase = Phase::Failed(e),
                }
            }
            Message::UpdateInstalled(Ok(())) => return iced::exit(),
            Message::UpdateInstalled(Err(e)) => {
                if let Some(a) = self.available.as_deref_mut() {
                    a.phase = Phase::Failed(e);
                }
            }
            Message::OpenUrl(url) => {
                if let Err(e) = open::that_detached(&url) {
                    self.error = Some(format!("Could not open {url}: {e}"));
                }
            }
            #[cfg(feature = "screenshot")]
            Message::DevScene => {
                if let Ok(theme) = std::env::var("PATCHBAY_THEME") {
                    self.config.appearance.theme = theme;
                }
                if let Ok(accent) = std::env::var("PATCHBAY_ACCENT") {
                    self.config.appearance.accent = Some(accent);
                }
                return crate::dev::scene(self);
            }
            #[cfg(feature = "screenshot")]
            Message::DevShot(shot) => return crate::dev::save(&shot),
            #[cfg(feature = "screenshot")]
            Message::DevSnapEnd(id) => return iced::widget::operation::snap_to_end(id),
            #[cfg(feature = "screenshot")]
            Message::DevPause => {
                self.output_paused = true;
                return iced::widget::operation::scroll_to(
                    terminal_id(),
                    iced::widget::operation::AbsoluteOffset { x: 0.0, y: 0.0 },
                );
            }
            Message::CommandForm(msg) => return self.on_command_form(msg),
            Message::ServerFocused(id) => self.focused = Some(id),
            Message::ServerToggled(id, on) => {
                if on {
                    self.selected.insert(id);
                } else {
                    self.selected.remove(&id);
                }
            }
            Message::SelectAll(on) => {
                self.selected = if on {
                    self.config.servers.iter().map(|s| s.id).collect()
                } else {
                    HashSet::new()
                };
            }
            Message::RunCommand(command) => return self.request_run(command),
            Message::ConfirmRun => {
                if let Some(Dialog::Confirm {
                    command, servers, ..
                }) = self.dialog.take()
                {
                    return self.start_job(command, servers);
                }
            }
            Message::ShowTab(tab) => {
                self.terminal_menu = None;
                if let Some(job) = &mut self.job {
                    job.tab = tab;
                }
                return self.follow_output();
            }
            Message::FollowOutput => return self.follow_output(),
            Message::TerminalAction(server, action) => {
                if let Some(run) = self.job.as_mut().and_then(|j| j.runs.get_mut(&server)) {
                    run.text.perform(action);
                }
            }
            Message::TerminalScrolled(viewport) => return self.on_terminal_scroll(viewport),
            Message::TerminalMenu(at, bounds) => {
                self.terminal_menu = Some(crate::terminal::menu_position(at, bounds));
            }
            Message::CloseTerminalMenu => self.terminal_menu = None,
            Message::CopySelection => {
                self.terminal_menu = None;
                if let Some(text) = self.shown_run().and_then(|r| r.text.content.selection()) {
                    return iced::clipboard::write(text);
                }
            }
            Message::CloseJob => {
                if !self.is_busy() {
                    self.job = None;
                    self.terminal_menu = None;
                    self.output_paused = false;
                    self.terminal_viewport = None;
                }
            }
            Message::ToggleOtherCommands => self.hide_other_commands = !self.hide_other_commands,
            Message::CancelJob => {
                if self.is_busy() {
                    self.dialog = Some(Dialog::ConfirmCancel);
                }
            }
            Message::ConfirmCancel => {
                self.dialog = None;
                if let Some(job) = &self.job {
                    job.cancel.cancel();
                }
                // Prompts for a cancelled job are pointless.
                self.prompts.clear();
                return self.next_prompt();
            }
            Message::RerunFailed => {
                if let Some(job) = &self.job
                    && !job.is_active()
                {
                    let command = job.command;
                    let servers: Vec<Uuid> = job
                        .unsuccessful()
                        .into_iter()
                        .filter(|s| self.server(*s).is_some())
                        .collect();
                    if self.command(command).is_none() {
                        self.error = Some("That command no longer exists.".into());
                    } else if !servers.is_empty() {
                        return self.run_or_confirm(command, servers);
                    }
                }
            }
            Message::AcceptHostKey => {
                if let Some(Dialog::HostKey { server, key, .. }) = self.dialog.take() {
                    let (Some(s), Some(kh)) = (self.server(server), &self.known_hosts) else {
                        return self.next_prompt();
                    };
                    if let Err(e) = kh.trust(&s.host, s.port, &key) {
                        self.error = Some(format!("Could not save host key: {e}"));
                        return self.next_prompt();
                    }
                    return Task::batch([self.retry(server), self.next_prompt()]);
                }
            }
            Message::SecretChanged(value) => {
                if let Some(Dialog::Secret { input, .. }) = &mut self.dialog {
                    *input = value;
                }
            }
            Message::SecretRemember(on) => {
                if let Some(Dialog::Secret { remember, .. }) = &mut self.dialog {
                    *remember = on;
                }
            }
            Message::SubmitSecret => {
                if let Some(Dialog::Secret {
                    server,
                    kind,
                    input,
                    remember,
                    ..
                }) = self.dialog.take()
                {
                    let store = self
                        .store_secrets(server, vec![(kind, input)], remember)
                        .map(move |r| Message::SecretStored(server, r));
                    return Task::batch([store, self.next_prompt()]);
                }
            }
            Message::SecretStored(server, result) => {
                if let Err(e) = result {
                    self.error = Some(format!("Could not save to the keyring: {e}"));
                }
                return self.retry(server);
            }
            Message::CloseDialog => {
                // The installer may be waiting for a password: keep the dialog up.
                if matches!(self.dialog, Some(Dialog::Update))
                    && self
                        .available
                        .as_ref()
                        .is_some_and(|a| a.phase == Phase::Installing)
                {
                    return Task::none();
                }
                if matches!(self.dialog, Some(Dialog::Settings(_))) {
                    return self.on_settings(SettingsMsg::Cancel);
                }
                self.dialog = None;
                return self.next_prompt();
            }
            Message::Exec(event) => return self.on_exec(event),
        }
        Task::none()
    }

    fn on_update_checked(
        &mut self,
        manual: bool,
        result: Result<Option<patchbay_core::update::Update>, String>,
    ) -> Task<Message> {
        match result {
            Ok(Some(found)) => {
                if manual {
                    self.update_check = CheckState::Idle;
                }
                let known = self
                    .available
                    .as_ref()
                    .is_some_and(|a| a.update.version == found.version);
                if !known {
                    self.available = Some(Box::new(Available::new(found)));
                }
                // Greet the user once at start; afterwards the badge is the way in.
                if !manual && !known {
                    if self.dialog.is_none() {
                        self.dialog = Some(Dialog::Update);
                    } else {
                        self.prompts.push_back(Dialog::Update);
                    }
                }
            }
            Ok(None) => {
                if manual {
                    self.update_check = CheckState::UpToDate;
                }
            }
            Err(e) => {
                tracing::warn!(error = %e, "update check failed");
                if manual {
                    self.update_check = CheckState::Failed(e);
                }
            }
        }
        Task::none()
    }

    fn request_run(&mut self, command_id: Uuid) -> Task<Message> {
        if self.is_busy() {
            return Task::none();
        }
        let targets = self.targets().iter().map(|s| s.id).collect();
        self.run_or_confirm(command_id, targets)
    }

    /// Starts the command on those `targets` it applies to, after asking if necessary.
    fn run_or_confirm(&mut self, command_id: Uuid, targets: Vec<Uuid>) -> Task<Message> {
        let Some(command) = self.command(command_id) else {
            return Task::none();
        };
        let (servers, skipped): (Vec<&Server>, Vec<&Server>) = targets
            .into_iter()
            .filter_map(|id| self.server(id))
            .partition(|s| command.applies_to(s));
        if servers.is_empty() {
            self.error = Some("This command does not apply to any selected server.".into());
            return Task::none();
        }
        let servers: Vec<Uuid> = servers.iter().map(|s| s.id).collect();
        let skipped: Vec<Uuid> = skipped.iter().map(|s| s.id).collect();

        // Broadcasts and dangerous commands always need a confirmation.
        if command.confirm || servers.len() > 1 {
            self.dialog = Some(Dialog::Confirm {
                command: command_id,
                servers,
                skipped,
            });
            Task::none()
        } else {
            self.start_job(command_id, servers)
        }
    }

    fn request(&self, job: JobId, server: Uuid, command: Uuid) -> Option<RunRequest> {
        Some(RunRequest {
            job,
            server: self.server(server)?.clone(),
            command: self.command(command)?.clone(),
            settings: self.config.settings.clone(),
            known_hosts: self.known_hosts.clone()?,
            secrets: self.secrets.clone(),
            pool: self.pool.clone(),
        })
    }

    #[cfg(feature = "screenshot")]
    pub fn dev_start_job(&mut self, command: Uuid, servers: Vec<Uuid>) -> Task<Message> {
        self.start_job(command, servers)
    }

    /// Scrolls the terminal to the newest output and keeps it there. Snapping sets a
    /// relative offset of 100 %, so the view stays at the bottom while output grows.
    fn follow_output(&mut self) -> Task<Message> {
        self.output_paused = false;
        self.terminal_viewport = None;
        iced::widget::operation::snap_to_end(terminal_id())
    }

    /// Pauses following when the user scrolls up, resumes when they scroll back down.
    fn on_terminal_scroll(
        &mut self,
        viewport: iced::widget::scrollable::Viewport,
    ) -> Task<Message> {
        let now = TerminalView {
            offset: viewport.absolute_offset().y,
            content: viewport.content_bounds().height,
            height: viewport.bounds().height,
        };
        let prev = self.terminal_viewport.replace((now.offset, now.content));
        match follow_after_scroll(prev, now, self.output_paused) {
            Follow::Resume => self.follow_output(),
            Follow::Pause => {
                self.output_paused = true;
                Task::none()
            }
            Follow::Keep => Task::none(),
        }
    }

    fn start_job(&mut self, command: Uuid, servers: Vec<Uuid>) -> Task<Message> {
        let id = JobId::new_v4();
        let requests: Vec<RunRequest> = servers
            .iter()
            .filter_map(|&s| self.request(id, s, command))
            .collect();
        if requests.is_empty() {
            return Task::none();
        }
        self.error = None;
        self.prompts.clear();
        self.notice = None;
        self.output_paused = false;
        self.terminal_viewport = None;
        let cancel = CancellationToken::new();
        let cmd = self.command(command).cloned();
        self.job = Some(JobView {
            id,
            started_at: Utc::now(),
            command,
            command_name: cmd.as_ref().map_or("?".into(), |c| c.name.clone()),
            script: cmd.as_ref().map_or(String::new(), |c| c.script.clone()),
            sudo: cmd.is_some_and(|c| c.sudo),
            tab: if servers.len() > 1 {
                Tab::Summary
            } else {
                Tab::Server(servers[0])
            },
            labels: requests
                .iter()
                .map(|r| (r.server.id, (r.server.name.clone(), r.server.host.clone())))
                .collect(),
            runs: servers.iter().map(|&s| (s, ServerRun::default())).collect(),
            servers,
            cancel: cancel.clone(),
            from_history: false,
        });
        let max_parallel = self.config.settings.max_parallel;
        Task::run(
            event_stream(move |tx| run_job(id, requests, max_parallel, tx, cancel)),
            Message::Exec,
        )
    }

    /// Runs the current job's command again on one server (after a prompt was answered).
    fn retry(&mut self, server: Uuid) -> Task<Message> {
        let Some(job) = &self.job else {
            return Task::none();
        };
        if job.cancel.is_cancelled() || job.from_history {
            return Task::none();
        }
        let (id, command, cancel) = (job.id, job.command, job.cancel.clone());
        let Some(req) = self.request(id, server, command) else {
            return Task::none();
        };
        if let Some(run) = self.job.as_mut().and_then(|j| j.runs.get_mut(&server)) {
            *run = ServerRun::default();
        }
        Task::run(
            event_stream(move |tx| run_on_server(req, tx, cancel)),
            Message::Exec,
        )
    }

    fn next_prompt(&mut self) -> Task<Message> {
        if self.dialog.is_none() {
            self.dialog = self.prompts.pop_front();
        }
        Task::none()
    }

    fn on_exec(&mut self, event: ExecEvent) -> Task<Message> {
        let Some(job) = &mut self.job else {
            return Task::none();
        };
        let (event_job, server) = match &event {
            ExecEvent::Connecting { job, server }
            | ExecEvent::Started { job, server }
            | ExecEvent::Output { job, server, .. }
            | ExecEvent::Finished { job, server, .. } => (*job, *server),
            ExecEvent::JobDone { .. } => return Task::none(),
        };
        if event_job != job.id {
            return Task::none();
        }
        let Some(run) = job.runs.get_mut(&server) else {
            return Task::none();
        };
        match event {
            ExecEvent::Connecting { .. } => run.phase = RunPhase::Connecting,
            ExecEvent::Started { .. } => run.phase = RunPhase::Running,
            ExecEvent::Output { line, .. } => {
                run.push(line);
                if job.tab == Tab::Server(server) && !self.output_paused {
                    return iced::widget::operation::snap_to_end(terminal_id());
                }
            }
            ExecEvent::Finished {
                status, duration, ..
            } => {
                let prompt = self.prompt_for(server, &status);
                if let Some(job) = &mut self.job
                    && let Some(run) = job.runs.get_mut(&server)
                {
                    run.phase = RunPhase::Done(status, duration);
                }
                let save = self.save_history();
                if let Some(p) = prompt {
                    self.prompts.push_back(p);
                    return Task::batch([save, self.next_prompt()]);
                }
                return save;
            }
            ExecEvent::JobDone { .. } => {}
        }
        Task::none()
    }

    /// The dialog a finished run needs before it can be retried, if any.
    fn prompt_for(&mut self, server: Uuid, status: &RunStatus) -> Option<Dialog> {
        if self.job.as_ref()?.cancel.is_cancelled() {
            return None;
        }
        let secret = |kind, retry| Dialog::Secret {
            server,
            kind,
            input: String::new(),
            retry,
            remember: false,
        };
        match status {
            RunStatus::HostKeyUnknown { fingerprint, key } => Some(Dialog::HostKey {
                server,
                fingerprint: fingerprint.clone(),
                key: key.clone(),
            }),
            RunStatus::NeedsSecret { kind } => Some(secret(*kind, false)),
            RunStatus::SecretRejected { kind } => Some(secret(*kind, true)),
            _ => None,
        }
    }

    /// Stores secrets (keyring access blocks, so it runs off the UI thread).
    fn store_secrets(
        &self,
        server: Uuid,
        secrets: NewSecrets,
        remember: bool,
    ) -> Task<Result<(), String>> {
        let store = self.secrets.clone();
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || {
                    secrets
                        .into_iter()
                        .try_for_each(|(kind, value)| store.set(server, kind, value, remember))
                })
                .await
                .map_err(|e| e.to_string())?
            },
            |r| r,
        )
    }

    fn save_config(&self) -> Task<Message> {
        let Some(store) = self.store.clone() else {
            return Task::none();
        };
        let config = self.config.clone();
        Task::perform(
            async move { store.save(&config).await.map_err(|e| e.to_string()) },
            Message::ConfigSaved,
        )
    }

    fn on_server_form(&mut self, msg: ServerFormMsg) -> Task<Message> {
        let Some(Dialog::ServerForm(form)) = &mut self.dialog else {
            return Task::none();
        };
        match msg {
            ServerFormMsg::Name(v) => form.name = v,
            ServerFormMsg::Host(v) => form.host = v,
            ServerFormMsg::Port(v) => form.port = v,
            ServerFormMsg::User(v) => form.user = v,
            ServerFormMsg::Auth(v) => form.auth = v,
            ServerFormMsg::KeyPath(v) => form.key_path = v,
            ServerFormMsg::Tags(v) => form.tags = v,
            ServerFormMsg::Secret(v) => form.secret = v,
            ServerFormMsg::SudoPassword(v) => form.sudo_password = v,
            ServerFormMsg::Remember(v) => form.remember = v,
            ServerFormMsg::Test => {
                let server = match form.to_server(&self.config) {
                    Ok(s) => s,
                    Err(errors) => {
                        form.errors = errors;
                        return Task::none();
                    }
                };
                form.errors.clear();
                form.test = TestState::Running;
                // A password typed into the form is tried without storing it yet.
                let secrets = match (form.auth.secret(), form.secret.is_empty()) {
                    (Some(kind), false) => {
                        let tmp = SecretStore::memory_only();
                        let _ = tmp.set(server.id, kind, form.secret.clone(), false);
                        Arc::new(tmp)
                    }
                    _ => self.secrets.clone(),
                };
                let (Some(known_hosts), settings) =
                    (self.known_hosts.clone(), self.config.settings.clone())
                else {
                    return Task::none();
                };
                let id = server.id;
                return Task::perform(
                    test_connection(server, settings, known_hosts, secrets),
                    move |status| Message::ServerForm(ServerFormMsg::TestDone(id, status)),
                );
            }
            ServerFormMsg::TestDone(id, status) => {
                if form.id == id {
                    form.test = TestState::Done(status);
                }
            }
            ServerFormMsg::TrustKey => {
                if let TestState::Done(RunStatus::HostKeyUnknown { key, .. }) = &form.test
                    && let Some(kh) = &self.known_hosts
                {
                    let port = form.port.trim().parse().unwrap_or(22);
                    if let Err(e) = kh.trust(form.host.trim(), port, key) {
                        form.errors = vec![format!("Could not save host key: {e}")];
                        return Task::none();
                    }
                    return self.on_server_form(ServerFormMsg::Test);
                }
            }
            ServerFormMsg::Save => {
                let server = match form.to_server(&self.config) {
                    Ok(s) => s,
                    Err(errors) => {
                        form.errors = errors;
                        return Task::none();
                    }
                };
                let mut new_secrets = vec![];
                if let (Some(kind), false) = (form.auth.secret(), form.secret.is_empty()) {
                    new_secrets.push((kind, form.secret.clone()));
                }
                if !form.sudo_password.is_empty() {
                    new_secrets.push((SecretKind::SudoPassword, form.sudo_password.clone()));
                }
                let remember = form.remember;
                let id = server.id;
                match self.config.servers.iter_mut().find(|s| s.id == id) {
                    Some(existing) => *existing = server,
                    None => self.config.servers.push(server),
                }
                if self.focused.is_none() {
                    self.focused = Some(id);
                }
                self.dialog = None;
                let store = self
                    .store_secrets(id, new_secrets, remember)
                    .map(|r| Message::ConfigSaved(r.map_err(|e| format!("keyring: {e}"))));
                return Task::batch([self.save_config(), store, self.next_prompt()]);
            }
            ServerFormMsg::Delete => {
                if !form.confirm_delete {
                    form.confirm_delete = true;
                    return Task::none();
                }
                let id = form.id;
                self.config.servers.retain(|s| s.id != id);
                self.selected.remove(&id);
                if self.focused == Some(id) {
                    self.focused = self.config.servers.first().map(|s| s.id);
                }
                self.dialog = None;
                let secrets = self.secrets.clone();
                let forget = Task::perform(
                    async move {
                        let _ =
                            tokio::task::spawn_blocking(move || secrets.forget_server(id)).await;
                    },
                    |()| Message::ConfigSaved(Ok(())),
                );
                let pool = self.pool.clone();
                let drop_conn = Task::perform(async move { pool.invalidate(id).await }, |()| {
                    Message::ConfigSaved(Ok(()))
                });
                return Task::batch([self.save_config(), forget, drop_conn, self.next_prompt()]);
            }
        }
        Task::none()
    }

    fn on_command_form(&mut self, msg: CommandFormMsg) -> Task<Message> {
        let Some(Dialog::CommandForm(form)) = &mut self.dialog else {
            return Task::none();
        };
        match msg {
            CommandFormMsg::Name(v) => form.name = v,
            CommandFormMsg::Description(v) => form.description = v,
            CommandFormMsg::Script(action) => form.script.perform(action),
            CommandFormMsg::Sudo(v) => form.sudo = v,
            CommandFormMsg::Confirm(v) => form.confirm = v,
            CommandFormMsg::Timeout(v) => form.timeout = v,
            CommandFormMsg::Tags(v) => form.only_tags = v,
            CommandFormMsg::Save => {
                let command = match form.to_command(&self.config) {
                    Ok(c) => c,
                    Err(errors) => {
                        form.errors = errors;
                        return Task::none();
                    }
                };
                match self.config.commands.iter_mut().find(|c| c.id == command.id) {
                    Some(existing) => *existing = command,
                    None => self.config.commands.push(command),
                }
                self.dialog = None;
                return Task::batch([self.save_config(), self.next_prompt()]);
            }
            CommandFormMsg::Delete => {
                if !form.confirm_delete {
                    form.confirm_delete = true;
                    return Task::none();
                }
                let id = form.id;
                self.config.commands.retain(|c| c.id != id);
                self.dialog = None;
                return Task::batch([self.save_config(), self.next_prompt()]);
            }
        }
        Task::none()
    }

    fn on_settings(&mut self, msg: SettingsMsg) -> Task<Message> {
        let Some(Dialog::Settings(form)) = &mut self.dialog else {
            return Task::none();
        };
        let look = &mut self.config.appearance;
        match msg {
            // Appearance: live preview, reverted on cancel.
            SettingsMsg::Theme(id) => look.theme = id,
            SettingsMsg::Accent(accent) => look.accent = accent,
            SettingsMsg::Scale(scale) => look.scale = scale,
            SettingsMsg::MaxParallel(v) => form.max_parallel = v,
            SettingsMsg::ConnectTimeout(v) => form.connect_timeout = v,
            SettingsMsg::CommandTimeout(v) => form.command_timeout = v,
            SettingsMsg::CheckUpdates(on) => form.check_updates = on,
            SettingsMsg::Cancel => {
                *look = form.original.clone();
                self.dialog = None;
                return self.next_prompt();
            }
            SettingsMsg::Save => match form.to_settings() {
                Ok(settings) => {
                    self.config.settings = settings;
                    self.dialog = None;
                    return Task::batch([self.save_config(), self.next_prompt()]);
                }
                Err(errors) => form.errors = errors,
            },
        }
        Task::none()
    }

    pub fn theme(&self) -> iced::Theme {
        crate::theme::resolve(&self.config.appearance, self.system_mode)
    }

    pub fn scale_factor(&self) -> f32 {
        self.config.appearance.scale.clamp(0.75, 1.5)
    }

    fn save_history(&self) -> Task<Message> {
        let (Some(job), Some(history)) = (&self.job, self.history.clone()) else {
            return Task::none();
        };
        if job.from_history || job.is_active() {
            return Task::none();
        }
        let record = job.to_record();
        Task::perform(
            async move {
                history
                    .save(&record)
                    .await
                    .map(|_| ())
                    .map_err(|e| e.to_string())
            },
            Message::HistorySaved,
        )
    }

    /// Text for "Copy": the shown server's output, or the whole job on the summary tab.
    fn output_text(&self) -> Option<String> {
        let job = self.job.as_ref()?;
        Some(match job.tab {
            Tab::Summary => job.to_record().to_text(),
            Tab::Server(id) => job
                .runs
                .get(&id)?
                .lines
                .iter()
                .fold(String::new(), |mut t, l| {
                    match l {
                        OutputLine::Stdout(s) | OutputLine::Stderr(s) => t.push_str(s),
                    }
                    t.push('\n');
                    t
                }),
        })
    }

    fn import_row(&self, host: SshHost) -> ImportRow {
        let user = host.user.clone().unwrap_or_else(default_user);
        let port = host.port.unwrap_or(22);
        let blocked = if self.config.servers.iter().any(|s| {
            s.name.eq_ignore_ascii_case(&host.alias)
                || (s.host == host.hostname && s.port == port && s.user == user)
        }) {
            Some("already added".to_string())
        } else {
            host.proxy_jump
                .as_ref()
                .map(|j| format!("needs jump host {j} (not supported yet)"))
        };
        ImportRow {
            selected: blocked.is_none(),
            blocked,
            host,
        }
    }

    fn on_shortcut(&mut self, shortcut: Shortcut) -> Task<Message> {
        match (shortcut, &self.dialog) {
            (Shortcut::Escape, Some(Dialog::ConfirmCancel)) => self.update(Message::CloseDialog),
            (Shortcut::Escape, Some(_)) => self.update(Message::CloseDialog),
            (Shortcut::Enter, Some(Dialog::Confirm { .. })) => self.update(Message::ConfirmRun),
            (Shortcut::Enter, Some(Dialog::ConfirmCancel)) => self.update(Message::ConfirmCancel),
            (Shortcut::Enter, Some(Dialog::Import(_))) => self.update(Message::ImportConfirm),
            (Shortcut::Enter, Some(Dialog::ImportCommands(_))) => {
                self.update(Message::CommandImportConfirm)
            }
            (_, Some(_)) => Task::none(),
            (Shortcut::SelectAll, None) => self.update(Message::SelectAll(true)),
            (Shortcut::SelectNone, None) => self.update(Message::SelectAll(false)),
            (Shortcut::NewServer, None) => self.update(Message::EditServer(None)),
            (Shortcut::NewCommand, None) => self.update(Message::EditCommand(None)),
            (Shortcut::History, None) => self.update(Message::ShowHistory),
            (Shortcut::Copy, None) => self.update(Message::CopyOutput),
            (Shortcut::Export, None) => self.update(Message::ExportOutput),
            (Shortcut::Settings, None) => self.update(Message::OpenSettings),
            (Shortcut::Escape, None) if self.terminal_menu.is_some() => {
                self.update(Message::CloseTerminalMenu)
            }
            (Shortcut::Escape, None) if self.is_busy() => self.update(Message::CancelJob),
            _ => Task::none(),
        }
    }

    pub fn subscription(&self) -> iced::Subscription<Message> {
        iced::Subscription::batch([
            iced::time::every(Duration::from_secs(30)).map(|_| Message::PoolTick),
            iced::keyboard::listen().filter_map(shortcut),
            iced::system::theme_changes().map(Message::SystemTheme),
        ])
    }

    pub fn view(&self) -> Element<'_, Message> {
        let divider = || {
            iced::widget::container(iced::widget::Space::new())
                .width(1)
                .height(iced::Length::Fill)
                .style(|t: &iced::Theme| iced::widget::container::Style {
                    background: Some(crate::style::line(t).into()),
                    ..Default::default()
                })
        };
        let main = iced::widget::container(row![
            views::servers::view(self),
            divider(),
            views::commands::view(self),
            divider(),
            views::output::view(self)
        ])
        .width(iced::Length::Fill)
        .height(iced::Length::Fill)
        .style(crate::style::app_background);
        match (&self.dialog, self.terminal_menu) {
            (Some(dialog), _) => views::dialog::modal(main, views::dialog::view(self, dialog)),
            (None, Some(at)) => views::output::with_context_menu(self, main, at),
            (None, None) => main.into(),
        }
    }
}

/// Turns a core function that reports through an mpsc sender into a stream for `Task::run`.
fn event_stream<F, Fut>(run: F) -> impl futures::Stream<Item = ExecEvent>
where
    F: FnOnce(tokio::sync::mpsc::Sender<ExecEvent>) -> Fut + Send + 'static,
    Fut: Future<Output = ()> + Send + 'static,
{
    iced::stream::channel(256, async move |mut output| {
        use futures::SinkExt;
        let (tx, mut rx) = tokio::sync::mpsc::channel(256);
        let forward = async {
            while let Some(event) = rx.recv().await {
                if output.send(event).await.is_err() {
                    break;
                }
            }
        };
        futures::join!(run(tx), forward);
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shortcut {
    Escape,
    Enter,
    SelectAll,
    SelectNone,
    NewServer,
    NewCommand,
    History,
    Copy,
    Export,
    Settings,
}

/// Keyboard shortcuts (only keys no focused widget used).
fn shortcut(event: iced::keyboard::Event) -> Option<Message> {
    use iced::keyboard::{Event, Key, key::Named};
    let Event::KeyPressed { key, modifiers, .. } = event else {
        return None;
    };
    let s = match key.as_ref() {
        Key::Named(Named::Escape) => Shortcut::Escape,
        Key::Named(Named::Enter) => Shortcut::Enter,
        Key::Character(c) if modifiers.command() => match (c, modifiers.shift()) {
            ("a", false) => Shortcut::SelectAll,
            ("a" | "A", true) => Shortcut::SelectNone,
            ("n", false) => Shortcut::NewServer,
            ("n" | "N", true) => Shortcut::NewCommand,
            ("h", _) => Shortcut::History,
            ("c" | "C", true) => Shortcut::Copy,
            ("e", _) => Shortcut::Export,
            (",", _) => Shortcut::Settings,
            _ => return None,
        },
        _ => return None,
    };
    Some(Message::Shortcut(s))
}

fn default_user() -> String {
    std::env::var("USER")
        .or_else(|_| std::env::var("USERNAME"))
        .unwrap_or_default()
}

/// "Upgrade (apt)" -> "upgrade-apt" for file names.
fn slug(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    out.trim_matches('-').to_string()
}

#[cfg(test)]
mod import_tests {
    use super::*;

    fn shared(name: &str, script: &str) -> SharedCommand {
        SharedCommand {
            name: name.into(),
            description: String::new(),
            script: script.into(),
            sudo: false,
            confirm: false,
            timeout_secs: None,
            only_tags: vec![],
        }
    }

    #[test]
    fn existing_and_repeated_commands_are_blocked() {
        let existing = [shared("Uptime", "uptime").into_template()];
        let rows = command_import_rows(
            &existing,
            vec![
                shared("uptime", "uptime -p"),
                shared("Upgrade", "apt-get -y upgrade"),
                shared("Upgrade", "dnf -y upgrade"),
                shared("Disk", "df -h"),
            ],
        );
        let state: Vec<_> = rows
            .iter()
            .map(|r| (r.selected, r.blocked.as_deref()))
            .collect();
        assert_eq!(
            state,
            [
                (false, Some("already in your commands")),
                (true, None),
                (false, Some("twice in the file")),
                (true, None),
            ]
        );
    }

    #[test]
    fn confirm_adds_only_selected_importable_commands() {
        let mut app = App::default();
        app.config
            .commands
            .push(shared("Uptime", "uptime").into_template());
        let rows = command_import_rows(
            &app.config.commands,
            vec![
                shared("Uptime", "uptime"),
                shared("Disk", "df -h"),
                shared("Memory", "free -h"),
            ],
        );
        app.dialog = Some(Dialog::ImportCommands(rows));
        let _ = app.update(Message::CommandImportToggle(0, true)); // blocked: ignored
        let _ = app.update(Message::CommandImportToggle(2, false));
        let _ = app.update(Message::CommandImportConfirm);
        let names: Vec<_> = app
            .config
            .commands
            .iter()
            .map(|c| c.name.as_str())
            .collect();
        assert_eq!(names, ["Uptime", "Disk"]);
        assert!(app.dialog.is_none());
        assert_eq!(app.notice.as_deref(), Some("Imported 1 command."));
    }
}

#[cfg(test)]
mod pane_tests {
    use super::*;
    use patchbay_core::history::{JobRecord, ServerRecord};

    fn finished_job() -> JobView {
        let server = Uuid::new_v4();
        JobView::from_record(JobRecord {
            id: JobId::new_v4(),
            started_at: Utc::now(),
            command_id: Uuid::new_v4(),
            command_name: "Uptime".into(),
            script: "uptime".into(),
            sudo: false,
            servers: vec![ServerRecord {
                id: server,
                name: "web".into(),
                host: "web".into(),
                status: Some(RunStatus::Success),
                duration: Duration::from_secs(1),
                dropped: 0,
                output: vec![OutputLine::Stdout("up 3 days".into())],
            }],
        })
    }

    #[test]
    fn close_job_clears_the_pane_unless_it_runs() {
        let mut app = App {
            job: Some(finished_job()),
            terminal_menu: Some(iced::Point::ORIGIN),
            ..App::default()
        };
        let _ = app.update(Message::CloseJob);
        assert!(app.job.is_none() && app.terminal_menu.is_none());

        let mut running = finished_job();
        for run in running.runs.values_mut() {
            run.phase = RunPhase::Running;
        }
        app.job = Some(running);
        let _ = app.update(Message::CloseJob);
        assert!(app.job.is_some(), "a running job stays visible");
    }

    /// "Re-run on unsuccessful" for a job that failed on `servers` servers.
    fn rerun(confirm: bool, servers: usize) -> App {
        let command = CommandTemplate {
            id: Uuid::new_v4(),
            name: "x".into(),
            description: String::new(),
            script: "x".into(),
            sudo: false,
            confirm,
            timeout_secs: None,
            only_tags: vec![],
        };
        let mut app = App::default();
        let mut job = finished_job();
        job.command = command.id;
        job.runs.clear();
        job.servers.clear();
        for i in 0..servers {
            let server = Server {
                id: Uuid::new_v4(),
                name: format!("s{i}"),
                host: "h".into(),
                port: 22,
                user: "u".into(),
                auth: Default::default(),
                tags: vec![],
            };
            let run = ServerRun {
                phase: RunPhase::Done(RunStatus::ExitCode { code: 1 }, Duration::ZERO),
                ..ServerRun::default()
            };
            job.servers.push(server.id);
            job.runs.insert(server.id, run);
            app.config.servers.push(server);
        }
        app.config.commands.push(command);
        app.job = Some(job);
        let _ = app.update(Message::RerunFailed);
        app
    }

    #[test]
    fn rerun_asks_like_a_first_run() {
        let asks = |app: &App| matches!(&app.dialog, Some(Dialog::Confirm { .. }));
        assert!(asks(&rerun(true, 1)), "confirm = true");
        assert!(asks(&rerun(false, 2)), "several servers");
        assert!(!asks(&rerun(false, 1)), "harmless, one server");
    }

    #[test]
    fn keyring_is_opt_in() {
        let mut app = App::default();
        let _ = app.update(Message::EditServer(None));
        assert!(matches!(&app.dialog, Some(Dialog::ServerForm(f)) if !f.remember));
    }

    #[test]
    fn selecting_text_does_not_pause_following() {
        let job = finished_job();
        let server = job.servers[0];
        let mut app = App {
            job: Some(job),
            ..App::default()
        };
        let _ = app.update(Message::TerminalAction(
            server,
            iced::widget::text_editor::Action::SelectAll,
        ));
        assert!(app.shown_run().is_some_and(|r| r.text.has_selection()));
        assert!(!app.output_paused);
    }
}

#[cfg(test)]
mod follow_tests {
    use super::{Follow, TerminalView, follow_after_scroll};

    fn view(offset: f32, content: f32) -> TerminalView {
        TerminalView {
            offset,
            content,
            height: 400.0,
        }
    }

    #[test]
    fn stays_following_at_the_bottom() {
        let r = follow_after_scroll(Some((600.0, 1000.0)), view(618.0, 1018.0), false);
        assert_eq!(r, Follow::Keep);
    }

    #[test]
    fn growing_content_alone_does_not_pause() {
        // Fresh terminal still at the top before the first snap: content grew, offset 0.
        let r = follow_after_scroll(Some((0.0, 500.0)), view(0.0, 900.0), false);
        assert_eq!(r, Follow::Keep);
        assert_eq!(
            follow_after_scroll(None, view(0.0, 900.0), false),
            Follow::Keep
        );
    }

    #[test]
    fn scrolling_up_pauses() {
        let r = follow_after_scroll(Some((600.0, 1000.0)), view(450.0, 1000.0), false);
        assert_eq!(r, Follow::Pause);
    }

    #[test]
    fn paused_view_stays_while_output_grows() {
        let r = follow_after_scroll(Some((450.0, 1000.0)), view(450.0, 1200.0), true);
        assert_eq!(r, Follow::Keep);
    }

    #[test]
    fn scrolling_back_to_the_bottom_resumes() {
        let r = follow_after_scroll(Some((700.0, 1200.0)), view(798.0, 1200.0), true);
        assert_eq!(r, Follow::Resume);
    }
}
