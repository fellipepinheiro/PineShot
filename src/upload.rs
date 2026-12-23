//! Envio de arquivos: uploaders personalizados compatíveis com o formato .sxcu
//! (Custom Uploader), um destino Imgur pronto e encurtadores de URL.

use anyhow::{anyhow, bail, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
#[cfg(windows)]
use std::sync::Arc;
use std::{collections::BTreeMap, path::Path, time::Duration};

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct CustomUploader {
    #[serde(rename = "Name")]
    pub name: String,
    #[serde(rename = "DestinationType")]
    pub destination_type: String,
    #[serde(rename = "RequestMethod", alias = "RequestType")]
    pub request_method: String,
    #[serde(rename = "RequestURL")]
    pub request_url: String,
    #[serde(rename = "Parameters")]
    pub parameters: BTreeMap<String, String>,
    #[serde(rename = "Headers")]
    pub headers: BTreeMap<String, String>,
    /// "MultipartFormData" | "Binary" | "FormURLEncoded" | "JSON" | "None"
    #[serde(rename = "Body")]
    pub body: String,
    #[serde(rename = "Arguments")]
    pub arguments: BTreeMap<String, String>,
    #[serde(rename = "FileFormName")]
    pub file_form_name: String,
    #[serde(rename = "URL")]
    pub url: String,
    #[serde(rename = "ThumbnailURL")]
    pub thumbnail_url: String,
    #[serde(rename = "DeletionURL")]
    pub deletion_url: String,
    #[serde(rename = "ErrorMessage")]
    pub error_message: String,
}

#[derive(Clone, Debug, Default)]
#[allow(dead_code)]
pub struct UploadResult {
    pub url: String,
    pub deletion_url: Option<String>,
    pub short_url: Option<String>,
    pub thumbnail_url: Option<String>,
}

impl CustomUploader {
    pub fn new_template() -> Self {
        Self {
            name: "Meu servidor".into(),
            destination_type: "ImageUploader, FileUploader".into(),
            request_method: "POST".into(),
            request_url: "https://exemplo.com/upload".into(),
            body: "MultipartFormData".into(),
            file_form_name: "file".into(),
            url: "{json:url}".into(),
            ..Default::default()
        }
    }

    pub fn imgur(client_id: &str) -> Self {
        let mut headers = BTreeMap::new();
        headers.insert("Authorization".into(), format!("Client-ID {}", client_id.trim()));
        Self {
            name: "Imgur".into(),
            destination_type: "ImageUploader".into(),
            request_method: "POST".into(),
            request_url: "https://api.imgur.com/3/image".into(),
            headers,
            body: "MultipartFormData".into(),
            file_form_name: "image".into(),
            url: "{json:data.link}".into(),
            deletion_url: "https://imgur.com/delete/{json:data.deletehash}".into(),
            error_message: "{json:data.error}".into(),
            ..Default::default()
        }
    }

    /// Encurtador que recebe o link em `{input}` e responde o link curto em texto puro.
    pub fn simple_shortener(name: &str, request_url: &str) -> Self {
        Self {
            name: name.into(),
            destination_type: "URLShortener".into(),
            request_method: "GET".into(),
            request_url: request_url.into(),
            body: "None".into(),
            url: "{response}".into(),
            ..Default::default()
        }
    }

    pub fn new_shortener_template() -> Self {
        Self {
            name: "Meu encurtador".into(),
            destination_type: "URLShortener".into(),
            request_method: "POST".into(),
            request_url: "https://exemplo.com/api/shorten".into(),
            body: "JSON".into(),
            arguments: [("url".to_string(), "{input}".to_string())].into(),
            url: "{json:short_url}".into(),
            ..Default::default()
        }
    }

    /// Importa um arquivo .sxcu (JSON do Custom Uploader).
    pub fn from_sxcu(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path).context("ler arquivo .sxcu")?;
        let text = text.trim_start_matches('\u{feff}');
        let mut up: CustomUploader = serde_json::from_str(text).context("JSON inválido")?;
        if up.name.is_empty() {
            up.name = path.file_stem().and_then(|s| s.to_str()).unwrap_or("Uploader").to_string();
        }
        if up.request_method.is_empty() {
            up.request_method = "POST".into();
        }
        if up.body.is_empty() {
            up.body = if up.destination_type.contains("URLShortener") {
                "None".into()
            } else if up.file_form_name.is_empty() {
                "Binary".into()
            } else {
                "MultipartFormData".into()
            };
        }
        if up.request_url.is_empty() {
            bail!("o arquivo não tem RequestURL");
        }
        Ok(up)
    }

    pub fn upload(&self, file_name: &str, data: &[u8]) -> Result<UploadResult> {
        self.send(file_name, Some(data), "")
    }

    /// Encurta `long`; o resultado precisa ser um link http(s).
    pub fn shorten(&self, long: &str) -> Result<String> {
        let short = self.send("", None, long)?.url.trim().to_string();
        if !is_web_url(&short) {
            bail!("resposta inesperada de {}: {}", self.name, truncate(&short, 200));
        }
        Ok(short)
    }

    /// Faz a requisição. `{filename}` e `{input}` são substituídos em todos os campos.
    fn send(&self, file_name: &str, file: Option<&[u8]>, input: &str) -> Result<UploadResult> {
        let mime = mime_for(file_name);
        let fill = |s: &str, input: &str| s.replace("{filename}", file_name).replace("{input}", input).replace("$input$", input);
        let subst = |s: &str| fill(s, input);

        let mut url = fill(&self.request_url, &pct(input));
        if !self.parameters.is_empty() {
            let q: Vec<String> = self
                .parameters
                .iter()
                .map(|(k, v)| format!("{}={}", pct(k), pct(&subst(v))))
                .collect();
            url.push(if url.contains('?') { '&' } else { '?' });
            url.push_str(&q.join("&"));
        }

        let agent = ureq::AgentBuilder::new();
        // Windows: TLS do sistema (SChannel). Linux: rustls embutido (o AppImage não depende do OpenSSL da distro).
        #[cfg(windows)]
        let agent = agent.tls_connector(Arc::new(native_tls::TlsConnector::new().context("TLS")?));
        let agent = agent
            .timeout(Duration::from_secs(120))
            .user_agent(concat!("PineShot/", env!("CARGO_PKG_VERSION")))
            .build();
        let method = if self.request_method.is_empty() { "POST" } else { self.request_method.as_str() };
        let mut req = agent.request(&method.to_uppercase(), &url);
        for (k, v) in &self.headers {
            req = req.set(k, &subst(v));
        }

        let body_kind = self.body.to_ascii_lowercase();
        let resp = match body_kind.as_str() {
            "multipartformdata" => {
                let boundary = format!("----PineShotBoundary{}", chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0));
                let mut body: Vec<u8> = Vec::with_capacity(file.map_or(0, |d| d.len()) + 1024);
                for (k, v) in &self.arguments {
                    body.extend_from_slice(
                        format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{k}\"\r\n\r\n{}\r\n", subst(v))
                            .as_bytes(),
                    );
                }
                if let Some(data) = file {
                    let field = if self.file_form_name.is_empty() { "file" } else { &self.file_form_name };
                    body.extend_from_slice(
                        format!(
                            "--{boundary}\r\nContent-Disposition: form-data; name=\"{field}\"; filename=\"{file_name}\"\r\nContent-Type: {mime}\r\n\r\n"
                        )
                        .as_bytes(),
                    );
                    body.extend_from_slice(data);
                    body.extend_from_slice(b"\r\n");
                }
                body.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
                req.set("Content-Type", &format!("multipart/form-data; boundary={boundary}")).send_bytes(&body)
            }
            "binary" => req.set("Content-Type", mime).send_bytes(file.unwrap_or_default()),
            "formurlencoded" => {
                let pairs: Vec<(String, String)> =
                    self.arguments.iter().map(|(k, v)| (k.clone(), subst(v))).collect();
                let refs: Vec<(&str, &str)> = pairs.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
                req.send_form(&refs)
            }
            "json" => {
                let map: serde_json::Map<String, Value> =
                    self.arguments.iter().map(|(k, v)| (k.clone(), Value::String(subst(v)))).collect();
                req.set("Content-Type", "application/json").send_string(&Value::Object(map).to_string())
            }
            _ => req.call(),
        };

        let (ok, text) = match resp {
            Ok(r) => (true, r.into_string().unwrap_or_default()),
            Err(ureq::Error::Status(code, r)) => {
                let t = r.into_string().unwrap_or_default();
                let msg = if self.error_message.is_empty() { String::new() } else { apply_template(&self.error_message, &t) };
                let detail = if msg.trim().is_empty() { truncate(&t, 300) } else { msg };
                return Err(anyhow!("HTTP {code}: {detail}"));
            }
            Err(e) => return Err(anyhow!("falha de rede: {e}")),
        };
        debug_assert!(ok);

        let url = if self.url.trim().is_empty() { text.trim().to_string() } else { apply_template(&self.url, &text) };
        if url.trim().is_empty() {
            bail!("resposta sem URL: {}", truncate(&text, 300));
        }
        let opt = |tpl: &str| (!tpl.trim().is_empty()).then(|| apply_template(tpl, &text)).filter(|s| !s.is_empty());
        Ok(UploadResult { url, deletion_url: opt(&self.deletion_url), short_url: None, thumbnail_url: opt(&self.thumbnail_url) })
    }
}

