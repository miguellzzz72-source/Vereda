//! APIs com chave própria. O transporte é comum; cada família define só o formato.

pub(crate) mod anthropic;
pub(crate) mod gemini;
pub(crate) mod openai;

use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use reqwest::header::{ACCEPT, CONTENT_TYPE, HeaderMap, HeaderValue};
use reqwest::{Client, Response, redirect};
use serde_json::Value;
use url::Url;
use vereda_config::ApiBaseUrl;
use vereda_domain::{ProviderKind, SecretId, SecretStore, SecretString};

use crate::adapter::ProviderAdapter;
use crate::error::{IsolationBreach, ProviderError, TimeoutPhase};
use crate::limits::Limits;
use crate::registry::ProviderSpec;
use crate::sse::SseDecoder;
use crate::status;
use crate::stream::TurnSink;
use crate::turn::{StopReason, Turn};
use crate::warm::{Driver, Interrupted, Pace, Session, WarmAdapter};

const MAX_ERROR_BODY: usize = 64 * 1024;
const MAX_PROBE_BODY: usize = 4 * 1024 * 1024;
const IDLE_CONNECTION: Duration = Duration::from_secs(300);
const KEEP_ALIVE: Duration = Duration::from_secs(30);
/// Espera pelo fim formal da resposta, que devolve a conexão HTTP/1.1 ao aquecimento.
const DRAIN: Duration = Duration::from_millis(50);

/// O que um evento do fluxo trouxe.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Delta {
    pub(crate) text: String,
    /// Falso para sinais de vida, que não adiam o prazo de falta de progresso.
    pub(crate) progress: bool,
    /// O fluxo acabou de forma explícita.
    pub(crate) done: bool,
}

/// Interpreta os eventos de um turno.
pub(crate) trait EventReader: Default + Send {
    fn read(&mut self, event: &Value) -> Result<Delta, ProviderError>;

    /// Motivo da parada, se o provedor já o informou. Sem ele, o fim é uma queda.
    fn stop(&self) -> Option<StopReason>;
}

/// Formato de uma família de API.
pub(crate) trait Dialect: fmt::Debug + Send + Sync + 'static {
    type Reader: EventReader;

    fn kind(&self) -> ProviderKind;
    fn turn_url(&self) -> &Url;
    /// Endereço de consulta que confere a chave sem gastar cota.
    fn probe_url(&self) -> &Url;
    /// `true` se a consulta com este status ainda indica um servidor utilizável.
    fn probe_accepts(&self, status: u16) -> bool {
        (200..300).contains(&status)
    }
    /// Cabeçalhos com a chave. `None` só quando a família aceita ficar sem ela.
    fn headers(&self, key: Option<&SecretString>) -> Result<HeaderMap, ProviderError>;
    fn body(&self, turn: &Turn, limits: &Limits) -> Result<Value, ProviderError>;
}

pub(crate) struct ApiDriver<D> {
    dialect: D,
    key: Option<SecretId>,
    secrets: Arc<dyn SecretStore>,
    limits: Limits,
}

impl<D: Dialect> fmt::Debug for ApiDriver<D> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ApiDriver")
            .field("dialect", &self.dialect)
            .field("key", &self.key)
            .finish_non_exhaustive()
    }
}

/// Conexões reaproveitáveis e a chave já nos cabeçalhos, marcados como sensíveis.
pub(crate) struct ApiSession {
    client: Client,
    headers: HeaderMap,
}

#[async_trait]
impl Session for ApiSession {
    async fn close(self) {}
}

pub(crate) fn adapter<D: Dialect>(
    dialect: D,
    spec: &ProviderSpec,
    secrets: &Arc<dyn SecretStore>,
) -> Arc<dyn ProviderAdapter> {
    let driver = ApiDriver {
        dialect,
        key: spec.api_key.clone(),
        secrets: Arc::clone(secrets),
        limits: spec.limits.clone(),
    };
    Arc::new(WarmAdapter::new(driver, spec.limits.clone()))
}

