use patchbay_core::config::{AuthMethod, ConfigStore};

#[tokio::test]
async fn example_config_parses() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../examples/patchbay.example.toml"
    );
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
}

#[tokio::test]
async fn save_then_load_roundtrips() {
    let dir = std::env::temp_dir().join(format!("patchbay-test-{}", uuid::Uuid::new_v4()));
    let store = ConfigStore::at(dir.join("patchbay.toml"));
    let src = ConfigStore::at(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../examples/patchbay.example.toml"
    ))
    .load()
    .await
    .unwrap();
    store.save(&src).await.unwrap();
    let back = store.load().await.unwrap();
    assert_eq!(back.servers[0].id, src.servers[0].id);
    assert_eq!(back.commands.len(), src.commands.len());
    let _ = std::fs::remove_dir_all(dir);
}
