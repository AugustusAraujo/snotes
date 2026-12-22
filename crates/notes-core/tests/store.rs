use std::fs;
use std::path::PathBuf;

use notes_core::model::{Document, ElemKind, Id, NoteMeta, PageBackground, PageLayout, TextBlock};
use notes_core::settings::{SortOrder, ViewMode};
use notes_core::store::{display_title, normalize, NoteScope, SearchField, Store, StoreError};

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let p = std::env::temp_dir().join(format!(
            "sn-test-{}-{}-{}",
            tag,
            std::process::id(),
            uuid::Uuid::new_v4().simple()
        ));
        fs::create_dir_all(&p).unwrap();
        Self(p)
    }
    fn path(&self) -> &std::path::Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn a4() -> PageLayout {
    PageLayout::a4_portrait()
}

fn bg() -> PageBackground {
    PageBackground::default()
}

fn doc_with_text(s: &str) -> Document {
    let mut d = Document::new(a4(), bg());
    d.pages[0]
        .elements
        .push(notes_core::model::Element::new(ElemKind::Text(
            TextBlock::new(10.0, 10.0, 300.0),
        )));
    if let ElemKind::Text(t) = &mut d.pages[0].elements[0].kind {
        t.text = s.to_string();
    }
    d
}

fn note_with_title(s: &mut Store, title: &str) -> Id {
    let (n, _) = s.create_note(None, a4(), bg()).unwrap();
    s.set_title(n.id, title).unwrap();
    n.id
}

// -- open ---------------------------------------------------------------------

#[test]
fn open_creates_files_and_reopen_keeps_data() {
    let dir = TempDir::new("open");
    {
        let mut s = Store::open(dir.path()).unwrap();
        assert!(dir.path().join("library.json").is_file());
        let f = s.create_folder(None, "Trabalho", 0xFF0000).unwrap();
        let (n, _) = s.create_note(Some(f.id), a4(), bg()).unwrap();
        s.set_title(n.id, "Minha nota").unwrap();
        s.save_settings().unwrap();
    }
    assert!(dir.path().join("settings.json").is_file());
    let s = Store::open(dir.path()).unwrap();
    assert_eq!(s.library().folders.len(), 1);
    assert_eq!(s.library().folders[0].name, "Trabalho");
    assert_eq!(s.library().folders[0].color, 0xFF0000);
    assert_eq!(s.notes().len(), 1);
    assert_eq!(s.notes()[0].title, "Minha nota");
}

#[test]
fn open_recovers_from_corrupt_files_and_drops_missing_notes() {
    let dir = TempDir::new("corrupt");
    let orphan;
    {
        let mut s = Store::open(dir.path()).unwrap();
        let (n, _) = s.create_note(None, a4(), bg()).unwrap();
        orphan = n.id;
        // Mantém a nota no library.json (já gravado), mas apaga o note.json.
        fs::remove_dir_all(s.note_dir(n.id)).unwrap();
    }
    fs::write(dir.path().join("settings.json"), b"{not json").unwrap();
    let s = Store::open(dir.path()).unwrap();
    assert!(s.notes().iter().all(|n| n.id != orphan));
    assert_eq!(s.settings().view_mode, ViewMode::GridLarge);
    let bak: Vec<_> = fs::read_dir(dir.path())
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| {
            e.file_name()
                .to_string_lossy()
                .starts_with("settings.json.bak-")
        })
        .collect();
    assert_eq!(bak.len(), 1);
}

// -- pastas ---------------------------------------------------------------------