/// Link http(s) sem espaços (nunca abrimos nem encurtamos outros esquemas).
pub fn is_web_url(s: &str) -> bool {
    let l = s.to_ascii_lowercase();
    ["http://", "https://"].iter().any(|p| l.len() > p.len() && l.starts_with(p)) && !s.contains(char::is_whitespace)
}

fn truncate(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        s.to_string()
    } else {
        s.chars().take(n).collect::<String>() + "…"
    }
}

fn pct(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

pub fn mime_for(file_name: &str) -> &'static str {
    let ext = file_name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        "txt" => "text/plain",
        "pdf" => "application/pdf",
        "zip" => "application/zip",
        "mp4" => "video/mp4",
        _ => "application/octet-stream",
    }
}

/// Substitui `{json:caminho}`, `$json:caminho$` (sintaxe antiga) e `{response}`.
pub fn apply_template(tpl: &str, response: &str) -> String {
    let json: Option<Value> = serde_json::from_str(response).ok();
    let mut out = String::new();
    let mut rest = tpl;
    loop {
        let brace = rest.find('{');
        let dollar = rest.find("$json:");
        let next = match (brace, dollar) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        let Some(start) = next else {
            out.push_str(rest);
            break;
        };
        out.push_str(&rest[..start]);
        let tail = &rest[start..];
        let (token, consumed) = if tail.starts_with('{') {
            match tail.find('}') {
                Some(end) => (&tail[1..end], end + 1),
                None => {
                    out.push_str(tail);
                    break;
                }
            }
        } else {
            match tail[1..].find('$') {
                Some(end) => (&tail[1..end + 1], end + 2),
                None => {
                    out.push_str(tail);
                    break;
                }
            }
        };
        let value = if token == "response" {
            Some(response.trim().to_string())
        } else if let Some(path) = token.strip_prefix("json:") {
            json.as_ref().and_then(|j| json_path(j, path)).map(|v| match v {
                Value::String(s) => s.clone(),
                other => other.to_string(),
            })
        } else {
            None
        };
        match value {
            Some(v) => out.push_str(&v),
            None if token.starts_with("json:") => {}
            None => out.push_str(&tail[..consumed]),
        }
        rest = &tail[consumed..];
    }
    out
}

