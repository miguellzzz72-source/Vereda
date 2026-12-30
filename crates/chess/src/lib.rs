//! Xadrez: as regras, uma máquina que pensa lances e a leitura do tabuleiro na tela.
//!
//! Tudo roda aqui no computador: nenhuma imagem e nenhuma posição sai dele.

mod board;
mod evaluate;
mod game;
mod hash;
mod image;
mod moves;
mod places;
mod position;
mod search;
mod sight;

pub use game::{Change, Game, SeeError};
pub use image::Image;
pub use moves::{Move, Status};
pub use places::Venue;
pub use position::{ChessError, Color, Kind, Piece, Position, Square};
pub use search::{Effort, Thought, think};