#[test]
fn folders_create_rename_move() {
    let dir = TempDir::new("folders");
    let mut s = Store::open(dir.path()).unwrap();

    let unnamed = s.create_folder(None, "   ", 0).unwrap();
    assert_eq!(unnamed.name, "Nova pasta");

    let a = s.create_folder(None, "  Alpha ", 0x112233).unwrap();
    assert_eq!(a.name, "Alpha");
    assert_eq!(a.color, 0x112233);

    assert!(matches!(
        s.create_folder(None, "alpha", 0),
        Err(StoreError::DuplicateFolderName)
    ));

    let b = s.create_folder(None, "Beta", 0).unwrap();
    let c = s.create_folder(Some(a.id), "Gamma", 0).unwrap();
    assert!(matches!(
        s.create_folder(Some(a.id), "GAMMA", 0),
        Err(StoreError::DuplicateFolderName)
    ));
    // Mesmo nome em outro pai é permitido.
    let g2 = s.create_folder(Some(b.id), "Gamma", 0).unwrap();
    // Mover "Gamma" (c) para baixo de "Beta" colidiria com a outra "Gamma": recusa.
    assert!(matches!(
        s.move_folder(c.id, Some(b.id)),
        Err(StoreError::DuplicateFolderName)
    ));
    assert_eq!(s.folder(c.id).unwrap().parent, Some(a.id));
    s.rename_folder(g2.id, "Delta").unwrap();

    s.rename_folder(b.id, " Beta ").unwrap();
    assert!(matches!(
        s.rename_folder(b.id, "Alpha"),
        Err(StoreError::DuplicateFolderName)
    ));
    assert_eq!(s.folder(b.id).unwrap().name, "Beta");

    // children ordenado por nome (case-insensitive)
    let names: Vec<String> = s
        .folder_children(None)
        .iter()
        .map(|f| f.name.clone())
        .collect();
    assert_eq!(names, ["Alpha", "Beta", "Nova pasta"]);

    // move
    s.move_folder(c.id, Some(b.id)).unwrap();
    assert_eq!(s.folder(c.id).unwrap().parent, Some(b.id));
    let sub_ids = s.folder_subtree(b.id);
    assert!(
        sub_ids.starts_with(&[b.id, c.id]) && sub_ids.len() == 3,
        "{:?}",
        sub_ids
    );
    assert!(s.folder_children(Some(a.id)).is_empty());

    assert!(matches!(
        s.move_folder(b.id, Some(c.id)),
        Err(StoreError::FolderCycle)
    ));
    assert!(matches!(
        s.move_folder(b.id, Some(b.id)),
        Err(StoreError::FolderCycle)
    ));
    assert!(matches!(
        s.move_folder(b.id, Some(Id::new())),
        Err(StoreError::FolderNotFound(_))
    ));
    assert_eq!(s.folder(b.id).unwrap().parent, None);

    s.set_folder_color(b.id, 0xABCDEF).unwrap();
    assert_eq!(s.folder(b.id).unwrap().color, 0xABCDEF);

    // persistence
    let s2 = Store::open(dir.path()).unwrap();
    assert_eq!(s2.folder(c.id).unwrap().parent, Some(b.id));
}

#[test]
fn delete_folder_trashes_notes_and_subfolders() {
    let dir = TempDir::new("delfolder");
    let mut s = Store::open(dir.path()).unwrap();
    let a = s.create_folder(None, "A", 0).unwrap();
    let sub = s.create_folder(Some(a.id), "Sub", 0).unwrap();
    let (n1, _) = s.create_note(Some(a.id), a4(), bg()).unwrap();
    let (n2, _) = s.create_note(Some(sub.id), a4(), bg()).unwrap();
    let (n3, _) = s.create_note(None, a4(), bg()).unwrap();

    assert_eq!(s.note_count_in_folder(a.id, false), 1);
    assert_eq!(s.note_count_in_folder(a.id, true), 2);

    s.delete_folder(a.id).unwrap();
    assert!(s.folder(a.id).is_none());
    assert!(s.folder(sub.id).is_none());
    assert_eq!(
        s.notes_in(&NoteScope::Trash, SortOrder::ModifiedDesc).len(),
        2
    );
    for id in [n1.id, n2.id] {
        let n = s.note(id).unwrap();
        assert!(n.trashed.is_some());
        assert_eq!(n.folder_id, None);
    }
    assert!(s.note(n3.id).unwrap().trashed.is_none());
}

// -- notas -----------------------------------------------------------------------

#[test]
fn create_save_reload_document() {
    let dir = TempDir::new("doc");
    let mut s = Store::open(dir.path()).unwrap();
    let (n, _) = s.create_note(None, a4(), bg()).unwrap();
    assert_eq!(n.title, "");
    assert!(dir
        .path()
        .join("notes")
        .join(n.id.hex())
        .join("note.json")
        .is_file());
    assert_eq!(s.note_count_in_folder(Id::new(), false), 0);

    let mut d = doc_with_text("olá mundo");
    s.save_document(n.id, &d).unwrap();
    assert!(s.note(n.id).unwrap().modified >= n.created);

    // reload from disk (fresh store)
    let mut s2 = Store::open(dir.path()).unwrap();
    let loaded = s2.load_document(n.id).unwrap();
    assert_eq!(loaded, d);
    assert_eq!(loaded.plain_text().trim(), "olá mundo");

    // modified increases
    let before = s2.note(n.id).unwrap().modified;
    std::thread::sleep(std::time::Duration::from_millis(5));
    d.pages[0].elements.clear();
    s2.save_document(n.id, &d).unwrap();
    assert!(s2.note(n.id).unwrap().modified > before);
    assert_eq!(s2.load_document(n.id).unwrap(), d);

    assert!(matches!(
        s2.load_document(Id::new()),
        Err(StoreError::NoteNotFound(_))
    ));
    assert!(matches!(
        s2.set_title(Id::new(), "x"),
        Err(StoreError::NoteNotFound(_))
    ));
    assert!(matches!(
        s2.move_note(n.id, Some(Id::new())),
        Err(StoreError::FolderNotFound(_))
    ));
}

