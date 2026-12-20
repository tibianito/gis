//! Lets other apps on this computer, such as Stream Deck or Streamer.bot, change
//! the tool, the color and so on with HTTP requests like
//! `GET http://127.0.0.1:47800/color/blue`. See `command.rs` for what there is.
//! Some, as `POST /draw`, take a JSON body: see `draw.rs`.
//!
//! Any web page can make the browser send such a request, so the ones that come
//! from one are rejected: see [`Request::is_from_web_page`].

mod command;
mod draw;

use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use gpui_kit::{App, Entity};
use serde_json::{Value, json};

use crate::api::command::{Command, Refusal};
use crate::state::InkState;
use crate::system::screen;

/// Below the ones that systems give to programs that ask for any.
pub const DEFAULT_PORT: u16 = 47800;
/// How many requests can be answered at once. More than one, so that an app that
/// connects and says nothing does not block the others.
const THREADS: usize = 4;
/// For the other app to send its request, and for us to answer.
const TIMEOUT: Duration = Duration::from_secs(2);
const MAX_REQUEST: usize = 8 * 1024;
/// Of what is drawn at once.
const MAX_BODY: usize = 256 * 1024;

/// Listens on the port in the settings, if there is one, also when it changes.
pub fn init(state: &Entity<InkState>, cx: &mut App) {
    let mut port = None;
    let mut server = None;
    let mut follow = move |state: Entity<InkState>, cx: &mut App| {
        let wanted = state.read(cx).settings().api_port;
        if port == wanted {
            return;
        }
        port = wanted;
        // First, in case it is the same one again.
        drop(server.take());
        if let Some(port) = port {
            server = start(&state, port, cx);
        }
        let works = port.is_none() || server.is_some();
        state.update(cx, |state, cx| state.set_api_works(works, cx));
    };
    follow(state.clone(), cx);
    cx.observe(state, follow).detach();
}

/// Starts listening on `port`, until what it returns is dropped.
fn start(state: &Entity<InkState>, port: u16, cx: &mut App) -> Option<Server> {
    // Only this computer can connect to it.
    let listener = match TcpListener::bind((Ipv4Addr::LOCALHOST, port)) {
        Ok(listener) => listener,
        Err(error) => {
            eprintln!("Other apps cannot connect, because port {port} is not available: {error}");
            return None;
        }
    };
    let (sender, receiver) = async_channel::unbounded::<(Command, mpsc::Sender<Answer>)>();
    let server = Server::new(listener, move |command| {
        let (reply, answer) = mpsc::channel();
        sender.send_blocking((command, reply)).ok()?;
        answer.recv_timeout(TIMEOUT).ok()
    });
    let state = state.clone();
    cx.spawn(async move |cx| {
        while let Ok((command, reply)) = receiver.recv().await {
            let answer = state.update(cx, |state, cx| command.answer(state, cx));
            // It fails if it took too long, and then nobody is waiting.
            let _ = reply.send(answer);
        }
    })
    .detach();
    server
}

/// What a command gives, or why it was not run.
type Answer = Result<Value, Refusal>;

/// Answers requests on other threads, until it is dropped.
struct Server {
    port: u16,
    is_over: Arc<AtomicBool>,
}

impl Server {
    /// `run` returns `None` if the app does not respond.
    fn new(
        listener: TcpListener,
        run: impl Fn(Command) -> Option<Answer> + Clone + Send + 'static,
    ) -> Option<Self> {
        let port = listener.local_addr().ok()?.port();
        let is_over = Arc::new(AtomicBool::new(false));
        for _ in 0..THREADS {
            let listener = match listener.try_clone() {
                Ok(listener) => listener,
                Err(error) => {
                    eprintln!("Other apps may have to wait to connect: {error}");
                    break;
                }
            };
            let (run, is_over) = (run.clone(), is_over.clone());
            thread::spawn(move || {
                for stream in listener.incoming() {
                    if is_over.load(Ordering::SeqCst) {
                        return;
                    }
                    match stream {
                        // If it fails, the other app has gone away.
                        Ok(stream) => drop(handle(stream, &run)),
                        // Not to keep the processor busy if it fails again.
                        Err(_) => thread::sleep(Duration::from_millis(100)),
                    }
                }
            });
        }
        Some(Self { port, is_over })
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.is_over.store(true, Ordering::SeqCst);
        // The threads only notice when someone connects.
        for _ in 0..THREADS {
            let _ = TcpStream::connect((Ipv4Addr::LOCALHOST, self.port));
        }
    }
}

