//! O que o modelo lê sobre cada ferramenta.
//!
//! Os testes comparam esta tabela com as próprias ferramentas: um argumento novo,
//! renomeado ou que deixou de ser obrigatório derruba a suíte.

use std::fmt::Write;

use vereda_domain::ToolName;

use crate::gate::Scope;

/// Um argumento, como o modelo o vê.
#[derive(Debug)]
pub struct ArgDoc {
    pub name: &'static str,
    pub required: bool,
    pub about: &'static str,
}

/// Uma ferramenta, como o modelo a vê.
#[derive(Debug)]
pub struct ToolDoc {
    pub tool: ToolName,
    pub about: &'static str,
    pub args: &'static [ArgDoc],
    /// Argumentos completos e válidos; o primeiro aparece no prompt.
    pub examples: &'static [&'static str],
}

const fn must(name: &'static str, about: &'static str) -> ArgDoc {
    ArgDoc {
        name,
        required: true,
        about,
    }
}

const fn may(name: &'static str, about: &'static str) -> ArgDoc {
    ArgDoc {
        name,
        required: false,
        about,
    }
}

const ELEMENT: &str = "elemento da TELA, como \"e12\"";
const POINT: &str = "ponto da tela, {\"x\":0,\"y\":0}; só quando não há elemento";

