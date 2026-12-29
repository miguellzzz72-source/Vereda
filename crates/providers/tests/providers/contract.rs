//! Fluxo, prontidão, provedor de mentira, troca de provedor e mapa de estratégias.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use vereda_domain::{ProviderErrorKind, ProviderKind};
use vereda_providers::{
    FallbackAdapter, IsolationBreach, Limits, Message, ProviderAdapter, ProviderError,
    ProviderSpec, ReadinessCache, Screenshot, ScreenshotError, ScriptStep, ScriptedAdapter,
    ScriptedTurn, StopReason, TimeoutPhase, Turn, TurnEvent, turn_channel,
};

use crate::support::{ask, build, collect, eventually, png, say};

fn scripted(script: impl IntoIterator<Item = ScriptedTurn>) -> Arc<ScriptedAdapter> {
    Arc::new(ScriptedAdapter::new(ProviderKind::ClaudeCode, script))
}

#[tokio::test]
async fn cancelar_descarta_o_texto_em_transito() {
    let (mut sink, mut stream) = turn_channel(100);
    sink.text("já lido".into()).await.unwrap();
    assert!(matches!(
        stream.next().await,
        Some(Ok(TurnEvent::TextDelta(_)))
    ));
    sink.text("em trânsito".into()).await.unwrap();
    sink.cancel_token().cancel();
    assert_eq!(
        stream.next().await,
        Some(Ok(TurnEvent::Finished(StopReason::Cancelled)))
    );
    assert_eq!(stream.next().await, None);
}

#[tokio::test]
async fn fluxo_descartado_cancela_e_nao_trava_o_produtor() {
    let (mut sink, stream) = turn_channel(100_000);
    drop(stream);
    assert!(sink.cancel_token().is_cancelled());
    for _ in 0..200 {
        sink.text("x".into()).await.unwrap();
    }
}

#[tokio::test]
async fn resposta_tem_tamanho_maximo() {
    let (mut sink, _stream) = turn_channel(4);
    sink.text("1234".into()).await.unwrap();
    assert_eq!(sink.text("5".into()).await, Err(ProviderError::TooLarge));
}

#[tokio::test]
async fn produtor_que_some_vira_desconexao() {
    let (sink, stream) = turn_channel(4);
    drop(sink);
    assert_eq!(collect(stream).await.1, Err(ProviderError::Disconnected));
}

#[test]
fn debug_nao_mostra_conteudo() {
    let turn =
        Turn::new("prompt privado", vec![Message::user("texto privado")]).with_screenshot(png());
    let shown = format!(
        "{turn:?} {:?}",
        TurnEvent::TextDelta("resposta privada".into())
    );
    assert!(!shown.contains("privad"), "{shown}");
}

#[test]
fn captura_confere_formato_e_tamanho() {
    assert_eq!(
        Screenshot::new(&b"GIF89a"[..]),
        Err(ScreenshotError::Format)
    );
    let mut big = b"\xff\xd8\xff".to_vec();
    big.resize(6 * 1024 * 1024, 0);
    assert_eq!(Screenshot::new(big), Err(ScreenshotError::TooLarge));
}

#[test]
fn erros_tem_classe_estavel() {
    let kinds = [
        (
            ProviderError::Timeout(TimeoutPhase::Stall),
            ProviderErrorKind::Timeout,
        ),
        (ProviderError::Auth, ProviderErrorKind::Auth),
        (ProviderError::Quota, ProviderErrorKind::Quota),
        (ProviderError::Disconnected, ProviderErrorKind::Disconnected),
        (ProviderError::Unavailable, ProviderErrorKind::Unknown),
        (
            ProviderError::Isolation(IsolationBreach::Tools),
            ProviderErrorKind::Unknown,
        ),
    ];
    for (error, kind) in kinds {
        assert_eq!(error.kind(), kind);
    }
}

/// Cache e contador de sondagens que demoram um pouco.
fn counted_probe(
    count: &Arc<AtomicUsize>,
    outcome: Result<(), ProviderError>,
) -> impl Fn() -> std::pin::Pin<Box<dyn Future<Output = Result<(), ProviderError>> + Send>> + use<>
{
    let count = Arc::clone(count);
    move || {
        count.fetch_add(1, Ordering::SeqCst);
        let outcome = outcome.clone();
        Box::pin(async move {
            tokio::time::sleep(Duration::from_millis(100)).await;
            outcome
        })
    }
}

