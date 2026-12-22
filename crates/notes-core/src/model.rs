//! Tipos de dados do Samsung Notes (Rust). Sem dependência de interface gráfica.
//!
//! Cores são `0xRRGGBB`. Coordenadas em pontos (1 pt = 1 px lógico) com origem no
//! canto superior esquerdo da página. Tempos em milissegundos desde a epoch Unix.

use serde::{Deserialize, Serialize};
use std::fmt;
use std::time::{SystemTime, UNIX_EPOCH};

pub type Millis = u64;

/// Horário atual em milissegundos desde a epoch Unix.
pub fn now_millis() -> Millis {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Identificador único (UUID v4 guardado como u128).
#[derive(
    Clone, Copy, PartialEq, Eq, Hash, Debug, Default, PartialOrd, Ord, Serialize, Deserialize,
)]
pub struct Id(pub u128);

impl Id {
    /// Gera um novo id aleatório.
    pub fn new() -> Self {
        Self(uuid::Uuid::new_v4().as_u128())
    }

    /// Id nulo (ainda não atribuído).
    pub fn is_nil(&self) -> bool {
        self.0 == 0
    }

    /// 32 caracteres hexadecimais (usado como nome de diretório).
    pub fn hex(&self) -> String {
        format!("{:032x}", self.0)
    }
}

impl fmt::Display for Id {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.hex())
    }
}

// ---------------------------------------------------------------------------
// Biblioteca
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Folder {
    pub id: Id,
    pub name: String,
    /// 0xRRGGBB
    pub color: u32,
    /// `None` = pasta raiz ("Minhas pastas").
    pub parent: Option<Id>,
    pub created: Millis,
}

/// Tipo percebido da nota, derivado do conteúdo (para título e ícone na lista).
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum NoteKind {
    Handwriting,
    Text,
    Image,
    Audio,
    /// Página sem conteúdo.
    Empty,
}

