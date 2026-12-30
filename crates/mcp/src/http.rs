//! O mesmo protocolo por HTTP, só para programas deste computador.
//!
//! Escutar em `127.0.0.1` não basta: qualquer página aberta no navegador consegue mandar
//! pedidos para lá. Por isso todo pedido precisa da senha da sessão, e `Host` e `Origin`
//! têm de ser deste computador, o que barra páginas e nomes que apontam para cá.

use std::convert::Infallible;
use std::io;
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::Arc;

use bytes::Bytes;
use http_body_util::{BodyExt, Full, Limited};
use hyper::body::Incoming;
use hyper::header::{ALLOW, AUTHORIZATION, CONTENT_TYPE, HOST, HeaderMap, ORIGIN};
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper::{Method, Request, Response, StatusCode};
use hyper_util::rt::{TokioIo, TokioTimer};
use tokio::net::TcpListener;

use crate::guest::Guest;
use crate::protocol::Server;

pub(crate) const PATH: &str = "/mcp";
/// Quem pede, quando o mensageiro do Vereda está no meio do caminho.
pub(crate) const GUEST: &str = "vereda-guest";
const LARGEST: usize = 4 << 20;

type Answer = Response<Full<Bytes>>;

/// Uma senha nova, impossível de adivinhar.
pub fn random_token() -> io::Result<String> {
    let mut bytes = [0_u8; 32];
    getrandom::fill(&mut bytes).map_err(io::Error::other)?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

/// Um servidor pronto para atender.
#[derive(Debug)]
pub struct Listener {
    socket: TcpListener,
    address: SocketAddr,
}

impl Listener {
    /// Porta 0 escolhe uma livre.
    pub async fn bind(port: u16) -> io::Result<Self> {
        let socket = TcpListener::bind((Ipv4Addr::LOCALHOST, port)).await?;
        let address = socket.local_addr()?;
        Ok(Self { socket, address })
    }

    pub fn url(&self) -> String {
        format!("http://{}{PATH}", self.address)
    }

    pub fn port(&self) -> u16 {
        self.address.port()
    }

    /// Atende até o futuro ser descartado.
    pub async fn serve(self, server: Arc<Server>, token: String) -> io::Result<()> {
        let door = Arc::new(Door {
            server,
            token,
            port: self.address.port(),
        });
        loop {
            let (stream, _) = self.socket.accept().await?;
            let door = Arc::clone(&door);
            tokio::spawn(async move {
                let service = service_fn(|request| {
                    let door = Arc::clone(&door);
                    async move { Ok::<_, Infallible>(door.answer(request).await) }
                });
                // Um cliente que cai no meio não é problema do servidor.
                let _ = http1::Builder::new()
                    .timer(TokioTimer::new())
                    .serve_connection(TokioIo::new(stream), service)
                    .await;
            });
        }
    }
}

struct Door {
    server: Arc<Server>,
    token: String,
    port: u16,
}

impl Door {
    async fn answer(&self, request: Request<Incoming>) -> Answer {
        if let Err(status) = self.admit(request.headers()) {
            return empty(status);
        }
        if request.uri().path() != PATH {
            return empty(StatusCode::NOT_FOUND);
        }
        // Não abrimos fluxo do servidor para o cliente nem guardamos sessão.
        if request.method() != Method::POST {
            let mut answer = empty(StatusCode::METHOD_NOT_ALLOWED);
            answer
                .headers_mut()
                .insert(ALLOW, hyper::header::HeaderValue::from_static("POST"));
            return answer;
        }
        let guest = request.headers().get(GUEST);
        let guest = guest.and_then(|text| Some(Guest::from_header(text.to_str().ok()?)));
        let Ok(body) = Limited::new(request.into_body(), LARGEST).collect().await else {
            return empty(StatusCode::PAYLOAD_TOO_LARGE);
        };
        match self.server.handle(&body.to_bytes(), guest).await {
            Some(answer) => {
                let mut response = Response::new(Full::new(Bytes::from(answer.to_string())));
                let json = hyper::header::HeaderValue::from_static("application/json");
                response.headers_mut().insert(CONTENT_TYPE, json);
                response
            }
            None => empty(StatusCode::ACCEPTED),
        }
    }

    fn admit(&self, headers: &HeaderMap) -> Result<(), StatusCode> {
        let text = |name| headers.get(name).map(|v| v.to_str().unwrap_or("?"));
        let hosts = ["127.0.0.1", "localhost"].map(|host| format!("{host}:{}", self.port));
        let is_ours = |host: &str| hosts.iter().any(|ours| ours == host);
        if !text(HOST).is_some_and(is_ours) {
            return Err(StatusCode::FORBIDDEN);
        }
        let from_here = |origin: &str| origin.strip_prefix("http://").is_some_and(is_ours);
        if text(ORIGIN).is_some_and(|origin| !from_here(origin)) {
            return Err(StatusCode::FORBIDDEN);
        }
        let given = text(AUTHORIZATION).and_then(|value| value.strip_prefix("Bearer "));
        if given.is_some_and(|given| same(given.as_bytes(), self.token.as_bytes())) {
            Ok(())
        } else {
            Err(StatusCode::UNAUTHORIZED)
        }
    }
}

/// Compara sem parar na primeira diferença, para o tempo não contar onde ela está.
fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0, |off, (a, b)| off | (a ^ b)) == 0
}

