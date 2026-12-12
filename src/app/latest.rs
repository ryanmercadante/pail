//! What sbx last said about the selected sandbox, for a part of its card that's asked for on its
//! own, like its ports: one listing out at a time, and an answer only for the sandbox it's for.

use rune::machine::{Attempt, Seq};

pub(super) struct Latest<T> {
    /// The sandbox it's for: the selected one, as of the last listing started.
    of: Option<String>,
    /// The last answer for it, `None` until the first.
    answer: Option<Result<T, String>>,
    listings: Seq,
    /// A listing for it is out.
    out: bool,
}

impl<T> Default for Latest<T> {
    fn default() -> Self {
        Latest {
            of: None,
            answer: None,
            listings: Seq::default(),
            out: false,
        }
    }
}

impl<T> Latest<T> {
    /// The last answer for the sandbox named `name`, once there's one.
    pub(super) fn get(&self, name: &str) -> Option<&Result<T, String>> {
        self.answer
            .as_ref()
            .filter(|_| self.of.as_deref() == Some(name))
    }

    /// Starts a listing for `name`, returning what to fence its answer with, and whether it's for
    /// another sandbox than the last, whose answer goes. Nothing while one for `name` is out,
    /// unless `again`, which replaces it: a refresh waits for a slow listing, rather than replace
    /// it each time, while a change asks again at once.
    pub(super) fn start(&mut self, name: &str, again: bool) -> Option<(Attempt, bool)> {
        let changed = self.of.as_deref() != Some(name);
        if changed {
            self.of = Some(name.to_owned());
            self.answer = None;
        } else if self.out && !again {
            return None;
        }
        self.out = true;
        Some((self.listings.next(), changed))
    }

    /// Keeps the answer to `attempt`, unless a newer listing has replaced it.
    pub(super) fn answered(&mut self, attempt: Attempt, answer: Result<T, String>) {
        if attempt == self.listings.current() {
            self.out = false;
            self.answer = Some(answer);
        }
    }

    /// Nothing selected: forgets the answer, and any listing out.
    pub(super) fn clear(&mut self) {
        *self = Latest {
            listings: self.listings,
            ..Latest::default()
        };
        self.listings.next();
    }

    /// An answer for `name` as it stands, for a scene.
    pub(super) fn set(&mut self, name: &str, answer: Result<T, String>) {
        self.of = Some(name.to_owned());
        self.answer = Some(answer);
        self.out = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_only_the_latest_answer_for_the_sandbox_its_for() {
        let mut latest = Latest::<u32>::default();
        let (first, changed) = latest.start("a", false).unwrap();
        assert!(changed);
        assert!(latest.start("a", false).is_none(), "a refresh waits for it");
        let (second, changed) = latest.start("a", true).unwrap();
        assert!(!changed);
        latest.answered(first, Ok(1));
        assert_eq!(latest.get("a"), None, "replaced, so dropped");
        latest.answered(second, Ok(2));
        assert_eq!(latest.get("a"), Some(&Ok(2)));
        assert_eq!(latest.get("b"), None);

        let (other, changed) = latest.start("b", false).unwrap();
        assert!(changed);
        assert_eq!(latest.get("a"), None, "another sandbox's answer goes");
        latest.clear();
        latest.answered(other, Ok(3));
        assert_eq!(latest.get("b"), None, "nothing's selected now");
    }
}
