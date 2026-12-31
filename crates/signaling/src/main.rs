//! DropIt signalling server.
//!
//! Responsibilities: WebSocket rooms (by code), peer presence, and relaying
//! WebRTC offer/answer/ICE messages between peers. It never sees file
//! contents or file names: those travel inside the encrypted peer channel.
//! It also serves the static website from crates/web (embedded at build time).
//!
//! Hardening: room codes are validated, joins are rate-limited per client IP,
//! rooms/peers are capacity-capped, and idle rooms expire with a notice to
//! their members.

use axum::{
    extract::{
        connect_info::ConnectInfo,
        ws::{Message, WebSocket, WebSocketUpgrade},
        State,
    },
    response::IntoResponse,
    routing::get,
    Router,
};
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::{
    atomic::{AtomicU64, Ordering},
    Arc, Mutex,
};
use std::time::{Duration, Instant};
use tokio::sync::mpsc;

type PeerSender = mpsc::UnboundedSender<Message>;
type PeerMap = HashMap<String, (String, PeerSender)>;
/// room code -> (peers, last activity)
type Rooms = Arc<Mutex<HashMap<String, (PeerMap, Instant)>>>;

const ROOM_ALPHABET: &[u8] = b"ABCDEFGHJKMNPQRSTUVWXYZ23456789";
const MAX_PEERS_PER_ROOM: usize = 8;
const MAX_ROOMS: usize = 4096;
const JOIN_WINDOW: Duration = Duration::from_secs(60);

fn env_u64(name: &str, default: u64) -> u64 {
    std::env::var(name)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}

/// Room codes are short alphanumeric strings (the same alphabet
/// `dropit_core::room_code` draws from). Anything else is junk.
fn valid_room_code(code: &str) -> bool {
    !code.is_empty() && code.len() <= 32 && code.bytes().all(|b| ROOM_ALPHABET.contains(&b))
}

fn error_msg(reason: &str) -> Message {
    Message::Text(json!({ "type": "error", "reason": reason }).to_string())
}

#[derive(Clone)]
struct AppState {
    rooms: Rooms,
    counter: Arc<AtomicU64>,
    joins: Arc<Mutex<HashMap<IpAddr, (u32, Instant)>>>,
    joins_per_window: u32,
}

fn allow_join(state: &AppState, ip: IpAddr) -> bool {
    let mut joins = state.joins.lock().unwrap();
    let now = Instant::now();
    let entry = joins.entry(ip).or_insert((0, now));
    if now.duration_since(entry.1) >= JOIN_WINDOW {
        *entry = (0, now);
    }
    if entry.0 >= state.joins_per_window {
        return false;
    }
    entry.0 += 1;
    true
}

/// Build the presence payload from an already-locked peer map. Split out so
/// callers holding the rooms lock can use it without re-locking: std Mutex
/// is not reentrant, and re-locking here deadlocked every join.
fn peers_json_from(peers: &PeerMap) -> Value {
    let list: Vec<Value> = peers
        .iter()
        .map(|(id, (name, _))| json!({ "id": id, "name": name }))
        .collect();
    json!({ "type": "peers", "peers": list })
}

fn peers_json(state: &AppState, room: &str) -> Value {
    let rooms = state.rooms.lock().unwrap();
    rooms
        .get(room)
        .map(|(peers, _)| peers_json_from(peers))
        .unwrap_or_else(|| json!({ "type": "peers", "peers": [] }))
}

fn broadcast(state: &AppState, room: &str) {
    let msg = Message::Text(peers_json(state, room).to_string());
    let rooms = state.rooms.lock().unwrap();
    if let Some((peers, _)) = rooms.get(room) {
        for (_, sender) in peers.values() {
            let _ = sender.send(msg.clone());
        }
    }
}

fn touch(state: &AppState, room: &str) {
    if let Some((_, last)) = state.rooms.lock().unwrap().get_mut(room) {
        *last = Instant::now();
    }
}

