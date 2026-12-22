//! Fixed-capacity (at most [`MAX_INLINE_BLOCKS`]) stack-allocated block list for video FEC frames.
//! Moonlight GF(2^8) frames use 1..=4 FEC blocks and GF(2^16) frames use 1..=16 FEC blocks,
//! so keeping them inline avoids per-frame heap allocations on the hot path.
use std::ops::{Deref, DerefMut};

/// Maximum FEC blocks stored inline on the stack (4 for GF(2^8), 16 for GF(2^16)).
pub const MAX_INLINE_BLOCKS: usize = crate::fec_gf16::MAX_BLOCKS;

/// Up to [`MAX_INLINE_BLOCKS`] FEC blocks stored inline on the stack.
#[derive(Clone, Debug)]
pub struct InlineBlocks<T> {
    items: [T; MAX_INLINE_BLOCKS],
    len: u8,
}

impl<T: Copy> Copy for InlineBlocks<T> {}

impl<T: Default> Default for InlineBlocks<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T: Default> InlineBlocks<T> {
    pub fn new() -> Self {
        Self {
            items: std::array::from_fn(|_| T::default()),
            len: 0,
        }
    }

    pub fn one(item: T) -> Self {
        let mut out = Self::new();
        out.push(item);
        out
    }

    /// `len` default-initialized elements (at most [`MAX_INLINE_BLOCKS`]).
    pub fn zeros(len: usize) -> Self {
        assert!(
            len <= MAX_INLINE_BLOCKS,
            "FEC frames support at most {MAX_INLINE_BLOCKS} blocks"
        );
        let mut out = Self::new();
        out.len = len as u8;
        out
    }

    /// Removes and returns the elements from `at..`, leaving `0..at` in `self`.
    pub fn split_off(&mut self, at: usize) -> Self {
        let len = self.len as usize;
        assert!(at <= len, "split_off index out of bounds");
        let mut tail = Self::new();
        for i in at..len {
            tail.push(std::mem::take(&mut self.items[i]));
        }
        self.len = at as u8;
        tail
    }
}

impl<T> InlineBlocks<T> {
    pub fn push(&mut self, item: T) {
        let len = self.len as usize;
        assert!(
            len < MAX_INLINE_BLOCKS,
            "FEC frames support at most {MAX_INLINE_BLOCKS} blocks"
        );
        self.items[len] = item;
        self.len = (len + 1) as u8;
    }

    pub fn as_slice(&self) -> &[T] {
        &self.items[..self.len as usize]
    }

    pub fn as_mut_slice(&mut self) -> &mut [T] {
        &mut self.items[..self.len as usize]
    }
}

impl<T> Deref for InlineBlocks<T> {
    type Target = [T];
    fn deref(&self) -> &[T] {
        self.as_slice()
    }
}

impl<T> DerefMut for InlineBlocks<T> {
    fn deref_mut(&mut self) -> &mut [T] {
        self.as_mut_slice()
    }
}

impl<T: PartialEq> PartialEq for InlineBlocks<T> {
    fn eq(&self, other: &Self) -> bool {
        self.as_slice() == other.as_slice()
    }
}

impl<T: Eq> Eq for InlineBlocks<T> {}

impl<T: PartialEq> PartialEq<Vec<T>> for InlineBlocks<T> {
    fn eq(&self, other: &Vec<T>) -> bool {
        self.as_slice() == other.as_slice()
    }
}

impl<T: PartialEq> PartialEq<InlineBlocks<T>> for Vec<T> {
    fn eq(&self, other: &InlineBlocks<T>) -> bool {
        self.as_slice() == other.as_slice()
    }
}

impl<T: PartialEq, const N: usize> PartialEq<[T; N]> for InlineBlocks<T> {
    fn eq(&self, other: &[T; N]) -> bool {
        self.as_slice() == other.as_slice()
    }
}

impl<T: PartialEq> PartialEq<&[T]> for InlineBlocks<T> {
    fn eq(&self, other: &&[T]) -> bool {
        self.as_slice() == *other
    }
}

impl<T: Default> FromIterator<T> for InlineBlocks<T> {
    fn from_iter<I: IntoIterator<Item = T>>(iter: I) -> Self {
        let mut out = Self::new();
        for item in iter {
            out.push(item);
        }
        out
    }
}

impl<T> IntoIterator for InlineBlocks<T> {
    type Item = T;
    type IntoIter = std::iter::Take<std::array::IntoIter<T, MAX_INLINE_BLOCKS>>;

    fn into_iter(self) -> Self::IntoIter {
        self.items.into_iter().take(self.len as usize)
    }
}

impl<'a, T> IntoIterator for &'a InlineBlocks<T> {
    type Item = &'a T;
    type IntoIter = std::slice::Iter<'a, T>;

    fn into_iter(self) -> Self::IntoIter {
        self.as_slice().iter()
    }
}

impl<'a, T> IntoIterator for &'a mut InlineBlocks<T> {
    type Item = &'a mut T;
    type IntoIter = std::slice::IterMut<'a, T>;

    fn into_iter(self) -> Self::IntoIter {
        self.as_mut_slice().iter_mut()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inline_blocks_holds_all_sixteen_gf16_blocks() {
        assert_eq!(MAX_INLINE_BLOCKS, 16);
        let mut blocks: InlineBlocks<(usize, usize)> =
            (0..MAX_INLINE_BLOCKS).map(|i| (512 + i, 103)).collect();
        assert_eq!(blocks.len(), MAX_INLINE_BLOCKS);
        assert_eq!(blocks[0], (512, 103));
        assert_eq!(blocks[15], (527, 103));

        let tail = blocks.split_off(5);
        assert_eq!(blocks.len(), 5);
        assert_eq!(tail.len(), 11);
        assert_eq!(tail[0], (517, 103));
        assert_eq!(tail[10], (527, 103));

        let zeros = InlineBlocks::<usize>::zeros(MAX_INLINE_BLOCKS);
        assert_eq!(zeros.len(), MAX_INLINE_BLOCKS);
        assert!(zeros.iter().all(|&v| v == 0));

        let collected: Vec<_> = tail.into_iter().collect();
        assert_eq!(collected.len(), 11);
    }

    #[test]
    #[should_panic(expected = "FEC frames support at most 16 blocks")]
    fn inline_blocks_panics_past_sixteen() {
        let mut blocks = InlineBlocks::<usize>::zeros(MAX_INLINE_BLOCKS);
        blocks.push(99);
    }
}
