//! Entrada bruta da caneta (stylus), lida por fora do egui.
//!
//! egui-winit/winit descartam o tipo da ponta (borracha) e os botões da caneta: o Windows
//! chega ao egui como `Touch` só com posição e força. Este módulo observa a entrada no
//! nível do sistema operacional e expõe um [`StylusState`] por frame:
//!
//! - **Windows**: subclass da janela (`SetWindowSubclass`) tratando `WM_POINTER*`, com
//!   `GetPointerType`/`GetPointerInfo`/`GetPointerPenInfo`. O winit continua recebendo
//!   tudo (`DefSubclassProc`). O estado fica em atômicos (`static`).
//! - **Wayland** (feature `octotablet`): `octotablet::Manager` criado a partir do
//!   `wl_display` do eframe e bombeado a cada [`StylusState::current`].
//! - **X11**: sem backend (octotablet 0.1 não suporta) → sempre "sem caneta".
//!
//! Sem dispositivo (mouse comum), tudo fica em [`StylusState::empty`] e o app se comporta
//! como antes.

use std::sync::atomic::{AtomicBool, Ordering};

#[cfg(target_os = "windows")]
use std::sync::atomic::{AtomicI32, AtomicU32, AtomicU8};

/// Ponta da caneta em uso (ou nenhum dispositivo de caneta).
#[cfg_attr(
    not(any(target_os = "windows", feature = "octotablet")),
    allow(dead_code)
)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StylusTool {
    /// Mouse, dedo, ou nenhuma caneta em alcance.
    #[default]
    None,
    /// Ponta de escrever.
    Pen,
    /// Ponta de apagar (traseira da S Pen).
    Eraser,
}

/// Leitura da caneta em um instante.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct StylusState {
    pub tool: StylusTool,
    /// Bitmask: bit0 = botão 1, bit1 = botão 2, bit2 = botão 3.
    pub buttons: u8,
    /// Pressão 0..1, se o dispositivo informa.
    pub pressure: Option<f32>,
    /// Inclinação (x, y) em graus, se houver.
    pub tilt: Option<(f32, f32)>,
    /// A caneta está tocando a superfície.
    pub contact: bool,
    /// A caneta está em alcance (hover incluído). `tool` só é `Pen`/`Eraser` aqui.
    pub in_range: bool,
}

impl StylusState {
    /// Estado "sem caneta" (mouse comum).
    pub const fn empty() -> Self {
        Self {
            tool: StylusTool::None,
            buttons: 0,
            pressure: None,
            tilt: None,
            contact: false,
            in_range: false,
        }
    }

    /// A caneta (ponta de escrever ou de apagar) está tocando a superfície.
    pub fn pen_contact(self) -> bool {
        self.contact && self.tool != StylusTool::None
    }

    /// É um toque de dedo/palma: o backend conhece canetas (já viu uma), mas este
    /// contato não é de caneta. Sem backend, nunca é "dedo" (não dá para saber).
    pub fn finger_touch(self) -> bool {
        self.contact && self.tool == StylusTool::None && Self::seen()
    }

    /// True se o botão `n` (1..=3) está pressionado.
    pub fn button(self, n: u8) -> bool {
        (1..=3).contains(&n) && self.buttons & (1 << (n - 1)) != 0
    }

    /// O backend já viu alguma caneta nesta sessão (Windows: sempre que houve WM_POINTER
    /// de caneta; Wayland: quando um tool do protocolo entrou em alcance).
    pub fn seen() -> bool {
        if backend_available() {
            SEEN.load(Ordering::Relaxed)
        } else {
            false
        }
    }
}

/// Há algum backend de caneta compilado nesta plataforma.
pub const fn backend_available() -> bool {
    cfg!(any(target_os = "windows", feature = "octotablet"))
}

static SEEN: AtomicBool = AtomicBool::new(false);

// ---------------------------------------------------------------------------
// Mapeamento puro (testável) das flags do Windows para `StylusState`
// ---------------------------------------------------------------------------

#[cfg(any(target_os = "windows", test))]
mod win_flags {
    use super::{StylusState, StylusTool};

    /// `POINTER_INPUT_TYPE` que o Windows chama de caneta (`PT_PEN`).
    pub(super) const PT_PEN: i32 = 3;
    /// `POINTER_INPUT_TYPE` de toque (`PT_TOUCH`).
    #[cfg(test)]
    pub(super) const PT_TOUCH: i32 = 2;

