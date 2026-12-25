//! Single source of truth for built-in request and selection defaults.

use super::Shift;

/// Built-in default reference assembly.
pub(crate) const ASSEMBLY: &str = "GRCh38";
/// Built-in default annotation fields.
pub(crate) const FIELDS: &[&str] = &["names", "clinvar"];
/// Built-in default reference checking flag for validation.
pub(crate) const CHECK_REF: bool = true;
/// Built-in default normalization shift direction.
pub(crate) const SHIFT: Shift = Shift::ThreePrime;
/// Built-in default normalization flag for coordinate mapping.
pub(crate) const NORMALIZE: bool = true;
/// Built-in default amino acid naming flag for protein projection.
pub(crate) const THREE_LETTER: bool = true;
/// Built-in default parentheses flag for protein projection.
pub(crate) const PREDICTED: bool = true;
