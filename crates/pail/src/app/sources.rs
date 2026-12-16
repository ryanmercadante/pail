//! A selection always belongs to one source. Only local names can reach sbx actions.
//! Cloud names are display text and need not be unique, even within one account.
use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Selection {
    Local(String),
    Remote(String),
    Cloud(String),
}

impl Selection {
    pub fn source(&self) -> Source {
        match self {
            Self::Local(_) => Source::Mac,
            Self::Remote(_) => Source::Remote,
            Self::Cloud(_) => Source::Cloud,
        }
    }

    pub fn key(&self) -> String {
        match self {
            Self::Local(name) => name.clone(),
            Self::Remote(id) => format!("ssh:{id}"),
            Self::Cloud(id) => format!("cloud:{id}"),
        }
    }
}

#[derive(Default)]
pub(super) struct Filters {
    pub source: Option<Source>,
    pub status: Option<&'static str>,
    pub menu: Option<FilterMenu>,
}

#[derive(PartialEq, Eq)]
pub(super) enum FilterMenu {
    Source,
    Status,
}

impl State {
    pub(super) fn lose_selection(&mut self) {
        self.selected = None;
        self.selection_lost = true;
    }

    pub(super) fn combined(&self) -> bool {
        self.cloud.enabled || self.remote.config.is_some()
    }

    pub(super) fn sources(&self) -> impl Iterator<Item = Source> {
        [
            Some(Source::Mac),
            self.remote.config.as_ref().map(|_| Source::Remote),
            self.cloud.enabled.then_some(Source::Cloud),
        ]
        .into_iter()
        .flatten()
    }

    pub(super) fn source_label(&self, source: Source) -> &str {
        if source == Source::Remote
            && let Some(host) = &self.remote.config
        {
            return &host.name;
        }
        source.label()
    }

    pub(super) fn selected_remote(&self) -> Option<&Sandbox> {
        let Selection::Remote(id) = self.selected.as_ref()? else {
            return None;
        };
        self.remote
            .snapshot
            .sandboxes
            .iter()
            .find(|sb| sb.id == *id)
    }

    pub(super) fn local_name(&self) -> Option<&str> {
        match &self.selected {
            Some(Selection::Local(name)) => Some(name),
            _ => None,
        }
    }

    pub(super) fn selected_cloud(&self) -> Option<&Sandbox> {
        let Selection::Cloud(id) = self.selected.as_ref()? else {
            return None;
        };
        self.cloud.snapshot.sandboxes.iter().find(|sb| sb.id == *id)
    }

    pub(super) fn filtered(&self) -> bool {
        self.filters.status.is_some() || !self.search.text.trim().is_empty()
    }

    pub(super) fn live_count(&self, source: Source) -> Option<usize> {
        if self.stale(source) {
            return None;
        }
        match source {
            Source::Mac => match &self.inventory {
                Inventory::Loaded(rows) => Some(rows.len()),
                _ => None,
            },
            Source::Remote => self
                .remote
                .snapshot
                .last_success
                .map(|_| self.remote.snapshot.sandboxes.len()),
            Source::Cloud => self
                .cloud
                .snapshot
                .last_success
                .map(|_| self.cloud.snapshot.sandboxes.len()),
        }
    }

    pub(super) fn stale(&self, source: Source) -> bool {
        match source {
            Source::Remote => self.remote.snapshot.error.is_some(),
            Source::Cloud => self.cloud.snapshot.error.is_some(),
            Source::Mac => self.combined() && self.refresh_failed.is_some(),
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct Entry<'a> {
    pub source: Source,
    pub sb: &'a Sandbox,
}

impl Entry<'_> {
    pub fn selection(self) -> Selection {
        match self.source {
            Source::Mac => Selection::Local(self.sb.name.clone()),
            Source::Remote => Selection::Remote(self.sb.id.clone()),
            Source::Cloud => Selection::Cloud(self.sb.id.clone()),
        }
    }

    pub fn matches(self, selection: &Selection) -> bool {
        match selection {
            Selection::Local(name) => self.source == Source::Mac && *name == self.sb.name,
            Selection::Remote(id) => self.source == Source::Remote && *id == self.sb.id,
            Selection::Cloud(id) => self.source == Source::Cloud && *id == self.sb.id,
        }
    }
}

pub(super) fn visible(s: &State) -> impl Iterator<Item = Entry<'_>> {
    let query = s.search.text.trim().to_lowercase();
    s.sources()
        .filter(|&source| s.filters.source.is_none_or(|f| f == source))
        .flat_map(|source| {
            let list = match source {
                Source::Mac => rows(s),
                Source::Remote => &s.remote.snapshot.sandboxes,
                Source::Cloud => &s.cloud.snapshot.sandboxes,
            };
            list.iter().map(move |sb| Entry { source, sb })
        })
        .filter(move |&Entry { source, sb }| {
            if let Some(status) = s.filters.status
                && (s.stale(source) || !sb.status.eq_ignore_ascii_case(status))
            {
                return false;
            }
            let contains = |v: &str| v.to_lowercase().contains(&query);
            query.is_empty()
                || contains(&sb.name)
                || sb.workspaces.iter().any(|p| contains(p))
                || contains(&sb.agent)
                || Agent::from_id(&sb.agent).is_some_and(|a| contains(a.label()))
                || (source == Source::Remote
                    && s.remote.config.as_ref().is_some_and(|h| contains(&h.alias)))
                || (s.combined() && (contains(s.source_label(source)) || contains(&sb.id)))
        })
}

/// Retain by source and identity. Only the first listing or a filtered list
/// picks a replacement automatically. A disappearing cloud row must not
/// silently arm local actions on a sandbox with the same name.
pub(super) fn reconcile(s: &mut State, first: bool) -> bool {
    if s.selection_lost {
        return false;
    }
    if s.selected
        .as_ref()
        .is_some_and(|key| visible(s).any(|e| e.matches(key)))
    {
        return true;
    }
    let previous = s.selected.take();
    if first || (s.filtered() && (!s.combined() || previous.is_some())) {
        let next = visible(s)
            .find(|e| previous.as_ref().is_none_or(|p| p.source() == e.source))
            .map(Entry::selection);
        s.selected = next;
    }
    false
}

// Only reconcile the source that answered. An external refresh must never
// transfer a selection to a local row or steal it from a different host.
pub(super) fn reconcile_source(s: &mut State, source: Source) {
    if let Some(key) = &s.selected {
        if key.source() == source && !visible(s).any(|entry| entry.matches(key)) {
            s.lose_selection();
        }
        return;
    }
    // Wait for local inventory on startup. Once a selection has been lost,
    // the next background reply must not decide what the user is viewing.
    if s.selection_lost
        || (matches!(s.inventory, Inventory::Loading)
            && matches!(s.cli, Cli::Ready { .. } | Cli::Checking)
            && s.filters.source.is_none())
    {
        return;
    }
    let next = visible(s)
        .find(|e| e.source == source)
        .map(Entry::selection);
    s.selected = next;
}