    pub(super) const POINTER_FLAG_INCONTACT: u32 = 0x0004;
    pub(super) const POINTER_FLAG_INRANGE: u32 = 0x0002;
    pub(super) const POINTER_FLAG_FIRSTBUTTON: u32 = 0x0010;
    pub(super) const POINTER_FLAG_SECONDBUTTON: u32 = 0x0020;
    pub(super) const POINTER_FLAG_THIRDBUTTON: u32 = 0x0040;

    pub(super) const PEN_FLAG_ERASER: u32 = 0x0001;
    pub(super) const PEN_FLAG_INVERTED: u32 = 0x0002;
    pub(super) const PEN_MASK_PRESSURE: u32 = 0x0004;
    pub(super) const PEN_MASK_TILT: u32 = 0x0010;

    /// Escala da pressão normalizada do Windows (0..1024).
    const PRESSURE_MAX: f32 = 1024.0;

    /// Converte as flags de um `WM_POINTER*` (campos `pointerFlags`, `penFlags`, `penMask`,
    /// `pressure`, `tiltX/Y` de `POINTER_INFO`/`POINTER_PEN_INFO`) em [`StylusState`].
    ///
    /// - Tipo caneta → `tool` = `Eraser` (se `PEN_FLAG_ERASER` ou `PEN_FLAG_INVERTED`) ou `Pen`.
    /// - Toque/mouse → `tool = None` (dedo não é caneta), mantendo o contato para o editor
    ///   poder impedir que o mouse desenhe ao mesmo tempo.
    pub(super) fn state_from_pointer_flags(
        pointer_type: i32,
        pointer_flags: u32,
        pen_flags: u32,
        pen_mask: u32,
        pressure: u32,
        tilt_x: i32,
        tilt_y: i32,
    ) -> StylusState {
        let mut s = StylusState::empty();
        s.contact = pointer_flags & POINTER_FLAG_INCONTACT != 0;
        s.in_range = s.contact || pointer_flags & POINTER_FLAG_INRANGE != 0;
        s.buttons = u8::from(pointer_flags & POINTER_FLAG_FIRSTBUTTON != 0)
            | u8::from(pointer_flags & POINTER_FLAG_SECONDBUTTON != 0) << 1
            | u8::from(pointer_flags & POINTER_FLAG_THIRDBUTTON != 0) << 2;
        if pointer_type == PT_PEN {
            s.tool = if pen_flags & (PEN_FLAG_ERASER | PEN_FLAG_INVERTED) != 0 {
                StylusTool::Eraser
            } else {
                StylusTool::Pen
            };
            if pen_mask & PEN_MASK_PRESSURE != 0 {
                s.pressure = Some((pressure as f32 / PRESSURE_MAX).clamp(0.0, 1.0));
            }
            if pen_mask & PEN_MASK_TILT != 0 {
                s.tilt = Some((tilt_x as f32, tilt_y as f32));
            }
        }
        s
    }
}

#[cfg(target_os = "windows")]
use win_flags::{state_from_pointer_flags, PT_PEN};

/// Um evento de caneta já normalizado (comum ao Windows e ao Wayland), usado para
/// acumular o estado de um frame.
#[cfg(any(all(target_os = "linux", feature = "octotablet"), test))]
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum StylusEvent {
    /// A caneta entrou em alcance com esta ponta.
    In(StylusTool),
    Pose {
        pressure: Option<f32>,
        tilt: Option<(f32, f32)>,
    },
    Down,
    Up,
    /// Botão `n` (1..=3) pressionado ou solto.
    Button {
        n: u8,
        pressed: bool,
    },
    /// Saiu de alcance / removido.
    Out,
}

/// Aplica um evento ao estado acumulado (puro). Devolve `true` se o estado mudou.
#[cfg(any(all(target_os = "linux", feature = "octotablet"), test))]
pub fn apply_event(state: &mut StylusState, ev: StylusEvent) -> bool {
    let before = *state;
    match ev {
        StylusEvent::In(tool) => {
            state.tool = tool;
            state.in_range = true;
        }
        StylusEvent::Pose { pressure, tilt } => {
            state.pressure = pressure;
            state.tilt = tilt;
        }
        StylusEvent::Down => state.contact = true,
        StylusEvent::Up => {
            state.contact = false;
            state.pressure = None;
        }
        StylusEvent::Button { n, pressed } => {
            if (1..=3).contains(&n) {
                let bit = 1 << (n - 1);
                if pressed {
                    state.buttons |= bit;
                } else {
                    state.buttons &= !bit;
                }
            }
        }
        StylusEvent::Out => *state = StylusState::empty(),
    }
    *state != before
}

