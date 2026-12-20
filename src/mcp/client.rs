//! Talks to the API of the gis that is running (see `crate::api`), and
//! starts it if it is not.

use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::settings::file;

/// Windows tries again for a couple of seconds before saying that nobody listens.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const WRITE_TIMEOUT: Duration = Duration::from_secs(5);
/// Screenshots can be several megabytes.
const READ_TIMEOUT: Duration = Duration::from_secs(15);
/// For the app to listen, once it is started.
const START_TIMEOUT: Duration = Duration::from_secs(10);
const RETRY_DELAY: Duration = Duration::from_millis(250);

pub const NOT_RUNNING: &str =
    "gis is not running and could not be started. Ask the user to open it.";
pub const TURNED_OFF: &str = "Control from other apps is off: the user can turn it on in \
     the settings of gis, General tab.";

/// What the tools need from the app. A trait, so that tests can do without it.
pub trait Api {
    fn get(&mut self, path: &str) -> Result<Value, ApiError>;
    fn post(&mut self, path: &str, body: &Value) -> Result<Value, ApiError>;
}

#[derive(Clone, Debug, PartialEq)]
pub struct ApiError {
    /// Of the answer, if the app answered.
    pub status: Option<u16>,
    /// For the assistant to read.
    pub message: String,
}

impl ApiError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            status: None,
            message: message.into(),
        }
    }
}

/// The app itself, over HTTP.
#[derive(Default)]
pub struct Http {
    /// When the app was last started, not to start it again while it starts.
    started: Option<Instant>,
}

impl Api for Http {
    fn get(&mut self, path: &str) -> Result<Value, ApiError> {
        self.request("GET", path, None)
    }

    fn post(&mut self, path: &str, body: &Value) -> Result<Value, ApiError> {
        self.request("POST", path, Some(body))
    }
}

impl Http {
    /// Starts the app if nobody listens, and then waits for it.
    fn request(
        &mut self,
        method: &str,
        path: &str,
        body: Option<&Value>,
    ) -> Result<Value, ApiError> {
        let body = body.map(|body| body.to_string());
        // The port is read each time: the user may change it.
        let send = || exchange(port()?, method, path, body.as_deref());
        match send() {
            Err(Failure::NotListening) => {}
            result => return finish(result),
        }
        if !self.start() {
            return Err(ApiError::new(NOT_RUNNING));
        }
        let deadline = Instant::now() + START_TIMEOUT;
        loop {
            thread::sleep(RETRY_DELAY);
            match send() {
                Err(Failure::NotListening) if Instant::now() < deadline => {}
                result => return finish(result),
            }
        }
    }

    /// Whether it may be starting.
    fn start(&mut self) -> bool {
        if self
            .started
            .is_some_and(|started| started.elapsed() < START_TIMEOUT)
        {
            return true;
        }
        self.started = Some(Instant::now());
        match launch() {
            Ok(()) => true,
            Err(error) => {
                eprintln!("gis cannot be started: {error}");
                false
            }
        }
    }
}

/// The same program, without `--mcp`. It never writes to our stdout.
fn launch() -> io::Result<()> {
    let mut command = Command::new(std::env::current_exe()?);
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt as _;

        const DETACHED_PROCESS: u32 = 0x0000_0008;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;
        // Without a console, and, if the assistant allows it, out of its job, so
        // that closing the assistant does not close the app.
        let flags = DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP;
        command.creation_flags(flags | CREATE_BREAKAWAY_FROM_JOB);
        if command.spawn().is_ok() {
            return Ok(());
        }
        command.creation_flags(flags);
    }
    // It is not waited for: it goes on after we end.
    command.spawn().map(drop)
}

fn port() -> Result<u16, ApiError> {
    let settings = file::path()
        .map(|path| file::load(&path))
        .unwrap_or_default();
    settings.api_port.ok_or_else(|| ApiError::new(TURNED_OFF))
}

#[derive(Debug)]
enum Failure {
    /// Nothing is listening on the port.
    NotListening,
    Other(ApiError),
}

impl From<ApiError> for Failure {
    fn from(error: ApiError) -> Self {
        Self::Other(error)
    }
}

