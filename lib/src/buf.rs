use core::cell::Cell;
use core::fmt;
use core::mem::{MaybeUninit, size_of};
use core::slice;

use crate::error::{Error, ErrorKind};

const MTU: usize = 1500;

/// Implement a type that can be accessed directly out of a buffer.
///
/// # Safety
///
/// Implementers guarantee that:
/// * The type has an alignment of at most 2 bytes.
/// * The type has a defined layout, such as by being `repr(C)`.
/// * Any bit pattern is a valid value of the type.
/// * The type has no interior mutability.
pub unsafe trait Aligned {}

unsafe impl<const N: usize> Aligned for [u8; N] {}

/// A buffer sized to the maximum transmission unit (MTU), aligned to 2 bytes to
/// allow header operations to be performed directly on the buffer.
#[repr(C, align(16))]
pub struct Buffer<const N: usize = MTU> {
    /// Source buffer.
    buf: [MaybeUninit<u8>; N],
    /// Position being read.
    at: Cell<usize>,
    /// Length that has been initialized by a read.
    init: usize,
}

impl Buffer {
    /// Create a new MTU-sized buffer.
    pub fn new() -> Self {
        Self {
            buf: [MaybeUninit::uninit(); MTU],
            at: Cell::new(0),
            init: 0,
        }
    }
}

impl<const N: usize> Buffer<N> {
    /// Clear the buffer.
    pub fn clear(&mut self) {
        self.at.set(0);
        self.init = 0;
    }

    /// Advance the initialized length of the buffer by the given amount.
    ///
    /// # Safety
    ///
    /// The first `len` bytes of [`as_uninit_mut`](Self::as_uninit_mut) must
    /// have been initialized.
    #[inline]
    pub(crate) unsafe fn advance(&mut self, len: usize) {
        self.init = self.init.saturating_add(len).min(N);
    }

    /// Get remaining number of initialized bytes in the buffer.
    #[inline]
    pub fn as_bytes(&self) -> &[u8] {
        // SAFETY: Bytes up to `init` are initialized, and `at` never exceeds it.
        unsafe {
            slice::from_raw_parts(
                self.buf.as_ptr().cast::<u8>().wrapping_add(self.at.get()),
                self.init.saturating_sub(self.at.get()),
            )
        }
    }

    /// Get the uninitialized remainder of the buffer.
    #[inline]
    pub(crate) fn as_uninit_mut(&mut self) -> &mut [MaybeUninit<u8>] {
        self.buf.get_mut(self.init..).unwrap_or_default()
    }

    /// Read a value of type T from the start of the buffer.
    #[inline]
    pub fn read<T>(&self) -> Result<&T, Error>
    where
        T: Aligned,
    {
        const {
            assert!(align_of::<T>() <= 2, "Header must be aligned to 2 bytes");
            assert!(
                size_of::<T>().is_multiple_of(2),
                "Header size must be a multiple of 2 bytes"
            );
        }

        let size = size_of::<T>();
        let end = self.at.get().wrapping_add(size);

        if self.init < end {
            return Err(Error::new(ErrorKind::BufferTooSmall {
                actual: self.init,
                needed: end,
            }));
        }

        let ptr = self.buf.as_ptr().wrapping_add(self.at.get()).cast::<T>();
        self.at.set(end);
        // SAFETY: The bytes are initialized as checked above. The buffer is
        // aligned and only values with an even size are read, so the pointer is
        // aligned for `T`, for which `Aligned` allows any bit pattern.
        unsafe { Ok(&*ptr) }
    }

    /// Extend the buffer by copying data from the given slice.
    pub fn extend_from_slice(&mut self, data: &[u8]) {
        let len = data.len().min(self.buf.len().saturating_sub(self.init));

        // SAFETY: `len` is limited to what is left of the buffer, which `data`
        // cannot overlap as the buffer is mutably borrowed.
        unsafe {
            self.buf
                .as_mut_ptr()
                .cast::<u8>()
                .wrapping_add(self.init)
                .copy_from_nonoverlapping(data.as_ptr(), len);
        }

        self.init += len;
    }
}

