//! A loopback HTTP server standing in for a widget's `source` API (ADR 0008 §4): every
//! request it gets is sent to a channel, so a test waits for a request instead of time.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// One request as the server read it.
#[derive(Debug, Clone)]
pub struct Request {
    pub method: String,
    pub path: String,
    /// Header names lowercased.
    pub headers: Vec<(String, String)>,
}

impl Request {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k == &name.to_ascii_lowercase())
            .map(|(_, v)| v.as_str())
    }
}

/// Status and body of the next answers (`200` + `{}` until set).
pub struct SourceServer {
    pub port: u16,
    requests: Receiver<Request>,
    answer: Arc<Mutex<(u16, String)>>,
}

/// Guard against a hung fetch only; never a wait for a result.
const STUCK: Duration = Duration::from_secs(10);

impl SourceServer {
    pub fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let (tx, requests) = channel();
        let answer = Arc::new(Mutex::new((200, "{}".to_string())));
        let reply = answer.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut s) = stream else { return };
                let mut raw = Vec::new();
                let mut buf = [0u8; 1024];
                while !raw.windows(4).any(|w| w == b"\r\n\r\n") {
                    match s.read(&mut buf) {
                        Ok(0) | Err(_) => break,
                        Ok(k) => raw.extend_from_slice(&buf[..k]),
                    }
                }
                let text = String::from_utf8_lossy(&raw).into_owned();
                let mut lines = text.split("\r\n");
                let mut first = lines.next().unwrap_or_default().split(' ');
                let req = Request {
                    method: first.next().unwrap_or_default().to_string(),
                    path: first.next().unwrap_or_default().to_string(),
                    headers: lines
                        .filter_map(|l| l.split_once(':'))
                        .map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_string()))
                        .collect(),
                };
                let (status, body) = reply.lock().unwrap().clone();
                let head = format!(
                    "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = s.write_all(head.as_bytes());
                let _ = s.write_all(body.as_bytes());
                if tx.send(req).is_err() {
                    return;
                }
            }
        });
        Self {
            port,
            requests,
            answer,
        }
    }

    pub fn url(&self, path: &str) -> String {
        format!("http://127.0.0.1:{}{path}", self.port)
    }

    pub fn answer(&self, status: u16, body: &str) {
        *self.answer.lock().unwrap() = (status, body.to_string());
    }

    /// The next request (the fetch it belongs to has been answered).
    pub fn next(&self) -> Request {
        self.requests
            .recv_timeout(STUCK)
            .expect("the source server got no request")
    }

    /// Requests received so far that nobody took with [`Self::next`].
    pub fn pending(&self) -> Vec<Request> {
        self.requests.try_iter().collect()
    }
}
