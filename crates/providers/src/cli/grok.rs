//! Grok CLI (a mesma que atende as contas do Cursor), pelo protocolo ACP.
//!
//! Roda com uma casa própria e vazia, com um perfil de agente sem ferramentas, e só a conta
//! vem da casa do usuário. A CLI anota nessa casa as ferramentas que oferece ao modelo: o
//! Vereda lê a anotação a cada turno, antes de aceitar a primeira palavra da resposta.

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use serde_json::{Value, json};
use vereda_domain::{Effort, ProviderKind, SecretStore};

use super::acp::{self, Piece, answer_to, breach, hello, prompt, request, stop_reason};
use super::process::CliProcess;
use super::workspace::Workspace;
use super::{CliSettings, Dialogue, NAME, locate, prompt_text};
use crate::adapter::ProviderAdapter;
use crate::error::{IsolationBreach, ProviderError};
use crate::offer::Offer;
use crate::readiness::lock;
use crate::registry::ProviderSpec;
use crate::stream::TurnSink;
use crate::turn::{StopReason, Turn};
use crate::warm::{Driver, Interrupted, Pace, Session, WarmAdapter};

pub(crate) const PROGRAM: locate::Program = locate::Program {
    name: "grok",
    npm: &[],
};
const INITIALIZE: u64 = 1;
const AUTHENTICATE: u64 = 2;
const NEW_SESSION: u64 = 3;

/// As formas de entrar que não abrem o navegador.
const QUIET_SIGN_INS: [&str; 2] = ["cached_token", "xai.api_key"];

/// `tools: []` é ignorado pela CLI; o que ela respeita é a lista do que tirar.
const TOOLS: [&str; 28] = [
    "run_terminal_command",
    "read_file",
    "search_replace",
    "write",
    "list_dir",
    "grep",
    "kill_command_or_subagent",
    "wait_commands_or_subagents",
    "get_command_or_subagent_output",
    "todo_write",
    "scheduler_create",
    "scheduler_delete",
    "scheduler_list",
    "monitor",
    "search_tool",
    "use_tool",
    "update_goal",
    "enter_plan_mode",
    "exit_plan_mode",
    "ask_user_question",
    "send_feedback",
    "image_gen",
    "image_edit",
    "image_to_video",
    "reference_to_video",
    "web_search",
    "web_fetch",
    "Agent",
];

/// Recusa tudo, caso alguma ferramenta escape, e não divide processo com outra janela.
const CONFIG: &str = r#"[cli]
auto_update = false
use_leader = false

[features]
backend_tools = false
shared_daemon = false

[permission]
deny = ["*"]
"#;

/// Tudo o que a CLI faria além de responder, ou leria de outros programas.
const OFF: [&str; 9] = [
    "GROK_MEMORY",
    "GROK_SUBAGENTS",
    "GROK_WORKFLOWS",
    "GROK_WEB_FETCH",
    "GROK_BACKEND_SEARCH",
    "GROK_TELEMETRY_ENABLED",
    "GROK_TURN_SUMMARY",
    "GROK_TITLE_REFRESH",
    "GROK_SESSION_RECAP",
];
const OTHER_PROGRAMS: [&str; 3] = ["CLAUDE", "CURSOR", "CODEX"];
const THEIR_SETTINGS: [&str; 6] = ["SKILLS", "RULES", "AGENTS", "MCPS", "HOOKS", "SESSIONS"];

#[derive(Debug)]
pub(crate) struct Grok {
    settings: CliSettings,
    /// Ferramentas que esta versão tem e a lista acima não conhece.
    learned: Mutex<BTreeSet<String>>,
    /// Só o teste com a CLI de verdade usa, para apontá-la para um servidor local.
    pub(crate) extra_config: String,
}

pub(crate) struct GrokSession {
    process: CliProcess,
    id: String,
    next_request: u64,
    system: String,
    dialogue: Dialogue,
    offer: Offer,
}

#[async_trait]
impl Session for GrokSession {
    async fn close(self) {
        self.process.close().await;
    }
}

pub(crate) fn build(
    spec: &ProviderSpec,
    _secrets: &Arc<dyn SecretStore>,
) -> Result<Arc<dyn ProviderAdapter>, ProviderError> {
    let driver = Grok::new(CliSettings::new(spec, &PROGRAM)?);
    Ok(Arc::new(WarmAdapter::new(driver, spec.limits.clone())))
}

