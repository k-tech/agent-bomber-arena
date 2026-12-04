//! WebSocket live feed: `/ws/matches/{id}?from=<round>`.
//! Messages: `hello` (match summary), `frame` (one per resolved round, replayed from `from`
//! on connect for resync), `end` (final summary). Spectators are read-only.

use crate::matches;
use crate::AppState;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, Query, State};
use axum::response::Response;
use serde_json::json;
use std::collections::HashMap;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use tokio::sync::broadcast::error::RecvError;

pub async fn ws_match(
    ws: WebSocketUpgrade,
    Path(id): Path<String>,
    Query(q): Query<HashMap<String, String>>,
    State(state): State<Arc<AppState>>,
) -> Response {
    let from: u32 = q.get("from").and_then(|v| v.parse().ok()).unwrap_or(0);
    ws.on_upgrade(move |socket| session(socket, state, id, from))
}

async fn send(socket: &mut WebSocket, text: &str) -> bool {
    socket.send(Message::Text(text.to_string().into())).await.is_ok()
}

async fn session(mut socket: WebSocket, state: Arc<AppState>, id: String, from: u32) {
    let summary = matches::match_summary(&state.db, &id).await.ok().flatten();
    let Some(summary) = summary else {
        let _ = send(&mut socket, &json!({"type": "error", "error": "match not found"}).to_string()).await;
        return;
    };
    let live = state.live.read().unwrap().get(&id).cloned();
    let Some(live) = live else {
        // Not live (finished long ago, or not started): serve the replay in one go.
        let _ = send(&mut socket, &json!({"type": "hello", "live": false, "match": summary}).to_string()).await;
        if summary["status"] == "finished" || summary["status"] == "cancelled" {
            if let Ok(r) = matches::load_replay(&state.db, &id).await {
                for f in r.frames.iter().filter(|f| f.round >= from) {
                    if !send(&mut socket, &json!({"type": "frame", "frame": f}).to_string()).await {
                        return;
                    }
                }
            }
            let _ = send(&mut socket, &json!({"type": "end", "match": summary}).to_string()).await;
        }
        return;
    };
    // Subscribe before taking the snapshot so no frame falls in between.
    let mut rx = live.tx.subscribe();
    if !send(&mut socket, &json!({"type": "hello", "live": true, "match": summary}).to_string()).await {
        return;
    }
    let snapshot: Vec<(u32, Arc<str>)> = live.frames.read().unwrap().clone();
    let mut last: Option<u32> = None;
    for (round, msg) in snapshot.iter().filter(|(r, _)| *r >= from) {
        if !send(&mut socket, msg).await {
            return;
        }
        last = Some(*round);
    }
    if live.finished.load(Ordering::SeqCst) {
        if let Some(s) = matches::match_summary(&state.db, &id).await.ok().flatten() {
            let _ = send(&mut socket, &json!({"type": "end", "match": s}).to_string()).await;
        }
        return;
    }
    loop {
        tokio::select! {
            msg = rx.recv() => match msg {
                Ok((round, text)) => {
                    if round != u32::MAX && last.map(|l| round <= l).unwrap_or(false) {
                        continue;
                    }
                    if !send(&mut socket, &text).await { return; }
                    if round == u32::MAX { return; }
                    last = Some(round);
                }
                Err(RecvError::Lagged(_)) => {
                    // Slow client: resend what it missed from the buffer.
                    let snapshot: Vec<(u32, Arc<str>)> = live.frames.read().unwrap().clone();
                    let after = last;
                    for (round, msg) in snapshot.iter().filter(|(r, _)| after.map(|l| *r > l).unwrap_or(true)) {
                        if !send(&mut socket, msg).await { return; }
                        last = Some(*round);
                    }
                }
                Err(RecvError::Closed) => return,
            },
            incoming = socket.recv() => match incoming {
                Some(Ok(Message::Ping(p))) => { let _ = socket.send(Message::Pong(p)).await; }
                Some(Ok(Message::Close(_))) | None | Some(Err(_)) => return,
                _ => {} // spectators cannot influence the match
            }
        }
    }
}
