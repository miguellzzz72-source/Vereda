//! O que vai para o modelo e o que volta dele.

use std::fmt;
use std::sync::Arc;

use crate::error::ProviderError;

const MAX_SCREENSHOT_BYTES: usize = 5 * 1024 * 1024;
const MAX_SCREENSHOTS: usize = 2;
const MAX_TEXT_BYTES: usize = 4 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MessageRole {
    User,
    Assistant,
}

/// O `Debug` mostra só o tamanho: o texto pode conter o que está na tela do usuário.
#[derive(Clone, PartialEq, Eq)]
pub struct Message {
    pub role: MessageRole,
    pub text: String,
}

impl Message {
    pub fn user(text: impl Into<String>) -> Self {
        Self {
            role: MessageRole::User,
            text: text.into(),
        }
    }

    pub fn assistant(text: impl Into<String>) -> Self {
        Self {
            role: MessageRole::Assistant,
            text: text.into(),
        }
    }
}

impl fmt::Debug for Message {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Message({:?}, <{} bytes>)", self.role, self.text.len())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageFormat {
    Png,
    Jpeg,
}

impl ImageFormat {
    pub fn mime(self) -> &'static str {
        match self {
            Self::Png => "image/png",
            Self::Jpeg => "image/jpeg",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ScreenshotError {
    #[error("a captura não é PNG nem JPEG")]
    Format,
    #[error("a captura passa de 5 MiB")]
    TooLarge,
}

/// Captura de tela já codificada. O formato vem dos bytes, não de quem chama.
#[derive(Clone, PartialEq, Eq)]
pub struct Screenshot {
    format: ImageFormat,
    bytes: Arc<[u8]>,
}

impl Screenshot {
    pub fn new(bytes: impl Into<Arc<[u8]>>) -> Result<Self, ScreenshotError> {
        let bytes = bytes.into();
        let format = if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            ImageFormat::Png
        } else if bytes.starts_with(b"\xff\xd8\xff") {
            ImageFormat::Jpeg
        } else {
            return Err(ScreenshotError::Format);
        };
        if bytes.len() > MAX_SCREENSHOT_BYTES {
            return Err(ScreenshotError::TooLarge);
        }
        Ok(Self { format, bytes })
    }

    pub fn format(&self) -> ImageFormat {
        self.format
    }

    /// A imagem codificada, como chegou.
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    pub(crate) fn base64(&self) -> String {
        use base64::Engine;
        base64::engine::general_purpose::STANDARD.encode(&self.bytes)
    }

    pub(crate) fn data_url(&self) -> String {
        format!("data:{};base64,{}", self.format.mime(), self.base64())
    }
}

impl fmt::Debug for Screenshot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "Screenshot({:?}, <{} bytes>)",
            self.format,
            self.bytes.len()
        )
    }
}

/// Um pedido ao modelo.
///
/// `messages` é a conversa inteira e termina com uma mensagem do usuário. Para a sessão
/// aquecida ser reaproveitada, repita as mensagens anteriores sem alterá-las, inclusive o
/// texto exato que o modelo devolveu. As capturas acompanham a última mensagem.
#[derive(Clone, PartialEq, Eq)]
pub struct Turn {
    pub system: Arc<str>,
    pub messages: Vec<Message>,
    pub screenshots: Vec<Screenshot>,
}

impl Turn {
    pub fn new(system: impl Into<Arc<str>>, messages: Vec<Message>) -> Self {
        Self {
            system: system.into(),
            messages,
            screenshots: Vec::new(),
        }
    }

    pub fn with_screenshot(mut self, screenshot: Screenshot) -> Self {
        self.screenshots.push(screenshot);
        self
    }

    /// Separa a última mensagem do usuário do histórico, conferindo os limites.
    pub(crate) fn split(&self) -> Result<(&[Message], &Message), ProviderError> {
        let (last, history) = self
            .messages
            .split_last()
            .filter(|(last, _)| last.role == MessageRole::User && !last.text.is_empty())
            .ok_or(ProviderError::InvalidConfig(
                "a conversa precisa terminar com uma mensagem do usuário",
            ))?;
        let text: usize = self.messages.iter().map(|m| m.text.len()).sum();
        if text + self.system.len() > MAX_TEXT_BYTES || self.screenshots.len() > MAX_SCREENSHOTS {
            return Err(ProviderError::TooLarge);
        }
        Ok((history, last))
    }
}

impl fmt::Debug for Turn {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Turn")
            .field("system", &format_args!("<{} bytes>", self.system.len()))
            .field("messages", &self.messages)
            .field("screenshots", &self.screenshots)
            .finish()
    }
}

/// Por que o modelo parou.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StopReason {
    /// O modelo terminou por conta própria.
    Complete,
    /// Cortado por limite de tamanho: a resposta está incompleta.
    Truncated,
    /// O modelo ou um filtro do provedor recusou.
    Refused,
    /// [`crate::ProviderAdapter::cancel_turn`] ou descarte do fluxo.
    Cancelled,
    /// O provedor deu um motivo que não conhecemos. Não presuma que está completo.
    Other,
}

/// O `Debug` do texto mostra só o tamanho.
#[derive(Clone, PartialEq, Eq)]
pub enum TurnEvent {
    TextDelta(String),
    /// Sempre o último evento.
    Finished(StopReason),
}

impl fmt::Debug for TurnEvent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TextDelta(text) => write!(f, "TextDelta(<{} bytes>)", text.len()),
            Self::Finished(reason) => write!(f, "Finished({reason:?})"),
        }
    }
}
