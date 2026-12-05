use std::collections::{HashMap, HashSet};
use std::time::Duration;

use iced::widget::row;
use iced::{Element, Task};
use patchbay_core::SecretKind;
use patchbay_core::config::{CommandTemplate, Config, ConfigStore, Server};
use patchbay_core::exec::{ExecEvent, JobId, RunRequest, RunStatus, run_on_server};
use patchbay_core::ssh::{KnownHosts, OutputLine};
use uuid::Uuid;

use crate::message::Message;
use crate::views;

/// Output lines kept per run; older lines are dropped to keep the UI fast.
const MAX_LINES: usize = 5_000;

/// Whole GUI state (Elm architecture: state -> view, message -> update).
#[derive(Default)]
pub struct App {
    pub config: Config,
    pub focused: Option<Uuid>,
    pub selected: HashSet<Uuid>,
    pub error: Option<String>,
    pub known_hosts: Option<KnownHosts>,
    /// Passwords / passphrases entered this session, in memory only
    /// (moves to the OS keyring in phase 4).
    pub secrets: HashMap<Uuid, String>,
    pub run: Option<RunView>,
    pub dialog: Option<Dialog>,
}

/// The run shown in the output pane.
pub struct RunView {
    pub job: JobId,
    pub server: Uuid,
    pub command: Uuid,
    pub phase: RunPhase,
    pub lines: Vec<OutputLine>,
    pub dropped: usize,
}

pub enum RunPhase {
    Connecting,
    Running,
    Done(RunStatus, Duration),
}

impl RunView {
    pub fn is_active(&self) -> bool {
        !matches!(self.phase, RunPhase::Done(..))
    }
}

pub enum Dialog {
    Confirm {
        server: Uuid,
        command: Uuid,
    },
    HostKey {
        server: Uuid,
        command: Uuid,
        fingerprint: String,
        key: String,
    },
    Secret {
        server: Uuid,
        command: Uuid,
        kind: SecretKind,
        input: String,
        retry: bool,
    },
}

impl App {
    pub fn new() -> (Self, Task<Message>) {
        let mut app = Self::default();
        let store = match ConfigStore::default_location() {
            Ok(store) => store,
            Err(e) => {
                app.error = Some(e.to_string());
                return (app, Task::none());
            }
        };
        app.known_hosts = Some(KnownHosts::next_to(store.path()));
        let load = Task::perform(
            async move { store.load().await.map_err(|e| e.to_string()) },
            Message::ConfigLoaded,
        );
        (app, load)
    }

    pub fn server(&self, id: Uuid) -> Option<&Server> {
        self.config.servers.iter().find(|s| s.id == id)
    }

    pub fn command(&self, id: Uuid) -> Option<&CommandTemplate> {
        self.config.commands.iter().find(|c| c.id == id)
    }