impl NoteKind {
    pub fn label(self) -> &'static str {
        match self {
            NoteKind::Handwriting => "Manuscrito",
            NoteKind::Text => "Texto",
            NoteKind::Image => "Imagem",
            NoteKind::Audio => "Gravação de voz",
            NoteKind::Empty => "Nota",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct NoteMeta {
    pub id: Id,
    pub title: String,
    pub folder_id: Option<Id>,
    pub created: Millis,
    pub modified: Millis,
    /// Fixar nos favoritos (pin to top).
    pub pinned: bool,
    pub tags: Vec<String>,
    /// Protegida por senha do app (ver `Store::set_locked`).
    pub locked: bool,
    /// Quando foi movida para a lixeira (Some = está na lixeira).
    pub trashed: Option<Millis>,
    pub cover: Option<CoverStyle>,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum CoverCategory {
    None,
    Diary,
    Planner,
    Todo,
    Work,
    Study,
    Travel,
    Recipe,
    Shopping,
    Workout,
    Cashbook,
    News,
    Information,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub struct CoverStyle {
    pub category: CoverCategory,
    /// 0xRRGGBB
    pub color: u32,
}

// ---------------------------------------------------------------------------
// Documento
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum BgStyle {
    #[default]
    Blank,
    Lined,
    Grid,
    Dotted,
}

impl BgStyle {
    pub fn label(self) -> &'static str {
        match self {
            BgStyle::Blank => "Em branco",
            BgStyle::Lined => "Pautado",
            BgStyle::Grid => "Grade",
            BgStyle::Dotted => "Pontilhado",
        }
    }
    pub const ALL: [BgStyle; 4] = [
        BgStyle::Blank,
        BgStyle::Lined,
        BgStyle::Grid,
        BgStyle::Dotted,
    ];
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub struct PageBackground {
    pub style: BgStyle,
    /// 0xRRGGBB
    pub color: u32,
}

impl Default for PageBackground {
    fn default() -> Self {
        Self {
            style: BgStyle::Blank,
            color: 0xFF_FD_F7,
        }
    }
}

/// Layout da página em pontos.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum PageLayout {
    /// Página de tamanho fixo (ex.: A4).
    Fixed { width: f32, height: f32 },
    /// Largura fixa e rolagem infinita vertical.
    Infinite { width: f32 },
}

impl PageLayout {
    pub const A4_WIDTH: f32 = 595.0;
    pub const A4_HEIGHT: f32 = 842.0;
    pub const LONG_HEIGHT: f32 = 1600.0;

    pub fn a4_portrait() -> Self {
        Self::Fixed {
            width: Self::A4_WIDTH,
            height: Self::A4_HEIGHT,
        }
    }
    pub fn a4_landscape() -> Self {
        Self::Fixed {
            width: Self::A4_HEIGHT,
            height: Self::A4_WIDTH,
        }
    }
    pub fn long() -> Self {
        Self::Fixed {
            width: Self::A4_WIDTH,
            height: Self::LONG_HEIGHT,
        }
    }
    pub fn infinite() -> Self {
        Self::Infinite {
            width: Self::A4_WIDTH,
        }
    }

    pub fn width(&self) -> f32 {
        match *self {
            PageLayout::Fixed { width, .. } | PageLayout::Infinite { width } => width,
        }
    }

    /// Altura nominal (para `Infinite`, a altura mínima antes de crescer).
    pub fn height(&self) -> f32 {
        match *self {
            PageLayout::Fixed { height, .. } => height,
            PageLayout::Infinite { .. } => Self::A4_HEIGHT,
        }
    }

    pub fn is_infinite(&self) -> bool {
        matches!(self, PageLayout::Infinite { .. })
    }

    pub fn label(&self) -> &'static str {
        match *self {
            PageLayout::Fixed { width, height }
                if width == Self::A4_WIDTH && height == Self::A4_HEIGHT =>
            {
                "A4 retrato"
            }
            PageLayout::Fixed { width, height }
                if width == Self::A4_HEIGHT && height == Self::A4_WIDTH =>
            {
                "A4 paisagem"
            }
            PageLayout::Fixed { .. } => "Página longa",
            PageLayout::Infinite { .. } => "Rolagem infinita",
        }
    }
}

impl Default for PageLayout {
    fn default() -> Self {
        Self::a4_portrait()
    }
}

// ---------------------------------------------------------------------------
// Canetas
// ---------------------------------------------------------------------------

/// Todos os tipos de caneta/pincel do app original.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum PenKind {
    /// Caneta esferográfica padrão.
    Ballpoint,
    /// Caneta de tinta.
    InkPen,
    /// Caneta de tinta 2.
    InkPen2,
    Oblique,
    Pencil,
    Pencil2,
    Pencil3,
    ColoredPencil,
    Calligraphy,
    Fountain,
    ChineseBrush,
    OilBrush,
    Watercolor,
    AirBrush,
    Marker,
    /// Marcador de ponta redonda.
    MarkerRound,
    /// Marcador de ponta reta.
    MarkerStraight,
    Crayon,
    Crayon2,
    Highlighter,
    Laser,
    Magic,
    Tape,
    Smudge,
    MontblancCalligraphy,
    MontblancFountain,
}

impl PenKind {
    pub const ALL: [PenKind; 26] = [
        PenKind::Ballpoint,
        PenKind::InkPen,
        PenKind::InkPen2,
        PenKind::Oblique,
        PenKind::Pencil,
        PenKind::Pencil2,
        PenKind::Pencil3,
        PenKind::ColoredPencil,
        PenKind::Calligraphy,
        PenKind::Fountain,
        PenKind::ChineseBrush,
        PenKind::OilBrush,
        PenKind::Watercolor,
        PenKind::AirBrush,
        PenKind::Marker,
        PenKind::MarkerRound,
        PenKind::MarkerStraight,
        PenKind::Crayon,
        PenKind::Crayon2,
        PenKind::Highlighter,
        PenKind::Laser,
        PenKind::Magic,
        PenKind::Tape,
        PenKind::Smudge,
        PenKind::MontblancCalligraphy,
        PenKind::MontblancFountain,
    ];