fn arguments(model: Option<&str>, effort: Option<Effort>, profile: &Path) -> Vec<OsString> {
    let mut args = ["agent", "--no-leader"].map(OsString::from).to_vec();
    if let Some(model) = model {
        args.extend(["--model".into(), model.into()]);
    }
    if let Some(effort) = effort {
        args.extend(["--reasoning-effort".into(), effort.as_str().into()]);
    }
    args.extend(["--agent-profile".into(), profile.into(), "stdio".into()]);
    args
}

/// O perfil sem ferramentas. O prompt do sistema vai à parte, ao abrir a sessão.
fn profile(learned: &BTreeSet<String>) -> String {
    let known = TOOLS.iter().copied();
    let names: Vec<&str> = known.chain(learned.iter().map(String::as_str)).collect();
    format!(
        "---\nname: {NAME}\ndescription: Só texto\ntools: []\ndisallowedTools: {}\n\
         permissionMode: dontAsk\n---\nResponda só com texto.\n",
        names.join(", ")
    )
}

/// Onde a CLI guarda a conta. Ela mesma lê e renova o arquivo; o Vereda não o abre.
fn account_file(variable: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    if let Some(chosen) = variable("GROK_AUTH_PATH") {
        return Some(chosen.into());
    }
    let home = match variable("GROK_HOME") {
        Some(home) => PathBuf::from(home),
        None => PathBuf::from(variable("USERPROFILE").or_else(|| variable("HOME"))?).join(".grok"),
    };
    Some(home.join("auth.json"))
}

fn environment(workspace: &Workspace) -> Vec<(String, OsString)> {
    let home = workspace.path("home");
    let mut env: Vec<(String, OsString)> = vec![
        ("GROK_HOME".into(), workspace.path("grok").into()),
        ("USERPROFILE".into(), home.clone().into()),
        ("HOME".into(), home.into()),
        ("GROK_DISABLE_AUTOUPDATER".into(), "1".into()),
    ];
    if let Some(account) = account_file(|name| std::env::var_os(name)) {
        env.push(("GROK_AUTH_PATH".into(), account.into()));
    }
    env.extend(OFF.map(|name| (name.to_owned(), "0".into())));
    for program in OTHER_PROGRAMS {
        env.extend(
            THEIR_SETTINGS.map(|what| (format!("GROK_{program}_{what}_ENABLED"), "0".into())),
        );
    }
    env
}

/// As ferramentas que a CLI anotou ter oferecido nesta sessão. `None` se não anotou ou se o
/// formato é outro.
fn offered_tools(grok_home: &Path, session: &str) -> Option<Vec<String>> {
    // O nome vem da CLI: não pode virar outro caminho.
    if session.is_empty()
        || !session
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-')
    {
        return None;
    }
    let folders = std::fs::read_dir(grok_home.join("sessions")).ok()?;
    let note = folders
        .flatten()
        .map(|folder| folder.path().join(session).join("tool_definitions.json"))
        .find(|file| file.is_file())?;
    let tools: Vec<Value> = serde_json::from_slice(&std::fs::read(note).ok()?).ok()?;
    let name = |tool: &Value| {
        let name = tool["function"]["name"].as_str().or(tool["name"].as_str());
        name.unwrap_or_default().to_owned()
    };
    Some(tools.iter().map(name).collect())
}

/// Como [`acp::read`], mais o que só esta CLI anuncia: cada habilidade carregada aparece
/// entre os comandos com o caminho de onde veio.
fn read(message: &Value) -> Result<Piece, ProviderError> {
    let update = &message["params"]["update"];
    let commands = update["availableCommands"].as_array();
    if commands.is_some_and(|all| all.iter().any(|one| !one["_meta"]["path"].is_null())) {
        return Err(breach(IsolationBreach::UserContext));
    }
    acp::read(message)
}

impl GrokSession {
    fn offered_tools(&self) -> Option<Vec<String>> {
        offered_tools(&self.process.workspace().path("grok"), &self.id)
    }

    fn confirm_isolation(&self) -> Result<(), ProviderError> {
        match self.offered_tools() {
            Some(tools) if tools.is_empty() => Ok(()),
            Some(_) => Err(breach(IsolationBreach::Tools)),
            None => Err(breach(IsolationBreach::Unconfirmed)),
        }
    }

