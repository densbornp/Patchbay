use crate::Result;
use crate::config::Server;

/// One authenticated SSH connection to a server. Cheap to keep open so that
/// several commands can be run without reconnecting.
pub struct Session {
    pub server: Server,
    // handle: russh::client::Handle<Client>,  (phase 2)
}

/// A line of remote output.
#[derive(Debug, Clone)]
pub enum OutputLine {
    Stdout(String),
    Stderr(String),
}

impl Session {
    pub async fn connect(server: &Server) -> Result<Self> {
        let _ = server;
        todo!("phase 2: TCP connect, host-key check, authenticate")
    }

    /// Runs `script` in a new channel, sending each output line to `out`.
    /// Returns the remote exit status.
    pub async fn exec(
        &self,
        script: &str,
        out: tokio::sync::mpsc::Sender<OutputLine>,
    ) -> Result<u32> {
        let _ = (script, out);
        todo!("phase 2: open channel, exec, stream stdout/stderr, collect exit status")
    }

    pub async fn disconnect(self) -> Result<()> {
        Ok(())
    }
}