fn handle(mut stream: TcpStream, run: &impl Fn(Command) -> Option<Answer>) -> io::Result<()> {
    stream.set_read_timeout(Some(TIMEOUT))?;
    stream.set_write_timeout(Some(TIMEOUT))?;
    let (head, body) = read_request(&mut stream)?;
    let (status, body) = match Request::parse(&head) {
        Some(request) => respond(&request, &body, run),
        None => ("400 Bad Request", error("this is not an HTTP request")),
    };
    write!(
        stream,
        "HTTP/1.1 {status}\r\n\
         Content-Type: application/json\r\n\
         Content-Length: {}\r\n\
         Cache-Control: no-store\r\n\
         Connection: close\r\n\
         \r\n\
         {body}",
        body.len(),
    )
}

/// The headers, up to the empty line at their end, and the body, which `GET` does
/// not have.
fn read_request(stream: &mut TcpStream) -> io::Result<(String, Vec<u8>)> {
    let start = Instant::now();
    let mut request = Vec::new();
    let mut buffer = [0; 4096];
    let mut read = |request: &mut Vec<u8>, limit: usize| {
        let length = stream.read(&mut buffer)?;
        if length == 0 || request.len() > limit || start.elapsed() > TIMEOUT {
            return Err(io::Error::from(io::ErrorKind::InvalidData));
        }
        request.extend_from_slice(&buffer[..length]);
        Ok(())
    };
    let end = loop {
        if let Some(end) = request.windows(4).position(|end| end == b"\r\n\r\n") {
            break end + 4;
        }
        read(&mut request, MAX_REQUEST)?;
    };
    let head = String::from_utf8_lossy(&request[..end]).into_owned();
    let mut body = request.split_off(end);
    let length = content_length(&head);
    if length > MAX_BODY {
        return Err(io::ErrorKind::InvalidData.into());
    }
    while body.len() < length {
        read(&mut body, MAX_BODY)?;
    }
    body.truncate(length);
    Ok((head, body))
}

/// 0 if it does not say.
fn content_length(head: &str) -> usize {
    let lines = head.split("\r\n").filter_map(|line| line.split_once(':'));
    let mut lengths = lines.filter(|(name, _)| name.trim().eq_ignore_ascii_case("Content-Length"));
    let length = lengths.next().map(|(_, value)| value.trim().parse());
    length.and_then(Result::ok).unwrap_or(0)
}

fn respond(
    request: &Request,
    body: &[u8],
    run: &impl Fn(Command) -> Option<Answer>,
) -> (&'static str, String) {
    if !request.is_for_this_computer() || request.is_from_web_page() {
        return ("403 Forbidden", error("web pages cannot use this"));
    }
    let command = match request.method {
        "GET" => Command::parse(&request.path).map_err(Refusal::bad),
        "POST" => Command::parse_post(&request.path, body),
        _ => Err(Refusal {
            status: "405 Method Not Allowed",
            message: "only GET and POST are supported".into(),
        }),
    };
    let command = match command {
        Ok(command) => command,
        Err(refusal) => return (refusal.status, error(&refusal.message)),
    };
    // Taken here, not to keep the app waiting: the app only says whether it can be.
    let screenshot = match command {
        Command::Screenshot(number) => Some(number),
        _ => None,
    };
    match run(command) {
        Some(Ok(value)) => match screenshot.map(screen::capture) {
            None => ("200 OK", value.to_string()),
            Some(Ok(screenshot)) => ("200 OK", json!(screenshot).to_string()),
            Some(Err(message)) => ("400 Bad Request", error(&message)),
        },
        Some(Err(refusal)) => (refusal.status, error(&refusal.message)),
        None => ("503 Service Unavailable", error("the app does not respond")),
    }
}

