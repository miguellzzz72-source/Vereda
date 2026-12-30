//! Ouve a pessoa e devolve o que ela disse, em texto.
//!
//! O áudio só existe na memória, enquanto se ouve, e nunca sai desta máquina. O que sai
//! é o texto reconhecido, quando vira um pedido ao provedor.
//!
//! O caminho: [`Microphone`] capta, [`listen`] separa a fala do silêncio e
//! [`Recognizer`] a transcreve. [`Commands`] atende os comandos curtos sem o modelo, e
//! [`match_labels`] acerta os nomes que estão na tela.

mod commands;
mod error;
mod labels;
mod listen;
mod microphone;
mod models;
mod recognizer;
mod turn;
mod wav;

pub use commands::{Command, Commands};
pub use error::VoiceError;
pub use labels::match_labels;
pub use listen::{Audio, Ending, Heard, Listening, Recording, Transcriber, listen};
pub use microphone::Microphone;
pub use models::ModelStore;
pub use recognizer::{Detector, Recognizer};
pub use vereda_download::{DownloadError, Progress};
pub use wav::read_wav;

/// Amostras por segundo que os modelos esperam.
pub const SAMPLE_RATE: u32 = 16_000;
/// Quantas amostras o detector de fala examina por vez: 32 ms.
pub const WINDOW: usize = 512;
