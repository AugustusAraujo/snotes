//! Armazenamento local da biblioteca.
//!
//! Layout no disco (`root`):
//! ```text
//! library.json          pastas + metadados de todas as notas
//! settings.json         preferências do app
//! notes/<id-hex>/note.json      documento (páginas, traços, textos)
//! notes/<id-hex>/media/*        imagens/áudios copiados para dentro da nota
//! ```
//! Tudo é gravado de forma atômica (escrever em `.tmp` e renomear).
//!
//! Senha: é guardado apenas o hash SHA-256 (hex) de `"samsung-notes:" + senha`,
//! sem salt. É simples e suficiente para impedir abertura casual; não é um
//! substituto para um KDF dedicado (scrypt/argon2).

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use sha2::{Digest, Sha256};

use crate::model::{
    now_millis, CoverStyle, Document, Folder, Id, NoteKind, NoteMeta, PageBackground, PageLayout,
};
use crate::settings::{AppSettings, SortOrder};
use crate::sync::{LocalChange, SyncProvider};

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("nota não encontrada: {0}")]
    NoteNotFound(Id),
    #[error("pasta não encontrada: {0}")]
    FolderNotFound(Id),
    #[error("pasta já existe com este nome")]
    DuplicateFolderName,
    #[error("uma pasta não pode ficar dentro de si mesma")]
    FolderCycle,
    #[error("nota está bloqueada por senha")]
    Locked(Id),
    #[error("senha incorreta")]
    WrongPassword,
    #[error("nenhuma senha definida; defina uma senha nas configurações")]
    NoPassword,
    #[error("arquivo inválido: {0}")]
    Corrupt(String),
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
}

pub type Result<T> = std::result::Result<T, StoreError>;

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize, PartialEq)]
pub struct Library {
    pub version: u32,
    pub folders: Vec<Folder>,
    pub notes: Vec<NoteMeta>,
}

