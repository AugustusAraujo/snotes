# Desenvolvimento

## Estrutura

```
crates/notes-core   núcleo sem GUI: modelo, armazenamento, busca, undo, raster, export, sync (stub)
crates/notes-app    app de desktop com egui/eframe (Windows e Linux)
docs/FEATURES.md    mapa das funcionalidades do app original (4.3.831.0)
.github/workflows   CI (fmt, clippy, testes) e release (binários para download)
```

## Build local

Requisitos: Rust stable. No Linux também: `build-essential pkg-config libxkbcommon-dev libgl1-mesa-dev
libwayland-dev libx11-dev libxkbcommon-x11-dev libfontconfig1-dev libasound2-dev`.

```sh
cargo run -p notes-app                 # rodar o app
cargo test --workspace                 # testes
cargo build --release -p notes-app     # binário em target/release/samsung-notes
```

## Entrada da caneta

* Padrão: eventos `Touch` do egui (pressão via `force`), mouse/dedo como reserva.
* Opcional: `cargo build --features octotablet` compila um módulo de entrada de mesa digitalizadora
  via [octotablet](https://crates.io/crates/octotablet) (pressão, inclinação, borracha da caneta).
  Ele ainda não está ligado à janela do egui; o desenho usa a via padrão acima.

## Dados

O app grava em `Store::default_root()` (`~/.local/share/samsung-notes-rs` no Linux,
`%LOCALAPPDATA%\samsung-notes-rs` no Windows): `library.json`, `settings.json` e
`notes/<id>/note.json` + `media/`. Para testar com outra pasta, defina a variável de ambiente
`SAMSUNG_NOTES_DATA_DIR`.

## Sync

Fora do escopo desta fase. O ponto de extensão está em `notes-core/src/sync.rs`
(`SyncProvider`), e o `Store` avisa o provedor a cada alteração local.