#[test]
fn title_trim_and_truncate() {
    let dir = TempDir::new("title");
    let mut s = Store::open(dir.path()).unwrap();
    let id = note_with_title(&mut s, "  espaços  ");
    assert_eq!(s.note(id).unwrap().title, "espaços");
    let long: String = "x".repeat(500);
    s.set_title(id, &long).unwrap();
    assert_eq!(s.note(id).unwrap().title.chars().count(), 200);
    assert_eq!(
        display_title(s.note(id).unwrap(), notes_core::model::NoteKind::Text),
        "x".repeat(200)
    );
    s.set_title(id, "   ").unwrap();
    assert_eq!(
        display_title(
            s.note(id).unwrap(),
            notes_core::model::NoteKind::Handwriting
        ),
        "Manuscrito"
    );
}

// -- ordenação / escopos -------------------------------------------------------------

#[test]
fn scopes_and_orders() {
    let dir = TempDir::new("orders");
    let mut s = Store::open(dir.path()).unwrap();
    let f = s.create_folder(None, "F", 0).unwrap();
    let sub = s.create_folder(Some(f.id), "Sub", 0).unwrap();

    let mut a = s.create_note(None, a4(), bg()).unwrap().0;
    a.created = 1000;
    a.modified = 5000;
    a.pinned = true;
    a.title = "a".into();
    let mut b = s.create_note(Some(f.id), a4(), bg()).unwrap().0;
    b.created = 2000;
    b.modified = 4000;
    b.title = "b".into();
    let mut c = s.create_note(Some(sub.id), a4(), bg()).unwrap().0;
    c.created = 3000;
    c.modified = 3000;
    c.title = "c".into();
    let mut d = s.create_note(None, a4(), bg()).unwrap().0;
    d.created = 4000;
    d.modified = 2000;
    d.title = "d".into();
    // Reescreve o library.json com os metadados controlados e reabre.
    let lib = notes_core::store::Library {
        version: 1,
        folders: s.library().folders.clone(),
        notes: vec![a.clone(), b.clone(), c.clone(), d.clone()],
    };
    fs::write(
        dir.path().join("library.json"),
        serde_json::to_vec(&lib).unwrap(),
    )
    .unwrap();
    let mut s = Store::open(dir.path()).unwrap();
    let t = s.create_note(None, a4(), bg()).unwrap().0;
    s.trash_note(t.id).unwrap();

    let titles = |v: Vec<&NoteMeta>| v.iter().map(|n| n.title.clone()).collect::<Vec<_>>();

    assert_eq!(
        titles(s.notes_in(&NoteScope::All, SortOrder::ModifiedDesc)),
        ["a", "b", "c", "d"]
    );
    assert_eq!(
        titles(s.notes_in(&NoteScope::All, SortOrder::ModifiedAsc)),
        ["d", "c", "b", "a"]
    );
    assert_eq!(
        titles(s.notes_in(&NoteScope::All, SortOrder::CreatedDesc)),
        ["d", "c", "b", "a"]
    );
    assert_eq!(
        titles(s.notes_in(&NoteScope::All, SortOrder::CreatedAsc)),
        ["a", "b", "c", "d"]
    );
    // Favoritos primeiro: "a" está fixada, mas é a mais recente; desfixe "d" e fixe para testar.
    s.set_pinned(d.id, true).unwrap();
    assert_eq!(
        titles(s.notes_in(&NoteScope::All, SortOrder::FavoritesModifiedDesc)),
        ["a", "d", "b", "c"]
    );
    s.set_pinned(a.id, false).unwrap();
    assert_eq!(
        titles(s.notes_in(&NoteScope::All, SortOrder::FavoritesModifiedDesc)),
        ["d", "a", "b", "c"]
    );
    assert_eq!(
        titles(s.notes_in(&NoteScope::Favorites, SortOrder::ModifiedDesc)),
        ["d"]
    );
    assert_eq!(
        titles(s.notes_in(&NoteScope::Folder(f.id), SortOrder::ModifiedDesc)),
        ["b"]
    );
    assert_eq!(
        titles(s.notes_in(&NoteScope::FolderRecursive(f.id), SortOrder::ModifiedDesc)),
        ["b", "c"]
    );
    assert_eq!(
        titles(s.notes_in(&NoteScope::Trash, SortOrder::ModifiedDesc)),
        [""]
    );
    assert_eq!(
        s.search("")
            .iter()
            .map(|h| h.note.title.as_str())
            .collect::<Vec<_>>(),
        ["d", "a", "b", "c"]
    );
}

