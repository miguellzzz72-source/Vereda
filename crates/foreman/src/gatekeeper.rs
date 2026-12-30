//! O porteiro em serviço: junta as regras, o julgamento do condutor e a pessoa.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, PoisonError};

use async_trait::async_trait;
use serde_json::Value;

use crate::brain::Brain;
use crate::cycle::{Event, Person, Question};
use crate::job::Decision;
use crate::permit::{Autonomy, Verdict, weigh};
use crate::worker::{Answer, Gate};

pub(crate) struct Gatekeeper<'a> {
    pub(crate) brain: &'a Brain,
    pub(crate) person: &'a dyn Person,
    pub(crate) goal: &'a str,
    pub(crate) stage: &'a str,
    pub(crate) folder: PathBuf,
    pub(crate) agreed: Vec<String>,
    pub(crate) autonomy: Autonomy,
    pub(crate) notes: Mutex<Notes>,
}

/// O que ficou resolvido durante a etapa.
#[derive(Debug, Default)]
pub(crate) struct Notes {
    answers: HashMap<String, Answer>,
    pub(crate) decisions: Vec<Decision>,
    pub(crate) left: Vec<String>,
}

fn open(notes: &Mutex<Notes>) -> MutexGuard<'_, Notes> {
    notes.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Gatekeeper<'_> {
    async fn ask_person(&self, what: String, line: &str, installs: bool) -> Answer {
        if installs && self.autonomy == Autonomy::CopyAndInstalls {
            open(&self.notes).decisions.push(Decision {
                what: format!("Deixei rodar `{line}`"),
                why: "você liberou instalações na cópia".into(),
            });
            return Answer::Yes;
        }
        let question = Question {
            what,
            details: line.to_owned(),
            installs,
        };
        match self.person.ask(question).await {
            Some(true) => Answer::Yes,
            Some(false) => Answer::No("A pessoa não quer isso. Siga por outro caminho.".into()),
            // Silêncio nunca é um sim.
            None => {
                // Mexer fora da cópia tem outro caminho; uma instalação pode fazer falta.
                if installs {
                    let first = line.lines().next().unwrap_or(line);
                    let short: String = first.chars().take(140).collect();
                    open(&self.notes)
                        .left
                        .push(format!("Decidir se `{short}` pode rodar"));
                }
                Answer::No("A pessoa não está para responder. Siga sem isso.".into())
            }
        }
    }

    async fn judge(&self, line: &str) -> Answer {
        match self.brain.judge(self.goal, self.stage, line).await {
            Ok((true, _)) => Answer::Yes,
            Ok((false, why)) => Answer::No(why),
            Err(_) => Answer::No("Não consegui avaliar este comando. Use outro jeito.".into()),
        }
    }
}

#[async_trait]
impl Gate for Gatekeeper<'_> {
    async fn answer(&self, tool: &str, input: &Value) -> Answer {
        let line = input["command"].as_str().unwrap_or_default();
        match weigh(tool, input, &self.folder, &self.agreed) {
            Verdict::Allow => Answer::Yes,
            Verdict::Never(why) => Answer::No(format!("Não pode: {why}.")),
            // A mesma linha não é julgada duas vezes na etapa.
            Verdict::Judge(_) | Verdict::Person { .. }
                if open(&self.notes).answers.contains_key(line) =>
            {
                let known = open(&self.notes).answers.get(line).cloned();
                known.unwrap_or_else(|| Answer::No("Use outro jeito.".into()))
            }
            Verdict::Judge(asked) => {
                let answer = self.judge(&asked).await;
                open(&self.notes)
                    .answers
                    .insert(line.to_owned(), answer.clone());
                answer
            }
            Verdict::Person { what, installs } => {
                let answer = self.ask_person(what, line, installs).await;
                open(&self.notes)
                    .answers
                    .insert(line.to_owned(), answer.clone());
                answer
            }
        }
    }

    fn doing(&self, what: String) {
        self.person.told(Event::Doing(what));
    }
}
