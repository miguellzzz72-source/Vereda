//! Testes da voz: um arquivo gravado ou o microfone. Nada é gravado nem enviado.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

use clap::Args;
use vereda_voice::{
    Commands, Detector, Ending, Heard, Listening, Microphone, ModelStore, Recognizer, Transcriber,
    VoiceError, listen, read_wav,
};

#[derive(Debug, Args)]
pub struct ModelArgs {
    /// Pasta dos modelos de voz. Sem isto, usa a pasta de dados do app.
    #[arg(long)]
    models: Option<PathBuf>,
    /// Instala os modelos a partir de pacotes já baixados nesta pasta.
    #[arg(long)]
    install_from: Option<PathBuf>,
}

#[derive(Debug, Args)]
pub struct SttArgs {
    /// Um ou mais arquivos WAV.
    #[arg(required = true)]
    files: Vec<PathBuf>,
    #[command(flatten)]
    model: ModelArgs,
}

#[derive(Debug, Args)]
pub struct MicArgs {
    /// O nome do microfone, como aparece em `--list`.
    #[arg(long)]
    microphone: Option<String>,
    /// Só mostra os microfones.
    #[arg(long)]
    list: bool,
    #[command(flatten)]
    model: ModelArgs,
}

fn store(args: &ModelArgs) -> Result<ModelStore, String> {
    let folder = match &args.models {
        Some(folder) => folder.clone(),
        None => ModelStore::default_folder().ok_or("não achei a pasta de dados do app")?,
    };
    let store = ModelStore::new(&folder).map_err(|e| e.to_string())?;
    if let Some(packages) = &args.install_from {
        println!("instalando em {}", store.folder().display());
        let installed = store.install_from(packages, &AtomicBool::new(false));
        installed.map_err(|e| e.to_string())?;
    }
    Ok(store)
}

fn commands() -> Result<Commands, String> {
    Commands::builtin(&["pt-BR", "en-US"]).map_err(|e| e.to_string())
}

pub fn stt(args: &SttArgs) -> Result<bool, String> {
    let store = store(&args.model)?;
    let commands = commands()?;
    let started = Instant::now();
    let recognizer = Recognizer::load(&store).map_err(|e| e.to_string())?;
    println!("modelo pronto em {:.1} s", started.elapsed().as_secs_f32());
    let mut understood = true;
    for file in &args.files {
        let samples = read_wav(file).map_err(|e| format!("{}: {e}", file.display()))?;
        let started = Instant::now();
        let text = recognizer.transcribe(&samples);
        let took = started.elapsed().as_secs_f32();
        let command = commands.find(&text);
        let command = command.map_or_else(String::new, |c| format!("  → {c:?}"));
        println!("{} ({took:.2} s): {text}{command}", file.display());
        understood &= !text.is_empty();
    }
    Ok(understood)
}

pub fn mic(args: &MicArgs) -> Result<bool, String> {
    if args.list {
        for name in Microphone::names() {
            println!("{name}");
        }
        return Ok(true);
    }
    let fail = |e: VoiceError| e.to_string();
    let store = store(&args.model)?;
    let commands = commands()?;
    let mut detector = Detector::load(&store).map_err(fail)?;
    let mut microphone = Microphone::open(args.microphone.as_deref()).map_err(fail)?;
    println!("ouvindo…");
    let mut loudest = 0.0_f32;
    let ending = listen(
        Listening {
            audio: &mut microphone,
            is_speech: &mut |window| detector.is_speech(window),
            transcriber: Box::new(move || {
                let recognizer = Recognizer::load(&store)?;
                Ok(Arc::new(recognizer) as Arc<dyn Transcriber>)
            }),
            is_complete: &|text| commands.find(text).is_some(),
            cancel: &AtomicBool::new(false),
        },
        &mut |heard| match heard {
            Heard::Level(level) => loudest = loudest.max(level),
            Heard::Speaking => println!("(alguém começou a falar)"),
            Heard::Partial(text) => println!("… {text}"),
            Heard::Finished => println!("(terminou)"),
        },
    );
    println!("volume mais alto: {:.0}%", loudest * 100.0);
    match ending.map_err(fail)? {
        Ending::Said(text) => {
            let command = commands.find(&text);
            println!("entendi: {text}");
            if let Some(command) = command {
                println!("comando local: {command:?}");
            }
            Ok(true)
        }
        Ending::Nothing => Err("não ouvi nenhuma fala".into()),
        Ending::Mute => Err("não chega som nenhum desse microfone".into()),
        Ending::Cancelled => Ok(false),
    }
}