    pub fn is_busy(&self) -> bool {
        self.run.as_ref().is_some_and(RunView::is_active)
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::ConfigLoaded(Ok(config)) => {
                self.focused = config.servers.first().map(|s| s.id);
                self.config = config;
            }
            Message::ConfigLoaded(Err(e)) => self.error = Some(e),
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
            Message::RunCommand(command) => {
                let Some(server) = self.focused else {
                    self.error = Some("Select a server first.".into());
                    return Task::none();
                };
                if self.command(command).is_some_and(|c| c.confirm) {
                    self.dialog = Some(Dialog::Confirm { server, command });
                } else {
                    return self.start(server, command);
                }
            }
            Message::ConfirmRun => {
                if let Some(Dialog::Confirm { server, command }) = self.dialog.take() {
                    return self.start(server, command);
                }
            }
            Message::AcceptHostKey => {
                if let Some(Dialog::HostKey {
                    server,
                    command,
                    key,
                    ..
                }) = self.dialog.take()
                {
                    let (Some(s), Some(kh)) = (self.server(server), &self.known_hosts) else {
                        return Task::none();
                    };
                    if let Err(e) = kh.trust(&s.host, s.port, &key) {
                        self.error = Some(format!("Could not save host key: {e}"));
                        return Task::none();
                    }
                    return self.start(server, command);
                }
            }
            Message::SecretChanged(value) => {
                if let Some(Dialog::Secret { input, .. }) = &mut self.dialog {
                    *input = value;
                }
            }
            Message::SubmitSecret => {
                if let Some(Dialog::Secret {
                    server,
                    command,
                    input,
                    ..
                }) = self.dialog.take()
                {
                    self.secrets.insert(server, input);
                    return self.start(server, command);
                }
            }
            Message::CloseDialog => self.dialog = None,
            Message::Exec(event) => self.on_exec(event),
        }
        Task::none()
    }

    fn start(&mut self, server_id: Uuid, command_id: Uuid) -> Task<Message> {
        if self.is_busy() {
            return Task::none();
        }
        let (Some(server), Some(command), Some(known_hosts)) = (
            self.server(server_id).cloned(),
            self.command(command_id).cloned(),
            self.known_hosts.clone(),
        ) else {
            return Task::none();
        };
        self.error = None;
        let job = JobId::new_v4();
        self.run = Some(RunView {
            job,
            server: server_id,
            command: command_id,
            phase: RunPhase::Connecting,
            lines: Vec::new(),
            dropped: 0,
        });
        let req = RunRequest {
            job,
            server,
            command,
            settings: self.config.settings.clone(),
            known_hosts,
            secret: self.secrets.get(&server_id).cloned(),
        };
        Task::run(exec_stream(req), Message::Exec)
    }

    fn on_exec(&mut self, event: ExecEvent) {
        let Some(run) = &mut self.run else { return };
        match event {
            ExecEvent::Connecting { job, .. } if job == run.job => run.phase = RunPhase::Connecting,
            ExecEvent::Started { job, .. } if job == run.job => run.phase = RunPhase::Running,
            ExecEvent::Output { job, line, .. } if job == run.job => {
                run.lines.push(line);
                if run.lines.len() > MAX_LINES {
                    let excess = run.lines.len() - MAX_LINES;
                    run.lines.drain(..excess);
                    run.dropped += excess;
                }
            }
            ExecEvent::Finished {
                job,
                status,
                duration,
                ..
            } if job == run.job => {
                let (server, command) = (run.server, run.command);
                match &status {
                    RunStatus::HostKeyUnknown { fingerprint, key } => {
                        self.dialog = Some(Dialog::HostKey {
                            server,
                            command,
                            fingerprint: fingerprint.clone(),
                            key: key.clone(),
                        });
                    }
                    RunStatus::NeedsSecret(kind) => {
                        self.dialog = Some(Dialog::Secret {
                            server,
                            command,
                            kind: *kind,
                            input: String::new(),
                            retry: false,
                        });
                    }
                    // A cached secret was wrong: forget it and ask again.
                    RunStatus::AuthFailed(_) if self.secrets.remove(&server).is_some() => {
                        let kind = match self.server(server).map(|s| &s.auth) {
                            Some(patchbay_core::config::AuthMethod::Password) => {
                                SecretKind::Password
                            }
                            _ => SecretKind::KeyPassphrase,
                        };
                        self.dialog = Some(Dialog::Secret {
                            server,
                            command,
                            kind,
                            input: String::new(),
                            retry: true,
                        });
                    }
                    _ => {}
                }
                if let Some(run) = &mut self.run {
                    run.phase = RunPhase::Done(status, duration);
                }
            }
            _ => {}
        }
    }

    pub fn view(&self) -> Element<'_, Message> {
        let main = row![
            views::servers::view(self),
            views::commands::view(self),
            views::output::view(self)
        ]
        .spacing(8)
        .padding(8);
        match &self.dialog {
            Some(dialog) => views::dialog::modal(main, views::dialog::view(self, dialog)),
            None => main.into(),
        }
    }
}

/// Runs one request and yields its events as a stream for `Task::run`.
fn exec_stream(req: RunRequest) -> impl futures::Stream<Item = ExecEvent> {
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
        futures::join!(run_on_server(req, tx), forward);
    })
}