fn finish(result: Result<Value, Failure>) -> Result<Value, ApiError> {
    result.map_err(|failure| match failure {
        Failure::NotListening => ApiError::new(NOT_RUNNING),
        Failure::Other(error) => error,
    })
}

/// One request, on a connection of its own.
fn exchange(port: u16, method: &str, path: &str, body: Option<&str>) -> Result<Value, Failure> {
    let address = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let mut stream = match TcpStream::connect_timeout(&address, CONNECT_TIMEOUT) {
        Ok(stream) => stream,
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::ConnectionRefused | io::ErrorKind::TimedOut
            ) =>
        {
            return Err(Failure::NotListening);
        }
        Err(error) => return Err(lost(error)),
    };
    let response = talk(&mut stream, &request(port, method, path, body)).map_err(lost)?;
    parse(&response).map_err(Failure::Other)
}

fn lost(error: io::Error) -> Failure {
    Failure::Other(ApiError::new(format!("gis could not be reached: {error}")))
}

/// Without `Origin` or `Referer`, which the API takes for web pages.
fn request(port: u16, method: &str, path: &str, body: Option<&str>) -> String {
    let mut request = format!(
        "{method} {path} HTTP/1.1\r\n\
         Host: 127.0.0.1:{port}\r\n\
         Accept: application/json\r\n\
         Connection: close\r\n"
    );
    if let Some(body) = body {
        request += &format!(
            "Content-Type: application/json\r\nContent-Length: {}\r\n",
            body.len()
        );
    }
    request += "\r\n";
    request += body.unwrap_or_default();
    request
}

fn talk(stream: &mut TcpStream, request: &str) -> io::Result<Vec<u8>> {
    stream.set_read_timeout(Some(READ_TIMEOUT))?;
    stream.set_write_timeout(Some(WRITE_TIMEOUT))?;
    stream.write_all(request.as_bytes())?;
    stream.flush()?;
    read_response(stream)
}

/// Up to the end of its `Content-Length`, or of the connection if it has none.
fn read_response(stream: &mut impl Read) -> io::Result<Vec<u8>> {
    let mut response = Vec::new();
    let mut buffer = vec![0; 64 * 1024];
    let mut total: Option<usize> = None;
    while total.is_none_or(|total| response.len() < total) {
        let length = stream.read(&mut buffer)?;
        if length == 0 {
            break;
        }
        response.extend_from_slice(&buffer[..length]);
        if total.is_none() {
            total = head_length(&response)
                .and_then(|head| Some(head + content_length(&response[..head])?));
        }
    }
    Ok(response)
}

/// Of the status line and the headers, with the empty line after them.
fn head_length(response: &[u8]) -> Option<usize> {
    let end = response.windows(4).position(|end| end == b"\r\n\r\n")?;
    Some(end + 4)
}

fn content_length(head: &[u8]) -> Option<usize> {
    String::from_utf8_lossy(head).lines().find_map(|line| {
        let (name, value) = line.split_once(':')?;
        if !name.trim().eq_ignore_ascii_case("content-length") {
            return None;
        }
        value.trim().parse().ok()
    })
}

