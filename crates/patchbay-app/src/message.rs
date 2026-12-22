use iced::widget::text_editor;
use patchbay_core::SecretKind;
use patchbay_core::config::Config;
use patchbay_core::config::commands_file::SharedCommand;
use patchbay_core::exec::{ExecEvent, RunStatus};
use uuid::Uuid;

use std::path::PathBuf;

use patchbay_core::config::ssh_config::SshHost;
use patchbay_core::history::{JobRecord, JobSummary};
use patchbay_core::status::StatusMap;
use patchbay_core::update::{Progress, Update};

use crate::app::{Shortcut, Tab};
use crate::forms::AuthKind;

#[derive(Debug, Clone)]
pub enum Message {
    ConfigLoaded(Result<Config, String>),
    ConfigSaved(Result<(), String>),
    /// Click on a server row: focus it (single-server mode).
    ServerFocused(Uuid),
    /// Checkbox on a server row: add/remove from the broadcast selection.
    ServerToggled(Uuid, bool),
    SelectAll(bool),
    /// Select all servers with this tag (or deselect them if all already are).
    SelectTag(String),
    /// Run a predefined command on the current targets.
    RunCommand(Uuid),
    Exec(ExecEvent),

    // Server status
    StatusLoaded(StatusMap),
    StatusSaved(Result<(), String>),
    /// Check the selected servers (or all) for updates.
    CheckServers,
    SelectNeedingUpdates,
    /// Restart the servers that need it (asks first).
    RestartNeeded,
    /// Right panel: server status (`true`) or the job's output.
    ShowOverview(bool),

    // Job controls
    ShowTab(Tab),
    /// The output terminal was scrolled (by the user or because output arrived).
    TerminalScrolled(iced::widget::scrollable::Viewport),
    /// Selecting / clicking in a server's output (edits are ignored).
    TerminalAction(Uuid, text_editor::Action),
    /// Right click in the terminal: pointer and terminal bounds (window coordinates).
    TerminalMenu(iced::Point, iced::Rectangle),
    CloseTerminalMenu,
    /// Copy the selected output text (context menu).
    CopySelection,
    /// Close the job shown on the right (finished or from history).
    CloseJob,
    /// Jump to the newest output and keep following it.
    FollowOutput,
    /// Show/hide the commands that don't apply to the current servers.
    ToggleOtherCommands,
    CancelJob,
    ConfirmCancel,
    RerunFailed,

    // Dialogs
    ConfirmRun,
    /// Confirm dialog: one server first, stop if one fails.
    SetCareful(bool),
    AcceptHostKey,
    SecretChanged(String),
    SecretRemember(bool),
    SubmitSecret,
    /// A secret was stored (memory + keyring); retry the server's run.
    SecretStored(Vec<Uuid>, Result<(), String>),
    CloseDialog,

    // Editors
    EditServer(Option<Uuid>),
    EditCommand(Option<Uuid>),
    ServerForm(ServerFormMsg),
    CommandForm(CommandFormMsg),

    // Connections, history, export, import
    PoolTick,
    HistorySaved(Result<(), String>),
    ShowHistory,
    HistoryLoaded(Result<Vec<JobSummary>, String>),
    OpenHistory(PathBuf),
    HistoryOpened(Result<JobRecord, String>),
    CopyOutput,
    ExportOutput,
    Exported(Result<Option<PathBuf>, String>),
    ImportSshConfig,
    SshConfigLoaded(Result<Vec<SshHost>, String>),
    ImportToggle(usize, bool),
    ImportConfirm,
    /// Save all commands to a JSON file.
    ExportCommands,
    /// Pick a JSON file and show its commands for import.
    ImportCommands,
    CommandsFileLoaded(Result<Option<Vec<SharedCommand>>, String>),
    CommandImportToggle(usize, bool),
    CommandImportAll(bool),
    CommandImportConfirm,
    Shortcut(Shortcut),

    // Look
    Search(String),
    SystemTheme(iced::theme::Mode),
    OpenSettings,
    Settings(SettingsMsg),

    // Self-update
    /// Result of an update check; `manual` = "Check now" in the settings.
    UpdateChecked {
        manual: bool,
        result: Result<Option<Update>, String>,
    },
    CheckForUpdates,
    /// Open the update dialog (badge).
    ShowUpdate,
    InstallUpdate,
    UpdateProgress(Progress),
    UpdateDownloaded(Result<PathBuf, String>),
    /// Installed and the new version started: quit.
    UpdateInstalled(Result<(), String>),
    OpenUrl(String),
    /// Version in the sidebar footer: show the changelog.
    ShowChangelog,

    #[cfg(feature = "screenshot")]
    DevScene,
    #[cfg(feature = "screenshot")]
    DevShot(iced::window::Screenshot),
    #[cfg(feature = "screenshot")]
    DevPause,
    #[cfg(feature = "screenshot")]
    DevSnapEnd(&'static str),
}

#[derive(Debug, Clone)]
pub enum SettingsMsg {
    Theme(String),
    Accent(Option<String>),
    Scale(f32),
    MaxParallel(String),
    ConnectTimeout(String),
    CommandTimeout(String),
    RestartTimeout(String),
    CheckUpdates(bool),
    ServerCheck(u64),
    Save,
    Cancel,
}

#[derive(Debug, Clone)]
pub enum ServerFormMsg {
    Name(String),
    Host(String),
    Port(String),
    User(String),
    Auth(AuthKind),
    JumpHost(Option<Uuid>),
    KeyPath(String),
    Tags(String),
    Secret(String),
    SudoPassword(String),
    Remember(bool),
    Test,
    TestDone(Uuid, RunStatus),
    TrustKey,
    Save,
    Delete,
}

#[derive(Debug, Clone)]
pub enum CommandFormMsg {
    Name(String),
    Description(String),
    Script(text_editor::Action),
    Sudo(bool),
    Confirm(bool),
    WaitForRestart(bool),
    Timeout(String),
    Tags(String),
    Save,
    Delete,
}

/// Secrets typed into a server form, saved together with the server.
pub type NewSecrets = Vec<(SecretKind, String)>;
