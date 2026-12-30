//! Capta o microfone em mono, a 16 kHz.

use std::fmt;
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, sync_channel};
use std::time::Duration;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{
    Device, ErrorKind, FromSample, SampleFormat, SizedSample, Stream, StreamConfig,
    SupportedStreamConfig,
};
use sherpa_onnx::LinearResampler;

use crate::listen::Audio;
use crate::{SAMPLE_RATE, VoiceError};

/// Blocos à espera de quem lê: vários segundos de folga.
const QUEUE: usize = 1_000;

type Block = Result<Vec<f32>, VoiceError>;

/// O microfone aberto. Fecha ao ser descartado.
pub struct Microphone {
    blocks: Receiver<Block>,
    resampler: Option<LinearResampler>,
    _stream: Stream,
}

impl fmt::Debug for Microphone {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Microphone")
    }
}

fn failed(error: cpal::Error) -> VoiceError {
    match error.kind() {
        ErrorKind::DeviceNotAvailable | ErrorKind::HostUnavailable => VoiceError::NoMicrophone,
        _ => VoiceError::Microphone(error.to_string()),
    }
}

fn name(device: &Device) -> Option<String> {
    Some(device.description().ok()?.name().to_owned())
}

impl Microphone {
    /// Os microfones que o sistema oferece.
    pub fn names() -> Vec<String> {
        let devices = cpal::default_host().input_devices();
        let mut names: Vec<String> = devices
            .map(|all| all.filter_map(|d| name(&d)).collect())
            .unwrap_or_default();
        names.sort();
        names.dedup();
        names
    }

    /// `chosen` é um nome de [`Self::names`]; sem ele, vale o padrão do sistema.
    pub fn open(chosen: Option<&str>) -> Result<Self, VoiceError> {
        let host = cpal::default_host();
        let device = match chosen {
            // Sem trocar por outro em silêncio: a pessoa escolheu qual a ouve.
            Some(chosen) => host
                .input_devices()
                .map_err(failed)?
                .find(|d| name(d).as_deref() == Some(chosen)),
            None => host.default_input_device(),
        };
        let device = device.ok_or(VoiceError::NoMicrophone)?;
        let supported = device.default_input_config().map_err(failed)?;
        Self::on(&device, supported)
    }

    fn on(device: &Device, supported: SupportedStreamConfig) -> Result<Self, VoiceError> {
        let format = supported.sample_format();
        let config: StreamConfig = supported.into();
        let (send, blocks) = sync_channel(QUEUE);
        let stream = match format {
            SampleFormat::F32 => record::<f32>(device, &config, send),
            SampleFormat::I16 => record::<i16>(device, &config, send),
            SampleFormat::I32 => record::<i32>(device, &config, send),
            SampleFormat::I24 => record::<cpal::I24>(device, &config, send),
            SampleFormat::U8 => record::<u8>(device, &config, send),
            other => return Err(VoiceError::Microphone(format!("formato {other}"))),
        }?;
        let resampler = if config.sample_rate == SAMPLE_RATE {
            None
        } else {
            let made = LinearResampler::create(config.sample_rate as i32, SAMPLE_RATE as i32);
            Some(made.ok_or_else(|| {
                VoiceError::Microphone(format!("taxa de {} Hz", config.sample_rate))
            })?)
        };
        stream.play().map_err(failed)?;
        Ok(Self {
            blocks,
            resampler,
            _stream: stream,
        })
    }
}

fn record<T>(
    device: &Device,
    config: &StreamConfig,
    send: SyncSender<Block>,
) -> Result<Stream, VoiceError>
where
    T: SizedSample,
    f32: FromSample<T>,
{
    let channels = usize::from(config.channels.max(1));
    let problems = send.clone();
    let stream = device.build_input_stream(
        *config,
        move |data: &[T], _: &cpal::InputCallbackInfo| {
            // A thread do áudio não pode esperar: se a fila encheu, ninguém está ouvindo.
            let _ = send.try_send(Ok(mono(data, channels)));
        },
        move |error: cpal::Error| {
            let harmless = matches!(
                error.kind(),
                ErrorKind::DeviceChanged | ErrorKind::Xrun | ErrorKind::RealtimeDenied
            );
            if !harmless {
                let _ = problems.try_send(Err(failed(error)));
            }
        },
        None,
    );
    stream.map_err(failed)
}

