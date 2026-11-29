//! Headless ZonDock hub: `zondock-hub`. The Tauri app will embed the same `serve`.

use hub_core::{config, Store};

#[tokio::main]
async fn main() {
    if let Err(e) = run().await {
        eprintln!("zondock-hub: {e}");
        std::process::exit(1);
    }
}

async fn run() -> Result<(), Box<dyn std::error::Error>> {
    let cfg = config::load_or_create()?;
    let store = Store::open(&config::dir().join("zondock.db"))?;
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", cfg.port))
        .await
        .map_err(|e| {
            format!(
                "cannot listen on 127.0.0.1:{} ({e}); is another hub running?",
                cfg.port
            )
        })?;
    eprintln!("zondock-hub listening on 127.0.0.1:{}", cfg.port);
    hub_api::serve(listener, hub_api::Hub::new(store, cfg.token, cfg.port)).await?;
    Ok(())
}
