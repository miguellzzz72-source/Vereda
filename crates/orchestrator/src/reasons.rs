//! Motivos de risco em palavras.

use vereda_policy::RiskReason;

/// Sem braço curinga: um motivo novo não compila sem uma frase para a pessoa.
pub(crate) fn reason_text(reason: &RiskReason) -> String {
    match reason {
        RiskReason::ModelHint => "pode enviar, fechar ou executar algo".into(),
        RiskReason::Label { rule } => format!("o nome do botão indica uma ação séria ({rule})"),
        RiskReason::Shortcut { rule } => format!("o atalho faz uma ação séria ({rule})"),
        RiskReason::UnlabeledControl => "o botão não tem nome".into(),
        RiskReason::UnreadableLabel => "o nome do botão usa letras que podem enganar".into(),
        RiskReason::PointerShortcut => "este botão do mouse pode colar ou fechar algo".into(),
        RiskReason::UnknownTarget => "não se sabe o que receberá a ação".into(),
        RiskReason::MaySubmit => "pode enviar o que foi escrito".into(),
        RiskReason::StrayTyping => "digitar fora de um campo pode acionar atalhos".into(),
        RiskReason::ClosesWindow => "fechar a janela pode perder o que não foi salvo".into(),
        RiskReason::RunsProgram => "executa um programa".into(),
        RiskReason::LocalAddress => "o endereço é desta máquina ou da rede local".into(),
        RiskReason::ActsWhenOpened => "só abrir este endereço já executa uma ação".into(),
        RiskReason::DataInUrl => "o endereço leva dados para quem o recebe".into(),
        RiskReason::SensitivePath => "o caminho costuma guardar senhas ou chaves".into(),
        RiskReason::NetworkPath => "o caminho é de outra máquina da rede".into(),
        RiskReason::AttachesFiles => "colar pode anexar ou enviar os arquivos".into(),
        RiskReason::MissingDetail => "faltam detalhes para saber o que a ação faz".into(),
    }
}
