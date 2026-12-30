//! Linha de comando do Vereda: só monta as peças e entrega o pedido.

mod arena;
mod desktop;
mod run;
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
    Providers,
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
        Command::Providers => run::providers().await,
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
