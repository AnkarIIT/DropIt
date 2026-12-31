use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use std::time::Duration;
use tokio::net::TcpListener;
use tokio_tungstenite::tungstenite::Message;

async fn recv_json<S>(stream: &mut S, what: &str) -> Value
where
    S: StreamExt<Item = Result<Message, tokio_tungstenite::tungstenite::Error>> + Unpin,
{
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            match stream.next().await {
                Some(Ok(Message::Text(t))) => {
                    if let Ok(v) = serde_json::from_str::<Value>(&t) {
                        return v;
                    }
                }
                other => panic!("{what}: unexpected websocket item: {other:?}"),
            }
        }
    })
    .await
    .unwrap_or_else(|_| panic!("{what}: timed out"))
}

/// Start the real server binary on a free port with extra env overrides.
async fn spawn_server(extra: &[(&str, String)]) -> (u16, tokio::process::Child) {
    let probe = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = probe.local_addr().unwrap().port();
    drop(probe);

    let mut cmd = tokio::process::Command::new(env!("CARGO_BIN_EXE_dropit-signaling"));
    cmd.env("DROPIT_SIGNALING_ADDR", format!("127.0.0.1:{port}"))
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    for (k, v) in extra {
        cmd.env(k, v);
    }
    let child = cmd.spawn().unwrap();
    (port, child)
}

async fn connect(url: &str) -> tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>> {
    let mut last_err = None;
    for _ in 0..50 {
        match tokio_tungstenite::connect_async(url).await {
            Ok((stream, _)) => return stream,
            Err(e) => {
                last_err = Some(e);
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        }
    }
    panic!("could not connect to signalling server: {last_err:?}");
}

#[tokio::test]
async fn two_peers_join_room_and_relay_signal() {
    let (port, mut server) = spawn_server(&[]).await;
    let url = format!("ws://127.0.0.1:{port}/ws");

    let result = async {
        let mut alice = connect(&url).await;
        alice
            .send(Message::Text(
                json!({"type":"join","room":"TEST42","name":"alice"}).to_string(),
            ))
            .await
            .unwrap();
        let hello = recv_json(&mut alice, "alice hello").await;
        let alice_id = hello["you"].as_str().unwrap().to_string();

        let mut bob = connect(&url).await;
        bob.send(Message::Text(
            json!({"type":"join","room":"TEST42","name":"bob"}).to_string(),
        ))
        .await
        .unwrap();
        let bob_hello = recv_json(&mut bob, "bob hello").await;
        let bob_id = bob_hello["you"].as_str().unwrap().to_string();
        assert_ne!(alice_id, bob_id);
        assert_eq!(bob_hello["peers"].as_array().unwrap().len(), 2);

        // Alice sees Bob appear, then relays a signal only to Bob.
        let _ = recv_json(&mut alice, "alice sees bob").await;
        alice
            .send(Message::Text(
                json!({"type":"signal","to":bob_id,"data":{"kind":"offer","sdp":"x"}})
                    .to_string(),
            ))
            .await
            .unwrap();

        // Bob may first receive the "peers" broadcast for his own join.
        let mut relayed = recv_json(&mut bob, "bob receives relay").await;
        while relayed["type"] != "signal" {
            relayed = recv_json(&mut bob, "bob receives relay (retry)").await;
        }
        assert_eq!(relayed["type"], "signal");
        assert_eq!(relayed["from"], alice_id);
        assert_eq!(relayed["data"]["sdp"], "x");
    }
    .await;

    server.kill().await.ok();
    let _ = result;
}

#[tokio::test]
async fn invalid_room_codes_are_rejected() {
    let (port, mut server) = spawn_server(&[]).await;
    let url = format!("ws://127.0.0.1:{port}/ws");

    let result = async {
        let mut peer = connect(&url).await;
        peer.send(Message::Text(
            json!({"type":"join","room":"../etc/passwd","name":"evil"}).to_string(),
        ))
        .await
        .unwrap();
        let reply = recv_json(&mut peer, "rejection").await;
        assert_eq!(reply["type"], "error");
        assert!(reply["reason"].as_str().unwrap().contains("invalid room code"));
    }
    .await;

    server.kill().await.ok();
    let _ = result;
}

#[tokio::test]
async fn join_flooding_is_rate_limited() {
    let (port, mut server) = spawn_server(&[("DROPIT_JOINS_PER_MIN", "5".into())]).await;
    let url = format!("ws://127.0.0.1:{port}/ws");

    let result = async {
        let mut outcomes = Vec::new();
        for _ in 0..7 {
            let mut peer = connect(&url).await;
            peer.send(Message::Text(
                json!({"type":"join","room":"TEST42","name":"flood"}).to_string(),
            ))
            .await
            .unwrap();
            let reply = recv_json(&mut peer, "join reply").await;
            outcomes.push(reply["type"].as_str().unwrap_or("").to_string());
        }
        let hellos = outcomes.iter().filter(|t| t.as_str() == "peers").count();
        let errors = outcomes.iter().filter(|t| t.as_str() == "error").count();
        assert_eq!(hellos, 5, "first five joins succeed: {outcomes:?}");
        assert_eq!(errors, 2, "later joins are rejected: {outcomes:?}");
    }
    .await;

    server.kill().await.ok();
    let _ = result;
}

#[tokio::test]
async fn idle_rooms_expire_with_notice() {
    let (port, mut server) = spawn_server(&[
        ("DROPIT_ROOM_IDLE_SECS", "1".into()),
        ("DROPIT_SWEEP_SECS", "1".into()),
    ])
    .await;
    let url = format!("ws://127.0.0.1:{port}/ws");

    let result = async {
        let mut peer = connect(&url).await;
        peer.send(Message::Text(
            json!({"type":"join","room":"TEST42","name":"lonely"}).to_string(),
        ))
        .await
        .unwrap();
        let _hello = recv_json(&mut peer, "hello").await;
        // Wait for the sweep to notice the room went idle.
        let mut notice = recv_json(&mut peer, "expiry notice").await;
        while notice["type"] != "expired" {
            notice = recv_json(&mut peer, "expiry notice (retry)").await;
        }
        assert_eq!(notice["type"], "expired");
    }
    .await;

    server.kill().await.ok();
    let _ = result;
}
