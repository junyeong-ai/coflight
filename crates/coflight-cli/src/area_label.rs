//! The workspace label that shows a roadmap item's area on the board: the label named as the area,
//! on the item's issue and on the unfinished sub-issues under it. Coflight creates an area's label
//! when the workspace has none and never deletes, renames or recolours a label: people may use it,
//! and Multica keeps a name for one label of the workspace, comparing names without regard to case.

use coflight_multica::{Issue, LabelId, Multica, MulticaError, Named};

/// The colour of a label Coflight creates for an area: one for every area, a muted slate, so that
/// what an area's label says is its name.
pub(crate) const COLOR: &str = "#64748b";

/// The workspace's labels, listed when first needed and kept with those created since.
pub(crate) struct AreaLabels<'a> {
    multica: &'a Multica,
    listed: Option<Vec<Named<LabelId>>>,
}

impl<'a> AreaLabels<'a> {
    pub(crate) fn new(multica: &'a Multica) -> Self {
        Self {
            multica,
            listed: None,
        }
    }

    /// The label of `area`: the workspace's label of that name, as Multica compares names,
    /// created in [`COLOR`] when the workspace has none. When the create is refused, the labels are
    /// listed again, so a label another created first with the name is the one; the refusal is what
    /// fails when no such label is found, or the labels cannot be listed again.
    pub(crate) fn of(&mut self, area: &str) -> Result<LabelId, MulticaError> {
        let listed = match &mut self.listed {
            Some(listed) => listed,
            None => self.listed.insert(self.multica.labels()?),
        };
        if let Some(label) = named(listed, area) {
            return Ok(label.id.clone());
        }
        match self.multica.create_label(area, COLOR) {
            Ok(created) => {
                let id = created.id.clone();
                listed.push(created);
                Ok(id)
            }
            Err(refused) => {
                let Ok(relisted) = self.multica.labels() else {
                    return Err(refused);
                };
                let listed = self.listed.insert(relisted);
                named(listed, area)
                    .map(|label| label.id.clone())
                    .ok_or(refused)
            }
        }
    }
}

/// The label of `area` that `issue` carries, if it carries it.
pub(crate) fn on<'i>(issue: &'i Issue, area: &str) -> Option<&'i Named<LabelId>> {
    named(&issue.labels, area)
}

/// The label among `labels` named `area`, as Multica compares names.
fn named<'l>(labels: &'l [Named<LabelId>], area: &str) -> Option<&'l Named<LabelId>> {
    labels.iter().find(|label| same(&label.name, area))
}

/// Whether two names are one label's, as Multica compares them: it keeps one label for names that
/// differ only in case, so an area renamed only in case keeps its label. Checked on Multica for
/// ASCII letters; other letters are compared in Unicode lower case, which may differ from Multica's
/// comparison for a few, such as the dotted capital I.
pub(crate) fn same(name: &str, other: &str) -> bool {
    name.to_lowercase() == other.to_lowercase()
}
