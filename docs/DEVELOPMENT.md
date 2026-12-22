# Desenvolvimento

## Estrutura

```
crates/notes-core   núcleo sem GUI: modelo, armazenamento, busca, undo, raster, export, sync (stub)
crates/notes-app    app com egui/eframe (Windows, Linux e Android): lib notes_app_lib + bin samsung-notes
docs/FEATURES.md    mapa das funcionalidades do app original (4.3.831.0)
.github/workflows   CI (fmt, clippy, testes, APK) e release (binários e APK para download)
```

`crates/notes-app` é uma lib (`notes_app_lib`, `crate-type = ["cdylib", "rlib"]`) que concentra todo o app, mais
um binário de desktop (`src/main.rs`) que só chama `notes_app_lib::run()`. No Android o que vai no APK é a
`cdylib` `libnotes_app_lib.so`; o ponto de entrada é `android_main` em `src/lib.rs`.

## Build local

Requisitos: Rust stable. No Linux também: `build-essential pkg-config libxkbcommon-dev libgl1-mesa-dev
libwayland-dev libx11-dev libxkbcommon-x11-dev libfontconfig1-dev libasound2-dev`.

```sh
cargo run -p notes-app                 # rodar o app
cargo test --workspace                 # testes
cargo build --release -p notes-app     # binário em target/release/samsung-notes
```

## Android (APK)

O eframe 0.33 suporta Android pelo winit 0.30 com o backend `NativeActivity`
(`android-activity` 0.6). As dependências Android ficam em
`[target.'cfg(target_os = "android")'.dependencies]` e não afetam o build de desktop.

Como funciona:

- `src/lib.rs::android_main(app: AndroidApp)` recebe o handle do app, registra
  `app.internal_data_path()` (pasta privada, `/data/user/0/<pacote>/files`) com `set_data_root`, e entrega o
  handle ao winit via `NativeOptions::event_loop_builder` (`with_android_app`).
- `NotesApp::new` usa `data_root()` quando definida; no desktop continua com `Store::default_root()`.
  `notes-core` não foi alterado.
- Exportação: sem `dirs::document_dir()` (Android), o caminho sugerido é `<data_root>/export/<nota>.<ext>`.
- Tela cheia: no Android não são aplicados tamanho mínimo/janela (a `NativeActivity` já ocupa a tela; o tema do
  manifest é `Theme.DeviceDefault.NoActionBar.Fullscreen`).
- Teclado virtual: não há opção a ligar — o `egui-winit` já chama `set_ime_allowed`/`set_ime_cursor_area`
  quando um `TextEdit` ganha foco, e o winit Android traduz isso em `show_ime`. Nenhum atalho de teclado é
  necessário: as ações têm botões.
- Acessibilidade (`accesskit`, ligada por padrão no eframe) é **incompatível** com `android-native-activity`,
  por isso o `eframe` é declarado com `default-features = false` e o `accesskit` é reativado só em
  `[target.'cfg(not(target_os = "android"))'.dependencies]` (junto com as features `winit` que o `default` do
  eframe ligava no desktop).

### Requisitos (sem sudo, tudo no `$HOME`)

```sh
# SDK: command-line-tools (https://developer.android.com/studio#command-line-tools-only)
mkdir -p ~/android-sdk/cmdline-tools
unzip commandlinetools-linux_*_latest.zip -d ~/android-sdk/cmdline-tools
mv ~/android-sdk/cmdline-tools/cmdline-tools ~/android-sdk/cmdline-tools/latest

# JDK 17 (Temurin), necessário para keytool/apksigner e o cargo-apk
mkdir -p ~/jdk17 && tar -xzf OpenJDK17U-jdk_x64_linux_hotspot_*.tar.gz -C ~/jdk17 --strip-components=1

yes | ~/android-sdk/cmdline-tools/latest/bin/sdkmanager --sdk_root=$HOME/android-sdk --licenses
~/android-sdk/cmdline-tools/latest/bin/sdkmanager --sdk_root=$HOME/android-sdk \
  "platform-tools" "platforms;android-34" "build-tools;34.0.0" "ndk;27.2.12479018" "cmake;3.22.1"

rustup target add aarch64-linux-android
cargo install cargo-apk --locked
```

Variáveis de ambiente (ex.: em um `~/android-env.sh`):

```sh
export JAVA_HOME=$HOME/jdk17
export ANDROID_HOME=$HOME/android-sdk
export ANDROID_NDK_ROOT=$ANDROID_HOME/ndk/27.2.12479018
export NDK_HOME=$ANDROID_NDK_ROOT
export PATH=$JAVA_HOME/bin:$ANDROID_HOME/cmdline-tools/latest/bin:$ANDROID_HOME/platform-tools:$PATH
```

### Gerar o APK

