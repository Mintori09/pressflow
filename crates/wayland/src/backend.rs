use crate::backend_helpers::{
    BYTES_PER_PIXEL, INVISIBLE_SIZE, compute_buffer_layout, select_shm_format,
};
use crate::blur::BlurState;
use crate::error::WaylandError;
use crate::layer::map_placement;
use crate::pixel::{clear_transparent, swizzle_rgba_to_bgra};
use crate::scale::ScaleTracker;
use pressflow_core::{
    BackendError, BackendType, DisplayBackend, InputEvent, KeyboardMode, SurfaceBlurRegion,
    SurfaceGeometry, SurfacePlacement,
};
use smithay_client_toolkit::compositor::CompositorState;
use smithay_client_toolkit::output::OutputState;
use smithay_client_toolkit::reexports::client::globals::registry_queue_init;
use smithay_client_toolkit::reexports::client::protocol::{wl_keyboard, wl_shm};
use smithay_client_toolkit::reexports::client::{
    Connection, EventQueue, QueueHandle, delegate_noop,
};
use smithay_client_toolkit::registry::RegistryState;
use smithay_client_toolkit::seat::SeatState;
use smithay_client_toolkit::seat::keyboard::Modifiers;
use smithay_client_toolkit::shell::WaylandSurface;
use smithay_client_toolkit::shell::wlr_layer::{
    KeyboardInteractivity, Layer, LayerShell, LayerSurface,
};
use smithay_client_toolkit::shm::Shm;
use smithay_client_toolkit::shm::slot::SlotPool;
use wayland_protocols_plasma::blur::client::org_kde_kwin_blur::OrgKdeKwinBlur;
use wayland_protocols_plasma::blur::client::org_kde_kwin_blur_manager::OrgKdeKwinBlurManager;

pub struct WaylandState {
    pub(crate) registry_state: RegistryState,
    pub(crate) output_state: OutputState,
    compositor_state: CompositorState,
    layer_shell: LayerShell,
    pub(crate) shm: Shm,
    pub(crate) seat_state: SeatState,

    qh: QueueHandle<Self>,
    // Drop blur before layer_surface so release runs while wl_surface is alive.
    blur: BlurState,
    pub(crate) layer_surface: Option<LayerSurface>,
    pool: Option<SlotPool>,
    shm_format: wl_shm::Format,

    pub(crate) visible: bool,
    pub(crate) configured: bool,
    pub(crate) geometry: SurfaceGeometry,
    placement: SurfacePlacement,
    pub(crate) keyboard_mode: KeyboardMode,
    pub(crate) scale: ScaleTracker,

    pub(crate) keyboard: Option<wl_keyboard::WlKeyboard>,
    pub(crate) modifiers: Modifiers,
    pub(crate) pending_events: Vec<InputEvent>,
}

delegate_noop!(WaylandState: ignore OrgKdeKwinBlurManager);
delegate_noop!(WaylandState: ignore OrgKdeKwinBlur);

impl WaylandState {
    pub fn drain_events(&mut self) -> Vec<InputEvent> {
        std::mem::take(&mut self.pending_events)
    }

    pub(crate) fn clear_layer_surface(&mut self) {
        self.blur.release();
        self.layer_surface = None;
        self.configured = false;
    }

    fn ensure_layer_surface(&mut self) -> Result<&LayerSurface, BackendError> {
        if self.layer_surface.is_none() {
            let wl_surface = self.compositor_state.create_surface(&self.qh);
            wl_surface.set_buffer_scale(i32::try_from(self.scale.factor()).unwrap_or(1));
            let layer = self.layer_shell.create_layer_surface(
                &self.qh,
                wl_surface,
                Layer::Overlay,
                Some("pressflow-hud"),
                None,
            );
            let lp = map_placement(self.placement);
            layer.set_anchor(lp.anchor);
            layer.set_margin(lp.top, lp.right, lp.bottom, lp.left);
            layer.set_exclusive_zone(0);
            layer.set_keyboard_interactivity(map_keyboard_mode(self.keyboard_mode));
            layer.set_size(self.geometry.width.max(1), self.geometry.height.max(1));
            layer.commit();
            self.configured = false;
            self.layer_surface = Some(layer);
        }
        self.layer_surface
            .as_ref()
            .ok_or_else(|| BackendError::RenderFailed("layer surface unavailable".into()))
    }

    fn ensure_pool(&mut self, required_bytes: usize) -> Result<&mut SlotPool, BackendError> {
        let initial =
            required_bytes.max(INVISIBLE_SIZE as usize * INVISIBLE_SIZE as usize * BYTES_PER_PIXEL);
        if self.pool.is_none() {
            let pool = SlotPool::new(initial, &self.shm).map_err(|err| {
                BackendError::RenderFailed(format!("SHM pool init failed: {err}"))
            })?;
            self.pool = Some(pool);
        }
        let pool = self
            .pool
            .as_mut()
            .ok_or_else(|| BackendError::RenderFailed("SHM pool unavailable".into()))?;
        if pool.len() < required_bytes {
            pool.resize(required_bytes).map_err(|err| {
                BackendError::RenderFailed(format!("SHM pool resize failed: {err}"))
            })?;
        }
        Ok(pool)
    }

