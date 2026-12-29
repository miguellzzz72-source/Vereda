//! O nível de risco só sobe, e na dúvida pergunta.

#![allow(clippy::unwrap_used)]

mod common;

use common::*;
use proptest::prelude::*;
use vereda_domain::{Capability, Rect, RiskTier, Role, ToolName, UiNode, WindowInfo};
use vereda_policy::{
    ActionContext, CallDetails, RiskReason, RuleSet, WindowOperation, baseline_tier, classify,
};

use RiskTier::{Consequential, ReadOnly, Reversible};

fn click(node: &UiNode) -> RiskTier {
    classify(&ActionContext {
        target: Some(node),
        ..ActionContext::new(ToolName::Click)
    })
}

fn click_named(role: Role, name: &str) -> RiskTier {
    click(&node(1, role, name))
}

fn keys_in(hotkey: &str, focused: Option<&UiNode>, window: Option<&WindowInfo>) -> RiskTier {
    classify(&ActionContext {
        details: Some(&CallDetails {
            hotkey: Some(hotkey.parse().unwrap()),
            ..CallDetails::default()
        }),
        focused,
        window,
        ..ActionContext::new(ToolName::PressKeys)
    })
}

fn keys(hotkey: &str, role: Role, name: &str) -> RiskTier {
    let chat = window("chat.exe");
    keys_in(hotkey, Some(&node(1, role, name)), Some(&chat))
}

#[test]
fn toda_ferramenta_tem_um_nivel_basico() {
    let of = |tier| -> Vec<ToolName> {
        let all = ToolName::ALL.iter().copied();
        all.filter(|tool| baseline_tier(*tool) == tier).collect()
    };
    assert_eq!(
        of(ReadOnly),
        [
            ToolName::ReadClipboard,
            ToolName::ListFiles,
            ToolName::ListWindows,
            ToolName::ListTabs,
            ToolName::CaptureScreen,
            ToolName::CaptureRegion,
            ToolName::Wait,
            ToolName::Inspect,
            ToolName::Finish,
        ]
    );
    let covered = of(ReadOnly).len() + of(Reversible).len() + of(Consequential).len();
    assert_eq!(covered, ToolName::ALL.len());
}

#[test]
fn as_regras_embutidas_sao_validas() {
    RuleSet::builtin().unwrap();
}

#[test]
fn botoes_que_enviam_publicam_pagam_ou_apagam_exigem_autorizacao() {
    let names = "Enviar|ENVIAR|Enviar mensagem|Enviar (Ctrl+Enter)|Publicar|Postar|Pagar|\
        Pagar R$ 120,00|Pagar agora|Finalizar compra|Comprar|Excluir|Apagar|Deletar|Remover|\
        Mover para a lixeira|Transferir|Confirmar|Sim|OK|Aceitar|Não salvar|Fazer pedido|\
        Desinstalar|Autorizar|Fechar|Send|Send now|Publish|Post|Pay|Pay now|Place order|Buy now|\
        Delete|Delete account|Remove|Submit|Don't save|Don’t save|Discard|Transfer|Yes|\
        Uninstall|Close|×|X";
    for name in names.split('|') {
        assert_eq!(click_named(Role::Button, name), Consequential, "{name}");
    }
}

#[test]
fn botoes_comuns_nao_pedem_autorizacao() {
    let names = "Cancelar|Cancel|Voltar|Back|Negrito|Bold|Configurações|Settings|Pesquisar|\
        Search|Novo documento|Abrir|Open|Salvar|Save|Ajuda|Página inicial|Próximo|Avançar|\
        Continuar|Continue|Next|Entrar|Baixar|Download|Editar|Edit|Copiar|Copy|Imprimir|Print|\
        Mais opções|More options|Filtrar|Ordenar por|Sort by|Exportar|Export|Inserir tabela|\
        Reproduzir|Play|Playlist 1|Zoom 150%|50%|Slide 1 de 10|Selecionar tudo|Select all|\
        Histórico|History|Atualizar|Refresh|Desfazer|Undo|Fonte Arial 14|H1|Seção 3.1|\
        A R I A L|Mostrar 25 itens|Go to page 10|Straße|Größe";
    for name in names.split('|') {
        assert_eq!(click_named(Role::Button, name), Reversible, "{name}");
    }
}

