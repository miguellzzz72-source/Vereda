//! Autorização como prova de um consentimento, não como booleano.
//!
//! [`consent_channel`] cria um par. O [`ConsentVerifier`] fica com o gate, que
//! abre os pedidos e confere as respostas. A [`ConsentAuthority`] fica só com a
//! interface, que a usa quando a pessoa aprova. Quem não tem a autoridade desse
//! gate não consegue produzir uma autorização que ele aceite.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use vereda_domain::ToolName;

use crate::args::ActionArgs;
use crate::target::VerifiedTarget;

/// Uma aprovação guardada por mais tempo que isto já não diz o que a pessoa quer.
pub const APPROVAL_LIFETIME: Duration = Duration::from_secs(120);

/// Ordem em que os pedidos foram abertos.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ConsentSerial(u64);

/// Contador do canal. O endereço dele também é a identidade do canal.
type Channel = Arc<AtomicU64>;

/// Cria a autoridade da interface e o verificador do gate.
pub fn consent_channel() -> (ConsentAuthority, ConsentVerifier) {
    let channel = Channel::default();
    let authority = ConsentAuthority {
        channel: Arc::clone(&channel),
    };
    (authority, ConsentVerifier { channel })
}

/// Poder de transformar um pedido em autorização. Entregue-a somente ao código
/// que trata o gesto do usuário; nunca ao que processa a resposta do modelo.
#[derive(Debug)]
pub struct ConsentAuthority {
    channel: Channel,
}

/// Abre pedidos e confere autorizações do mesmo canal.
#[derive(Debug)]
pub struct ConsentVerifier {
    channel: Channel,
}

/// O que mostrar ao usuário. Consumido pela aprovação; descartar é negar.
#[derive(Debug)]
pub struct ConsentRequest {
    channel: Channel,
    serial: ConsentSerial,
    opened_at: Instant,
    target: VerifiedTarget,
    tool: ToolName,
    args: ActionArgs,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("o pedido de consentimento é de outro canal")]
pub struct ForeignRequest;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum AuthorizationMismatch {
    #[error("a autorização veio de outro canal")]
    Origin,
    #[error("a autorização foi dada há muito tempo")]
    TooOld,
    #[error("a autorização é para outra ferramenta")]
    Tool,
    #[error("a autorização é para outro alvo")]
    Target,
    /// O alvo é o mesmo, mas algo mais na janela mudou, como o destinatário.
    #[error("a janela mudou desde que a pessoa aprovou")]
    Surroundings,
    #[error("a autorização é para outros argumentos")]
    Arguments,
}

/// Permissão do usuário para uma única ação exata.
///
/// O caminho legítimo, em que [`Authorization::redeem`] consome o valor:
///
/// ```
/// use vereda_domain::ToolName;
/// use vereda_policy::{consent_channel, ActionArgs, LiveDesktop, TargetSpec, VerifiedTarget};
/// let (authority, verifier) = consent_channel();
/// let args = ActionArgs::parse("{}").unwrap();
/// let look = || VerifiedTarget::verify(&TargetSpec::Desktop, None, &LiveDesktop::default());
/// let request = verifier.request(look().unwrap(), ToolName::OpenUrl, args.clone());
/// let grant = authority.approve(request).unwrap();
/// assert!(grant.redeem(&verifier, &look().unwrap(), ToolName::OpenUrl, &args).is_ok());
/// ```
///
/// Usar duas vezes não compila:
///
/// ```compile_fail,E0382
/// use vereda_domain::ToolName;
/// use vereda_policy::{consent_channel, ActionArgs, LiveDesktop, TargetSpec, VerifiedTarget};
/// let (authority, verifier) = consent_channel();
/// let args = ActionArgs::parse("{}").unwrap();
/// let look = || VerifiedTarget::verify(&TargetSpec::Desktop, None, &LiveDesktop::default());
/// let request = verifier.request(look().unwrap(), ToolName::OpenUrl, args.clone());
/// let grant = authority.approve(request).unwrap();
/// let _ = grant.redeem(&verifier, &look().unwrap(), ToolName::OpenUrl, &args);
/// let _ = grant.redeem(&verifier, &look().unwrap(), ToolName::OpenUrl, &args);
/// ```
///
/// Aprovar o mesmo pedido duas vezes não compila:
///
/// ```compile_fail,E0382
/// use vereda_policy::{ConsentAuthority, ConsentRequest};
/// fn twice(authority: &ConsentAuthority, request: ConsentRequest) {
///     let _ = authority.approve(request);
///     let _ = authority.approve(request);
/// }
/// ```
///
/// Não há construtor, `Clone`, `Default` nem `Deserialize`:
///
/// ```compile_fail,E0451
/// use vereda_policy::{Authorization, ConsentRequest};
/// fn forge(request: ConsentRequest) -> Authorization {
///     Authorization { request, approved_at: std::time::Instant::now() }
/// }
/// ```
///
/// ```compile_fail,E0277
/// fn needs<T: Clone>() {}
/// needs::<vereda_policy::Authorization>();
/// ```
///
/// ```compile_fail,E0277
/// fn needs<T: Default>() {}
/// needs::<vereda_policy::Authorization>();
/// ```
///
/// ```compile_fail,E0277
/// fn needs<T: serde::de::DeserializeOwned>() {}
/// needs::<vereda_policy::Authorization>();
/// ```
#[derive(Debug)]
#[must_use = "descartar a autorização obriga a perguntar de novo"]
pub struct Authorization {
    request: ConsentRequest,
    approved_at: Instant,
}

