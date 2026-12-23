#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Field {
    Editor,
    Search,
    Other,
}

impl Field {
    pub(super) fn classify(name: &str, id: &str, role: &str) -> Option<Self> {
        let name = name.trim().to_ascii_lowercase();
        let id = id.to_ascii_lowercase();
        if [
            "address bar",
            "address and search",
            "search or enter address",
            "search or type a url",
        ]
        .iter()
        .any(|label| name.starts_with(label))
            || [
                "omnibox",
                "urlbar",
                "addressbar",
                "address-bar",
                "addresseditbox",
            ]
            .iter()
            .any(|marker| id.contains(marker))
        {
            return None;
        }
        if name.starts_with("message #")
            || name.starts_with("message @")
            || matches!(
                name.as_str(),
                "message"
                    | "send a message"
                    | "write a message"
                    | "type a message"
                    | "reply"
                    | "compose"
                    | "editor"
            )
        {
            Some(Self::Editor)
        } else if role.eq_ignore_ascii_case("searchbox")
            || name == "search"
            || name.starts_with("search ")
            || name == "find"
            || matches!(id.as_str(), "search" | "search-input")
        {
            Some(Self::Search)
        } else {
            Some(Self::Other)
        }
    }
}

pub(super) fn choose<T>(mut fields: Vec<(Field, T)>) -> Option<T> {
    // A search box often shares a window with the main editor.
    if fields.iter().any(|(kind, _)| *kind == Field::Editor) {
        fields.retain(|(kind, _)| *kind != Field::Search);
    }
    if fields.len() == 1 {
        fields.pop().map(|(_, item)| item)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Field::*;

    #[test]
    fn accepts_unlabelled_and_localized_inputs_in_any_app() {
        for label in ["", "Antwort", "Rechercher", "नोट"] {
            let kind = Field::classify(label, "", "textbox").unwrap();
            assert_eq!(choose(vec![(kind, 1)]), Some(1));
        }
    }

    #[test]
    fn keeps_editors_ahead_of_secondary_search() {
        for label in [
            "Message #general",
            "Message @Sam",
            "Reply",
            "Write a message",
        ] {
            assert_eq!(Field::classify(label, "", ""), Some(Editor));
        }
        assert_eq!(Field::classify("Buscar", "", "searchbox"), Some(Search));
        assert_eq!(choose(vec![(Search, 1), (Editor, 2)]), Some(2));
        assert_eq!(choose(vec![(Editor, 1), (Search, 2)]), Some(1));
    }

    #[test]
    fn leaves_ambiguous_forms_and_multiple_editors_alone() {
        for kinds in [
            [Editor, Editor],
            [Other, Other],
            [Other, Search],
            [Editor, Other],
            [Search, Search],
        ] {
            assert_eq!(choose(vec![(kinds[0], 0), (kinds[1], 1)]), None);
        }
        assert_eq!(choose::<u8>(vec![]), None);
    }

    #[test]
    fn ignores_browser_address_controls() {
        assert_eq!(Field::classify("Address and search bar", "", ""), None);
        assert_eq!(Field::classify("Search", "address-bar", ""), None);
        assert_eq!(Field::classify("", "urlbar-input", ""), None);
        assert_eq!(Field::classify("Search", "search-input", ""), Some(Search));
    }
}