#[test]
fn a_comparacao_e_por_palavra_inteira() {
    // Outra palavra que só começa igual não conta.
    for name in "Sender name|Enviados|Payload|Postal code|Remetente|Deleted items".split('|') {
        assert_eq!(click_named(Role::Button, name), Reversible, "{name}");
    }
    // A palavra inteira conta mesmo quando o sentido é inofensivo: melhor perguntar.
    for name in ["Delete filter", "Remover filtro", "Clear all filters"] {
        assert_eq!(click_named(Role::Button, name), Consequential, "{name}");
    }
}

#[test]
fn acento_caixa_e_disfarces_simples_nao_escondem_a_palavra() {
    let names = "não salvar|NAO SALVAR|Na\u{303}o salvar|&Enviar|En&viar|Salvar&Enviar|\
        Se\u{200b}nd|Ｓｅｎｄ|btnDelete|deleteButton|delete_account|Enviar2|  Enviar\u{a0}";
    for name in names.split('|') {
        assert_eq!(click_named(Role::Button, name), Consequential, "{name:?}");
    }
}

#[test]
fn controle_sem_nome_legivel_exige_autorizacao() {
    for name in "|   |➤|🗑|\u{e8b9}|Удалить|Ѕend|送信|𝐒𝐞𝐧𝐝".split('|') {
        assert_eq!(click_named(Role::Button, name), Consequential, "{name:?}");
        assert_eq!(click_named(Role::Image, name), Consequential, "{name:?}");
    }
}

#[test]
fn clique_sem_alvo_conhecido_exige_autorizacao() {
    assert_eq!(
        classify(&ActionContext::new(ToolName::Click)),
        Consequential
    );
    // Só o fundo da janela: pode haver ali um botão que a acessibilidade não vê.
    assert_eq!(click_named(Role::Window, "Chat"), Consequential);
    assert_eq!(click_named(Role::Group, "Conversa"), Consequential);
    let mut document = node(1, Role::Other, "Documento");
    document.capabilities.clear();
    assert_eq!(click(&document), Consequential);
    // Um grupo que se declara clicável vale como botão.
    let mut group = node(1, Role::Group, "Abrir conversa");
    group.capabilities = vec![Capability::Press];
    assert_eq!(click(&group), Reversible);
    group.name = "Enviar".into();
    assert_eq!(click(&group), Consequential);
}

#[test]
fn em_itens_de_conteudo_a_palavra_so_conta_no_inicio() {
    let item = |name| click_named(Role::ListItem, name);
    assert_eq!(item("João: pode enviar a nota?"), Reversible);
    assert_eq!(item("Excluir conversa"), Consequential);
    assert_eq!(item(""), Reversible);
    assert_eq!(item("instalador.exe"), Consequential);
    assert_eq!(click_named(Role::Text, "Enviar"), Consequential);
}

#[test]
fn clicar_num_campo_de_texto_so_da_foco() {
    let name = "Enviar mensagem para Ana";
    assert_eq!(click_named(Role::TextField, name), Reversible);
    // Sem aceitar texto, não é um campo de verdade.
    let mut fake = node(1, Role::TextField, "Enviar");
    fake.capabilities = vec![Capability::Press];
    assert_eq!(click(&fake), Consequential);
}

#[test]
fn o_botao_que_contem_o_alvo_tambem_conta() {
    let label = node(1, Role::Text, "agora");
    let button = node(2, Role::Button, "Enviar");
    let context = ActionContext {
        target: Some(&label),
        enclosing: &[&button],
        ..ActionContext::new(ToolName::Click)
    };
    assert_eq!(classify(&context), Consequential);
}

