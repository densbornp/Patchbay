use std::collections::{HashMap, HashSet, VecDeque};
use std::time::Duration;

use iced::widget::row;
use iced::{Element, Task};
use patchbay_core::SecretKind;
use patchbay_core::config::{AuthMethod, CommandTemplate, Config, ConfigStore, Server};
use patchbay_core::exec::{ExecEvent, JobId, RunRequest, RunStatus, run_job, run_on_server};
use patchbay_core::ssh::{KnownHosts, OutputLine};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::message::Message;
use crate::views;

/// Output lines kept per server; older lines are dropped to keep the UI fast.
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
    pub job: Option<JobView>,
    pub dialog: Option<Dialog>,
    /// Host-key / password prompts raised by a running job, shown one after another.
    pub prompts: VecDeque<Dialog>,
}

/// The job shown in the output pane: one command on one or more servers.
pub struct JobView {
    pub id: JobId,
    pub command: Uuid,
    /// Servers in display order.
    pub servers: Vec<Uuid>,
    pub runs: HashMap<Uuid, ServerRun>,
    pub tab: Tab,
    pub cancel: CancellationToken,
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

    pub fn server_name(&self, id: Uuid) -> &str {
        self.server(id).map_or("?", |s| s.name.as_str())
    }

    pub fn command(&self, id: Uuid) -> Option<&CommandTemplate> {
        self.config.commands.iter().find(|c| c.id == id)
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
                if let Some(job) = &mut self.job {
                    job.tab = tab;
                }
            }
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
                    let (command, servers) = (job.command, job.unsuccessful());
                    if !servers.is_empty() {
                        return self.start_job(command, servers);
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
            Message::SubmitSecret => {
                if let Some(Dialog::Secret { server, input, .. }) = self.dialog.take() {
                    self.secrets.insert(server, input);
                    return Task::batch([self.retry(server), self.next_prompt()]);
                }
            }
            Message::CloseDialog => {
                self.dialog = None;
                return self.next_prompt();
            }
            Message::Exec(event) => return self.on_exec(event),
        }
        Task::none()
    }

    fn request_run(&mut self, command_id: Uuid) -> Task<Message> {
        if self.is_busy() {
            return Task::none();
        }
        let Some(command) = self.command(command_id) else {
            return Task::none();
        };
        let (servers, skipped): (Vec<&Server>, Vec<&Server>) = self
            .targets()
            .into_iter()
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
            secret: self.secrets.get(&server).cloned(),
        })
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
        let cancel = CancellationToken::new();
        self.job = Some(JobView {
            id,
            command,
            tab: if servers.len() > 1 {
                Tab::Summary
            } else {
                Tab::Server(servers[0])
            },
            runs: servers.iter().map(|&s| (s, ServerRun::default())).collect(),
            servers,
            cancel: cancel.clone(),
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
        if job.cancel.is_cancelled() {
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
                run.lines.push(line);
                if run.lines.len() > MAX_LINES {
                    let excess = run.lines.len() - MAX_LINES;
                    run.lines.drain(..excess);
                    run.dropped += excess;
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
                if let Some(p) = prompt {
                    self.prompts.push_back(p);
                    return self.next_prompt();
                }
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
        match status {
            RunStatus::HostKeyUnknown { fingerprint, key } => Some(Dialog::HostKey {
                server,
                fingerprint: fingerprint.clone(),
                key: key.clone(),
            }),
            RunStatus::NeedsSecret(kind) => Some(Dialog::Secret {
                server,
                kind: *kind,
                input: String::new(),
                retry: false,
            }),
            // A cached secret was wrong: forget it and ask again.
            RunStatus::AuthFailed(_) if self.secrets.remove(&server).is_some() => {
                let kind = match self.server(server).map(|s| &s.auth) {
                    Some(AuthMethod::Password) => SecretKind::Password,
                    _ => SecretKind::KeyPassphrase,
                };
                Some(Dialog::Secret {
                    server,
                    kind,
                    input: String::new(),
                    retry: true,
                })
            }
            _ => None,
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