#[tokio::test(start_paused = true)]
async fn sondagens_simultaneas_viram_uma_e_expiram() {
    let cache = ReadinessCache::new(Duration::from_secs(60), Duration::from_secs(3));
    let count = Arc::new(AtomicUsize::new(0));
    let probe = counted_probe(&count, Ok(()));
    let (a, b, c) = tokio::join!(cache.get(&probe), cache.get(&probe), cache.get(&probe));
    assert_eq!((a, b, c), (Ok(()), Ok(()), Ok(())));
    cache.get(&probe).await.unwrap();
    assert_eq!(count.load(Ordering::SeqCst), 1);
    tokio::time::sleep(Duration::from_secs(61)).await;
    cache.get(&probe).await.unwrap();
    assert_eq!(count.load(Ordering::SeqCst), 2);
}

#[tokio::test(start_paused = true)]
async fn falha_de_prontidao_e_lembrada_por_pouco_tempo() {
    let cache = ReadinessCache::new(Duration::from_secs(60), Duration::from_secs(3));
    let count = Arc::new(AtomicUsize::new(0));
    let probe = counted_probe(&count, Err(ProviderError::Auth));
    assert_eq!(cache.get(&probe).await, Err(ProviderError::Auth));
    assert_eq!(cache.get(&probe).await, Err(ProviderError::Auth));
    assert_eq!(count.load(Ordering::SeqCst), 1);
    tokio::time::sleep(Duration::from_secs(4)).await;
    assert_eq!(cache.get(&probe).await, Err(ProviderError::Auth));
    assert_eq!(count.load(Ordering::SeqCst), 2);
}