    async fn play(
        &mut self,
        turn: &Turn,
        sink: &mut TurnSink,
        pace: &mut Pace,
    ) -> Result<(StopReason, String), Interrupted> {
        let text = prompt_text(turn, self.dialogue.is_empty())?;
        let id = self.next_request;
        self.next_request += 1;
        let message = request(id, "session/prompt", &prompt(&self.id, &text, turn));
        pace.wait(self.process.send(&message)).await??;

        let mut confirmed = false;
        let mut answer = String::new();
        loop {
            let message = pace.wait(self.process.receive()).await??;
            if let Some(result) = answer_to(&message, id) {
                let reason = stop_reason(result?);
                if !confirmed {
                    self.confirm_isolation()?;
                }
                return Ok((reason, answer));
            }
            let piece = read(&message)?;
            if piece != Piece::Nothing && !confirmed {
                self.confirm_isolation()?;
                confirmed = true;
            }
            match piece {
                Piece::Text(text) => {
                    answer.push_str(&text);
                    sink.text(text).await?;
                    pace.progress();
                }
                Piece::Progress => pace.progress(),
                Piece::Nothing => {}
            }
        }
    }
}

impl Grok {
    pub(crate) fn new(settings: CliSettings) -> Self {
        Self {
            settings,
            learned: Mutex::default(),
            extra_config: String::new(),
        }
    }

    /// Guarda os nomes que faltavam na lista. `true` se vale a pena tentar de novo.
    fn learn(&self, session: &GrokSession) -> bool {
        let mut learned = lock(&self.learned);
        let before = learned.len();
        // Os nomes entram no perfil do agente, que é texto.
        let plain = |name: &String| {
            !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        };
        let offered = session.offered_tools().unwrap_or_default();
        learned.extend(offered.into_iter().filter(plain));
        learned.len() > before
    }

    /// Entra com a conta guardada. As outras formas abririam o navegador do usuário.
    async fn sign_in(process: &mut CliProcess, greeting: &Value) -> Result<(), ProviderError> {
        let offered = greeting["authMethods"].as_array();
        let method = QUIET_SIGN_INS
            .into_iter()
            .find(|id| offered.is_some_and(|all| all.iter().any(|method| method["id"] == *id)))
            .ok_or(ProviderError::Auth)?;
        let params = json!({"methodId": method, "_meta": {"headless": true}});
        process
            .send(&request(AUTHENTICATE, "authenticate", &params))
            .await?;
        reply(process, AUTHENTICATE).await?;
        Ok(())
    }
}

/// Espera a resposta de um pedido, passando por cima dos avisos.
async fn reply(process: &mut CliProcess, id: u64) -> Result<Value, ProviderError> {
    loop {
        let message = process.receive().await?;
        if let Some(result) = answer_to(&message, id) {
            return result.cloned();
        }
        read(&message)?;
    }
}

#[async_trait]
impl Driver for Grok {
    type Session = GrokSession;

    fn kind(&self) -> ProviderKind {
        ProviderKind::Grok
    }

    async fn connect(&self, system: &str) -> Result<GrokSession, ProviderError> {
        let workspace = Workspace::create()?;
        std::fs::create_dir(workspace.path("home")).map_err(|_| ProviderError::UNKNOWN)?;
        workspace.write(
            "grok/config.toml",
            &format!("{CONFIG}{}", self.extra_config),
        )?;
        let profile = profile(&lock(&self.learned));
        let profile = workspace.write("agente.md", &profile)?;
        let folder = workspace.work_dir();
        let args = arguments(
            self.settings.model.as_deref(),
            self.settings.effort,
            &profile,
        );
        let env = environment(&workspace);
        let env: Vec<_> = env.iter().map(|(n, v)| (n.as_str(), v.clone())).collect();
        let mut process = CliProcess::spawn(&self.settings, "grok", workspace, &args, &env)?;

        process
            .send(&request(INITIALIZE, "initialize", &hello()))
            .await?;
        let greeting = reply(&mut process, INITIALIZE).await?;
        Self::sign_in(&mut process, &greeting).await?;
        let params = json!({
            "cwd": folder,
            "mcpServers": [],
            "_meta": {"systemPromptOverride": system},
        });
        process
            .send(&request(NEW_SESSION, "session/new", &params))
            .await?;
        let opened = reply(&mut process, NEW_SESSION).await?;
        let id = opened["sessionId"].as_str().ok_or(ProviderError::UNKNOWN)?;
        let offer = acp::offer(&opened);
        Ok(GrokSession {
            process,
            id: id.to_owned(),
            next_request: NEW_SESSION + 1,
            system: system.to_owned(),
            dialogue: Dialogue::default(),
            offer,
        })
    }

