//! purplefox gRPC client (history store): config, lazy connection, and fetching rounds/replays.
use std::path::Path;

use anyhow::{Context, Result};
use futures_util::StreamExt;
use tonic::codec::CompressionEncoding;
use tonic::service::interceptor::InterceptedService;
use tonic::transport::{Channel, ClientTlsConfig, Endpoint};
use tonic::{Request, Status, metadata::MetadataValue};

pub mod pb {
    tonic::include_proto!("purplefox.v1");
}

use pb::purplefox_client::PurplefoxClient;

pub type Grpc = PurplefoxClient<InterceptedService<Channel, Auth>>;

#[derive(Clone)]
pub struct Auth(Option<MetadataValue<tonic::metadata::Ascii>>);

impl tonic::service::Interceptor for Auth {
    fn call(&mut self, mut req: Request<()>) -> Result<Request<()>, Status> {
        if let Some(v) = &self.0 {
            req.metadata_mut().insert("authorization", v.clone());
        }
        Ok(req)
    }
}

/// Where purplefox lives. `Debug` deliberately omits the token.
#[derive(Clone, Default)]
pub struct Config {
    pub url: Option<String>,
    pub token: Option<String>,
}

impl std::fmt::Debug for Config {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Config")
            .field("url", &self.url)
            .field("token", &self.token.as_ref().map(|_| "<set>"))
            .finish()
    }
}

#[derive(serde::Deserialize, Default)]
struct FileConfig {
    host: Option<String>,
    token: Option<String>,
}

impl Config {
    /// CLI/env values win; missing ones fall back to `~/.purplefox.json`.
    pub fn resolve(url: Option<String>, token: Option<String>) -> Self {
        let mut c = Config { url, token };
        if c.url.is_none() || c.token.is_none() {
            let file = std::env::var_os("HOME")
                .map(|h| Path::new(&h).join(".purplefox.json"))
                .and_then(|p| std::fs::read(p).ok())
                .and_then(|b| serde_json::from_slice::<FileConfig>(&b).ok())
                .unwrap_or_default();
            c.url = c.url.or(file.host);
            c.token = c.token.or(file.token);
        }
        c
    }
}

/// Connect to `host` (`localhost:8000`, `http://..` plaintext h2, or `https://..`).
pub async fn connect(cfg: &Config) -> Result<Grpc> {
    let host = cfg.url.as_deref().context("purplefox not configured")?;
    let url = if host.starts_with("http://") || host.starts_with("https://") {
        host.to_string()
    } else {
        format!("http://{host}")
    };
    let mut ep = Endpoint::from_shared(url.clone())?
        .connect_timeout(std::time::Duration::from_secs(5))
        .timeout(std::time::Duration::from_secs(60));
    if url.starts_with("https://") {
        ep = ep.tls_config(ClientTlsConfig::new().with_webpki_roots())?;
    }
    let ch = ep
        .connect()
        .await
        .with_context(|| format!("connect {url}"))?;
    let auth = Auth(
        cfg.token
            .as_deref()
            .map(|t| format!("Bearer {t}").parse())
            .transpose()
            .context("invalid token")?,
    );
    Ok(PurplefoxClient::with_interceptor(ch, auth)
        .send_compressed(CompressionEncoding::Zstd)
        .accept_compressed(CompressionEncoding::Zstd)
        .max_decoding_message_size(256 << 20))
}

/// Lazily connected client; dropped on error so the next call reconnects.
pub struct Client {
    cfg: Config,
    grpc: tokio::sync::Mutex<Option<Grpc>>,
}

impl Client {
    pub fn new(cfg: Config) -> Self {
        Self {
            cfg,
            grpc: tokio::sync::Mutex::new(None),
        }
    }

    async fn get(&self) -> Result<Grpc> {
        let mut g = self.grpc.lock().await;
        if g.is_none() {
            *g = Some(connect(&self.cfg).await?);
        }
        Ok(g.clone().unwrap())
    }

    async fn reset(&self) {
        *self.grpc.lock().await = None;
    }

    pub async fn rounds(&self, from: u64, to: u64) -> Result<Vec<pb::Round>> {
        let mut c = self.get().await?;
        let r = c
            .rounds(pb::RoundsRequest {
                from: Some(from.to_string()),
                to: Some(to.to_string()),
                coin: None,
                limit: Some(2000),
            })
            .await;
        match r {
            Ok(r) => Ok(r.into_inner().rounds),
            Err(e) => {
                self.reset().await;
                Err(anyhow::anyhow!("purplefox rounds: {}", e.message()))
            }
        }
    }

    /// Read the whole replay stream eagerly.
    pub async fn replay(&self, start: u64) -> Result<(Vec<pb::Frame>, Vec<pb::Trade>)> {
        let mut c = self.get().await?;
        let res: Result<_, Status> = async {
            let mut s = c
                .replay(pb::ReplayRequest {
                    round_start: start as i64,
                    ..Default::default()
                })
                .await?
                .into_inner();
            let (mut frames, mut trades) = (Vec::new(), Vec::new());
            while let Some(ch) = s.next().await {
                let ch = ch?;
                frames.extend(ch.frames);
                trades.extend(ch.trades);
            }
            Ok((frames, trades))
        }
        .await;
        match res {
            Ok(v) => Ok(v),
            Err(e) => {
                self.reset().await;
                Err(anyhow::anyhow!("purplefox replay: {}", e.message()))
            }
        }
    }
}