fn error(message: &str) -> String {
    json!({ "error": message }).to_string()
}

struct Request<'a> {
    method: &'a str,
    /// Decoded, and without what follows a `?`.
    path: String,
    headers: Vec<(&'a str, &'a str)>,
}

impl<'a> Request<'a> {
    fn parse(request: &'a str) -> Option<Self> {
        let mut lines = request.split("\r\n");
        let mut first = lines.next()?.split(' ');
        let (method, target, version) = (first.next()?, first.next()?, first.next()?);
        if !version.starts_with("HTTP/1.") || !target.starts_with('/') {
            return None;
        }
        let path = target.split('?').next()?;
        let headers = lines.take_while(|line| !line.is_empty());
        Some(Self {
            method,
            path: decode(path)?,
            headers: headers
                .map(|line| line.split_once(':'))
                .map(|header| header.map(|(name, value)| (name, value.trim())))
                .collect::<Option<_>>()?,
        })
    }

    fn header(&self, name: &str) -> Option<&str> {
        let is_named = |header: &&(&str, &str)| header.0.eq_ignore_ascii_case(name);
        self.headers.iter().find(is_named).map(|header| header.1)
    }

    /// A web page can give its own domain the address of this computer, and then
    /// the browser takes our answers for its own. The domain is still here.
    fn is_for_this_computer(&self) -> bool {
        self.header("Host").is_some_and(|host| {
            let name = host.split(':').next();
            matches!(name, Some("127.0.0.1" | "localhost"))
        })
    }

    /// Browsers add these headers, and pages cannot take them away. Writing the
    /// address by hand is allowed, to try things out.
    fn is_from_web_page(&self) -> bool {
        let site = self.header("Sec-Fetch-Site");
        self.header("Origin").is_some()
            || self.header("Referer").is_some()
            || site.is_some_and(|site| site != "none")
    }
}

/// Replaces codes such as `%20`. `None` if they are not valid.
fn decode(text: &str) -> Option<String> {
    let mut parts = text.split('%');
    let mut bytes = parts.next()?.as_bytes().to_vec();
    for part in parts {
        let digits = part.get(..2)?;
        if !digits.bytes().all(|digit| digit.is_ascii_hexdigit()) {
            return None;
        }
        bytes.push(u8::from_str_radix(digits, 16).ok()?);
        bytes.extend_from_slice(&part.as_bytes()[2..]);
    }
    String::from_utf8(bytes).ok()
}

#[cfg(test)]
mod tests {
    use std::io::{Read as _, Write as _};
    use std::net::{Ipv4Addr, TcpListener, TcpStream};
    use std::time::{Duration, Instant};

    use serde_json::json;

    use super::{Server, content_length, decode};
    use crate::api::command::{Command, Report};
    use crate::settings::Settings;
    use crate::state::InkState;

    /// On a port of its own. `clear` does as if the app did not respond.
    fn open() -> Server {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let server = Server::new(listener, |command| {
            if command == Command::Clear {
                return None;
            }
            let state = InkState::new(Settings::default());
            Some(Ok(match command {
                // How many shapes arrived.
                Command::Draw(request) => json!({ "ids": [request.shapes.len()] }),
                _ => json!(Report::new(&state)),
            }))
        });
        server.unwrap()
    }

    fn send(port: u16, request: &str) -> String {
        let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        stream.write_all(request.as_bytes()).unwrap();
        let mut response = String::new();
        stream.read_to_string(&mut response).unwrap();
        response
    }

    fn status(port: u16, path: &str, headers: &str) -> String {
        let request = format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n{headers}\r\n");
        let response = send(port, &request);
        response.split(' ').nth(1).unwrap().to_string()
    }

    #[test]
    fn the_answer_has_the_state() {
        let server = open();
        let port = server.port;
        let request = "GET /state?x=1 HTTP/1.1\r\nhost: localhost\r\n\r\n";
        let response = send(port, request);
        let (headers, body) = response.split_once("\r\n\r\n").unwrap();
        assert!(headers.starts_with("HTTP/1.1 200 OK\r\n"), "{headers}");
        assert!(headers.contains(&format!("Content-Length: {}", body.len())));
        let body: serde_json::Value = serde_json::from_str(body).unwrap();
        assert_eq!(body["tool"], "pen");
        assert_eq!(body["hex"], "#ff0000");
        assert_eq!(body["opacity"], 100);
    }