pub(crate) fn required_model(spec: &ProviderSpec) -> Result<&str, ProviderError> {
    spec.model
        .as_ref()
        .map(|model| model.as_str())
        .ok_or(ProviderError::InvalidConfig("escolha um modelo"))
}

/// Endereço configurado ou o oficial, que é constante e já é `https`.
pub(crate) fn base_url(spec: &ProviderSpec, official: &str) -> Result<Url, ProviderError> {
    match &spec.base_url {
        Some(base) => Ok(base.url().as_url().clone()),
        None => ApiBaseUrl::parse(official)
            .map(|base| base.url().as_url().clone())
            .map_err(|_| ProviderError::InvalidConfig("endereço da API")),
    }
}

/// Acrescenta segmentos ao caminho, codificando o que não puder aparecer neles.
pub(crate) fn endpoint(base: &Url, segments: &[&str]) -> Result<Url, ProviderError> {
    let mut url = base.clone();
    url.path_segments_mut()
        .map_err(|()| ProviderError::InvalidConfig("endereço da API"))?
        .pop_if_empty()
        .extend(segments);
    Ok(url)
}

/// Valor de cabeçalho que não aparece em `Debug` nem em tabelas de compressão.
pub(crate) fn secret_header(value: &str) -> Result<HeaderValue, ProviderError> {
    let mut header = HeaderValue::from_str(value).map_err(|_| ProviderError::Auth)?;
    header.set_sensitive(true);
    Ok(header)
}

/// Falha descrita no corpo, em `error`, só pelos campos de código.
pub(crate) fn error_in_body(body: &Value) -> Option<ProviderError> {
    let error = body.get("error").or_else(|| body.get(0)?.get("error"))?;
    let details = error["details"].as_array().into_iter().flatten();
    let reasons = details.map(|detail| &detail["reason"]);
    let code = [&error["code"], &error["type"], &error["status"]]
        .into_iter()
        .chain(reasons)
        .filter_map(Value::as_str)
        .find_map(status::from_code);
    code.or_else(|| {
        let status = u16::try_from(error["code"].as_u64()?).ok()?;
        (400..600)
            .contains(&status)
            .then(|| status::from_http(status))
    })
}

/// Cliente com conexões persistentes. Sem `encrypted`, serve só para a própria máquina.
pub(crate) fn http_client(encrypted: bool, limits: &Limits) -> Result<Client, ProviderError> {
    let mut builder = Client::builder()
        // Um redirecionamento levaria a chave e a tela do usuário para outro lugar.
        .redirect(redirect::Policy::none())
        .https_only(encrypted)
        .connect_timeout(limits.connect)
        .pool_idle_timeout(IDLE_CONNECTION)
        .tcp_keepalive(KEEP_ALIVE)
        .http2_keep_alive_interval(KEEP_ALIVE)
        .http2_keep_alive_while_idle(true);
    if !encrypted {
        // O que vai sem TLS não pode passar por um proxy.
        builder = builder.no_proxy();
    }
    builder.build().map_err(|error| transport_error(&error))
}

pub(crate) fn transport_error(error: &reqwest::Error) -> ProviderError {
    if error.is_builder() {
        ProviderError::UNKNOWN
    } else if error.is_timeout() {
        ProviderError::Timeout(TimeoutPhase::Connect)
    } else {
        ProviderError::Disconnected
    }
}

/// Lê o corpo até `max` bytes e ignora o resto.
pub(crate) async fn read_body(response: &mut Response, max: usize) -> Vec<u8> {
    let mut body = Vec::new();
    while let Ok(Some(chunk)) = response.chunk().await {
        let room = max.saturating_sub(body.len());
        if chunk.len() > room {
            break;
        }
        body.extend_from_slice(&chunk);
    }
    body
}

async fn failure(mut response: Response) -> ProviderError {
    let status = response.status().as_u16();
    let body = read_body(&mut response, MAX_ERROR_BODY).await;
    serde_json::from_slice(&body)
        .ok()
        .and_then(|body| error_in_body(&body))
        .unwrap_or_else(|| status::from_http(status))
}

