//! Procura o melhor lance: alfa-beta com aprofundamento gradual.

use std::cmp::Reverse;
use std::collections::HashSet;
use std::time::{Duration, Instant};

use crate::evaluate::{evaluate, value};
use crate::hash::key;
use crate::moves::{Move, Status};
use crate::position::{Kind, Position};

/// Acima disto, a nota quer dizer mate, e a diferença conta os lances até ele.
const MATE: i32 = 30_000;
const MATE_NEAR: i32 = MATE - 500;
const INFINITE: i32 = MATE + 1;
const DEEPEST: usize = 64;
const TABLE_BITS: u32 = 18;
/// Olhar o relógio a cada posição custaria mais que a posição.
const CLOCK_EVERY: u64 = 1_024;

/// Quanto pensar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Effort {
    pub time: Duration,
    /// Lances à frente, contando os dos dois lados.
    pub depth: usize,
}

impl Default for Effort {
    fn default() -> Self {
        Self {
            time: Duration::from_millis(1_500),
            depth: DEEPEST - 1,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Thought {
    pub best: Move,
    /// Em centésimos de peão, para quem tem a vez.
    pub score: i32,
    /// Em quantos lances há mate forçado: positivo a favor, negativo contra.
    pub mate_in: Option<i32>,
    /// A continuação esperada, começando por `best`.
    pub line: Vec<Move>,
    pub depth: usize,
}

#[derive(Clone, Copy)]
enum Bound {
    Exact,
    AtLeast,
    AtMost,
}

#[derive(Clone, Copy)]
struct Entry {
    key: u64,
    best: Option<Move>,
    score: i32,
    depth: i32,
    bound: Bound,
}

struct Search {
    table: Vec<Option<Entry>>,
    /// Lances tranquilos que refutaram algo na mesma profundidade.
    killers: [[Option<Move>; 2]; DEEPEST + 1],
    history: Box<[[i32; 64]; 64]>,
    /// Posições no caminho até aqui: repetir uma empata.
    path: Vec<u64>,
    played: HashSet<u64>,
    deadline: Instant,
    nodes: u64,
    stopped: bool,
}

/// Pensa na posição. `before` são as posições que já apareceram na partida. Devolve
/// `None` se ela acabou.
pub fn think(position: &Position, before: &[Position], effort: Effort) -> Option<Thought> {
    if matches!(position.status(), Status::Checkmate | Status::Draw) {
        return None;
    }
    let mut search = Search {
        table: vec![None; 1 << TABLE_BITS],
        killers: [[None; 2]; DEEPEST + 1],
        history: Box::new([[0; 64]; 64]),
        path: Vec::with_capacity(DEEPEST + 1),
        played: before.iter().map(key).collect(),
        deadline: Instant::now() + effort.time,
        nodes: 0,
        stopped: false,
    };
    // Sem tempo para nada, qualquer lance legal é melhor que nenhum.
    let mut thought = Thought {
        best: *position.moves().first()?,
        score: 0,
        mate_in: None,
        line: Vec::new(),
        depth: 0,
    };
    for depth in 1..=effort.depth.clamp(1, DEEPEST - 1) {
        let score = search.window(position, depth as i32, thought.score);
        if search.stopped {
            break;
        }
        let line = search.line(position, depth);
        let Some(best) = line.first().copied() else {
            break;
        };
        thought = Thought {
            best,
            score,
            mate_in: mate_in(score),
            line,
            depth,
        };
        // Achado o mate, pensar mais não melhora.
        if thought
            .mate_in
            .is_some_and(|n| n.unsigned_abs() as usize * 2 <= depth)
        {
            break;
        }
    }
    Some(thought)
}

fn mate_in(score: i32) -> Option<i32> {
    let plies = MATE - score.abs();
    (score.abs() > MATE_NEAR).then(|| score.signum() * (plies + 1) / 2)
}

impl Search {
    /// Procura perto da nota anterior e alarga se ela cair fora.
    fn window(&mut self, position: &Position, depth: i32, guess: i32) -> i32 {
        let mut margin = 40;
        if depth < 4 {
            margin = INFINITE;
        }
        loop {
            let low = (guess - margin).max(-INFINITE);
            let high = (guess + margin).min(INFINITE);
            let score = self.visit(position, depth, 0, low, high, true);
            if self.stopped || (score > low && score < high) || margin >= INFINITE {
                return score;
            }
            margin = if margin > 600 { INFINITE } else { margin * 4 };
        }
    }

    fn out_of_time(&mut self) -> bool {
        self.nodes += 1;
        if self.nodes.is_multiple_of(CLOCK_EVERY) && Instant::now() >= self.deadline {
            self.stopped = true;
        }
        self.stopped
    }

    fn visit(
        &mut self,
        position: &Position,
        mut depth: i32,
        ply: usize,
        mut alpha: i32,
        beta: i32,
        may_pass: bool,
    ) -> i32 {
        let check = position.in_check();
        if check {
            depth += 1;
        }
        if depth <= 0 || ply >= DEEPEST {
            return self.calm(position, ply, alpha, beta);
        }
        if self.out_of_time() {
            return 0;
        }
        let key = key(position);
        if ply > 0 {
            let repeated = self.path.contains(&key) || self.played.contains(&key);
            if repeated || position.quiet >= 100 {
                return 0;
            }
        }
        let slot = (key >> (64 - TABLE_BITS)) as usize;
        let known = self.table[slot].filter(|entry| entry.key == key);
        if let Some(entry) = known
            && ply > 0
            && entry.depth >= depth
        {
            let score = from_table(entry.score, ply);
            let settles = match entry.bound {
                Bound::Exact => true,
                Bound::AtLeast => score >= beta,
                Bound::AtMost => score <= alpha,
            };
            if settles {
                return score;
            }
        }
        // Se nem passando a vez o adversário melhora, o lance dele foi ruim.
        if may_pass && ply > 0 && !check && depth >= 3 && has_pieces(position) {
            let mut passed = position.clone();
            passed.turn = position.turn.other();
            passed.passant = None;
            let score = -self.visit(&passed, depth - 3, ply + 1, -beta, -beta + 1, false);
            if score >= beta && !self.stopped {
                return if score > MATE_NEAR { beta } else { score };
            }
        }
        let first_alpha = alpha;
        let mut best = (-INFINITE, None);
        let mut tried = 0;
        self.path.push(key);
        for mv in self.ordered(position, known.and_then(|e| e.best), ply, false) {
            if !position.is_safe(mv) {
                continue;
            }
            let next = position.after(mv);
            let quiet = position.piece(mv.to).is_none() && mv.promotion.is_none();
            tried += 1;
            let score = if tried == 1 {
                -self.visit(&next, depth - 1, ply + 1, -beta, -alpha, true)
            } else {
                // Lances tardios e tranquilos raramente são bons: olha menos longe antes.
                let skip = i32::from(quiet && !check && depth >= 3 && tried > 4)
                    + i32::from(quiet && !check && depth >= 6 && tried > 12);
                let mut score =
                    -self.visit(&next, depth - 1 - skip, ply + 1, -alpha - 1, -alpha, true);
                if score > alpha && skip > 0 {
                    score = -self.visit(&next, depth - 1, ply + 1, -alpha - 1, -alpha, true);
                }
                if score > alpha && score < beta {
                    score = -self.visit(&next, depth - 1, ply + 1, -beta, -alpha, true);
                }
                score
            };
            if self.stopped {
                break;
            }
            if score > best.0 {
                best = (score, Some(mv));
            }
            alpha = alpha.max(score);
            if alpha >= beta {
                if quiet {
                    self.reward(mv, depth, ply);
                }
                break;
            }
        }
        self.path.pop();
        if self.stopped {
            return 0;
        }
        if tried == 0 {
            return if check { ply as i32 - MATE } else { 0 };
        }
        let bound = if best.0 >= beta {
            Bound::AtLeast
        } else if best.0 > first_alpha {
            Bound::Exact
        } else {
            Bound::AtMost
        };
        self.table[slot] = Some(Entry {
            key,
            best: best.1,
            score: to_table(best.0, ply),
            depth,
            bound,
        });
        best.0
    }

    /// Só capturas, até a posição assentar: parar no meio de uma troca engana.
    fn calm(&mut self, position: &Position, ply: usize, mut alpha: i32, beta: i32) -> i32 {
        if self.out_of_time() {
            return 0;
        }
        let standing = evaluate(position);
        if standing >= beta || ply >= DEEPEST {
            return standing;
        }
        alpha = alpha.max(standing);
        let mut best = standing;
        for mv in self.ordered(position, None, ply, true) {
            // Nem ganhando a peça a nota chegaria perto.
            let gain = position.piece(mv.to).map_or(100, |p| value(p.kind));
            if mv.promotion.is_none() && standing + gain + 200 < alpha {
                continue;
            }
            if !position.is_safe(mv) {
                continue;
            }
            let score = -self.calm(&position.after(mv), ply + 1, -beta, -alpha);
            if self.stopped {
                return 0;
            }
            best = best.max(score);
            alpha = alpha.max(score);
            if alpha >= beta {
                break;
            }
        }
        best
    }

    /// Primeiro o que costuma ser bom: assim o resto é descartado mais cedo.
    fn ordered(
        &self,
        position: &Position,
        known: Option<Move>,
        ply: usize,
        loud: bool,
    ) -> Vec<Move> {
        let mut moves = position.candidates(loud);
        moves.sort_by_cached_key(|mv| {
            let mover = position.piece(mv.from).map_or(0, |p| value(p.kind));
            let taken = position.piece(mv.to).map_or(0, |p| value(p.kind));
            let promoted = mv.promotion.map_or(0, value);
            Reverse(if Some(*mv) == known {
                i32::MAX
            } else if taken + promoted > 0 {
                // A peça mais valiosa, tomada pela menos valiosa.
                1_000_000 + 10 * (taken + promoted) - mover
            } else if !loud && self.killers[ply.min(DEEPEST)].contains(&Some(*mv)) {
                900_000
            } else {
                self.history[mv.from.index()][mv.to.index()]
            })
        });
        moves
    }

    fn reward(&mut self, mv: Move, depth: i32, ply: usize) {
        let killers = &mut self.killers[ply];
        if killers[0] != Some(mv) {
            killers[1] = killers[0];
            killers[0] = Some(mv);
        }
        let score = &mut self.history[mv.from.index()][mv.to.index()];
        *score = (*score + depth * depth).min(800_000);
    }

    /// A continuação que a tabela guardou.
    fn line(&self, position: &Position, longest: usize) -> Vec<Move> {
        let mut position = position.clone();
        let mut line = Vec::new();
        while line.len() < longest {
            let key = key(&position);
            let entry = self.table[(key >> (64 - TABLE_BITS)) as usize];
            let best = entry.filter(|e| e.key == key).and_then(|e| e.best);
            let Some(next) = best.and_then(|mv| Some((mv, position.play(mv).ok()?))) else {
                break;
            };
            line.push(next.0);
            position = next.1;
        }
        line
    }
}

/// Só com peões, passar a vez pode ser o melhor lance, e a ideia não vale.
fn has_pieces(position: &Position) -> bool {
    let mut mine = position.board.iter().flatten();
    mine.any(|p| p.color == position.turn && !matches!(p.kind, Kind::Pawn | Kind::King))
}

/// Na tabela, o mate é contado a partir da posição, não do começo da procura.
fn to_table(score: i32, ply: usize) -> i32 {
    if score.abs() > MATE_NEAR {
        score + score.signum() * ply as i32
    } else {
        score
    }
}

fn from_table(score: i32, ply: usize) -> i32 {
    if score.abs() > MATE_NEAR {
        score - score.signum() * ply as i32
    } else {
        score
    }
}