fn empty(status: StatusCode) -> Answer {
    let mut answer = Response::new(Full::default());
    *answer.status_mut() = status;
    answer
}

#[cfg(test)]
mod tests {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpStream;

    use super::*;
    use crate::remote::link;

    #[test]
    fn a_senha_e_longa_e_nao_se_repete() {
        let (a, b) = (random_token().unwrap(), random_token().unwrap());
        assert_eq!(a.len(), 64);
        assert_ne!(a, b);
    }

    const PING: &str = r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#;

    async fn send(port: u16, method: &str, headers: &[(&str, &str)], body: &str) -> String {
        let mut stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        let mut text = format!("{method} /mcp HTTP/1.1\r\nConnection: close\r\n");
        for (name, value) in headers {
            text.push_str(&format!("{name}: {value}\r\n"));
        }
        text.push_str(&format!("Content-Length: {}\r\n\r\n{body}", body.len()));
        stream.write_all(text.as_bytes()).await.unwrap();
        let mut answer = String::new();
        stream.read_to_string(&mut answer).await.unwrap();
        answer
    }

    #[tokio::test]
    async fn so_entra_quem_tem_a_senha_e_vem_daqui() {
        let listener = Listener::bind(0).await.unwrap();
        let port = listener.address.port();
        let (desk, _remote) = link();
        tokio::spawn(listener.serve(Arc::new(Server::new(desk)), "segredo".into()));
        let host = format!("127.0.0.1:{port}");
        let right = ("Authorization", "Bearer segredo");
        let ours = ("Host", host.as_str());
        for (method, headers, body, status) in [
            ("POST", vec![ours, right], PING, "200"),
            (
                "POST",
                vec![ours, right],
                r#"{"method":"notifications/x"}"#,
                "202",
            ),
            ("GET", vec![ours, right], "", "405"),
            ("POST", vec![ours], PING, "401"),
            (
                "POST",
                vec![ours, ("Authorization", "Bearer segredp")],
                PING,
                "401",
            ),
            ("POST", vec![("Host", "exemplo.net"), right], PING, "403"),
            (
                "POST",
                vec![ours, right, ("Origin", "https://exemplo.net")],
                PING,
                "403",
            ),
            ("POST", vec![ours, right, ("Origin", "null")], PING, "403"),
        ] {
            let answer = send(port, method, &headers, body).await;
            assert!(
                answer.starts_with(&format!("HTTP/1.1 {status}")),
                "{headers:?}: {answer}"
            );
        }
    }
}
