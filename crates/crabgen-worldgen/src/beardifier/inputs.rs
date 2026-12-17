//! Horizontal clipping shared by normal Overworld structure providers.

use super::{Adjustment, Beardifier, Bounds, InvalidBox, Rigid};

/// Chunk coordinates beyond the normal Overworld.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("structure density target outside the Overworld: {0:?}")]
pub struct InvalidChunk(pub [i32; 2]);

/// Collect one chunk's density inputs in the order supplied by its provider.
/// Visit only starts with terrain adaptation enabled. Visit each linked start
/// and each of its children in stock order, preserving repeated junctions.
///
/// ```
/// use crabgen_worldgen::beardifier::{Adjustment, Inputs};
///
/// let mut inputs = Inputs::new([0, -1])?;
/// if let Some(mut piece) = inputs.piece([-12, 16, -8], [1, 20, 0])? {
///     piece.rigid(Adjustment::BeardThin, 1);
///     piece.junction([1, 17, -8]);
/// }
/// assert_eq!(inputs.pieces().len(), 1);
/// assert!(!inputs.finish().is_empty());
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Debug)]
pub struct Inputs {
    min: [i32; 2],
    max: [i32; 2],
    pieces: Vec<Rigid>,
    junctions: Vec<[i32; 3]>,
}

impl Inputs {
    /// Prepare the inclusive 12-block margin around an absolute X/Z chunk.
    ///
    /// # Errors
    ///
    /// Rejects coordinates outside the horizontal world envelope.
    pub fn new(chunk: [i32; 2]) -> Result<Self, InvalidChunk> {
        if chunk
            .into_iter()
            .any(|v| !(-1_875_000..1_875_000).contains(&v))
        {
            return Err(InvalidChunk(chunk));
        }
        Ok(Self {
            min: chunk.map(|v| v * 16 - 12),
            max: chunk.map(|v| v * 16 + 15 + 12),
            pieces: Vec::new(),
            junctions: Vec::new(),
        })
    }

    /// Select a piece by inclusive X/Y/Z block bounds. A distant piece
    /// contributes neither its box nor any of its junctions.
    ///
    /// # Errors
    ///
    /// Rejects inverted bounds, including an inverted vertical axis.
    pub fn piece(
        &mut self,
        min: [i32; 3],
        max: [i32; 3],
    ) -> Result<Option<SelectedPiece<'_>>, InvalidBox> {
        let bounds = Bounds::new(min, max)?;
        if max[0] < self.min[0]
            || min[0] > self.max[0]
            || max[2] < self.min[1]
            || min[2] > self.max[1]
        {
            return Ok(None);
        }
        Ok(Some(SelectedPiece {
            inputs: self,
            bounds,
        }))
    }

    /// Rigid contributions in accumulation order.
    #[must_use]
    pub fn pieces(&self) -> &[Rigid] {
        &self.pieces
    }

    /// Junction sources in accumulation order, including duplicates.
    #[must_use]
    pub fn junctions(&self) -> &[[i32; 3]] {
        &self.junctions
    }

    /// Consume the selected contributions to build the reusable sampler.
    #[must_use]
    pub fn finish(self) -> Beardifier {
        Beardifier::new(self.pieces, self.junctions)
    }
}

/// A piece intersecting the horizontal margin of an [`Inputs`] collector.
#[derive(Debug)]
pub struct SelectedPiece<'a> {
    inputs: &'a mut Inputs,
    bounds: Bounds,
}

impl SelectedPiece<'_> {
    /// Append the box once for a rigid projection or ordinary structure
    /// piece. The signed ground offset is relative to its minimum block Y.
    /// Terrain-matching pieces supply only junctions.
    pub fn rigid(&mut self, adjustment: Adjustment, ground_delta: i32) {
        self.inputs
            .pieces
            .push(Rigid::from_bounds(self.bounds, adjustment, ground_delta));
    }

    /// Append a junction's absolute X, ground Y and Z when strictly inside
    /// the margin. Vanilla uses strict edges here and inclusive piece edges.
    pub fn junction(&mut self, source: [i32; 3]) {
        let [x, _, z] = source;
        if x > self.inputs.min[0]
            && x < self.inputs.max[0]
            && z > self.inputs.min[1]
            && z < self.inputs.max[1]
        {
            self.inputs.junctions.push(source);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_world_bounds_before_scaling_and_inverted_boxes_before_clipping() {
        for x in [-1_875_000, 1_874_999] {
            Inputs::new([x, x]).unwrap();
        }
        for x in [i32::MIN, -1_875_001, 1_875_000, i32::MAX] {
            assert_eq!(Inputs::new([x, 0]).unwrap_err(), InvalidChunk([x, 0]));
        }
        let mut inputs = Inputs::new([2, 3]).unwrap();
        let (min, max) = ([0, 2, 0], [0, 1, 0]);
        assert_eq!(inputs.piece(min, max).unwrap_err(), InvalidBox { min, max });
    }

    #[test]
    fn both_edges_clip_before_collecting_ordered_boxes_and_junctions() {
        let mut inputs = Inputs::new([-1, 2]).unwrap();
        for point in [[-29, 0, 20], [12, 0, 20], [-28, 0, 19], [11, 0, 60]] {
            assert!(inputs.piece(point, point).unwrap().is_none());
        }
        let mut piece = inputs
            .piece([-28, 100, 20], [-28, 102, 20])
            .unwrap()
            .unwrap();
        piece.rigid(Adjustment::BeardThin, -1);
        for point in [
            [-28, 1, 21],
            [11, 2, 21],
            [-27, 3, 20],
            [10, 4, 59],
            [10, 5, 58],
        ] {
            piece.junction(point);
        }
        let mut matching = inputs.piece([11, -63, 59], [11, -63, 59]).unwrap().unwrap();
        matching.junction([-27, 6, 21]);
        matching.junction([10, 5, 58]);
        assert_eq!(inputs.pieces().len(), 1);
        assert_eq!(inputs.junctions(), [[10, 5, 58], [-27, 6, 21], [10, 5, 58]]);
    }
}
