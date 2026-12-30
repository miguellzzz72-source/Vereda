use vereda_download::DownloadError;

/// As mensagens vão para a tela: dizem o que houve e o que fazer.
#[derive(Debug, thiserror::Error)]
pub enum VoiceError {
    #[error("Não encontrei um microfone. Conecte um e tente de novo.")]
    NoMicrophone,
    #[error(
        "O microfone não abriu ({0}). Veja se outro programa o está usando e se o Windows o permite."
    )]
    Microphone(String),
    #[error("A voz ainda não está pronta. {0}")]
    Files(#[from] DownloadError),
    #[error("O reconhecedor de voz não carregou.")]
    Recognizer,
    #[error("Áudio em formato não aceito: {0}")]
    Audio(String),
    #[error("Regras de voz inválidas: {0}")]
    Rules(String),
}