    fn render_buffer<F>(&mut self, width: u32, height: u32, f: F) -> Result<(), BackendError>
    where
        F: FnOnce(&mut [u8], usize) -> Result<(), BackendError>,
    {
        let width = width.max(1);
        let height = height.max(1);
        let (stride, byte_size) = compute_buffer_layout(width, height)
            .map_err(|err| BackendError::RenderFailed(err.to_string()))?;

        let shm_format = self.shm_format;
        self.ensure_layer_surface()?;
        if !self.configured {
            return Ok(());
        }
        self.ensure_pool(byte_size)?;

        let pool = self
            .pool
            .as_mut()
            .ok_or_else(|| BackendError::RenderFailed("SHM pool unavailable".into()))?;
        let (buffer, canvas) = pool
            .create_buffer(
                i32::try_from(width)
                    .map_err(|_| BackendError::RenderFailed("width overflow".into()))?,
                i32::try_from(height)
                    .map_err(|_| BackendError::RenderFailed("height overflow".into()))?,
                i32::try_from(stride)
                    .map_err(|_| BackendError::RenderFailed("stride overflow".into()))?,
                shm_format,
            )
            .map_err(|err| BackendError::RenderFailed(format!("SHM buffer alloc failed: {err}")))?;

        clear_transparent(canvas);
        f(canvas, stride)?;
        if shm_format == wl_shm::Format::Argb8888 {
            swizzle_rgba_to_bgra(canvas);
        }

        let layer = self
            .layer_surface
            .as_ref()
            .ok_or_else(|| BackendError::RenderFailed("layer surface unavailable".into()))?;
        let surface = layer.wl_surface();
        buffer
            .attach_to(surface)
            .map_err(|err| BackendError::RenderFailed(format!("SHM attach failed: {err}")))?;
        surface.damage_buffer(
            0,
            0,
            i32::try_from(width).unwrap_or(i32::MAX),
            i32::try_from(height).unwrap_or(i32::MAX),
        );
        surface.commit();
        Ok(())
    }

    pub(crate) fn attach_invisible_buffer(&mut self) -> Result<(), BackendError> {
        let scale = self.scale.factor();
        let buf_w = self.geometry.width.max(1).saturating_mul(scale);
        let buf_h = self.geometry.height.max(1).saturating_mul(scale);
        self.render_buffer(buf_w, buf_h, |_buf, _stride| Ok(()))
    }

    pub(crate) fn show_invisible_standby(&mut self) -> Result<(), BackendError> {
        self.blur.release();
        self.geometry = SurfaceGeometry {
            width: INVISIBLE_SIZE,
            height: INVISIBLE_SIZE,
        };
        let was_created = self.layer_surface.is_none();
        let _ = self.ensure_layer_surface()?;
        if !was_created && let Some(layer) = &self.layer_surface {
            layer.set_exclusive_zone(0);
            layer.set_keyboard_interactivity(KeyboardInteractivity::Exclusive);
            layer.set_size(INVISIBLE_SIZE, INVISIBLE_SIZE);
            if !self.configured {
                layer.commit();
            }
        }
        if !self.configured {
            return Ok(());
        }
        self.attach_invisible_buffer()
    }
}

fn map_keyboard_mode(mode: KeyboardMode) -> KeyboardInteractivity {
    match mode {
        KeyboardMode::None => KeyboardInteractivity::None,
        KeyboardMode::Exclusive => KeyboardInteractivity::Exclusive,
    }
}

pub struct WaylandBackend {
    conn: Connection,
    event_queue: Option<EventQueue<WaylandState>>,
    state: WaylandState,
}

impl WaylandBackend {
    pub fn connect() -> Result<Self, WaylandError> {
        let conn = Connection::connect_to_env()
            .map_err(|err| WaylandError::Connection(err.to_string()))?;
        let (globals, event_queue) = registry_queue_init::<WaylandState>(&conn)
            .map_err(|err| WaylandError::Globals(err.to_string()))?;
        let qh = event_queue.handle();

        let compositor_state = CompositorState::bind(&globals, &qh)
            .map_err(|err| WaylandError::Globals(format!("wl_compositor: {err}")))?;
        let layer_shell = LayerShell::bind(&globals, &qh)
            .map_err(|err| WaylandError::Globals(format!("zwlr_layer_shell_v1: {err}")))?;
        let shm = Shm::bind(&globals, &qh)
            .map_err(|err| WaylandError::Globals(format!("wl_shm: {err}")))?;
        let seat_state = SeatState::new(&globals, &qh);
        let output_state = OutputState::new(&globals, &qh);
        let registry_state = RegistryState::new(&globals);

        let blur = BlurState::new(&globals, &qh);
        let state = WaylandState {
            registry_state,
            output_state,
            compositor_state,
            layer_shell,
            shm,
            seat_state,
            qh,
            blur,
            layer_surface: None,
            pool: None,
            shm_format: wl_shm::Format::Abgr8888,
            visible: false,
            configured: false,
            geometry: SurfaceGeometry {
                width: INVISIBLE_SIZE,
                height: INVISIBLE_SIZE,
            },
            placement: SurfacePlacement::default(),
            keyboard_mode: KeyboardMode::None,
            scale: ScaleTracker::default(),
            keyboard: None,
            modifiers: Modifiers::default(),
            pending_events: Vec::new(),
        };

        let mut backend = Self {
            conn,
            event_queue: Some(event_queue),
            state,
        };
        backend.roundtrip()?;
        backend.state.shm_format = select_shm_format(backend.state.shm.formats())
            .ok_or_else(|| WaylandError::Shm("no supported ARGB8888/ABGR8888 format".into()))?;
        Ok(backend)
    }

