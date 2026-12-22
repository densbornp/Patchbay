use std::path::PathBuf;

use patchbay_core::config::{AuthMethod, Config, ConfigStore};

const EXAMPLE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../examples/patchbay.example.toml"
);

/// Copy of the example config in a fresh temp dir (loading may write to it).
fn example_copy() -> (PathBuf, PathBuf) {
    let dir = std::env::temp_dir().join(format!("patchbay-test-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("patchbay.toml");
    std::fs::copy(EXAMPLE, &path).unwrap();
    (dir, path)
}

#[tokio::test]
async fn example_config_parses() {
    let (dir, path) = example_copy();
    let cfg = ConfigStore::at(path)
        .load()
        .await
        .expect("example config should parse");
    assert_eq!(cfg.servers.len(), 2);
    assert_eq!(cfg.servers[1].port, 2222);
    assert!(matches!(cfg.servers[1].auth, AuthMethod::KeyFile { .. }));
    let apt = &cfg.commands[0];
    assert!(apt.applies_to(&cfg.servers[0]));
    assert!(!apt.applies_to(&cfg.servers[1]));
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn save_then_load_roundtrips() {
    let (dir, path) = example_copy();
    let src = ConfigStore::at(&path).load().await.unwrap();
    let store = ConfigStore::at(dir.join("other.toml"));
    store.save(&src).await.unwrap();
    let back = store.load().await.unwrap();
    assert_eq!(back.servers[0].id, src.servers[0].id);
    assert_eq!(back.commands.len(), src.commands.len());
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn ids_are_assigned_once_and_backup_kept() {
    let (dir, path) = example_copy();
    let original = std::fs::read_to_string(&path).unwrap();
    let store = ConfigStore::at(&path);
    let first = store.load().await.unwrap();
    let second = store.load().await.unwrap();
    assert_eq!(
        first.servers[0].id, second.servers[0].id,
        "ids must be stable"
    );
    assert_eq!(first.commands[2].id, second.commands[2].id);
    // The hand-written original is kept.
    assert_eq!(
        std::fs::read_to_string(store.backup_path()).unwrap(),
        original
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn first_start_has_the_example_commands() {
    let dir = std::env::temp_dir().join(format!("patchbay-test-{}", uuid::Uuid::new_v4()));
    let store = ConfigStore::at(dir.join("patchbay.toml"));
    let cfg = store.load().await.unwrap();
    assert!(cfg.servers.is_empty());
    let summary: Vec<_> = cfg
        .commands
        .iter()
        .map(|c| {
            (
                c.name.as_str(),
                c.script.as_str(),
                c.sudo,
                c.only_tags.clone(),
            )
        })
        .collect();
    assert_eq!(
        summary,
        [
            (
                "Update Debian based servers",
                "export DEBIAN_FRONTEND=noninteractive && apt-get update && \
             apt-get -o Dpkg::Options::=--force-confdef -o Dpkg::Options::=--force-confold \
             upgrade -y --with-new-pkgs && apt-get autoremove -y",
                true,
                vec!["debian".to_string()]
            ),
            (
                "Update Fedora based servers",
                "dnf upgrade --refresh -y && \
             if command -v flatpak >/dev/null; then flatpak update -y; fi && \
             { dnf needs-restarting || true; }",
                true,
                vec!["fedora".to_string()]
            ),
        ]
    );

    // Deleting them sticks: once the file exists, nothing is added again.
    let mut emptied = cfg.clone();
    emptied.commands.clear();
    store.save(&emptied).await.unwrap();
    assert!(store.load().await.unwrap().commands.is_empty());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn jump_hosts_are_resolved_outermost_first() {
    let mut config: Config = toml::from_str(
        "[[server]]\nname = \"a\"\nhost = \"a\"\nuser = \"u\"\n\
         [[server]]\nname = \"b\"\nhost = \"b\"\nuser = \"u\"\n\
         [[server]]\nname = \"c\"\nhost = \"c\"\nuser = \"u\"\n",
    )
    .unwrap();
    let id = |c: &Config, i: usize| Some(c.servers[i].id);
    config.servers[2].jump_host = id(&config, 1);
    config.servers[1].jump_host = id(&config, 0);
    let names = |c: &Config, i: usize| -> Result<Vec<String>, String> {
        let chain = c.jump_hosts(&c.servers[i])?;
        Ok(chain.into_iter().map(|s| s.name).collect())
    };
    assert_eq!(names(&config, 2).unwrap(), ["a", "b"]);
    assert!(names(&config, 0).unwrap().is_empty());

    config.servers[0].jump_host = id(&config, 2);
    assert!(names(&config, 2).unwrap_err().contains("loop"));
    config.servers.remove(0);
    assert!(names(&config, 1).unwrap_err().contains("no longer exists"));
}
