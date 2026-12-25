pub use pressflow_core::backend::swizzle_rgba_to_bgra;

pub fn clear_transparent(buf: &mut [u8]) {
    buf.fill(0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn swizzles_rgba_to_bgra_in_place() {
        let mut buf = [0x11, 0x22, 0x33, 0xFF, 0xAA, 0xBB, 0xCC, 0x80];
        swizzle_rgba_to_bgra(&mut buf);
        assert_eq!(buf, [0x33, 0x22, 0x11, 0xFF, 0xCC, 0xBB, 0xAA, 0x80]);
    }

    #[test]
    fn clears_buffer_to_zero() {
        let mut buf = [0xFF; 8];
        clear_transparent(&mut buf);
        assert_eq!(buf, [0; 8]);
    }
}
