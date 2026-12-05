use patchbay_core::config::Config;
use patchbay_core::exec::ExecEvent;
use uuid::Uuid;

#[derive(Debug, Clone)]
pub enum Message {
    ConfigLoaded(Result<Config, String>),
    /// Click on a server row: focus it (single-server mode).
    ServerFocused(Uuid),
    /// Checkbox on a server row: add/remove from the broadcast selection.
    ServerToggled(Uuid, bool),
    SelectAll(bool),
    /// Run a predefined command (on the focused server for now).
    RunCommand(Uuid),
    Exec(ExecEvent),

    // Dialogs
    ConfirmRun,
    AcceptHostKey,
    SecretChanged(String),
    SubmitSecret,
    CloseDialog,
}
