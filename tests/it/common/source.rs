//! A loopback HTTP server standing in for a widget's `source` API (ADR 0008 §4): every
//! request it gets is sent to a channel, so a test waits for a request instead of time.
//! Each connection has its own thread, so a held answer ([`SourceServer::hold_next`])
//! does not stop later requests.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::mpsc::{channel, Receiver, Sender};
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

/// Status, body and content type of the next answers (`200` + `{}` JSON until set).
pub struct SourceServer {
    pub port: u16,
    base: String,
    requests: Receiver<Request>,
    answer: Arc<Mutex<Answer>>,
    /// The next request waits on this before it is answered.
    hold: Arc<Mutex<Option<Receiver<()>>>>,
    release: Mutex<Option<Sender<()>>>,
}

/// Status, body, `Location`, content type.
type Answer = (u16, String, Option<String>, &'static str);

/// Guard against a hung fetch only; never a wait for a result.
const STUCK: Duration = Duration::from_secs(10);

const JSON: &str = "application/json";

impl SourceServer {
    pub fn start() -> Self {
        Self::start_on("127.0.0.1:0")
    }

    /// On IPv6 loopback: `http://[::1]:<port>`, a host the plugin refuses as a `source`.
    pub fn start_v6() -> Self {
        Self::start_on("[::1]:0")
    }

    fn start_on(addr: &str) -> Self {
        let listener = TcpListener::bind(addr).unwrap();
        let local = listener.local_addr().unwrap();
        let port = local.port();
        let base = match local {
            std::net::SocketAddr::V4(_) => format!("http://127.0.0.1:{port}"),
            std::net::SocketAddr::V6(_) => format!("http://[::1]:{port}"),
        };
        let (tx, requests) = channel();
        let answer = Arc::new(Mutex::new((200, "{}".to_string(), None, JSON)));
        let reply = answer.clone();
        let hold: Arc<Mutex<Option<Receiver<()>>>> = Arc::default();
        let held = hold.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(s) = stream else { return };
                let (tx, reply, held) = (tx.clone(), reply.clone(), held.clone());
                std::thread::spawn(move || serve(s, &tx, &reply, &held));
            }
        });
        Self {
            port,
            base,
            requests,
            answer,
            hold,
            release: Mutex::new(None),
        }
    }

    pub fn url(&self, path: &str) -> String {
        format!("{}{path}", self.base)
    }

    pub fn answer(&self, status: u16, body: &str) {
        *self.answer.lock().unwrap() = (status, body.to_string(), None, JSON);
    }

    /// Answer every request with `200`, `Content-Type: image/png` and `body`.
    pub fn answer_png(&self, body: &str) {
        *self.answer.lock().unwrap() = (200, body.to_string(), None, "image/png");
    }

    /// Answer every request with `302 Found` to `to`.
    pub fn redirect(&self, to: &str) {
        *self.answer.lock().unwrap() = (302, String::new(), Some(to.to_string()), JSON);
    }

    /// The next request is answered (with the answer set when it arrives) only after
    /// [`Self::release`].
    pub fn hold_next(&self) {
        let (tx, rx) = channel();
        *self.hold.lock().unwrap() = Some(rx);
        *self.release.lock().unwrap() = Some(tx);
    }

    /// Answer the held request.
    pub fn release(&self) {
        if let Some(tx) = self.release.lock().unwrap().take() {
            let _ = tx.send(());
        }
    }

    /// The next request (recorded before it is answered).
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

/// One connection: read the request, take its answer (and a hold), record it, answer.
fn serve(
    mut s: std::net::TcpStream,
    tx: &Sender<Request>,
    reply: &Mutex<Answer>,
    held: &Mutex<Option<Receiver<()>>>,
) {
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
    // The answer is the one set when the request arrived (a test may set the next one as
    // soon as it has seen this request).
    let (status, body, location, content_type) = reply.lock().unwrap().clone();
    let wait = held.lock().unwrap().take();
    // Recorded before the answer: once a fetch finished, its requests are in the channel.
    if tx.send(req).is_err() {
        return;
    }
    if let Some(release) = wait {
        // A held answer never outlives a stuck test: it is answered after `STUCK` at most.
        let _ = release.recv_timeout(STUCK);
    }
    let location = location
        .map(|l| format!("Location: {l}\r\n"))
        .unwrap_or_default();
    let head = format!(
        "HTTP/1.1 {status} X\r\n{location}Content-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = s.write_all(head.as_bytes());
    let _ = s.write_all(body.as_bytes());
}