/// A média dos canais.
fn mono<T>(data: &[T], channels: usize) -> Vec<f32>
where
    T: SizedSample,
    f32: FromSample<T>,
{
    data.chunks_exact(channels)
        .map(|frame| {
            let sum: f32 = frame.iter().map(|s| f32::from_sample_(*s)).sum();
            sum / channels as f32
        })
        .collect()
}

impl Audio for Microphone {
    fn read(&mut self, wait: Duration) -> Result<Option<Vec<f32>>, VoiceError> {
        let block = match self.blocks.recv_timeout(wait) {
            Ok(block) => block?,
            Err(RecvTimeoutError::Timeout) => return Ok(None),
            Err(RecvTimeoutError::Disconnected) => return Err(VoiceError::NoMicrophone),
        };
        Ok(Some(match &self.resampler {
            Some(resampler) => resampler.resample(&block, false),
            None => block,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn junta_os_canais_e_converte_o_formato() {
        assert_eq!(mono(&[1.0_f32, 0.0, 0.5, 0.5], 2), [0.5, 0.5]);
        assert_eq!(mono(&[i16::MIN, 0], 1), [-1.0, 0.0]);
    }

    /// Toca uma frase numa saída que ninguém ouve e a capta de volta: o mesmo caminho de
    /// um microfone, com o formato e a taxa de um aparelho de verdade.
    ///
    /// `VEREDA_VOZ` aponta para a pasta com `modelos` e `frases`, e `VEREDA_SAIDA` diz
    /// parte do nome da saída.
    #[test]
    #[ignore = "precisa do modelo e de uma saída de áudio"]
    fn capta_de_um_aparelho_de_verdade_e_entende() {
        use std::sync::Arc;
        use std::sync::atomic::AtomicBool;

        use crate::{Detector, Ending, Listening, ModelStore, Recognizer, listen, read_wav};

        let base = std::path::PathBuf::from(std::env::var("VEREDA_VOZ").unwrap());
        let wanted = std::env::var("VEREDA_SAIDA").unwrap();
        let device = cpal::default_host()
            .output_devices()
            .unwrap()
            .find(|d| name(d).is_some_and(|n| n.contains(&wanted)))
            .unwrap();
        let config = device.default_output_config().unwrap();
        println!("saída: {:?}, {config:?}", name(&device));
        let speech = read_wav(&base.join("frases/01.wav")).unwrap();
        let (rate, channels) = (config.sample_rate() as f32, usize::from(config.channels()));
        let step = SAMPLE_RATE as f32 / rate;
        // Meio segundo de silêncio antes de falar.
        let mut at = -0.5 * SAMPLE_RATE as f32;
        let player = device
            .build_output_stream(
                config.into(),
                move |out: &mut [f32], _: &cpal::OutputCallbackInfo| {
                    for frame in out.chunks_exact_mut(channels) {
                        let sample = speech.get(at.max(0.0) as usize).filter(|_| at >= 0.0);
                        frame.fill(sample.copied().unwrap_or(3e-4));
                        at += step;
                    }
                },
                |error| panic!("{error}"),
                None,
            )
            .unwrap();
        let mut microphone = Microphone::on(&device, config).unwrap();
        player.play().unwrap();
        let store = ModelStore::new(&base.join("modelos")).unwrap();
        let mut detector = Detector::load(&store).unwrap();
        let ending = listen(
            Listening {
                audio: &mut microphone,
                is_speech: &mut |w| detector.is_speech(w),
                transcriber: Box::new(move || Ok(Arc::new(Recognizer::load(&store)?))),
                is_complete: &|_| false,
                cancel: &AtomicBool::new(false),
            },
            &mut |heard| {
                if !matches!(heard, crate::Heard::Level(_)) {
                    println!("{heard:?}");
                }
            },
        );
        let Ok(Ending::Said(text)) = ending else {
            panic!("{ending:?}");
        };
        assert_eq!(
            text,
            "Abre o bloco de notas e escreve uma lista de compras."
        );
    }
}
