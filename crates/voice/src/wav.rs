//! Lê um WAV, para testar a voz sem microfone.

use std::path::Path;

use crate::{SAMPLE_RATE, VoiceError};

/// PCM de 16 bits, mono, a 16 kHz: o formato em que as frases de teste são gravadas.
pub fn read_wav(path: &Path) -> Result<Vec<f32>, VoiceError> {
    let bytes = std::fs::read(path).map_err(|e| VoiceError::Audio(e.to_string()))?;
    parse(&bytes).map_err(|why| VoiceError::Audio(why.to_owned()))
}

fn parse(bytes: &[u8]) -> Result<Vec<f32>, &'static str> {
    let short = |at: usize| Some(u16::from_le_bytes(bytes.get(at..at + 2)?.try_into().ok()?));
    let long = |at: usize| Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?));
    if bytes.get(..4) != Some(b"RIFF") || bytes.get(8..12) != Some(b"WAVE") {
        return Err("não é um arquivo WAV");
    }
    let (mut at, mut accepted) = (12, false);
    while let (Some(name), Some(size)) = (bytes.get(at..at + 4), long(at + 4)) {
        let body = at + 8;
        let end = body.saturating_add(size as usize).min(bytes.len());
        match name {
            b"fmt " => {
                accepted = short(body) == Some(1)
                    && short(body + 2) == Some(1)
                    && long(body + 4) == Some(SAMPLE_RATE)
                    && short(body + 14) == Some(16);
            }
            b"data" if accepted => {
                let (pairs, _) = bytes[body..end].as_chunks::<2>();
                let sample = |pair: &[u8; 2]| f32::from(i16::from_le_bytes(*pair)) / 32_768.0;
                return Ok(pairs.iter().map(sample).collect());
            }
            b"data" => break,
            _ => {}
        }
        // Os blocos são alinhados em dois bytes.
        at = end + (size as usize & 1);
    }
    Err("use WAV de 16 bits, mono, a 16 kHz")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wav(rate: u32, samples: &[i16]) -> Vec<u8> {
        let data: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
        let mut out = b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0".to_vec();
        out.extend(rate.to_le_bytes());
        out.extend((rate * 2).to_le_bytes());
        out.extend([2, 0, 16, 0]);
        out.extend(b"LIST\x03\0\0\0abc\0");
        out.extend(b"data");
        out.extend((data.len() as u32).to_le_bytes());
        out.extend(data);
        out
    }

    #[test]
    fn le_as_amostras_e_pula_blocos_que_nao_conhece() {
        let read = parse(&wav(16_000, &[0, 16_384, -32_768])).unwrap();
        assert_eq!(read, [0.0, 0.5, -1.0]);
    }

    #[test]
    fn recusa_outros_formatos_sem_quebrar() {
        assert!(parse(&wav(44_100, &[1, 2])).is_err());
        assert!(parse(b"RIFF").is_err());
        let whole = wav(16_000, &[1, 2, 3]);
        for cut in 0..whole.len() {
            let _ = parse(&whole[..cut]);
        }
    }
}
