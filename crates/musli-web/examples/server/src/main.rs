//! Example musli-web server based on [`axum`].
//!
//! Run with:
//!
//! ```sh
//! cargo run
//! ```
//!
//! [`axum`]: https://docs.rs/axum

use std::error::Error;
use std::pin::pin;

use anyhow::Result;
use axum::Router;
use axum::extract::State;
use axum::extract::ws::{WebSocket, WebSocketUpgrade};
use axum::response::Response;
use axum::routing::{any, get};
use musli_web::api::ChannelId;
use musli_web::axum08;
use musli_web::ws;
use tokio::sync::broadcast::Sender;
use tokio::time::{self, Duration};
use tracing::Level;

#[derive(Debug, Clone)]
enum Broadcast {
    Tick { tick: u32 },
}

#[derive(Clone)]
struct MyHandler;

impl ws::Handler for MyHandler {
    type Id = api::Request;
    type Response = bool;

    async fn open_channel(&self, channel: ChannelId) {
        tracing::info!(?channel, "Open");
    }

    async fn close_channel(&self, channel: ChannelId) {
        tracing::info!(?channel, "Close");
    }

    async fn handle(
        &self,
        id: api::Request,
        incoming: &mut ws::Incoming<'_>,
        outgoing: &mut ws::Outgoing<'_>,
    ) -> Self::Response {
        tracing::info!("Handling: {id:?}");

        match id {
            api::Request::Hello => {
                let Some(request) = incoming.read::<api::HelloRequest<'_>>() else {
                    return false;
                };

                outgoing.write(api::HelloResponse {
                    message: request.message,
                });

                outgoing.write(api::HelloResponse {
                    message: request.message.to_uppercase().as_str(),
                });

                true
            }
            api::Request::Unknown(..) => false,
        }
    }
}

async fn handler(ws: WebSocketUpgrade, State(sender): State<Sender<Broadcast>>) -> Response {
    ws.on_upgrade(move |socket: WebSocket| async move {
        let mut subscribe = sender.subscribe();

        // NB: The format has to be negotiated before anything can be sent, so
        // there is no `Server` to broadcast on until this resolves.
        let server = match axum08::server(socket, MyHandler).connect().await {
            Ok(server) => server,
            Err(error) => {
                tracing::error!("Failed to negotiate connection: {error}");
                return;
            }
        };

        let mut server = pin!(server);

        loop {
            tokio::select! {
                m = subscribe.recv() => {
                    let Ok(message) = m else {
                        continue;
                    };

                    let result = match message {
                        Broadcast::Tick { tick } => {
                            (|| {
                                server.as_mut().broadcast(api::TickEvent { message: "tick", tick })?;
                                server.as_mut().broadcast(api::OwnedTickEvent { message: String::from("tock"), tick })?;
                                Ok::<_, anyhow::Error>(())
                            })()
                        },
                    };

                    if let Err(error) = result {
                        tracing::error!("Broadcast failed: {error}");

                        let mut error = error.source();

                        while let Some(e) = error.take() {
                            tracing::error!("Caused by: {e}");
                            error = e.source();
                        }
                    }
                }
                result = server.run() => {
                    if let Err(error) = result {
                        tracing::error!("Websocket error: {error}");

                        let mut error = error.source();

                        while let Some(e) = error.take() {
                            tracing::error!("Caused by: {e}");
                            error = e.source();
                        }
                    }

                    break;
                }
            }
        }
    })
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt::fmt()
        .with_max_level(Level::DEBUG)
        .try_init()
        .map_err(|error| anyhow::anyhow!("Failed to initialize tracing: {error}"))?;

    let (sender, _) = tokio::sync::broadcast::channel::<Broadcast>(1024);

    let app = Router::new()
        .route("/ws", any(handler).with_state(sender.clone()))
        // Probed by the client to check that it can still reach the server.
        .route("/api/health", get(|| async { "ok" }));
    let listener = tokio::net::TcpListener::bind("0.0.0.0:3000").await?;

    let mut serve = pin!(axum::serve(listener, app).into_future());
    let mut interval = time::interval(Duration::from_secs(1));
    let mut tick = 0;

    loop {
        tokio::select! {
            _ = interval.tick() => {
                _ = sender.send(Broadcast::Tick { tick });
                tick = tick.wrapping_add(1);
            },
            result = serve.as_mut() => {
                result?;
                break;
            }
        }
    }

    Ok(())
}
