//! Vê se dá para chegar a cada serviço, e em quanto tempo. Não manda conta nem chave.

use std::time::{Duration, Instant};

use reqwest::Client;

const TRIES: usize = 3;
const PATIENCE: Duration = Duration::from_secs(8);

/// O endereço e para que serve.
const PLACES: &[(&str, &str)] = &[
    ("https://api.anthropic.com/", "Anthropic e Claude Code"),
    ("https://api.openai.com/", "OpenAI"),
    ("https://chatgpt.com/", "Codex com assinatura"),
    ("https://generativelanguage.googleapis.com/", "Gemini"),
    ("https://api.github.com/", "procura de versão nova"),
    ("https://github.com/", "download de versão nova e da voz"),
];

#[derive(Debug, Clone, PartialEq, Eq)]
enum Reach {
    /// Respondeu, com qualquer status: a primeira vez abre a conexão, as outras a reusam.
    Yes {
        first: Duration,
        then: Duration,
    },
    No(&'static str),
}

async fn once(client: &Client, address: &str) -> Result<Duration, &'static str> {
    let begun = Instant::now();
    match client.head(address).send().await {
        Ok(_) => Ok(begun.elapsed()),
        Err(error) if error.is_timeout() => Err("não respondeu a tempo"),
        Err(error) if error.is_connect() => Err("não consegui conectar"),
        Err(_) => Err("a conexão caiu"),
    }
}

async fn reach(client: &Client, address: &str) -> Reach {
    let first = match once(client, address).await {
        Ok(time) => time,
        Err(why) => return Reach::No(why),
    };
    let mut then = first;
    for _ in 1..TRIES {
        match once(client, address).await {
            Ok(time) => then = then.min(time),
            Err(why) => return Reach::No(why),
        }
    }
    Reach::Yes { first, then }
}

/// `true` se todos responderam.
pub async fn check() -> Result<bool, String> {
    let client = Client::builder()
        .timeout(PATIENCE)
        .redirect(reqwest::redirect::Policy::none())
        .user_agent("vereda")
        .build()
        .map_err(|e| e.to_string())?;
    let mut all = true;
    println!("{:<44} {:>9} {:>9}", "", "conectar", "resposta");
    for (address, purpose) in PLACES {
        match reach(&client, address).await {
            Reach::Yes { first, then } => println!(
                "{address:<44} {:>6} ms {:>6} ms  {purpose}",
                first.as_millis(),
                then.as_millis()
            ),
            Reach::No(why) => {
                all = false;
                println!("{address:<44} {why}  ({purpose})");
            }
        }
    }
    Ok(all)
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::net::TcpListener;

    use super::*;

    #[tokio::test]
    async fn qualquer_resposta_vale_e_porta_fechada_nao() {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}/", server.local_addr().unwrap());
        std::thread::spawn(move || {
            for stream in server.incoming().take(TRIES) {
                let mut stream = stream.unwrap();
                let _ = stream.read(&mut [0; 1024]);
                let answer = b"HTTP/1.1 404 Not Found\r\nConnection: close\r\n\r\n";
                stream.write_all(answer).unwrap();
            }
        });
        let client = Client::new();
        assert!(matches!(reach(&client, &address).await, Reach::Yes { .. }));

        let closed = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}/", closed.local_addr().unwrap());
        drop(closed);
        assert!(matches!(reach(&client, &address).await, Reach::No(_)));
    }
}
