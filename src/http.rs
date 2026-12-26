//! a small http/1.1 server. it sits behind tailscale serve, never on the open internet.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::io::{BufRead, BufReader, Read, Write, copy, sink};
use std::time::Duration;
use std::sync::Arc;
use std::thread;

const MAX_HEAD: u64 = 32 * 1024;
const MAX_BODY: usize = 64 * 1024;
/// how much of a refused request to read and throw away
const MAX_LEFTOVER: u64 = 2 * 1024 * 1024;
const MAX_CONNECTIONS: usize = 32;
const TIMEOUT: Duration = Duration::from_secs(15);

/// the main pages load nothing from anywhere else.
const STRICT: &str = "default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self'; \
    connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";
/// a parsed request.
#[derive(Debug, Default)]
pub struct Request {
    pub method: String,
    pub path: String,
    pub query: Vec<(String, String)>,
    /// names are lowercase
    pub headers: Vec<(String, String)>,
    pub body: String,
}

impl Request {
    /// a header's value. repeated headers count as missing, so they can't be used to
    /// slip a second value past a check.
    pub fn header(&self, name: &str) -> Option<&str> {
        let mut found = self.headers.iter().filter(|(n, _)| n == name);
        match (found.next(), found.next()) {
            (Some((_, value)), None) => Some(value),
            _ => None,
        }
    }

    /// a cookie's value. one sent twice counts as missing, like a repeated header.
    pub fn cookie(&self, name: &str) -> Option<&str> {
        let pairs = self.header("cookie")?.split(';');
        let mut found =
            pairs.filter_map(|pair| pair.trim().split_once('=').filter(|(n, _)| *n == name));
        match (found.next(), found.next()) {
            (Some((_, value)), None) => Some(value),
            _ => None,
        }
    }

    /// a query parameter, if it isn't empty.
    pub fn param(&self, name: &str) -> Option<&str> {
        let found = self.query.iter().find(|(n, _)| n == name);
        found
            .map(|(_, value)| value.as_str())
            .filter(|value| !value.is_empty())
    }
}

/// a response to send.
#[derive(Debug)]
pub struct Response {
    pub status: u16,
    pub kind: &'static str,
    pub headers: Vec<(&'static str, String)>,
    pub body: Vec<u8>,
}

impl Response {
    /// a response with a body and content type.
    pub fn new(status: u16, kind: &'static str, body: impl Into<Vec<u8>>) -> Response {
        Response {
            status,
            kind,
            headers: Vec::new(),
            body: body.into(),
        }
    }

