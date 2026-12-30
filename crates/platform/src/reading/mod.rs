//! O que todo backend faz com a árvore de acessibilidade, seja de que sistema for:
//! escolher o que mostrar e dar números curtos que não trocam de dono.

mod registry;
mod select;

pub use registry::{Registry, WindowKey};
pub use select::{MAX_NODES, Raw, is_real_focus, select};
