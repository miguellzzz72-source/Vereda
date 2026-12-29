//! Erros do parser. Nenhum carrega texto vindo do modelo, só a posição.

use std::fmt;

/// Lugar do documento a que um erro se refere.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Field {
    Tool,
    Args,
    Say,
    Steps,
    Done,
    /// Um elemento da lista `steps`.
    Step,
}

impl fmt::Display for Field {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Field::Tool => "tool",
            Field::Args => "args",
            Field::Say => "say",
            Field::Steps => "steps",
            Field::Done => "done",
            Field::Step => "elemento de steps",
        })
    }
}

/// O que deu errado.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, thiserror::Error)]
pub enum StreamErrorKind {
    #[error("caractere inesperado fora de texto")]
    UnexpectedByte,
    #[error("elemento JSON fora de lugar")]
    UnexpectedToken,
    #[error("UTF-8 inválido")]
    InvalidUtf8,
    #[error("caractere de controle cru dentro de texto")]
    ControlCharacter,
    #[error("sequência de escape inválida")]
    InvalidEscape,
    #[error("metade de par substituto sem a outra metade")]
    LoneSurrogate,
    #[error("número malformado")]
    MalformedNumber,
    #[error("número grande demais")]
    NumberOutOfRange,
    #[error("chave repetida no mesmo objeto")]
    DuplicateKey,
    #[error("chave desconhecida")]
    UnknownKey,
    #[error("ferramenta desconhecida")]
    UnknownTool,
    #[error("tipo errado em `{0}`")]
    WrongType(Field),
    #[error("falta `{0}`")]
    MissingField(Field),
    #[error("objeto vazio no lugar de um passo ou envelope")]
    EmptyObject,
    #[error("a resposta precisa ser um objeto")]
    RootNotObject,
    #[error("cerca de código Markdown não é aceita")]
    CodeFence,
    #[error("conteúdo depois do fim do envelope")]
    TrailingData,
    #[error("conteúdo depois de um passo na mesma linha")]
    MissingNewline,
    #[error("quebra de linha dentro de um passo no formato de linhas")]
    NewlineInStep,
    #[error("resposta maior que o limite")]
    TooManyBytes,
    #[error("passo maior que o limite")]
    StepTooLarge,
    #[error("aninhamento maior que o limite")]
    TooDeep,
    #[error("passos demais")]
    TooManySteps,
    #[error("resposta terminou antes de fechar")]
    Truncated,
    #[error("resposta vazia")]
    Empty,
}

/// Erro com a posição, em bytes desde o começo da resposta.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, thiserror::Error)]
#[error("{kind} (byte {offset})")]
pub struct StreamError {
    pub kind: StreamErrorKind,
    /// Byte que revelou o erro; em `finish()`, o total recebido.
    pub offset: usize,
}