/// Escopo de listagem na biblioteca.
#[derive(Debug, Clone, PartialEq)]
pub enum NoteScope {
    /// Todas as notas fora da lixeira.
    All,
    Favorites,
    /// Notas de uma pasta (sem subpastas).
    Folder(Id),
    /// Notas de uma pasta incluindo subpastas.
    FolderRecursive(Id),
    Trash,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SearchHit {
    pub note: NoteMeta,
    /// Trecho com o termo encontrado (texto da nota), se houver.
    pub snippet: Option<String>,
    /// Em que campo bateu.
    pub field: SearchField,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchField {
    Title,
    Tags,
    Content,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TagCount {
    pub tag: String,
    pub count: usize,
}

/// Armazenamento local. Não é `Sync` (acessado por uma thread, a da interface).
pub struct Store {
    pub root: PathBuf,
    library: Library,
    settings: AppSettings,
    sync: Vec<Box<dyn SyncProvider>>,
    /// Cache dos documentos carregados (id -> documento).
    docs: HashMap<Id, Document>,
    /// Texto plano indexado por nota para busca (id -> (modified, texto)), invalidado quando `modified` muda.
    search_cache: RefCell<HashMap<Id, (u64, String)>>,
}

const LIBRARY_VERSION: u32 = 1;
const MAX_TAGS: usize = 20;
const MAX_TAG_LEN: usize = 30;
const MAX_TITLE_LEN: usize = 200;
const SNIPPET_LEN: usize = 80;

// ---------------------------------------------------------------------------
// Funções livres
// ---------------------------------------------------------------------------

/// Grava `content` em `path` de forma atômica (`<path>.tmp` + rename).
fn write_atomic(path: &Path, content: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut tmp = path.as_os_str().to_os_string();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    std::fs::write(&tmp, content)?;
    std::fs::rename(&tmp, path)
}

/// Lê um JSON de `path`. Se não existe, devolve `None`. Se está corrompido,
/// renomeia para `.bak-<timestamp>` e devolve `None` (o app começa um novo).
fn read_json_or_backup<T: serde::de::DeserializeOwned>(path: &Path) -> Result<Option<T>> {
    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    match serde_json::from_slice::<T>(&bytes) {
        Ok(v) => Ok(Some(v)),
        Err(_) => {
            let bak = path.with_file_name(format!(
                "{}.bak-{}",
                path.file_name().and_then(|n| n.to_str()).unwrap_or("file"),
                now_millis()
            ));
            let _ = std::fs::rename(path, bak);
            Ok(None)
        }
    }
}

/// Título mostrado na lista (título real ou tipo da nota).
pub fn display_title(note: &NoteMeta, kind: NoteKind) -> String {
    let t = note.title.trim();
    if t.is_empty() {
        kind.label().to_string()
    } else {
        t.to_string()
    }
}

/// Remove acentos de um caractere (Latin-1 Supplement e Latin Extended-A).
/// Devolve até 3 ASCII; `None` se não há mapeamento.
fn unaccent_char(c: char) -> Option<&'static str> {
    Some(match c {
        'À' | 'Á' | 'Â' | 'Ã' | 'Ä' | 'Å' | 'Ā' | 'Ă' | 'Ą' | 'Ǎ' => "A",
        'Æ' => "AE",
        'Ç' | 'Ć' | 'Ĉ' | 'Ċ' | 'Č' => "C",
        'Ď' | 'Đ' => "D",
        'È' | 'É' | 'Ê' | 'Ë' | 'Ē' | 'Ĕ' | 'Ė' | 'Ę' | 'Ě' => "E",
        'Ñ' => "N",
        'Ì' | 'Í' | 'Î' | 'Ï' | 'Ĩ' | 'Ī' | 'Ĭ' | 'Į' | 'İ' | 'Ǐ' => "I",
        'Ð' => "D",
        'Ł' => "L",
        'Ò' | 'Ó' | 'Ô' | 'Õ' | 'Ö' | 'Ø' | 'Ō' | 'Ŏ' | 'Ő' | 'Ơ' | 'Ǒ' | 'Œ' => "O",
        'Ŕ' | 'Ŗ' | 'Ř' => "R",
        'Ś' | 'Ŝ' | 'Ş' | 'Š' | 'Ș' => "S",
        'Ţ' | 'Ť' | 'Ŧ' | 'Ț' => "T",
        'Ù' | 'Ú' | 'Û' | 'Ü' | 'Ũ' | 'Ū' | 'Ŭ' | 'Ů' | 'Ű' | 'Ų' | 'Ư' | 'Ǔ' => "U",
        'Ŵ' => "W",
        'Ý' | 'Ŷ' | 'Ÿ' => "Y",
        'Ź' | 'Ż' | 'Ž' | 'Ƶ' => "Z",
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' | 'ă' | 'ą' | 'ǎ' => "a",
        'æ' => "ae",
        'ç' | 'ć' | 'ĉ' | 'ċ' | 'č' => "c",
        'ď' | 'đ' => "d",
        'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ĕ' | 'ė' | 'ę' | 'ě' => "e",
        'ń' | 'ņ' | 'ň' | 'ŉ' => "n",
        'ì' | 'í' | 'î' | 'ï' | 'ĩ' | 'ī' | 'ĭ' | 'į' | 'ı' | 'ǐ' => "i",
        'ð' => "d",
        'ł' => "l",
        'ñ' => "n",
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' | 'ŏ' | 'ő' | 'ơ' | 'ǒ' | 'œ' => "o",
        'ŕ' | 'ŗ' | 'ř' => "r",
        'ś' | 'ŝ' | 'ş' | 'š' | 'ș' => "s",
        'ß' => "ss",
        'ţ' | 'ť' | 'ŧ' | 'ț' => "t",
        'ù' | 'ú' | 'û' | 'ü' | 'ũ' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų' | 'ư' | 'ǔ' => "u",
        'ŵ' => "w",
        'ý' | 'ÿ' | 'ŷ' => "y",
        'ź' | 'ż' | 'ž' | 'ƶ' => "z",
        _ => return None,
    })
}

/// Minúsculas + sem acentos (Latin-1 Supplement e Latin Extended-A).
pub fn unaccent(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if c.is_ascii() {
            out.push(c.to_ascii_lowercase());
            continue;
        }
        for lc in c.to_lowercase() {
            match unaccent_char(lc) {
                Some(r) => out.push_str(r),
                None => out.push(lc),
            }
        }
    }
    out
}

/// `normalize` + mapa da posição de cada char normalizado para o índice do
/// char original correspondente (mesmo tamanho da string devolvida).
fn normalize_with_map(s: &str) -> (String, Vec<usize>) {
    let mut out = String::with_capacity(s.len());
    let mut map = Vec::new();
    let mut in_space = true;
    for (i, c) in s.chars().enumerate() {
        if c.is_whitespace() {
            if !in_space {
                out.push(' ');
                map.push(i);
                in_space = true;
            }
            continue;
        }
        in_space = false;
        if c.is_ascii() {
            out.push(c.to_ascii_lowercase());
            map.push(i);
            continue;
        }
        for lc in c.to_lowercase() {
            match unaccent_char(lc) {
                Some(r) => {
                    for ch in r.chars() {
                        out.push(ch);
                        map.push(i);
                    }
                }
                None => {
                    out.push(lc);
                    map.push(i);
                }
            }
        }
    }
    (out, map)
}

/// Normaliza texto para busca: minúsculas, sem acentos (`unaccent`), espaços colapsados.
pub fn normalize(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_space = true;
    for c in unaccent(s).chars() {
        if c.is_whitespace() {
            if !in_space {
                out.push(' ');
                in_space = true;
            }
        } else {
            out.push(c);
            in_space = false;
        }
    }
    while out.ends_with(' ') {
        out.pop();
    }
    out
}

/// Compara dois slices de bytes percorrendo todos os bytes (tempo ~constante).
fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b) {
        diff |= x ^ y;
    }
    diff == 0
}

