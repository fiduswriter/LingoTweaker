//! Danish pipeline parts: the `DanishTagger`, the plain `XmlRuleDisambiguator`
//! order, the Danish synthesizer dictionary and the hunspell speller.
//! `Danish.getRelevantRules` has no Java rule classes (only the generic
//! built-ins) and Java's `Danish` has no synthesizer, so the synthesizer is
//! infrastructure for `<match postag>` synthesis (plan item M2): a plain
//! `BaseSynthesizer` over the derived `danish_synth.dict`, wired like the
//! Swedish one.

use std::sync::Arc;

use lt_core::{AnalyzedSentence, AnalyzedToken, AnalyzedTokenReadings};
use lt_pattern::Synthesizer;

pub mod rules;
pub mod spelling;

/// `Danish.createDefaultDisambiguator` is a plain `XmlRuleDisambiguator`
/// (XML rules + `core/disambiguation-global.xml`); Danish has no chunker.
pub struct DanishPipeline {
    pub tagger: Arc<lt_tagger::DanishTagger>,
    pub synthesizer: Arc<lt_tagger::DanishSynthesizer>,
    /// The same synthesizer through the pattern engine's trait.
    pub synth_adapter: Arc<DanishSynthesizerAdapter>,
    pub disambiguator: lt_disambig::XmlDisambiguator,
    /// `HunspellRule` (`HUNSPELL_RULE`, rule 4). `None` only when the vendored
    /// `da_DK` dictionary cannot be read.
    pub spelling: Option<Arc<crate::da::spelling::DanishSpellingRule>>,
}

impl DanishPipeline {
    pub fn disambiguate(&self, sentence: &mut AnalyzedSentence) {
        self.disambiguator.apply(sentence);
    }
}

/// Adapter exposing the Danish synthesizer through the pattern engine's
/// [`Synthesizer`] trait, plus the tagger for the `checksSpelling` check.
pub struct DanishSynthesizerAdapter {
    pub synth: Arc<lt_tagger::DanishSynthesizer>,
    pub tagger: Arc<lt_tagger::DanishTagger>,
}

impl DanishSynthesizerAdapter {
    pub fn inner(&self) -> &lt_tagger::DanishSynthesizer {
        &self.synth
    }
}

impl Synthesizer for DanishSynthesizerAdapter {
    fn synthesize(
        &self,
        token: &AnalyzedToken,
        pos_tag: &str,
        pos_tag_regexp: bool,
    ) -> Vec<String> {
        self.synth.synthesize(token, pos_tag, pos_tag_regexp)
    }

    fn synthesize_plain(&self, token: &AnalyzedToken, pos_tag: &str) -> Vec<String> {
        self.synth.synthesize_plain(token, pos_tag)
    }

    fn target_pos_tag(&self, pos_tags: &[String], fallback: &str) -> String {
        self.synth.target_pos_tag(pos_tags, fallback)
    }

    fn is_known_word(&self, word: &str) -> bool {
        let tagged = self.tagger.tag(std::slice::from_ref(&word.to_string()));
        tagged
            .first()
            .and_then(|tr| tr.readings.first())
            .is_some_and(|r| r.stem.is_some() || r.pos_tag.is_some())
    }
}

/// Danish sentence tokenization + tagger. The word tokenizer is the base
/// `WordTokenizer` (Danish overrides no word tokenizer), so the token stream
/// concatenates back to the original text exactly and the byte offsets
/// accumulate.
pub fn analyze_danish_sentence(danish: &DanishPipeline, text: &str) -> AnalyzedSentence {
    let raw_tokens = lt_tokenize::wordtokenizer::join_emails_and_urls(
        lt_tokenize::wordtokenizer::string_tokenize(
            text,
            &lt_tokenize::wordtokenizer::base_tokenizing_characters(),
        ),
    );
    let tagged = danish.tagger.tag(&raw_tokens);

    let mut tokens: Vec<AnalyzedTokenReadings> = Vec::with_capacity(tagged.len() + 1);
    tokens.push(AnalyzedTokenReadings {
        readings: vec![AnalyzedToken::new(
            "",
            None,
            Some(crate::pipeline::sentence_start_tag().to_string()),
        )],
        chunk_tags: Vec::new(),
        whitespace_before: false,
        start_pos: 0,
        raw_byte_len: 0,
        is_whitespace: false,
        is_sentence_start: true,
        is_sentence_end: false,
        is_paragraph_end: false,
        is_tagged: true,
        is_immunized: false,
        is_ignore_spelling: false,
        has_typographic_apostrophe: false,
        is_pos_tag_unknown: false,
    });

    let mut source = lt_core::SourceCursor::new(text);
    let mut prev_was_whitespace = false;
    let mut last_non_ws_idx: Option<usize> = None;
    for (raw, mut reading) in raw_tokens.iter().zip(tagged) {
        let is_whitespace = lt_core::is_whitespace(raw);
        reading.whitespace_before = prev_was_whitespace;
        let span = source.advance(raw);
        reading.start_pos = span.start;
        reading.raw_byte_len = span.len();
        reading.is_whitespace = is_whitespace;
        reading.is_tagged = reading.readings.iter().any(|r| r.pos_tag.is_some());
        tokens.push(reading);
        if !is_whitespace {
            last_non_ws_idx = Some(tokens.len() - 1);
        }
        prev_was_whitespace = is_whitespace;
    }

    if let Some(idx) = last_non_ws_idx {
        let tr = &mut tokens[idx];
        if !tr
            .readings
            .iter()
            .any(|r| r.pos_tag.as_deref() == Some("SENT_END"))
        {
            let surface = tr
                .readings
                .first()
                .map(|r| r.token.clone())
                .unwrap_or_default();
            let lemma = tr.readings.first().and_then(|r| r.stem.clone());
            tr.add_reading(AnalyzedToken::new(
                surface,
                lemma,
                Some(crate::pipeline::sentence_end_tag().to_string()),
            ));
        }
        tr.is_sentence_end = true;
    } else if let Some(tr) = tokens.last_mut() {
        if !tr.is_sentence_end {
            tr.add_reading(AnalyzedToken::new(
                tr.surface().to_string(),
                tr.readings.first().and_then(|r| r.stem.clone()),
                Some(crate::pipeline::sentence_end_tag().to_string()),
            ));
            tr.is_sentence_end = true;
        }
        if tr.is_linebreak() {
            tr.set_paragraph_end();
        }
    }

    AnalyzedSentence {
        text: text.to_string(),
        offset: 0,
        tokens,
        pre_disambig_tokens: Vec::new(),
        pre_disambig_detached: Vec::new(),
    }
}
