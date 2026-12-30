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

#[tokio::test]
async fn two_peers_join_room_and_relay_signal() {
    // Pick a free port, start the real server binary on it.
    let probe = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = probe.local_addr().unwrap().port();
    drop(probe);

    let mut server = tokio::process::Command::new(env!("CARGO_BIN_EXE_pairdrop-signaling"))
        .env("PAIRDROP_SIGNALING_ADDR", format!("127.0.0.1:{port}"))
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();

    let url = format!("ws://127.0.0.1:{port}/ws");
    let connect = |url: String| async move {
        let mut last_err = None;
        for _ in 0..50 {
            match tokio_tungstenite::connect_async(&url).await {
                Ok((stream, _)) => return stream,
                Err(e) => {
                    last_err = Some(e);
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
            }
        }
        panic!("could not connect to signalling server: {last_err:?}");
    };

    let result = async {
        let mut alice = connect(url.clone()).await;
        alice
            .send(Message::Text(
                json!({"type":"join","room":"TEST42","name":"alice"}).to_string(),
            ))
            .await
            .unwrap();
        let hello = recv_json(&mut alice, "alice hello").await;
        let alice_id = hello["you"].as_str().unwrap().to_string();

        let mut bob = connect(url.clone()).await;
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