fn hash_password(password: &str) -> String {
    let mut h = Sha256::new();
    h.update(b"samsung-notes:");
    h.update(password.as_bytes());
    h.finalize().iter().map(|b| format!("{:02x}", b)).collect()
}

fn folder_name_key(name: &str) -> String {
    name.trim().to_lowercase()
}

/// Trecho de até `SNIPPET_LEN` caracteres do texto original em torno da
/// primeira ocorrência (já normalizada) do termo, com "…" nas bordas cortadas.
fn make_snippet(text: &str, term_norm: &str) -> Option<String> {
    let (norm, map) = normalize_with_map(text);
    let pos = norm.find(term_norm)?;
    let total = text.chars().count();
    let center = map.get(pos).copied().unwrap_or(0);
    let start = center.saturating_sub(SNIPPET_LEN / 2).min(total);
    let end = (start + SNIPPET_LEN).min(total);
    let mut s: String = text.chars().skip(start).take(end - start).collect();
    if start > 0 {
        s = format!("…{}", s);
    }
    if end < total {
        s.push('…');
    }
    Some(s)
}

// ---------------------------------------------------------------------------
// Store
// ---------------------------------------------------------------------------

impl Store {
    /// Retenção padrão da lixeira (dias).
    pub const TRASH_RETENTION: Duration = Duration::from_secs(30 * 24 * 60 * 60);

    // -- abertura -------------------------------------------------------------

    /// Abre (ou cria) uma biblioteca em `root`. Também remove da lixeira o que passou de 30 dias.
    pub fn open(root: impl Into<PathBuf>) -> Result<Store> {
        let root = root.into();
        std::fs::create_dir_all(root.join("notes"))?;

        let library_path = root.join("library.json");
        let settings_path = root.join("settings.json");
        let library: Library = read_json_or_backup(&library_path)?.unwrap_or_default();
        let settings: AppSettings = read_json_or_backup(&settings_path)?.unwrap_or_default();

        let mut store = Store {
            root,
            library,
            settings,
            sync: Vec::new(),
            docs: HashMap::new(),
            search_cache: RefCell::new(HashMap::new()),
        };
        // Arquivos ausentes (ou corrompidos, que viraram .bak) passam a existir.
        if !library_path.is_file() {
            store.save_library()?;
        }
        if !settings_path.is_file() {
            store.save_settings()?;
        }

        // Remove do índice notas cujo note.json não existe.
        let notes_dir = store.root.join("notes");
        let before = store.library.notes.len();
        store
            .library
            .notes
            .retain(|n| notes_dir.join(n.id.hex()).join("note.json").is_file());
        if store.library.notes.len() != before {
            store.save_library()?;
        }
        store.purge_expired_trash()?;
        Ok(store)
    }

    /// Diretório padrão de dados do app (`dirs`), ex.: `~/.local/share/samsung-notes-rs`.
    pub fn default_root() -> Result<PathBuf> {
        if let Ok(dir) = std::env::var("SAMSUNG_NOTES_DATA_DIR") {
            if !dir.trim().is_empty() {
                return Ok(PathBuf::from(dir));
            }
        }
        let base = dirs::data_local_dir()
            .or_else(dirs::data_dir)
            .ok_or_else(|| {
                std::io::Error::new(
                    std::io::ErrorKind::NotFound,
                    "diretório de dados do usuário não encontrado",
                )
            })?;
        Ok(base.join("samsung-notes-rs"))
    }

    fn library_path(&self) -> PathBuf {
        self.root.join("library.json")
    }

    fn settings_path(&self) -> PathBuf {
        self.root.join("settings.json")
    }

    /// Diretório da nota no disco.
    pub fn note_dir(&self, id: Id) -> PathBuf {
        self.root.join("notes").join(id.hex())
    }

    fn note_json_path(&self, id: Id) -> PathBuf {
        self.note_dir(id).join("note.json")
    }

    /// Caminho absoluto de uma mídia relativa ao diretório da nota.
    pub fn resolve_media(&self, note: Id, rel: &str) -> PathBuf {
        self.note_dir(note).join(rel)
    }

    fn save_library(&mut self) -> Result<()> {
        let mut lib = self.library.clone();
        lib.version = LIBRARY_VERSION;
        let bytes = serde_json::to_vec_pretty(&lib)?;
        write_atomic(&self.library_path(), &bytes)?;
        self.notify_sync(&LocalChange::FolderChanged, None);
        Ok(())
    }

