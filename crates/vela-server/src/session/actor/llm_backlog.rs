//! LLM text that has left the model but not yet entered SpeechOutput.
//!
//! At most one delta is held outside SpeechOutput. While it is held the actor stops reading LLM
//! events, which propagates pressure through the bounded LLM route instead of cancelling a
//! healthy spoken turn. Text enters SpeechOutput one character at a time, only while it has
//! capacity, so a delta is never split inside a UTF-8 scalar.

/// Where backlog text goes. [`SpeechOutput`](crate::session::speech_output::SpeechOutput) is the
/// production adapter; tests use an in-memory one.
pub(super) trait DeltaSink {
    type Error;
    fn has_capacity(&self) -> bool;
    fn push(&mut self, text: &str) -> Result<(), Self::Error>;
}

#[derive(Debug, Default)]
pub(super) struct LlmTextBacklog {
    delta: Option<(String, usize)>,
    finish: bool,
}

impl LlmTextBacklog {
    /// Holds `text` until SpeechOutput can take it. The caller reads no further LLM event while
    /// the backlog is not idle, so nothing is ever overwritten.
    pub(super) fn hold(&mut self, text: String) {
        self.delta = Some((text, 0));
    }

    /// The model finished: input ends once every held character has entered SpeechOutput.
    pub(super) fn finish_after_text(&mut self) {
        self.finish = true;
    }

    pub(super) fn clear(&mut self) {
        self.delta = None;
        self.finish = false;
    }

    /// Nothing is held, so the next LLM event may be read.
    pub(super) fn is_idle(&self) -> bool {
        self.delta.is_none() && !self.finish
    }

    /// Moves as much held text as `sink` accepts. Returns `Ok(true)` exactly once, when the model
    /// has finished and the last character has entered the sink: the caller then ends input.
    pub(super) fn flush<S: DeltaSink>(&mut self, sink: &mut S) -> Result<bool, S::Error> {
        while sink.has_capacity() {
            let Some((text, offset)) = self.delta.as_mut() else {
                break;
            };
            if *offset == text.len() {
                self.delta = None;
                break;
            }
            let next = text[*offset..]
                .chars()
                .next()
                .expect("offset is a character boundary");
            let end = *offset + next.len_utf8();
            sink.push(&text[*offset..end])?;
            *offset = end;
        }
        if self
            .delta
            .as_ref()
            .is_some_and(|(text, offset)| *offset == text.len())
        {
            self.delta = None;
        }
        if self.finish && self.delta.is_none() && sink.has_capacity() {
            self.finish = false;
            return Ok(true);
        }
        Ok(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Sink {
        capacity: usize,
        received: Vec<String>,
        fail: bool,
    }

    impl DeltaSink for Sink {
        type Error = ();
        fn has_capacity(&self) -> bool {
            self.received.len() < self.capacity
        }
        fn push(&mut self, text: &str) -> Result<(), ()> {
            if self.fail {
                return Err(());
            }
            self.received.push(text.to_owned());
            Ok(())
        }
    }

    fn sink(capacity: usize) -> Sink {
        Sink {
            capacity,
            received: Vec::new(),
            fail: false,
        }
    }

    #[test]
    fn text_enters_one_scalar_at_a_time_and_waits_for_capacity() {
        let mut backlog = LlmTextBacklog::default();
        backlog.hold("xin chào".into());
        let mut out = sink(4);
        assert_eq!(backlog.flush(&mut out), Ok(false));
        assert_eq!(out.received.concat(), "xin ");
        assert!(!backlog.is_idle(), "the rest is still held");

        out.capacity = usize::MAX;
        assert_eq!(backlog.flush(&mut out), Ok(false));
        assert_eq!(out.received.concat(), "xin chào");
        assert_eq!(out.received.last().map(String::as_str), Some("o"));
        assert!(backlog.is_idle());
    }

    #[test]
    fn finish_is_reported_once_after_the_last_character() {
        let mut backlog = LlmTextBacklog::default();
        backlog.hold("ab".into());
        backlog.finish_after_text();
        let mut out = sink(1);
        assert_eq!(backlog.flush(&mut out), Ok(false), "text still held");
        out.capacity = 3;
        assert_eq!(backlog.flush(&mut out), Ok(true));
        assert!(backlog.is_idle());
        assert_eq!(
            backlog.flush(&mut out),
            Ok(false),
            "finish is reported only once"
        );
    }

    #[test]
    fn finish_waits_for_capacity_even_with_no_text() {
        let mut backlog = LlmTextBacklog::default();
        backlog.finish_after_text();
        assert_eq!(backlog.flush(&mut sink(0)), Ok(false));
        assert_eq!(backlog.flush(&mut sink(1)), Ok(true));
    }

    #[test]
    fn a_sink_failure_is_returned() {
        let mut backlog = LlmTextBacklog::default();
        backlog.hold("a".into());
        let mut out = sink(1);
        out.fail = true;
        assert_eq!(backlog.flush(&mut out), Err(()));
    }
}
