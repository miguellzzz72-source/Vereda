//! A decisão. É a mesma ao avaliar e ao efetivar, sempre sob o bloqueio do gate.

use vereda_domain::{Capability, ElementId, Point, RiskTier, Role, UiNode, UiSnapshot};
use vereda_policy::{
    ActionContext, Assessment, Authorization, CallDetails, LiveDesktop, Place, TargetMismatch,
    TargetSpec, VerifiedTarget, find_element, focused_node, node_at,
};

use super::refusal::{ConsentNeeded, Hold, Refusal, Rejection};
use super::request::{ActionRequest, ProviderReadiness};
use super::{Shared, State, facts};

/// O pedido pertence à execução, à revisão e às gerações em vigor, e é coerente.
pub(super) fn is_current(
    shared: &Shared,
    state: &State,
    request: &ActionRequest,
) -> Result<(), Rejection> {
    let fence = shared.fence();
    if state.halted {
        return Err(Rejection::Halted);
    }
    if request.fence.cancel != fence.cancel {
        return Err(Rejection::StaleCancel);
    }
    if request.fence.intent != fence.intent {
        return Err(Rejection::StaleIntent);
    }
    if !shared.scope.has(request.tool) {
        return Err(Rejection::OutOfScope);
    }
    let run = state.run.as_ref().ok_or(Rejection::NoActiveRun)?;
    if request.key.run != run.id {
        return Err(Rejection::WrongRun);
    }
    if request.key.revision != run.revision {
        return Err(Rejection::StaleRevision);
    }
    if !facts::accepts(request.tool, &request.target) {
        return Err(Rejection::WrongTargetKind);
    }
    Ok(())
}

/// O que ficou decidido sobre um pedido que passou.
pub(super) struct Decision {
    pub(super) target: VerifiedTarget,
    pub(super) tier: RiskTier,
    pub(super) details: CallDetails,
}

/// Confere repetição, prontidão, alvo, risco e autorização.
pub(super) fn decide(
    shared: &Shared,
    state: &State,
    request: &ActionRequest,
    live: &LiveDesktop,
    authorization: Option<&Authorization>,
) -> Result<Decision, Refusal> {
    if state.committed.contains(&request.key) {
        return Err(Rejection::AlreadyCommitted.into());
    }
    let details = CallDetails::read(request.tool, &request.args)
        .map_err(|_| Rejection::UnreadableArguments)?;
    if !facts::is_target_of(&details, &request.target) {
        return Err(Rejection::TargetNotInArguments.into());
    }
    if state.in_flight.is_some() {
        return Err(Hold::Busy.into());
    }
    if facts::touches_desktop(request.tool) && state.provider != ProviderReadiness::Ready {
        return Err(Hold::ProviderNotReady(state.provider).into());
    }
    let snapshot = state.screen.snapshot();
    let target =
        VerifiedTarget::verify(&request.target, snapshot, live).map_err(|error| match error {
            TargetMismatch::NoObservation => Refusal::from(Hold::AwaitingObservation),
            mismatch => Rejection::Target(mismatch).into(),
        })?;
    let scene = Scene {
        request,
        details: &details,
        snapshot: relevant(snapshot, request),
        target: &target,
        live,
    };
    let mut assessment = assess(shared, state, &scene).map_err(Rejection::Target)?;
    if state.journal.repeats(request, &target) {
        // Repetir algo já entregue exige consentimento mesmo que agora pareça inofensivo.
        assessment.tier = RiskTier::Consequential;
    }
    if shared.scope.asks(request.tool) {
        assessment.tier = RiskTier::Consequential;
    }
    let verifier = &shared.verifier;
    match authorization {
        Some(grant) => {
            grant
                .check(verifier, &target, request.tool, &request.args)
                .map_err(Rejection::Authorization)?;
            if grant.serial() <= state.consent_floor {
                return Err(Rejection::AuthorizationExpired.into());
            }
        }
        None if assessment.tier == RiskTier::Consequential => {
            let consent = verifier.request(target, request.tool, request.args.clone());
            return Err(Refusal::NeedsConsent(Box::new(ConsentNeeded {
                request: consent,
                reasons: assessment.reasons,
            })));
        }
        None => {}
    }
    Ok(Decision {
        target,
        tier: assessment.tier,
        details,
    })
}

