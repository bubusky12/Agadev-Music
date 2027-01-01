//! Home preferences only. Catalog indices are resolved against each fresh feed.
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

// Room for a full feed and another feed's worth of temporarily absent titles.
const MAX_ACTIVE: usize = 200;
const MAX_SHELVES: usize = MAX_ACTIVE * 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub(crate) enum Section {
    Moods,
    ListenAgain,
    Artists,
    Online,
    Local,
    Favorites,
    Discoveries,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct Row {
    pub section: Section,
    pub visible: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct Shelf {
    pub title: String,
    pub visible: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "serde_json::Value")]
pub(crate) struct HomeLayout {
    pub rows: Vec<Row>,
    pub shelves: Vec<Shelf>,
    pub local_always: bool,
}

impl Default for HomeLayout {
    fn default() -> Self {
        use Section::*;
        let rows = [
            Moods,
            ListenAgain,
            Artists,
            Online,
            Local,
            Favorites,
            Discoveries,
        ]
        .into_iter()
        .map(|section| Row {
            section,
            visible: !matches!(section, Favorites | Discoveries),
        })
        .collect();
        Self {
            rows,
            shelves: Vec::new(),
            local_always: false,
        }
    }
}

// Read each preference independently so an unknown section or malformed row
// cannot make the enclosing library unreadable.
impl From<serde_json::Value> for HomeLayout {
    fn from(saved: serde_json::Value) -> Self {
        let mut layout = Self::default();
        layout.local_always = saved["local_always"].as_bool().unwrap_or(false);
        if let Some(rows) = saved["rows"].as_array() {
            let mut missing = std::mem::take(&mut layout.rows);
            for row in rows {
                let Ok(section) = Section::deserialize(&row["section"]) else {
                    continue;
                };
                if let Some(index) = missing.iter().position(|r| r.section == section) {
                    let mut entry = missing.remove(index);
                    entry.visible = row["visible"].as_bool().unwrap_or(entry.visible);
                    layout.rows.push(entry);
                }
            }
            layout.rows.extend(missing);
        }
        if let Some(shelves) = saved["shelves"].as_array() {
            let mut seen = HashSet::new();
            for shelf in shelves {
                let Some(title) = shelf["title"].as_str() else {
                    continue;
                };
                if !title.trim().is_empty() && seen.insert(title) {
                    layout.shelves.push(Shelf {
                        title: title.to_owned(),
                        visible: shelf["visible"].as_bool().unwrap_or(true),
                    });
                    if layout.shelves.len() == MAX_SHELVES {
                        break;
                    }
                }
            }
        }
        layout
    }
}

impl HomeLayout {
    pub(crate) fn visible(&self, section: Section) -> bool {
        self.rows.iter().any(|r| r.section == section && r.visible)
    }

    pub(crate) fn merge_shelves(&mut self, titles: &[String]) {
        let mut active = HashSet::new();
        for title in titles {
            if title.trim().is_empty() || !active.insert(title.as_str()) {
                continue;
            }
            if !self.shelves.iter().any(|shelf| shelf.title == *title) {
                self.shelves.push(Shelf {
                    title: title.clone(),
                    visible: true,
                });
            }
            if active.len() == MAX_ACTIVE {
                break;
            }
        }

        // Evict absent, enabled titles first to preserve explicit opt-outs.
        let mut excess = self.shelves.len().saturating_sub(MAX_SHELVES);
        for visible in [true, false] {
            if excess == 0 {
                break;
            }
            self.shelves.retain(|shelf| {
                if excess > 0 && shelf.visible == visible && !active.contains(shelf.title.as_str())
                {
                    excess -= 1;
                    return false;
                }
                true
            });
        }
    }

    pub(crate) fn shelf_order(&self, titles: &[String]) -> Vec<usize> {
        if !self.visible(Section::Online) {
            return Vec::new();
        }
        let mut remaining = HashMap::new();
        for (i, title) in titles.iter().enumerate() {
            if !title.trim().is_empty() {
                remaining.entry(title.as_str()).or_insert(i);
            }
        }
        let mut order = Vec::with_capacity(remaining.len());
        for shelf in &self.shelves {
            if let Some(i) = remaining.remove(shelf.title.as_str()) {
                if shelf.visible {
                    order.push(i);
                }
            }
        }
        // New titles follow the feed's order, even before the editor is opened.
        order.extend(
            titles
                .iter()
                .filter_map(|title| remaining.remove(title.as_str())),
        );
        order
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use Section::*;

    #[test]
    fn defaults_preserve_the_original_home() {
        let layout = HomeLayout::default();
        assert_eq!(
            layout.rows.iter().map(|r| r.section).collect::<Vec<_>>(),
            [
                Moods,
                ListenAgain,
                Artists,
                Online,
                Local,
                Favorites,
                Discoveries
            ]
        );
        assert!(layout.rows[..5].iter().all(|r| r.visible));
        assert!(!layout.visible(Favorites) && !layout.visible(Discoveries));
        assert!(!layout.local_always && layout.shelves.is_empty());
        assert_eq!(serde_json::from_str::<HomeLayout>("{}").unwrap(), layout);
        assert_eq!(serde_json::from_str::<HomeLayout>("null").unwrap(), layout);
    }

    #[test]
    fn partial_profile_keeps_first_occurrence_and_appends_missing_rows() {
        let layout: HomeLayout = serde_json::from_value(json!({
            "rows": [
                {"section": "FutureSection"}, null,
                {"section": "Local", "visible": false},
                {"section": "Local", "visible": true},
                {"section": "Discoveries"}
            ],
            "shelves": [
                {"title": "Mix", "visible": false}, {"title": "Mix"},
                {"title": "  "}, {}, {"title": "Radio"}
            ]
        }))
        .unwrap();
        assert_eq!(
            layout.rows.iter().map(|r| r.section).collect::<Vec<_>>(),
            [
                Local,
                Discoveries,
                Moods,
                ListenAgain,
                Artists,
                Online,
                Favorites
            ]
        );
        assert!(!layout.visible(Local) && !layout.visible(Discoveries));
        assert_eq!(layout.shelves.len(), 2);
        assert!(!layout.shelves[0].visible && layout.shelves[1].visible);
    }

    #[test]
    fn shelf_choices_follow_titles_through_feed_changes_and_reload() {
        let mut layout = HomeLayout::default();
        let feed = ["Mix", "Radio", "New", "Mix"].map(String::from);
        layout.merge_shelves(&feed);
        assert_eq!(layout.shelves.len(), 3);
        layout.shelves.swap(0, 2);
        layout.shelves[1].visible = false;
        layout.rows.swap(0, 4);
        layout.local_always = true;
        let next = ["Live", "Mix", "New"].map(String::from);
        assert_eq!(layout.shelf_order(&next), [2, 1, 0]);
        layout.merge_shelves(&next);
        layout.merge_shelves(&[]);
        let mut loaded: HomeLayout =
            serde_json::from_slice(&serde_json::to_vec(&layout).unwrap()).unwrap();
        assert_eq!(loaded, layout);
        assert_eq!(loaded.shelf_order(&feed), [2, 0]);
        loaded
            .rows
            .iter_mut()
            .find(|r| r.section == Online)
            .unwrap()
            .visible = false;
        assert!(loaded.shelf_order(&feed).is_empty());
    }

    #[test]
    fn rotating_feeds_stay_bounded_without_evicting_current_titles() {
        let mut layout = HomeLayout::default();
        for round in 0..6 {
            let feed: Vec<_> = (0..MAX_ACTIVE).map(|i| format!("{round}/{i}")).collect();
            layout.merge_shelves(&feed);
            assert!(layout.shelves.len() <= MAX_SHELVES);
            assert_eq!(
                layout.shelf_order(&feed),
                (0..MAX_ACTIVE).collect::<Vec<_>>()
            );
            for shelf in &mut layout.shelves {
                shelf.visible = false;
            }
            assert!(layout.shelf_order(&feed).is_empty());
        }
    }
}
