//! Tradução de códigos estruturados para [`ProviderError`]. Mensagens não são lidas.

use crate::error::{ProviderError, TimeoutPhase};

/// Falha correspondente a um status HTTP de erro.
pub(crate) fn from_http(status: u16) -> ProviderError {
    match status {
        401 | 403 => ProviderError::Auth,
        402 | 429 => ProviderError::Quota,
        408 | 504 => ProviderError::Timeout(TimeoutPhase::Provider),
        413 => ProviderError::TooLarge,
        500..=599 => ProviderError::Unavailable,
        _ => ProviderError::Unknown {
            status: Some(status),
        },
    }
}

/// Falha correspondente a um código de erro documentado. `None` se não o conhecemos.
/// A comparação é sempre com o código inteiro.
pub(crate) fn from_code(code: &str) -> Option<ProviderError> {
    Some(match code {
        // Anthropic (`error.type`), Gemini (`error.code` e `error.status`) e a razão
        // `API_KEY_INVALID` dos detalhes do Google, que chega com HTTP 400.
        "authentication_error"
        | "permission_error"
        | "authentication"
        | "permission_denied"
        | "UNAUTHENTICATED"
        | "PERMISSION_DENIED"
        | "API_KEY_INVALID"
        | "invalid_api_key" => ProviderError::Auth,
        "rate_limit_error"
        | "billing_error"
        | "rate_limit_exceeded"
        | "quota_exceeded"
        | "too_many_requests"
        | "RESOURCE_EXHAUSTED"
        | "insufficient_quota"
        | "slow_down"
        | "credit_balance_exhausted"
        | "organization_spend_limit_exceeded"
        | "project_spend_limit_exceeded"
        | "api_key_spend_limit_exceeded"
        | "organization_usage_limit_exceeded" => ProviderError::Quota,
        "timeout_error" | "deadline_exceeded" | "DEADLINE_EXCEEDED" => {
            ProviderError::Timeout(TimeoutPhase::Provider)
        }
        "request_too_large" => ProviderError::TooLarge,
        "overloaded_error"
        | "api_error"
        | "service_unavailable"
        | "service_unavailable_error"
        | "server_is_overloaded"
        | "server_error"
        | "UNAVAILABLE"
        | "INTERNAL" => ProviderError::Unavailable,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_http_vira_erro_tipado() {
        assert_eq!(from_http(401), ProviderError::Auth);
        assert_eq!(from_http(403), ProviderError::Auth);
        assert_eq!(from_http(402), ProviderError::Quota);
        assert_eq!(from_http(429), ProviderError::Quota);
        assert_eq!(
            from_http(504),
            ProviderError::Timeout(TimeoutPhase::Provider)
        );
        assert_eq!(from_http(529), ProviderError::Unavailable);
        assert_eq!(from_http(400), ProviderError::Unknown { status: Some(400) });
    }

    #[test]
    fn codigo_so_casa_inteiro() {
        assert_eq!(from_code("invalid_api_key"), Some(ProviderError::Auth));
        assert_eq!(from_code("erro: invalid_api_key"), None);
        assert_eq!(from_code("quota"), None);
    }
}