/// Fim de interação (saiu de alcance, soltou, cancelado): zera botões e contato mas
/// mantém a ponta se a caneta ainda está em alcance.
#[cfg(any(target_os = "windows", test))]
pub fn end_contact(state: &mut StylusState) {
    state.contact = false;
    state.buttons = 0;
    state.pressure = None;
}

// ---------------------------------------------------------------------------
// Instalação e leitura por plataforma
// ---------------------------------------------------------------------------

/// Instala o observador de caneta para a janela do app. No-op onde não há backend.
/// Deve ser chamado uma vez, a partir de `eframe::CreationContext`.
pub fn install(cc: &eframe::CreationContext<'_>) {
    #[cfg(target_os = "windows")]
    windows_impl::install(cc);
    #[cfg(all(target_os = "linux", feature = "octotablet"))]
    wayland_impl::install(cc);
    #[cfg(not(any(
        target_os = "windows",
        all(target_os = "linux", feature = "octotablet")
    )))]
    let _ = cc;
}

/// Libera o backend antes da janela/display serem destruídos (chamar em `on_exit`).
pub fn shutdown() {
    #[cfg(all(target_os = "linux", feature = "octotablet"))]
    wayland_impl::shutdown();
}

/// Lê o estado da caneta deste frame.
pub fn current() -> StylusState {
    #[cfg(target_os = "windows")]
    {
        windows_impl::current()
    }
    #[cfg(all(not(target_os = "windows"), feature = "octotablet"))]
    {
        wayland_impl::current()
    }
    #[cfg(not(any(target_os = "windows", feature = "octotablet")))]
    {
        StylusState::empty()
    }
}

// ---------------------------------------------------------------------------
// Windows: subclass Win32 + WM_POINTER*
// ---------------------------------------------------------------------------

#[cfg(target_os = "windows")]
mod windows_impl {
    use super::*;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::UI::Input::Pointer::{
        GetPointerInfo, GetPointerPenInfo, GetPointerType, POINTER_INFO, POINTER_PEN_INFO,
    };
    use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
    use windows::Win32::UI::WindowsAndMessaging::{
        WM_NCDESTROY, WM_POINTERCAPTURECHANGED, WM_POINTERDOWN, WM_POINTERENTER, WM_POINTERLEAVE,
        WM_POINTERUP, WM_POINTERUPDATE,
    };

    // Estado compartilhado entre o procedimento da janela e o frame do egui.
    static TOOL: AtomicU8 = AtomicU8::new(0); // 0 none / 1 pen / 2 eraser
    static BUTTONS: AtomicU8 = AtomicU8::new(0);
    static PRESSURE: AtomicU32 = AtomicU32::new(u32::MAX); // bits de f32; MAX = None
    static TILT_X: AtomicI32 = AtomicI32::new(i32::MIN); // i32::MIN = None
    static TILT_Y: AtomicI32 = AtomicI32::new(i32::MIN);
    static CONTACT: AtomicBool = AtomicBool::new(false);
    static IN_RANGE: AtomicBool = AtomicBool::new(false);

    const SUBCLASS_ID: usize = 0x5_50_45_4E; // "SPEN"

    fn store(s: &StylusState) {
        TOOL.store(
            match s.tool {
                StylusTool::None => 0,
                StylusTool::Pen => 1,
                StylusTool::Eraser => 2,
            },
            Ordering::Relaxed,
        );
        BUTTONS.store(s.buttons, Ordering::Relaxed);
        PRESSURE.store(
            s.pressure.map_or(u32::MAX, |p| p.to_bits()),
            Ordering::Relaxed,
        );
        TILT_X.store(s.tilt.map_or(i32::MIN, |t| t.0 as i32), Ordering::Relaxed);
        TILT_Y.store(s.tilt.map_or(i32::MIN, |t| t.1 as i32), Ordering::Relaxed);
        CONTACT.store(s.contact, Ordering::Relaxed);
        IN_RANGE.store(s.in_range, Ordering::Relaxed);
    }

