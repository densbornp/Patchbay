//! Authentication: turns an [`AuthMethod`] into a logged-in session.
//!
//! * `agent`    – every identity of the running ssh-agent (Pageant / OpenSSH agent on Windows)
//! * `key_file` – private key file; encrypted keys need a passphrase
//! * `password` – password authentication
//!
//! Missing secrets are reported as [`Error::SecretRequired`]; the caller asks the
//! user and retries. Secrets are never written to disk by this module.

use std::path::PathBuf;
use std::sync::Arc;

use russh::client::{Handle, Handler};
use russh::keys::agent::AgentIdentity;
use russh::keys::agent::client::AgentClient;
use russh::keys::{PrivateKeyWithHashAlg, load_secret_key};

use crate::config::{AuthMethod, Server};
use crate::{Error, Result, SecretKind};

pub async fn authenticate<H: Handler>(
    handle: &mut Handle<H>,
    server: &Server,
    secret: Option<&str>,
) -> Result<()> {
    let fail = |reason: String| Error::Auth {
        user: server.user.clone(),
        host: server.host.clone(),
        reason,
    };
    let ok = match &server.auth {
        AuthMethod::Agent => agent(handle, &server.user).await.map_err(fail)?,
        AuthMethod::KeyFile { path } => {
            let path = expand_tilde(path);
            let key = match load_secret_key(&path, secret) {
                Ok(key) => key,
                Err(russh::keys::Error::KeyIsEncrypted) if secret.is_none() => {
                    return Err(Error::SecretRequired {
                        kind: SecretKind::KeyPassphrase,
                    });
                }
                // Most likely a wrong passphrase.
                Err(e) if secret.is_some() => return Err(fail(format!("{}: {e}", path.display()))),
                Err(e) => return Err(Error::Key(format!("{}: {e}", path.display()))),
            };
            let hash = handle.best_supported_rsa_hash().await?.flatten();
            handle
                .authenticate_publickey(
                    &server.user,
                    PrivateKeyWithHashAlg::new(Arc::new(key), hash),
                )
                .await?
                .success()
        }
        AuthMethod::Password => {
            let Some(password) = secret else {
                return Err(Error::SecretRequired {
                    kind: SecretKind::Password,
                });
            };
            handle
                .authenticate_password(&server.user, password)
                .await?
                .success()
        }
    };
    if ok {
        Ok(())
    } else {
        Err(fail("rejected by server".into()))
    }
}

/// Tries every key the agent holds. Returns `Ok(false)` if none was accepted.
async fn agent<H: Handler>(handle: &mut Handle<H>, user: &str) -> Result<bool, String> {
    let mut agent = connect_agent().await?;
    let identities = agent
        .request_identities()
        .await
        .map_err(|e| format!("ssh-agent: {e}"))?;
    if identities.is_empty() {
        return Err("ssh-agent holds no keys (run `ssh-add`)".into());
    }
    let hash = handle
        .best_supported_rsa_hash()
        .await
        .map_err(|e| e.to_string())?
        .flatten();
    for identity in identities {
        let AgentIdentity::PublicKey { key, .. } = identity else {
            continue; // certificates: not supported yet
        };
        match handle
            .authenticate_publickey_with(user, key, hash, &mut agent)
            .await
        {
            Ok(r) if r.success() => return Ok(true),
            Ok(_) => {}
            Err(e) => tracing::debug!(error = %e, "agent key rejected"),
        }
    }
    Ok(false)
}

#[cfg(unix)]
async fn connect_agent()
-> Result<AgentClient<Box<dyn russh::keys::agent::client::AgentStream + Send + Unpin>>, String> {
    AgentClient::connect_env()
        .await
        .map(AgentClient::dynamic)
        .map_err(|e| format!("no ssh-agent reachable ({e})"))
}

#[cfg(windows)]
async fn connect_agent()
-> Result<AgentClient<Box<dyn russh::keys::agent::client::AgentStream + Send + Unpin>>, String> {
    // Windows' built-in OpenSSH agent first, then PuTTY's Pageant.
    if let Ok(a) = AgentClient::connect_named_pipe(r"\\.\pipe\openssh-ssh-agent").await {
        return Ok(a.dynamic());
    }
    AgentClient::connect_pageant()
        .await
        .map(AgentClient::dynamic)
        .map_err(|e| format!("no ssh-agent or Pageant reachable ({e})"))
}

pub fn expand_tilde(path: &str) -> PathBuf {
    if let Some(rest) = path.strip_prefix("~/").or_else(|| path.strip_prefix("~\\"))
        && let Some(dirs) = directories::BaseDirs::new()
    {
        return dirs.home_dir().join(rest);
    }
    PathBuf::from(path)
}