    fn notify_sync(&mut self, change: &LocalChange, note_path: Option<&Path>) {
        for p in &mut self.sync {
            p.on_local_change(change, note_path);
        }
    }

    fn note_index(&self, id: Id) -> Option<usize> {
        self.library.notes.iter().position(|n| n.id == id)
    }

    fn folder_index(&self, id: Id) -> Option<usize> {
        self.library.folders.iter().position(|f| f.id == id)
    }

    fn folder_name_taken(&self, parent: Option<Id>, name: &str, except: Option<Id>) -> bool {
        let key = folder_name_key(name);
        self.library.folders.iter().any(|f| {
            f.parent == parent && f.id != except.unwrap_or(Id(0)) && folder_name_key(&f.name) == key
        })
    }

    // -- configurações ----------------------------------------------------------

    pub fn settings(&self) -> &AppSettings {
        &self.settings
    }

    pub fn settings_mut(&mut self) -> &mut AppSettings {
        &mut self.settings
    }

    /// Persiste `settings.json`.
    pub fn save_settings(&mut self) -> Result<()> {
        let bytes = serde_json::to_vec_pretty(&self.settings)?;
        write_atomic(&self.settings_path(), &bytes)?;
        self.notify_sync(&LocalChange::SettingsChanged, None);
        Ok(())
    }

    // -- senha / bloqueio -------------------------------------------------------

    /// Define a senha do app (guarda apenas o hash). Substitui a anterior.
    pub fn set_password(&mut self, password: &str) -> Result<()> {
        self.settings.password_hash = Some(hash_password(password));
        self.save_settings()
    }

    pub fn has_password(&self) -> bool {
        self.settings
            .password_hash
            .as_ref()
            .is_some_and(|h| !h.is_empty())
    }

    /// Confere a senha. `Ok(true)` se estiver correta; `Err(NoPassword)` se nenhuma foi definida.
    pub fn check_password(&self, password: &str) -> Result<bool> {
        match &self.settings.password_hash {
            Some(h) if !h.is_empty() => Ok(constant_time_eq(
                h.as_bytes(),
                hash_password(password).as_bytes(),
            )),
            _ => Err(StoreError::NoPassword),
        }
    }

    /// Bloqueia/desbloqueia uma nota. Bloquear exige que haja senha.
    pub fn set_locked(&mut self, id: Id, locked: bool) -> Result<()> {
        if locked && !self.has_password() {
            return Err(StoreError::NoPassword);
        }
        let i = self.note_index(id).ok_or(StoreError::NoteNotFound(id))?;
        self.library.notes[i].locked = locked;
        if locked {
            self.docs.remove(&id);
            self.search_cache.borrow_mut().remove(&id);
        }
        self.save_library()
    }

    // -- pastas ----------------------------------------------------------------

    pub fn library(&self) -> &Library {
        &self.library
    }

    pub fn folder(&self, id: Id) -> Option<&Folder> {
        self.library.folders.iter().find(|f| f.id == id)
    }

    /// Pastas filhas diretas de `parent` (None = raiz), ordenadas por nome.
    pub fn folder_children(&self, parent: Option<Id>) -> Vec<&Folder> {
        let mut v: Vec<&Folder> = self
            .library
            .folders
            .iter()
            .filter(|f| f.parent == parent)
            .collect();
        v.sort_by(|a, b| {
            a.name
                .to_lowercase()
                .cmp(&b.name.to_lowercase())
                .then_with(|| a.name.cmp(&b.name))
        });
        v
    }

    /// Todos os descendentes de `id` (incluindo `id`).
    pub fn folder_subtree(&self, id: Id) -> Vec<Id> {
        let mut out = Vec::new();
        let mut queue = std::collections::VecDeque::new();
        queue.push_back(id);
        while let Some(cur) = queue.pop_front() {
            out.push(cur);
            for f in &self.library.folders {
                if f.parent == Some(cur) {
                    queue.push_back(f.id);
                }
            }
        }
        out
    }

    fn check_new_parent(&self, new_parent: Option<Id>) -> Result<()> {
        if let Some(p) = new_parent {
            if self.folder_index(p).is_none() {
                return Err(StoreError::FolderNotFound(p));
            }
        }
        Ok(())
    }

    /// Cria uma pasta. Nome vazio vira "Nova pasta"; nome repetido no mesmo pai dá erro.
    pub fn create_folder(&mut self, parent: Option<Id>, name: &str, color: u32) -> Result<Folder> {
        self.check_new_parent(parent)?;
        let name = name.trim();
        let name = if name.is_empty() { "Nova pasta" } else { name };
        if self.folder_name_taken(parent, name, None) {
            return Err(StoreError::DuplicateFolderName);
        }
        let folder = Folder {
            id: Id::new(),
            name: name.to_string(),
            color,
            parent,
            created: now_millis(),
        };
        self.library.folders.push(folder.clone());
        self.save_library()?;
        Ok(folder)
    }