    /// Grupo exibido na barra (caneta, pincel, marcador, outros).
    pub fn group(self) -> PenGroup {
        match self {
            PenKind::Ballpoint
            | PenKind::InkPen
            | PenKind::InkPen2
            | PenKind::Oblique
            | PenKind::Pencil
            | PenKind::Pencil2
            | PenKind::Pencil3
            | PenKind::ColoredPencil => PenGroup::Pen,
            PenKind::Calligraphy
            | PenKind::Fountain
            | PenKind::ChineseBrush
            | PenKind::OilBrush
            | PenKind::Watercolor
            | PenKind::AirBrush
            | PenKind::MontblancCalligraphy
            | PenKind::MontblancFountain => PenGroup::Brush,
            PenKind::Marker
            | PenKind::MarkerRound
            | PenKind::MarkerStraight
            | PenKind::Crayon
            | PenKind::Crayon2
            | PenKind::Highlighter => PenGroup::Marker,
            PenKind::Laser | PenKind::Magic | PenKind::Tape | PenKind::Smudge => PenGroup::Other,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            PenKind::Ballpoint => "Caneta",
            PenKind::InkPen => "Caneta de tinta",
            PenKind::InkPen2 => "Caneta de tinta 2",
            PenKind::Oblique => "Caneta oblíqua",
            PenKind::Pencil => "Lápis",
            PenKind::Pencil2 => "Lápis 2",
            PenKind::Pencil3 => "Lápis 3",
            PenKind::ColoredPencil => "Lápis colorido",
            PenKind::Calligraphy => "Pincel de caligrafia",
            PenKind::Fountain => "Pincel tinteiro",
            PenKind::ChineseBrush => "Pincel chinês",
            PenKind::OilBrush => "Pincel a óleo",
            PenKind::Watercolor => "Aquarela",
            PenKind::AirBrush => "Aerógrafo",
            PenKind::Marker => "Marcador",
            PenKind::MarkerRound => "Marcador ponta redonda",
            PenKind::MarkerStraight => "Marcador ponta reta",
            PenKind::Crayon => "Giz de cera",
            PenKind::Crayon2 => "Giz de cera 2",
            PenKind::Highlighter => "Destacador",
            PenKind::Laser => "Caneta laser",
            PenKind::Magic => "Caneta mágica",
            PenKind::Tape => "Fita adesiva",
            PenKind::Smudge => "Esfumar",
            PenKind::MontblancCalligraphy => "Montblanc caligrafia",
            PenKind::MontblancFountain => "Montblanc tinteiro",
        }
    }

    /// Se a espessura acompanha a pressão da caneta.
    pub fn pressure_sensitive(self) -> bool {
        !matches!(
            self,
            PenKind::Ballpoint
                | PenKind::Marker
                | PenKind::MarkerRound
                | PenKind::MarkerStraight
                | PenKind::Highlighter
                | PenKind::Laser
                | PenKind::Tape
        )
    }

    /// Espessura padrão em pontos.
    pub fn default_width(self) -> f32 {
        match self.group() {
            PenGroup::Pen => 2.5,
            PenGroup::Brush => 6.0,
            PenGroup::Marker => 10.0,
            PenGroup::Other => 8.0,
        }
    }

    /// Opacidade padrão (0..1).
    pub fn default_opacity(self) -> f32 {
        match self {
            PenKind::Highlighter => 0.35,
            PenKind::Marker
            | PenKind::MarkerRound
            | PenKind::MarkerStraight
            | PenKind::AirBrush
            | PenKind::Watercolor
            | PenKind::Laser
            | PenKind::Magic => 0.7,
            PenKind::Pencil
            | PenKind::Pencil2
            | PenKind::ColoredPencil
            | PenKind::Crayon
            | PenKind::Crayon2 => 0.85,
            _ => 1.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PenGroup {
    Pen,
    Brush,
    Marker,
    Other,
}

impl PenGroup {
    pub fn label(self) -> &'static str {
        match self {
            PenGroup::Pen => "Canetas",
            PenGroup::Brush => "Pincéis",
            PenGroup::Marker => "Marcadores",
            PenGroup::Other => "Outros",
        }
    }
}

/// Caneta salva como favorita pelo usuário.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct PenPreset {
    pub name: String,
    pub pen: PenKind,
    /// 0xRRGGBB
    pub color: u32,
    pub width: f32,
    pub opacity: f32,
}

impl PenPreset {
    pub fn from_pen(pen: PenKind) -> Self {
        Self {
            name: pen.label().to_string(),
            pen,
            color: 0x00_00_00,
            width: pen.default_width(),
            opacity: pen.default_opacity(),
        }
    }
}

// ---------------------------------------------------------------------------
// Elementos da página
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub struct InkPoint {
    pub x: f32,
    pub y: f32,
    /// 0..1 (0.5 quando o dispositivo não informa pressão).
    pub pressure: f32,
}

impl InkPoint {
    pub const NEUTRAL_PRESSURE: f32 = 0.5;

