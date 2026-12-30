//! Joga e analisa xadrez no tabuleiro que está na tela.
//!
//! A imagem é lida aqui mesmo e não vai para o modelo, então isto funciona com as
//! capturas desligadas.

use std::sync::PoisonError;
use std::time::Duration;

use serde::Deserialize;
use vereda_chess::{
    Change, Color, Effort, Game, Image, Kind, Move, Position, SeeError, Square, Status, Thought,
    Venue, think,
};
use vereda_domain::{Evidence, Point, Role, ToolName, UiSnapshot};
use vereda_platform::{CaptureTarget, InputAction, MouseButton};

use crate::args::require;
use crate::context::ToolContext;
use crate::error::ToolError;
use crate::handler::ToolHandler;
use crate::observed::Outcome;

/// Entre olhadas ao tabuleiro.
const GLANCE: Duration = Duration::from_millis(300);
/// Um tabuleiro parado se lê na primeira; uma animação precisa de algumas.
const TRIES: u32 = 8;
/// Quanto esperar o outro lado jogar.
const REPLY_GLANCES: u32 = 100;
/// O site desenha as opções de promoção depois do clique.
const MENU: Duration = Duration::from_millis(450);
const BETWEEN_CLICKS: Duration = Duration::from_millis(120);
const PLAY: Duration = Duration::from_millis(1_200);
const ANALYZE: Duration = Duration::from_millis(3_500);

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Task {
    #[default]
    Play,
    Analyze,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Side {
    White,
    Black,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Chess {
    #[serde(default, rename = "do")]
    task: Task,
    /// O lance a jogar; sem ele, a máquina escolhe.
    #[serde(rename = "move")]
    chosen: Option<String>,
    /// A posição da tela, quando não é possível deduzi-la.
    fen: Option<String>,
    /// De quem são as peças de baixo, junto com `fen`.
    bottom: Option<Side>,
}

impl ToolHandler for Chess {
    const TOOL: ToolName = ToolName::Chess;

    fn validate(&self) -> Result<(), &'static str> {
        require(
            self.chosen
                .as_ref()
                .is_none_or(|mv| mv.parse::<Move>().is_ok()),
            "`move` é como e2e4 ou e7e8q",
        )?;
        require(
            self.chosen.is_none() || self.task == Task::Play,
            "`move` só vale para jogar",
        )?;
        require(
            self.fen
                .as_ref()
                .is_none_or(|fen| Position::from_fen(fen).is_ok()),
            "`fen` não é uma posição válida",
        )?;
        require(
            self.bottom.is_none() || self.fen.is_some(),
            "`bottom` acompanha `fen`",
        )
    }

    fn run(&self, context: &ToolContext<'_>) -> Result<Outcome, ToolError> {
        context.require_front()?;
        allowed(&context.read_tree()?)?;
        let table = context.host().chess().ok_or(ToolError::Unsupported)?;
        let mut table = table.lock().unwrap_or_else(PoisonError::into_inner);
        let mut game = self.set_up(context, table.take())?;
        let done = match self.task {
            Task::Play => self.play(context, &mut game),
            Task::Analyze => Ok(Outcome::read(analyze(&game))),
        };
        // Mesmo se algo falhou, o que se aprendeu do tabuleiro continua valendo.
        *table = Some(game);
        done
    }
}

/// Só páginas em que ajuda é permitida. O endereço vem da barra do navegador, que fica
/// acima de qualquer coisa que a página desenhe.
fn allowed(tree: &UiSnapshot) -> Result<Venue, ToolError> {
    let fields = tree
        .nodes
        .iter()
        .filter(|node| node.role == Role::TextField);
    let bar = fields.min_by_key(|node| node.bounds.y);
    // Com o cursor nela, pode ter um endereço que ainda não foi aberto.
    let address = bar
        .filter(|bar| !bar.state.focused)
        .and_then(|bar| bar.value.as_deref());
    let venue = address.and_then(Venue::of);
    venue.ok_or(ToolError::NotFairPlay)
}

/// Uma olhada na janela. O que a leitura precisa vale só durante `look`.
fn glance<T>(
    context: &ToolContext<'_>,
    look: impl FnOnce(&Image<'_>) -> Result<T, SeeError>,
) -> Result<T, ToolError> {
    let window = context.window().identity.id;
    let frame = context.platform().capture(CaptureTarget::Window(window))?;
    let image = Image::new(frame.width, frame.height, &frame.rgba).ok_or(SeeError::NoBoard)?;
    Ok(look(&image)?)
}

/// Olha até reconhecer o tabuleiro: uma animação passa em instantes.
fn steady<T>(
    context: &ToolContext<'_>,
    mut look: impl FnMut(&Image<'_>) -> Result<T, SeeError>,
) -> Result<T, ToolError> {
    let mut tries = 1;
    loop {
        match glance(context, &mut look) {
            Err(ToolError::Chess(SeeError::Unclear | SeeError::NoBoard | SeeError::Unknown))
                if tries < TRIES =>
            {
                tries += 1;
                context.pause_in_front(GLANCE)?;
            }
            result => return result,
        }
    }
}

/// Uma casa, em pontos da tela.
fn point_of(context: &ToolContext<'_>, game: &Game, square: Square) -> Result<Point, ToolError> {
    let (x, y) = glance(context, |image| game.point(image, square))?;
    let corner = context.window().bounds;
    context.inside_window(Point {
        x: corner.x.saturating_add(x),
        y: corner.y.saturating_add(y),
    })
}

fn click(context: &ToolContext<'_>, at: Point) -> Result<(), ToolError> {
    context.send(&InputAction::Click {
        at,
        button: MouseButton::Left,
        count: 1,
    })
}

impl Chess {
    fn set_up(&self, context: &ToolContext<'_>, known: Option<Game>) -> Result<Game, ToolError> {
        if let Some(fen) = &self.fen {
            let position = Position::from_fen(fen).map_err(SeeError::from)?;
            let bottom = match self.bottom {
                Some(Side::White) => Color::White,
                Some(Side::Black) => Color::Black,
                // Quem pede ajuda costuma ter a vez.
                None => position.turn(),
            };
            return steady(context, |image| {
                Game::from_position(image, position.clone(), bottom)
            });
        }
        let Some(mut game) = known else {
            return steady(context, Game::start);
        };
        steady(context, |image| game.look(image))?;
        Ok(game)
    }

    fn play(&self, context: &ToolContext<'_>, game: &mut Game) -> Result<Outcome, ToolError> {
        let mut told = Vec::new();
        if game.position().turn() != game.bottom() && !wait_reply(context, game, &mut told)? {
            return Ok(Outcome::read("O outro lado ainda não jogou.".into()));
        }
        if let Some(end) = ending(game) {
            told.push(end);
            return Ok(Outcome::read(told.join(" ")));
        }
        let (mv, why) = self.decide(game)?;
        let position = game.position().clone();
        let next = position.play(mv).map_err(SeeError::from)?;
        make(context, game, mv)?;
        // Só conta como jogado quando aparece no tabuleiro.
        let mut played = false;
        for _ in 0..TRIES * 2 {
            context.pause_in_front(GLANCE)?;
            match glance(context, |image| game.look_after(image, mv)) {
                Ok(Change::Played(moves)) if moves.first() == Some(&mv) => {
                    played = true;
                    if let Some(reply) = moves.get(1) {
                        told.push(format!("O outro lado respondeu {reply}."));
                    }
                    break;
                }
                // Um menu ou uma animação por cima.
                Ok(Change::Nothing)
                | Err(ToolError::Chess(SeeError::Unclear | SeeError::NoBoard)) => {}
                Ok(_) => return Err(ToolError::MoveNotSeen),
                Err(error) => return Err(error),
            }
        }
        if !played {
            return Err(ToolError::MoveNotSeen);
        }
        told.insert(0, format!("Joguei {mv}{why}."));
        if *game.position() == next && ending(game).is_none() {
            wait_reply(context, game, &mut told)?;
        }
        told.push(ending(game).unwrap_or_else(|| {
            let turn = if game.position().turn() == game.bottom() {
                "É a nossa vez."
            } else {
                "O outro lado ainda está pensando."
            };
            format!("{turn} Posição: {}", game.position().fen())
        }));
        Ok(Outcome {
            evidence: Some(Evidence::PixelsChanged {
                tiles: 2,
                total: 64,
            }),
            output: Some(told.join(" ")),
            image: None,
        })
    }

    fn decide(&self, game: &Game) -> Result<(Move, String), ToolError> {
        if let Some(mv) = self.chosen.as_ref().and_then(|text| text.parse().ok()) {
            return Ok((mv, String::new()));
        }
        let effort = Effort {
            time: PLAY,
            ..Effort::default()
        };
        // `ending` já disse que há lances.
        let thought = think(game.position(), game.before(), effort);
        let thought = thought.ok_or(ToolError::MoveNotSeen)?;
        Ok((thought.best, format!(" ({})", score(&thought))))
    }
}

/// Clica na peça, na casa e, numa promoção, na peça escolhida.
fn make(context: &ToolContext<'_>, game: &Game, mv: Move) -> Result<(), ToolError> {
    // Medidos antes do primeiro clique: depois dele o site realça casas.
    let from = point_of(context, game, mv.from)?;
    let to = point_of(context, game, mv.to)?;
    click(context, from)?;
    context.pause_in_front(BETWEEN_CLICKS)?;
    click(context, to)?;
    let Some(kind) = mv.promotion else {
        return Ok(());
    };
    // As opções abrem na casa de chegada e seguem para dentro do tabuleiro, da dama para
    // baixo na ordem de costume.
    let order = [Kind::Queen, Kind::Knight, Kind::Rook, Kind::Bishop];
    let down = order.iter().position(|k| *k == kind).unwrap_or(0);
    let one_square = (to.y - from.y).abs();
    context.pause_in_front(MENU)?;
    let option = Point {
        x: to.x,
        y: to.y + one_square * i32::try_from(down).unwrap_or(0) * (from.y - to.y).signum(),
    };
    click(context, context.inside_window(option)?)
}

/// Espera a vez voltar. `false` se o outro lado não jogou a tempo.
fn wait_reply(
    context: &ToolContext<'_>,
    game: &mut Game,
    told: &mut Vec<String>,
) -> Result<bool, ToolError> {
    for _ in 0..REPLY_GLANCES {
        match glance(context, |image| game.look(image)) {
            Ok(Change::Played(moves)) => {
                let moves: Vec<_> = moves.iter().map(Move::to_string).collect();
                told.push(format!("O outro lado respondeu {}.", moves.join(" e ")));
            }
            Ok(Change::New) => told.push("O tabuleiro mudou para outra posição.".into()),
            Ok(Change::Nothing) => {}
            Err(ToolError::Chess(SeeError::Unclear | SeeError::NoBoard)) => {}
            Err(error) => return Err(error),
        }
        if game.position().turn() == game.bottom() || ending(game).is_some() {
            return Ok(true);
        }
        context.pause_in_front(GLANCE)?;
    }
    Ok(false)
}

fn ending(game: &Game) -> Option<String> {
    match game.status() {
        Status::Checkmate if game.position().turn() == game.bottom() => {
            Some("Xeque-mate: perdemos. A partida acabou.".into())
        }
        Status::Checkmate => Some("Xeque-mate: ganhamos! A partida acabou.".into()),
        Status::Draw => Some("Empate. A partida acabou.".into()),
        Status::Playing | Status::Check => None,
    }
}

fn analyze(game: &Game) -> String {
    if let Some(end) = ending(game) {
        return end;
    }
    let effort = Effort {
        time: ANALYZE,
        ..Effort::default()
    };
    let side = match game.position().turn() {
        Color::White => "brancas",
        Color::Black => "pretas",
    };
    let fen = game.position().fen();
    match think(game.position(), game.before(), effort) {
        Some(thought) => {
            let line: Vec<_> = thought.line.iter().map(Move::to_string).collect();
            format!(
                "Vez das {side}. Melhor lance: {}, {}. Continuação esperada: {}. Olhei {} meios-lances \
                 à frente. Posição: {fen}",
                thought.best,
                score(&thought),
                line.join(" "),
                thought.depth,
            )
        }
        None => format!("Não há lance a sugerir. Posição: {fen}"),
    }
}

/// A nota para quem tem a vez, em peões.
fn score(thought: &Thought) -> String {
    match thought.mate_in {
        Some(moves) if moves > 0 => format!("mate em {moves}"),
        Some(moves) => format!("leva mate em {}", -moves),
        None => {
            let sign = if thought.score < 0 { '-' } else { '+' };
            let pawns = thought.score.unsigned_abs();
            format!("nota {sign}{},{:02}", pawns / 100, pawns % 100)
        }
    }
}
