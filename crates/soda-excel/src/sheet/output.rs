//! A text with changes, copied from the original between them.

/// The new text, copied from the old one up to `copied`.
pub(super) struct Output<'a> {
    pub(super) xml: &'a str,
    text: String,
    copied: usize,
}

impl<'a> Output<'a> {
    /// Starts with nothing copied; `extra` is the expected growth.
    pub(super) fn new(xml: &'a str, extra: usize) -> Self {
        Self {
            xml,
            text: String::with_capacity(xml.len() + extra),
            copied: 0,
        }
    }

    pub(super) fn insert(&mut self, at: usize, text: &str) {
        self.replace(at, at, text);
    }

    pub(super) fn replace(&mut self, start: usize, end: usize, text: &str) {
        self.text.push_str(&self.xml[self.copied..start]);
        self.text.push_str(text);
        self.copied = end;
    }

    pub(super) fn finish(mut self) -> String {
        self.text.push_str(&self.xml[self.copied..]);
        self.text
    }
}
