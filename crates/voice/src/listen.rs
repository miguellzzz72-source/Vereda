//! Uma escuta: do microfone aberto até a frase pronta.
//!
//! O laço só examina o som. Quem transcreve é outra thread, para que o reconhecedor
//! possa carregar enquanto a pessoa já fala, sem perder nada.

use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::time::{Duration, Instant};

use crate::turn::{Step, Turn};
use crate::{VoiceError, WINDOW};

const TICK: Duration = Duration::from_millis(40);
/// Um microfone vivo entrega som sempre, mesmo em silêncio.
const DEAD_AFTER: Duration = Duration::from_secs(4);
/// Abaixo disto não é silêncio de uma sala: é um microfone mudo.
const MUTE: f32 = 1e-4;

/// De onde vem o som: mono, a 16 kHz.
pub trait Audio {
    /// Espera até `wait`. `None` quando nada chegou.
    fn read(&mut self, wait: Duration) -> Result<Option<Vec<f32>>, VoiceError>;
}

pub trait Transcriber: Send + Sync {
    fn transcribe(&self, samples: &[f32]) -> String;
}

/// O que acontece durante a escuta.
#[derive(Debug, Clone, PartialEq)]
pub enum Heard {
    /// O volume agora, de 0 a 1.
    Level(f32),
    /// Alguém começou a falar.
    Speaking,
    /// O que se entendeu até aqui. Ainda pode mudar.
    Partial(String),
    /// A pessoa terminou. O texto final ainda está sendo escrito.
    Finished,
}

/// Como a escuta terminou.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ending {
    Said(String),
    Nothing,
    /// Não chegou som nenhum: microfone desligado ou no mudo.
    Mute,
    Cancelled,
}

/// Uma gravação no lugar do microfone, no ritmo em que foi falada. Depois dela, silêncio.
#[derive(Debug)]
pub struct Recording {
    samples: Vec<f32>,
    given: usize,
    started: Instant,
}

impl Recording {
    pub fn new(samples: Vec<f32>) -> Self {
        Self {
            samples,
            given: 0,
            started: Instant::now(),
        }
    }
}

impl Audio for Recording {
    fn read(&mut self, wait: Duration) -> Result<Option<Vec<f32>>, VoiceError> {
        std::thread::sleep(wait);
        let due = self.started.elapsed().as_millis() as usize * crate::SAMPLE_RATE as usize / 1_000;
        let range = self.given..due;
        self.given = due;
        // O sopro de uma sala, para não parecer um microfone mudo.
        Ok(Some(
            range
                .map(|at| self.samples.get(at).copied().unwrap_or(2e-4))
                .collect(),
        ))
    }
}

type Loader = Box<dyn FnOnce() -> Result<Arc<dyn Transcriber>, VoiceError> + Send>;

/// O que a escuta precisa.
pub struct Listening<'a> {
    pub audio: &'a mut dyn Audio,
    /// Recebe [`WINDOW`] amostras e diz se há fala.
    pub is_speech: &'a mut dyn FnMut(&[f32]) -> bool,
    /// Roda em outra thread, e pode demorar.
    pub transcriber: Loader,
    /// Frases que já dispensam esperar o fim da pausa, como "pare".
    pub is_complete: &'a dyn Fn(&str) -> bool,
    pub cancel: &'a AtomicBool,
}

impl fmt::Debug for Listening<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Listening").finish_non_exhaustive()
    }
}

type Answer = Result<(u64, String), VoiceError>;

/// A thread que transcreve, um trecho por vez.
struct Scribe {
    jobs: Sender<(u64, Vec<f32>)>,
    answers: Receiver<Answer>,
    sent: u64,
    answered: u64,
}

impl Scribe {
    /// Não é esperada no fim: se a pessoa desistir, o modelo termina de carregar sozinho
    /// e fica pronto para a próxima vez.
    fn start(load: Loader) -> Self {
        let (jobs, inbox) = channel::<(u64, Vec<f32>)>();
        let (answer, answers) = channel::<Answer>();
        std::thread::spawn(move || {
            let transcriber = match load() {
                Ok(transcriber) => transcriber,
                Err(error) => {
                    let _ = answer.send(Err(error));
                    return;
                }
            };
            for (id, samples) in inbox {
                if answer
                    .send(Ok((id, transcriber.transcribe(&samples))))
                    .is_err()
                {
                    return;
                }
            }
        });
        Self {
            jobs,
            answers,
            sent: 0,
            answered: 0,
        }
    }

