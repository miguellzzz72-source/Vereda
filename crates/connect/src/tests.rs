use super::*;

const APP: &str = r"C:\Programa de Teste\vereda-app.exe";

/// Uma pessoa de mentira, com tudo numa pasta temporária.
fn person(home: &Path) -> Connector {
    let env = [
        ("CLAUDE_CONFIG_DIR", home.join("claude")),
        ("CODEX_HOME", home.join("codex")),
        ("GROK_HOME", home.join("grok")),
        ("USERPROFILE", home.to_owned()),
        ("HOME", home.to_owned()),
    ];
    for (_, folder) in &env {
        std::fs::create_dir_all(folder).unwrap();
    }
    Connector {
        app: APP.into(),
        home: home.to_owned(),
        settings: home.join("ajustes"),
        env: env.map(|(name, value)| (name.into(), value.into())).into(),
    }
}

#[test]
fn reconhece_a_propria_entrada_em_cada_formato() {
    let dir = tempfile::tempdir().unwrap();
    let person = person(dir.path());
    let toml = format!("[mcp_servers.vereda]\ncommand = '{APP}'\nargs = [\"mcp\"]\n");
    let json = |shelf: Value| shelf.to_string();
    let cases = [
        (Program::Codex, toml.clone(), true),
        (Program::Grok, format!("{toml}enabled = false\n"), false),
        (Program::Codex, toml.replace("Teste", "Outro"), false),
        (
            Program::ClaudeCode,
            json(json!({"mcpServers": {"vereda": {"command": APP, "args": ["mcp"]}}})),
            true,
        ),
        (
            Program::OpenCode,
            json(json!({"mcp": {"servers": {"vereda": {"command": [APP, "mcp"]}}}})),
            true,
        ),
        (
            Program::OpenCode,
            json(json!({"mcp": {"servers": {"vereda": {"command": [APP]}}}})),
            false,
        ),
    ];
    for (program, text, ours) in cases {
        let path = &person.files(program)[0];
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, &text).unwrap();
        let (_, entry) = person.found(program).unwrap().unwrap();
        assert_eq!(person.is_ours(&entry), ours, "{text}");
    }
}

#[test]
fn o_caminho_do_app_e_um_argumento_so() {
    for program in Program::ALL {
        for line in program.add(Path::new(APP), false) {
            assert!(line.iter().any(|word| word == APP), "{line:?}");
            assert_eq!(line.last().unwrap(), ARGUMENT);
        }
    }
    let claude = Program::ClaudeCode.add(Path::new(APP), true);
    assert_eq!(
        (claude.len(), &claude[0][1]),
        (2, &OsString::from("remove"))
    );
}

#[tokio::test]
async fn liga_e_desliga_o_app_de_conversa() {
    let dir = tempfile::tempdir().unwrap();
    let person = person(dir.path());
    let program = Program::ClaudeDesktop;
    assert_eq!(person.state(program).unwrap(), State::NotInstalled);
    std::fs::create_dir_all(dir.path().join("ajustes/Claude")).unwrap();
    assert_eq!(person.state(program).unwrap(), State::Off);
    person.connect(program).await.unwrap();
    assert_eq!(person.state(program).unwrap(), State::On);
    person.disconnect(program).await.unwrap();
    assert_eq!(person.state(program).unwrap(), State::Off);
}

#[test]
fn a_receita_e_json_com_o_caminho_inteiro() {
    let dir = tempfile::tempdir().unwrap();
    let recipe: Value = serde_json::from_str(&person(dir.path()).recipe()).unwrap();
    assert_eq!(recipe["mcpServers"]["vereda"]["command"], APP);
}

/// Com as CLIs de verdade desta máquina, longe dos ajustes da pessoa.
#[tokio::test]
#[ignore = "roda as CLIs instaladas"]
async fn liga_e_desliga_as_clis_de_verdade() {
    let dir = tempfile::tempdir().unwrap();
    let person = person(dir.path());
    for program in Program::ALL {
        if person.state(program).unwrap() == State::NotInstalled {
            continue;
        }
        let elsewhere = Connector {
            app: r"C:\antigo\vereda-app.exe".into(),
            ..person.clone()
        };
        elsewhere.connect(program).await.unwrap();
        assert_eq!(person.state(program).unwrap(), State::Elsewhere);
        person.connect(program).await.unwrap();
        assert_eq!(person.state(program).unwrap(), State::On, "{program:?}");
        person.disconnect(program).await.unwrap();
        assert_eq!(person.state(program).unwrap(), State::Off, "{program:?}");
        eprintln!("{}: ligou, trocou e desligou", program.name());
    }
}
