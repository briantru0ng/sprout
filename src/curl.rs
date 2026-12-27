//! sends json with the system's curl, which brings trusted tls.

use std::process::{Command, Stdio};
use std::io::Write;

/// the largest answer to accept, so a wrong address can't fill the memory
const MAX_ANSWER: usize = 4 * 1024 * 1024;

/// one request to make.
pub struct Post<'a> {
    pub url: &'a str,
    pub header: &'a str,
    pub body: &'a str,
    /// give up after this many seconds
    pub seconds: u32,
    /// skip any configured proxy, for machines on our own network
    pub direct: bool,
}

/// quotes a value for curl's config format.
fn quote(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

/// sends a request and returns (status, body). status 0 means no answer.
pub fn post(request: &Post) -> (u16, String) {
    // everything goes through stdin, since arguments are visible to other processes
    let mut config = format!(
        "url = {}\nheader = \"Content-Type: application/json\"\nheader = {}\ndata-raw = {}\n\
         max-time = {}\n",
        quote(request.url),
        quote(request.header),
        quote(request.body),
        request.seconds
    );
    if request.direct {
        config.push_str("noproxy = \"*\"\n");
    }
    run(&config)
}

/// reads an address on our own network, skipping any configured proxy.
pub fn get(url: &str, seconds: u32) -> (u16, String) {
    run(&format!(
        "url = {}\nmax-time = {seconds}\nnoproxy = \"*\"\nmax-filesize = {MAX_ANSWER}\n",
        quote(url)
    ))
}

/// runs curl with these settings.
fn run(config: &str) -> (u16, String) {
    let config = format!("{config}write-out = \"\\n%{{http_code}}\"\n");
    let started = Command::new("curl")
        // -q must come first: it stops a stray .curlrc from changing anything
        .args(["-q", "--silent", "--proto", "=https,http", "--config", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn();
    let Ok(mut child) = started else {
        return (0, String::new());
    };
    if let Some(mut stdin) = child.stdin.take() {
        // a broken pipe shows up as a missing status below
        let _ = stdin.write_all(config.as_bytes());
    }
    let Ok(output) = child.wait_with_output() else {
        return (0, String::new());
    };
    let text = String::from_utf8_lossy(&output.stdout);
    let (body, status) = text.rsplit_once('\n').unwrap_or(("", "0"));
    (status.trim().parse().unwrap_or(0), body.to_string())
}

#[cfg(test)]
mod tests {
    use super::quote;

    #[test]
    fn quotes_for_curl() {
        assert_eq!(quote(r#"{"a":"b\"c"}"#), r#""{\"a\":\"b\\\"c\"}""#);
    }
}
