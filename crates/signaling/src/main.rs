//! PairDrop signalling server.
//!
//! Responsibilities: WebSocket rooms (by code), peer presence, and relaying
//! WebRTC offer/answer/ICE messages between two peers. It never sees file
//! contents or file names: those travel inside the encrypted peer channel.
//! It also serves the static website from apps/web (embedded at build time).

use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        State,
    },
    response::{Html, IntoResponse},
    routing::get,
    Router,
};
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{
    atomic::{AtomicU64, Ordering},
    Arc, Mutex,
};
use tokio::sync::mpsc;

type PeerSender = mpsc::UnboundedSender<Message>;
type Rooms = Arc<Mutex<HashMap<String, HashMap<String, (String, PeerSender)>>>>;

#[derive(Clone)]
struct AppState {
    rooms: Rooms,
    counter: Arc<AtomicU64>,
}

fn peers_json(state: &AppState, room: &str) -> Value {
    let rooms = state.rooms.lock().unwrap();
    let peers: Vec<Value> = rooms
        .get(room)
        .map(|peers| {
            peers
                .iter()
                .map(|(id, (name, _))| json!({ "id": id, "name": name }))
                .collect()
        })
        .unwrap_or_default();
    json!({ "type": "peers", "peers": peers })
}

fn broadcast(state: &AppState, room: &str) {
    let msg = Message::Text(peers_json(state, room).to_string());
    let rooms = state.rooms.lock().unwrap();
    if let Some(peers) = rooms.get(room) {
        for (_, (_, sender)) in peers {
            let _ = sender.send(msg.clone());
        }
    }
}

async fn handle_socket(socket: WebSocket, state: AppState) {
    let (mut ws_sender, mut ws_receiver) = socket.split();
    let (out_tx, mut out_rx) = mpsc::unbounded_channel::<Message>();
    tokio::spawn(async move {
        while let Some(msg) = out_rx.recv().await {
            if ws_sender.send(msg).await.is_err() {
                break;
            }
        }
    });

    let mut joined: Option<(String, String)> = None; // (room, peer_id)

    while let Some(Ok(msg)) = ws_receiver.next().await {
        let text = match msg {
            Message::Text(t) => t,
            Message::Ping(p) => {
                let _ = out_tx.send(Message::Pong(p));
                continue;
            }
            Message::Close(_) => break,
            _ => continue,
        };
        let value: Value = match serde_json::from_str(&text) {
            Ok(v) => v,
            Err(_) => continue,
        };
        match value["type"].as_str() {
            Some("join") => {
                let room = value["room"].as_str().unwrap_or("").to_string();
                let name = value["name"].as_str().unwrap_or("pairdrop-device").to_string();
                if room.is_empty() {
                    continue;
                }
                let n = state.counter.fetch_add(1, Ordering::SeqCst);
                let peer_id = format!("p{n}");
                {
                    let mut rooms = state.rooms.lock().unwrap();
                    rooms
                        .entry(room.clone())
                        .or_default()
                        .insert(peer_id.clone(), (name, out_tx.clone()));
                }
                let mut hello = peers_json(&state, &room);
                hello["you"] = json!(peer_id);
                let _ = out_tx.send(Message::Text(hello.to_string()));
                joined = Some((room.clone(), peer_id));
                broadcast(&state, &room);
            }
            Some("signal") => {
                let (room, from) = match &joined {
                    Some(pair) => pair.clone(),
                    None => continue,
                };
                let to = value["to"].as_str().unwrap_or("");
                let relay = json!({
                    "type": "signal",
                    "from": from,
                    "data": value["data"].clone(),
                });
                let target = {
                    let rooms = state.rooms.lock().unwrap();
                    rooms.get(&room).and_then(|p| p.get(to)).map(|(_, s)| s.clone())
                };
                if let Some(sender) = target {
                    let _ = sender.send(Message::Text(relay.to_string()));
                }
            }
            _ => {}
        }
    }

    if let Some((room, peer_id)) = joined {
        {
            let mut rooms = state.rooms.lock().unwrap();
            if let Some(peers) = rooms.get_mut(&room) {
                peers.remove(&peer_id);
                if peers.is_empty() {
                    rooms.remove(&room);
                }
            }
        }
        broadcast(&state, &room);
    }
}

async fn ws_handler(
    ws: WebSocketUpgrade,
    State(state): State<AppState>,
) -> impl IntoResponse {
    ws.on_upgrade(|socket| handle_socket(socket, state))
}

const INDEX_HTML: &str = include_str!("../../../apps/web/index.html");
const APP_JS: &str = include_str!("../../../apps/web/app.js");
const STYLE_CSS: &str = include_str!("../../../apps/web/style.css");

async fn app_js() -> impl IntoResponse {
    ([(axum::http::header::CONTENT_TYPE, "application/javascript")], APP_JS)
}

async fn style_css() -> impl IntoResponse {
    ([(axum::http::header::CONTENT_TYPE, "text/css")], STYLE_CSS)
}

#[tokio::main]
async fn main() {
    let addr = std::env::var("PAIRDROP_SIGNALING_ADDR")
        .unwrap_or_else(|_| "0.0.0.0:8080".to_string());
    let state = AppState {
        rooms: Arc::new(Mutex::new(HashMap::new())),
        counter: Arc::new(AtomicU64::new(1)),
    };
    let app = Router::new()
        .route("/", get(|| async { Html(INDEX_HTML) }))
        .route("/app.js", get(app_js))
        .route("/style.css", get(style_css))
        .route("/healthz", get(|| async { "ok" }))
        .route("/ws", get(ws_handler))
        .with_state(state);

    let listener = tokio::net::TcpListener::bind(&addr).await.expect("bind signalling addr");
    eprintln!("pairdrop-signaling listening on http://{addr} (ws: /ws)");
    axum::serve(listener, app).await.expect("serve");
}
