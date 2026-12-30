//! O mensageiro: fala o protocolo na entrada e saída padrão e leva cada passo ao app aberto.
//!
//! Assim quem age é sempre o mesmo Vereda, com o cursor, as perguntas e a tecla de parar à
//! vista. Apresentações e a lista de ferramentas são respondidas aqui mesmo, para que abrir
//! o outro programa não abra o Vereda junto.

use std::io;
use std::sync::Arc;

use async_trait::async_trait;
use bytes::Bytes;
use http_body_util::{BodyExt, Full, Limited};
use hyper::header::{AUTHORIZATION, CONTENT_TYPE, HOST};
use hyper::{Request, StatusCode};
use hyper_util::rt::TokioIo;
use serde_json::{Value, json};
use tokio::net::TcpStream;
use tokio::sync::Mutex;

use crate::guest::Guest;
use crate::http::{GUEST, PATH};
use crate::protocol::{Attendant, Server, trouble};
use crate::remote::link;
use crate::stdio;

/// Duas capturas de tela cabem com folga.
const LARGEST: usize = 64 << 20;

const LOST: &str = "\
O Vereda fechou no meio deste passo, e não há como saber se ele chegou a ser feito. Confira a \
tela antes de repetir.";

/// Onde o app atende.
#[derive(Clone, PartialEq, Eq)]
pub struct Address {
    pub port: u16,
    pub token: String,
}

impl std::fmt::Debug for Address {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Address({})", self.port)
    }
}

/// Como achar o app. Os erros são mostrados a quem pediu o passo.
#[async_trait]
pub trait Host: Send + Sync + 'static {
    /// O último endereço conhecido. Pode ser de um app que já fechou.
    async fn address(&self) -> Option<Address>;

    /// Abre o app, se preciso, e espera ele atender.
    async fn open(&self) -> Result<Address, String>;
}

enum Failure {
    /// Nada chegou ao app.
    Unreached,
    /// O pedido saiu, e a resposta não veio.
    Lost,
}

struct Relay<H> {
    host: H,
    front: Server,
    /// Dois passos ao mesmo tempo não abrem o app duas vezes.
    opening: Mutex<()>,
}

/// Atende até a entrada fechar.
pub async fn serve(host: impl Host) -> io::Result<()> {
    stdio::attend(Arc::new(relay(host))).await
}

fn relay<H: Host>(host: H) -> Relay<H> {
    let (desk, _) = link();
    Relay {
        host,
        front: Server::new(desk),
        opening: Mutex::new(()),
    }
}

#[async_trait]
impl<H: Host> Attendant for Relay<H> {
    async fn attend(&self, message: &[u8]) -> Option<Value> {
        let parsed: Option<Value> = serde_json::from_slice(message).ok();
        let call = parsed.filter(|m| m["method"] == "tools/call" && !m["id"].is_null());
        let Some(call) = call else {
            return self.front.handle(message, None).await;
        };
        Some(self.carry(message).await.unwrap_or_else(
            |why| json!({ "jsonrpc": "2.0", "id": call["id"], "result": trouble(&why) }),
        ))
    }
}

impl<H: Host> Relay<H> {
    async fn carry(&self, message: &[u8]) -> Result<Value, String> {
        let id = std::process::id().to_string();
        let guest = Guest::new(&id, self.front.client().name());
        let message = Bytes::copy_from_slice(message);
        let lost = |failure| match failure {
            Failure::Unreached => "Não consegui falar com o Vereda.".to_owned(),
            Failure::Lost => LOST.to_owned(),
        };
        let known = self.host.address().await;
        if let Some(address) = &known {
            match post(address, &guest, message.clone()).await {
                // Só o que não saiu daqui pode ser mandado de novo.
                Err(Failure::Unreached) => {}
                done => return done.map_err(lost),
            }
        }
        let address = {
            let _opening = self.opening.lock().await;
            match self.host.address().await {
                Some(address) if known.as_ref() != Some(&address) => address,
                _ => self.host.open().await?,
            }
        };
        post(&address, &guest, message).await.map_err(lost)
    }
}

