// SPDX-License-Identifier: GPL-3.0-or-later
//! Text snippets: type a trigger like `;sig` anywhere and it is replaced by
//! its text. This crate only matches and fills in; the keyboard hook and the
//! typing live in the app.

/// The longest trigger allowed, and how much typing is remembered.
pub const MAX_TRIGGER: usize = 32;

/// What was just typed, enough to spot a trigger at its end. Forgotten on
/// anything that moves the caret.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Typed {
    tail: String,
}

impl Typed {
    pub fn push(&mut self, c: char) {
        self.tail.push(c);
        let extra = self.tail.chars().count().saturating_sub(MAX_TRIGGER);
        if extra > 0 {
            let cut = self.tail.char_indices().nth(extra).map_or(0, |(i, _)| i);
            self.tail.drain(..cut);
        }
    }

    pub fn backspace(&mut self) {
        self.tail.pop();
    }

    pub fn clear(&mut self) {
        self.tail.clear();
    }

    /// The snippet whose trigger the typing now ends with (the longest, if
    /// several do). The typing is forgotten when one matches.
    pub fn take_match<T: AsRef<str>>(&mut self, triggers: &[T]) -> Option<usize> {
        let found = triggers
            .iter()
            .enumerate()
            .filter(|(_, t)| !t.as_ref().is_empty() && self.tail.ends_with(t.as_ref()))
            .max_by_key(|(_, t)| t.as_ref().len())
            .map(|(i, _)| i);
        if found.is_some() {
            self.clear();
        }
        found
    }
}

/// The values placeholders are filled with.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Fields {
    pub date: String,
    pub time: String,
    pub clipboard: String,
}

/// The snippet's text with `{{date}}`, `{{time}}`, `{{datetime}}` and
/// `{{clipboard}}` filled in. Unknown `{{...}}` stay as written.
pub fn expand(text: &str, fields: &Fields) -> String {
    text.replace("{{datetime}}", &format!("{} {}", fields.date, fields.time))
        .replace("{{date}}", &fields.date)
        .replace("{{time}}", &fields.time)
        .replace("{{clipboard}}", &fields.clipboard)
}

/// Why a trigger can't be used, if it can't. `others` are the triggers of
/// the other snippets.
pub fn trigger_problem<T: AsRef<str>>(trigger: &str, others: &[T]) -> Option<&'static str> {
    let count = trigger.chars().count();
    if count < 2 {
        Some("Use at least 2 characters")
    } else if count > MAX_TRIGGER {
        Some("Use 32 characters or fewer")
    } else if trigger.chars().any(char::is_whitespace) {
        Some("No spaces in a trigger")
    } else if others.iter().any(|o| o.as_ref() == trigger) {
        Some("Another snippet uses this trigger")
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(text: &str) -> Typed {
        let mut t = Typed::default();
        text.chars().for_each(|c| t.push(c));
        t
    }

    #[test]
    fn triggers_match_at_the_end_of_typing() {
        let triggers = [";sig", ";s", "addr"];
        assert_eq!(typed("hello ;si").take_match(&triggers), None);
        let mut t = typed("hello ;sig");
        assert_eq!(t.take_match(&triggers), Some(0), "the longest wins");
        assert_eq!(t.take_match(&triggers), None, "forgotten after a match");
        let mut t = typed(";sx");
        t.backspace();
        assert_eq!(t.take_match(&triggers), Some(1));
        let mut t = typed("addr");
        t.clear();
        assert_eq!(t.take_match(&triggers), None);
        let long = "é".repeat(100) + "addr";
        assert_eq!(
            typed(&long).take_match(&triggers),
            Some(2),
            "kept short, by chars"
        );
        assert_eq!(typed("x").take_match(&[""]), None);
    }

    #[test]
    fn placeholders_fill_in() {
        let fields = Fields {
            date: "Tue 10 Nov".into(),
            time: "9:30 AM".into(),
            clipboard: "copied".into(),
        };
        assert_eq!(
            expand(
                "{{date}} | {{time}} | {{datetime}} | {{clipboard}} | {{other}}",
                &fields
            ),
            "Tue 10 Nov | 9:30 AM | Tue 10 Nov 9:30 AM | copied | {{other}}"
        );
    }

    #[test]
    fn triggers_are_checked() {
        let others = [";sig"];
        assert!(trigger_problem(";", &others).is_some());
        assert!(trigger_problem(";a b", &others).is_some());
        assert!(trigger_problem(";sig", &others).is_some());
        assert!(trigger_problem(&"x".repeat(33), &others).is_some());
        assert_eq!(trigger_problem(";addr", &others), None);
    }
}
