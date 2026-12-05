use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use std::sync::Arc;
use std::time::Duration;

use iced::widget::row;
use iced::{Element, Task};
use patchbay_core::config::{CommandTemplate, Config, ConfigStore, Server};
use patchbay_core::exec::{
    ExecEvent, JobId, RunRequest, RunStatus, run_job, run_on_server, test_connection,
};
use patchbay_core::ssh::{KnownHosts, OutputLine};
use patchbay_core::{SecretKind, SecretStore};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::forms::{CommandForm, ServerForm, TestState};
use crate::message::{CommandFormMsg, Message, NewSecrets, ServerFormMsg};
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
    pub store: Option<ConfigStore>,
    pub known_hosts: Option<KnownHosts>,
    /// Passwords / passphrases: memory + OS keyring.
    pub secrets: Arc<SecretStore>,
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
        remember: bool,
    },
    ServerForm(Box<ServerForm>),
    CommandForm(Box<CommandForm>),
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
        app.store = Some(store.clone());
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

    /// All tags used by any server, sorted.
    pub fn tags(&self) -> BTreeSet<&str> {
        self.config
            .servers
            .iter()
            .flat_map(|s| s.tags.iter().map(String::as_str))
            .collect()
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
                let remember = self.secrets.keyring_available();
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
            secrets: self.secrets.clone(),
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
        let secret = |kind, retry| Dialog::Secret {
            server,
            kind,
            input: String::new(),
            retry,
            remember: self.secrets.keyring_available(),
        };
        match status {
            RunStatus::HostKeyUnknown { fingerprint, key } => Some(Dialog::HostKey {
                server,
                fingerprint: fingerprint.clone(),
                key: key.clone(),
            }),
            RunStatus::NeedsSecret(kind) => Some(secret(*kind, false)),
            RunStatus::SecretRejected(kind) => Some(secret(*kind, true)),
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
                return Task::batch([self.save_config(), forget, self.next_prompt()]);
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