    pub fn rename_folder(&mut self, id: Id, name: &str) -> Result<()> {
        let i = self
            .folder_index(id)
            .ok_or(StoreError::FolderNotFound(id))?;
        let name = name.trim();
        let name = if name.is_empty() { "Nova pasta" } else { name };
        let parent = self.library.folders[i].parent;
        if self.folder_name_taken(parent, name, Some(id)) {
            return Err(StoreError::DuplicateFolderName);
        }
        self.library.folders[i].name = name.to_string();
        self.save_library()
    }

    pub fn set_folder_color(&mut self, id: Id, color: u32) -> Result<()> {
        let i = self
            .folder_index(id)
            .ok_or(StoreError::FolderNotFound(id))?;
        self.library.folders[i].color = color;
        self.save_library()
    }

    /// Move uma pasta para outra pasta pai (None = raiz). Recusa ciclos.
    pub fn move_folder(&mut self, id: Id, new_parent: Option<Id>) -> Result<()> {
        if self.folder_index(id).is_none() {
            return Err(StoreError::FolderNotFound(id));
        }
        self.check_new_parent(new_parent)?;
        if let Some(p) = new_parent {
            if p == id || self.folder_subtree(id).contains(&p) {
                return Err(StoreError::FolderCycle);
            }
        }
        let name = self.library.folders[self.folder_index(id).unwrap()]
            .name
            .clone();
        if self.folder_name_taken(new_parent, &name, Some(id)) {
            return Err(StoreError::DuplicateFolderName);
        }
        let i = self.folder_index(id).unwrap();
        self.library.folders[i].parent = new_parent;
        self.save_library()
    }

    /// Apaga uma pasta: a pasta, suas subpastas e todas as notas vão para a lixeira.
    pub fn delete_folder(&mut self, id: Id) -> Result<()> {
        if self.folder_index(id).is_none() {
            return Err(StoreError::FolderNotFound(id));
        }
        let subtree = self.folder_subtree(id);
        let now = now_millis();
        for n in &mut self.library.notes {
            if n.folder_id.is_some_and(|f| subtree.contains(&f)) {
                n.folder_id = None;
                if n.trashed.is_none() {
                    n.trashed = Some(now);
                }
            }
        }
        self.library.folders.retain(|f| !subtree.contains(&f.id));
        self.save_library()
    }

    /// Quantidade de notas (fora da lixeira) em uma pasta.
    pub fn note_count_in_folder(&self, id: Id, include_subfolders: bool) -> usize {
        let ids = if include_subfolders {
            self.folder_subtree(id)
        } else {
            vec![id]
        };
        self.library
            .notes
            .iter()
            .filter(|n| n.trashed.is_none() && n.folder_id.is_some_and(|f| ids.contains(&f)))
            .count()
    }

    // -- notas -------------------------------------------------------------------

    pub fn note(&self, id: Id) -> Option<&NoteMeta> {
        self.library.notes.iter().find(|n| n.id == id)
    }

    pub fn notes(&self) -> &[NoteMeta] {
        &self.library.notes
    }

    fn note_mut(&mut self, id: Id) -> Result<&mut NoteMeta> {
        let i = self.note_index(id).ok_or(StoreError::NoteNotFound(id))?;
        Ok(&mut self.library.notes[i])
    }

    /// Grava o documento no disco (sem tocar em metadados/cache).
    fn write_document(&self, id: Id, doc: &Document) -> Result<()> {
        let bytes = serde_json::to_vec_pretty(doc)?;
        write_atomic(&self.note_json_path(id), &bytes)?;
        Ok(())
    }

