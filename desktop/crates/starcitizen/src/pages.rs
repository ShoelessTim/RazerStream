//! Which page each deck was last on, so every deck comes back to its own.

use crate::layout::Layout;
use std::collections::BTreeMap;
use std::path::PathBuf;

/// Pages by deck id, kept in a small file.
#[derive(Debug, Default)]
pub struct Pages {
    file: Option<PathBuf>,
    last: BTreeMap<String, String>,
}

impl Pages {
    /// A missing or damaged file only means the decks pick pages afresh.
    pub fn load(file: Option<PathBuf>) -> Pages {
        let text = file.as_ref().and_then(|f| std::fs::read_to_string(f).ok());
        let last = text.and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        Pages { file, last }
    }

    /// The page a deck opens on: the one it was last on, else the first page,
    /// in the order of the round buttons, that no other deck has.
    pub fn open(&mut self, deck: &str, layout: &Layout) -> String {
        if let Some(page) = self.last.get(deck).filter(|p| layout.pages.contains_key(*p)) {
            return page.clone();
        }
        let in_order = [Some(&layout.start)].into_iter().chain(layout.buttons.iter().map(|b| b.as_ref()?.page.as_ref()));
        let free = in_order.flatten().find(|p| !self.last.values().any(|taken| taken == *p));
        let page = free.unwrap_or(&layout.start).clone();
        self.set(deck, &page);
        page
    }

    pub fn set(&mut self, deck: &str, page: &str) {
        if self.last.get(deck).is_some_and(|p| p == page) {
            return;
        }
        self.last.insert(deck.to_owned(), page.to_owned());
        let Some(file) = &self.file else { return };
        let saved = file.parent().map_or(Ok(()), std::fs::create_dir_all);
        let text = serde_json::to_string_pretty(&self.last).unwrap_or_default();
        if let Err(e) = saved.and_then(|()| std::fs::write(file, text)) {
            eprintln!("could not save {}: {e}", file.display());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_deck_gets_its_own_page_and_keeps_it() {
        let layout = Layout::parse(include_str!("../layouts/tim.json")).unwrap();
        let file = std::env::temp_dir().join(format!("sc-pages-{}", std::process::id())).join("decks.json");
        let mut pages = Pages::load(Some(file.clone()));
        let opened = ["a", "b", "c", "d", "e", "f"].map(|d| pages.open(d, &layout));
        // Five pages, so a sixth deck shares the first.
        assert_eq!(opened, ["Flight", "Mining", "Cargo", "On Foot", "Targeting", "Flight"]);
        pages.set("b", "Cargo");
        let mut again = Pages::load(Some(file.clone()));
        assert_eq!(again.open("b", &layout), "Cargo");
        // A page since deleted from the layout is not opened.
        again.set("b", "Gone");
        assert_eq!(again.open("b", &layout), "Mining");
        std::fs::remove_dir_all(file.parent().unwrap()).unwrap();
    }
}