    pub fn roundtrip(&mut self) -> Result<(), WaylandError> {
        let Some(mut queue) = self.event_queue.take() else {
            return Ok(());
        };
        let res = queue
            .roundtrip(&mut self.state)
            .map_err(|err| WaylandError::Connection(err.to_string()));
        self.event_queue = Some(queue);
        res.map(|_| ())
    }

    #[must_use]
    pub fn connection(&self) -> Connection {
        self.conn.clone()
    }

    pub fn take_event_queue(&mut self) -> Option<EventQueue<WaylandState>> {
        self.event_queue.take()
    }

    pub fn drain_events(&mut self) -> Vec<InputEvent> {
        self.state.drain_events()
    }

    #[must_use]
    pub fn shm_format(&self) -> wl_shm::Format {
        self.state.shm_format
    }

    #[must_use]
    pub fn keyboard_mode(&self) -> KeyboardMode {
        self.state.keyboard_mode
    }
}

impl AsMut<WaylandState> for WaylandBackend {
    fn as_mut(&mut self) -> &mut WaylandState {
        &mut self.state
    }
}

impl DisplayBackend for WaylandBackend {
    fn backend_type(&self) -> BackendType {
        BackendType::WaylandLayerShell
    }

    fn show(&mut self, geometry: SurfaceGeometry) -> Result<(), BackendError> {
        self.state.geometry = SurfaceGeometry {
            width: geometry.width.max(1),
            height: geometry.height.max(1),
        };
        self.state.visible = true;
        let was_created = self.state.layer_surface.is_none();
        let _ = self.state.ensure_layer_surface()?;
        if !was_created && let Some(layer) = &self.state.layer_surface {
            let lp = map_placement(self.state.placement);
            layer.set_anchor(lp.anchor);
            layer.set_margin(lp.top, lp.right, lp.bottom, lp.left);
            layer.set_size(self.state.geometry.width, self.state.geometry.height);
            layer.set_keyboard_interactivity(map_keyboard_mode(self.state.keyboard_mode));
            layer.commit();
        }
        Ok(())
    }

    fn hide(&mut self) -> Result<(), BackendError> {
        self.state.visible = false;
        if self.state.keyboard_mode == KeyboardMode::Exclusive {
            self.state.show_invisible_standby()?;
        } else {
            self.state.clear_layer_surface();
        }
        Ok(())
    }

    fn is_visible(&self) -> bool {
        self.state.visible
    }

    fn draw_with_buffer<F>(&mut self, width: u32, height: u32, f: F) -> Result<(), BackendError>
    where
        F: FnOnce(&mut [u8], usize) -> Result<(), BackendError>,
    {
        self.state.render_buffer(width, height, f)
    }

    fn set_placement(&mut self, placement: SurfacePlacement) {
        self.state.placement = placement;
        if let Some(layer) = &self.state.layer_surface {
            let lp = map_placement(placement);
            layer.set_anchor(lp.anchor);
            layer.set_margin(lp.top, lp.right, lp.bottom, lp.left);
            layer.commit();
        }
    }

    fn set_blur_region(&mut self, region: Option<SurfaceBlurRegion>) {
        self.state.blur.apply(
            self.state.layer_surface.as_ref(),
            &self.state.compositor_state,
            &self.state.qh,
            region,
        );
    }

    fn set_keyboard_mode(&mut self, mode: KeyboardMode) -> Result<(), BackendError> {
        self.state.keyboard_mode = mode;
        if mode == KeyboardMode::None && !self.state.visible {
            self.state.clear_layer_surface();
        } else if let Some(layer) = &self.state.layer_surface {
            layer.set_keyboard_interactivity(map_keyboard_mode(mode));
            layer.commit();
        } else if mode == KeyboardMode::Exclusive && !self.state.visible {
            self.state.show_invisible_standby()?;
        }
        Ok(())
    }

    fn scale_factor(&self) -> f64 {
        self.state.scale.factor_f64()
    }
}
