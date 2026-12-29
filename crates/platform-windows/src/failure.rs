//! Erros do Windows na forma que o resto do app entende.

use vereda_platform::PlatformError;

/// Falha com o código do sistema. A mensagem do sistema fica de fora: ela pode
/// citar nomes de arquivos do usuário.
pub(crate) fn system(what: &str, error: &windows::core::Error) -> PlatformError {
    PlatformError::Backend(format!("{what} (0x{:08X})", error.code().0))
}

pub(crate) fn backend(what: &str) -> PlatformError {
    PlatformError::Backend(what.to_owned())
}

/// Atalho para `map_err`.
pub(crate) fn during(what: &str) -> impl Fn(windows::core::Error) -> PlatformError + '_ {
    move |error| system(what, &error)
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Foundation::E_ACCESSDENIED;

    #[test]
    fn a_falha_do_sistema_traz_o_codigo_e_nunca_se_diz_anterior_ao_envio() {
        let error = system("falha ao ler", &E_ACCESSDENIED.into());
        assert_eq!(
            error,
            PlatformError::Backend("falha ao ler (0x80070005)".into())
        );
        assert!(!error.is_before_dispatch());
    }
}