    fn load() -> StylusState {
        let mut s = StylusState::empty();
        s.tool = match TOOL.load(Ordering::Relaxed) {
            1 => StylusTool::Pen,
            2 => StylusTool::Eraser,
            _ => StylusTool::None,
        };
        s.buttons = BUTTONS.load(Ordering::Relaxed);
        s.pressure = match PRESSURE.load(Ordering::Relaxed) {
            u32::MAX => None,
            bits => Some(f32::from_bits(bits)),
        };
        let (tx, ty) = (
            TILT_X.load(Ordering::Relaxed),
            TILT_Y.load(Ordering::Relaxed),
        );
        s.tilt = if tx == i32::MIN || ty == i32::MIN {
            None
        } else {
            Some((tx as f32, ty as f32))
        };
        s.contact = CONTACT.load(Ordering::Relaxed);
        s.in_range = IN_RANGE.load(Ordering::Relaxed);
        s
    }

    /// Id do ponteiro: `GET_POINTERID_WPARAM` (palavra inferior do wParam).
    fn pointer_id(wparam: WPARAM) -> u32 {
        (wparam.0 & 0xFFFF) as u32
    }

    fn pointer_type(id: u32) -> Option<i32> {
        let mut ty = Default::default();
        unsafe { GetPointerType(id, &mut ty) }.ok().map(|_| ty.0)
    }

    /// Lê as informações de um ponteiro e atualiza os atômicos. Devolve false se o
    /// ponteiro já não existe mais (nada é alterado).
    fn update_from_pointer(id: u32) -> bool {
        let Some(pointer_type) = pointer_type(id) else {
            return false;
        };
        let mut info = POINTER_INFO::default();
        // Safety: `id` veio do wParam de uma mensagem WM_POINTER*; `info` é um ponteiro
        // válido para escrita.
        if unsafe { GetPointerInfo(id, &mut info) }.is_err() {
            return false;
        }
        let pointer_flags = info.pointerFlags.0;
        let mut s = state_from_pointer_flags(pointer_type, pointer_flags, 0, 0, 0, 0, 0);
        if pointer_type == PT_PEN {
            let mut pen = POINTER_PEN_INFO::default();
            if unsafe { GetPointerPenInfo(id, &mut pen) }.is_ok() {
                s = state_from_pointer_flags(
                    pointer_type,
                    pointer_flags,
                    pen.penFlags,
                    pen.penMask,
                    pen.pressure,
                    pen.tiltX,
                    pen.tiltY,
                );
            }
            SEEN.store(true, Ordering::Relaxed);
        }
        // Fora de alcance não há botão "segurando" nada para o app.
        if !s.in_range {
            end_contact(&mut s);
        }
        store(&s);
        true
    }

    unsafe extern "system" fn subclass_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        _uid: usize,
        _ref: usize,
    ) -> LRESULT {
        let id = pointer_id(wparam);
        match msg {
            WM_POINTERENTER | WM_POINTERDOWN | WM_POINTERUPDATE | WM_POINTERUP => {
                update_from_pointer(id);
            }
            // Perda de captura (caneta levantada, janela perdeu o foco): relê o ponteiro;
            // se ele já não existe mais, o estado é zerado.
            WM_POINTERCAPTURECHANGED => {
                if !update_from_pointer(id) {
                    store(&StylusState::empty());
                }
            }
            WM_POINTERLEAVE => {
                // Só a própria caneta saindo zera o estado (mouse/toque não são caneta).
                if pointer_type(id) == Some(PT_PEN) {
                    store(&StylusState::empty());
                }
            }
            WM_NCDESTROY => {
                let _ = RemoveWindowSubclass(hwnd, Some(subclass_proc), SUBCLASS_ID);
                store(&StylusState::empty());
            }
            _ => {}
        }
        DefSubclassProc(hwnd, msg, wparam, lparam)
    }

    pub(super) fn install(cc: &eframe::CreationContext<'_>) {
        let Ok(handle) = cc.window_handle() else {
            return;
        };
        let RawWindowHandle::Win32(win) = handle.as_raw() else {
            return;
        };
        let hwnd = HWND(win.hwnd.get() as *mut core::ffi::c_void);
        unsafe {
            let _ = SetWindowSubclass(hwnd, Some(subclass_proc), SUBCLASS_ID, 0);
        }
    }

    pub(super) fn current() -> StylusState {
        load()
    }
}

// ---------------------------------------------------------------------------
// Wayland: octotablet (feature `octotablet`)
// ---------------------------------------------------------------------------

#[cfg(all(target_os = "linux", feature = "octotablet"))]
mod wayland_impl {
    use super::*;
    use octotablet::events::{Event, ToolEvent};
    use octotablet::tool::{ButtonID, Type};
    use octotablet::Manager;
    use std::cell::RefCell;