    fn send(&mut self, samples: &[f32]) -> u64 {
        self.sent += 1;
        // Se a thread morreu, `answer` conta.
        let _ = self.jobs.send((self.sent, samples.to_vec()));
        self.sent
    }

    fn is_idle(&self) -> bool {
        self.sent == self.answered
    }

    fn answer(&mut self) -> Result<Option<(u64, String)>, VoiceError> {
        match self.answers.try_recv() {
            Ok(answer) => {
                let (id, text) = answer?;
                self.answered = id;
                Ok(Some((id, text)))
            }
            Err(TryRecvError::Empty) => Ok(None),
            Err(TryRecvError::Disconnected) => Err(VoiceError::Recognizer),
        }
    }
}

/// Ouve uma fala inteira. Bloqueia até ela terminar.
pub fn listen(parts: Listening<'_>, heard: &mut dyn FnMut(Heard)) -> Result<Ending, VoiceError> {
    let Listening {
        audio,
        is_speech,
        transcriber,
        is_complete,
        cancel,
    } = parts;
    let mut scribe = Scribe::start(transcriber);
    let mut turn = Turn::default();
    let mut waiting: Vec<f32> = Vec::new();
    let mut quiet = Duration::ZERO;
    let mut peak = 0.0_f32;
    // A transcrição pedida na última pausa. Vale como final se ninguém falar mais.
    let mut at_pause: Option<u64> = None;
    let mut understood: Option<String> = None;
    let mut finished = false;
    loop {
        if cancel.load(Ordering::SeqCst) {
            return Ok(Ending::Cancelled);
        }
        while let Some((id, text)) = scribe.answer()? {
            if at_pause == Some(id) {
                finished |= is_complete(&text);
                understood = Some(text.clone());
            }
            if !text.is_empty() {
                heard(Heard::Partial(text));
            }
        }
        if finished {
            // Pode ter ficado pronta antes de a pausa acabar.
            if let Some(text) = understood {
                return Ok(if text.is_empty() {
                    Ending::Nothing
                } else {
                    Ending::Said(text)
                });
            }
            std::thread::sleep(TICK / 4);
            continue;
        }
        match audio.read(TICK)? {
            Some(block) => {
                quiet = Duration::ZERO;
                waiting.extend(block);
            }
            None => quiet += TICK,
        }
        if quiet >= DEAD_AFTER {
            return Ok(Ending::Mute);
        }
        let (windows, rest) = waiting.as_chunks::<WINDOW>();
        let whole = waiting.len() - rest.len();
        for window in windows {
            let level = loudness(window);
            peak = peak.max(level);
            heard(Heard::Level(scale(level)));
            let step = turn.push(window, is_speech(window));
            if turn.speaking() && turn.silent() == 0 {
                at_pause = None;
                understood = None;
            }
            match step {
                Step::Nothing => {}
                Step::Started => heard(Heard::Speaking),
                Step::Preview if scribe.is_idle() => {
                    scribe.send(turn.samples());
                }
                Step::Preview => {}
                Step::Paused => at_pause = Some(scribe.send(turn.samples())),
                Step::Finished => {
                    at_pause.get_or_insert_with(|| scribe.send(turn.samples()));
                    finished = true;
                    heard(Heard::Finished);
                    break;
                }
                Step::Silence => {
                    return Ok(if peak < MUTE {
                        Ending::Mute
                    } else {
                        Ending::Nothing
                    });
                }
            }
        }
        waiting.drain(..whole);
    }
}

/// O valor eficaz da janela.
fn loudness(window: &[f32]) -> f32 {
    (window.iter().map(|s| s * s).sum::<f32>() / window.len() as f32).sqrt()
}

/// De −55 dB a −15 dB, a faixa de uma voz perto do microfone.
fn scale(level: f32) -> f32 {
    let decibels = 20.0 * level.max(1e-6).log10();
    ((decibels + 55.0) / 40.0).clamp(0.0, 1.0)
}

#[cfg(test)]
#[path = "listen_tests.rs"]
mod tests;
