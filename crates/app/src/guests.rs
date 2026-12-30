//! Outros programas que usam o computador através do app: onde eles entram e quem os traz.

use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use tokio::net::TcpStream;
use tokio::task::JoinHandle;
use vereda_config::ConfigStore;
use vereda_domain::{SecretId, SecretString};
use vereda_mcp::relay::{self, Address, Host};
use vereda_mcp::{Desk, Server, http};

use crate::engine::{Shared, config_folder, lock, secrets};

pub const REQUEST: &str = "Passos pedidos por outro programa, por MCP.";
pub const BUSY: &str = "\
Nada foi feito: o Vereda está cumprindo um pedido da pessoa. Tente de novo daqui a pouco.";
pub const STOPPED: &str = "\
A pessoa mandou parar, e nada mais foi feito. Não continue sem perguntar a ela.";
const OFF: &str = "\
O Vereda não está atendendo outros programas. A pessoa pode ligar isso nos ajustes dele, em \
\"Quem pode usar\".";

/// Quanto esperar o app abrir.
const OPENING: Duration = Duration::from_secs(25);

/// Onde o endereço e a senha desta vez ficam no cofre do sistema.
fn place() -> Result<SecretId, String> {
    SecretId::new("visitas.porta").map_err(|e| e.to_string())
}

/// A porta de entrada, aberta só enquanto a pessoa quiser.
pub struct Lobby {
    server: Arc<Server>,
    open: Option<JoinHandle<()>>,
}

impl Lobby {
    pub fn new(desk: Desk) -> Self {
        Self {
            server: Arc::new(Server::new(desk)),
            open: None,
        }
    }

    /// Abre ou fecha conforme a configuração.
    pub async fn follow(&mut self, shared: &Shared) {
        let wanted = lock(&shared.config).guests.attend;
        let is_open = self.open.as_ref().is_some_and(|task| !task.is_finished());
        if wanted == is_open {
            return;
        }
        if let Some(task) = self.open.take() {
            task.abort();
            close();
        }
        if wanted {
            let opened = self.open().await;
            *lock(&shared.guest_problem) = opened.err();
        }
    }

    async fn open(&mut self) -> Result<(), String> {
        let listener = http::Listener::bind(0).await.map_err(|e| e.to_string())?;
        let token = http::random_token().map_err(|e| e.to_string())?;
        let address = SecretString::new(format!("{} {token}", listener.port()));
        secrets()
            .set(&place()?, address)
            .map_err(|e| e.to_string())?;
        let server = Arc::clone(&self.server);
        self.open = Some(tokio::spawn(async move {
            // Só termina com um defeito; a próxima mudança nos ajustes abre de novo.
            let _ = listener.serve(server, token).await;
        }));
        Ok(())
    }
}

/// Esquece o endereço. Um que sobre não abre nada: a senha muda a cada vez.
pub fn close() {
    if let Ok(place) = place() {
        let _ = secrets().delete(&place);
    }
}

/// O outro lado: `vereda-app mcp`, que o outro programa abre para falar com o app.
struct Messenger;

fn known() -> Option<Address> {
    let saved = secrets().get(&place().ok()?).ok()??;
    let (port, token) = saved.expose().split_once(' ')?;
    Some(Address {
        port: port.parse().ok()?,
        token: token.to_owned(),
    })
}

#[async_trait]
impl Host for Messenger {
    async fn address(&self) -> Option<Address> {
        known()
    }

    async fn open(&self) -> Result<Address, String> {
        let config = ConfigStore::new(config_folder()?.join("config.json")).load();
        if !config.map_err(|e| e.to_string())?.config.guests.attend {
            return Err(OFF.to_owned());
        }
        let app = std::env::current_exe().map_err(|e| e.to_string())?;
        launch(&app).map_err(|e| format!("Não consegui abrir o Vereda: {e}"))?;
        let ready = async {
            loop {
                if let Some(address) = known()
                    && TcpStream::connect(("127.0.0.1", address.port))
                        .await
                        .is_ok()
                {
                    return address;
                }
                tokio::time::sleep(Duration::from_millis(200)).await;
            }
        };
        tokio::time::timeout(OPENING, ready)
            .await
            .map_err(|_| "O Vereda não abriu a tempo. Abra-o e tente de novo.".to_owned())
    }
}

/// Abre o app solto deste processo: ele não pode fechar junto com o outro programa.
#[cfg(windows)]
fn launch(app: &std::path::Path) -> std::io::Result<()> {
    // O Explorer abre como se a pessoa tivesse clicado, fora do grupo de quem nos chamou.
    Command::new("explorer.exe").arg(app).spawn().map(drop)
}

#[cfg(unix)]
fn launch(app: &std::path::Path) -> std::io::Result<()> {
    use std::os::unix::process::CommandExt;
    use std::process::Stdio;

    Command::new(app)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .map(drop)
}

/// Atende um programa pela entrada e saída padrão, levando cada passo ao app aberto.
pub fn carry() -> Result<(), String> {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build();
    let runtime = runtime.map_err(|e| e.to_string())?;
    let served = runtime.block_on(relay::serve(Messenger));
    // A leitura da entrada padrão pode ainda estar presa, e não há mais o que esperar.
    runtime.shutdown_background();
    served.map_err(|e| e.to_string())
}
