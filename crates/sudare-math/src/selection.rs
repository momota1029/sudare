use crate::{BoxNode, Rect, SourceRange};
use sudare_core::SourceEdit;

/// A path belongs to one immutable box tree. Discard it whenever source changes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Selection {
    path: Vec<usize>,
}
impl Selection {
    pub fn hit(root: &BoxNode, x: f64, y: f64) -> Option<Self> {
        Some(Self {
            path: root.hit_test(x, y)?,
        })
    }
    pub fn from_path(root: &BoxNode, path: Vec<usize>) -> Option<Self> {
        root.at_path(&path)?;
        Some(Self { path })
    }
    pub fn path(&self) -> &[usize] {
        &self.path
    }
    pub fn range(&self, root: &BoxNode) -> Option<SourceRange> {
        Some(root.at_path(&self.path)?.span)
    }
    /// Grow to the nearest ancestor with a distinct range; braces are a real step.
    pub fn grow(&mut self, root: &BoxNode) -> bool {
        let old = self.range(root);
        while !self.path.is_empty() {
            self.path.pop();
            if self.range(root) != old {
                return true;
            }
        }
        false
    }
    /// One enclosing rectangle for a structural box (numerator, script, etc.).
    pub fn rectangles(&self, root: &BoxNode) -> Vec<Rect> {
        root.at_path(&self.path)
            .filter(|b| b.rect.width > 0. && b.rect.height > 0.)
            .map(|b| vec![b.rect])
            .unwrap_or_default()
    }
    /// Same pre-edit half-open UTF-8 semantics as sudare-core edit events.
    pub fn replacement(&self, root: &BoxNode, text: String) -> Option<SourceEdit> {
        Some(SourceEdit {
            range: self.range(root)?,
            replacement: text,
        })
    }
}
