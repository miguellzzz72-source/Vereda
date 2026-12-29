//! Leitor incremental de `text/event-stream`, com tamanho limitado.

use crate::error::ProviderError;

/// Junta os bytes que chegam e devolve o campo `data` de cada evento completo. O nome do
/// evento é ignorado: todos os provedores repetem o tipo dentro do JSON.
#[derive(Debug)]
pub(crate) struct SseDecoder {
    line: Vec<u8>,
    data: Vec<u8>,
    has_data: bool,
    skip_line_feed: bool,
    max_bytes: usize,
}

impl SseDecoder {
    pub(crate) fn new(max_bytes: usize) -> Self {
        Self {
            line: Vec::new(),
            data: Vec::new(),
            has_data: false,
            skip_line_feed: false,
            max_bytes,
        }
    }

    pub(crate) fn push(&mut self, chunk: &[u8]) -> Result<Vec<String>, ProviderError> {
        let mut events = Vec::new();
        for &byte in chunk {
            // `\r\n` conta como uma quebra só, mesmo dividido entre dois pedaços.
            if std::mem::take(&mut self.skip_line_feed) && byte == b'\n' {
                continue;
            }
            match byte {
                b'\n' | b'\r' => {
                    self.skip_line_feed = byte == b'\r';
                    events.extend(self.end_line()?);
                }
                _ if self.line.len() + self.data.len() >= self.max_bytes => {
                    return Err(ProviderError::TooLarge);
                }
                _ => self.line.push(byte),
            }
        }
        Ok(events)
    }

    /// Fecha a linha atual. Uma linha vazia encerra o evento.
    fn end_line(&mut self) -> Result<Option<String>, ProviderError> {
        let line = std::mem::take(&mut self.line);
        if line.is_empty() {
            let data = std::mem::take(&mut self.data);
            if !std::mem::take(&mut self.has_data) {
                return Ok(None);
            }
            return String::from_utf8(data)
                .map(Some)
                .map_err(|_| ProviderError::UNKNOWN);
        }
        let value = match line.strip_prefix(b"data") {
            Some([]) => &[][..],
            Some([b':', rest @ ..]) => rest.strip_prefix(b" ").unwrap_or(rest),
            _ => return Ok(None),
        };
        if self.has_data {
            self.data.push(b'\n');
        }
        self.has_data = true;
        self.data.extend_from_slice(value);
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decode(chunks: &[&[u8]]) -> Vec<String> {
        let mut decoder = SseDecoder::new(1024);
        chunks
            .iter()
            .flat_map(|chunk| decoder.push(chunk).unwrap())
            .collect()
    }

    #[test]
    fn junta_eventos_partidos_em_qualquer_ponto() {
        let text = "event: a\ndata: {\"x\":\"é\"}\n\n: ping\n\ndata:dois\r\ndata: tres\r\n\r\n";
        let whole = decode(&[text.as_bytes()]);
        assert_eq!(whole, ["{\"x\":\"é\"}", "dois\ntres"]);
        for cut in 0..text.len() {
            let (a, b) = text.as_bytes().split_at(cut);
            assert_eq!(decode(&[a, b]), whole, "corte em {cut}");
        }
    }

    #[test]
    fn evento_sem_fim_nao_e_entregue() {
        assert!(decode(&[b"data: x\n"]).is_empty());
    }

    #[test]
    fn recusa_evento_grande_demais_mesmo_em_varias_linhas() {
        let mut decoder = SseDecoder::new(16);
        assert_eq!(
            decoder.push(b"data: 0123456789abcdef"),
            Err(ProviderError::TooLarge)
        );
        let mut decoder = SseDecoder::new(16);
        assert_eq!(
            decoder.push(b"data: 012345678\ndata: 0123456789\n"),
            Err(ProviderError::TooLarge)
        );
    }
}