    pub fn new(x: f32, y: f32) -> Self {
        Self {
            x,
            y,
            pressure: Self::NEUTRAL_PRESSURE,
        }
    }

    pub fn with_pressure(x: f32, y: f32, pressure: f32) -> Self {
        Self {
            x,
            y,
            pressure: pressure.clamp(0.0, 1.0),
        }
    }
}

/// Um traço contínuo (caneta abaixada até levantada).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Stroke {
    pub pen: PenKind,
    /// 0xRRGGBB
    pub color: u32,
    /// Espessura base em pontos.
    pub width: f32,
    /// Opacidade 0..1.
    pub opacity: f32,
    pub points: Vec<InkPoint>,
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Bounds {
    pub min_x: f32,
    pub min_y: f32,
    pub max_x: f32,
    pub max_y: f32,
}

impl Bounds {
    pub fn from_point(x: f32, y: f32) -> Self {
        Self {
            min_x: x,
            min_y: y,
            max_x: x,
            max_y: y,
        }
    }

    pub fn include(&mut self, x: f32, y: f32) {
        self.min_x = self.min_x.min(x);
        self.min_y = self.min_y.min(y);
        self.max_x = self.max_x.max(x);
        self.max_y = self.max_y.max(y);
    }

    pub fn expand(&mut self, r: f32) {
        self.min_x -= r;
        self.min_y -= r;
        self.max_x += r;
        self.max_y += r;
    }

    pub fn width(&self) -> f32 {
        self.max_x - self.min_x
    }

