//! A ferramenta de xadrez diante de um site de mentira, que joga de volta.

#![allow(clippy::unwrap_used)]

mod common;
#[allow(dead_code, reason = "os testes de leitura usam o resto")]
#[path = "../../chess/tests/seeing/drawn.rs"]
mod drawn;

use std::cell::Cell;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::{APP, call, node};
use drawn::{GREEN, page};
use vereda_chess::{Color, Effort, Game, Kind, Move, Position, Square, Status, think};
use vereda_domain::{
    Capability, Delivery, Exclusions, Point, Rect, Role, ToolName, WindowIdentity, WindowInfo,
};
use vereda_platform::fake::{FakeCall, FakeDesktop};
use vereda_platform::{Frame, InputAction, Shielded, WindowManager};
use vereda_tools::{ObservedAction, ToolContext, ToolError, ToolHost};

const LEFT: i32 = 30;
const TOP: i32 = 50;

/// Pausas de verdade tornariam cada teste uma partida inteira.
#[derive(Default)]
struct Host {
    pauses: Cell<u32>,
    table: Mutex<Option<Game>>,
}

impl ToolHost for Host {
    fn pause(&self, _: Duration) {
        self.pauses.set(self.pauses.get() + 1);
    }

    fn cancelled(&self) -> bool {
        false
    }

    fn may_send_screenshots(&self) -> bool {
        false
    }

    fn may_send_ui_tree(&self) -> bool {
        true
    }

    fn chess(&self) -> Option<&Mutex<Option<Game>>> {
        Some(&self.table)
    }
}

/// O que o site sabe da partida.
struct Site {
    position: Position,
    bottom: Color,
    picked: Option<Square>,
    /// O peão que chegou ao fim e espera a escolha da peça.
    promoting: Option<Move>,
    robot: Robot,
    /// Olhadas até ele responder.
    thinking: u32,
    /// Olhadas em que a festa do fim da partida cobre o tabuleiro.
    party: u32,
}

/// Como o robô escolhe. `None` é quando ele não responde.
type Robot = Box<dyn FnMut(&Position) -> Option<Move> + Send>;

fn moves(text: &str) -> Vec<Move> {
    text.split_whitespace()
        .map(|mv| mv.parse().unwrap())
        .collect()
}

fn frame(site: &Site) -> Frame {
    let mut page = page(&GREEN, &site.position, site.bottom);
    if site.party > 0 && site.position.status() == Status::Checkmate {
        page.rgba.fill(255);
    }
    if let Some(mv) = site.promoting {
        // O menu cobre a casa de chegada e as três seguintes.
        let (x, y) = drawn::center(&GREEN, mv.to, site.bottom);
        let half = GREEN.size / 2.0;
        let (x, y) = (x as f32 - half, y as f32 - half);
        page.fill(x, y, GREEN.size, GREEN.size * 4.0, [255, 255, 255]);
    }
    Frame {
        width: page.width,
        height: page.height,
        rgba: page.rgba,
    }
}

impl Site {
    fn square(&self, at: Point) -> Square {
        let near = |square: &Square| {
            let (x, y) = drawn::center(&GREEN, *square, self.bottom);
            (x + LEFT - at.x).abs() + (y + TOP - at.y).abs()
        };
        Square::all().min_by_key(near).unwrap()
    }

    fn clicked(&mut self, at: Point) {
        let square = self.square(at);
        if let Some(mv) = self.promoting.take() {
            let down = mv.to.rank().abs_diff(square.rank());
            let kinds = [Kind::Queen, Kind::Knight, Kind::Rook, Kind::Bishop];
            assert_eq!(mv.to.file(), square.file(), "clicou fora do menu");
            let promotion = Some(kinds[usize::from(down)]);
            self.play(Move { promotion, ..mv });
            return;
        }
        let Some(from) = self.picked.take() else {
            self.picked = Some(square);
            return;
        };
        let mut legal = self.position.moves().into_iter();
        match legal.find(|mv| mv.from == from && mv.to == square) {
            Some(mv) if mv.promotion.is_some() => self.promoting = Some(mv),
            Some(mv) => self.play(mv),
            None => {}
        }
    }

    fn play(&mut self, mv: Move) {
        self.position = self.position.play(mv).unwrap();
        self.thinking = 3;
    }

