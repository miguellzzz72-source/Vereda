//! Limites de tempo e de tamanho.

use std::time::Duration;

const MIB: usize = 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Limits {
    /// Abrir a sessão: iniciar o processo ou conectar.
    pub connect: Duration,
    /// Tempo máximo sem progresso do modelo. Sinais de vida (`ping`) não contam.
    pub stall: Duration,
    /// Tempo máximo de um turno.
    pub turn: Duration,
    /// Tempo para a CLI confirmar uma interrupção ou sair antes de ser morta.
    pub grace: Duration,
    /// Por quanto tempo uma prontidão confirmada vale.
    pub ready_ttl: Duration,
    /// Por quanto tempo uma falha de prontidão é lembrada.
    pub failure_ttl: Duration,
    /// Texto total de uma resposta.
    pub max_response_bytes: usize,
    /// Uma linha da CLI. As CLIs ecoam as capturas enviadas, por isso é grande.
    pub max_line_bytes: usize,
    /// Um evento SSE de API.
    pub max_event_bytes: usize,
    /// Teto de tokens pedido às APIs que o exigem.
    pub max_output_tokens: u32,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            connect: Duration::from_secs(20),
            stall: Duration::from_secs(45),
            turn: Duration::from_secs(300),
            grace: Duration::from_secs(2),
            ready_ttl: Duration::from_secs(60),
            failure_ttl: Duration::from_secs(3),
            max_response_bytes: MIB,
            max_line_bytes: 24 * MIB,
            max_event_bytes: MIB,
            max_output_tokens: 8192,
        }
    }
}