    fn read_document(&self, id: Id) -> Result<Document> {
        let path = self.note_json_path(id);
        let bytes = std::fs::read(&path).map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                StoreError::Corrupt(format!("{} ausente", path.display()))
            } else {
                e.into()
            }
        })?;
        serde_json::from_slice(&bytes)
            .map_err(|e| StoreError::Corrupt(format!("{}: {}", path.display(), e)))
    }

    /// Cria uma nota com uma página no layout/fundo dados e já grava no disco.
    pub fn create_note(
        &mut self,
        folder: Option<Id>,
        layout: PageLayout,
        background: PageBackground,
    ) -> Result<(NoteMeta, Document)> {
        self.check_new_parent(folder)?;
        let now = now_millis();
        let meta = NoteMeta {
            id: Id::new(),
            title: String::new(),
            folder_id: folder,
            created: now,
            modified: now,
            pinned: false,
            tags: Vec::new(),
            locked: false,
            trashed: None,
            cover: None,
        };
        let doc = Document::new(layout, background);
        std::fs::create_dir_all(self.note_dir(meta.id))?;
        self.write_document(meta.id, &doc)?;
        self.library.notes.push(meta.clone());
        self.docs.insert(meta.id, doc.clone());
        self.save_library()?;
        Ok((meta, doc))
    }

    /// Carrega o documento (do cache ou do disco). Notas bloqueadas dão `Err(Locked)`.
    pub fn load_document(&mut self, id: Id) -> Result<Document> {
        if self.note(id).is_some_and(|n| n.locked) {
            return Err(StoreError::Locked(id));
        }
        self.load_document_unlocked(id)
    }

    /// Carrega o documento mesmo se estiver bloqueada (use só depois de confirmar a senha).
    pub fn load_document_unlocked(&mut self, id: Id) -> Result<Document> {
        if self.note_index(id).is_none() {
            return Err(StoreError::NoteNotFound(id));
        }
        if let Some(d) = self.docs.get(&id) {
            return Ok(d.clone());
        }
        let doc = self.read_document(id)?;
        self.docs.insert(id, doc.clone());
        Ok(doc)
    }

    /// Grava o documento, atualiza `modified` e avisa o sync.
    pub fn save_document(&mut self, id: Id, doc: &Document) -> Result<()> {
        if self.note_index(id).is_none() {
            return Err(StoreError::NoteNotFound(id));
        }
        self.write_document(id, doc)?;
        let modified = now_millis();
        let n = self.note_mut(id)?;
        n.modified = modified;
        self.docs.insert(id, doc.clone());
        self.search_cache.borrow_mut().remove(&id);
        self.save_library()?;
        let path = self.note_json_path(id);
        self.notify_sync(&LocalChange::NoteSaved(id), Some(&path));
        Ok(())
    }

    pub fn set_title(&mut self, id: Id, title: &str) -> Result<()> {
        let t: String = title.trim().chars().take(MAX_TITLE_LEN).collect();
        let n = self.note_mut(id)?;
        n.title = t;
        n.modified = now_millis();
        self.save_library()
    }

    pub fn set_pinned(&mut self, id: Id, pinned: bool) -> Result<()> {
        let n = self.note_mut(id)?;
        n.pinned = pinned;
        self.save_library()
    }

    /// Substitui as tags da nota (sem duplicar, sem vazias; máx. 20).
    pub fn set_tags(&mut self, id: Id, tags: Vec<String>) -> Result<()> {
        let mut out: Vec<String> = Vec::new();
        for t in tags {
            let t: String = t.trim().chars().take(MAX_TAG_LEN).collect();
            if t.is_empty() {
                continue;
            }
            let key = t.to_lowercase();
            if out.iter().any(|x| x.to_lowercase() == key) {
                continue;
            }
            out.push(t);
            if out.len() >= MAX_TAGS {
                break;
            }
        }
        let n = self.note_mut(id)?;
        n.tags = out;
        n.modified = now_millis();
        self.save_library()
    }

    pub fn set_cover(&mut self, id: Id, cover: Option<CoverStyle>) -> Result<()> {
        let n = self.note_mut(id)?;
        n.cover = cover;
        self.save_library()
    }

    /// Move a nota para outra pasta (None = sem pasta / "Todas as notas").
    pub fn move_note(&mut self, id: Id, folder: Option<Id>) -> Result<()> {
        self.check_new_parent(folder)?;
        let n = self.note_mut(id)?;
        n.folder_id = folder;
        self.save_library()
    }

    /// Envia a nota para a lixeira.
    pub fn trash_note(&mut self, id: Id) -> Result<()> {
        let n = self.note_mut(id)?;
        if n.trashed.is_none() {
            n.trashed = Some(now_millis());
        }
        self.docs.remove(&id);
        self.search_cache.borrow_mut().remove(&id);
        self.save_library()
    }

    /// Tira da lixeira (mantém a pasta; se a pasta sumiu, fica sem pasta).
    pub fn restore_note(&mut self, id: Id) -> Result<()> {
        let i = self.note_index(id).ok_or(StoreError::NoteNotFound(id))?;
        self.library.notes[i].trashed = None;
        if let Some(f) = self.library.notes[i].folder_id {
            if self.folder_index(f).is_none() {
                self.library.notes[i].folder_id = None;
            }
        }
        self.save_library()
    }

    fn remove_note_files(&self, id: Id) -> std::io::Result<()> {
        match std::fs::remove_dir_all(self.note_dir(id)) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e),
        }
    }

    /// Apaga a nota para sempre (arquivos incluídos).
    pub fn delete_note_forever(&mut self, id: Id) -> Result<()> {
        if self.note_index(id).is_none() {
            return Err(StoreError::NoteNotFound(id));
        }
        self.remove_note_files(id)?;
        self.library.notes.retain(|n| n.id != id);
        self.docs.remove(&id);
        self.search_cache.borrow_mut().remove(&id);
        self.save_library()?;
        self.notify_sync(&LocalChange::NoteDeleted(id), None);
        Ok(())
    }

    /// Esvazia a lixeira. Devolve quantas notas foram apagadas.
    pub fn empty_trash(&mut self) -> Result<usize> {
        let ids: Vec<Id> = self
            .library
            .notes
            .iter()
            .filter(|n| n.trashed.is_some())
            .map(|n| n.id)
            .collect();
        let count = ids.len();
        for id in ids {
            self.delete_note_forever(id)?;
        }
        Ok(count)
    }

    /// Apaga o que está na lixeira há mais de 30 dias. Devolve a quantidade.
    pub fn purge_expired_trash(&mut self) -> Result<usize> {
        let now = now_millis();
        let retention = Self::TRASH_RETENTION.as_millis() as u64;
        let ids: Vec<Id> = self
            .library
            .notes
            .iter()
            .filter(|n| n.trashed.is_some_and(|t| now.saturating_sub(t) > retention))
            .map(|n| n.id)
            .collect();
        let count = ids.len();
        for id in ids {
            self.delete_note_forever(id)?;
        }
        Ok(count)
    }

    /// Tempo restante na lixeira (None se não está na lixeira).
    pub fn trash_remaining(&self, note: &NoteMeta) -> Option<Duration> {
        let t = note.trashed?;
        let retention = Self::TRASH_RETENTION.as_millis() as u64;
        let elapsed = now_millis().saturating_sub(t);
        Some(Duration::from_millis(retention.saturating_sub(elapsed)))
    }

    // -- listagem / busca --------------------------------------------------------

    /// Notas do escopo já ordenadas pelo `order` dado.
    /// O título exibido segue o app original: se vazio, mostra o tipo ("Manuscrito", "Texto", ...).
    pub fn notes_in(&self, scope: &NoteScope, order: SortOrder) -> Vec<&NoteMeta> {
        let subtree: Option<Vec<Id>> = match scope {
            NoteScope::Folder(_) | NoteScope::FolderRecursive(_) => match scope {
                NoteScope::FolderRecursive(id) => Some(self.folder_subtree(*id)),
                _ => None,
            },
            _ => None,
        };
        let mut v: Vec<&NoteMeta> = self
            .library
            .notes
            .iter()
            .filter(|n| match scope {
                NoteScope::All => n.trashed.is_none(),
                NoteScope::Favorites => n.trashed.is_none() && n.pinned,
                NoteScope::Folder(id) => n.trashed.is_none() && n.folder_id == Some(*id),
                NoteScope::FolderRecursive(_) => {
                    n.trashed.is_none()
                        && n.folder_id
                            .is_some_and(|f| subtree.as_ref().is_some_and(|s| s.contains(&f)))
                }
                NoteScope::Trash => n.trashed.is_some(),
            })
            .collect();
        v.sort_by(|a, b| {
            use SortOrder::*;
            let ord = match order {
                FavoritesModifiedDesc => (b.pinned as u8)
                    .cmp(&(a.pinned as u8))
                    .then_with(|| b.modified.cmp(&a.modified)),
                ModifiedDesc => b.modified.cmp(&a.modified),
                ModifiedAsc => a.modified.cmp(&b.modified),
                CreatedDesc => b.created.cmp(&a.created),
                CreatedAsc => a.created.cmp(&b.created),
            };
            ord.then_with(|| a.id.cmp(&b.id))
        });
        v
    }

    /// Texto plano indexado da nota (cache invalidado pelo `modified`).
    fn indexed_text(&self, n: &NoteMeta) -> Option<String> {
        if n.locked {
            return None;
        }
        if let Some((m, t)) = self.search_cache.borrow().get(&n.id) {
            if *m == n.modified {
                return Some(t.clone());
            }
        }
        if let Some(d) = self.docs.get(&n.id) {
            let t = d.plain_text();
            self.search_cache
                .borrow_mut()
                .insert(n.id, (n.modified, t.clone()));
            return Some(t);
        }
        let text = self.read_document(n.id).ok()?.plain_text();
        self.search_cache
            .borrow_mut()
            .insert(n.id, (n.modified, text.clone()));
        Some(text)
    }

    /// Busca por título, tags e (opcionalmente) conteúdo, sem diferenciar maiúsculas nem acentos.
    /// Vazia devolve todas as notas fora da lixeira. Não inclui a lixeira.
    pub fn search(&self, query: &str) -> Vec<SearchHit> {
        let order = self.settings.sort_order;
        if query.trim().is_empty() {
            return self
                .notes_in(&NoteScope::All, order)
                .into_iter()
                .map(|n| SearchHit {
                    note: n.clone(),
                    snippet: None,
                    field: SearchField::Title,
                })
                .collect();
        }
        let terms: Vec<String> = query
            .split_whitespace()
            .map(normalize)
            .filter(|t| !t.is_empty())
            .collect();
        let search_content = self.settings.search_in_content;
        let mut out = Vec::new();
        for n in &self.library.notes {
            if n.trashed.is_some() {
                continue;
            }
            let title = normalize(&n.title);
            let tags = normalize(&n.tags.join(" "));
            // Texto plano original + versão normalizada (se a busca por conteúdo estiver ligada).
            let raw = if search_content {
                self.indexed_text(n)
            } else {
                None
            };
            let content = raw.as_deref().map(normalize);
            let mut field: Option<SearchField> = None;
            let mut first_content_term: Option<&str> = None;
            for t in &terms {
                if title.contains(t.as_str()) {
                    field = field.or(Some(SearchField::Title));
                } else if tags.contains(t.as_str()) {
                    field = field.or(Some(SearchField::Tags));
                } else if content.as_deref().is_some_and(|c| c.contains(t.as_str())) {
                    field = field.or(Some(SearchField::Content));
                    first_content_term = first_content_term.or(Some(t.as_str()));
                } else {
                    field = None;
                    break;
                }
            }
            let Some(field) = field else { continue };
            let snippet = match (field, raw.as_deref(), first_content_term) {
                (SearchField::Content, Some(raw), Some(t)) => make_snippet(raw, t),
                _ => None,
            };
            out.push(SearchHit {
                note: n.clone(),
                snippet,
                field,
            });
        }
        out.sort_by(|a, b| {
            use SortOrder::*;
            let (a, b) = (&a.note, &b.note);
            let ord = match order {
                FavoritesModifiedDesc => (b.pinned as u8)
                    .cmp(&(a.pinned as u8))
                    .then_with(|| b.modified.cmp(&a.modified)),
                ModifiedDesc => b.modified.cmp(&a.modified),
                ModifiedAsc => a.modified.cmp(&b.modified),
                CreatedDesc => b.created.cmp(&a.created),
                CreatedAsc => a.created.cmp(&b.created),
            };
            ord.then_with(|| a.id.cmp(&b.id))
        });
        out
    }

    /// Tags com contagem, mais usadas primeiro.
    pub fn all_tags(&self) -> Vec<TagCount> {
        let mut counts: HashMap<String, (String, usize)> = HashMap::new();
        for n in self.library.notes.iter().filter(|n| n.trashed.is_none()) {
            for t in &n.tags {
                let key = t.to_lowercase();
                let e = counts.entry(key).or_insert((t.clone(), 0));
                e.1 += 1;
            }
        }
        let mut v: Vec<TagCount> = counts
            .into_values()
            .map(|(tag, count)| TagCount { tag, count })
            .collect();
        v.sort_by(|a, b| {
            b.count
                .cmp(&a.count)
                .then_with(|| a.tag.to_lowercase().cmp(&b.tag.to_lowercase()))
        });
        v
    }

    // -- mídia ---------------------------------------------------------------------

    /// Copia um arquivo de mídia para dentro da nota (`media/`) e devolve o caminho relativo.
    pub fn store_media(&mut self, note: Id, src: &Path) -> Result<String> {
        if self.note_index(note).is_none() {
            return Err(StoreError::NoteNotFound(note));
        }
        let media_dir = self.note_dir(note).join("media");
        std::fs::create_dir_all(&media_dir)?;
        let ext = src
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_lowercase())
            .filter(|e| !e.is_empty());
        let name = match ext {
            Some(e) => format!("{}.{}", uuid::Uuid::new_v4().simple(), e),
            None => uuid::Uuid::new_v4().simple().to_string(),
        };
        std::fs::copy(src, media_dir.join(&name))?;
        Ok(format!("media/{}", name))
    }

    // -- sync ------------------------------------------------------------------------

    pub fn register_sync(&mut self, provider: Box<dyn SyncProvider>) {
        self.sync.push(provider);
    }

    pub fn sync_status(&self) -> String {
        if self.sync.is_empty() {
            return "Sync desativado".to_string();
        }
        self.sync
            .iter()
            .map(|p| format!("{}: {}", p.name(), p.status()))
            .collect::<Vec<_>>()
            .join(" · ")
    }

    pub fn sync_now(&mut self) -> Result<()> {
        for p in &mut self.sync {
            p.sync_now()
                .map_err(|e| StoreError::Io(std::io::Error::other(e.to_string())))?;
        }
        Ok(())
    }
}