    fn time_passes(&mut self) {
        if self.position.status() == Status::Checkmate {
            self.party = self.party.saturating_sub(1);
        }
        if self.position.turn() == self.bottom {
            return;
        }
        self.thinking = self.thinking.saturating_sub(1);
        if self.thinking == 0
            && let Some(mv) = (self.robot)(&self.position)
        {
            self.position = self.position.play(mv).unwrap();
        }
    }
}

/// Um navegador com `address` na barra e um robô que responde.
fn browser(address: &str, site: Site) -> FakeDesktop {
    let info = WindowInfo {
        identity: WindowIdentity {
            id: APP,
            process_id: 7,
            process_name: "navegador.exe".into(),
        },
        title: "Xadrez".into(),
        bounds: Rect::new(LEFT, TOP, GREEN.width, GREEN.height),
        minimized: false,
    };
    let mut bar = node(1, Role::TextField, "Endereço", &[Capability::SetValue]);
    bar.value = Some(address.into());
    // Uma página pode desenhar um campo com qualquer endereço dentro.
    let mut lure = node(2, Role::TextField, "Busca", &[Capability::SetValue]);
    lure.value = Some("chess.com/play/computer".into());
    let desktop = FakeDesktop::new().with_window(info, vec![bar, lure]);
    desktop.show(frame(&site));
    let site = Arc::new(Mutex::new(site));
    desktop.after_each(move |desktop, call| {
        let mut site = site.lock().unwrap();
        match call {
            FakeCall::Input(InputAction::Click { at, .. }) => site.clicked(*at),
            FakeCall::Capture(_) => site.time_passes(),
            _ => return Ok(()),
        }
        desktop.show(frame(&site));
        Ok(())
    });
    desktop
}

fn new_game(bottom: Color, replies: &str) -> Site {
    let mut replies = moves(replies).into_iter();
    Site {
        position: Position::start(),
        bottom,
        picked: None,
        promoting: None,
        robot: Box::new(move |_| replies.next()),
        thinking: 1,
        party: 0,
    }
}

fn play(desktop: &FakeDesktop, host: &Host, args: &str) -> ObservedAction {
    let platform = Shielded::new(desktop.clone(), Exclusions::default());
    let window = platform.windows().unwrap()[0].clone();
    let context = ToolContext::new(&platform, host, window, None).unwrap();
    call(ToolName::Chess, args).unwrap().execute(&context)
}

fn clicks(desktop: &FakeDesktop) -> usize {
    let is_click = |call: &&FakeCall| matches!(call, FakeCall::Input(InputAction::Click { .. }));
    desktop.calls().iter().filter(is_click).count()
}

const BOTS: &str = "chess.com/play/computer";

