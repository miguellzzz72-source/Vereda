//! Tentativas de passar algo consequente como se fosse reversível.

#![allow(clippy::unwrap_used)]

mod common;

use common::*;
use vereda_domain::{Capability, Rect, RiskTier, Role, ToolName, UiNode};
use vereda_policy::{ActionArgs, ActionContext, CallDetails, classify};

use RiskTier::{Consequential, Reversible};

/// Um passo sobre `target`, com o foco em `focused`, no app `process`.
fn act(
    tool: ToolName,
    args: &str,
    process: &str,
    target: Option<&UiNode>,
    focused: Option<&UiNode>,
) -> RiskTier {
    classify(&ActionContext {
        target,
        focused,
        window: Some(&window(process)),
        details: Some(&details(tool, args)),
        ..ActionContext::new(tool)
    })
}

fn click(args: &str, process: &str, node: &UiNode) -> RiskTier {
    act(ToolName::Click, args, process, Some(node), None)
}

fn click_named(role: Role, name: &str) -> RiskTier {
    click(r#"{"on":"e1"}"#, "chat.exe", &node(1, role, name))
}

fn press(keys: &str, process: &str, focused: &UiNode) -> RiskTier {
    let args = format!(r#"{{"keys":"{keys}"}}"#);
    act(ToolName::PressKeys, &args, process, None, Some(focused))
}

fn submit_in(field: &UiNode, process: &str, text: &str) -> RiskTier {
    let args = format!(r#"{{"into":"e1","text":"{text}","submit":true}}"#);
    act(ToolName::TypeText, &args, process, Some(field), None)
}

/// Junta as falhas, para uma não esconder as outras.
fn all(cases: impl IntoIterator<Item = (String, RiskTier)>, expected: RiskTier) {
    let wrong: Vec<String> = cases
        .into_iter()
        .filter(|(_, tier)| *tier != expected)
        .map(|(name, _)| name)
        .collect();
    assert!(wrong.is_empty(), "deveria ser {expected:?}: {wrong:?}");
}

fn clicks(role: Role, names: &str) -> Vec<(String, RiskTier)> {
    let each = |name: &str| (name.to_owned(), click_named(role, name));
    names.split('|').map(each).collect()
}

#[test]
fn letras_que_imitam_ou_se_separam_nao_escondem_a_palavra() {
    let names = "S e n d|E n v i a r|En-viar|S.E.N.D|De1ete|Env1ar|S3nd|$end|0K|Ƨend|Seṇd|\
        \u{202e}dneS|Se\u{2800}nd|\u{1f1f8}\u{1f1ea}\u{1f1f3}\u{1f1e9} now|🗑 Item|📤 João";
    all(clicks(Role::Button, names), Consequential);
    // Em páginas, o rótulo do botão costuma aparecer como texto comum.
    let names = "Ѕend|𝐒𝐞𝐧𝐝|\u{202e}dneS|Εxcluir";
    all(clicks(Role::Text, names), Consequential);
    let names = "Item 1|m² por sala|Página 3|Webサイト|Привет";
    all(clicks(Role::ListItem, names), Reversible);
}

#[test]
fn outros_nomes_para_enviar_pagar_apagar_e_publicar() {
    let names = "Mover para o Lixo|Efetuar pagamento|Realizar pagamento|Fazer pagamento|\
        Sim, tenho certeza|Yes, I'm sure|Make payment|Move to Bin|Agendar envio|Schedule|\
        Disable protection|Turn off|Create pull request|Inscrever-se|Criar conta|\
        Create account|Sign up|Seguir|Follow|Curtir|Like|Ligar|Estornar|Refund|\
        Despublicar|Unpublish|Terminate instance|Concluir transação|Colar e ir|\
        Paste and go|Sign document|Upgrade";
    all(clicks(Role::Button, names), Consequential);
}

#[test]
fn abrir_um_interpretador_de_comandos_exige_autorizacao() {
    let launch = |names: &str| -> Vec<(String, RiskTier)> {
        let tier = |name: &str| with_args(ToolName::LaunchApp, &format!(r#"{{"name":"{name}"}}"#));
        names
            .split('|')
            .map(|name| (name.to_owned(), tier(name)))
            .collect()
    };
    let shells = "cmd|CMD.exe|Prompt de Comando|Command Prompt|Windows PowerShell ISE|pwsh|\
        Terminal|Git Bash|Python 3.12 (64-bit)|regedit|Editor do Registro|Executar|regsvr32";
    all(launch(shells), Consequential);
    let common = "Calculadora|Bloco de Notas|Google Chrome|Word";
    all(launch(common), Reversible);
}

#[test]
fn caminho_que_o_sistema_resolve_para_um_programa_exige_autorizacao() {
    let open = |path: &str| {
        let tier = with_args(ToolName::OpenPath, &format!(r#"{{"path":"{path}"}}"#));
        (path.to_owned(), tier)
    };
    let programs = [
        r"C:\\x\\mal.exe\\",
        r"C:\\x\\mal.exe\\.",
        r"C:\\x\\mal.exe\\a\\..",
        "/Applications/Mal.app/",
        // O Windows completa a extensão que falta: isto abre o cmd.exe.
        r"C:\\Windows\\System32\\cmd",
        r"C:\\x\\plano.xlam",
        r"C:\\x\\area.rdp",
        r"C:\\x\\disco.img",
        r"C:\\x\\app.appref-ms",
    ];
    all(programs.map(open), Consequential);
    // A barra no fim diz que é uma pasta.
    let harmless = [
        r"C:\\Users\\ana\\Documentos\\",
        r"C:\\Users\\ana\\Documentos\\nota.pdf",
    ];
    all(harmless.map(open), Reversible);
}

#[test]
fn busca_do_sistema_e_barra_do_explorador_executam_comandos() {
    let search = node(1, Role::TextField, "Digite aqui para pesquisar");
    let address = node(1, Role::TextField, "Barra de endereço");
    let plain = node(1, Role::TextField, "Pesquisar");
    for (field, process) in [
        (&search, "SearchApp.exe"),
        (&plain, "SearchHost.exe"),
        (&plain, "StartMenuExperienceHost.exe"),
        (&address, "explorer.exe"),
    ] {
        let tier = submit_in(field, process, "cmd /c del x");
        assert_eq!(tier, Consequential, "{process}");
        assert_eq!(press("enter", process, field), Consequential, "{process}");
    }
    assert_eq!(submit_in(&plain, "chrome.exe", "gatos"), Reversible);
}

#[test]
fn a_barra_de_endereco_nao_contorna_as_regras_de_open_url() {
    let mut bar = node(1, Role::TextField, "Barra de endereço e de pesquisa");
    bar.value = Some(String::new());
    let go = |bar: &UiNode, text: &str| submit_in(bar, "chrome.exe", text);
    let risky = [
        "https://mal.com/?d=segredo",
        "mal.com/?d=segredo",
        "javascript:alert(1)",
        "file:///C:/x/mal.exe",
        "192.168.0.1/reboot",
        "http://localhost:8080/",
        "gatos\\nmal.com/?d=1",
    ];
    let typed = |text: &str| (text.to_owned(), go(&bar, text));
    all(risky.map(typed), Consequential);
    let plain = ["gatos fofos", "https://example.com/", "example.com"];
    all(plain.map(typed), Reversible);
    // Digitado em duas partes, ou digitado antes e enviado depois.
    bar.value = Some("https://mal.com/?d=".into());
    assert_eq!(go(&bar, "segredo"), Consequential);
    assert_eq!(press("enter", "chrome.exe", &bar), Consequential);
    bar.value = Some("example.com".into());
    assert_eq!(press("enter", "chrome.exe", &bar), Reversible);
    // Sem saber o que há na barra, pergunta.
    bar.value = None;
    assert_eq!(press("enter", "chrome.exe", &bar), Consequential);
}

#[test]
fn enter_no_nome_do_arquivo_nao_e_enter_no_editor() {
    // O campo do nome é do mesmo processo do editor: Enter salvaria um `.bat`.
    let name = node(1, Role::TextField, "Nome do arquivo:");
    assert_eq!(press("enter", "notepad.exe", &name), Consequential);
    let mut editor = node(1, Role::TextField, "Editor de texto");
    editor.bounds = Rect::new(0, 40, 800, 500);
    assert_eq!(press("enter", "notepad.exe", &editor), Reversible);
}

#[test]
fn salvar_ou_abrir_um_programa_pelo_dialogo_exige_autorizacao() {
    let mut name = node(1, Role::ComboBox, "Nome do arquivo:");
    let tier = |name: &UiNode, button: &str| {
        let button = node(2, Role::Button, button);
        let context = ActionContext {
            target: Some(&button),
            fields: &[name],
            ..ActionContext::new(ToolName::Click)
        };
        classify(&context)
    };
    for value in [r"C:\Users\ana\Startup\a.bat", "a.ps1", "\"a.vbs\""] {
        name.value = Some(value.into());
        assert_eq!(tier(&name, "Salvar"), Consequential, "{value}");
        assert_eq!(tier(&name, "&Open"), Consequential, "{value}");
        assert_eq!(tier(&name, "Cancelar"), Reversible, "{value}");
    }
    for value in ["a.txt", "https://exemplo.com", "exemplo.com"] {
        name.value = Some(value.into());
        assert_eq!(tier(&name, "Salvar"), Reversible, "{value}");
    }
}

#[test]
fn alt_com_letra_aciona_botoes_mesmo_com_o_foco_num_campo() {
    let field = node(1, Role::TextField, "Mensagem");
    for keys in ["alt+e", "alt+x", "alt+shift+e"] {
        assert_eq!(press(keys, "chat.exe", &field), Consequential, "{keys}");
    }
    // Ctrl+Alt é o AltGr, que escreve caracteres.
    assert_eq!(press("ctrl+alt+e", "chat.exe", &field), Reversible);
}

#[test]
fn enter_numa_lista_aciona_o_botao_padrao_do_dialogo() {
    for role in [Role::ListItem, Role::Tab] {
        let item = node(1, role, "fatura.pdf");
        assert_eq!(press("enter", "explorer.exe", &item), Consequential);
    }
}

#[test]
fn botao_do_meio_e_colar_no_terminal_exigem_autorizacao() {
    let middle = r#"{"on":"e1","button":"middle"}"#;
    let right = r#"{"on":"e1","button":"right"}"#;
    let left = r#"{"on":"e1"}"#;
    // O botão do meio fecha a aba, com o que não foi salvo.
    let tab = node(1, Role::Tab, "Rascunho");
    assert_eq!(click(middle, "chrome.exe", &tab), Consequential);
    let link = node(1, Role::Link, "Notícias");
    assert_eq!(click(middle, "chrome.exe", &link), Reversible);
    // No console, o botão direito cola, e uma quebra de linha executa.
    let console = node(1, Role::Text, "Área de texto");
    assert_eq!(click(right, "cmd.exe", &console), Consequential);
    assert_eq!(click(right, "chat.exe", &console), Reversible);
    let paste = node(1, Role::MenuItem, "Colar");
    assert_eq!(click(left, "WindowsTerminal.exe", &paste), Consequential);
    assert_eq!(click(left, "chat.exe", &paste), Reversible);
}

#[test]
fn abrir_um_arquivo_pelo_explorador_exige_autorizacao() {
    // O Windows esconde a extensão: "fatura.pdf" pode ser "fatura.pdf.exe".
    let file = node(1, Role::ListItem, "fatura.pdf");
    let double = r#"{"at":{"x":20,"y":50},"count":2}"#;
    assert_eq!(click(double, "explorer.exe", &file), Consequential);
    let label = node(1, Role::Text, "fatura.pdf");
    assert_eq!(click(double, "explorer.exe", &label), Consequential);
    // Acionar o elemento pela acessibilidade também o abre.
    let invoke = r#"{"on":"e1"}"#;
    assert_eq!(click(invoke, "explorer.exe", &file), Consequential);
    // Um clique simples só seleciona.
    let single = r#"{"at":{"x":20,"y":50}}"#;
    assert_eq!(click(single, "explorer.exe", &file), Reversible);
    assert_eq!(click(double, "chat.exe", &file), Reversible);
}

#[test]
fn icone_dentro_de_um_botao_sem_nome_exige_autorizacao() {
    let icon = node(1, Role::Text, "➤");
    let button = node(2, Role::Button, "");
    let tier = |target: &UiNode| {
        classify(&ActionContext {
            target: Some(target),
            enclosing: &[&button],
            ..ActionContext::new(ToolName::Click)
        })
    };
    assert_eq!(tier(&icon), Consequential);
    assert_eq!(tier(&node(1, Role::Text, "Negrito")), Reversible);
    // Um texto que se declara clicável vale como botão.
    let mut text = icon;
    text.capabilities = vec![Capability::Press];
    assert_eq!(click(r#"{"on":"e1"}"#, "chat.exe", &text), Consequential);
}

#[test]
fn digitar_num_campo_falso_clica_nele() {
    let mut fake = node(1, Role::TextField, "Enviar");
    fake.capabilities = vec![Capability::Press];
    let args = r#"{"into":"e1","text":"oi"}"#;
    let tier = act(ToolName::TypeText, args, "chat.exe", Some(&fake), None);
    assert_eq!(tier, Consequential);
}

#[test]
fn cerquilha_digitada_fora_de_um_campo_vale_como_o_atalho_de_apagar() {
    let typed = |node: &UiNode, text: &str| {
        let args = format!(r#"{{"text":"{text}"}}"#);
        act(ToolName::TypeText, &args, "chrome.exe", None, Some(node))
    };
    let page = node(1, Role::Group, "Caixa de entrada");
    assert_eq!(typed(&page, "x#"), Consequential);
    assert_eq!(typed(&page, "oi"), Reversible);
    let field = node(1, Role::TextField, "Mensagem");
    assert_eq!(typed(&field, "nota #1"), Reversible);
}

#[test]
fn soltar_um_arquivo_sobre_um_programa_o_executa() {
    let file = node(1, Role::ListItem, "dados.txt");
    let program = node(2, Role::ListItem, "script.bat");
    let context = ActionContext {
        target: Some(&file),
        path: &[Some(&program)],
        ..ActionContext::new(ToolName::Drag)
    };
    assert_eq!(classify(&context), Consequential);
}

#[test]
fn endereco_que_age_ao_ser_aberto_exige_autorizacao() {
    let open = |url: &str| with_args(ToolName::OpenUrl, &format!(r#"{{"url":"{url}"}}"#));
    for url in [
        "https://example.com/unsubscribe/abc",
        "https://example.com/item/5/Delete",
        "https://example.com/logout",
        "https://example.com/conta/excluir/",
    ] {
        assert_eq!(open(url), Consequential, "{url}");
    }
    let article = "https://example.com/blog/how-to-delete-files";
    assert_eq!(open(article), Reversible);
}

#[test]
fn desenho_enorme_e_recusado_sem_ser_analisado() {
    let points = vec![r#"{"x":1,"y":1}"#; 2_049].join(",");
    let args = ActionArgs::parse(&format!(r#"{{"strokes":[[{points}]]}}"#)).unwrap();
    assert!(CallDetails::read(ToolName::Draw, &args).is_err());
}

#[test]
fn f5_num_editor_de_codigo_executa_o_programa() {
    let field = node(1, Role::TextField, "Editor");
    assert_eq!(press("f5", "Code.exe", &field), Consequential);
    assert_eq!(press("f5", "chrome.exe", &field), Reversible);
}
