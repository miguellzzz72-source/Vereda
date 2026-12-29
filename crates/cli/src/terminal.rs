//! O terminal como interface: mostra os eventos e pergunta antes de agir.

use std::io::BufRead;
use std::sync::Arc;
use std::sync::mpsc::{Sender, channel};
use std::thread::JoinHandle;

use async_trait::async_trait;
use tokio::sync::Mutex;
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};
use vereda_domain::TraceRecord;
use vereda_orchestrator::{ConsentPrompt, ConsentView, StatusPublisher};
use vereda_policy::{Authorization, ConsentAuthority, ConsentRequest};

/// Imprime os eventos numa thread própria: publicar só enfileira.
pub struct Printer {
    lines: Sender<Option<String>>,
    thread: JoinHandle<()>,
}

struct Publisher(Sender<Option<String>>);

impl StatusPublisher for Publisher {
    fn publish(&self, record: &TraceRecord) {
        let event = serde_json::to_string(&record.event);
        let text = event.unwrap_or_else(|error| format!("evento ilegível: {error}"));
        // Sem impressora, não há o que fazer com o evento.
        let _ = self.0.send(Some(format!("{:>6} ms  {text}", record.at_ms)));
    }
}

impl Printer {
    pub fn start() -> Self {
        let (lines, queue) = channel::<Option<String>>();
        let thread = std::thread::spawn(move || {
            while let Ok(Some(line)) = queue.recv() {
                eprintln!("{line}");
            }
        });
        Self { lines, thread }
    }

    pub fn publisher(&self) -> Arc<dyn StatusPublisher> {
        Arc::new(Publisher(self.lines.clone()))
    }

    /// Imprime o que falta e encerra.
    pub fn finish(self) {
        let _ = self.lines.send(None);
        if self.thread.join().is_err() {
            eprintln!("a impressão dos eventos falhou");
        }
    }
}

pub struct TerminalConsent {
    authority: ConsentAuthority,
    answers: Mutex<UnboundedReceiver<String>>,
}

impl TerminalConsent {
    pub fn new(authority: ConsentAuthority) -> Self {
        let (typed, answers) = unbounded_channel();
        std::thread::spawn(move || {
            for line in std::io::stdin().lock().lines() {
                let Ok(line) = line else { break };
                if typed.send(line).is_err() {
                    break;
                }
            }
        });
        Self {
            authority,
            answers: Mutex::new(answers),
        }
    }
}

fn describe(view: &ConsentView) {
    eprintln!("\n── confirmação necessária ──");
    if let Some(app) = &view.app {
        eprintln!("programa: {app}");
    }
    if let Some(title) = &view.window_title {
        eprintln!("janela:   {title}");
    }
    eprintln!("ação:     {}", view.action);
    eprintln!("detalhes: {}", view.details);
    for reason in &view.reasons {
        eprintln!("motivo:   {reason}");
    }
    eprint!("Autorizar? [s/N] ");
}

#[async_trait]
impl ConsentPrompt for TerminalConsent {
    async fn ask(&self, view: ConsentView, request: ConsentRequest) -> Option<Authorization> {
        let mut answers = self.answers.lock().await;
        // O que foi digitado antes da pergunta não a responde.
        while answers.try_recv().is_ok() {}
        describe(&view);
        // Entrada encerrada conta como não.
        let answer = answers.recv().await?;
        let yes = matches!(answer.trim().to_lowercase().as_str(), "s" | "sim");
        yes.then(|| self.authority.approve(request).ok()).flatten()
    }
}