/// Todas as ferramentas.
pub const TOOLS: &[ToolDoc] = &[
    ToolDoc {
        tool: ToolName::Click,
        about: "Clica. Informe `on` ou `at`, nunca os dois.",
        args: &[
            may("on", ELEMENT),
            may("at", POINT),
            may("button", "\"left\" (padrão), \"right\" ou \"middle\""),
            may("count", "1 a 3 cliques; 1 é o padrão"),
        ],
        examples: &[
            r#"{"on":"e12"}"#,
            r#"{"at":{"x":10,"y":20},"button":"right","count":3}"#,
        ],
    },
    ToolDoc {
        tool: ToolName::TypeText,
        about: "Digita texto, acrescentando ao que já está no campo. Prefira dizer o campo em `into`.",
        args: &[
            may("into", "campo da TELA; sem ele, digita onde está o foco"),
            must("text", "1 a 20000 caracteres; \\n pode enviar a mensagem"),
            may("submit", "true aperta Enter no fim"),
            may(
                "replace",
                "true troca o que está no campo `into`, em vez de acrescentar",
            ),
        ],
        examples: &[
            r#"{"into":"e3","text":"bom dia"}"#,
            r#"{"into":"e3","text":"bom dia","replace":true}"#,
            r#"{"text":"clima","submit":true}"#,
        ],
    },
    ToolDoc {
        tool: ToolName::SetToggle,
        about: "Deixa uma caixa ou chave ligada ou desligada.",
        args: &[
            must("on", ELEMENT),
            must("checked", "true ou false, como deve ficar"),
        ],
        examples: &[r#"{"on":"e5","checked":true}"#],
    },
    ToolDoc {
        tool: ToolName::SelectOption,
        about: "Seleciona um item de lista, aba ou opção que aceite seleção.",
        args: &[must("on", ELEMENT)],
        examples: &[r#"{"on":"e8"}"#],
    },
    ToolDoc {
        tool: ToolName::PressKeys,
        about: "Aperta uma tecla ou um atalho na janela da frente.",
        args: &[
            must(
                "keys",
                "modificadores ctrl, alt, shift, meta e uma tecla, com +",
            ),
            may(
                "repeat",
                "1 a 20; não vale para Enter, Escape nem atalhos com modificador",
            ),
        ],
        examples: &[r#"{"keys":"ctrl+a"}"#, r#"{"keys":"down","repeat":20}"#],
    },
    ToolDoc {
        tool: ToolName::HoldKey,
        about: "Segura uma única tecla por um tempo.",
        args: &[
            must("key", "uma tecla, sem combinação"),
            must("ms", "20 a 5000 milissegundos"),
        ],
        examples: &[
            r#"{"key":"right","ms":400}"#,
            r#"{"key":"shift","ms":5000}"#,
        ],
    },
    ToolDoc {
        tool: ToolName::Scroll,
        about: "Rola a janela, ou o lugar indicado. Informe `dx` ou `dy`.",
        args: &[
            may("on", ELEMENT),
            may("at", POINT),
            may("dx", "-50 a 50 passos; positivo vai para a direita"),
            may("dy", "-50 a 50 passos; positivo vai para baixo"),
        ],
        examples: &[
            r#"{"dy":5}"#,
            r#"{"on":"e4","dx":-50}"#,
            r#"{"at":{"x":1,"y":2},"dy":50}"#,
        ],
    },
    ToolDoc {
        tool: ToolName::Drag,
        about: "Arrasta de um lugar a outro. Cada ponta tem `on` ou `at`.",
        args: &[
            must("from", "{\"on\":\"e1\"} ou {\"at\":{\"x\":0,\"y\":0}}"),
            must("to", "no mesmo formato"),
            may("button", "\"left\" (padrão), \"right\" ou \"middle\""),
        ],
        examples: &[
            r#"{"from":{"on":"e2"},"to":{"at":{"x":300,"y":80}}}"#,
            r#"{"from":{"on":"e2"},"to":{"on":"e3"},"button":"left"}"#,
        ],
    },
    ToolDoc {
        tool: ToolName::Draw,
        about: "Desenha traços à mão livre com o botão esquerdo, dentro da janela da frente.",
        args: &[must(
            "strokes",
            "1 a 64 traços; cada um é uma lista de 2 ou mais pontos {\"x\",\"y\"}, 2048 no total",
        )],
        examples: &[r#"{"strokes":[[{"x":10,"y":10},{"x":40,"y":40}]]}"#],
    },
    ToolDoc {
        tool: ToolName::ReadClipboard,
        about: "Lê o texto da área de transferência.",
        args: &[may("max_chars", "1 a 20000; 4000 é o padrão")],
        examples: &["{}", r#"{"max_chars":20000}"#],
    },
    ToolDoc {
        tool: ToolName::WriteClipboard,
        about: "Copia um texto e, se pedido, cola na janela da frente. Bom para textos longos.",
        args: &[
            must("text", "1 a 100000 caracteres"),
            may("paste", "true cola em seguida"),
        ],
        examples: &[
            r#"{"text":"relatório"}"#,
            r#"{"text":"relatório","paste":true}"#,
        ],
    },
    ToolDoc {
        tool: ToolName::CopyFiles,
        about: "Copia arquivos e, se pedido, cola na janela da frente.",
        args: &[
            must("paths", "1 a 50 caminhos absolutos"),
            may("paste", "true cola em seguida"),
        ],
        examples: &[
            r#"{"paths":["/dados/foto.png"]}"#,
            r#"{"paths":["/dados/foto.png"],"paste":true}"#,
        ],
    },
    ToolDoc {
        tool: ToolName::LaunchApp,
        about: "Abre um programa instalado.",
        args: &[must("name", "só o nome, sem caminho nem argumentos")],
        examples: &[r#"{"name":"Calculadora"}"#],
    },
    ToolDoc {
        tool: ToolName::OpenUrl,
        about: "Abre um endereço no navegador padrão.",
        args: &[must("url", "http ou https, completo")],
        examples: &[r#"{"url":"https://example.com/ajuda"}"#],
    },
    ToolDoc {
        tool: ToolName::OpenPath,
        about: "Abre um arquivo ou uma pasta.",
        args: &[must(
            "path",
            "caminho absoluto; o de uma pasta termina com a barra",
        )],
        examples: &[r#"{"path":"/dados/relatorios/"}"#],
    },
    ToolDoc {
        tool: ToolName::ListFiles,
        about: "Lista o que há numa pasta.",
        args: &[
            must("folder", "caminho absoluto, terminado com a barra"),
            may("query", "só nomes que contenham isto"),
            may("limit", "1 a 500; 50 é o padrão"),
        ],
        examples: &[
            r#"{"folder":"/dados/"}"#,
            r#"{"folder":"/dados/","query":"nota","limit":500}"#,
        ],
    },
    ToolDoc {
        tool: ToolName::ListWindows,
        about: "Lista todas as janelas abertas, com o número de cada uma.",
        args: &[],
        examples: &["{}"],
    },
    ToolDoc {
        tool: ToolName::ListTabs,
        about: "Lista as abas dos navegadores, com o número de cada uma.",
        args: &[],
        examples: &["{}"],
    },
    ToolDoc {
        tool: ToolName::FocusTab,
        about: "Vai para uma aba.",
        args: &[must("tab", "número dado por list_tabs")],
        examples: &[r#"{"tab":7}"#],
    },
    ToolDoc {
        tool: ToolName::ControlWindow,
        about: "Traz para a frente, minimiza, maximiza, restaura ou fecha uma janela.",
        args: &[
            must(
                "action",
                "\"focus\", \"minimize\", \"maximize\", \"restore\" ou \"close\"",
            ),
            may("window", "número da janela; sem ele, a da frente"),
        ],
        examples: &[
            r#"{"action":"focus","window":12}"#,
            r#"{"action":"minimize"}"#,
            r#"{"action":"maximize"}"#,
            r#"{"action":"restore"}"#,
            r#"{"action":"close"}"#,
        ],
    },
    ToolDoc {
        tool: ToolName::CaptureScreen,
        about: "Pede uma imagem, que chega na próxima mensagem.",
        args: &[may(
            "scope",
            "\"window\" (padrão), a janela da frente, ou \"screen\", a tela inteira",
        )],
        examples: &[r#"{"scope":"window"}"#, r#"{"scope":"screen"}"#, "{}"],
    },
    ToolDoc {
        tool: ToolName::CaptureRegion,
        about: "Pede uma imagem de parte da janela da frente.",
        args: &[
            must("x", "canto esquerdo, em pontos da tela"),
            must("y", "canto de cima"),
            must("width", "1 a 4096"),
            must("height", "1 a 4096"),
        ],
        examples: &[r#"{"x":0,"y":0,"width":400,"height":4096}"#],
    },
    ToolDoc {
        tool: ToolName::Wait,
        about: "Espera um tempo, ou até algo aparecer ou sumir da janela da frente.",
        args: &[
            may("ms", "1 a 30000; com appears ou gone, é o tempo máximo"),
            may(
                "appears",
                "parte do nome do elemento; use | entre alternativas",
            ),
            may("gone", "o mesmo, para algo que deve sumir"),
        ],
        examples: &[
            r#"{"appears":"Salvo|Concluído","ms":8000}"#,
            r#"{"gone":"Carregando"}"#,
            r#"{"ms":30000}"#,
        ],
    },
    ToolDoc {
        tool: ToolName::Inspect,
        about: "Lê de novo a janela da frente, inteira ou um elemento só.",
        args: &[may("on", ELEMENT)],
        examples: &["{}", r#"{"on":"e2"}"#],
    },
    ToolDoc {
        tool: ToolName::Chess,
        about: "Joga e analisa xadrez no tabuleiro que está na janela da frente. Lê as peças, \
calcula, faz o lance e espera a resposta: não clique nas casas. Use direto, \
em qualquer página.",
        args: &[
            may(
                "do",
                "\"play\" (padrão) faz um lance; \"analyze\" só diz o melhor",
            ),
            may(
                "move",
                "o lance que o usuário pediu, como e2e4; sem ele, eu escolho",
            ),
            may(
                "fen",
                "a posição da tela, só quando a ferramenta disser que não a reconheceu",
            ),
            may(
                "bottom",
                "\"white\" ou \"black\": quem está embaixo, junto com fen",
            ),
        ],
        examples: &[
            "{}",
            r#"{"do":"analyze"}"#,
            r#"{"move":"e7e8q"}"#,
            r#"{"fen":"4k3/8/8/8/8/8/4P3/4K3 w - - 0 1","bottom":"white"}"#,
        ],
    },
    ToolDoc {
        tool: ToolName::Finish,
        about: "Conclui a tarefa. Vale o mesmo que `done`; use um dos dois.",
        args: &[must("summary", "1 a 2000 caracteres para o usuário")],
        examples: &[r#"{"summary":"Relatório salvo na pasta Documentos."}"#],
    },
];

/// A lista de ferramentas, como vai no prompt.
pub(crate) fn render(scope: &Scope) -> String {
    let mut out = String::new();
    for doc in TOOLS.iter().filter(|doc| scope.has(doc.tool)) {
        // Escrever em `String` não falha.
        let _ = writeln!(out, "- {}: {}", doc.tool.as_str(), doc.about);
        for arg in doc.args {
            let need = if arg.required {
                "obrigatório"
            } else {
                "opcional"
            };
            let _ = writeln!(out, "    {} ({need}): {}", arg.name, arg.about);
        }
        if let Some(example) = doc.examples.first() {
            let _ = writeln!(out, "    exemplo: {example}");
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use serde_json::{Map, Value};
    use vereda_domain::RawStep;
    use vereda_policy::{ActionArgs, CallDetails};
    use vereda_tools::{ToolCall, ToolError};

    use super::*;

    fn parse(tool: ToolName, args: String) -> Result<ToolCall, ToolError> {
        ToolCall::parse(&RawStep { tool, args })
    }

    /// No Windows, `/dados` não é absoluto.
    fn local(example: &str) -> String {
        if cfg!(windows) {
            example.replace("\"/dados", "\"C:/dados")
        } else {
            example.to_owned()
        }
    }

    fn object(example: &str) -> Map<String, Value> {
        serde_json::from_str(&local(example)).unwrap()
    }

    /// Os campos que a ferramenta diz aceitar ao recusar um que não existe.
    fn declared(tool: ToolName) -> BTreeSet<String> {
        let error = parse(tool, r#"{"nao_existe":1}"#.into()).unwrap_err();
        let ToolError::InvalidArgs { detail, .. } = error else {
            panic!("{tool:?} aceitou um campo desconhecido: {error:?}")
        };
        let names = detail.split('`').skip(1).step_by(2);
        names.map(str::to_owned).collect()
    }

    #[test]
    fn toda_ferramenta_esta_documentada_uma_vez() {
        let documented: Vec<ToolName> = TOOLS.iter().map(|doc| doc.tool).collect();
        for tool in ToolName::ALL {
            let times = documented.iter().filter(|t| *t == tool).count();
            assert_eq!(times, 1, "{tool:?}");
        }
        assert_eq!(documented.len(), ToolName::ALL.len());
    }

    #[test]
    fn os_argumentos_documentados_sao_os_que_a_ferramenta_aceita() {
        for doc in TOOLS {
            let names: BTreeSet<String> = doc.args.iter().map(|a| a.name.to_owned()).collect();
            assert_eq!(names, declared(doc.tool), "{:?}", doc.tool);
        }
    }

    #[test]
    fn os_exemplos_valem_para_a_ferramenta_e_para_a_politica() {
        for doc in TOOLS {
            let mut used = BTreeSet::new();
            for example in doc.examples {
                let args = local(example);
                parse(doc.tool, args.clone()).unwrap_or_else(|e| panic!("{args}: {e}"));
                let args = ActionArgs::parse(&args).unwrap();
                CallDetails::read(doc.tool, &args).unwrap();
                used.extend(object(example).into_iter().map(|(name, _)| name));
            }
            let names: BTreeSet<String> = doc.args.iter().map(|a| a.name.to_owned()).collect();
            assert_eq!(used, names, "exemplos de {:?} não usam tudo", doc.tool);
        }
    }

    #[test]
    fn obrigatorio_e_exatamente_o_que_nao_pode_faltar() {
        for doc in TOOLS {
            for arg in doc.args {
                let without = doc.examples.iter().map(|example| {
                    let mut args = object(example);
                    args.remove(arg.name);
                    Value::Object(args).to_string()
                });
                let works = without
                    .into_iter()
                    .any(|args| parse(doc.tool, args).is_ok());
                assert_eq!(!works, arg.required, "{:?}.{}", doc.tool, arg.name);
            }
        }
    }

    /// Os exemplos já estão no máximo escrito na tabela; um a mais é recusado.
    #[test]
    fn as_faixas_documentadas_sao_as_da_ferramenta() {
        let refused = [
            (ToolName::Click, r#"{"on":"e1","count":4}"#),
            (ToolName::Click, r#"{"on":"e1","at":{"x":1,"y":1}}"#),
            (ToolName::PressKeys, r#"{"keys":"down","repeat":21}"#),
            (ToolName::PressKeys, r#"{"keys":"ctrl+a","repeat":2}"#),
            (ToolName::HoldKey, r#"{"key":"right","ms":5001}"#),
            (ToolName::HoldKey, r#"{"key":"ctrl+a","ms":100}"#),
            (ToolName::Scroll, r#"{"dy":51}"#),
            (ToolName::Scroll, r#"{"dx":-51}"#),
            (ToolName::ReadClipboard, r#"{"max_chars":20001}"#),
            (ToolName::ListFiles, r#"{"folder":"/dados/","limit":501}"#),
            (
                ToolName::CaptureRegion,
                r#"{"x":0,"y":0,"width":4097,"height":1}"#,
            ),
            (ToolName::Wait, r#"{"ms":30001}"#),
            (ToolName::Chess, r#"{"do":"analyze","move":"e2e4"}"#),
            (ToolName::Chess, r#"{"bottom":"white"}"#),
            (ToolName::Chess, r#"{"fen":"nada"}"#),
        ];
        for (tool, args) in refused {
            assert!(parse(tool, local(args)).is_err(), "{tool:?} {args}");
        }
    }
}
