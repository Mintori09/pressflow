use crate::backend::WaylandState;
use crate::error::WaylandError;
use calloop::{LoopHandle, RegistrationToken};
use calloop_wayland_source::WaylandSource;
use pressflow_core::{InputEvent, SurfaceGeometry};
use smithay_client_toolkit::reexports::client::protocol::wl_shm;
use smithay_client_toolkit::reexports::client::{Connection, EventQueue};

pub(crate) const INVISIBLE_SIZE: u32 = 1;
pub(crate) const BYTES_PER_PIXEL: usize = 4;

#[must_use]
pub fn select_shm_format(formats: &[wl_shm::Format]) -> Option<wl_shm::Format> {
    if formats.contains(&wl_shm::Format::Abgr8888) {
        Some(wl_shm::Format::Abgr8888)
    } else if formats.contains(&wl_shm::Format::Argb8888) {
        Some(wl_shm::Format::Argb8888)
    } else {
        None
    }
}

pub fn compute_buffer_layout(width: u32, height: u32) -> Result<(usize, usize), WaylandError> {
    let w = usize::try_from(width)
        .map_err(|_| WaylandError::Shm(format!("surface width overflows usize: {width}")))?;
    let h = usize::try_from(height)
        .map_err(|_| WaylandError::Shm(format!("surface height overflows usize: {height}")))?;
    let stride = w
        .checked_mul(BYTES_PER_PIXEL)
        .ok_or_else(|| WaylandError::Shm(format!("stride overflow for width {width}")))?;
    let size = stride
        .checked_mul(h)
        .ok_or_else(|| WaylandError::Shm(format!("buffer size overflow for {width}x{height}")))?;
    Ok((stride, size))
}

#[must_use]
pub fn resolve_configured_size(
    current: SurfaceGeometry,
    configured: (u32, u32),
) -> SurfaceGeometry {
    SurfaceGeometry {
        width: if configured.0 > 0 {
            configured.0
        } else {
            current.width.max(1)
        },
        height: if configured.1 > 0 {
            configured.1
        } else {
            current.height.max(1)
        },
    }
}

pub fn attach_to_calloop<D>(
    conn: Connection,
    event_queue: EventQueue<WaylandState>,
    loop_handle: &LoopHandle<'_, D>,
    mut on_event: impl FnMut(InputEvent, &mut D) + 'static,
) -> Result<RegistrationToken, WaylandError>
where
    D: AsMut<WaylandState> + 'static,
{
    let source = WaylandSource::new(conn, event_queue);
    loop_handle
        .insert_source(source, move |_, queue, data| {
            let result = queue.dispatch_pending(data.as_mut());
            let events = data.as_mut().drain_events();
            for event in events {
                on_event(event, data);
            }
            result
        })
        .map_err(|err| WaylandError::Connection(format!("calloop insert failed: {err}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefers_abgr8888_and_falls_back_to_argb8888() {
        assert_eq!(
            select_shm_format(&[wl_shm::Format::Argb8888, wl_shm::Format::Abgr8888]),
            Some(wl_shm::Format::Abgr8888)
        );
        assert_eq!(
            select_shm_format(&[wl_shm::Format::Argb8888]),
            Some(wl_shm::Format::Argb8888)
        );
        assert_eq!(select_shm_format(&[wl_shm::Format::Xrgb8888]), None);
    }

    #[test]
    fn computes_buffer_layout_and_detects_overflow() {
        assert_eq!(compute_buffer_layout(100, 50).unwrap(), (400, 20_000));
        assert_eq!(
            compute_buffer_layout(INVISIBLE_SIZE, INVISIBLE_SIZE).unwrap(),
            (4, 4)
        );
        assert!(compute_buffer_layout(u32::MAX, u32::MAX).is_err());
    }

    #[test]
    fn resolves_configured_size_with_zero_fallback() {
        let current = SurfaceGeometry {
            width: 320,
            height: 240,
        };
        assert_eq!(resolve_configured_size(current, (0, 0)), current);
        assert_eq!(
            resolve_configured_size(current, (640, 0)),
            SurfaceGeometry {
                width: 640,
                height: 240
            }
        );
        assert_eq!(
            resolve_configured_size(current, (800, 600)),
            SurfaceGeometry {
                width: 800,
                height: 600
            }
        );
    }
}