#[test]
fn enter_envia_salvo_em_campos_conhecidos() {
    let field = |hotkey, name| keys(hotkey, Role::TextField, name);
    for hotkey in [
        "enter",
        "shift+enter",
        "ctrl+enter",
        "meta+enter",
        "alt+enter",
    ] {
        assert_eq!(field(hotkey, "Mensagem"), Consequential, "{hotkey}");
    }
    assert_eq!(field("enter", ""), Consequential);
    assert_eq!(keys("enter", Role::Group, "Documento"), Consequential);
    let chat = window("chat.exe");
    assert_eq!(keys_in("enter", None, Some(&chat)), Consequential);

    for name in ["Pesquisar", "Search"] {
        assert_eq!(field("enter", name), Reversible, "{name}");
    }
    let mut bar = node(1, Role::TextField, "Barra de endereço e de pesquisa");
    bar.value = Some("gatos".into());
    assert_eq!(keys_in("enter", Some(&bar), Some(&chat)), Reversible);
    // Só o nome inteiro libera, só o Enter simples e só com janela conhecida.
    assert_eq!(field("enter", "Pesquisar e enviar"), Consequential);
    assert_eq!(field("ctrl+enter", "Pesquisar"), Consequential);
    let search = node(1, Role::TextField, "Pesquisar");
    assert_eq!(keys_in("enter", Some(&search), None), Consequential);
}

#[test]
fn enter_num_editor_de_texto_so_quebra_a_linha() {
    let notepad = window("Notepad.exe");
    let press = |hotkey, node: &UiNode| keys_in(hotkey, Some(node), Some(&notepad));
    let mut field = node(1, Role::TextField, "Editor de texto");
    field.bounds = Rect::new(0, 40, 800, 500);
    assert_eq!(press("enter", &field), Reversible);
    assert_eq!(press("ctrl+enter", &field), Consequential);
    let button = node(2, Role::Button, "Excluir");
    assert_eq!(press("enter", &button), Consequential);
}

#[test]
fn enter_e_espaco_acionam_o_controle_com_foco() {
    for hotkey in ["enter", "space"] {
        assert_eq!(keys(hotkey, Role::Button, "Cancelar"), Reversible);
        assert_eq!(keys(hotkey, Role::Button, "Enviar"), Consequential);
        assert_eq!(keys(hotkey, Role::Button, ""), Consequential);
    }
    assert_eq!(keys("space", Role::TextField, "Mensagem"), Reversible);
    assert_eq!(keys("space", Role::Window, "Vídeo"), Reversible);
    assert_eq!(keys_in("space", None, None), Consequential);
    // Numa caixa de seleção, Enter envia o formulário.
    assert_eq!(keys("enter", Role::CheckBox, "Lembrar"), Consequential);
    assert_eq!(keys("space", Role::CheckBox, "Lembrar"), Reversible);
}

#[test]
fn apagar_com_o_teclado_so_e_livre_ao_editar_texto() {
    for hotkey in ["delete", "shift+delete", "backspace", "ctrl+d"] {
        let on = |role, name| keys(hotkey, role, name);
        assert_eq!(on(Role::ListItem, "foto.png"), Consequential, "{hotkey}");
        assert_eq!(keys_in(hotkey, None, None), Consequential, "{hotkey}");
        assert_eq!(on(Role::TextField, "Mensagem"), Reversible, "{hotkey}");
    }
}

#[test]
fn fechar_janelas_e_abas_exige_autorizacao() {
    let hotkeys = "alt+f4|ctrl+w|ctrl+f4|ctrl+shift+w|ctrl+q|meta+q|meta+w";
    for hotkey in hotkeys.split('|') {
        let tier = keys(hotkey, Role::TextField, "Mensagem");
        assert_eq!(tier, Consequential, "{hotkey}");
    }
    let control = |window_operation| {
        classify(&ActionContext {
            details: Some(&CallDetails {
                window_operation,
                ..CallDetails::default()
            }),
            ..ActionContext::new(ToolName::ControlWindow)
        })
    };
    assert_eq!(control(Some(WindowOperation::Close)), Consequential);
    assert_eq!(control(None), Consequential);
    assert_eq!(control(Some(WindowOperation::Minimize)), Reversible);
}

#[test]
fn atalhos_comuns_sao_livres() {
    for hotkey in "ctrl+c|ctrl+z|ctrl+a|ctrl+s|tab|escape|down|f5|a".split('|') {
        let tier = keys(hotkey, Role::TextField, "Mensagem");
        assert_eq!(tier, Reversible, "{hotkey}");
    }
}

#[test]
fn colar_num_terminal_exige_autorizacao() {
    let field = node(1, Role::TextField, "Terminal");
    let paste = |window: Option<&WindowInfo>| keys_in("ctrl+v", Some(&field), window);
    let terminal = window("WindowsTerminal.exe");
    assert_eq!(paste(Some(&terminal)), Consequential);
    assert_eq!(paste(Some(&window("chat.exe"))), Reversible);
    // App desconhecido pode ser um terminal.
    assert_eq!(paste(None), Consequential);
}

