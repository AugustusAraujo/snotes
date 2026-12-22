//! `notes-core`: núcleo do Samsung Notes refeito em Rust, sem dependência de GUI.
//!
//! - [`model`]: notas, pastas, páginas, traços de tinta, canetas, textos, imagens, áudio.
//! - [`store`]: biblioteca em disco (JSON atômico), pastas, lixeira, busca, senha.
//! - [`settings`]: preferências do app.
//! - [`undo`]: desfazer/refazer.
//! - [`raster`] / [`export`]: renderização software e exportação PNG/PDF/TXT.
//! - [`sync`]: ponto de extensão para sincronização (vazio nesta fase).

pub mod export;
pub mod model;
pub mod raster;
pub mod settings;
pub mod store;
pub mod sync;
pub mod undo;

pub use store::{Store, StoreError};