impl<D: Dialect> ApiDriver<D> {
    async fn read_key(&self) -> Result<Option<SecretString>, ProviderError> {
        let Some(id) = self.key.clone() else {
            return Ok(None);
        };
        let secrets = Arc::clone(&self.secrets);
        // O cofre do sistema pode bloquear, por exemplo pedindo desbloqueio.
        let found = tokio::task::spawn_blocking(move || secrets.get(&id))
            .await
            .map_err(|_| ProviderError::SecretStore)?
            .map_err(|_| ProviderError::SecretStore)?;
        found.map(Some).ok_or(ProviderError::Auth)
    }

    async fn stream(
        &self,
        mut response: Response,
        sink: &mut TurnSink,
        pace: &mut Pace,
    ) -> Result<StopReason, Interrupted> {
        let mut decoder = SseDecoder::new(self.limits.max_event_bytes);
        let mut reader = D::Reader::default();
        loop {
            let chunk = pace.wait(response.chunk()).await?;
            let Some(chunk) = chunk.map_err(|error| transport_error(&error))? else {
                return Ok(reader.stop().ok_or(ProviderError::Disconnected)?);
            };
            for event in decoder.push(&chunk)? {
                let done = event == "[DONE]";
                if !done {
                    let event: Value =
                        serde_json::from_str(&event).map_err(|_| ProviderError::UNKNOWN)?;
                    let delta = reader.read(&event)?;
                    sink.text(delta.text).await?;
                    if delta.progress {
                        pace.progress();
                    }
                    if !delta.done {
                        continue;
                    }
                }
                let _ = tokio::time::timeout(DRAIN, response.chunk()).await;
                return Ok(reader.stop().ok_or(ProviderError::Disconnected)?);
            }
        }
    }
}

#[async_trait]
impl<D: Dialect> Driver for ApiDriver<D> {
    type Session = ApiSession;

    fn kind(&self) -> ProviderKind {
        self.dialect.kind()
    }

    async fn connect(&self, _system: &str) -> Result<ApiSession, ProviderError> {
        let key = self.read_key().await?;
        let headers = self.dialect.headers(key.as_ref())?;
        let encrypted = self.dialect.turn_url().scheme() == "https";
        let client = http_client(encrypted, &self.limits)?;
        Ok(ApiSession { client, headers })
    }

    fn fits(&self, _session: &ApiSession, _system: &str, _turn: Option<&Turn>) -> bool {
        true
    }

    async fn probe(&self, session: &mut ApiSession) -> Result<(), ProviderError> {
        let mut response = session
            .client
            .get(self.dialect.probe_url().clone())
            .headers(session.headers.clone())
            .send()
            .await
            .map_err(|error| transport_error(&error))?;
        if self.dialect.probe_accepts(response.status().as_u16()) {
            // Até o fim, para a conexão voltar ao aquecimento.
            read_body(&mut response, MAX_PROBE_BODY).await;
            Ok(())
        } else {
            Err(failure(response).await)
        }
    }

    async fn run(
        &self,
        session: &mut ApiSession,
        turn: &Turn,
        sink: &mut TurnSink,
        pace: &mut Pace,
    ) -> Result<StopReason, ProviderError> {
        let request = session
            .client
            .post(self.dialect.turn_url().clone())
            .headers(session.headers.clone())
            .header(CONTENT_TYPE, "application/json")
            .header(ACCEPT, "text/event-stream")
            .body(self.dialect.body(turn, &self.limits)?.to_string());
        let response = match pace.wait(request.send()).await {
            Ok(sent) => sent.map_err(|error| transport_error(&error))?,
            Err(halt) => return halt.into_outcome(),
        };
        if !response.status().is_success() {
            return match pace.wait(failure(response)).await {
                Ok(error) => Err(error),
                Err(halt) => halt.into_outcome(),
            };
        }
        self.stream(response, sink, pace)
            .await
            .or_else(Interrupted::into_outcome)
    }
}

/// O modelo tentou chamar uma ferramenta que nunca foi oferecida.
pub(crate) const TOOL_CALL: ProviderError = ProviderError::Isolation(IsolationBreach::Tools);