// -- busca ---------------------------------------------------------------------------

#[test]
fn search_title_tags_content() {
    let dir = TempDir::new("search");
    let mut s = Store::open(dir.path()).unwrap();
    assert!(s.settings().search_in_content);

    let a = note_with_title(&mut s, "  Relatório ÇÁfé  Áéio  ãõ ");
    s.set_tags(a, vec!["Importante".into(), "trabalho".into()])
        .unwrap();
    let b = note_with_title(&mut s, "Compras");
    s.set_tags(b, vec!["Casa".into()]).unwrap();
    let c = note_with_title(&mut s, "Sem titulo relevante");
    s.save_document(c, &doc_with_text("A reunião dePlanejamento será amanhã de manhã, com café e pão de queijo, e depois vamos revisar o orçamento do trimestre inteiro com toda a equipe.")).unwrap();
    let trashed = note_with_title(&mut s, "Relatório trashed");
    s.trash_note(trashed).unwrap();

    // sem acentos / maiúsculas
    let hits = s.search("RELATORIO");
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].note.id, a);
    assert_eq!(hits[0].field, SearchField::Title);
    assert!(hits[0].snippet.is_none());

    // vários termos, todos precisam bater (título + tag)
    let hits = s.search("relatorio TRABALHO");
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].note.id, a);
    let hits = s.search("relatorio casa");
    assert!(hits.is_empty());

    // por tag
    let hits = s.search("casa");
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].field, SearchField::Tags);

    // por conteúdo + snippet
    let hits = s.search("deplanejamento");
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].note.id, c);
    assert_eq!(hits[0].field, SearchField::Content);
    let snip = hits[0].snippet.clone().unwrap();
    assert!(
        snip.contains("Planejamento")
            || snip.contains("planejamento")
            || snip.contains("DEPLANEJAMENTO"),
        "{}",
        snip
    );
    assert!(snip.contains('…'));
    assert!(snip.chars().count() <= 82);
    // "cafe" bate no título de "a" e no conteúdo de "c"
    let hits = s.search("cafe");
    assert_eq!(hits.len(), 2);
    assert!(hits
        .iter()
        .any(|h| h.note.id == c && h.field == SearchField::Content));

    // termo misto título + conteúdo
    let hits = s.search("relevante queijo");
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].note.id, c);

    // conteúdo desativado
    s.settings_mut().search_in_content = false;
    assert!(s.search("deplanejamento").is_empty());
    s.settings_mut().search_in_content = true;

    // vazia devolve todas fora da lixeira
    let hits = s.search("   ");
    assert_eq!(hits.len(), 3);
    assert!(hits
        .iter()
        .all(|h| h.snippet.is_none() && h.field == SearchField::Title));
    assert!(s.search("relatorio").iter().all(|h| h.note.id != trashed));
}

#[test]
fn normalize_removes_accents() {
    assert_eq!(normalize("ÇÁfé  Áéio  ãõ"), "cafe aeio ao");
    assert_eq!(normalize("  ÊXÕ Ñ   Ünïcödé  "), "exo n unicode");
}

// -- lixeira ---------------------------------------------------------------------------

fn reopen_with_trashed(dir: &TempDir, id: Id, t: u64) -> Store {
    let lib_path = dir.path().join("library.json");
    let mut lib: notes_core::store::Library =
        serde_json::from_slice(&fs::read(&lib_path).unwrap()).unwrap();
    for n in &mut lib.notes {
        if n.id == id {
            n.trashed = Some(t);
        }
    }
    fs::write(&lib_path, serde_json::to_vec(&lib).unwrap()).unwrap();
    Store::open(dir.path()).unwrap()
}