    /// for every page without plaid's script, error pages included. the opener policy means a
    /// window opened by /connect can't be read from there, and one page without it would be a
    /// way around the limits on that page.
    pub fn isolated(mut self) -> Response {
        self.headers.extend([
            ("Content-Security-Policy", STRICT.to_string()),
            ("Cross-Origin-Opener-Policy", "same-origin".to_string()),
        ]);
        self
    }
}

/// decodes %xx and + in a query string.
fn decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let (mut out, mut i) = (Vec::with_capacity(bytes.len()), 0);
    while i < bytes.len() {
        let hex = bytes
            .get(i + 1..i + 3)
            .and_then(|h| std::str::from_utf8(h).ok());
        let code = hex.filter(|h| h.bytes().all(|b| b.is_ascii_hexdigit()));
        match (bytes[i], code.and_then(|h| u8::from_str_radix(h, 16).ok())) {
            (b'%', Some(byte)) => {
                out.push(byte);
                i += 2;
            }
            (b'+', _) => out.push(b' '),
            (byte, _) => out.push(byte),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// reads one request, refusing anything oversized or oddly framed.
fn read_request(stream: impl Read) -> Result<Request, u16> {
    let mut reader = BufReader::new(stream);
    let mut head = (&mut reader).take(MAX_HEAD);
    let mut line = String::new();
    let mut next_line = || -> Result<String, u16> {
        line.clear();
        head.read_line(&mut line).map_err(|_| 400u16)?;
        // no newline means the limit was hit or the connection dropped
        line.strip_suffix('\n')
            .map(|l| l.trim_end_matches('\r').to_string())
            .ok_or(431)
    };
    let first = next_line()?;
    let mut parts = first.split(' ');
    let (Some(method), Some(target), Some(version)) = (parts.next(), parts.next(), parts.next())
    else {
        return Err(400);
    };
    if !version.starts_with("HTTP/1.") || !target.starts_with('/') {
        return Err(400);
    }
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let pairs = query.split('&').filter(|pair| !pair.is_empty());
    let mut request = Request {
        method: method.to_string(),
        path: path.to_string(),
        query: pairs
            .map(|pair| pair.split_once('=').unwrap_or((pair, "")))
            .map(|(name, value)| (decode(name), decode(value)))
            .collect(),
        ..Request::default()
    };
    loop {
        let line = next_line()?;
        if line.is_empty() {
            break;
        }
        let (name, value) = line.split_once(':').ok_or(400u16)?;
        request
            .headers
            .push((name.to_lowercase(), value.trim().to_string()));
    }
    if request
        .headers
        .iter()
        .any(|(name, _)| name == "transfer-encoding")
    {
        return Err(411);
    }
    if request
        .headers
        .iter()
        .any(|(name, _)| name == "content-length")
    {
        let length = request
            .header("content-length")
            .and_then(|v| v.parse::<usize>().ok());
        let length = length.ok_or(400u16)?;
        if length > MAX_BODY {
            return Err(413);
        }
        let mut body = vec![0; length];
        reader.read_exact(&mut body).map_err(|_| 400u16)?;
        request.body = String::from_utf8(body).map_err(|_| 400u16)?;
    }
    Ok(request)
}

/// the standard phrase for a status.
fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        409 => "Conflict",
        411 => "Length Required",
        413 => "Content Too Large",
        429 => "Too Many Requests",
        431 => "Request Header Fields Too Large",
        502 => "Bad Gateway",
        503 => "Service Unavailable",
        _ => "Internal Server Error",
    }
}

/// writes a response and closes the connection.
fn write_response(mut stream: &TcpStream, response: &Response) {
    let mut head = format!(
        "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n",
        response.status,
        reason(response.status),
        response.kind,
        response.body.len()
    );
    for (name, value) in &response.headers {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    head.push_str("\r\n");
    // the browser may already be gone, and there is nobody else to tell
    let _ = stream
        .write_all(head.as_bytes())
        .and_then(|()| stream.write_all(&response.body));
}

/// handles one connection from start to finish.
fn serve_one(stream: &TcpStream, handler: &(dyn Fn(&Request) -> Response + Send + Sync)) {
    let limits = stream.set_read_timeout(Some(TIMEOUT));
    if limits
        .and_then(|()| stream.set_write_timeout(Some(TIMEOUT)))
        .is_err()
    {
        return;
    }
    let request = read_request(stream);
    let refused = request.is_err();
    let response = match request {
        // a bug in one page must not take the whole server down
        Ok(request) => catch_unwind(AssertUnwindSafe(|| handler(&request))).unwrap_or_else(|_| {
            Response::new(500, "text/plain", "something broke, see the log").isolated()
        }),
        Err(status) => Response::new(status, "text/plain", reason(status)).isolated(),
    };
    write_response(stream, &response);
    if refused && stream.shutdown(Shutdown::Write).is_ok() {
        // closing with input unread would cut our answer off, and tailscale would then show an
        // error page of its own, without our headers
        let _ = copy(&mut stream.take(MAX_LEFTOVER), &mut sink());
    }
}

/// accepts connections forever, one short-lived thread each.
pub fn serve(
    listener: &TcpListener,
    handler: Arc<dyn Fn(&Request) -> Response + Send + Sync>,
) -> ! {
    let active = Arc::new(AtomicUsize::new(0));
    loop {
        let Ok((stream, _)) = listener.accept() else {
            // usually out of file descriptors, which clears as connections close
            thread::sleep(Duration::from_millis(100));
            continue;
        };
        if active.fetch_add(1, Ordering::SeqCst) >= MAX_CONNECTIONS {
            write_response(
                &stream,
                &Response::new(503, "text/plain", "busy").isolated(),
            );
            active.fetch_sub(1, Ordering::SeqCst);
            continue;
        }
        let (handler, active) = (Arc::clone(&handler), Arc::clone(&active));
        thread::spawn(move || {
            serve_one(&stream, handler.as_ref());
            active.fetch_sub(1, Ordering::SeqCst);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::{Request, decode, read_request};

    /// parses raw request text.
    fn read(raw: &str) -> Result<Request, u16> {
        read_request(raw.as_bytes())
    }

    #[test]
    fn reads_a_request() {
        let raw = "POST /api/x?q=a%26b+c&m= HTTP/1.1\r\nHost: h\r\nContent-Length: 2\r\n\r\n{}";
        let request = read(raw).expect("valid request");
        assert_eq!(
            (request.method.as_str(), request.path.as_str()),
            ("POST", "/api/x")
        );
        assert_eq!(
            (request.param("q"), request.param("m")),
            (Some("a&b c"), None)
        );
        assert_eq!(
            (request.header("host"), request.body.as_str()),
            (Some("h"), "{}")
        );
    }

    #[test]
    fn refuses_bad_framing() {
        let ask = |rest: &str| read(&format!("GET / HTTP/1.1\r\n{rest}\r\n\r\n")).map(|_| ());
        assert_eq!(ask("Transfer-Encoding: chunked"), Err(411));
        assert_eq!(ask("Content-Length: 999999"), Err(413));
        assert_eq!(ask("Content-Length: -1"), Err(400));
        assert_eq!(ask("Content-Length: 0\r\nContent-Length: 5"), Err(400));
        assert_eq!(ask(&format!("X: {}", "a".repeat(40_000))), Err(431));
        assert_eq!(read("nonsense\r\n\r\n").map(|_| ()), Err(400));
        assert_eq!(read("GET / HTTP/1.1\r\nHost: h").map(|_| ()), Err(431));
    }

    #[test]
    fn repeated_headers_count_as_missing() {
        let raw = "GET / HTTP/1.1\r\nTailscale-User-Login: a\r\ntailscale-user-login: b\r\n\r\n";
        assert_eq!(
            read(raw).expect("valid").header("tailscale-user-login"),
            None
        );
    }

    #[test]
    fn reads_cookies() {
        let cookie = |line: &str| {
            let raw = format!("GET / HTTP/1.1\r\nCookie: {line}\r\n\r\n");
            read(&raw).expect("valid").cookie("a").map(str::to_string)
        };
        assert_eq!(cookie("b=1; a=2; xa=3").as_deref(), Some("2"));
        assert_eq!(cookie("a=1; a=2"), None);
        assert_eq!(cookie("b=a=1"), None);
    }

    #[test]
    fn decodes_without_panicking() {
        assert_eq!(decode("%F0%9F%8D%95+x"), "🍕 x");
        assert_eq!(decode("100%"), "100%");
        assert_eq!(decode("%é%+1"), "%é% 1");
    }
}