impl<const N: usize> fmt::Debug for Buffer<N> {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.as_bytes().fmt(f)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fill<const N: usize>(buf: &mut Buffer<N>, data: &[u8]) {
        for (to, &from) in buf.as_uninit_mut().iter_mut().zip(data) {
            to.write(from);
        }

        // SAFETY: The bytes were written above.
        unsafe { buf.advance(data.len()) };
    }

    fn small() -> Buffer<8> {
        Buffer {
            buf: [MaybeUninit::uninit(); 8],
            at: Cell::new(0),
            init: 0,
        }
    }

    #[test]
    fn new_buffer_has_no_bytes() {
        let mut buf = Buffer::new();
        assert_eq!(buf.as_bytes(), []);
        assert_eq!(buf.as_uninit_mut().len(), MTU);
        assert!(buf.read::<[u8; 2]>().is_err());
    }

    #[test]
    fn filled_bytes_are_read_in_order() {
        let mut buf = Buffer::new();
        fill(&mut buf, &[1, 2, 3, 4, 5, 6]);

        let first = buf.read::<[u8; 2]>().unwrap();
        let second = buf.read::<[u8; 2]>().unwrap();
        assert_eq!((first, second), (&[1, 2], &[3, 4]));
        assert_eq!(buf.as_bytes(), [5, 6]);
    }

    #[test]
    fn uninit_starts_after_initialized_bytes() {
        let mut buf = small();
        fill(&mut buf, &[1, 2, 3, 4]);
        assert_eq!(buf.as_uninit_mut().len(), 4);

        fill(&mut buf, &[5, 6]);
        assert_eq!(buf.as_bytes(), [1, 2, 3, 4, 5, 6]);
    }

    #[test]
    fn uninit_does_not_depend_on_what_was_read() {
        let mut buf = small();
        fill(&mut buf, &[1, 2, 3, 4]);
        buf.read::<[u8; 4]>().unwrap();
        assert_eq!(buf.as_bytes(), []);
        assert_eq!(buf.as_uninit_mut().len(), 4);

        fill(&mut buf, &[5, 6, 7, 8]);
        assert_eq!(buf.as_bytes(), [5, 6, 7, 8]);
        assert!(buf.as_uninit_mut().is_empty());
    }

    #[test]
    fn read_too_much_leaves_the_position() {
        let mut buf = small();
        buf.extend_from_slice(&[1, 2]);
        assert!(buf.read::<[u8; 4]>().is_err());
        assert_eq!(buf.read::<[u8; 2]>().unwrap(), &[1, 2]);
    }

    #[test]
    fn extend_stops_at_the_end() {
        let mut buf = small();
        buf.extend_from_slice(&[1, 2, 3, 4, 5, 6]);
        buf.extend_from_slice(&[7, 8, 9]);
        assert_eq!(buf.as_bytes(), [1, 2, 3, 4, 5, 6, 7, 8]);

        buf.extend_from_slice(&[10]);
        assert_eq!(buf.as_bytes().len(), 8);
    }

    #[test]
    fn clear_starts_over() {
        let mut buf = small();
        buf.extend_from_slice(&[1, 2, 3, 4]);
        buf.read::<[u8; 2]>().unwrap();
        buf.clear();
        assert_eq!(buf.as_bytes(), []);
        assert_eq!(buf.as_uninit_mut().len(), 8);
    }

    #[test]
    fn headers_are_read_where_they_were_written() {
        let mut header = crate::icmp::v4::Header::ZEROED;
        header.set_sequence(0x1234);

        let mut buf = Buffer::new();
        buf.extend_from_slice(&[0, 0]);
        buf.extend_from_slice(header.as_bytes());

        buf.read::<[u8; 2]>().unwrap();
        let read = buf.read::<crate::icmp::v4::Header>().unwrap();
        assert_eq!(read.sequence(), 0x1234);
    }
}
