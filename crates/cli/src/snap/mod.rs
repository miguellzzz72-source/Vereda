//! Fotografa a interface sem abrir o app, com um navegador sem janela.
//!
//! Serve para ver uma mudança de aparência e para as imagens da documentação. O navegador
//! usa um perfil vazio, criado para isto e apagado no fim, e roda com a proteção dele ligada.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use clap::Args;
use tokio::process::Command;

/// Um navegador que não termina em meio minuto não vai terminar.
const PATIENCE: Duration = Duration::from_secs(30);
/// Tempo da página, não do relógio: dá para as letras e as animações assentarem.
const SETTLE_MS: u32 = 3_000;
const STAGE: &str = include_str!("palco.js");

macro_rules! interface {
    ($($name:literal),+ $(,)?) => {
        &[$(($name, include_bytes!(concat!("../../../app/ui/", $name)))),+]
    };
}

/// A mesma interface que vai no app.
const FILES: &[(&str, &[u8])] = interface![
    "accounts.js",
    "common.js",
    "companion.css",
    "companion.html",
    "companion.js",
    "diary.js",
    "faces.js",
    "fonts.css",
    "island.css",
    "island.html",
    "island.js",
    "jobs.js",
    "mascot.js",
    "modes.js",
    "perch.js",
    "robots.js",
    "sprite.js",
    "tokens.css",
    "trail.js",
    "vereda.js",
    "window.css",
    "fonts/HankenGrotesk-normal-latin-ext.woff2",
    "fonts/HankenGrotesk-normal-latin.woff2",
    "fonts/JetBrainsMono-normal-latin-ext.woff2",
    "fonts/JetBrainsMono-normal-latin.woff2",
    "fonts/Newsreader-italic-latin-ext.woff2",
    "fonts/Newsreader-italic-latin.woff2",
    "fonts/Newsreader-normal-latin-ext.woff2",
    "fonts/Newsreader-normal-latin.woff2",
];

struct Shot {
    name: &'static str,
    page: &'static str,
    query: &'static str,
    size: (u32, u32),
}

const ISLAND: (u32, u32) = (560, 230);
/// O cartão nunca passa da altura da janela.
const CARD: (u32, u32) = (560, 420);
const COMPANION: (u32, u32) = (1120, 740);

const fn shot(
    name: &'static str,
    page: &'static str,
    query: &'static str,
    size: (u32, u32),
) -> Shot {
    Shot {
        name,
        page,
        query,
        size,
    }
}

const SHOTS: &[Shot] = &[
    shot("notch-parado", "island.html", "", ISLAND),
    shot("notch-escrever", "island.html", "cena=escrever", ISLAND),
    shot("notch-ouvindo", "island.html", "cena=ouvindo", ISLAND),
    shot("notch-agindo", "island.html", "cena=agindo", ISLAND),
    shot("notch-pergunta", "island.html", "cena=pergunta", CARD),
    shot("notch-visita", "island.html", "cena=visita", ISLAND),
    shot("notch-pronto", "island.html", "cena=pronto", CARD),
    shot(
        "notch-claude",
        "island.html",
        "tema=claude&cena=agindo",
        ISLAND,
    ),
    shot(
        "notch-codex",
        "island.html",
        "tema=codex&cena=agindo",
        ISLAND,
    ),
    shot(
        "notch-opencode",
        "island.html",
        "tema=open_code&cena=agindo",
        ISLAND,
    ),
    shot("caderno-claro", "companion.html", "luz=light", COMPANION),
    shot("caderno-escuro", "companion.html", "luz=dark", COMPANION),
    shot(
        "caderno-codex",
        "companion.html",
        "tema=codex&luz=dark",
        COMPANION,
    ),
    shot("notch-venda", "island.html", "modo=sales&cena=venda", CARD),
    shot(
        "modo-venda",
        "companion.html",
        "janela=sheet&modo=sales&luz=light",
        COMPANION,
    ),
    shot(
        "trabalho-novo",
        "companion.html",
        "janela=new&luz=light",
        COMPANION,
    ),
    shot(
        "trabalho-plano",
        "companion.html",
        "janela=job:1&cena=plano&luz=light",
        COMPANION,
    ),
    shot(
        "trabalho-andando",
        "companion.html",
        "janela=job:1&luz=light",
        COMPANION,
    ),
    shot(
        "trabalho-pronto",
        "companion.html",
        "janela=job:1&cena=feito&luz=light",
        COMPANION,
    ),
    shot("temas", "companion.html", "cena=menu&luz=light", COMPANION),
    shot(
        "ajustes-claro",
        "companion.html",
        "janela=settings&luz=light",
        COMPANION,
    ),
    shot(
        "ajustes-conta",
        "companion.html",
        "janela=settings&cena=conta&luz=light",
        COMPANION,
    ),
    shot(
        "ajustes-quem-usa",
        "companion.html",
        "janela=settings&cena=quem&luz=dark",
        COMPANION,
    ),
    shot(
        "ajustes-chave",
        "companion.html",
        "janela=settings&cena=chave&luz=light",
        COMPANION,
    ),
    shot(
        "ajustes-escuro",
        "companion.html",
        "janela=settings&luz=dark",
        COMPANION,
    ),
    shot(
        "boas-vindas",
        "companion.html",
        "janela=welcome&luz=light",
        COMPANION,
    ),
];