    struct Wayland {
        manager: Manager,
        state: StylusState,
        /// Botões já vistos, ordenados por id opaco; a posição define o botão 1..=3.
        buttons: Vec<ButtonID>,
        /// Há uma caneta em alcance cujos eventos estamos seguindo.
        tracking: bool,
    }

    thread_local! {
        // O `Manager` não é `Send`/`Sync` (liga-se ao `wl_display` da thread da janela);
        // o eframe roda `update` e `on_exit` na mesma thread, então fica em thread-local.
        static MANAGER: RefCell<Option<Wayland>> = const { RefCell::new(None) };
    }

    /// Mapeia o tipo de ferramenta do protocolo para a ponta da caneta. Dedo, mouse e
    /// ferramentas emuladas não contam como caneta.
    pub fn tool_from_type(t: Option<Type>) -> StylusTool {
        match t {
            Some(Type::Eraser) => StylusTool::Eraser,
            Some(Type::Pen | Type::Pencil | Type::Brush | Type::Airbrush) => StylusTool::Pen,
            _ => StylusTool::None,
        }
    }

    /// Número (1..=3) de um botão opaco, estável enquanto a caneta está em alcance.
    fn button_number(buttons: &mut Vec<ButtonID>, id: ButtonID) -> Option<u8> {
        if !buttons.contains(&id) {
            buttons.push(id);
            buttons.sort_unstable();
        }
        let n = buttons.iter().position(|b| *b == id)? as u8 + 1;
        (n <= 3).then_some(n)
    }

    /// Acumula os eventos de um frame no estado (puro). Só a ferramenta que entrou em
    /// alcance é seguida, até sair.
    pub fn fold<'a>(
        state: &mut StylusState,
        buttons: &mut Vec<ButtonID>,
        tracking: &mut bool,
        events: impl IntoIterator<Item = (Option<Type>, ToolEvent<'a>)>,
    ) {
        for (tool_type, ev) in events {
            match ev {
                ToolEvent::In { .. } => {
                    *tracking = true;
                    buttons.clear();
                    let tool = tool_from_type(tool_type);
                    apply_event(state, StylusEvent::In(tool));
                    if tool != StylusTool::None {
                        SEEN.store(true, Ordering::Relaxed);
                    }
                }
                ToolEvent::Out | ToolEvent::Removed => {
                    if *tracking {
                        apply_event(state, StylusEvent::Out);
                        *tracking = false;
                        buttons.clear();
                    }
                }
                _ if *tracking => {
                    let sev = match ev {
                        ToolEvent::Pose(pose) => StylusEvent::Pose {
                            pressure: pose.pressure.get(),
                            tilt: pose.tilt.map(|[x, y]| (x, y)),
                        },
                        ToolEvent::Down => StylusEvent::Down,
                        ToolEvent::Up => StylusEvent::Up,
                        ToolEvent::Button { button_id, pressed } => StylusEvent::Button {
                            n: button_number(buttons, button_id).unwrap_or(0),
                            pressed,
                        },
                        ToolEvent::Added
                        | ToolEvent::Frame(_)
                        | ToolEvent::In { .. }
                        | ToolEvent::Out
                        | ToolEvent::Removed => continue,
                    };
                    apply_event(state, sev);
                }
                _ => {}
            }
        }
    }

    pub(super) fn install(cc: &eframe::CreationContext<'_>) {
        MANAGER.with_borrow_mut(|slot| {
            if slot.is_some() {
                return;
            }
            // Safety: o `Manager` é destruído em `shutdown()` (on_exit do eframe), antes do
            // `wl_display` da janela, e só é tocado na thread que criou a janela. O
            // `CreationContext` implementa HasDisplayHandle + HasWindowHandle com a mesma
            // versão (raw-window-handle 0.6) do winit, e o octotablet usa o mesmo
            // wayland-client 0.31 do winit 0.30.
            let manager = unsafe {
                octotablet::Builder::new()
                    .emulate_tool_from_mouse(false)
                    .build_raw(cc)
            };
            match manager {
                Ok(m) => {
                    *slot = Some(Wayland {
                        manager: m,
                        state: StylusState::empty(),
                        buttons: Vec::new(),
                        tracking: false,
                    })
                }
                Err(e) => {
                    // X11 (ou Wayland sem zwp_tablet_v2): fica sem backend, o app segue normal.
                    #[cfg(debug_assertions)]
                    eprintln!("[stylus] backend de caneta indisponível: {e}");
                }
            }
        })
    }

    pub(super) fn shutdown() {
        MANAGER.with_borrow_mut(|slot| *slot = None);
    }

