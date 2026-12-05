use iced::widget::text_editor;
use patchbay_core::SecretKind;
use patchbay_core::config::Config;
use patchbay_core::exec::{ExecEvent, RunStatus};
use uuid::Uuid;

use crate::app::Tab;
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

    // Job controls
    ShowTab(Tab),
    CancelJob,
    ConfirmCancel,
    RerunFailed,

    // Dialogs
    ConfirmRun,
    AcceptHostKey,
    SecretChanged(String),
    SecretRemember(bool),
    SubmitSecret,
    /// A secret was stored (memory + keyring); retry the server's run.
    SecretStored(Uuid, Result<(), String>),
    CloseDialog,

    // Editors
    EditServer(Option<Uuid>),
    EditCommand(Option<Uuid>),
    ServerForm(ServerFormMsg),
    CommandForm(CommandFormMsg),
}

#[derive(Debug, Clone)]
pub enum ServerFormMsg {
    Name(String),
    Host(String),
    Port(String),
    User(String),
    Auth(AuthKind),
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
    Timeout(String),
    Tags(String),
    Save,
    Delete,
}

/// Secrets typed into a server form, saved together with the server.
pub type NewSecrets = Vec<(SecretKind, String)>;
