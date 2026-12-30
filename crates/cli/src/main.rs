//! Linha de comando do Vereda: só monta as peças e entrega o pedido.

mod arena;
mod desktop;
mod job;
mod mcp;
mod net;
mod run;
mod snap;
mod terminal;
mod voice;

use std::process::ExitCode;

use clap::{Parser, Subcommand};

#[derive(Debug, Parser)]
#[command(name = "vereda", about = "Agente que opera o computador por você")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Cumpre um pedido escrito.
    Run(run::RunArgs),
    /// Mostra a árvore de interface da janela da frente.
    UiaDump {
        /// Lê só a janela deste programa.
        #[arg(long)]
        only_app: Option<String>,
    },
    /// Confere quais CLIs logadas estão prontas, sem gastar cota do modelo.
    Providers {
        /// Lista todas as CLIs conhecidas que estão instaladas, usáveis ou não, sem rodá-las.
        #[arg(long)]
        discover: bool,
    },
    /// Atende outro agente por MCP: ele pede, e as confirmações aparecem para você.
    Mcp(mcp::McpArgs),
    /// Conduz o Claude Code num trabalho longo, até ficar provado.
    #[command(subcommand)]
    Job(job::JobCommand),
    /// Vê se dá para chegar aos serviços usados, sem mandar conta nem chave.
    NetCheck,
    /// Fotografa a interface em PNG, sem abrir o app.
    Snap(snap::SnapArgs),
    /// Repete tarefas gravadas e cobra acerto e tempo, sem modelo e sem tela.
    Arena(arena::ArenaArgs),
    /// Transcreve um WAV (16 bits, mono, 16 kHz) com o modelo local.
    TestStt(voice::SttArgs),
    /// Ouve uma frase no microfone e mostra o que entendeu.
    TestMic(voice::MicArgs),
}

#[tokio::main]
async fn main() -> ExitCode {
    let result = match Cli::parse().command {
        Command::Run(args) => run::run(args).await,
        Command::UiaDump { only_app } => run::uia_dump(only_app.as_deref()),
        Command::Providers { discover: true } => Ok(run::discover()),
        Command::Providers { discover: false } => run::providers().await,
        Command::Mcp(args) => mcp::serve(args).await,
        Command::Job(command) => job::handle(command).await,
        Command::NetCheck => net::check().await,
        Command::Snap(args) => snap::run(args).await,
        Command::Arena(args) => arena::run(args).await,
        Command::TestStt(args) => voice::stt(&args),
        Command::TestMic(args) => voice::mic(&args),
    };
    match result {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(message) => {
            eprintln!("erro: {message}");
            ExitCode::FAILURE
        }
    }
}
