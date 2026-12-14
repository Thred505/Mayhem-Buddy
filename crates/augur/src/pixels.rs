//! Sizes of captured pixel buffers.

use augur_core::geometry::Rect;

/// The bytes of a BGRA bitmap of `r`'s size, or `None` for a rect without pixels or one whose
/// bitmap wouldn't fit in memory.
pub fn buffer_len(r: Rect) -> Option<usize> {
    let (w, h) = r.pixel_size()?;
    usize::try_from(w).ok()?.checked_mul(usize::try_from(h).ok()?)?.checked_mul(4)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_buffer_size_is_checked() {
        let len = |w, h| buffer_len(Rect { x: 0, y: 0, w, h });
        assert_eq!(len(1920, 1080), Some(1920 * 1080 * 4));
        assert_eq!(len(0, 10), None);
        assert_eq!(len(-1, 10), None);
        assert_eq!(len(10, -1), None);
        assert_eq!(len(i32::MAX, 0), None);
        if usize::BITS == 32 {
            assert_eq!(len(i32::MAX, i32::MAX), None);
        }
    }
}
