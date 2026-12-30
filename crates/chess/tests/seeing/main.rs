//! Lê tabuleiros desenhados e acompanha partidas inteiras por eles.

#![allow(clippy::unwrap_used)]

mod drawn;

use drawn::{BROWN, GREEN, Look, center, page};
use vereda_chess::{Change, Color, Game, Image, Position, SeeError, Square};

const BOTH: [Color; 2] = [Color::White, Color::Black];

fn after(moves: &str) -> Position {
    let play = |p: Position, mv: &str| p.play(mv.parse().unwrap()).unwrap();
    moves.split_whitespace().fold(Position::start(), play)
}

fn small() -> Look {
    Look {
        width: 420,
        height: 330,
        left: 150.5,
        top: 40.2,
        size: 32.4,
        ..GREEN
    }
}

#[test]
fn reconhece_o_comeco_dos_dois_lados() {
    for look in [GREEN, BROWN, small()] {
        for bottom in BOTH {
            for position in [Position::start(), after("e2e4"), after("g1f3")] {
                let page = page(&look, &position, bottom);
                let game = Game::start(&page.image()).unwrap();
                assert_eq!((game.position(), game.bottom()), (&position, bottom));
            }
        }
    }
}

#[test]
fn o_clique_cai_no_meio_da_casa() {
    for look in [GREEN, BROWN, small()] {
        for bottom in BOTH {
            let page = page(&look, &Position::start(), bottom);
            let game = Game::start(&page.image()).unwrap();
            for square in Square::all() {
                let (x, y) = game.point(&page.image(), square).unwrap();
                let (right_x, right_y) = center(&look, square, bottom);
                let off = (x - right_x).abs().max((y - right_y).abs());
                assert!(off <= 3, "{square}: {off} pixels de diferença");
            }
        }
    }
}

/// Roques dos dois lados, captura de passagem e promoção, sempre pelo desenho.
#[test]
fn acompanha_uma_partida_inteira() {
    let moves =
        "e2e4 c7c5 g1f3 d7d6 f1b5 c8d7 e1g1 d8a5 e4e5 f7f5 e5f6 b8c6 f6g7 e8c8 g7h8q g8h6 h8g8";
    let moves: Vec<_> = moves.split_whitespace().collect();
    for bottom in BOTH {
        let mut position = Position::start();
        let mut game = Game::start(&page(&GREEN, &position, bottom).image()).unwrap();
        // De um em um, e às vezes dois de uma vez.
        for pair in moves.chunks(3).flat_map(|three| {
            let (one, two) = three.split_at(1);
            [one, two]
        }) {
            let mut look = GREEN;
            for mv in pair {
                position = position.play(mv.parse().unwrap()).unwrap();
                look.marked = vec![mv[..2].parse().unwrap(), mv[2..4].parse().unwrap()];
            }
            let expected = pair
                .iter()
                .map(|mv| mv.parse().unwrap())
                .collect::<Vec<_>>();
            let change = game.look(&page(&look, &position, bottom).image()).unwrap();
            let expected = if expected.is_empty() {
                Change::Nothing
            } else {
                Change::Played(expected)
            };
            assert_eq!(change, expected);
            assert_eq!(game.position(), &position);
        }
        assert_eq!(game.before().len(), moves.len());
    }
}

#[test]
fn partida_nova_e_posicao_montada() {
    let mut game = Game::start(&page(&GREEN, &Position::start(), Color::White).image()).unwrap();
    // Uma posição qualquer: a vez vem do lance realçado.
    let position =
        Position::from_fen("r3k2r/ppp2ppp/8/8/4n3/8/PPP2PPP/R3K2R w KQkq - 0 1").unwrap();
    let mut look = GREEN;
    look.marked = vec!["f6".parse().unwrap(), "e4".parse().unwrap()];
    assert_eq!(
        game.look(&page(&look, &position, Color::White).image())
            .unwrap(),
        Change::New
    );
    assert_eq!(game.position().fen(), position.fen());
    assert_eq!(game.before(), &[]);
    // Outra partida, agora de pretas e em outro site.
    assert_eq!(
        game.look(&page(&BROWN, &after("d2d4"), Color::Black).image())
            .unwrap(),
        Change::New
    );
    assert_eq!(
        (game.position(), game.bottom()),
        (&after("d2d4"), Color::Black)
    );
}

#[test]
fn comeca_de_uma_posicao_informada() {
    let fen = "r1bqkbnr/pppp1ppp/2n5/4p3/4P3/5N2/PPPP1PPP/RNBQKB1R w KQkq - 2 3";
    let position = Position::from_fen(fen).unwrap();
    let page = page(&GREEN, &position, Color::White);
    assert!(matches!(Game::start(&page.image()), Err(SeeError::Unknown)));
    let game = Game::from_position(&page.image(), position.clone(), Color::White).unwrap();
    assert_eq!(game.position(), &position);
    // De ponta-cabeça ou com um lance a mais, a tela desmente.
    let turned = Game::from_position(&page.image(), position.clone(), Color::Black);
    assert_eq!(turned.unwrap_err(), SeeError::Mismatch);
    let later = position.play("f1b5".parse().unwrap()).unwrap();
    let later = Game::from_position(&page.image(), later, Color::White);
    assert_eq!(later.unwrap_err(), SeeError::Mismatch);
}

#[test]
fn nao_inventa_tabuleiro() {
    let blank = vec![30; 800 * 600 * 4];
    let image = Image::new(800, 600, &blank).unwrap();
    assert_eq!(Game::start(&image).unwrap_err(), SeeError::NoBoard);
    assert!(Image::new(800, 601, &blank).is_none());
    assert!(Image::new(0, 0, &[]).is_none());
    assert!(Image::new(u32::MAX, u32::MAX, &blank).is_none());
    // Metade do tabuleiro para fora da janela.
    let mut cut = GREEN;
    cut.top = 400.0;
    let page = page(&cut, &Position::start(), Color::White);
    assert_eq!(Game::start(&page.image()).unwrap_err(), SeeError::NoBoard);
}

/// Uma peça no meio do caminho ou um menu por cima não viram um lance.
#[test]
fn na_duvida_nao_muda_a_posicao() {
    let start = Position::start();
    let mut game = Game::start(&page(&GREEN, &start, Color::White).image()).unwrap();
    let mut moving = page(&GREEN, &start, Color::White);
    let (x, y) = center(&GREEN, "e3".parse().unwrap(), Color::White);
    moving.fill(
        x as f32 - 20.0,
        y as f32 - 60.0,
        40.0,
        70.0,
        [249, 249, 249],
    );
    assert!(game.look(&moving.image()).is_err());
    assert_eq!(game.position(), &start);
    let mut covered = page(&GREEN, &start, Color::White);
    covered.fill(300.0, 150.0, 420.0, 400.0, [255, 255, 255]);
    assert_eq!(game.look(&covered.image()), Err(SeeError::NoBoard));
    assert_eq!(game.position(), &start);
}