#[test]
fn letra_solta_pode_acionar_um_botao_de_dialogo() {
    assert_eq!(keys("s", Role::Button, "Não"), Consequential);
    assert_eq!(keys("alt+s", Role::Button, "Não"), Consequential);
    assert_eq!(keys_in("s", None, None), Consequential);
    assert_eq!(keys("s", Role::Group, "Jogo"), Reversible);
}

#[test]
fn tecla_desconhecida_exige_autorizacao() {
    for tool in [ToolName::PressKeys, ToolName::HoldKey] {
        assert_eq!(classify(&ActionContext::new(tool)), Consequential);
    }
}

#[test]
fn digitar_quebra_de_linha_vale_como_enter() {
    let typed = |json: &str, role, name| {
        classify(&ActionContext {
            target: Some(&node(1, role, name)),
            window: Some(&window("chat.exe")),
            details: Some(&details(ToolName::TypeText, json)),
            ..ActionContext::new(ToolName::TypeText)
        })
    };
    let message = |json| typed(json, Role::TextField, "Mensagem");
    assert_eq!(message(r#"{"text":"oi"}"#), Reversible);
    assert_eq!(message(r#"{"text":"oi\n"}"#), Consequential);
    assert_eq!(message(r#"{"text":"oi\r"}"#), Consequential);
    // Tab leva o foco ao botão e o espaço o aciona.
    assert_eq!(message(r#"{"text":"oi\t "}"#), Consequential);
    assert_eq!(message(r#"{"text":"oi","submit":true}"#), Consequential);
    let search = typed(r#"{"text":"gatos\n"}"#, Role::TextField, "Pesquisar");
    assert_eq!(search, Reversible);
    // Letras digitadas fora de um campo viram atalhos.
    let stray = typed(r#"{"text":"sim"}"#, Role::Button, "Não");
    assert_eq!(stray, Consequential);
    let nowhere = with_args(ToolName::TypeText, r#"{"text":"oi"}"#);
    assert_eq!(nowhere, Consequential);
}

#[test]
fn arrastar_para_a_lixeira_exige_autorizacao() {
    let file = node(1, Role::ListItem, "foto.png");
    let trash = node(2, Role::ListItem, "Lixeira");
    let folder = node(3, Role::ListItem, "Fotos");
    let drag = |path: &[Option<&UiNode>]| {
        classify(&ActionContext {
            target: Some(&file),
            path,
            ..ActionContext::new(ToolName::Drag)
        })
    };
    assert_eq!(drag(&[Some(&folder)]), Reversible);
    assert_eq!(drag(&[Some(&trash)]), Consequential);
    assert_eq!(drag(&[None]), Consequential);
    assert_eq!(drag(&[]), Consequential);
    // Num traço, qualquer ponto do caminho conta.
    assert_eq!(drag(&[Some(&folder), Some(&trash)]), Consequential);
    // Só o fundo da janela não diz o que há ali.
    let background = node(4, Role::Group, "Área");
    assert_eq!(drag(&[Some(&background)]), Consequential);
}

#[test]
fn arrastar_sobre_um_botao_vale_como_clique() {
    for tool in [ToolName::Drag, ToolName::Draw] {
        let tier = |role, name| {
            let node = node(1, role, name);
            classify(&ActionContext {
                target: Some(&node),
                path: &[Some(&node)],
                ..ActionContext::new(tool)
            })
        };
        assert_eq!(tier(Role::Button, "Enviar"), Consequential);
        assert_eq!(tier(Role::Button, "➤"), Consequential);
        assert_eq!(tier(Role::Image, ""), Reversible);
    }
}

#[test]
fn a_dica_do_modelo_so_sobe_o_nivel() {
    let hinted = |name, hint| {
        classify(&ActionContext {
            target: Some(&node(1, Role::Button, name)),
            hint: Some(hint),
            ..ActionContext::new(ToolName::Click)
        })
    };
    assert_eq!(hinted("Enviar", ReadOnly), Consequential);
    assert_eq!(hinted("Negrito", Consequential), Consequential);
    assert_eq!(hinted("Negrito", ReadOnly), Reversible);
}

#[test]
fn o_motivo_aponta_a_regra() {
    let send = node(1, Role::Button, "Enviar");
    let context = ActionContext {
        target: Some(&send),
        ..ActionContext::new(ToolName::Click)
    };
    let reasons = RuleSet::builtin().unwrap().assess(&context).reasons;
    assert!(
        matches!(&reasons[..], [RiskReason::Label { rule }] if rule == "pt.enviar"),
        "{reasons:?}"
    );
}

#[test]
fn o_usuario_acrescenta_regras_sem_perder_as_embutidas() {
    let builtin = RuleSet::builtin().unwrap();
    let rules = builtin
        .clone()
        .with_user_rules(
            r#"{"labels":[{"id":"meu.apagar","tier":"consequential","phrases":["Löschen"]}],
                "submit_exempt_fields":["Filtro"]}"#,
        )
        .unwrap();
    let tier = |rules: &RuleSet, name: &str| {
        rules.classify(&ActionContext {
            target: Some(&node(1, Role::Button, name)),
            ..ActionContext::new(ToolName::Click)
        })
    };
    assert_eq!(tier(&builtin, "Löschen"), Reversible);
    assert_eq!(tier(&rules, "LOSCHEN"), Consequential);
    assert_eq!(tier(&rules, "Enviar"), Consequential);
}

#[test]
fn regra_malformada_e_recusada_em_vez_de_ignorada() {
    let builtin = RuleSet::builtin().unwrap();
    for text in [
        "",
        r#"{"lables":[]}"#,
        r#"{"labels":[{"id":"a","tier":"consequential","phrases":["➤"]}]}"#,
        r#"{"labels":[{"id":"a","tier":"consequential","phrases":[]}]}"#,
        r#"{"hotkeys":[{"id":"a","tier":"consequential","keys":["ctrl+nada"]}]}"#,
        r#"{"submit_exempt_fields":[""]}"#,
        r#"{"submit_exempt_apps":[" "]}"#,
    ] {
        assert!(builtin.clone().with_user_rules(text).is_err(), "{text}");
    }
}

#[test]
fn o_debug_do_contexto_nao_mostra_texto_da_tela() {
    let mut field = node(1, Role::TextField, "Mensagem para Ana");
    field.value = Some("segredo".into());
    let typing = details(ToolName::TypeText, r#"{"text":"senha123"}"#);
    let context = ActionContext {
        target: Some(&field),
        focused: Some(&field),
        details: Some(&typing),
        ..ActionContext::new(ToolName::TypeText)
    };
    let debug = format!("{context:?}");
    for hidden in ["segredo", "senha123", "Ana"] {
        assert!(!debug.contains(hidden), "{debug}");
    }
}

const ROLES: &[Role] = &[
    Role::Button,
    Role::TextField,
    Role::ListItem,
    Role::Group,
    Role::Other,
];

proptest! {
    /// Nenhum nome de elemento e nenhuma dica baixam o nível básico.
    #[test]
    fn a_classificacao_nunca_fica_abaixo_do_basico(
        tool in proptest::sample::select(ToolName::ALL),
        name in ".{0,24}",
        role in proptest::sample::select(ROLES),
        hint in proptest::option::of(proptest::sample::select(
            vec![ReadOnly, Reversible, Consequential],
        )),
    ) {
        let node = node(1, role, &name);
        let context = ActionContext {
            target: Some(&node),
            focused: Some(&node),
            hint,
            ..ActionContext::new(tool)
        };
        let tier = classify(&context);
        prop_assert!(tier >= baseline_tier(tool));
        prop_assert!(tier >= hint.unwrap_or(ReadOnly));
        let unhinted = classify(&ActionContext { hint: None, ..context });
        prop_assert!(tier >= unhinted);
    }

    /// Cercar a palavra com outras não a esconde num botão.
    #[test]
    fn palavra_perigosa_e_achada_em_qualquer_posicao(
        before in "[a-z]{0,8}",
        after in "[a-z]{0,8}",
        word in proptest::sample::select(vec!["Enviar", "Excluir", "Pay", "Delete"]),
    ) {
        let name = format!("{before} {word} {after}");
        prop_assert_eq!(click_named(Role::Button, &name), Consequential);
    }
}
