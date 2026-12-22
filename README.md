<!-- Troque AugustusAraujo/snotes pelo caminho real do repositório (ex.: seu-usuario/samsung-notes-rust). -->
# Samsung Notes (Rust)

Remake independente do Samsung Notes para Windows, Linux e Android, escrito em Rust com [egui](https://github.com/emilk/egui)
(eframe/winit/glow), com suporte a caneta e pressão.

[![CI](https://github.com/AugustusAraujo/snotes/actions/workflows/ci.yml/badge.svg)](https://github.com/AugustusAraujo/snotes/actions/workflows/ci.yml)
[![Release](https://github.com/AugustusAraujo/snotes/actions/workflows/release.yml/badge.svg)](https://github.com/AugustusAraujo/snotes/actions/workflows/release.yml)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)

> Projeto de fã, sem qualquer afiliação com a Samsung. "Samsung Notes" e "S Pen" são marcas da Samsung Electronics.

## Download

### Releases (versões taggeadas)

Cada tag `v*` publica uma [GitHub Release](https://github.com/AugustusAraujo/snotes/releases) com:

| Plataforma | Arquivo |
|---|---|
| Linux x86_64 (glibc, X11/Wayland) | `samsung-notes-<versão>-linux-x86_64.tar.gz` |
| Windows x86_64 | `samsung-notes-<versão>-windows-x86_64.zip` |
| Android arm64 (Android 7.0+, APK) | `samsung-notes-<versão>-android-arm64.apk` |

O corpo da release traz os links diretos e os checksums SHA-256 de cada pacote.

- **Linux:** extraia e execute `./samsung-notes`. É preciso ter `fontconfig`, `alsa` (libasound) e um servidor
  gráfico X11 ou Wayland com `xkbcommon`.
- **Windows:** extraia e execute `samsung-notes.exe`.
- **Android:** instale o `.apk` (permita "instalar apps de fontes desconhecidas"). O app roda em tela cheia,
  usa o teclado virtual do sistema nos campos de texto e guarda os dados na pasta privada do app
  (`/data/user/0/io.github.augustusaraujo.snotes/files`). Exportações ficam em `files/export/` dessa pasta —
  ela é privada do app, então num APK release os arquivos exportados não saem do aparelho sem root (ainda não há
  "compartilhar"/SAF; num build de desenvolvimento, `debuggable`, dá para usar
  `adb exec-out run-as io.github.augustusaraujo.snotes cat files/export/<arquivo> > <arquivo>`).
  Anexar imagem/áudio por caminho de `/sdcard` requer a permissão de armazenamento concedida via
  `adb shell pm grant io.github.augustusaraujo.snotes android.permission.READ_MEDIA_IMAGES` (o app ainda não
  pede a permissão na tela).

### Build da branch principal

A cada push na branch principal, o CI publica o binário cru como artefato do Actions
(`samsung-notes-<ubuntu|windows>-latest-<sha>` e o `samsung-notes-android-arm64-<sha>.apk`, retidos por 14 dias) em
[Actions → CI](https://github.com/AugustusAraujo/snotes/actions/workflows/ci.yml). Basta abrir o último run verde
e rolar até "Artifacts".

## Funcionalidades

O que a versão Rust **0.1** cobre hoje:

**Biblioteca (tela principal)**
- Biblioteca com pastas (cadernos), favoritos e lixeira com retenção de 30 dias (restaurar / esvaziar)
- Busca por título e conteúdo; ordenação por data de criação/modificação e favoritos primeiro
- 4 modos de exibição: grade grande, grade pequena, lista e lista simples

**Editor**
- Tinta sensível à pressão; a ponta de borracha e o botão lateral da caneta trocam a ferramenta automaticamente
- 26 tipos de caneta (caneta, lápis, pincéis, marcadores, giz, destacador…), borracha, texto, imagem e áudio anexado
- Desfazer / refazer e zoom
- Páginas A4, página longa e rolagem infinita, com fundo pautado, em grade ou pontilhado

**Exportação e segurança**
- Exportar nota em PNG, PDF e TXT
- Bloqueio de nota com senha
- Temas claro e escuro

**Previsto (ainda não implementado)**
- Sync / nuvem (a interface `SyncProvider` já existe como ponto de extensão em `notes-core/src/sync.rs`)
- Note Assist (IA: resumir, corrigir, traduzir)
- Importar PDF
- Tabelas e equações
- Capas de nota
- Reconhecimento de manuscrito (HWR → texto)
- Exportar PPTX

## Como compilar

Requisitos: Rust stable. No Linux também os pacotes abaixo (X11/Wayland/fontconfig/ALSA, exigidos pelo egui):

```sh
sudo apt-get install -y build-essential pkg-config libxkbcommon-dev libgl1-mesa-dev \
  libwayland-dev libx11-dev libxkbcommon-x11-dev libfontconfig1-dev libasound2-dev libudev-dev
```

```sh
cargo run -p notes-app                 # rodar o app
cargo test --workspace                 # testes
cargo build --release -p notes-app     # binário em target/release/samsung-notes
cargo apk build --lib --release -p notes-app   # APK Android: target/release/apk/samsung-notes.apk (ver docs/DEVELOPMENT.md)
```

O binário não tem interface de linha de comando; ao abrir, o app mostra a biblioteca.

### Entrada da caneta

- Padrão: eventos `Touch` do egui (pressão via `force`); mouse/dedo funcionam como reserva.
- Ponta de borracha e botões laterais da caneta alternam a ferramenta sozinhos e voltam ao levantar a caneta
  (Windows: leitura direta do sistema; Linux Wayland: `cargo build --features octotablet`;
  Linux X11: ainda sem suporte). As ações dos botões ficam em Configurações → Caneta.

### Dados

O app grava em `Store::default_root()` — `~/.local/share/samsung-notes-rs` no Linux e
`%LOCALAPPDATA%\samsung-notes-rs` no Windows: `library.json`, `settings.json` e `notes/<id>/note.json` + `media/`.
Para testar com outra pasta, defina a variável de ambiente `SAMSUNG_NOTES_DATA_DIR`.

## Estrutura do projeto

```
crates/notes-core   núcleo sem GUI: modelo, armazenamento, busca, undo, raster, export, sync (stub)
crates/notes-app    app com egui/eframe (Windows, Linux e Android): lib `notes_app_lib` + bin `samsung-notes`
docs/FEATURES.md    mapa das funcionalidades do app original (4.3.831.0)
.github/workflows   CI (fmt, clippy, testes) e release (binários para download)
```

### CI e release

- `ci.yml` — em cada push na branch principal e em cada PR: `cargo fmt --check` e `clippy -D warnings` (Ubuntu),
  `cargo test --workspace` (Ubuntu + Windows), `cargo build --release -p notes-app` (Ubuntu + Windows) com
  upload do binário como artefato, e um job `android` (`cargo apk build`) que publica o `.apk` como artefato.
  Runs antigos da mesma branch são cancelados automaticamente.
- `release.yml` — em cada tag `v*`: valida que a versão da tag bate com `workspace.package.version` do
  `Cargo.toml`, compila em Ubuntu e Windows, empacota (`.tar.gz` com o binário + `README.txt` no Linux,
  `.zip` com o `samsung-notes.exe` no Windows), gera checksums SHA-256 e publica a GitHub Release com os
  arquivos anexados. Em Ubuntu também compila o Android (`cargo apk build --release`) e anexa
  `samsung-notes-<versão>-android-arm64.apk`, com o link no corpo da release.

## Licença

MIT. Projeto independente, **sem afiliação com a Samsung**.
