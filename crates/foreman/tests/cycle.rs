//! O trabalho inteiro, com um projeto de verdade em git e agentes de mentira.

#![allow(clippy::unwrap_used)]

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use async_trait::async_trait;
use serde_json::{Value, json};
use tempfile::TempDir;
use vereda_domain::ProviderKind;
use vereda_foreman::{
    Answer, Autonomy, Brain, Event, Foreman, Found, Gate, Limits, Person, Progress, Question,
    Shelf, Status, Worker, WorkerError, open,
};
use vereda_providers::{ScriptedAdapter, ScriptedTurn};

fn git(folder: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@t"])
        .args(args)
        .current_dir(folder)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

/// Falha enquanto o arquivo não existir na raiz.
fn needs(file: &str) -> String {
    if cfg!(windows) {
        format!("dir /b {file}")
    } else {
        format!("ls {file}")
    }
}

struct World {
    dir: TempDir,
}

impl World {
    fn new() -> Self {
        let world = Self {
            dir: tempfile::tempdir().unwrap(),
        };
        std::fs::create_dir(world.project()).unwrap();
        std::fs::write(world.project().join("leia.md"), "oi\n").unwrap();
        std::fs::write(world.project().join("velho_test.txt"), "firme\n").unwrap();
        git(&world.project(), &["init", "--quiet", "-b", "main"]);
        git(&world.project(), &["add", "."]);
        git(&world.project(), &["commit", "--quiet", "-m", "começo"]);
        git(
            &world.project(),
            &["remote", "add", "origin", "https://exemplo.invalid/x.git"],
        );
        world
    }

    fn project(&self) -> PathBuf {
        self.dir.path().join("loja")
    }

    fn shelf(&self) -> Shelf {
        Shelf::new(self.dir.path().join("trabalhos"))
    }

    async fn foreman(&self, brain: &[Value], hands: Vec<Move>, person: Arc<Someone>) -> Foreman {
        let parts = open(
            &self.shelf(),
            &self.project(),
            "fazer a.txt",
            Autonomy::Copy,
        )
        .await;
        self.lead(parts.unwrap(), brain, hands, person)
    }

    fn lead(
        &self,
        parts: (vereda_foreman::Job, vereda_foreman::Copy),
        brain: &[Value],
        hands: Vec<Move>,
        person: Arc<Someone>,
    ) -> Foreman {
        let turns = brain
            .iter()
            .map(|reply| ScriptedTurn::text([reply.to_string()]));
        let mind = Arc::new(ScriptedAdapter::new(ProviderKind::ClaudeCode, turns));
        let folder = parts.1.folder();
        let worker = Hands {
            folder,
            moves: hands.into(),
        };
        let brain = Brain::new(mind.clone(), mind);
        Foreman::new(
            parts,
            self.shelf(),
            brain,
            Box::new(worker),
            person,
            Limits::default(),
        )
    }
}

/// O que o agente de mentira faz numa ordem.
enum Move {
    Write(&'static str, &'static str),
    Ask(&'static str),
    Fall(WorkerError),
}

struct Hands {
    folder: PathBuf,
    moves: VecDeque<Move>,
}

#[async_trait]
impl Worker for Hands {
    async fn work(&mut self, _: &str, gate: &dyn Gate) -> Result<String, WorkerError> {
        match self.moves.pop_front().unwrap() {
            Move::Write(name, text) => {
                std::fs::write(self.folder.join(name), text).unwrap();
                Ok("tudo pronto e testado, confia".into())
            }
            Move::Ask(line) => match gate.answer("Bash", &json!({"command": line})).await {
                Answer::Yes => Ok("rodou".into()),
                Answer::No(why) => Ok(why),
            },
            Move::Fall(error) => Err(error),
        }
    }

    async fn forget(&mut self) {}
}

#[derive(Default)]
struct Someone {
    answer: Option<bool>,
    wishes: Mutex<Vec<String>>,
    pause: bool,
    asked: Mutex<Vec<Question>>,
    events: Mutex<Vec<Event>>,
}

#[async_trait]
impl Person for Someone {
    async fn ask(&self, question: Question) -> Option<bool> {
        self.asked.lock().unwrap().push(question);
        self.answer
    }

    fn told(&self, event: Event) {
        self.events.lock().unwrap().push(event);
    }

    fn heard(&self) -> Vec<String> {
        std::mem::take(&mut self.wishes.lock().unwrap())
    }

    fn wants_pause(&self) -> bool {
        self.pause
    }
}

fn plan(stages: &[(&str, &str)]) -> Value {
    let steps: Vec<_> = stages
        .iter()
        .map(|(title, file)| json!({"titulo": title, "ordem": "faça", "provas": [needs(file)]}))
        .collect();
    json!({
        "pronto": [{"o_que": "a.txt existe", "comando": needs("a.txt")}, {"o_que": "o texto é claro"}],
        "etapas": steps,
        "escolhas": [{"o_que": "nome a.txt", "por_que": "é o comum"}],
        "falta_a_pessoa": ["publicar"]
    })
}
fn ok() -> Value {
    json!({"problemas": [{"o_que": "o nome podia ser outro", "grave": false}]})
}
fn fix() -> Value {
    json!({"ordem": "tente assim"})
}
fn truth(is_true: bool) -> Value {
    json!({"itens": [{"verdade": is_true, "visto": "li a.txt"}]})
}

#[tokio::test]
async fn o_relato_do_agente_nao_vale_como_prova() {
    let world = World::new();
    std::fs::write(world.project().join("rascunho.txt"), "fora do commit").unwrap();
    // Na primeira vez ele faz o arquivo errado e diz que está pronto.
    let hands = vec![Move::Write("b.txt", "x"), Move::Write("a.txt", "y")];
    let brain = [
        json!({"ler": ["leia.md", "../segredo", ".env"]}),
        plan(&[("Criar", "a.txt")]),
        fix(),
        ok(),
        truth(true),
    ];
    let mut foreman = world.foreman(&brain, hands, Arc::default()).await;
    assert_eq!(foreman.run().await.unwrap(), Status::Proven);

    let job = foreman.job().clone();
    assert_eq!(job.stages[0].attempts, 2);
    assert!(job.criteria.iter().all(|one| one.found == Found::Proven));
    assert_eq!(
        job.left.len(),
        2,
        "o rascunho e a publicação: {:?}",
        job.left
    );
    let copy = foreman.folder();
    assert_eq!(
        git(&copy, &["remote"]),
        "",
        "a cópia não tem para onde enviar"
    );
    assert!(!copy.join("rascunho.txt").exists());

    // O projeto só muda quando a pessoa pede, e ainda assim num ramo à parte.
    assert!(!world.project().join("a.txt").exists());
    let branch = Foreman::bring(&world.shelf(), &job.id).await.unwrap();
    assert_eq!(
        git(&world.project(), &["show", &format!("{branch}:a.txt")]),
        "y"
    );
    assert!(!world.project().join("a.txt").exists());
    assert_eq!(git(&world.project(), &["branch", "--show-current"]), "main");

    world.shelf().discard(&job.id).unwrap();
    assert!(world.shelf().all().is_empty() && world.project().join("leia.md").exists());
    assert!(world.shelf().discard("../loja").is_err());
}

#[tokio::test]
async fn travado_ele_desfaz_e_muda_de_plano_sozinho() {
    let world = World::new();
    let hands = vec![
        Move::Write("b.txt", "1"),
        Move::Write("velho_test.txt", "afrouxado"),
        Move::Fall(WorkerError::Lost),
        Move::Write("a.txt", "ok"),
    ];
    let another = json!({"etapas": [{"titulo": "Outro caminho", "ordem": "faça", "provas": [needs("a.txt")]}]});
    let brain = [
        plan(&[("Criar", "a.txt")]),
        fix(),
        fix(),
        another,
        ok(),
        truth(true),
    ];
    let someone = Arc::new(Someone::default());
    let mut foreman = world.foreman(&brain, hands, someone.clone()).await;
    // A terceira tentativa é a última: a queda dela encerra, e continuar retoma do ponto bom.
    let status = foreman.run().await.unwrap();
    assert!(matches!(status, Status::Stuck(_)), "{status:?}");
    drop(foreman);

    let id = world.shelf().all()[0].id.clone();
    let parts = Foreman::reopen(&world.shelf(), &id).unwrap();
    assert_eq!(parts.0.stages[0].progress, Progress::Doing);
    let hands = vec![
        Move::Write("b.txt", "1"),
        Move::Write("b.txt", "2"),
        Move::Write("b.txt", "3"),
        Move::Write("a.txt", "ok"),
    ];
    let another = json!({"etapas": [{"titulo": "Outro caminho", "ordem": "faça", "provas": [needs("a.txt")]}]});
    let mut foreman = world.lead(
        parts,
        &[fix(), fix(), another, ok(), truth(true)],
        hands,
        someone.clone(),
    );
    assert_eq!(foreman.run().await.unwrap(), Status::Proven);
    let copy = foreman.folder();
    assert!(
        !copy.join("b.txt").exists(),
        "o caminho que falhou foi desfeito"
    );
    let kept = std::fs::read_to_string(copy.join("velho_test.txt")).unwrap();
    assert_eq!(kept.trim(), "firme");
    let events = someone.events.lock().unwrap();
    assert!(events.contains(&Event::ChangedPlan(vec!["Outro caminho".into()])));
}

#[tokio::test]
async fn o_que_nao_foi_provado_nao_vira_pronto() {
    let world = World::new();
    let hands = vec![
        Move::Write("a.txt", "1"),
        Move::Write("a.txt", "2"),
        Move::Write("a.txt", "3"),
    ];
    let brain = [
        plan(&[("Criar", "a.txt")]),
        ok(),
        truth(false),
        ok(),
        truth(false),
        ok(),
        truth(false),
    ];
    let mut foreman = world.foreman(&brain, hands, Arc::default()).await;
    assert_eq!(foreman.run().await.unwrap(), Status::Partial);
    let report = foreman.job().report();
    assert!(report.contains("nem tudo foi provado") && report.contains("o texto é claro: FALHOU"));
}

#[tokio::test]
async fn silencio_nao_e_sim_e_publicar_nem_pergunta() {
    let world = World::new();
    let someone = Arc::new(Someone::default());
    let hands = vec![
        Move::Ask("npm install x"),
        Move::Ask("git push"),
        Move::Write("a.txt", "1"),
    ];
    let brain = [plan(&[("Criar", "a.txt")]), fix(), fix(), ok(), truth(true)];
    let mut foreman = world.foreman(&brain, hands, someone.clone()).await;
    assert_eq!(foreman.run().await.unwrap(), Status::Proven);
    let asked = someone.asked.lock().unwrap();
    assert_eq!(asked.len(), 1, "só a instalação chega à pessoa: {asked:?}");
    assert!(
        foreman
            .job()
            .left
            .iter()
            .any(|what| what.contains("npm install x"))
    );
}

#[tokio::test]
async fn para_no_horario_e_uma_prova_perigosa_volta_a_quem_planejou() {
    let world = World::new();
    let mut bad = plan(&[("Criar", "a.txt")]);
    bad["pronto"][0]["comando"] = "git push".into();
    let brain = [bad, plan(&[("Criar", "a.txt")])];
    let mut foreman = world.foreman(&brain, Vec::new(), Arc::default()).await;
    foreman.limits.until = Some(SystemTime::now());
    assert!(matches!(foreman.run().await.unwrap(), Status::Paused(_)));
    let saved = world.shelf().load(&foreman.job().id).unwrap();
    assert_eq!(&saved, foreman.job());
    assert!(!saved.agreed().iter().any(|line| line.contains("push")));
}

#[tokio::test]
async fn um_recado_no_meio_tambem_precisa_ser_provado() {
    let world = World::new();
    let someone = Arc::new(Someone {
        wishes: Mutex::new(vec!["em azul".into()]),
        ..Someone::default()
    });
    let truths = |second: bool| json!({"itens": [{"verdade": true}, {"verdade": second}]});
    let hands = vec![Move::Write("a.txt", "1"), Move::Write("a.txt", "azul")];
    let brain = [
        plan(&[("Criar", "a.txt")]),
        ok(),
        truths(false),
        ok(),
        truths(true),
    ];
    let mut foreman = world.foreman(&brain, hands, someone).await;
    assert_eq!(foreman.run().await.unwrap(), Status::Proven);
    let job = foreman.job();
    assert_eq!(job.wishes, ["em azul"]);
    assert_eq!(
        job.stages.len(),
        2,
        "o recado não atendido virou mais uma etapa"
    );

    let world = World::new();
    let someone = Arc::new(Someone {
        pause: true,
        ..Someone::default()
    });
    let mut foreman = world
        .foreman(&[plan(&[("Criar", "a.txt")])], Vec::new(), someone)
        .await;
    assert!(matches!(foreman.run().await.unwrap(), Status::Paused(_)));
}

#[tokio::test]
async fn uma_critica_sem_fundamento_e_recusada_e_registrada() {
    let world = World::new();
    let serious = json!({"problemas": [{"o_que": "não vi a prova", "grave": true}]});
    let accept = json!({"aceitar": "a prova passou"});
    let brain = [
        plan(&[("Criar", "a.txt")]),
        serious,
        accept.clone(),
        truth(true),
    ];
    let hands = vec![Move::Write("a.txt", "1")];
    let mut foreman = world.foreman(&brain, hands, Arc::default()).await;
    assert_eq!(foreman.run().await.unwrap(), Status::Proven);
    assert!(
        foreman
            .job()
            .decisions
            .iter()
            .any(|one| one.what.contains("não vi a prova"))
    );

    // Com uma prova falhando, aceitar não é uma resposta possível.
    let world = World::new();
    let brain = [
        plan(&[("Criar", "a.txt")]),
        accept,
        fix(),
        ok(),
        truth(true),
    ];
    let hands = vec![Move::Write("b.txt", "1"), Move::Write("a.txt", "1")];
    let mut foreman = world.foreman(&brain, hands, Arc::default()).await;
    assert_eq!(foreman.run().await.unwrap(), Status::Proven);
    assert_eq!(foreman.job().stages[0].attempts, 2);
}
