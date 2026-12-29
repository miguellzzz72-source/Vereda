//! Endereços e caminhos que merecem uma pergunta antes de abrir ou copiar.

use std::net::IpAddr;

use vereda_domain::WebUrl;

use crate::classify::RiskReason;
use crate::rules::RuleSet;

/// Acima disto, o próprio endereço comporta dados copiados da tela.
const MAX_QUIET_URL: usize = 200;
const MAX_QUIET_HOST: usize = 64;

impl RuleSet {
    /// Abrir um endereço entrega tudo o que há nele a quem o recebe, e um
    /// endereço da rede local alcança aparelhos que confiam em quem está dentro.
    pub(crate) fn url_risk(&self, url: &WebUrl) -> Option<RiskReason> {
        let parsed = url.as_url();
        let host = parsed.host_str().unwrap_or_default();
        let host = host.trim_end_matches('.').to_lowercase();
        if url.is_loopback() || self.is_local_host(&host) || parsed.port().is_some() {
            return Some(RiskReason::LocalAddress);
        }
        // Um endereço que só de aberto já sai da conta, cancela ou apaga.
        let mut parts = parsed.path().split('/');
        if parts.any(|part| self.is_action_path(&part.to_lowercase())) {
            return Some(RiskReason::ActsWhenOpened);
        }
        let has_data = [parsed.query(), parsed.fragment()]
            .iter()
            .any(|part| part.is_some_and(|text| !text.is_empty()));
        let is_long = url.as_str().len() > MAX_QUIET_URL || host.len() > MAX_QUIET_HOST;
        let is_search =
            parsed.scheme() == "https" && self.is_search_page(&format!("{host}{}", parsed.path()));
        (is_long || (has_data && !is_search)).then_some(RiskReason::DataInUrl)
    }

    fn is_local_host(&self, host: &str) -> bool {
        let is_address = host.trim_matches(['[', ']']).parse::<IpAddr>().is_ok();
        // Nome sem ponto só resolve dentro da rede.
        is_address || !host.contains('.') || self.has_local_suffix(host)
    }

    /// O sistema abriria um programa por este caminho. Conta cada parte, porque
    /// `a.exe\.` e `a.app/` ainda são o programa. Sem extensão, o Windows a
    /// completa (`cmd` vira `cmd.exe`), salvo se a barra no fim disser que é pasta.
    pub(crate) fn opens_program(&self, path: &str) -> bool {
        let last = path.rsplit(['/', '\\']).next().unwrap_or(path);
        let last = last.trim_end_matches(['.', ' ']);
        let is_vague = !last.is_empty() && !last.contains('.');
        is_vague || path.split(['/', '\\']).any(|part| self.is_executable(part))
    }

    /// O nome num campo de "Salvar como" ou "Abrir" é de um programa.
    pub(crate) fn names_program(&self, value: &str) -> bool {
        let value = value.trim().trim_matches('"');
        // Num navegador, `exemplo.com` é um site.
        let is_site = value.contains("://") || !value.contains('\\') && value.ends_with(".com");
        !is_site && self.is_executable(value)
    }

    /// Credenciais, perfis de navegador e chaves. Nome curto do Windows
    /// (`APPDAT~1`) conta, porque esconde o nome real.
    pub(crate) fn is_sensitive_path(&self, path: &str) -> bool {
        path.split(['/', '\\']).any(|part| {
            let part = part.split(':').next().unwrap_or(part);
            let part = part.trim_matches(' ').trim_end_matches(['.', ' ']);
            let part = part.to_lowercase();
            is_short_name(&part) || self.is_sensitive_name(&part)
        })
    }
}

fn is_short_name(part: &str) -> bool {
    part.split_once('~')
        .is_some_and(|(_, rest)| rest.starts_with(|c: char| c.is_ascii_digit()))
}

pub(crate) fn is_network_path(path: &str) -> bool {
    let path = path.trim_start();
    ["\\\\", "//", "\\??\\"]
        .iter()
        .any(|start| path.starts_with(start))
}
