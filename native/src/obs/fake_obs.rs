//! A stand-in obs-websocket v5 server for tests: it answers each request with
//! whatever a test's handler returns, so the order of requests `ObsClient`
//! sends (and what it does with OBS's answers) can be checked without OBS.

use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use tungstenite::Message;

/// OBS's answer to one request, and the events it sends right after it.
pub struct Reply {
    /// obs-websocket's status code: 100 is done.
    code: u16,
    comment: String,
    data: Value,
    events: Vec<Value>,
}

impl Reply {
    pub fn ok(data: Value) -> Self {
        Self {
            code: 100,
            comment: String::new(),
            data,
            events: Vec::new(),
        }
    }

    pub fn err(comment: &str) -> Self {
        Self {
            code: 500,
            comment: comment.to_string(),
            data: json!({}),
            events: Vec::new(),
        }
    }

    /// A refusal with obs-websocket's `code` for it.
    pub fn refused(code: u16, comment: &str) -> Self {
        Self {
            code,
            ..Self::err(comment)
        }
    }

    /// What OBS answers to everything while it closes (measured, OBS 33.0.3).
    pub fn not_ready() -> Self {
        Self {
            code: 207,
            ..Self::err("OBS is not ready to perform the request.")
        }
    }

    pub fn then_record_state(mut self, state: &str) -> Self {
        self.events.push(json!({
            "eventType": "RecordStateChanged",
            "eventIntent": 64,
            "eventData": { "outputActive": state.ends_with("STARTED"), "outputState": state },
        }));
        self
    }
}

/// A running fake: `url` for `ObsClient::connect`, and the request types it
/// was sent, in order.
pub struct FakeObs {
    pub url: String,
    pub requests: Arc<Mutex<Vec<String>>>,
}

impl FakeObs {
    pub fn sent(&self, request_type: &str) -> usize {
        self.requests
            .lock()
            .unwrap()
            .iter()
            .filter(|r| *r == request_type)
            .count()
    }
}

/// An OBS that is always open, on a free local port.
pub fn serve(mut handler: impl FnMut(&str, &Value) -> Reply + Send + 'static) -> FakeObs {
    serve_all(move |kind, data| Some(handler(kind, data)))
}

/// Serves every connection to one free local port. While `handler` gives
/// `None`, OBS is closed: the connection that asked, and any made meanwhile,
/// drops.
pub fn serve_all(handler: impl FnMut(&str, &Value) -> Option<Reply> + Send + 'static) -> FakeObs {
    serve_while(|| true, handler)
}

/// [`serve_all`] with a WebSocket server that can be switched off: a
/// connection made while `on` says no drops before OBS says anything.
pub fn serve_while(
    on: impl Fn() -> bool + Send + 'static,
    handler: impl FnMut(&str, &Value) -> Option<Reply> + Send + 'static,
) -> FakeObs {
    serve_sessions(on, None, handler)
}

/// OBS's own way to switch its WebSocket server off, at the request `handler`
/// gives `None` for: it says it closes, and lets nobody in until the client
/// has closed that connection too.
pub fn serve_stopping(
    handler: impl FnMut(&str, &Value) -> Option<Reply> + Send + 'static,
) -> FakeObs {
    let stopping = Arc::new(AtomicBool::new(false));
    let off = Arc::clone(&stopping);
    serve_sessions(move || !off.load(SeqCst), Some(stopping), handler)
}

fn serve_sessions(
    on: impl Fn() -> bool + Send + 'static,
    stopping: Option<Arc<AtomicBool>>,
    handler: impl FnMut(&str, &Value) -> Option<Reply> + Send + 'static,
) -> FakeObs {
    let (listener, fake) = listen();
    let log = Arc::clone(&fake.requests);
    let handler = Arc::new(Mutex::new(handler));
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            if !on() {
                continue;
            }
            let (log, handler) = (Arc::clone(&log), Arc::clone(&handler));
            let stopping = stopping.clone();
            std::thread::spawn(move || {
                let dropped = answer(stream, &log, |kind, data| {
                    (handler.lock().unwrap())(kind, data)
                });
                if let (Some(mut ws), Some(stopping)) = (dropped, stopping) {
                    stopping.store(true, SeqCst);
                    let _ = ws.close(None);
                    while ws.read().is_ok() {}
                    stopping.store(false, SeqCst);
                }
            });
        }
    });
    fake
}

fn listen() -> (TcpListener, FakeObs) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind a local port");
    let url = format!("ws://{}", listener.local_addr().unwrap());
    let requests = Arc::default();
    (listener, FakeObs { url, requests })
}

/// Answers one client's requests, noting each in `log`, until it hangs up, or
/// `handler` gives `None`: then that connection, still open.
fn answer(
    stream: TcpStream,
    log: &Mutex<Vec<String>>,
    mut handler: impl FnMut(&str, &Value) -> Option<Reply>,
) -> Option<tungstenite::WebSocket<TcpStream>> {
    let Ok(mut ws) = tungstenite::accept(stream) else {
        return None;
    };
    let send = |ws: &mut tungstenite::WebSocket<_>, v: Value| {
        ws.send(Message::Text(v.to_string().into())).is_ok()
    };
    if !send(&mut ws, json!({ "op": 0, "d": { "rpcVersion": 1 } })) {
        return None;
    }
    while let Ok(msg) = ws.read() {
        let Message::Text(text) = msg else {
            continue;
        };
        let Ok(m) = serde_json::from_str::<Value>(&text) else {
            continue;
        };
        match m["op"].as_u64() {
            Some(1) => {
                send(
                    &mut ws,
                    json!({ "op": 2, "d": { "negotiatedRpcVersion": 1 } }),
                );
            }
            Some(6) => {
                let d = &m["d"];
                let kind = d["requestType"].as_str().unwrap_or_default().to_string();
                log.lock().unwrap().push(kind.clone());
                let Some(reply) = handler(&kind, &d["requestData"]) else {
                    return Some(ws);
                };
                send(
                    &mut ws,
                    json!({ "op": 7, "d": {
                        "requestType": kind,
                        "requestId": d["requestId"],
                        "requestStatus": {
                            "result": reply.code == 100,
                            "code": reply.code,
                            "comment": reply.comment,
                        },
                        "responseData": reply.data,
                    }}),
                );
                for event in reply.events {
                    send(&mut ws, json!({ "op": 5, "d": event }));
                }
            }
            _ => {}
        }
    }
    None
}
