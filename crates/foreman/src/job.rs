//! O trabalho: o que se quer, como se prova, em que pé está. Vai para o disco a cada passo.

use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use vereda_domain::ProviderKind;

use crate::permit::Autonomy;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Proof {
    /// Uma linha que termina bem.
    Command(String),
    /// Outro modelo lê as mudanças e diz.
    Review,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Found {
    #[default]
    Unchecked,
    Proven,
    Failed,
}

/// Uma parte da visão do pronto.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Criterion {
    pub what: String,
    pub proof: Proof,
    #[serde(default)]
    pub found: Found,
    /// O que se viu ao conferir.
    #[serde(default)]
    pub seen: String,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Progress {
    #[default]
    Todo,
    Doing,
    Done,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stage {
    pub title: String,
    pub order: String,
    /// Linhas que precisam terminar bem ao fim da etapa.
    #[serde(default)]
    pub proofs: Vec<String>,
    #[serde(default)]
    pub progress: Progress,
    #[serde(default)]
    pub attempts: u8,
}

/// Algo que foi escolhido sem perguntar, para a pessoa ver no fim.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Decision {
    pub what: String,
    pub why: String,
}

/// Uma prova rodada antes de o trabalho começar.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Check {
    pub line: String,
    pub passed: bool,
    pub tail: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind", content = "why")]
pub enum Status {
    #[default]
    Planning,
    /// O plano espera a pessoa.
    Ready,
    Working,
    /// Parou num limite; dá para continuar.
    Paused(String),
    /// Tudo o que define o pronto foi provado.
    Proven,
    /// Chegou ao fim com algo que não foi provado.
    Partial,
    Stuck(String),
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Ways {
    pub reviewer: Option<ProviderKind>,
    /// Percentual de uso da conta em que ele para.
    pub max_usage: Option<u8>,
    pub max_minutes: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Job {
    /// Como a pessoa quis que fosse feito, para valer também ao continuar.
    #[serde(default)]
    pub ways: Ways,
    /// Recados dados durante o trabalho. Valem tanto quanto o objetivo.
    #[serde(default)]
    pub wishes: Vec<String>,
    pub id: String,
    pub goal: String,
    pub project: PathBuf,
    /// A pasta escolhida, dentro do repositório.
    pub inside: PathBuf,
    pub autonomy: Autonomy,
    /// De onde a cópia partiu.
    pub base: String,
    /// O último ponto bom.
    pub point: String,
    #[serde(default)]
    pub status: Status,
    #[serde(default)]
    pub criteria: Vec<Criterion>,
    #[serde(default)]
    pub stages: Vec<Stage>,
    #[serde(default)]
    pub before: Vec<Check>,
    #[serde(default)]
    pub decisions: Vec<Decision>,
    /// O que só a pessoa pode fazer ou liberar.
    #[serde(default)]
    pub left: Vec<String>,
    #[serde(default)]
    pub replans: u8,
}

impl Job {
    /// O pedido inteiro, com o que a pessoa acrescentou depois.
    pub fn wanted(&self) -> String {
        if self.wishes.is_empty() {
            return self.goal.clone();
        }
        format!(
            "{}\n\nPedido depois, e vale mais:\n- {}",
            self.goal,
            self.wishes.join("\n- ")
        )
    }

    /// Um recado muda o que é "pronto": precisa ser provado como o resto.
    pub fn wish(&mut self, text: String) {
        self.criteria.push(Criterion {
            what: text.clone(),
            proof: Proof::Review,
            found: Found::Unchecked,
            seen: String::new(),
        });
        self.wishes.push(text);
    }

    /// Linhas combinadas: o agente pode rodá-las sem perguntar.
    pub fn agreed(&self) -> Vec<String> {
        let checks = self.criteria.iter().filter_map(|one| match &one.proof {
            Proof::Command(line) => Some(line),
            Proof::Review => None,
        });
        let own = self.stages.iter().flat_map(|stage| &stage.proofs);
        checks.chain(own).cloned().collect()
    }

    /// Guarda um pedido à pessoa uma vez só.
    pub fn leave(&mut self, what: String) {
        if !self.left.contains(&what) {
            self.left.push(what);
        }
    }

    /// O relatório do fim, para ler ou guardar.
    pub fn report(&self) -> String {
        let mut text = format!("# {}\n\n", self.goal);
        text.push_str(&match &self.status {
            Status::Proven => "Pronto, e provado.\n".to_owned(),
            Status::Partial => "Terminei, mas nem tudo foi provado.\n".to_owned(),
            Status::Stuck(why) => format!("Travei: {why}\n"),
            Status::Paused(why) => format!("Parei por enquanto: {why}\n"),
            Status::Planning | Status::Ready => "Ainda não comecei.\n".to_owned(),
            Status::Working => "Em andamento.\n".to_owned(),
        });
        let mut part = |title: &str, lines: Vec<String>| {
            if !lines.is_empty() {
                text.push_str(&format!("\n## {title}\n\n- {}\n", lines.join("\n- ")));
            }
        };
        let criterion = |one: &Criterion| {
            let found = match one.found {
                Found::Proven => "provado",
                Found::Failed => "FALHOU",
                Found::Unchecked => "não conferido",
            };
            let how = match &one.proof {
                Proof::Command(line) => format!("`{line}`"),
                Proof::Review => "revisão".to_owned(),
            };
            let seen = if one.seen.is_empty() {
                String::new()
            } else {
                format!(". {}", one.seen)
            };
            format!("{}: {found}, por {how}{seen}", one.what)
        };
        part(
            "O que define o pronto",
            self.criteria.iter().map(criterion).collect(),
        );
        let stage = |one: &Stage| {
            let mark = if one.progress == Progress::Done {
                "feita"
            } else {
                "não feita"
            };
            format!("{}: {mark}", one.title)
        };
        part("Etapas", self.stages.iter().map(stage).collect());
        let broken = self.before.iter().filter(|check| !check.passed);
        part(
            "Já falhava antes de eu começar",
            broken.map(|check| format!("`{}`", check.line)).collect(),
        );
        let decided = |one: &Decision| format!("{} ({})", one.what, one.why);
        part(
            "O que decidi por você",
            self.decisions.iter().map(decided).collect(),
        );
        part("Falta você", self.left.clone());
        text
    }
}

/// Onde os trabalhos ficam.
#[derive(Debug, Clone)]
pub struct Shelf {
    root: PathBuf,
}

const FILE: &str = "trabalho.json";

impl Shelf {
    /// A mesma pasta para o app e para o terminal.
    pub fn standard() -> std::io::Result<Self> {
        let base = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .or_else(|| {
                let home = std::env::var_os("HOME")?;
                Some(PathBuf::from(home).join(".local").join("share"))
            });
        let base = base.ok_or_else(|| std::io::Error::other("não achei a pasta de dados"))?;
        Ok(Self::new(base.join("Vereda").join("trabalhos")))
    }

    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }

    /// O nome vem da linha de comando: só letras simples, números e hífens viram pasta.
    fn place(&self, id: &str) -> std::io::Result<PathBuf> {
        let plain = |c: char| c.is_ascii_alphanumeric() || c == '-';
        if id.is_empty() || !id.chars().all(plain) {
            return Err(std::io::Error::other("nome de trabalho inválido"));
        }
        Ok(self.root.join(id))
    }

    pub fn copy_of(&self, id: &str) -> std::io::Result<PathBuf> {
        Ok(self.place(id)?.join("copia"))
    }

    /// Um nome novo: a data em segundos já separa um do outro, e o laço resolve o empate.
    pub fn new_id(&self) -> String {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
        let mut number = now.map_or(0, |time| time.as_secs());
        while self.root.join(number.to_string()).exists() {
            number += 1;
        }
        number.to_string()
    }

    pub fn save(&self, job: &Job) -> std::io::Result<()> {
        let folder = self.place(&job.id)?;
        std::fs::create_dir_all(&folder)?;
        let text = serde_json::to_vec_pretty(job).map_err(std::io::Error::other)?;
        let mut file = tempfile::NamedTempFile::new_in(&folder)?;
        file.write_all(&text)?;
        file.as_file().sync_all()?;
        file.persist(folder.join(FILE))
            .map_err(|error| error.error)?;
        Ok(())
    }

    pub fn load(&self, id: &str) -> std::io::Result<Job> {
        let text = std::fs::read(self.place(id)?.join(FILE))?;
        serde_json::from_slice(&text).map_err(std::io::Error::other)
    }

    /// Todos, do mais novo ao mais antigo. Um arquivo estragado não esconde os outros.
    pub fn all(&self) -> Vec<Job> {
        let entries = std::fs::read_dir(&self.root)
            .into_iter()
            .flatten()
            .flatten();
        let names = entries.filter_map(|entry| entry.file_name().into_string().ok());
        let mut jobs: Vec<Job> = names.filter_map(|name| self.load(&name).ok()).collect();
        jobs.sort_by(|a, b| b.id.cmp(&a.id));
        jobs
    }

    /// Apaga o trabalho e a cópia dele. O projeto da pessoa não é tocado.
    pub fn discard(&self, id: &str) -> std::io::Result<()> {
        let folder = self.place(id)?;
        if !folder.join(FILE).is_file() {
            return Err(std::io::Error::from(std::io::ErrorKind::NotFound));
        }
        writable(&folder)?;
        std::fs::remove_dir_all(folder)
    }
}

/// O git deixa objetos só para leitura, e o Windows se recusa a apagá-los assim.
#[allow(
    clippy::permissions_set_readonly_false,
    reason = "são arquivos que vão ser apagados"
)]
fn writable(folder: &Path) -> std::io::Result<()> {
    for entry in std::fs::read_dir(folder)?.flatten() {
        let kind = entry.file_type()?;
        if kind.is_dir() {
            writable(&entry.path())?;
        } else if kind.is_file() && cfg!(windows) {
            let mut permissions = entry.metadata()?.permissions();
            if permissions.readonly() {
                permissions.set_readonly(false);
                std::fs::set_permissions(entry.path(), permissions)?;
            }
        }
    }
    Ok(())
}
