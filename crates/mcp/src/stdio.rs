//! Uma mensagem por linha, na entrada e na saída padrão.

use std::io;
use std::sync::Arc;

use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::sync::Mutex;

use crate::protocol::{Attendant, Server};

/// Nenhum pedido legítimo chega perto disto.
const LONGEST: u64 = 4 << 20;

/// Atende até a entrada fechar. Só mensagens do protocolo vão para a saída.
pub async fn serve(server: Arc<Server>) -> io::Result<()> {
    attend(server).await
}

pub(crate) async fn attend(server: Arc<impl Attendant>) -> io::Result<()> {
    let input = tokio::io::BufReader::new(tokio::io::stdin());
    serve_on(server, input, tokio::io::stdout()).await
}

async fn serve_on(
    server: Arc<impl Attendant>,
    mut input: impl AsyncBufRead + Unpin,
    output: impl AsyncWrite + Unpin + Send + 'static,
) -> io::Result<()> {
    let output = Arc::new(Mutex::new(output));
    let mut working = tokio::task::JoinSet::new();
    loop {
        let mut line = Vec::new();
        let read = (&mut input)
            .take(LONGEST)
            .read_until(b'\n', &mut line)
            .await?;
        if read == 0 {
            break;
        }
        if read as u64 == LONGEST && !line.ends_with(b"\n") {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "mensagem longa demais",
            ));
        }
        if line.trim_ascii().is_empty() {
            continue;
        }
        // Uma ferramenta pode levar minutos, e o cliente ainda pode mandar um `ping`.
        let (server, output) = (Arc::clone(&server), Arc::clone(&output));
        working.spawn(async move {
            if let Some(answer) = server.attend(&line).await {
                let mut output = output.lock().await;
                let text = format!("{answer}\n");
                // Sem leitor do outro lado, a entrada também fecha e o laço acaba.
                let _ = output.write_all(text.as_bytes()).await;
                let _ = output.flush().await;
            }
        });
        while working.try_join_next().is_some() {}
    }
    while working.join_next().await.is_some() {}
    Ok(())
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;
    use crate::remote::link;

    #[tokio::test]
    async fn uma_resposta_por_linha_e_silencio_para_notificacoes() {
        let (desk, _remote) = link();
        let input = concat!(
            "{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}\n",
            "\n",
            "{\"jsonrpc\":\"2.0\",\"id\":7,\"method\":\"ping\"}\n",
        );
        let (ours, theirs) = tokio::io::duplex(1 << 16);
        serve_on(Arc::new(Server::new(desk)), input.as_bytes(), ours)
            .await
            .unwrap();
        let mut text = String::new();
        let mut theirs = theirs;
        theirs.read_to_string(&mut text).await.unwrap();
        assert_eq!(text.lines().count(), 1);
        assert_eq!(serde_json::from_str::<Value>(&text).unwrap()["id"], 7);
    }
}