#[derive(Debug, Args)]
pub struct SnapArgs {
    /// Pasta das imagens. É criada se não existir.
    #[arg(default_value = "fotos")]
    folder: PathBuf,
    /// Só as imagens cujo nome contém isto.
    #[arg(long, default_value = "")]
    only: String,
    /// Caminho do Chrome, Edge ou Chromium. Sem ele, procura nos lugares de costume.
    #[arg(long)]
    browser: Option<PathBuf>,
}

fn usual_browsers() -> Vec<PathBuf> {
    let under = |variable: &str, rest: &str| {
        std::env::var_os(variable).map(|base| PathBuf::from(base).join(rest))
    };
    let windows = ["ProgramFiles(x86)", "ProgramFiles", "LOCALAPPDATA"];
    let programs = [
        "Microsoft/Edge/Application/msedge.exe",
        "Google/Chrome/Application/chrome.exe",
    ];
    let mut found: Vec<PathBuf> = windows
        .iter()
        .flat_map(|base| programs.iter().filter_map(|rest| under(base, rest)))
        .collect();
    found.extend(
        [
            "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
            "/usr/bin/google-chrome",
            "/usr/bin/chromium",
            "/usr/bin/microsoft-edge",
        ]
        .map(PathBuf::from),
    );
    found
}

/// Copia a interface e põe o palco antes do primeiro script dela.
fn lay_out(folder: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(folder.join("fonts"))?;
    std::fs::write(folder.join("palco.js"), STAGE)?;
    for (name, bytes) in FILES {
        let page = std::str::from_utf8(bytes)
            .ok()
            .filter(|_| name.ends_with(".html"));
        match page {
            Some(page) => {
                let first = "<script src=\"common.js\">";
                let staged = format!("<script src=\"palco.js\"></script>{first}");
                std::fs::write(folder.join(name), page.replacen(first, &staged, 1))?;
            }
            None => std::fs::write(folder.join(name), bytes)?,
        }
    }
    Ok(())
}

fn address(folder: &Path, shot: &Shot) -> Result<String, String> {
    let page = url::Url::from_file_path(folder.join(shot.page));
    let mut page = page.map_err(|()| "pasta temporária inválida".to_owned())?;
    page.set_query(Some(shot.query).filter(|query| !query.is_empty()));
    Ok(page.into())
}

/// O defeito que o palco anotou no registro do navegador, se houve um.
fn defect(log: &str) -> Option<&str> {
    let (_, rest) = log.split_once("PALCO-DEFEITO ")?;
    Some(rest.split_once(" FIM").map_or(rest, |(what, _)| what))
}

async fn take(browser: &Path, stage: &Path, shot: &Shot, out: &Path) -> Result<(), String> {
    let path = |flag: &str, value: &Path| {
        let mut argument = std::ffi::OsString::from(flag);
        argument.push(value);
        argument
    };
    let (width, height) = shot.size;
    let child = Command::new(browser)
        .args([
            "--headless=new",
            "--hide-scrollbars",
            "--no-first-run",
            "--disable-extensions",
        ])
        .args([
            "--allow-file-access-from-files",
            "--force-prefers-reduced-motion",
        ])
        .args(["--force-device-scale-factor=2", "--enable-logging=stderr"])
        .arg(format!("--virtual-time-budget={SETTLE_MS}"))
        .arg(format!("--window-size={width},{height}"))
        .arg(path("--user-data-dir=", &stage.join("perfil")))
        .arg(path("--screenshot=", out))
        .arg(address(stage, shot)?)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| format!("{}: {e}", browser.display()))?;
    let ended = tokio::time::timeout(PATIENCE, child.wait_with_output()).await;
    let ended = ended
        .map_err(|_| "o navegador não terminou".to_owned())?
        .map_err(|e| e.to_string())?;
    if let Some(defect) = defect(&String::from_utf8_lossy(&ended.stderr)) {
        return Err(format!("a página tem um defeito: {defect}"));
    }
    out.is_file()
        .then_some(())
        .ok_or_else(|| "o navegador não gravou a imagem".to_owned())
}