impl ConsentVerifier {
    /// Abre um pedido para esta ação exata.
    pub fn request(
        &self,
        target: VerifiedTarget,
        tool: ToolName,
        args: ActionArgs,
    ) -> ConsentRequest {
        ConsentRequest {
            channel: Arc::clone(&self.channel),
            serial: ConsentSerial(self.channel.fetch_add(1, Ordering::SeqCst) + 1),
            opened_at: Instant::now(),
            target,
            tool,
            args,
        }
    }

    /// O pedido aberto por último. Autorizações até ele são anteriores a este instante.
    pub fn latest(&self) -> ConsentSerial {
        ConsentSerial(self.channel.load(Ordering::SeqCst))
    }
}

impl ConsentAuthority {
    /// Registra que a pessoa viu o pedido e aprovou.
    pub fn approve(&self, request: ConsentRequest) -> Result<Authorization, ForeignRequest> {
        if !Arc::ptr_eq(&self.channel, &request.channel) {
            return Err(ForeignRequest);
        }
        Ok(Authorization {
            request,
            approved_at: Instant::now(),
        })
    }
}

impl ConsentRequest {
    pub fn tool(&self) -> ToolName {
        self.tool
    }

    pub fn target(&self) -> &VerifiedTarget {
        &self.target
    }

    pub fn args(&self) -> &ActionArgs {
        &self.args
    }
}

impl Authorization {
    /// A posição do pedido que a originou, não a da aprovação.
    pub fn serial(&self) -> ConsentSerial {
        self.request.serial
    }

    /// Confere sem gastar. O retrato pode ser mais novo que o do pedido, desde que
    /// alvo e janela continuem como a pessoa os viu.
    pub fn check(
        &self,
        verifier: &ConsentVerifier,
        target: &VerifiedTarget,
        tool: ToolName,
        args: &ActionArgs,
    ) -> Result<(), AuthorizationMismatch> {
        self.check_at(Instant::now(), verifier, target, tool, args)
    }

    fn check_at(
        &self,
        now: Instant,
        verifier: &ConsentVerifier,
        target: &VerifiedTarget,
        tool: ToolName,
        args: &ActionArgs,
    ) -> Result<(), AuthorizationMismatch> {
        let request = &self.request;
        if !Arc::ptr_eq(&verifier.channel, &request.channel) {
            Err(AuthorizationMismatch::Origin)
        } else if now.saturating_duration_since(self.approved_at) > APPROVAL_LIFETIME {
            Err(AuthorizationMismatch::TooOld)
        } else if request.tool != tool {
            Err(AuthorizationMismatch::Tool)
        } else if request.args != *args {
            Err(AuthorizationMismatch::Arguments)
        } else {
            let elapsed = now.saturating_duration_since(request.opened_at);
            request.target.still_holds(target, elapsed)
        }
    }

    /// Confere e gasta. Uma autorização que não confere também se perde.
    pub fn redeem(
        self,
        verifier: &ConsentVerifier,
        target: &VerifiedTarget,
        tool: ToolName,
        args: &ActionArgs,
    ) -> Result<(), AuthorizationMismatch> {
        self.check(verifier, target, tool, args)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{LiveDesktop, TargetSpec};

    #[test]
    fn aprovacao_guardada_por_muito_tempo_nao_vale() {
        let (authority, verifier) = consent_channel();
        let args = ActionArgs::parse("{}").unwrap();
        let look =
            || VerifiedTarget::verify(&TargetSpec::Desktop, None, &LiveDesktop::default()).unwrap();
        let request = verifier.request(look(), ToolName::OpenUrl, args.clone());
        let grant = authority.approve(request).unwrap();
        let check = |now| grant.check_at(now, &verifier, &look(), ToolName::OpenUrl, &args);
        let approved = grant.approved_at;
        assert_eq!(check(approved + APPROVAL_LIFETIME), Ok(()));
        let late = approved + APPROVAL_LIFETIME + Duration::from_secs(1);
        assert_eq!(check(late), Err(AuthorizationMismatch::TooOld));
    }
}