/// The JSON of the body, or the `error` it has if the status is not a success.
fn parse(response: &[u8]) -> Result<Value, ApiError> {
    let not_http = || ApiError::new("gis gave an answer that is not HTTP");
    let head = head_length(response).ok_or_else(not_http)?;
    let status: u16 = String::from_utf8_lossy(&response[..head])
        .split_whitespace()
        .nth(1)
        .and_then(|code| code.parse().ok())
        .ok_or_else(not_http)?;
    let mut body = &response[head..];
    if let Some(length) = content_length(&response[..head]) {
        body = &body[..length.min(body.len())];
    }
    let json = serde_json::from_slice::<Value>(body);
    match (status, json) {
        (200..=299, Ok(value)) => Ok(value),
        (200..=299, Err(_)) => Err(ApiError {
            status: Some(status),
            message: "gis gave an answer that is not JSON".into(),
        }),
        (_, json) => {
            let message = json
                .ok()
                .and_then(|json| json["error"].as_str().map(String::from))
                .unwrap_or_else(|| format!("gis answered with the status {status}"));
            Err(ApiError {
                status: Some(status),
                message,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::{self, Read, Write as _};
    use std::net::{Ipv4Addr, TcpListener};
    use std::thread;

    use serde_json::json;

    use super::{ApiError, Failure, exchange, parse, read_response, request};

    /// Gives one piece on each read, and then fails as if it waited too long.
    struct Pieces(Vec<&'static [u8]>);

    impl Read for Pieces {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            if self.0.is_empty() {
                return Err(io::ErrorKind::TimedOut.into());
            }
            let piece = self.0.remove(0);
            buffer[..piece.len()].copy_from_slice(piece);
            Ok(piece.len())
        }
    }

    #[test]
    fn requests_say_who_they_are_for_and_how_long_they_are() {
        let text = request(47800, "POST", "/draw", Some("{}"));
        assert!(text.starts_with("POST /draw HTTP/1.1\r\n"), "{text}");
        assert!(text.contains("Host: 127.0.0.1:47800\r\n"), "{text}");
        assert!(text.contains("Content-Length: 2\r\n"), "{text}");
        assert!(text.contains("Connection: close\r\n"), "{text}");
        assert!(text.ends_with("\r\n\r\n{}"), "{text}");
        assert!(!text.contains("Origin") && !text.contains("Referer"));

        let text = request(5000, "GET", "/screens", None);
        assert!(text.ends_with("Connection: close\r\n\r\n"), "{text}");
        assert!(!text.contains("Content-Length"), "{text}");
    }

    #[test]
    fn answers_are_read_up_to_their_length_without_waiting_for_more() {
        let mut pieces = Pieces(vec![
            &b"HTTP/1.1 200 OK\r\nContent-"[..],
            &b"Length: 7\r\n\r\n{\"a\""[..],
            &b":1}"[..],
        ]);
        let response = read_response(&mut pieces).unwrap();
        assert_eq!(parse(&response), Ok(json!({"a": 1})));
    }

    #[test]
    fn answers_without_a_length_are_read_to_the_end() {
        let mut response: &[u8] = b"HTTP/1.1 200 OK\r\n\r\n{\"ids\":[1]}";
        let response = read_response(&mut response).unwrap();
        assert_eq!(parse(&response), Ok(json!({"ids": [1]})));
    }

    #[test]
    fn errors_have_the_status_and_the_message_of_the_app() {
        let body = r#"{"error":"not now"}"#;
        let response = format!(
            "HTTP/1.1 403 Forbidden\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        );
        let expected = ApiError {
            status: Some(403),
            message: "not now".into(),
        };
        assert_eq!(parse(response.as_bytes()), Err(expected));
        assert_eq!(parse(b"hello").unwrap_err().status, None);
        let response = b"HTTP/1.1 500 Oops\r\n\r\n<html>";
        assert_eq!(parse(response).unwrap_err().status, Some(500));
    }

    #[test]
    fn a_whole_exchange_goes_over_tcp() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let body = r#"{"shapes":[]}"#;
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut received = Vec::new();
            let mut buffer = [0; 1024];
            while !received.ends_with(body.as_bytes()) {
                let length = stream.read(&mut buffer).unwrap();
                assert_ne!(length, 0);
                received.extend_from_slice(&buffer[..length]);
            }
            let answer = r#"{"ids":[4,5]}"#;
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{answer}",
                answer.len()
            )
            .unwrap();
            String::from_utf8(received).unwrap()
        });
        let answer = exchange(port, "POST", "/draw", Some(body)).unwrap();
        assert_eq!(answer, json!({"ids": [4, 5]}));
        let received = server.join().unwrap();
        assert!(
            received.starts_with("POST /draw HTTP/1.1\r\n"),
            "{received}"
        );
        assert!(received.contains(&format!("Host: 127.0.0.1:{port}\r\n")));
    }

    #[test]
    fn a_closed_port_is_not_listening() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        drop(listener);
        let result = exchange(port, "GET", "/screens", None);
        assert!(matches!(result, Err(Failure::NotListening)), "{result:?}");
    }
}
