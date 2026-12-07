mod book;
mod market_lookup;
mod mock;
mod polymarket_ws;
mod protocol;
mod purplefox;
mod replay;

use axum::{
    Router,
    extract::{
        State,
        ws::{Message, WebSocket, WebSocketUpgrade},
    },
    response::IntoResponse,
    routing::get,
};
use clap::Parser;
use tokio::sync::broadcast::error::RecvError;
use tower_http::cors::CorsLayer;

use book::Hub;

#[derive(Parser)]
#[command(about = "Polymarket 5m Up/Down order book relay")]
struct Cli {
    /// Generate fake books instead of connecting to Polymarket
    #[arg(long)]
    mock: bool,
    #[arg(long, env = "PORT", default_value_t = 8080)]
    port: u16,
    /// Serve the built web app from this directory (production). Unset in dev (Vite serves it).
    #[arg(long, env = "C1000_STATIC")]
    static_dir: Option<std::path::PathBuf>,
    /// purplefox gRPC endpoint for replays (falls back to ~/.purplefox.json `host`)
    #[arg(long, env = "PURPLEFOX_URL")]
    purplefox_url: Option<String>,
    /// purplefox gRPC endpoint for 15m replays (a separate stack; same token)
    #[arg(long, env = "PURPLEFOX_15M_URL")]
    purplefox_15m_url: Option<String>,
    /// purplefox bearer token (falls back to ~/.purplefox.json `token`)
    #[arg(long, env = "PURPLEFOX_TOKEN", hide_env_values = true)]
    purplefox_token: Option<String>,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .init();
    let cli = Cli::parse();
    let hub = Hub::new(cli.mock);

    tokio::spawn(hub.clone().run_throttle());
    if cli.mock {
        tokio::spawn(mock::run(hub.clone()));
    } else {
        tokio::spawn(polymarket_ws::run(hub.clone()));
    }

    let pf = purplefox::Config::resolve(cli.purplefox_url.clone(), cli.purplefox_token.clone());
    let pf15 = purplefox::Config {
        url: cli.purplefox_15m_url.clone(),
        token: pf.token.clone(),
    };
    if !cli.mock {
        let show =
            |c: &purplefox::Config| c.url.clone().unwrap_or_else(|| "<not configured>".into());
        tracing::info!("replay sources: 5m {}, 15m {}", show(&pf), show(&pf15));
    }
    let rp = replay::Replay::new(cli.mock, [pf, pf15]);

    let mut app = Router::new()
        .route(
            "/replay",
            get(move |ws: WebSocketUpgrade| {
                let rp = rp.clone();
                async move { ws.on_upgrade(move |s| replay::client(s, rp)) }
            }),
        )
        .route("/ws", get(ws_handler))
        .route("/health", get(|| async { "ok" }))
        .layer(CorsLayer::permissive())
        .with_state(hub);
    if let Some(dir) = &cli.static_dir {
        tracing::info!("serving web app from {}", dir.display());
        app = app.fallback_service(tower_http::services::ServeDir::new(dir));
    }

    let addr = std::net::SocketAddr::from(([0, 0, 0, 0], cli.port));
    tracing::info!("listening on {addr} (mock={})", cli.mock);
    let listener = tokio::net::TcpListener::bind(addr).await?;
    axum::serve(listener, app).await?;
    Ok(())
}

async fn ws_handler(ws: WebSocketUpgrade, State(hub): State<Hub>) -> impl IntoResponse {
    ws.on_upgrade(move |s| client(s, hub))
}

async fn client(mut sock: WebSocket, hub: Hub) {
    // Subscribe before building the snapshot so nothing is missed.
    let mut rx = hub.tx.subscribe();
    for m in [hub.status_msg(), hub.snapshot_msg()] {
        if sock.send(Message::Text(m.into())).await.is_err() {
            return;
        }
    }
    loop {
        tokio::select! {
            r = rx.recv() => match r {
                Ok(m) => if sock.send(Message::Text(m.into())).await.is_err() { return },
                Err(RecvError::Lagged(_)) => {
                    // Slow client: resync with a full snapshot.
                    if sock.send(Message::Text(hub.snapshot_msg().into())).await.is_err() { return }
                }
                Err(RecvError::Closed) => return,
            },
            m = sock.recv() => match m {
                None | Some(Err(_)) | Some(Ok(Message::Close(_))) => return,
                _ => {}
            },
        }
    }
}
