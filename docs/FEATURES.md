# Samsung Notes 4.3.831.0 (Windows) — Mapa de funcionalidades

Fonte: análise do pacote `samsungnotesfiles.zip` (Msixbundle x64) — `SamsungNotes.dll` (.NET/WinUI 3),
XAML compilado, chaves de recurso (`resources.pri`) e bibliotecas nativas SPen.
Data: 2026-12-22. Nomes técnicos foram traduzidos para o que o usuário vê.

Arquitetura original: WinUI 3 (C#/.NET) + SDK nativo SPen (C++: `libSpen_*.dll`) +
SQLite (Entity Framework Core, `e_sqlite3.dll`) + arquivos `.sdoc` por nota.

---

## 1. Biblioteca (tela principal)

### Barra lateral / gaveta
- **Todas as notas**, **Compartilhadas**, **Favoritos/Pin** (pin to top), **Lixeira**
- **Pastas (cadernos)** em árvore, com **subpastas**, cor da pasta, arrastar e soltar notas/pastas
  (`action_add_gcs_group`, `FolderItem`, `SubFolder*`, `FolderAdd_RenameDialog`)
- Botões: nova pasta, renomear, excluir pasta, **gerenciar pastas**, ir para o topo
- **Pasta segura** (Secure Folder / `noteslist_unlock_note_for_move_to_secure_folder`)

### Lista de notas
- Tipos de nota: manuscrita, texto, imagem (drawing / handwriting / image / voice recording)
- **Visualizações**: Grade grande, Grade pequena, Lista, Lista simples (`action_gridview`, `action_listview`,
  `action_simple_list`, `ViewByOptionsControl`)
- **Ordenação**: data de criação, data de modificação, favoritos/pin primeiro, ascendente/descendente
  (`dialog_sort_by_*`); hashtags: mais recentes / mais usadas
- **Filtro por categoria (tags)** com cor (`CategoryListView`, `change_category_color`)
- **Busca** com configurações (buscar em título/conteúdo/manuscrito) e categorias recentes
  (`SearchSettingPopup`, `RecentCoverCategoriesView`, `HWSearch`)
- Cartões de dica (`tipcard_*`): importar dados, espaço insuficiente, lixeira cheia, etc.
- Miniatura com gradiente, ícone de gravação de voz, ícone de nuvem/sync, info de membros (compartilhada)

### Menu de contexto / barra de ações (`action_*`, `actionbar_*`)
Mover, Mover para a lixeira, Excluir, Restaurar, Esvaziar lixeira, Compartilhar, Fixar/Desafixar
favorito, Bloquear/Desbloquear (senha), Editar, Imprimir, Salvar como, Buscar, Configurações,
Ordenar, Ver por, Fazer upload agora (sync).

### Lixeira
- Mantém itens por **30 dias** com contador de tempo restante (`recycle_bin_remain_time_*`)
- Restaurar e esvaziar lixeira

## 2. Editor (Composer)

### Modos de entrada (botões: caneta / teclado / imagem / desenho / voz)
- **Escrita à mão** (manuscrito), **Texto** (caixa de texto rica), **Imagem**, **Gravação de voz**, **Desenho**
- Alternância automática de modo e "desenhar com o dedo" (`composer_turn_on/off_auto_change_mode`,
  `composer_turn_on/off_finger_drawing`), **modo somente S Pen** (`settings_spen_only_mode`)

### Canetas / pincéis (`PenType`, `app_pen_string_*`, `libSpen_*`)
| Categoria | Variantes |
|---|---|
| Caneta (ballpoint) | Padrão, Caneta tinta (InkPen, InkPen2), Caneta oblíqua, Lápis (Pencil, 2, 3), Lápis colorido |
| Pincel (brush) | Pincel de caligrafia, Pincel tinteiro (fountain), Pincel chinês, Pincel a óleo, Aquarela, Aerógrafo |
| Marcador (marker) | Marcador, Marcador 2/3/4 (ponta redonda / reta) |
| Outros | Giz de cera (Crayon, 2), Destacador (highlighter), Caneta laser, Caneta mágica, Fita adesiva (Tape),
Smudge (esfumar), Montblanc caligrafia/tinteiro |
- Propriedades: **cor** (paleta, conjuntos de cores, cores recentes, conta-gotas/eyedropper,
  entrada hexadecimal RGB/HSL), **espessura**, **opacidade**, tipo de traço (sólido/pontilhado/tracejado),
  forma da ponta, **fixo/não fixo** (pressão), alinhamento
- **Canetas favoritas** (salvar/remover, `AddFavoritePenPopUp`, `hw_toolbar_*favorite_pen*`)
- **Mini barra de configurações** da caneta (`PenSettingMiniToolbarView`)
- **Borracha**: tamanho, modo (traço inteiro / parcial), apagar manuscrito da página direita,
  "Apagar tudo", apagar com o dedo (`EraserModeOption`)

### Recursos de manuscrito (add-ons)
- **Converter em texto** (S Pen to text, seleção de idioma, inserir em nova caixa de texto)
  (`SPenToTextMiniToolbarView`, `handwriting_convert_text_*`)
- **Neat Shape / Formas organizadas** (reconhecer formas), **Easy writing pad** (pad de escrita)
- **Alinhar / guia de alinhamento** (`hw_toolbar_align_recog_guide`)
- **HWR**: reconhecedor com idiomas para download (`settings_handwriting_recognition_*`, `HwrData.dll`)
- Ações sobre texto manuscrito reconhecido: copiar, e-mail, telefone, web, inserir imagem, calculadora,
  extrair, zoom pad
- **Beautifier** (embelezar traço), correção de linha (`TextLineCorrection`), geração de caligrafia

### Texto rico (`actionbar_enable/disable_richtext`)
- Negrito, itálico, sublinhado, cor do texto, cor de fundo, tamanho de fonte, fonte
- Lista com marcadores, lista numerada, lista de tarefas (todo/checklist), indentação, alinhamento
- Hiperlinks, pré-visualização de links (`settings_show_links_in_notes`)
- Estilo da nota / trocar estilo (`ChangeStyleModeOption`, `NoteStyleManager`)

### Elementos da página
- **Páginas**: adicionar página, modelo de página (padrão, pautado, grade, pontilhado), 
  cor do plano de fundo, aplicar modelo a todas as páginas (`PageTemplates`, `PageSettingsPopUp`,
  `change_template_*`)
- **Imagens**: inserir, redimensionar, recortar, girar, trazer para frente/enviar para trás,
  salvar na galeria/dispositivo, quebra de texto (`composer_ctx_menu_*image*`)
- **Tabelas**: adicionar/remover linhas e colunas (`composer_add_table`, `table_add_row_*`)
- **Áudio**: gravar, pausar, reproduzir, lista de gravações, renomear, apagar
  (`VoiceRecorderView`, `RecordingListView`, `voice_*`)
- **Matemática** (`composer_add_math`, `MathEngine.dll`)
- **Adesivos / capas** (`CoverSticker`)
- **Marcadores (bookmarks)** de página (`composer_bookmark`, `BookmarkButton`)
- **Tags** da nota: adicionar, renomear, cor (`TagsPanel`, `tag_editor_*`)
- Menu de contexto: recortar, copiar, colar, duplicar, excluir, desfazer/refazer, selecionar tudo,
  trazer para frente/enviar para trás, redimensionar, converter, extrair
- **Zoom** (in/out, rolagem com gestos), **modo leitura**, **tela cheia** (`composer_opt_full_screen`)
- **Pesquisa no editor** e substituir (`ActionBarSearchControl`, `SearchView`)
- **Classificação de páginas** / lista de páginas (`PageListControl`, `composer_sort_pages`)
- **Layout**: página fixa (A4/retrato/paisagem/longa) × rolagem infinita; direção de rolagem vertical,
  horizontal, duas páginas (`get_IsTwoPageScrollDirection`, `settings_preferred_note_style_*`)
- **Modelos PDF** e **modelos de imagem** (padrão e baixados) (`PdfTemplatePreviewControl`,
  `DefaultImageTemplateListControl`, `DownloadedPDFTemplateListControl`)
- **Importar PDF**: várias páginas em uma nota ou em notas separadas, PDF protegido por senha
  (`import_multi_pdf_*`, `ImportMulPdfDialog`, `PDFPasswordDialog`)
- **Arrastar e soltar** arquivos do sistema (imagem, áudio, PDF)
- Salvamento automático (`composer_auto_save_done`), título, data de criação/modificação
- **Bloquear nota com senha** (`CanvasLockDialog`, `ConfirmPasswordDialog`)

### Capa da nota (cover)
Tipos (cashbook/diário/information/news/planner/recipe/shopping/study/todo/travel/work/workout),
ilustrações, padrões, cores, adesivos, título e resumo da capa (`EditCoverPopUp`, `CoverTemplate`).

### Menu "Mais" do editor
Salvar, Salvar no dispositivo, Salvar como imagem, Compartilhar (nota, imagem, PDF, PPTX, texto,
`.sdoc`), Imprimir, Fixar na tela inicial, Enviar para lembrete, Adicionar tag, Editar capa,
Mudar modelo, Configurações da página, lista de páginas, Bloquear, Excluir.

## 3. Note Assist (IA) — `NoteAssistAI`
- Resumir (padrão/detalhado), corrigir ortografia, formatar, traduzir/copiar resultado, PDF com IA
  (`AiSummaryFlyoutVM`, `AiCorrectionPopup`, `ITaskPdfCallback`), aviso de privacidade e download de idioma.
- Roteiro: recurso em nuvem; estrutura prevista, implementação depende de serviço.

## 4. Configurações (`SettingsPage`)
- **Estilo de nota preferido**: página fixa × rolagem infinita; layout normal/paisagem/longa;
  direção de rolagem vertical/horizontal/duas páginas; modelo e cor padrão
- **Aparência da nota salva** (como fica ao salvar imagem/PDF): preto no branco, cor da caneta no branco,
  igual à tela
- **Tema**: claro / escuro / sistema (`AppTheme`)
- **S Pen**: modo somente caneta, ocultar barra de navegação ao escrever, reconhecimento de manuscrito
  e idiomas
- **Add-ons**: converter em texto, pad de escrita fácil, formas organizadas, estilo da caneta
- **Ícones de ação** (personalizar barra)
- **Bloqueio de notas**: criar/alterar senha, impressão digital/íris (`settings_lock_notes`, `settings_fingerprint`)
- **Backup e restauração** local (`settings_backup_restore`)
- **Importar dados** de: este dispositivo (Memo/S Note), Google Drive, Samsung Account
  (`settings_import_*`, `ConvertNoteAgainDialog`, "Atualize suas notas")
- **Mostrar links nas notas** (pré-visualização web)
- Lixeira (uso de espaço), conta/sync (Samsung Cloud/OneNote/MS Folder — **fora do escopo**),
  Open source licenses, versão, contato
- Página de "Open Source" e página de erro inesperado

## 5. Outros
- **Compartilhamento** (Windows share target: `ShareTargetPage`, `SharePopUp`) — receber imagens/arquivos
- **Impressão** (`Print.PageToPrint`, `ContinuationPage`)
- **Widget / Fixar na tela inicial** (`widget_*`, `composer_pin_to_homescreen`), **tela desligada (screen-off memo)**
  — recursos mobile/Android, não aplicáveis no desktop
- **Continuidade / Multi Control**, **Bixby**, **Smart Switch**, **MCF remote media** — serviços Samsung fora do escopo
- **Colaboração (Group Sharing)**: caderno compartilhado, convites, membros — fora do escopo
- **SysTray** (`SamsungNotesSysTray`): ícone na bandeja do sistema
- **Toasts/notificações customizadas** (`CustomToastNotificationControl`)

## 6. Fora do escopo (sync / nuvem)
Sync Samsung Cloud, OneNote, MS Graph (`Sync.winmd`, `SamsungNotesSync_withSDK.dll`, `Snet.dll`),
Samsung Account login/verify, conflito de sync, upload agora, uso da nuvem, Note Assist em nuvem.
Estrutura nova deve prever uma interface `SyncProvider` vazia para o futuro.

## 7. Formato de dados local (a confirmar com uma amostra de dados)
- Banco SQLite via EF Core (`notes.dbservice`), com pastas, notas, tags, atributos
- Cada nota em arquivo `.sdoc` (formato nativo `libSpen_sdoc.dll`, base XML + mídia), miniaturas `.png`
- Modelos de página/imagem/PDF em `Assets/Images` e `NoteUIToolKit.xr.xml`