async fn post(address: &Address, guest: &Guest, message: Bytes) -> Result<Value, Failure> {
    let host = format!("127.0.0.1:{}", address.port);
    let request = Request::post(PATH)
        .header(HOST, &host)
        .header(AUTHORIZATION, format!("Bearer {}", address.token))
        .header(CONTENT_TYPE, "application/json")
        .header(GUEST, guest.header())
        .body(Full::new(message))
        .map_err(|_| Failure::Unreached)?;
    let stream = TcpStream::connect(&host).await;
    let stream = TokioIo::new(stream.map_err(|_| Failure::Unreached)?);
    let (mut sender, connection) = hyper::client::conn::http1::handshake(stream)
        .await
        .map_err(|_| Failure::Unreached)?;
    let connection = tokio::spawn(connection);
    let answer = async {
        let response = sender.send_request(request).await;
        let response = response.map_err(|_| Failure::Lost)?;
        // Outro programa na porta antiga, ou uma senha que já não vale.
        if response.status() != StatusCode::OK {
            return Err(Failure::Unreached);
        }
        let body = Limited::new(response.into_body(), LARGEST).collect().await;
        let body = body.map_err(|_| Failure::Lost)?.to_bytes();
        serde_json::from_slice(&body).map_err(|_| Failure::Lost)
    }
    .await;
    connection.abort();
    answer
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex as StdMutex;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;
    use crate::http::Listener;
    use crate::remote::{Desk, Remote};

    struct App {
        address: StdMutex<Option<Address>>,
        opened: Arc<AtomicUsize>,
        desk: StdMutex<Option<Desk>>,
    }

    #[async_trait]
    impl Host for App {
        async fn address(&self) -> Option<Address> {
            self.address.lock().unwrap().clone()
        }

        async fn open(&self) -> Result<Address, String> {
            self.opened.fetch_add(1, Ordering::SeqCst);
            let desk = self.desk.lock().unwrap().take();
            let desk = desk.ok_or("desligado nos ajustes")?;
            let listener = Listener::bind(0).await.map_err(|e| e.to_string())?;
            let address = Address {
                port: listener.port(),
                token: "segredo".into(),
            };
            tokio::spawn(listener.serve(Arc::new(Server::new(desk)), "segredo".into()));
            *self.address.lock().unwrap() = Some(address.clone());
            Ok(address)
        }
    }

    fn world(address: Option<Address>) -> (Relay<App>, Arc<AtomicUsize>, Remote) {
        let (desk, remote) = link();
        let opened = Arc::new(AtomicUsize::new(0));
        let app = App {
            address: StdMutex::new(address),
            opened: Arc::clone(&opened),
            desk: StdMutex::new(Some(desk)),
        };
        (relay(app), opened, remote)
    }

    const CALL: &[u8] =
        br#"{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"inspect"}}"#;

    #[tokio::test]
    async fn so_abre_o_app_quando_ha_um_passo_a_fazer() {
        // Ninguém escuta na porta 1: é o endereço de um app que já fechou.
        let gone = Address {
            port: 1,
            token: "velho".into(),
        };
        let (relay, opened, remote) = world(Some(gone));
        let hello = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize",
            "params": {"clientInfo": {"name": "claude-code"}}});
        relay.attend(hello.to_string().as_bytes()).await.unwrap();
        let list = br#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#;
        relay.attend(list).await.unwrap();
        assert_eq!(opened.load(Ordering::SeqCst), 0);

        let app = async {
            assert_eq!(remote.knock().await.unwrap().name(), "Claude Code");
            remote.turn_away("ocupado").await;
        };
        let twice = async { (relay.attend(CALL).await, relay.attend(CALL).await) };
        let (first, second) = tokio::select! {
            answers = twice => answers,
            () = app => unreachable!(),
        };
        assert_eq!(first, second);
        let first = first.unwrap();
        assert_eq!(first["id"], 5);
        assert_eq!(first["result"]["content"][0]["text"], "ocupado");
        assert_eq!(opened.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn sem_o_app_o_motivo_chega_a_quem_pediu() {
        let (relay, _, _remote) = world(None);
        relay.host.desk.lock().unwrap().take();
        let answer = relay.attend(CALL).await.unwrap();
        assert_eq!(answer["result"]["isError"], true);
        let text = &answer["result"]["content"][0]["text"];
        assert_eq!(text, "desligado nos ajustes");
    }

    /// Repetir poderia enviar a mesma mensagem duas vezes.
    #[tokio::test]
    async fn um_passo_que_pode_ter_sido_feito_nao_e_repetido() {
        let socket = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .unwrap();
        let address = Address {
            port: socket.local_addr().unwrap().port(),
            token: "x".into(),
        };
        let visits = Arc::new(AtomicUsize::new(0));
        let count = Arc::clone(&visits);
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = socket.accept().await {
                count.fetch_add(1, Ordering::SeqCst);
                let mut some = [0; 64];
                // Lê um pedaço do pedido e cai.
                let _ = tokio::io::AsyncReadExt::read(&mut stream, &mut some).await;
            }
        });
        let (relay, opened, _remote) = world(Some(address));
        let answer = relay.attend(CALL).await.unwrap();
        assert_eq!(answer["result"]["content"][0]["text"], LOST);
        let tries = (visits.load(Ordering::SeqCst), opened.load(Ordering::SeqCst));
        assert_eq!(tries, (1, 0));
    }
}