async fn handle_socket(socket: WebSocket, state: AppState, ip: IpAddr) {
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
                let name = value["name"]
                    .as_str()
                    .unwrap_or("dropit-device")
                    .to_string();
                if !valid_room_code(&room) {
                    let _ = out_tx.send(error_msg("invalid room code"));
                    continue;
                }
                if !allow_join(&state, ip) {
                    let _ = out_tx.send(error_msg("too many joins; slow down"));
                    continue;
                }
                let mut room_full = false;
                let mut server_busy = false;
                {
                    let mut rooms = state.rooms.lock().unwrap();
                    if !rooms.contains_key(&room) && rooms.len() >= MAX_ROOMS {
                        server_busy = true;
                    } else {
                        let (peers, last) = rooms
                            .entry(room.clone())
                            .or_insert_with(|| (HashMap::new(), Instant::now()));
                        if peers.len() >= MAX_PEERS_PER_ROOM {
                            room_full = true;
                        } else {
                            let n = state.counter.fetch_add(1, Ordering::SeqCst);
                            let peer_id = format!("p{n}");
                            peers.insert(peer_id.clone(), (name, out_tx.clone()));
                            *last = Instant::now();
                            let mut hello = peers_json_from(peers);
                            hello["you"] = json!(peer_id);
                            let _ = out_tx.send(Message::Text(hello.to_string()));
                            joined = Some((room.clone(), peer_id));
                        }
                    }
                }
                if server_busy {
                    let _ = out_tx.send(error_msg("server busy; try again later"));
                    continue;
                }
                if room_full {
                    let _ = out_tx.send(error_msg("room is full"));
                    continue;
                }
                broadcast(&state, &room);
            }
            Some("signal") => {
                let (room, from) = match &joined {
                    Some(pair) => pair.clone(),
                    None => continue,
                };
                touch(&state, &room);
                let to = value["to"].as_str().unwrap_or("");
                let relay = json!({
                    "type": "signal",
                    "from": from,
                    "data": value["data"].clone(),
                });
                let target = {
                    let rooms = state.rooms.lock().unwrap();
                    rooms
                        .get(&room)
                        .and_then(|(peers, _)| peers.get(to))
                        .map(|(_, s)| s.clone())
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
            if let Some((peers, _)) = rooms.get_mut(&room) {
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
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    State(state): State<AppState>,
) -> impl IntoResponse {
    ws.on_upgrade(move |socket| handle_socket(socket, state, addr.ip()))
}

mod web;

#[tokio::main]
async fn main() {
    let addr =
        std::env::var("DROPIT_SIGNALING_ADDR").unwrap_or_else(|_| "0.0.0.0:8080".to_string());
    let state = AppState {
        rooms: Arc::new(Mutex::new(HashMap::new())),
        counter: Arc::new(AtomicU64::new(1)),
        joins: Arc::new(Mutex::new(HashMap::new())),
        joins_per_window: env_u64("DROPIT_JOINS_PER_MIN", 60) as u32,
    };

    // Idle rooms expire so an abandoned code cannot be joined forever.
    {
        let state = state.clone();
        let room_idle = Duration::from_secs(env_u64("DROPIT_ROOM_IDLE_SECS", 600).max(1));
        let sweep = Duration::from_secs(env_u64("DROPIT_SWEEP_SECS", 30).max(1));
        tokio::spawn(async move {
            let mut tick = tokio::time::interval(sweep);
            loop {
                tick.tick().await;
                let expired: Vec<Vec<PeerSender>> = {
                    let mut rooms = state.rooms.lock().unwrap();
                    let dead: Vec<String> = rooms
                        .iter()
                        .filter(|(_, (_, last))| last.elapsed() >= room_idle)
                        .map(|(code, _)| code.clone())
                        .collect();
                    dead.iter()
                        .filter_map(|code| rooms.remove(code))
                        .map(|(peers, _)| peers.into_values().map(|(_, s)| s).collect())
                        .collect()
                };
                for senders in expired {
                    for sender in senders {
                        let _ = sender.send(Message::Text(
                            json!({ "type": "expired", "reason": "room idle timeout" }).to_string(),
                        ));
                    }
                }
            }
        });
    }

    let app = Router::new()
        .route("/", get(web::index))
        .route("/style.css", get(web::style))
        .route("/dropit_web.js", get(web::wasm_js))
        .route("/dropit_web_bg.wasm", get(web::wasm_bin))
        .route("/healthz", get(|| async { "ok" }))
        .route("/ws", get(ws_handler))
        .with_state(state);

    let listener = tokio::net::TcpListener::bind(&addr)
        .await
        .expect("bind signalling addr");
    eprintln!("dropit-signaling listening on http://{addr} (ws: /ws)");
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .await
    .expect("serve");
}