    #[test]
    fn mistakes_are_explained() {
        let server = open();
        let port = server.port;
        assert_eq!(status(port, "/color/%23ff7a00", ""), "200");
        assert_eq!(status(port, "/width/%2B1", ""), "200");
        assert_eq!(status(port, "/color/pink", ""), "400");
        assert_eq!(status(port, "/color/%zz", ""), "400");
        assert_eq!(status(port, "/clear", ""), "503");
        let post = "POST /undo HTTP/1.1\r\nHost: localhost\r\n\r\n";
        assert!(send(port, post).starts_with("HTTP/1.1 405"));
        assert!(send(port, "hello\r\n\r\n").starts_with("HTTP/1.1 400"));
    }

    #[test]
    fn shapes_arrive_in_the_body() {
        let server = open();
        let port = server.port;
        let shape = r#"{"kind": "arrow", "from": [0, 0], "to": [9, 9]}"#;
        let body = format!(r#"{{"shapes": [{shape}, {shape}]}}"#);
        let request = format!(
            "POST /draw HTTP/1.1\r\nHost: 127.0.0.1\r\ncontent-length: {}\r\n\r\n{body}",
            body.len()
        );
        let response = send(port, &request);
        assert!(response.starts_with("HTTP/1.1 200 OK"), "{response}");
        assert!(response.ends_with(r#"{"ids":[2]}"#), "{response}");
        let wrong = "POST /draw HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: 1\r\n\r\n{";
        assert!(send(port, wrong).starts_with("HTTP/1.1 400"));
        assert_eq!(status(port, "/draw", ""), "400");
    }

    #[test]
    fn the_length_of_the_body_is_read_from_the_headers() {
        assert_eq!(
            content_length("POST / HTTP/1.1\r\nContent-Length: 12\r\n\r\n"),
            12
        );
        assert_eq!(content_length("GET / HTTP/1.1\r\nHost: x\r\n\r\n"), 0);
    }

    #[test]
    fn web_pages_are_rejected() {
        let server = open();
        let port = server.port;
        for headers in [
            "Origin: https://example.com\r\n",
            "Origin: null\r\n",
            "referer: https://example.com/\r\n",
            "Sec-Fetch-Site: cross-site\r\n",
            "sec-fetch-site: same-origin\r\n",
        ] {
            assert_eq!(status(port, "/state", headers), "403", "{headers}");
        }
        // Written by hand in the address bar.
        assert_eq!(status(port, "/state", "Sec-Fetch-Site: none\r\n"), "200");

        // Domains that point to this computer.
        for host in [
            "Host: example.com\r\n",
            "Host: localhost.example.com\r\n",
            "",
        ] {
            let request = format!("GET /state HTTP/1.1\r\n{host}\r\n");
            assert!(send(port, &request).starts_with("HTTP/1.1 403"), "{host}");
        }
    }

    #[test]
    fn an_app_that_says_nothing_does_not_block_the_others() {
        let server = open();
        let port = server.port;
        let _silent = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
        assert_eq!(status(port, "/state", ""), "200");
    }

    #[test]
    fn it_can_be_turned_off_and_on() {
        let server = open();
        let port = server.port;
        assert_eq!(status(port, "/state", ""), "200");
        drop(server);
        // The threads may need a moment.
        let start = Instant::now();
        while TcpListener::bind((Ipv4Addr::LOCALHOST, port)).is_err() {
            assert!(start.elapsed() < Duration::from_secs(5));
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    #[test]
    fn codes_are_replaced() {
        assert_eq!(decode("/a%20b%2Bc").as_deref(), Some("/a b+c"));
        assert_eq!(decode("/%C3%B1").as_deref(), Some("/ñ"));
        for text in ["%", "%1", "%+1", "%ñ", "%ff"] {
            assert_eq!(decode(text), None, "{text}");
        }
    }
}