    pub fn height(&self) -> f32 {
        self.max_y - self.min_y
    }

    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.min_x && x <= self.max_x && y >= self.min_y && y <= self.max_y
    }
}

impl Stroke {
    pub fn new(pen: PenKind, color: u32, width: f32, opacity: f32) -> Self {
        Self {
            pen,
            color,
            width,
            opacity,
            points: Vec::new(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.points.is_empty()
    }

    /// Raio do traço em um ponto, considerando pressão quando a caneta é sensível.
    pub fn radius_at(&self, p: &InkPoint) -> f32 {
        let k = if self.pen.pressure_sensitive() {
            0.35 + 1.3 * p.pressure
        } else {
            1.0
        };
        self.width * 0.5 * k
    }

    /// Retângulo envolvente com a espessura máxima do traço.
    pub fn bounds(&self) -> Option<Bounds> {
        let mut b: Option<Bounds> = None;
        for p in &self.points {
            let r = self.radius_at(p);
            match &mut b {
                None => {
                    let mut nb = Bounds::from_point(p.x, p.y);
                    nb.expand(r);
                    b = Some(nb);
                }
                Some(nb) => {
                    nb.min_x = nb.min_x.min(p.x - r);
                    nb.min_y = nb.min_y.min(p.y - r);
                    nb.max_x = nb.max_x.max(p.x + r);
                    nb.max_y = nb.max_y.max(p.y + r);
                }
            }
        }
        b
    }

    /// Menor distância de um ponto ao traço (para borracha e seleção).
    pub fn distance_to(&self, x: f32, y: f32) -> f32 {
        let mut best = f32::MAX;
        for (a, b) in self.points.iter().zip(self.points.iter().skip(1)) {
            best = best.min(segment_distance(x, y, a.x, a.y, b.x, b.y));
        }
        if self.points.len() == 1 {
            let p = &self.points[0];
            best = ((p.x - x).powi(2) + (p.y - y).powi(2)).sqrt();
        }
        best
    }

    /// Marca se o traço toca um círculo com centro (x, y) e raio `r`.
    pub fn hits_circle(&self, x: f32, y: f32, r: f32) -> bool {
        if let Some(b) = self.bounds() {
            let (min_x, min_y) = (b.min_x - r, b.min_y - r);
            let (max_x, max_y) = (b.max_x + r, b.max_y + r);
            if x < min_x || x > max_x || y < min_y || y > max_y {
                return false;
            }
        }
        let max_r = self
            .points
            .iter()
            .map(|p| self.radius_at(p))
            .fold(0.0, f32::max);
        self.distance_to(x, y) <= r + max_r
    }

    /// Remove os pontos dentro do círculo e devolve os pedaços restantes.
    /// Devolve `vec![self.clone()]` se nada foi apagado.
    pub fn erase_circle(&self, x: f32, y: f32, r: f32) -> Vec<Stroke> {
        let max_r = self
            .points
            .iter()
            .map(|p| self.radius_at(p))
            .fold(0.0, f32::max);
        let mut out = Vec::new();
        let mut current: Vec<InkPoint> = Vec::new();
        for p in &self.points {
            let d = ((p.x - x).powi(2) + (p.y - y).powi(2)).sqrt();
            if d - self.radius_at(p) <= r + 0.0 && d <= r + max_r {
                if !current.is_empty() {
                    out.push(current.clone());
                    current.clear();
                }
            } else {
                current.push(*p);
            }
        }
        if out.is_empty() {
            return vec![self.clone()];
        }
        if !current.is_empty() {
            out.push(current);
        }
        out.into_iter()
            .map(|pts| Stroke {
                points: pts,
                ..self.clone()
            })
            .collect()
    }
}

/// Distância do ponto (px, py) ao segmento (ax, ay)-(bx, by).
pub fn segment_distance(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let dx = bx - ax;
    let dy = by - ay;
    let len2 = dx * dx + dy * dy;
    let t = if len2 == 0.0 {
        0.0
    } else {
        (((px - ax) * dx + (py - ay) * dy) / len2).clamp(0.0, 1.0)
    };
    let cx = ax + t * dx;
    let cy = ay + t * dy;
    ((px - cx).powi(2) + (py - cy).powi(2)).sqrt()
}

/// Grupo de traços desenhados juntos (permite agrupar laço/`selection` depois).
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct StrokeGroup {
    pub strokes: Vec<Stroke>,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum TextAlign {
    #[default]
    Left,
    Center,
    Right,
}

/// Caixa de texto (texto simples com estilo uniforme).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct TextBlock {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub text: String,
    pub font_size: f32,
    /// 0xRRGGBB
    pub color: u32,
    pub bold: bool,
    pub italic: bool,
    pub align: TextAlign,
    /// Cor de fundo opcional (marca-texto).
    pub background: Option<u32>,
}

impl TextBlock {
    pub fn new(x: f32, y: f32, width: f32) -> Self {
        Self {
            x,
            y,
            width,
            text: String::new(),
            font_size: 18.0,
            color: 0x00_00_00,
            bold: false,
            italic: false,
            align: TextAlign::Left,
            background: None,
        }
    }
}

/// Imagem inserida. `path` é relativo ao diretório da nota (`media/...`).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ImageBlock {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub path: String,
}

/// Gravação de áudio anexada. `path` relativo ao diretório da nota.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct AudioBlock {
    pub x: f32,
    pub y: f32,
    pub path: String,
    pub duration_secs: Option<f32>,
    pub name: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ElemKind {
    Ink(StrokeGroup),
    Text(TextBlock),
    Image(ImageBlock),
    Audio(AudioBlock),
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Element {
    pub id: Id,
    pub kind: ElemKind,
}

impl Element {
    pub fn new(kind: ElemKind) -> Self {
        Self {
            id: Id::new(),
            kind,
        }
    }

    /// Retângulo envolvente no sistema da página.
    pub fn bounds(&self) -> Option<Bounds> {
        match &self.kind {
            ElemKind::Ink(g) => {
                let mut acc: Option<Bounds> = None;
                for s in &g.strokes {
                    if let Some(b) = s.bounds() {
                        match &mut acc {
                            None => acc = Some(b),
                            Some(a) => {
                                a.include(b.min_x, b.min_y);
                                a.include(b.max_x, b.max_y);
                            }
                        }
                    }
                }
                acc
            }
            ElemKind::Text(t) => {
                let lines = t.text.lines().count().max(1) as f32;
                let mut b = Bounds::from_point(t.x, t.y);
                b.include(t.x + t.width, t.y + lines * t.font_size * 1.4);
                Some(b)
            }
            ElemKind::Image(i) => {
                let mut b = Bounds::from_point(i.x, i.y);
                b.include(i.x + i.width, i.y + i.height);
                Some(b)
            }
            ElemKind::Audio(a) => {
                let mut b = Bounds::from_point(a.x, a.y);
                b.include(a.x + 220.0, a.y + 48.0);
                Some(b)
            }
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Page {
    pub id: Id,
    pub layout: PageLayout,
    pub background: PageBackground,
    pub elements: Vec<Element>,
}

impl Page {
    pub fn new(layout: PageLayout, background: PageBackground) -> Self {
        Self {
            id: Id::new(),
            layout,
            background,
            elements: Vec::new(),
        }
    }

    /// Altura efetiva: a do layout, ou o suficiente para conter o conteúdo em páginas infinitas.
    pub fn effective_height(&self) -> f32 {
        let base = self.layout.height();
        if !self.layout.is_infinite() {
            return base;
        }
        let mut h = base;
        for e in &self.elements {
            if let Some(b) = e.bounds() {
                h = h.max(b.max_y + 80.0);
            }
        }
        h
    }

    pub fn content_bounds(&self) -> Option<Bounds> {
        let mut acc: Option<Bounds> = None;
        for e in &self.elements {
            if let Some(b) = e.bounds() {
                match &mut acc {
                    None => acc = Some(b),
                    Some(a) => {
                        a.include(b.min_x, b.min_y);
                        a.include(b.max_x, b.max_y);
                    }
                }
            }
        }
        acc
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Document {
    pub version: u32,
    pub pages: Vec<Page>,
    /// Direção de rolagem: true = vertical, false = horizontal.
    pub scroll_vertical: bool,
}

impl Default for Document {
    fn default() -> Self {
        Self::new(PageLayout::default(), PageBackground::default())
    }
}

impl Document {
    pub const FORMAT_VERSION: u32 = 1;

    pub fn new(layout: PageLayout, background: PageBackground) -> Self {
        Self {
            version: Self::FORMAT_VERSION,
            pages: vec![Page::new(layout, background)],
            scroll_vertical: true,
        }
    }

    pub fn page(&self, index: usize) -> Option<&Page> {
        self.pages.get(index)
    }

    pub fn page_mut(&mut self, index: usize) -> Option<&mut Page> {
        self.pages.get_mut(index)
    }

    pub fn add_page(&mut self, layout: PageLayout, background: PageBackground) -> usize {
        self.pages.push(Page::new(layout, background));
        self.pages.len() - 1
    }

    pub fn remove_page(&mut self, index: usize) -> bool {
        if self.pages.len() <= 1 {
            return false;
        }
        if index < self.pages.len() {
            self.pages.remove(index);
            return true;
        }
        false
    }

    /// Texto plano de todas as páginas (para busca e exportação).
    pub fn plain_text(&self) -> String {
        let mut out = String::new();
        for p in &self.pages {
            for e in &p.elements {
                if let ElemKind::Text(t) = &e.kind {
                    out.push_str(&t.text);
                    out.push('\n');
                }
            }
        }
        out
    }

    /// Tipo percebido pelo conteúdo.
    pub fn kind(&self) -> NoteKind {
        let (mut ink, mut text, mut image, mut audio) = (false, false, false, false);
        for p in &self.pages {
            for e in &p.elements {
                match &e.kind {
                    ElemKind::Ink(g) if g.strokes.iter().any(|s| !s.is_empty()) => ink = true,
                    ElemKind::Text(t) if !t.text.trim().is_empty() => text = true,
                    ElemKind::Image(_) => image = true,
                    ElemKind::Audio(_) => audio = true,
                    _ => {}
                }
            }
        }
        if audio {
            NoteKind::Audio
        } else if image && !ink && !text {
            NoteKind::Image
        } else if ink {
            NoteKind::Handwriting
        } else if text {
            NoteKind::Text
        } else {
            NoteKind::Empty
        }
    }

    pub fn is_empty(&self) -> bool {
        self.kind() == NoteKind::Empty
    }
}

// ---------------------------------------------------------------------------
// Utilidades de cor
// ---------------------------------------------------------------------------

/// Converte 0xRRGGBB em (r, g, b).
pub fn rgb(color: u32) -> (u8, u8, u8) {
    ((color >> 16) as u8, (color >> 8) as u8, color as u8)
}

/// Converte (r, g, b) em 0xRRGGBB.
pub fn pack_rgb(r: u8, g: u8, b: u8) -> u32 {
    ((r as u32) << 16) | ((g as u32) << 8) | b as u32
}

/// Luminância percebida 0..1.
pub fn luminance(color: u32) -> f32 {
    let (r, g, b) = rgb(color);
    (0.2126 * r as f32 + 0.7152 * g as f32 + 0.0722 * b as f32) / 255.0
}

/// Interpola entre duas cores (t em 0..1).
pub fn mix(a: u32, b: u32, t: f32) -> u32 {
    let t = t.clamp(0.0, 1.0);
    let (ar, ag, ab) = rgb(a);
    let (br, bg, bb) = rgb(b);
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    pack_rgb(l(ar, br), l(ag, bg), l(ab, bb))
}

/// Converte `#RRGGBB` em 0xRRGGBB.
pub fn parse_hex(s: &str) -> Option<u32> {
    let s = s.trim().trim_start_matches('#');
    if s.len() != 6 || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    u32::from_str_radix(s, 16).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stroke_bounds_include_width() {
        let mut s = Stroke::new(PenKind::Ballpoint, 0, 4.0, 1.0);
        s.points.push(InkPoint::new(10.0, 10.0));
        s.points.push(InkPoint::new(50.0, 10.0));
        let b = s.bounds().unwrap();
        assert!(b.min_x <= 8.0 && b.max_x >= 52.0);
    }

    #[test]
    fn erase_splits_stroke() {
        let mut s = Stroke::new(PenKind::Ballpoint, 0, 2.0, 1.0);
        for i in 0..=100 {
            s.points.push(InkPoint::new(i as f32 * 5.0, 0.0));
        }
        let parts = s.erase_circle(250.0, 0.0, 10.0);
        assert_eq!(parts.len(), 2);
        assert_eq!(s.erase_circle(250.0, 500.0, 10.0).len(), 1);
    }

    #[test]
    fn document_kind() {
        let mut d = Document::default();
        assert_eq!(d.kind(), NoteKind::Empty);
        let mut g = StrokeGroup::default();
        g.strokes.push(Stroke::new(PenKind::Pencil, 0, 2.0, 1.0));
        g.strokes[0].points.push(InkPoint::new(1.0, 1.0));
        d.pages[0].elements.push(Element::new(ElemKind::Ink(g)));
        assert_eq!(d.kind(), NoteKind::Handwriting);
        assert!(d.plain_text().is_empty());
    }

    #[test]
    fn colors() {
        assert_eq!(parse_hex("#1A2B3C"), Some(0x1A2B3C));
        assert_eq!(parse_hex("zz"), None);
        assert_eq!(mix(0x00_00_00, 0xFF_FF_FF, 0.5), 0x80_80_80);
        assert!(luminance(0xFF_FF_FF) > luminance(0x10_10_10));
    }
}
