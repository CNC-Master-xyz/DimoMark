//! Where the rows of a sheet go when its characteristic rows are repeated.
//!
//! A block is a run of rows that is written once per characteristic. The rows below it move
//! down, as after inserting rows. With no characteristic the block stays once, with its
//! characteristic placeholders empty.

/// One repeated group of rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Block {
    /// First row of the group in the template, from 1.
    pub start: u32,
    /// Rows in the group.
    pub height: u32,
    /// How often the group is written, at least 1.
    pub copies: u32,
    /// First row of the first copy in the result.
    pub new_start: u32,
}

impl Block {
    const fn end(&self) -> u32 {
        self.start + self.height - 1
    }
}

/// The row map of one sheet. Blocks are in row order and do not overlap.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct RowMap {
    blocks: Vec<Block>,
}

impl RowMap {
    /// The map of `blocks` given as (first row, height, copies), in row order.
    pub(super) fn new(blocks: &[(u32, u32, u32)]) -> Self {
        let mut shift = 0u32;
        let blocks = blocks
            .iter()
            .map(|&(start, height, copies)| {
                let copies = copies.max(1);
                let block = Block {
                    start,
                    height,
                    copies,
                    new_start: start.saturating_add(shift),
                };
                shift = shift.saturating_add((copies - 1).saturating_mul(height));
                block
            })
            .collect();
        Self { blocks }
    }

    /// The blocks.
    pub(super) fn blocks(&self) -> &[Block] {
        &self.blocks
    }

    /// True if no row moves.
    pub(super) fn is_identity(&self) -> bool {
        self.blocks.iter().all(|b| b.copies == 1)
    }

    /// Rows added by the copies.
    pub(super) fn added_rows(&self) -> u64 {
        self.blocks
            .iter()
            .map(|b| u64::from(b.copies - 1) * u64::from(b.height))
            .sum()
    }

    /// The index of the block that holds `row`.
    pub(super) fn block_at(&self, row: u32) -> Option<usize> {
        self.blocks
            .iter()
            .position(|b| (b.start..=b.end()).contains(&row))
    }

    /// Rows added by the blocks that end before `row`.
    fn shift_before(&self, row: u32) -> u32 {
        self.blocks
            .iter()
            .filter(|b| b.end() < row)
            .fold(0u32, |n, b| n.saturating_add((b.copies - 1) * b.height))
    }

    /// The row of the first copy for a row of a block, else the moved row.
    pub(super) fn start(&self, row: u32) -> u32 {
        match self.block_at(row) {
            Some(i) => self.blocks[i].new_start + (row - self.blocks[i].start),
            None => row.saturating_add(self.shift_before(row)),
        }
    }

    /// The row of the last copy for a row of a block, else the moved row.
    pub(super) fn end(&self, row: u32) -> u32 {
        match self.block_at(row) {
            Some(i) => self.follow(i, self.blocks[i].copies - 1, row),
            None => row.saturating_add(self.shift_before(row)),
        }
    }

    /// The row in copy `copy` (from 0) of block `block` for a row of that block.
    pub(super) fn follow(&self, block: usize, copy: u32, row: u32) -> u32 {
        let b = &self.blocks[block];
        b.new_start + copy * b.height + (row - b.start)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_move_below_a_block() {
        // Rows 7 and 8 repeated three times: rows 9 and below move down by four.
        let map = RowMap::new(&[(7, 2, 3)]);
        let cases = [
            (1, 1, 1),
            (6, 6, 6),
            (7, 7, 11),
            (8, 8, 12),
            (9, 13, 13),
            (100, 104, 104),
        ];
        for (row, start, end) in cases {
            assert_eq!((map.start(row), map.end(row)), (start, end), "row {row}");
        }
        assert_eq!(map.follow(0, 1, 8), 10);
        assert_eq!(map.added_rows(), 4);
        assert!(!map.is_identity());
    }

    #[test]
    fn two_blocks_add_up_and_an_empty_one_stays() {
        let map = RowMap::new(&[(5, 1, 4), (10, 1, 0)]);
        assert_eq!(map.blocks()[1].copies, 1);
        assert_eq!(map.blocks()[1].new_start, 13);
        assert_eq!(map.start(9), 12);
        assert_eq!(map.start(11), 14);
        assert_eq!(map.block_at(10), Some(1));
        assert_eq!(map.block_at(4), None);
        assert!(RowMap::new(&[(5, 1, 1)]).is_identity());
        assert!(RowMap::default().is_identity());
    }
}