    fn fits(&self, session: &GrokSession, system: &str, turn: Option<&Turn>) -> bool {
        let known = &session.dialogue;
        session.process.is_alive()
            && session.system == system
            && (known.is_empty() || turn.is_none_or(|turn| known.continues_into(turn)))
    }

    /// Sem conta, a sessão não teria aberto; se ela ainda é aceita, só um turno diz.
    async fn probe(&self, _session: &mut GrokSession) -> Result<(), ProviderError> {
        Ok(())
    }

    async fn offer(&self, session: &mut GrokSession) -> Result<Offer, ProviderError> {
        Ok(session.offer.clone())
    }

    async fn run(
        &self,
        session: &mut GrokSession,
        turn: &Turn,
        sink: &mut TurnSink,
        pace: &mut Pace,
    ) -> Result<StopReason, ProviderError> {
        let mut played = session.play(turn, sink, pace).await;
        let unknown_tools = matches!(
            played,
            Err(Interrupted::Failed(ProviderError::Isolation(
                IsolationBreach::Tools
            )))
        );
        // Uma versão nova trouxe ferramentas novas. Nenhuma palavra foi entregue ainda, então
        // dá para recomeçar uma vez sem elas.
        if unknown_tools && self.learn(session) {
            session.process.kill();
            played = match pace.wait(self.connect(&turn.system)).await {
                Ok(connected) => {
                    *session = connected?;
                    session.play(turn, sink, pace).await
                }
                Err(interrupted) => Err(interrupted),
            };
        }
        match played {
            Ok((reason, answer)) => {
                session.dialogue.record(turn, answer);
                Ok(reason)
            }
            // A conversa interrompida não serve mais: o processo morre já, e com ele o
            // consumo da cota.
            Err(Interrupted::Cancelled) => {
                session.process.kill();
                Err(ProviderError::Disconnected)
            }
            Err(Interrupted::Failed(error)) => Err(error),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_anotacao_da_cli_diz_as_ferramentas() {
        let home = tempfile::tempdir().unwrap();
        let folder = home.path().join("sessions/pasta/abc-1");
        std::fs::create_dir_all(&folder).unwrap();
        assert_eq!(offered_tools(home.path(), "abc-1"), None);
        let note = folder.join("tool_definitions.json");
        for (text, expected) in [
            ("[]", Some(vec![])),
            (
                r#"[{"function":{"name":"a"}},{"name":"b"},{}]"#,
                Some(vec!["a".to_owned(), "b".to_owned(), String::new()]),
            ),
            (r#"{"tools":[]}"#, None),
            ("", None),
        ] {
            std::fs::write(&note, text).unwrap();
            assert_eq!(offered_tools(home.path(), "abc-1"), expected, "{text}");
        }
        std::fs::write(&note, "[]").unwrap();
        for id in ["", "../pasta/abc-1", "..", "abc-1/"] {
            assert_eq!(offered_tools(home.path(), id), None, "{id}");
        }
    }

    #[test]
    fn habilidade_do_usuario_e_recusada() {
        let announce = |commands: Value| {
            json!({"method": "session/update", "params": {"update":
                {"sessionUpdate": "available_commands_update", "availableCommands": commands}}})
        };
        let own = json!({"name": "compact"});
        assert_eq!(read(&announce(json!([own]))), Ok(Piece::Nothing));
        let skill = json!({"name": "x", "_meta": {"scope": "user", "path": "C:/x/SKILL.md"}});
        assert_eq!(
            read(&announce(json!([own, skill]))),
            Err(breach(IsolationBreach::UserContext))
        );
    }

    #[test]
    fn a_conta_vem_de_onde_o_usuario_escolheu() {
        let file = |set: &[(&str, &str)]| {
            account_file(|name| {
                let found = set.iter().find(|(known, _)| *known == name);
                found.map(|(_, value)| OsString::from(value))
            })
        };
        assert_eq!(file(&[]), None);
        assert_eq!(
            file(&[("USERPROFILE", "u")]),
            Some(Path::new("u").join(".grok").join("auth.json"))
        );
        assert_eq!(
            file(&[("USERPROFILE", "u"), ("GROK_HOME", "g")]),
            Some(Path::new("g").join("auth.json"))
        );
        assert_eq!(
            file(&[("GROK_HOME", "g"), ("GROK_AUTH_PATH", "a.json")]),
            Some("a.json".into())
        );
    }
}
