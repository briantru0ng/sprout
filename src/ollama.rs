//! talks to an ollama server on your own network.

use std::net::{IpAddr, Ipv6Addr};
use crate::json::{Json, obj};
use crate::curl::{Post, post};

/// the first request may have to load the model into memory
const PATIENCE: u32 = 180;
/// stops a confused model from writing forever
const MAX_TOKENS: i64 = 1500;

/// which server and model to use.
#[derive(Clone, Debug)]
pub struct Ollama {
    pub url: String,
    pub model: String,
}

/// true for addresses that can only be on your own network or tailnet.
fn is_own_network(host: &str) -> bool {
    match host.trim_matches(['[', ']']).parse::<IpAddr>() {
        Ok(IpAddr::V4(ip)) => {
            let [a, b, ..] = ip.octets();
            // 100.64.0.0/10 is where tailscale puts its addresses
            ip.is_loopback() || ip.is_private() || (a == 100 && (64..128).contains(&b))
        }
        Ok(IpAddr::V6(ip)) => ip == Ipv6Addr::LOCALHOST || ip.is_unique_local(),
        Err(_) => {
            const SUFFIXES: [&str; 5] = [".ts.net", ".local", ".lan", ".internal", ".home.arpa"];
            !host.is_empty()
                && (!host.contains('.') || SUFFIXES.iter().any(|end| host.ends_with(end)))
        }
    }
}

impl Ollama {
    /// checks the settings, so purchases can't be sent off your network by a typo.
    pub fn new(url: &str, model: &str) -> Result<Ollama, String> {
        let url = url.trim_end_matches('/').to_lowercase();
        let rest = url.strip_prefix("http://").or(url.strip_prefix("https://"));
        let rest = rest.filter(|rest| !rest.contains(['/', '@', '?', '#', ' ']));
        let host = rest.map(|rest| match rest.rsplit_once(':') {
            Some((host, port)) if port.bytes().all(|b| b.is_ascii_digit()) => host,
            _ => rest,
        });
        let host = host.ok_or("OLLAMA_URL must look like http://100.64.0.5:11434")?;
        if !is_own_network(host) {
            return Err(format!(
                "OLLAMA_URL must be on your own network, and {host} isn't"
            ));
        }
        // ollama forwards these to its own servers, even through a local address
        let name = model.to_lowercase();
        if name.ends_with(":cloud") || name.ends_with("-cloud") {
            return Err(format!(
                "OLLAMA_MODEL can't be {model}: cloud models leave your network"
            ));
        }
        Ok(Ollama {
            url,
            model: model.to_string(),
        })
    }

    /// asks for json that follows a schema. the caller must still check every value:
    /// some models ignore the schema when thinking is switched off.
    pub fn ask(&self, rules: &str, question: &str, schema: Json) -> Result<Json, String> {
        let message =
            |role: &str, content: &str| obj([("role", role.into()), ("content", content.into())]);
        let rules = format!("{rules}\nAnswer only with JSON that follows this schema: {schema}");
        let body = obj([
            ("model", self.model.as_str().into()),
            (
                "messages",
                vec![message("system", &rules), message("user", question)].into(),
            ),
            ("format", schema),
            ("stream", false.into()),
            // reasoning would only make these small jobs slower
            ("think", false.into()),
            (
                "options",
                obj([
                    ("temperature", 0.into()),
                    ("num_predict", MAX_TOKENS.into()),
                ]),
            ),
        ]);
        let (status, text) = post(&Post {
            url: &format!("{}/api/chat", self.url),
            header: "Accept: application/json",
            body: &body.to_string(),
            seconds: PATIENCE,
            direct: true,
        });
        if status == 0 {
            return Err(format!("no answer from {}", self.url));
        }
        let answer = Json::parse(&text).unwrap_or(Json::Null);
        if status != 200 {
            let reason = answer
                .get("error")
                .str()
                .unwrap_or("no reason given")
                .to_string();
            return Err(format!("ollama answered {status}: {reason}"));
        }
        let content = answer
            .get("message")
            .get("content")
            .str()
            .unwrap_or_default();
        // tolerate a code fence or a stray sentence around the json
        let inner = content
            .find('{')
            .zip(content.rfind('}'))
            .filter(|(start, end)| start < end);
        inner
            .and_then(|(start, end)| Json::parse(&content[start..=end]).ok())
            .ok_or_else(|| format!("{} didn't answer with usable json", self.model))
    }
}

/// a schema for an object whose listed fields are all required.
pub fn object_of<const N: usize>(fields: [(&str, Json); N]) -> Json {
    let names: Vec<Json> = fields.iter().map(|(name, _)| (*name).into()).collect();
    obj([
        ("type", "object".into()),
        ("properties", obj(fields)),
        ("required", names.into()),
    ])
}

/// a schema for a list.
pub fn list_of(items: Json) -> Json {
    obj([("type", "array".into()), ("items", items)])
}

/// a schema for one of a fixed set of words.
pub fn one_of(words: Vec<Json>) -> Json {
    obj([("type", "string".into()), ("enum", words.into())])
}

/// a schema for a plain type, like string or integer.
pub fn plain(kind: &str) -> Json {
    obj([("type", kind.into())])
}

#[cfg(test)]
mod tests {
    use super::Ollama;

    #[test]
    fn stays_on_your_own_network() {
        for url in [
            "http://100.101.102.103:11434",
            "http://192.168.8.50:11434/",
            "https://nas.tail1234.ts.net",
            "http://127.0.0.1:11434",
            "http://ollama:11434",
            "http://[fd7a:115c:a1e0::1]:11434",
        ] {
            assert!(Ollama::new(url, "qwen3.5:9b").is_ok(), "should allow {url}");
        }
        for url in [
            "https://ollama.com",
            "http://8.8.8.8:11434",
            "http://100.128.0.1:11434",
            "http://192.168.8.50@evil.com",
            "http://evil.com/192.168.8.50",
            "http://nas.ts.net.evil.com",
            "ftp://nas",
            "http://",
        ] {
            assert!(
                Ollama::new(url, "qwen3.5:9b").is_err(),
                "should refuse {url}"
            );
        }
    }

    #[test]
    fn refuses_cloud_models() {
        for model in ["gpt-oss:120b-cloud", "gemma4:cloud", "X:Cloud"] {
            assert!(
                Ollama::new("http://nas:11434", model).is_err(),
                "should refuse {model}"
            );
        }
    }
}