```sh
# Só conferir que compila para Android (rápido):
cargo check -p notes-app --lib --target aarch64-linux-android

# APK de desenvolvimento (debug, assinado com ~/.android/debug.keystore, criado automaticamente):
cargo apk build --lib -p notes-app
#   -> target/debug/apk/samsung-notes.apk

# APK release: o cargo-apk NÃO gera keystore para o perfil release; é preciso criar um e apontar por env:
keytool -genkeypair -keystore ~/release.keystore -alias samsung-notes -keyalg RSA -keysize 2048 \
  -validity 10000 -storepass android -keypass android -dname "CN=Samsung Notes Rust, O=Voce, C=BR"
export CARGO_APK_RELEASE_KEYSTORE=~/release.keystore
export CARGO_APK_RELEASE_KEYSTORE_PASSWORD=android
cargo apk build --lib --release -p notes-app
#   -> target/release/apk/samsung-notes.apk
```

- `--lib` é obrigatório: como o pacote tem `[[bin]]` + `[lib]`, sem ele o `cargo-apk` 0.10 constrói e assina o
  APK mas termina com pânico em `cargo-subcommand` ("Bin is not compatible with Cdylib") e exit code ≠ 0.
- Sem `CARGO_APK_RELEASE_KEYSTORE`, o perfil release falha com `MissingReleaseKey`.
- O `AndroidManifest.xml` é gerado pelo cargo-apk a partir de `[package.metadata.android]` no
  `crates/notes-app/Cargo.toml` (pacote `io.github.augustusaraujo.snotes`, label, tema fullscreen,
  `config_changes` para não recriar a activity ao girar/abrir o teclado, `min_sdk 24`/`target_sdk 34`,
  permissões de leitura de mídia). Não há `AndroidManifest.xml` próprio no repositório.
- Instalar/rodar com aparelho ou emulador: `adb install -r target/release/apk/samsung-notes.apk`
  (ou `cargo apk run --lib -p notes-app`; não foi testado no ambiente de desenvolvimento — sem aparelho/emulador).

O CI (`.github/workflows/ci.yml`, job `android`) faz o mesmo em `ubuntu-latest` com `actions/setup-java@v4`
(temurin 17), `android-actions/setup-android@v3`, `sdkmanager "ndk;27.2.12479018"`, `cargo install cargo-apk`
e um keystore descartável gerado com `keytool`. O `release.yml` anexa `samsung-notes-<versão>-android-arm64.apk`
à release; para assinar com uma chave estável (necessária para atualizar uma instalação existente), defina os
secrets `ANDROID_KEYSTORE_BASE64` (keystore em base64) e `ANDROID_KEYSTORE_PASSWORD`.

### Limitações conhecidas no Android

- **Anexar imagem/áudio por caminho** (`/sdcard/...`): as permissões `READ_EXTERNAL_STORAGE` (até o Android 12)
  e `READ_MEDIA_IMAGES`/`READ_MEDIA_AUDIO` (Android 13+) estão declaradas no manifest, mas no Android 6+ elas
  precisam ser concedidas em tempo de execução e o app **não pede** (isso exigiria chamar a API Java via JNI).
  Workaround: `adb shell pm grant io.github.augustusaraujo.snotes android.permission.READ_MEDIA_IMAGES`.
  Drag-and-drop não existe no Android; os botões de caminho continuam.
- **Exportar**: o arquivo vai para a pasta privada do app (`files/export/`). Num APK release não é acessível
  sem root (não há "compartilhar"/SAF). Num build debug dá para usar
  `adb exec-out run-as io.github.augustusaraujo.snotes cat files/export/<arquivo> > <arquivo>`.
- Sem seletor de arquivo do sistema (os diálogos pedem o caminho digitado).
- Sem ícone personalizado (o manifest do cargo-apk não inclui `res/`; é usado o ícone padrão do sistema).
- `octotablet` (mesa digitalizadora) é só para desktop; no Android a tinta usa eventos de toque com pressão.
- O APK é arm64-v8a apenas (`build_targets`), testado em compilação; a execução em dispositivo/emulador não foi
  verificada no ambiente de build (sem aparelho).

## Entrada da caneta

* Padrão: eventos `Touch` do egui (pressão via `force`), mouse/dedo como reserva.
* Ponta de borracha e botões da caneta: o egui-winit/winit 0.30 descartam o tipo de ponta e os botões,
  então eles são lidos por fora do egui em `platform_input.rs`: no Windows por um subclass da janela
  (`WM_POINTER*`), no Linux Wayland pelo [octotablet](https://crates.io/crates/octotablet)
  (`cargo build --features octotablet`). No X11 não há backend (limitação). As preferências
  (`ui-prefs.json`) ficam em Configurações → Caneta.

## Dados

O app grava em `Store::default_root()` (`~/.local/share/samsung-notes-rs` no Linux,
`%LOCALAPPDATA%\samsung-notes-rs` no Windows): `library.json`, `settings.json` e
`notes/<id>/note.json` + `media/`. Para testar com outra pasta, defina a variável de ambiente
`SAMSUNG_NOTES_DATA_DIR`.

## Sync

Fora do escopo desta fase. O ponto de extensão está em `notes-core/src/sync.rs`
(`SyncProvider`), e o `Store` avisa o provedor a cada alteração local.
