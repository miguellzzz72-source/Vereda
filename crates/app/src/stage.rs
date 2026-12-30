//! Do motor para as janelas: eventos, gestos e o pedido de confirmação.

use std::sync::Arc;

use async_trait::async_trait;
use serde::Serialize;
use tauri::Emitter;
use tokio::sync::oneshot;
use vereda_domain::TraceRecord;
use vereda_orchestrator::{ConsentPrompt, ConsentView, StatusPublisher};
use vereda_policy::{Authorization, ConsentAuthority, ConsentRequest};

use crate::engine::{Note, Shared, lock};
use crate::shown::{Audience, Gesture};

pub struct Publisher(pub Arc<Shared>);

impl StatusPublisher for Publisher {
    fn publish(&self, record: &TraceRecord) {
        self.0.note(Note::Trace {
            record: record.clone(),
        });
        // Uma janela fechada não recebe eventos, e tudo bem.
        let _ = self.0.app.emit("trace", record);
    }
}

pub struct Stage {
    shared: Arc<Shared>,
}

impl Stage {
    pub fn new(shared: Arc<Shared>) -> Self {
        Self { shared }
    }
}

impl Audience for Stage {
    fn show(&self, gesture: Gesture) {
        if gesture.label != "Desenhando" {
            self.shared.note(Note::Gesture {
                label: gesture.label.clone(),
            });
        }
        if let Some((x, y)) = gesture.at {
            crate::windows::cursor_over(&self.shared.app, x, y);
        }
        let _ = self.shared.app.emit("gesture", gesture);
    }

    fn without_stop_key(&self, press: &mut dyn FnMut()) {
        crate::keys::arm_stop(&self.shared.app, false);
        press();
        // Dá tempo de a tecla chegar ao programa antes de voltar a escutá-la.
        std::thread::sleep(std::time::Duration::from_millis(80));
        crate::keys::arm_stop(&self.shared.app, true);
    }
}

#[derive(Debug, Clone, Serialize)]
struct Question {
    /// Quem quer fazer isto, quando não é um pedido da própria pessoa.
    guest: Option<String>,
    app: Option<String>,
    window: Option<String>,
    action: String,
    details: String,
    reasons: Vec<String>,
}

/// Pergunta na ilha. Só o clique da pessoa libera; o modelo não alcança o app.
pub struct IslandConsent {
    authority: ConsentAuthority,
    shared: Arc<Shared>,
}

impl IslandConsent {
    pub fn new(authority: ConsentAuthority, shared: Arc<Shared>) -> Self {
        Self { authority, shared }
    }
}

/// Fecha a pergunta mesmo se a execução for cancelada no meio.
struct Closing<'a>(&'a Shared);

impl Drop for Closing<'_> {
    fn drop(&mut self) {
        *lock(&self.0.question) = None;
        let _ = self.0.app.emit("question_closed", ());
    }
}

#[async_trait]
impl ConsentPrompt for IslandConsent {
    async fn ask(&self, view: ConsentView, request: ConsentRequest) -> Option<Authorization> {
        let (answer, waiting) = oneshot::channel();
        *lock(&self.shared.question) = Some(answer);
        let _closing = Closing(&self.shared);
        let question = Question {
            guest: lock(&self.shared.guest).clone(),
            app: view.app,
            window: view.window_title,
            action: view.action,
            details: view.details,
            reasons: view.reasons,
        };
        // Sem ter como perguntar, a resposta é não.
        self.shared.app.emit("question", question).ok()?;
        let yes = waiting.await.unwrap_or(false);
        yes.then(|| self.authority.approve(request).ok()).flatten()
    }
}
