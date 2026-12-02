//! Experimental TeX-style layout with lossless source ownership.
//! Coordinates are em units, y down, relative to the root baseline.
//! Ranges always address the original, unexpanded, pre-edit UTF-8 source.
mod layout;
mod parser;
mod selection;
pub use layout::{BoxNode, Primitive, Rect, layout};
pub use parser::{Accent, Class, Error, Kind, MatrixKind, Node, Variant, parse, parse_range};
pub use parser::{document_node, parse_document_node};
pub use selection::Selection;
pub use sudare_core::SourceRange;
