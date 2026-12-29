//! Apoio comum: cofre em memória, coleta de turnos e a CLI de mentira.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::Value;
use vereda_domain::{ModelId, ProviderKind, SecretId, SecretStore, SecretStoreError, SecretString};
use vereda_providers::{
    Limits, Message, ProviderAdapter, ProviderError, ProviderRegistry, ProviderSpec, Screenshot,
    StopReason, Turn, TurnEvent, TurnStream,
};

pub const KEY: &str = "chave-secreta-de-teste-1234";

#[derive(Default)]
pub struct MemorySecrets(Mutex<HashMap<String, SecretString>>);

impl SecretStore for MemorySecrets {
    fn get(&self, id: &SecretId) -> Result<Option<SecretString>, SecretStoreError> {
        Ok(self.0.lock().unwrap().get(id.as_str()).cloned())
    }

    fn set(&self, id: &SecretId, value: SecretString) -> Result<(), SecretStoreError> {
        self.0.lock().unwrap().insert(id.as_str().into(), value);
        Ok(())
    }

    fn delete(&self, id: &SecretId) -> Result<(), SecretStoreError> {
        self.0.lock().unwrap().remove(id.as_str());
        Ok(())
    }
}

pub fn key_id() -> SecretId {
    SecretId::new("provider.api_key").unwrap()
}

pub fn secrets() -> Arc<MemorySecrets> {
    let store = MemorySecrets::default();
    store.set(&key_id(), SecretString::new(KEY)).unwrap();
    Arc::new(store)
}

pub fn build(spec: &ProviderSpec) -> Result<Arc<dyn ProviderAdapter>, ProviderError> {
    ProviderRegistry::standard(secrets()).build(spec)
}

pub fn quick_limits() -> Limits {
    Limits {
        connect: Duration::from_secs(10),
        stall: Duration::from_secs(10),
        turn: Duration::from_secs(20),
        grace: Duration::from_millis(500),
        ..Limits::default()
    }
}

pub fn model(id: &str) -> Option<ModelId> {
    Some(ModelId::new(id).unwrap())
}

pub fn ask(text: &str) -> Turn {
    Turn::new("SISTEMA", vec![Message::user(text)])
}

pub fn png() -> Screenshot {
    Screenshot::new(&b"\x89PNG\r\n\x1a\nresto"[..]).unwrap()
}

/// Consome o turno: o texto entregue e o desfecho. Confere que nada vem depois do fim.
pub async fn collect(mut stream: TurnStream) -> (String, Result<StopReason, ProviderError>) {
    let mut text = String::new();
    let outcome = loop {
        match stream.next().await {
            Some(Ok(TurnEvent::TextDelta(delta))) => text.push_str(&delta),
            Some(Ok(TurnEvent::Finished(reason))) => break Ok(reason),
            Some(Err(error)) => break Err(error),
            None => panic!("o fluxo acabou sem evento final"),
        }
    };
    assert_eq!(stream.next().await, None, "há eventos depois do fim");
    (text, outcome)
}

pub async fn say(
    adapter: &dyn ProviderAdapter,
    turn: Turn,
) -> (String, Result<StopReason, ProviderError>) {
    collect(adapter.send_turn(turn).await.unwrap()).await
}

pub async fn eventually(what: &str, mut check: impl FnMut() -> bool) {
    for _ in 0..500 {
        if check() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("não aconteceu: {what}");
}

/// Uma cópia da CLI de mentira numa pasta própria, com seu roteiro.
pub struct FakeCli {
    dir: tempfile::TempDir,
}

impl FakeCli {
    pub fn new(script: &[Value]) -> Self {
        let dir = tempfile::Builder::new()
            .prefix("cli falsa ")
            .tempdir_in(env!("CARGO_TARGET_TMPDIR"))
            .unwrap();
        let cli = Self { dir };
        std::fs::hard_link(example_path(), cli.exe()).unwrap();
        cli.write("script.jsonl", &lines(script));
        cli
    }

    /// Roteiro só para a execução de número `launch`, a partir de zero.
    pub fn on_launch(self, launch: usize, script: &[Value]) -> Self {
        self.write(&format!("script.{launch}.jsonl"), &lines(script));
        self
    }

    pub fn write(&self, name: &str, text: &str) {
        std::fs::write(self.dir.path().join(name), text).unwrap();
    }

    pub fn exe(&self) -> PathBuf {
        self.dir
            .path()
            .join(format!("fake_cli{}", std::env::consts::EXE_SUFFIX))
    }

    pub fn spec(&self, kind: ProviderKind) -> ProviderSpec {
        ProviderSpec {
            executable: Some(self.exe()),
            limits: quick_limits(),
            ..ProviderSpec::new(kind)
        }
    }

    fn read(&self, name: &str) -> Vec<Value> {
        std::fs::read_to_string(self.dir.path().join(name))
            .unwrap_or_default()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    /// Uma entrada por execução: argumentos, ambiente e pasta de trabalho.
    pub fn launches(&self) -> Vec<Value> {
        self.read("launches.jsonl")
    }

    pub fn args(&self, launch: usize) -> Vec<String> {
        serde_json::from_value(self.launches()[launch]["args"].clone()).unwrap()
    }

    /// Mensagens JSON recebidas pela entrada padrão.
    pub fn received(&self) -> Vec<Value> {
        self.read("stdin.jsonl")
            .iter()
            .map(|line| serde_json::from_str(line.as_str().unwrap()).unwrap())
            .collect()
    }

    pub fn is_dead(&self, name: &str) -> bool {
        std::fs::File::open(self.dir.path().join(name)).is_ok_and(|file| file.try_lock().is_ok())
    }
}

impl Drop for FakeCli {
    fn drop(&mut self) {
        // O Windows não apaga um executável enquanto o processo termina de sair.
        for _ in 0..20 {
            if std::fs::remove_dir_all(self.dir.path()).is_ok() {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

fn lines(script: &[Value]) -> String {
    script.iter().map(|step| format!("{step}\n")).collect()
}

/// O `cargo test` compila os exemplos em `examples`, ao lado da pasta deste teste.
fn example_path() -> PathBuf {
    let test = std::env::current_exe().unwrap();
    let profile = test.parent().and_then(Path::parent).unwrap();
    profile
        .join("examples")
        .join(format!("fake_cli{}", std::env::consts::EXE_SUFFIX))
}