#[test]
fn trash_restore_remaining_purge() {
    let dir = TempDir::new("trash");
    let mut s = Store::open(dir.path()).unwrap();
    let f = s.create_folder(None, "F", 0).unwrap();
    let (n, _) = s.create_note(Some(f.id), a4(), bg()).unwrap();

    assert!(s.trash_remaining(s.note(n.id).unwrap()).is_none());
    s.trash_note(n.id).unwrap();
    let rem = s.trash_remaining(s.note(n.id).unwrap()).unwrap();
    assert!(
        rem <= Store::TRASH_RETENTION
            && rem > Store::TRASH_RETENTION - std::time::Duration::from_secs(5)
    );
    assert_eq!(
        s.notes_in(&NoteScope::All, SortOrder::ModifiedDesc).len(),
        0
    );
    assert_eq!(s.note_count_in_folder(f.id, false), 0);

    // restore
    s.restore_note(n.id).unwrap();
    assert_eq!(s.note(n.id).unwrap().folder_id, Some(f.id));
    assert!(s.trash_remaining(s.note(n.id).unwrap()).is_none());

    // pasta some -> restore deixa sem pasta
    s.trash_note(n.id).unwrap();
    drop(s);
    let lib_path = dir.path().join("library.json");
    let mut lib: notes_core::store::Library =
        serde_json::from_slice(&fs::read(&lib_path).unwrap()).unwrap();
    lib.folders.clear();
    fs::write(&lib_path, serde_json::to_vec(&lib).unwrap()).unwrap();
    let mut s = Store::open(dir.path()).unwrap();
    s.restore_note(n.id).unwrap();
    assert_eq!(s.note(n.id).unwrap().folder_id, None);

    // purge: 29 dias não expira, 31 dias expira
    s.trash_note(n.id).unwrap();
    let day = 24 * 60 * 60 * 1000;
    let now = notes_core::model::now_millis();
    drop(s);
    let s = reopen_with_trashed(&dir, n.id, now - 29 * day);
    assert!(s.note(n.id).is_some());
    let rem = s.trash_remaining(s.note(n.id).unwrap()).unwrap();
    assert!(
        rem <= std::time::Duration::from_secs(24 * 60 * 60) && !rem.is_zero(),
        "{:?}",
        rem
    );
    drop(s);
    let s = reopen_with_trashed(&dir, n.id, now - 31 * day);
    assert!(s.note(n.id).is_none());
    assert!(!dir.path().join("notes").join(n.id.hex()).exists());
}

#[test]
fn empty_trash_and_delete_forever() {
    let dir = TempDir::new("empty");
    let mut s = Store::open(dir.path()).unwrap();
    let a = note_with_title(&mut s, "fica");
    let b = note_with_title(&mut s, "vai 1");
    let c = note_with_title(&mut s, "vai 2");
    s.trash_note(b).unwrap();
    s.trash_note(c).unwrap();
    assert_eq!(s.empty_trash().unwrap(), 2);
    assert_eq!(s.notes().len(), 1);
    assert!(!dir.path().join("notes").join(b.hex()).exists());
    assert_eq!(s.empty_trash().unwrap(), 0);

    s.delete_note_forever(a).unwrap();
    assert!(s.notes().is_empty());
    assert!(matches!(
        s.delete_note_forever(a),
        Err(StoreError::NoteNotFound(_))
    ));
    assert!(matches!(
        s.load_document_unlocked(a),
        Err(StoreError::NoteNotFound(_))
    ));
}

// -- tags -------------------------------------------------------------------------------

#[test]
fn tags_dedup_limit_and_all_tags() {
    let dir = TempDir::new("tags");
    let mut s = Store::open(dir.path()).unwrap();
    let a = note_with_title(&mut s, "a");
    let before = s.note(a).unwrap().modified;
    let mut tags: Vec<String> = (0..30).map(|i| format!("t{}", i)).collect();
    tags.push("".into());
    tags.push("   ".into());
    tags.push("T1".into());
    tags.push(format!("longa-{}", "z".repeat(40)));
    s.set_tags(a, vec!["x".into()]).unwrap();
    s.set_tags(a, tags).unwrap();
    let n = s.note(a).unwrap();
    assert_eq!(n.tags.len(), 20);
    assert!(n.modified >= before);
    assert_eq!(
        n.tags
            .iter()
            .filter(|t| t.eq_ignore_ascii_case("t1"))
            .count(),
        1
    );
    assert!(n.tags.iter().all(|t| !t.trim().is_empty()));
    assert!(!n.tags.iter().any(|t| t.len() > 30));

    let b = note_with_title(&mut s, "b");
    s.set_tags(b, vec!["Trabalho".into(), "casa".into(), "casa".into()])
        .unwrap();
    s.set_tags(a, vec!["trabalho".into(), "casa".into(), "urgente".into()])
        .unwrap();
    let t = note_with_title(&mut s, "lixo");
    s.set_tags(t, vec!["casa".into()]).unwrap();
    s.trash_note(t).unwrap();

    let all = s.all_tags();
    let names: Vec<&str> = all.iter().map(|t| t.tag.as_str()).collect();
    assert_eq!(names, ["casa", "trabalho", "urgente"]);
    assert_eq!(all[0].count, 2);
}