/// O pedido e a tela em que ele foi feito.
struct Scene<'a> {
    request: &'a ActionRequest,
    details: &'a CallDetails,
    snapshot: Option<&'a UiSnapshot>,
    target: &'a VerifiedTarget,
    live: &'a LiveDesktop,
}

/// O retrato, se o alvo depende dele: ele só descreve a própria janela.
pub(super) fn relevant<'a>(
    snapshot: Option<&'a UiSnapshot>,
    request: &ActionRequest,
) -> Option<&'a UiSnapshot> {
    snapshot.filter(|s| {
        let window = request.target.window();
        request.target.generation() == Some(s.generation)
            && window.is_some_and(|w| s.window.identity.is_same_window(w))
    })
}

fn assess(shared: &Shared, state: &State, scene: &Scene<'_>) -> Result<Assessment, TargetMismatch> {
    let Scene {
        request,
        details,
        snapshot,
        target,
        live,
    } = *scene;
    let by_focus = matches!(request.target, TargetSpec::Focus { .. });
    let node = target.node().filter(|_| !by_focus);
    let anchor = match &request.target {
        TargetSpec::Point { at, .. } => Some(*at),
        _ => node.map(|node| node.bounds.center()),
    };
    let mut touched: Vec<Point> = anchor.into_iter().collect();
    let mut path: Vec<Option<&UiNode>> = Vec::new();
    for place in &details.path {
        let (at, found) = resolve(snapshot, *place)?;
        touched.push(at);
        if !path.contains(&found) {
            path.push(found);
        }
    }
    let enclosing = snapshot
        .map(|snapshot| clickable_around(snapshot, &touched, node.map(|node| node.id)))
        .unwrap_or_default();
    let fields: Vec<&UiNode> = snapshot
        .map(|snapshot| snapshot.nodes.iter().filter(|n| has_text(n)).collect())
        .unwrap_or_default();
    let window = request.target.window().and_then(|expected| {
        live.windows
            .iter()
            .find(|w| w.identity.is_same_window(expected))
    });
    Ok(shared.rules.assess(&ActionContext {
        target: node,
        enclosing: &enclosing,
        focused: snapshot.and_then(focused_node),
        fields: &fields,
        window,
        path: &path,
        details: Some(details),
        clipboard: state.clipboard,
        hint: request.hint,
        ..ActionContext::new(request.tool)
    }))
}

fn has_text(node: &UiNode) -> bool {
    matches!(node.role, Role::TextField | Role::ComboBox)
        && node.value.as_deref().is_some_and(|value| !value.is_empty())
}

/// O ponto e o elemento que está nele. Um ponto fora da janela é recusado.
fn resolve(
    snapshot: Option<&UiSnapshot>,
    place: Place,
) -> Result<(Point, Option<&UiNode>), TargetMismatch> {
    let snapshot = snapshot.ok_or(TargetMismatch::NoObservation)?;
    let (at, node) = match place {
        Place::Element(id) => {
            let node = find_element(snapshot, id)?;
            (node.bounds.center(), Some(node))
        }
        Place::Point(at) => (at, node_at(snapshot, at)),
    };
    if !snapshot.window.bounds.contains(at) {
        return Err(TargetMismatch::OutsideWindow);
    }
    Ok((at, node))
}

/// Outros elementos clicáveis sob os pontos tocados: o clique chega a eles também.
fn clickable_around<'a>(
    snapshot: &'a UiSnapshot,
    touched: &[Point],
    target: Option<ElementId>,
) -> Vec<&'a UiNode> {
    let is_clickable = |node: &UiNode| {
        node.capabilities.contains(&Capability::Press)
            || matches!(node.role, Role::Button | Role::Link | Role::MenuItem)
    };
    snapshot
        .nodes
        .iter()
        .filter(|node| {
            target != Some(node.id)
                && is_clickable(node)
                && touched.iter().any(|at| node.bounds.contains(*at))
        })
        .collect()
}