    pub(super) fn current() -> StylusState {
        MANAGER
            .with_borrow_mut(|slot| {
                let w = slot.as_mut()?;
                let Wayland {
                    manager,
                    state,
                    buttons,
                    tracking,
                } = w;
                // Um único `pump` por frame: cada chamada descarta os eventos da anterior.
                // Os eventos emprestam o `Manager`, por isso são coletados antes de dobrar.
                let events = manager.pump().ok()?;
                let events: Vec<_> = events
                    .into_iter()
                    .filter_map(|e| match e {
                        Event::Tool { tool, event } => Some((tool.tool_type, event)),
                        _ => None,
                    })
                    .collect();
                fold(state, buttons, tracking, events);
                Some(*state)
            })
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::win_flags::*;
    use super::*;

    #[test]
    fn pen_tip_and_eraser_tip() {
        let pen = state_from_pointer_flags(PT_PEN, POINTER_FLAG_INRANGE, 0, 0, 0, 0, 0);
        assert_eq!(pen.tool, StylusTool::Pen);
        assert!(pen.in_range && !pen.contact);
        assert_eq!(pen.pressure, None);

        let eraser = state_from_pointer_flags(
            PT_PEN,
            POINTER_FLAG_INCONTACT | POINTER_FLAG_INRANGE,
            PEN_FLAG_ERASER,
            PEN_MASK_PRESSURE,
            512,
            0,
            0,
        );
        assert_eq!(eraser.tool, StylusTool::Eraser);
        assert!(eraser.contact);
        assert_eq!(eraser.pressure, Some(0.5));

        // Caneta invertida (sem flag de borracha) também é borracha.
        let inv = state_from_pointer_flags(PT_PEN, 0, PEN_FLAG_INVERTED, 0, 0, 0, 0);
        assert_eq!(inv.tool, StylusTool::Eraser);
    }

    #[test]
    fn buttons_pressure_and_tilt() {
        let s = state_from_pointer_flags(
            PT_PEN,
            POINTER_FLAG_FIRSTBUTTON | POINTER_FLAG_THIRDBUTTON,
            0,
            PEN_MASK_PRESSURE | PEN_MASK_TILT,
            2048, // acima do máximo → clamp
            -30,
            45,
        );
        assert_eq!(s.buttons, 0b101);
        assert!(s.button(1) && !s.button(2) && s.button(3));
        assert!(!s.button(0) && !s.button(4));
        assert_eq!(s.pressure, Some(1.0));
        assert_eq!(s.tilt, Some((-30.0, 45.0)));
    }

    #[test]
    fn touch_and_mouse_are_not_stylus() {
        let touch = state_from_pointer_flags(PT_TOUCH, POINTER_FLAG_INCONTACT, 0, 0, 300, 0, 0);
        assert_eq!(touch.tool, StylusTool::None);
        assert!(touch.contact && touch.in_range);
        assert_eq!(touch.pressure, None);

        let mouse = state_from_pointer_flags(4, 0, 0, 0, 0, 0, 0);
        assert_eq!(mouse, StylusState::empty());
    }

    #[test]
    fn events_accumulate_and_reset() {
        let mut s = StylusState::empty();
        assert!(apply_event(&mut s, StylusEvent::In(StylusTool::Pen)));
        assert_eq!(s.tool, StylusTool::Pen);
        assert!(s.in_range);
        apply_event(
            &mut s,
            StylusEvent::Pose {
                pressure: Some(0.25),
                tilt: Some((1.0, 2.0)),
            },
        );
        apply_event(&mut s, StylusEvent::Down);
        apply_event(
            &mut s,
            StylusEvent::Button {
                n: 2,
                pressed: true,
            },
        );
        assert!(s.contact);
        assert!(s.button(2));
        assert_eq!(s.pressure, Some(0.25));
        apply_event(&mut s, StylusEvent::Up);
        assert!(!s.contact);
        assert_eq!(s.pressure, None);
        assert!(s.button(2), "soltar a ponta não solta o botão");
        apply_event(
            &mut s,
            StylusEvent::Button {
                n: 2,
                pressed: false,
            },
        );
        assert!(!s.button(2));
        apply_event(
            &mut s,
            StylusEvent::Button {
                n: 9,
                pressed: true,
            },
        );
        assert_eq!(s.buttons, 0, "botão fora de 1..=3 é ignorado");
        apply_event(&mut s, StylusEvent::Out);
        assert_eq!(s, StylusState::empty());

        end_contact(&mut s);
        assert_eq!(s, StylusState::empty());
    }
}