// -- senha -------------------------------------------------------------------------------

#[test]
fn password_lock_and_load() {
    let dir = TempDir::new("pwd");
    let mut s = Store::open(dir.path()).unwrap();
    assert!(!s.has_password());
    assert!(matches!(s.check_password("x"), Err(StoreError::NoPassword)));

    let (n, _) = s.create_note(None, a4(), bg()).unwrap();
    assert!(matches!(
        s.set_locked(n.id, true),
        Err(StoreError::NoPassword)
    ));

    s.set_password("segredo").unwrap();
    assert!(s.has_password());
    assert!(!serde_json::to_string(s.settings())
        .unwrap()
        .contains("segredo"));
    assert!(s.check_password("segredo").unwrap());
    assert!(!s.check_password("errada").unwrap());

    s.set_locked(n.id, true).unwrap();
    assert!(s.note(n.id).unwrap().locked);
    assert!(matches!(s.load_document(n.id), Err(StoreError::Locked(_))));
    let d = s.load_document_unlocked(n.id).unwrap();
    assert_eq!(d.pages.len(), 1);

    // hash persistido
    let s2 = Store::open(dir.path()).unwrap();
    assert!(s2.has_password());
    assert!(s2.check_password("segredo").unwrap());
    assert!(s2.note(n.id).unwrap().locked);

    // troca a senha
    let mut s2 = s2;
    s2.set_password("outra").unwrap();
    assert!(!s2.check_password("segredo").unwrap());
    assert!(s2.check_password("outra").unwrap());

    // desbloqueia
    s2.set_locked(n.id, false).unwrap();
    assert!(s2.load_document(n.id).is_ok());
}

// -- mídia / settings -----------------------------------------------------------------------

#[test]
fn store_media_copies_file() {
    let dir = TempDir::new("media");
    let mut s = Store::open(dir.path()).unwrap();
    let (n, _) = s.create_note(None, a4(), bg()).unwrap();

    let src = dir.path().join("Foto.PNG");
    fs::write(&src, b"pngdata").unwrap();
    let rel = s.store_media(n.id, &src).unwrap();
    assert!(rel.starts_with("media/"));
    assert!(rel.ends_with(".png"));
    assert!(!rel.contains("PNG"));
    let dst = s.resolve_media(n.id, &rel);
    assert_eq!(fs::read(&dst).unwrap(), b"pngdata");
    assert_eq!(dst, dir.path().join("notes").join(n.id.hex()).join(rel));

    let noext = dir.path().join("arquivo");
    fs::write(&noext, b"x").unwrap();
    let rel2 = s.store_media(n.id, &noext).unwrap();
    assert!(!rel2.contains('.'));

    assert!(matches!(
        s.store_media(Id::new(), &src),
        Err(StoreError::NoteNotFound(_))
    ));
}

#[test]
fn settings_roundtrip_on_disk() {
    let dir = TempDir::new("settings");
    {
        let mut s = Store::open(dir.path()).unwrap();
        s.settings_mut().view_mode = ViewMode::List;
        s.settings_mut().sort_order = SortOrder::CreatedAsc;
        s.settings_mut().search_in_content = false;
        s.settings_mut().language = "en".into();
        s.save_settings().unwrap();
    }
    let s = Store::open(dir.path()).unwrap();
    assert_eq!(s.settings().view_mode, ViewMode::List);
    assert_eq!(s.settings().sort_order, SortOrder::CreatedAsc);
    assert!(!s.settings().search_in_content);
    assert_eq!(s.settings().language, "en");
    let mut s = s;
    assert_eq!(s.sync_status(), "Sync desativado");
    assert!(s.sync_now().is_ok());
}
