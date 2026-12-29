//! A conversa com o modelo e o que ainda vai na próxima mensagem.

use std::fmt;
use std::sync::Arc;

use tokio::task::JoinHandle;
use vereda_providers::{Message, Screenshot};

use crate::compact::{CompactError, Compactor, extract};
use crate::prompt::{ACKNOWLEDGED, SUMMARY, quote};

/// Mensagens recentes que ficam inteiras. Par, para o resto terminar numa resposta.
const KEEP: usize = 4;
/// Acima disto não se espera o resumo em segundo plano. Os provedores recusam 4 MiB.
const HARD_LIMIT: usize = 2 * 1024 * 1024;

/// O que a próxima mensagem vai levar. Sobrevive a uma chamada que falhou.
#[derive(Default)]
pub(crate) struct Draft {
    notes: Vec<String>,
    /// Palavras do usuário nesta mensagem, para sobreviverem a um resumo.
    requests: Vec<String>,
    screen: String,
    images: Vec<Screenshot>,
}

impl Draft {
    /// Algo que o usuário disse. `heading` é uma das marcas de pedido do prompt.
    pub(crate) fn request(&mut self, heading: &str, text: &str) {
        let request = format!("{heading}\n{text}\n");
        self.requests.push(request.clone());
        self.notes.push(request);
    }

    /// Algo que o Vereda conta. Trechos de fora já devem vir marcados.
    pub(crate) fn note(&mut self, text: String) {
        self.notes.push(text);
    }

    /// Troca a tela e as imagens: só as mais recentes interessam.
    pub(crate) fn set_screen(&mut self, screen: String, images: Vec<Screenshot>) {
        self.screen = screen;
        self.images = images;
    }

    pub(crate) fn images(&self) -> &[Screenshot] {
        &self.images
    }

    pub(crate) fn text(&self) -> String {
        let mut parts: Vec<&str> = self.notes.iter().map(String::as_str).collect();
        parts.push(&self.screen);
        parts.join("\n")
    }
}

/// Um par pergunta e resposta não é guardado como par porque o provedor quer a
/// lista: a posição par é sempre do usuário, a ímpar, do modelo.
struct Entry {
    message: Message,
    requests: Vec<String>,
}

/// Um resumo em andamento.
struct Job {
    handle: JoinHandle<Result<String, CompactError>>,
    /// Quantas mensagens, do começo, ele cobre.
    watermark: usize,
}

impl Drop for Job {
    fn drop(&mut self) {
        self.handle.abort();
    }
}

pub(crate) struct Conversation {
    entries: Vec<Entry>,
    pub(crate) draft: Draft,
    compactor: Arc<dyn Compactor>,
    compact_after: usize,
    job: Option<Job>,
}

impl fmt::Debug for Conversation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Conversation")
            .field("messages", &self.entries.len())
            .field("compacting", &self.job.is_some())
            .finish_non_exhaustive()
    }
}

impl Conversation {
    pub(crate) fn new(compactor: Arc<dyn Compactor>, compact_after: usize) -> Self {
        Self {
            entries: Vec::new(),
            draft: Draft::default(),
            compactor,
            compact_after,
            job: None,
        }
    }

    /// As mensagens anteriores, sem nenhuma mudança, e a próxima.
    pub(crate) fn messages(&self) -> Vec<Message> {
        let past = self.entries.iter().map(|entry| entry.message.clone());
        past.chain([Message::user(self.draft.text())]).collect()
    }

    /// O modelo respondeu, mesmo que só em parte. Sem resposta nenhuma, o rascunho
    /// fica para a próxima tentativa.
    pub(crate) fn answered(&mut self, reply: &str) {
        if reply.is_empty() {
            return;
        }
        let draft = std::mem::take(&mut self.draft);
        self.entries.push(Entry {
            message: Message::user(draft.text()),
            requests: draft.requests,
        });
        self.entries.push(Entry {
            message: Message::assistant(reply),
            requests: Vec::new(),
        });
    }

    /// O usuário mudou de ideia: um resumo do que valia antes não serve mais.
    pub(crate) fn invalidate_summary(&mut self) {
        self.job = None;
    }