/// Caminho no estilo `data.files[0].url`.
fn json_path<'a>(root: &'a Value, path: &str) -> Option<&'a Value> {
    let mut cur = root;
    for seg in path.split('.').filter(|s| !s.is_empty()) {
        let (key, idx_part) = match seg.find('[') {
            Some(i) => (&seg[..i], &seg[i..]),
            None => (seg, ""),
        };
        if !key.is_empty() {
            cur = cur.get(key)?;
        }
        for idx in idx_part.split('[').filter(|s| !s.is_empty()) {
            let n: usize = idx.trim_end_matches(']').parse().ok()?;
            cur = cur.get(n)?;
        }
    }
    Some(cur)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Servidor HTTP local de uma requisição; devolve o que recebeu.
    fn serve(status: &'static str, reply: &'static str) -> (String, std::thread::JoinHandle<String>) {
        use std::io::{Read, Write};
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", l.local_addr().unwrap());
        let t = std::thread::spawn(move || {
            let (mut s, _) = l.accept().unwrap();
            s.set_read_timeout(Some(Duration::from_millis(300))).unwrap();
            let (mut got, mut buf) = (Vec::new(), [0u8; 4096]);
            while let Ok(n) = s.read(&mut buf) {
                if n == 0 {
                    break;
                }
                got.extend_from_slice(&buf[..n]);
            }
            write!(s, "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}", reply.len()).unwrap();
            String::from_utf8_lossy(&got).into_owned()
        });
        (base, t)
    }

    #[test]
    fn encurtador_simples() {
        let (base, t) = serve("200 OK", "https://curto.example/abc\n");
        let up = CustomUploader::simple_shortener("teste", &format!("{base}/create.php?format=simple&url={{input}}"));
        assert_eq!(up.shorten("https://site.com/a b?x=1&y=ç").unwrap(), "https://curto.example/abc");
        assert!(t.join().unwrap().starts_with("GET /create.php?format=simple&url=https%3A%2F%2Fsite.com%2Fa%20b%3Fx%3D1%26y%3D%C3%A7 "));

        let (base, _t) = serve("400 Bad Request", "Error: Please enter a valid URL to shorten");
        let up = CustomUploader::simple_shortener("teste", &format!("{base}/?url={{input}}"));
        assert!(up.shorten("x").unwrap_err().to_string().contains("valid URL"));

        let (base, _t) = serve("200 OK", "<html>manutenção</html>");
        assert!(CustomUploader::simple_shortener("teste", &base).shorten("x").is_err());
    }

    #[test]
    fn encurtador_personalizado_json() {
        let (base, t) = serve("200 OK", r#"{"short_url":"https://s.example/1"}"#);
        let mut up = CustomUploader::new_shortener_template();
        up.request_url = base;
        assert_eq!(up.shorten("https://longo.example/?a=\"b\"").unwrap(), "https://s.example/1");
        assert!(t.join().unwrap().ends_with(r#"{"url":"https://longo.example/?a=\"b\""}"#));
    }

    #[test]
    fn envio_multipart_inclui_arquivo() {
        let (base, t) = serve("200 OK", r#"{"url":"https://i.example/a.png"}"#);
        let mut up = CustomUploader::new_template();
        up.request_url = base;
        assert_eq!(up.upload("a.png", b"DADOS").unwrap().url, "https://i.example/a.png");
        let got = t.join().unwrap();
        assert!(got.contains("name=\"file\"; filename=\"a.png\"\r\nContent-Type: image/png\r\n\r\nDADOS\r\n--"));
    }

    #[test]
    fn links_web() {
        assert!(is_web_url("HTTPS://a.com/x"));
        for s in ["https://", "file:///c:/x", "javascript:alert(1)", "https://a b", "a.com"] {
            assert!(!is_web_url(s), "{s}");
        }
    }

    #[test]
    fn templates() {
        let r = r#"{"data":{"link":"https://i.example/a.png","files":[{"url":"x"}]}}"#;
        assert_eq!(apply_template("{json:data.link}", r), "https://i.example/a.png");
        assert_eq!(apply_template("$json:data.link$", r), "https://i.example/a.png");
        assert_eq!(apply_template("u={json:data.files[0].url}!", r), "u=x!");
        assert_eq!(apply_template("{response}", " ok \n"), "ok");
    }
}