pub async fn run(args: SnapArgs) -> Result<bool, String> {
    let browser = match args.browser {
        Some(path) => path,
        None => usual_browsers()
            .into_iter()
            .find(|path| path.is_file())
            .ok_or("não achei Chrome, Edge nem Chromium; diga onde está com --browser")?,
    };
    std::fs::create_dir_all(&args.folder).map_err(|e| e.to_string())?;
    let folder = std::path::absolute(&args.folder).map_err(|e| e.to_string())?;
    let stage = tempfile::tempdir().map_err(|e| e.to_string())?;
    lay_out(stage.path()).map_err(|e| e.to_string())?;
    let mut count = 0;
    for shot in SHOTS.iter().filter(|shot| shot.name.contains(&args.only)) {
        let out = folder.join(format!("{}.png", shot.name));
        // Uma foto antiga com o mesmo nome esconderia uma falha.
        if out.exists() {
            std::fs::remove_file(&out).map_err(|e| e.to_string())?;
        }
        take(&browser, stage.path(), shot, &out)
            .await
            .map_err(|e| format!("{}: {e}", shot.name))?;
        println!("{}", out.display());
        count += 1;
    }
    Ok(count > 0)
}

#[cfg(test)]
mod tests {
    use vereda_config::Face;

    use super::*;

    /// Um arquivo novo da interface que não entre na lista daria fotos quebradas.
    #[test]
    fn leva_todos_os_arquivos_que_as_paginas_pedem() {
        let has = |name: &str| FILES.iter().any(|(file, _)| *file == name);
        for (name, bytes) in FILES {
            let Ok(text) = std::str::from_utf8(bytes) else {
                continue;
            };
            let marks: &[&str] = match name.rsplit('.').next() {
                Some("html") => &["src=\"", "href=\""],
                Some("css") => &["url(\"", "url("],
                _ => continue,
            };
            for mark in marks {
                for rest in text.split(mark).skip(1) {
                    let end = rest.find(['"', ')']).unwrap_or(0);
                    let asked = &rest[..end];
                    let is_local =
                        !asked.is_empty() && !asked.contains(':') && !asked.starts_with('#');
                    assert!(!is_local || has(asked), "{name} pede {asked}");
                }
            }
        }
    }

    /// Um tema sem uma das partes abriria a ilha sem mascote ou sem cor.
    #[test]
    fn cada_tema_da_configuracao_existe_na_interface() {
        let text = |name: &str| {
            let (_, bytes) = FILES.iter().find(|(file, _)| *file == name).unwrap();
            std::str::from_utf8(bytes).unwrap()
        };
        for id in Face::ALL.map(Face::id) {
            let colours = format!("[data-face=\"{id}\"] {{");
            assert!(text("tokens.css").contains(&colours), "{id} sem cores");
            let entry = format!("  {id}: {{");
            assert!(
                text("mascot.js").contains(&entry)
                    || text("mascot.js").contains(&format!("  {id}: classic(")),
                "{id} sem mascote"
            );
            assert!(
                text("common.js").contains(&format!("{id}: {{ name: ")),
                "{id} sem nome"
            );
        }
    }

    #[test]
    fn um_defeito_da_pagina_aparece() {
        let log = "[1:2:INFO:CONSOLE:1] \"PALCO-DEFEITO x is not defined FIM\", source: y";
        assert_eq!(defect(log), Some("x is not defined"));
        assert_eq!(defect("[1:2:INFO] nada"), None);
    }

    #[test]
    fn o_palco_entra_antes_da_interface() {
        let stage = tempfile::tempdir().unwrap();
        lay_out(stage.path()).unwrap();
        for page in ["island.html", "companion.html"] {
            let text = std::fs::read_to_string(stage.path().join(page)).unwrap();
            let at = |what: &str| text.find(what).unwrap();
            assert!(at("palco.js") < at("common.js"));
        }
    }
}