    /// Começa ou aproveita um resumo, sem esperar por ele. Devolve quantas mensagens
    /// foram trocadas e, se o resumo falhou, por quê.
    pub(crate) async fn maintain(&mut self) -> (usize, Option<CompactError>) {
        if self
            .job
            .as_ref()
            .is_some_and(|job| job.handle.is_finished())
            && let Some(mut job) = self.job.take()
        {
            // Já terminou: não espera.
            let summary = (&mut job.handle).await;
            return match summary.unwrap_or(Err(CompactError::Crashed)) {
                Ok(summary) => (self.replace(job.watermark, &summary), None),
                // Sem resumo do modelo, o local evita que a conversa cresça sem fim.
                Err(error) => (self.replace_locally(job.watermark), Some(error)),
            };
        }
        let size: usize = self.entries.iter().map(|e| e.message.text.len()).sum();
        let watermark = self.entries.len().saturating_sub(KEEP);
        if size > HARD_LIMIT && watermark > 0 {
            self.job = None;
            return (self.replace_locally(watermark), None);
        }
        if self.job.is_none() && size > self.compact_after && watermark > 2 {
            let compactor = Arc::clone(&self.compactor);
            let old = self.past(watermark);
            let handle = tokio::spawn(async move { compactor.compact(old).await });
            self.job = Some(Job { handle, watermark });
        }
        (0, None)
    }

    fn past(&self, watermark: usize) -> Vec<Message> {
        let old = self.entries.iter().take(watermark);
        old.map(|entry| entry.message.clone()).collect()
    }

    fn replace_locally(&mut self, watermark: usize) -> usize {
        let summary = extract(&self.past(watermark));
        self.replace(watermark, &summary)
    }

    /// Troca o começo da conversa. Os pedidos do usuário ficam com as palavras dele;
    /// o resto pode ter vindo da tela e continua marcado como dado.
    fn replace(&mut self, watermark: usize, summary: &str) -> usize {
        let watermark = watermark.min(self.entries.len());
        let old = self.entries.drain(..watermark);
        let requests: Vec<String> = old.flat_map(|entry| entry.requests).collect();
        let text = format!("{}\n{SUMMARY}\n{}", requests.join("\n"), quote(summary));
        let opening = [
            Entry {
                message: Message::user(text),
                requests,
            },
            Entry {
                message: Message::assistant(ACKNOWLEDGED),
                requests: Vec::new(),
            },
        ];
        self.entries.splice(..0, opening);
        watermark
    }
}

#[cfg(test)]
mod tests {
    use async_trait::async_trait;
    use tokio::sync::Semaphore;

    use super::*;
    use crate::prompt::{CORRECTION, REQUEST};

    /// Só termina quando o teste deixa.
    struct Slow(Arc<Semaphore>);

    #[async_trait]
    impl Compactor for Slow {
        async fn compact(&self, _: Vec<Message>) -> Result<String, CompactError> {
            let _permit = self.0.acquire().await.unwrap();
            Ok("resumo antigo".into())
        }
    }

    fn long(gate: &Arc<Semaphore>) -> Conversation {
        let mut talk = Conversation::new(Arc::new(Slow(Arc::clone(gate))), 10);
        for turn in 0..5 {
            talk.draft.request(REQUEST, &format!("pedido {turn}"));
            talk.answered("{\"steps\":[]}");
        }
        talk
    }

    async fn settle() {
        for _ in 0..5 {
            tokio::task::yield_now().await;
        }
    }

    #[tokio::test]
    async fn o_resumo_nao_segura_o_turno_e_guarda_os_pedidos() {
        let gate = Arc::new(Semaphore::new(0));
        let mut talk = long(&gate);
        assert_eq!(talk.maintain().await.0, 0);
        settle().await;
        // Ainda em andamento: a conversa segue inteira.
        assert_eq!(talk.maintain().await.0, 0);
        talk.answered("");
        let recent = talk.messages();
        gate.add_permits(1);
        settle().await;
        assert_eq!(talk.maintain().await, (6, None));
        let now = talk.messages();
        assert_eq!(now.len(), 7);
        assert!(now[0].text.contains("pedido 0") && now[0].text.contains("pedido 2"));
        assert!(now[0].text.contains("> resumo antigo"));
        assert_eq!(now[2..], recent[6..]);
    }

    #[tokio::test]
    async fn uma_correcao_descarta_o_resumo_em_andamento() {
        let gate = Arc::new(Semaphore::new(1));
        let mut talk = long(&gate);
        talk.maintain().await;
        settle().await;
        talk.invalidate_summary();
        talk.draft.request(CORRECTION, "outra coisa");
        assert_eq!(talk.maintain().await.0, 0);
        assert_eq!(talk.messages().len(), 11);
    }
}
