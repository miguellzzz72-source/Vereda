//! Limites aplicados byte a byte, antes de guardar qualquer coisa.

/// Tetos de uma resposta. Cada valor é o máximo ainda aceito.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// Bytes da resposta inteira, com espaços. É também o único teto de `say` e `done`.
    pub max_total_bytes: usize,
    /// Bytes de um passo, da `{` à `}`, com espaços. Vale também para o começo do primeiro
    /// objeto, enquanto a primeira chave não revela o formato.
    pub max_step_bytes: usize,
    /// Aninhamento de um passo: o objeto do passo é o nível 1 e `args` é o 2. O envelope
    /// não conta. Acima de 128 o `serde_json` não conseguiria reler os argumentos.
    pub max_depth: usize,
    /// Passos por resposta.
    pub max_steps: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_total_bytes: 1024 * 1024,
            max_step_bytes: 64 * 1024,
            max_depth: 32,
            max_steps: 64,
        }
    }
}
