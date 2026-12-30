//! Os dois modelos: um diz quando há fala, o outro diz o que foi falado.

use std::fmt;
use std::path::PathBuf;

use sherpa_onnx::{
    OfflineRecognizer, OfflineRecognizerConfig, SileroVadModelConfig, VadModelConfig,
    VoiceActivityDetector,
};

use crate::listen::Transcriber;
use crate::models::{DETECTOR, ModelStore};
use crate::{SAMPLE_RATE, VoiceError, WINDOW};

/// Mais que isto mal acelera e deixa o resto do computador lento.
const MAX_THREADS: usize = 4;

fn text(path: PathBuf) -> Option<String> {
    Some(path.to_string_lossy().into_owned())
}

/// Reconhece português, inglês e outras línguas europeias, sem precisar escolher.
pub struct Recognizer(OfflineRecognizer);

impl fmt::Debug for Recognizer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Recognizer")
    }
}

impl Recognizer {
    /// Confere os arquivos e carrega o modelo. Leva alguns segundos e ocupa cerca de
    /// 700 MB até ser descartado.
    pub fn load(store: &ModelStore) -> Result<Self, VoiceError> {
        let mut config = OfflineRecognizerConfig::default();
        let model = &mut config.model_config;
        model.transducer.encoder = text(store.verified("encoder.int8.onnx")?);
        model.transducer.decoder = text(store.verified("decoder.int8.onnx")?);
        model.transducer.joiner = text(store.verified("joiner.int8.onnx")?);
        model.tokens = text(store.verified("tokens.txt")?);
        // Estes dois são lidos pela biblioteca, ao lado do codificador.
        store.verified("encoder.int8.weights")?;
        store.verified("ort.config")?;
        model.model_type = Some("nemo_transducer".into());
        let cores = std::thread::available_parallelism().map_or(2, |n| n.get() / 2);
        model.num_threads = cores.clamp(1, MAX_THREADS) as i32;
        OfflineRecognizer::create(&config)
            .map(Self)
            .ok_or(VoiceError::Recognizer)
    }
}

impl Transcriber for Recognizer {
    fn transcribe(&self, samples: &[f32]) -> String {
        let stream = self.0.create_stream();
        stream.accept_waveform(SAMPLE_RATE as i32, samples);
        self.0.decode(&stream);
        let result = stream.get_result();
        result.map_or_else(String::new, |r| r.text.trim().to_owned())
    }
}

/// Diz se há alguém falando.
pub struct Detector(VoiceActivityDetector);

impl fmt::Debug for Detector {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Detector")
    }
}

impl Detector {
    pub fn load(store: &ModelStore) -> Result<Self, VoiceError> {
        let config = VadModelConfig {
            silero_vad: SileroVadModelConfig {
                model: text(store.verified(DETECTOR)?),
                threshold: 0.5,
                // Quem decide onde a fala começa e termina é a máquina de turnos.
                min_silence_duration: 0.1,
                min_speech_duration: 0.03,
                window_size: WINDOW as i32,
                max_speech_duration: 120.0,
            },
            sample_rate: SAMPLE_RATE as i32,
            num_threads: 1,
            ..VadModelConfig::default()
        };
        VoiceActivityDetector::create(&config, 70.0)
            .map(Self)
            .ok_or(VoiceError::Recognizer)
    }

    /// `window` tem [`WINDOW`] amostras.
    pub fn is_speech(&mut self, window: &[f32]) -> bool {
        self.0.accept_waveform(window);
        // Os trechos que ele separa não são usados.
        self.0.clear();
        self.0.detected()
    }
}