#[test]
fn faz_o_lance_pedido_e_espera_a_resposta() {
    let desktop = browser(BOTS, new_game(Color::White, "e7e5 b8c6"));
    let host = Host::default();
    let done = play(&desktop, &host, r#"{"move":"e2e4"}"#);
    let said = done.output.unwrap();
    assert!(said.contains("Joguei e2e4"), "{said}");
    assert!(said.contains("respondeu e7e5"), "{said}");
    assert!(said.contains("É a nossa vez"), "{said}");
    assert_eq!(clicks(&desktop), 2);

    // A segunda chamada continua da mesma partida.
    let done = play(&desktop, &host, r#"{"move":"g1f3"}"#);
    let said = done.output.unwrap();
    assert!(said.contains("respondeu b8c6"), "{said}");
    let table = host.table.lock().unwrap();
    assert_eq!(table.as_ref().unwrap().position().turn(), Color::White);
}

#[test]
fn de_pretas_espera_o_primeiro_lance_e_escolhe_o_seu() {
    let desktop = browser(BOTS, new_game(Color::Black, "d2d4 g1f3"));
    let done = play(&desktop, &Host::default(), "{}");
    let said = done.output.unwrap();
    assert!(said.contains("Joguei"), "{said}");
    assert!(said.contains("respondeu g1f3"), "{said}");
    assert_eq!(done.delivery, Delivery::Delivered, "{said}");
}

#[test]
fn analisa_sem_clicar() {
    let desktop = browser("https://www.chess.com/analysis", new_game(Color::White, ""));
    let done = play(&desktop, &Host::default(), r#"{"do":"analyze"}"#);
    let said = done.output.unwrap();
    assert!(said.contains("Vez das brancas. Melhor lance"), "{said}");
    assert_eq!(clicks(&desktop), 0);
}

/// O endereço não importa: basta haver um tabuleiro na tela.
#[test]
fn joga_em_qualquer_pagina() {
    for address in ["", "exemplo.net/tabuleiro"] {
        let desktop = browser(address, new_game(Color::White, "e7e5"));
        let done = play(&desktop, &Host::default(), r#"{"move":"e2e4"}"#);
        assert_eq!(done.error, None, "{address}");
        assert_eq!(clicks(&desktop), 2, "{address}");
    }
}

#[test]
fn um_lance_impossivel_nao_vira_clique() {
    let desktop = browser(BOTS, new_game(Color::White, ""));
    let done = play(&desktop, &Host::default(), r#"{"move":"e2e5"}"#);
    assert!(matches!(done.error, Some(ToolError::Chess(_))));
    assert_eq!(clicks(&desktop), 0);
}

/// O site recusou o clique, ou outra coisa ficou por cima: não se diz que jogou.
#[test]
fn se_o_lance_nao_aparece_isso_e_dito() {
    let desktop = browser(BOTS, new_game(Color::White, ""));
    desktop.after_each(|_, _| Ok(()));
    let done = play(&desktop, &Host::default(), r#"{"move":"e2e4"}"#);
    assert_eq!(done.error, Some(ToolError::MoveNotSeen));
    assert_eq!(done.delivery, Delivery::Uncertain);
}

/// Do primeiro lance ao mate, com um robô fraco que segue o primeiro lance que existir.
#[test]
fn joga_uma_partida_inteira_ate_o_mate() {
    let mut site = new_game(Color::White, "");
    site.robot = Box::new(|position| position.moves().into_iter().next());
    let desktop = browser(BOTS, site);
    let host = Host::default();
    let quick = Effort {
        time: Duration::from_millis(40),
        ..Effort::default()
    };
    let mut position = Position::start();
    let mut said = String::new();
    for _ in 0..80 {
        let best = think(&position, &[], quick).unwrap().best;
        let done = play(&desktop, &host, &format!(r#"{{"move":"{best}"}}"#));
        said = done
            .output
            .unwrap_or_else(|| panic!("{best}: {:?}", done.error));
        let table = host.table.lock().unwrap();
        position = table.as_ref().unwrap().position().clone();
        if !matches!(position.status(), Status::Playing | Status::Check) {
            break;
        }
    }
    assert!(said.contains("Xeque-mate: ganhamos!"), "{said}");
}

/// No Chess.com, a comemoração do fim cobre o tabuleiro por alguns segundos.
#[test]
fn reconhece_o_mate_depois_da_comemoracao() {
    let fen = "7k/8/6K1/8/8/8/8/R7 w - - 0 1";
    let mut site = new_game(Color::White, "");
    site.position = Position::from_fen(fen).unwrap();
    site.party = 30;
    let desktop = browser(BOTS, site);
    let args = format!(r#"{{"move":"a1a8","fen":"{fen}","bottom":"white"}}"#);
    let done = play(&desktop, &Host::default(), &args);
    let said = done.output.unwrap_or_else(|| panic!("{:?}", done.error));
    assert!(said.contains("Xeque-mate: ganhamos!"), "{said}");
}

/// O menu de promoção cobre o tabuleiro e a peça pedida não é a primeira dele.
#[test]
fn promove_a_peca_pedida() {
    let fen = "8/4P3/k7/8/8/8/6K1/8 w - - 0 1";
    for piece in ["q", "n", "r", "b"] {
        let mut site = new_game(Color::White, "a6a5");
        site.position = Position::from_fen(fen).unwrap();
        let desktop = browser("chess.com/practice/finais", site);
        let args = format!(r#"{{"move":"e7e8{piece}","fen":"{fen}","bottom":"white"}}"#);
        let host = Host::default();
        let done = play(&desktop, &host, &args);
        let said = done
            .output
            .unwrap_or_else(|| panic!("{piece}: {:?}", done.error));
        assert!(said.contains(&format!("Joguei e7e8{piece}")), "{said}");
        assert_eq!(clicks(&desktop), 3);
    }
}