#[tokio::test(start_paused = true)]
async fn invalidar_no_meio_da_sondagem_obriga_a_sondar_de_novo() {
    let cache = Arc::new(ReadinessCache::new(
        Duration::from_secs(60),
        Duration::from_secs(3),
    ));
    let count = Arc::new(AtomicUsize::new(0));
    let old = counted_probe(&count, Err(ProviderError::Auth));
    let waiting = tokio::spawn({
        let cache = Arc::clone(&cache);
        async move { cache.get(old).await }
    });
    tokio::time::sleep(Duration::from_millis(50)).await;
    cache.invalidate();
    let new = counted_probe(&count, Ok(()));
    assert_eq!(cache.get(&new).await, Ok(()));
    // Quem esperava desde antes recebe o resultado da geração nova, não o antigo.
    assert_eq!(waiting.await.unwrap(), Ok(()));
    assert_eq!(count.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn quem_desiste_de_esperar_nao_interrompe_a_sondagem() {
    let cache = ReadinessCache::new(Duration::from_secs(60), Duration::from_secs(3));
    let count = Arc::new(AtomicUsize::new(0));
    let probe = counted_probe(&count, Ok(()));
    let gave_up = tokio::time::timeout(Duration::from_millis(5), cache.get(&probe)).await;
    assert!(gave_up.is_err());
    assert_eq!(cache.get(&probe).await, Ok(()));
    assert_eq!(count.load(Ordering::SeqCst), 1);
}

#[tokio::test(start_paused = true)]
async fn provedor_de_mentira_segue_o_roteiro_e_as_regras() {
    let mut slow = ScriptedTurn::text(["a"]);
    slow.steps.push(ScriptStep::Wait(Duration::from_secs(60)));
    let fake = scripted([
        ScriptedTurn::text(["{\"tool\"", ":\"wait\"}"]),
        slow,
        ScriptedTurn::text(["b"]).ending(Err(ProviderError::Quota)),
    ]);
    assert_eq!(
        say(&*fake, ask("1")).await,
        ("{\"tool\":\"wait\"}".into(), Ok(StopReason::Complete))
    );

    let mut stream = fake.send_turn(ask("2")).await.unwrap();
    assert!(matches!(
        stream.next().await,
        Some(Ok(TurnEvent::TextDelta(_)))
    ));
    assert_eq!(
        fake.send_turn(ask("x")).await.err(),
        Some(ProviderError::Busy)
    );
    fake.cancel_turn();
    assert_eq!(collect(stream).await.1, Ok(StopReason::Cancelled));

    assert_eq!(
        say(&*fake, ask("3")).await,
        ("b".into(), Err(ProviderError::Quota))
    );
    assert_eq!(
        say(&*fake, ask("4")).await.1,
        Err(ProviderError::Disconnected)
    );
    assert_eq!(fake.turns().len(), 4);

    fake.set_readiness(Some(ProviderError::Auth));
    assert_eq!(fake.readiness().await, Err(ProviderError::Auth));
    fake.shutdown().await;
    assert_eq!(fake.readiness().await, Err(ProviderError::Closed));
    assert_eq!(
        fake.send_turn(ask("5")).await.err(),
        Some(ProviderError::Closed)
    );
}

#[tokio::test]
async fn conversa_precisa_terminar_no_usuario() {
    let fake = scripted([]);
    for messages in [vec![], vec![Message::user("a"), Message::assistant("b")]] {
        let refused = fake.send_turn(Turn::new("s", messages)).await.err();
        assert!(matches!(refused, Some(ProviderError::InvalidConfig(_))));
    }
}

fn pair(primary: &Arc<ScriptedAdapter>, secondary: &Arc<ScriptedAdapter>) -> FallbackAdapter {
    let (primary, secondary) = (Arc::clone(primary), Arc::clone(secondary));
    FallbackAdapter::new(primary, secondary, &Limits::default())
}

#[tokio::test]
async fn reserva_assume_se_o_principal_falha_antes_do_texto() {
    let primary = scripted([ScriptedTurn::failure(ProviderError::Quota)]);
    let secondary = scripted([ScriptedTurn::text(["ok"])]);
    let both = pair(&primary, &secondary);
    assert_eq!(
        say(&both, ask("oi")).await,
        ("ok".into(), Ok(StopReason::Complete))
    );
    assert_eq!(secondary.turns(), [ask("oi")]);
}

#[tokio::test]
async fn reserva_nao_assume_depois_do_primeiro_texto() {
    let primary =
        scripted([ScriptedTurn::text(["passo"]).ending(Err(ProviderError::Disconnected))]);
    let secondary = scripted([ScriptedTurn::text(["repetido"])]);
    let both = pair(&primary, &secondary);
    assert_eq!(
        say(&both, ask("oi")).await,
        ("passo".into(), Err(ProviderError::Disconnected))
    );
    assert!(secondary.turns().is_empty());
}

#[tokio::test]
async fn conta_e_isolamento_nunca_trocam_de_provedor() {
    for error in [
        ProviderError::Auth,
        ProviderError::Isolation(IsolationBreach::Tools),
        ProviderError::Unknown { status: Some(400) },
        ProviderError::TooLarge,
    ] {
        let primary = scripted([ScriptedTurn::failure(error.clone())]);
        let secondary = scripted([ScriptedTurn::text(["x"])]);
        assert_eq!(
            say(&pair(&primary, &secondary), ask("oi")).await.1,
            Err(error)
        );
        assert!(secondary.turns().is_empty());
    }
}

#[tokio::test]
async fn com_os_dois_fora_vale_o_erro_do_principal() {
    let primary = scripted([ScriptedTurn::failure(ProviderError::Quota)]);
    let secondary = scripted([ScriptedTurn::failure(ProviderError::Unavailable)]);
    let both = pair(&primary, &secondary);
    assert_eq!(say(&both, ask("oi")).await.1, Err(ProviderError::Quota));
}

#[tokio::test(start_paused = true)]
async fn cancelar_a_troca_cancela_os_dois_e_libera_o_proximo_turno() {
    let mut slow = ScriptedTurn::text(Vec::<String>::new());
    slow.steps.push(ScriptStep::Wait(Duration::from_secs(600)));
    let primary = scripted([slow, ScriptedTurn::text(["segundo"])]);
    let secondary = scripted([]);
    let both = pair(&primary, &secondary);
    let stream = both.send_turn(ask("1")).await.unwrap();
    eventually("o principal recebeu o turno", || {
        !primary.turns().is_empty()
    })
    .await;
    both.cancel_turn();
    let next = both.send_turn(ask("2")).await.unwrap();
    assert_eq!(collect(stream).await.1, Ok(StopReason::Cancelled));
    assert_eq!(collect(next).await.0, "segundo");
    assert!(secondary.turns().is_empty());
}

#[test]
fn familias_adiadas_devolvem_erro_tipado() {
    for kind in [
        ProviderKind::Antigravity,
        ProviderKind::Cursor,
        ProviderKind::Grok,
        ProviderKind::Kiro,
        ProviderKind::Pi,
        ProviderKind::Freebuff,
    ] {
        assert_eq!(
            build(&ProviderSpec::new(kind)).err(),
            Some(ProviderError::NotSupported(kind))
        );
    }
}
