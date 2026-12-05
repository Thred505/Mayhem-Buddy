//! Sizes of captured pixel buffers.

/// The bytes of a `w` by `h` BGRA bitmap, or `None` for a size that is empty or doesn't fit.
pub fn buffer_len(w: i32, h: i32) -> Option<usize> {
    let (w, h) = (usize::try_from(w).ok()?, usize::try_from(h).ok()?);
    if w == 0 || h == 0 {
        return None;
    }
    w.checked_mul(h)?.checked_mul(4)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_buffer_size_is_checked() {
        assert_eq!(buffer_len(1920, 1080), Some(1920 * 1080 * 4));
        assert_eq!(buffer_len(0, 10), None);
        assert_eq!(buffer_len(-1, 10), None);
        assert_eq!(buffer_len(10, -1), None);
        assert_eq!(buffer_len(i32::MAX, 0), None);
        if usize::BITS == 32 {
            assert_eq!(buffer_len(i32::MAX, i32::MAX), None);
        }
    }
}
