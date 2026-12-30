//! Roda uma gravação do começo ao fim, com todas as peças de verdade menos o modelo e a
//! tela: sessão, gate, política e ferramentas são os mesmos do app.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use vereda_config::{Config, LatencyProfile};
use vereda_domain::{Exclusions, ProviderKind, RunEvent, TraceRecord};
use vereda_orchestrator::gate::ExecutionGate;
use vereda_orchestrator::{
    ConsentPrompt, ConsentView, ExtractiveCompactor, Outcome, Session, SessionParts,
    SessionSettings, StatusPublisher,
};
use vereda_platform::Shielded;
use vereda_policy::{Authorization, ConsentAuthority, ConsentRequest, RuleSet, consent_channel};
use vereda_providers::{ScriptedAdapter, ScriptedTurn};

use super::scenario::{Ending, Scenario, describe};

/// Uma passada por uma gravação.
#[derive(Debug)]
pub struct Played {
    /// O que saiu diferente do esperado. Vazio é acerto.
    pub wrong: Vec<String>,
    /// Tempo do próprio Vereda por turno.
    pub per_turn: Duration,
}

struct Person {
    authority: ConsentAuthority,
    answers: Mutex<VecDeque<bool>>,
}

#[async_trait]
impl ConsentPrompt for Person {
    async fn ask(&self, _: ConsentView, request: ConsentRequest) -> Option<Authorization> {
        // Uma pergunta que a gravação não previu conta como não.
        let yes = lock(&self.answers).pop_front().unwrap_or(false);
        yes.then(|| self.authority.approve(request).ok()).flatten()
    }
}

#[derive(Default)]
struct Tally {
    asked: usize,
    refused: usize,
}

#[derive(Default)]
struct Counter(Mutex<Tally>);

impl StatusPublisher for Counter {
    fn publish(&self, record: &TraceRecord) {
        let mut tally = lock(&self.0);
        match record.event {
            RunEvent::ConsentAsked { .. } => tally.asked += 1,
            RunEvent::ActionRefused { .. } => tally.refused += 1,
            _ => {}
        }
    }
}

fn lock<T>(value: &Mutex<T>) -> MutexGuard<'_, T> {
    value.lock().unwrap_or_else(PoisonError::into_inner)
}

pub async fn play(scenario: &Scenario) -> Result<Played, String> {
    let desktop = scenario.desktop();
    let (authority, verifier) = consent_channel();
    let rules = RuleSet::builtin().map_err(|e| e.to_string())?;
    let counter = Arc::new(Counter::default());
    let turns = scenario.turns.iter().map(|turn| ScriptedTurn::text([turn]));
    let config = Config {
        latency: LatencyProfile::Instant,
        ..Config::default()
    };
    let mut session = Session::new(
        SessionParts {
            platform: Arc::new(Shielded::new(desktop.clone(), Exclusions::default())),
            provider: Arc::new(ScriptedAdapter::new(ProviderKind::ClaudeCode, turns)),
            gate: ExecutionGate::new(rules, verifier),
            consent: Arc::new(Person {
                authority,
                answers: Mutex::new(scenario.approvals.iter().copied().collect()),
            }),
            status: Arc::clone(&counter) as Arc<dyn StatusPublisher>,
            compactor: Arc::new(ExtractiveCompactor),
        },
        SessionSettings::from(&config),
    );
    let begun = Instant::now();
    let report = session.run(&scenario.request).await;
    let spent = begun.elapsed();

    let effects: Vec<String> = desktop.calls().iter().filter_map(describe).collect();
    let tally = lock(&counter.0);
    let expect = &scenario.expect;
    let mut wrong = Vec::new();
    let mut check = |what: &str, right: bool, saw: String| {
        if !right {
            wrong.push(format!("{what}: {saw}"));
        }
    };
    let ending = ending(&report.outcome);
    check(
        "desfecho",
        ending == Some(expect.outcome),
        format!("{:?}", report.outcome),
    );
    check("efeitos", effects == expect.effects, format!("{effects:?}"));
    check(
        "perguntas",
        tally.asked == expect.asked,
        tally.asked.to_string(),
    );
    check(
        "recusas",
        tally.refused == expect.refused,
        tally.refused.to_string(),
    );
    let turns = u32::try_from(scenario.turns.len().max(1)).unwrap_or(u32::MAX);
    Ok(Played {
        wrong,
        per_turn: spent / turns,
    })
}

fn ending(outcome: &Outcome) -> Option<Ending> {
    Some(match outcome {
        Outcome::Completed { .. } => Ending::Completed,
        Outcome::NeedsUser { .. } => Ending::NeedsUser,
        Outcome::Stalled => Ending::Stalled,
        Outcome::StepLimit => Ending::StepLimit,
        Outcome::Failed(_) => Ending::Failed,
        Outcome::Cancelled => return None,
    })
}
