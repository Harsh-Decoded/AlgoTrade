//! The pretend price stream: Socket.IO 2 over Engine.IO 3 on a WebSocket, as XTS's own Python client expects it. The
//! server opens with `0{sid, pingInterval, pingTimeout}` and `40`, says `joined`, answers each `2` with `3` and sends
//! touchlines as `42["1501-json-full","{…}"]`. A wrong token gets XTS's `error` event and the connection closes; told to
//! end sessions as the owner's broker does, it sends one message the app does not know instead (known issue K-74).

use axum::body::Body;
use axum::extract::{RawQuery, Request, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use futures_util::{SinkExt, StreamExt};
use hyper_util::rt::TokioIo;
use serde_json::{Value, json};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::mpsc;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::handshake::derive_accept_key;
use tokio_tungstenite::tungstenite::protocol::Role;

use crate::server::{Shared, StreamCommand, event_text, lock};

/// Answers the WebSocket upgrade of `/apimarketdata/socket.io/?token=…&EIO=3&transport=websocket`.
pub(crate) async fn upgrade(State(shared): State<Shared>, RawQuery(query): RawQuery, mut request: Request) -> Response {
    let Some(key) = request.headers().get(header::SEC_WEBSOCKET_KEY).cloned() else {
        return (StatusCode::BAD_REQUEST, "not a WebSocket request").into_response();
    };
    let query = query.unwrap_or_default();
    let field = |name: &str| {
        url::form_urlencoded::parse(query.as_bytes()).find(|(n, _)| n == name).map(|(_, value)| value.into_owned())
    };
    // Only Engine.IO protocol 3 over WebSocket, like the python-engineio 3 server XTS's own client talks to.
    if field("EIO").as_deref() != Some("3") || field("transport").as_deref() != Some("websocket") {
        return (StatusCode::BAD_REQUEST, "unsupported protocol version").into_response();
    }
    let token = field("token");
    let on_upgrade = hyper::upgrade::on(&mut request);
    tokio::spawn(async move {
        if let Ok(upgraded) = on_upgrade.await {
            let ws = WebSocketStream::from_raw_socket(TokioIo::new(upgraded), Role::Server, None).await;
            serve(ws, shared, token).await;
        }
    });
    let accept = derive_accept_key(key.as_bytes());
    Response::builder()
        .status(StatusCode::SWITCHING_PROTOCOLS)
        .header(header::CONNECTION, "Upgrade")
        .header(header::UPGRADE, "websocket")
        .header(header::SEC_WEBSOCKET_ACCEPT, accept)
        .body(Body::empty())
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

async fn serve<S>(ws: WebSocketStream<S>, shared: Shared, token: Option<String>)
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let (mut sink, mut source) = ws.split();
    let (sender, mut commands) = mpsc::unbounded_channel();
    let (id, valid, says_session_ended, (ping_interval, ping_timeout)) = {
        let mut world = lock(&shared);
        let id = world.next_stream_id();
        let valid = world.is_current_token(token.as_deref());
        if valid {
            world.streams.insert(id, sender);
            world.stats.streams_connected = world.streams.len();
        }
        (id, valid, world.says_session_ended, world.heartbeat)
    };
    if !valid && !says_session_ended {
        let _ = sink.send(Message::text(event_text("pretend-notice", &Value::Null))).await;
        let _ = sink.close().await;
        return;
    }
    let open = json!({ "sid": format!("pretend-{id}"), "upgrades": [], "pingInterval": ping_interval, "pingTimeout": ping_timeout });
    let opened =
        sink.send(Message::text(format!("0{open}"))).await.is_ok() && sink.send(Message::text("40")).await.is_ok();
    if !valid {
        let _ = sink.send(Message::text(event_text("error", &Value::String("Invalid token".to_owned())))).await;
        let _ = sink.close().await;
        return;
    }
    if opened {
        let _ = sink.send(Message::text(event_text("joined", &Value::String("Socket connected".to_owned())))).await;
        loop {
            tokio::select! {
                frame = source.next() => match frame {
                    Some(Ok(Message::Text(text))) if text.as_str() == "2" => {
                        let muted = lock(&shared).muted;
                        if !muted && sink.send(Message::text("3")).await.is_err() {
                            break;
                        }
                    }
                    Some(Ok(Message::Close(_)) | Err(_)) | None => break,
                    Some(Ok(_)) => {}
                },
                command = commands.recv() => match command {
                    Some(StreamCommand::Send(text)) => {
                        if sink.send(Message::text(text)).await.is_err() {
                            break;
                        }
                    }
                    Some(StreamCommand::End(reason)) => {
                        let _ = sink.send(Message::text(event_text("error", &Value::String(reason)))).await;
                        let _ = sink.send(Message::text("41")).await;
                        let _ = sink.close().await;
                        break;
                    }
                    Some(StreamCommand::Close) => {
                        let _ = sink.close().await;
                        break;
                    }
                    // Dropped without a closing handshake, as when the network goes.
                    Some(StreamCommand::Drop) | None => break,
                },
            }
        }
    }
    let mut world = lock(&shared);
    world.streams.remove(&id);
    world.stats.streams_connected = world.streams.len();
}
