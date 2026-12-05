use std::collections::HashSet;

use iced::widget::row;
use iced::{Element, Task};
use patchbay_core::config::{Config, ConfigStore};
use uuid::Uuid;

use crate::message::Message;
use crate::views;

/// Whole GUI state (Elm architecture: state -> view, message -> update).
#[derive(Default)]
pub struct App {
    pub config: Config,
    pub focused: Option<Uuid>,
    pub selected: HashSet<Uuid>,
    pub error: Option<String>,
}

impl App {
    pub fn new() -> (Self, Task<Message>) {
        let load = Task::perform(
            async {
                let store = ConfigStore::default_location().map_err(|e| e.to_string())?;
                store.load().await.map_err(|e| e.to_string())
            },
            Message::ConfigLoaded,
        );
        (Self::default(), load)
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::ConfigLoaded(Ok(config)) => self.config = config,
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
            Message::RunCommand(_id) => { /* phase 3: hand to Executor */ }
            Message::Exec(_event) => { /* phase 3: append to output panes */ }
        }
        Task::none()
    }

    pub fn view(&self) -> Element<'_, Message> {
        row![
            views::servers::view(self),
            views::commands::view(self),
            views::output::view(self)
        ]
        .spacing(8)
        .padding(8)
        .into()
    }
}
