//! Norwegian Bokmål (`no`) pipeline parts.
//!
//! Hand-authored language: the legacy engine never had a Norwegian
//! module (only a spell-check-only dynamic language). This module grows in
//! the same stages as the ported languages: XML rules (`data/no/rules/`),
//! the Hunspell speller (`nb_NO.dic`/`.aff`), the POS tagger over the
//! generated `no_pos.dict` (Ordbøkene data,
//! `tools/no-dict/build-no-tagger.py`) and word-list rules; the
//! `simple_replace` instances live in [`crate::no::rules`] and ride the
//! shared list-rule loop.

use std::sync::Arc;

use lt_core::{AnalyzedSentence, AnalyzedToken, AnalyzedTokenReadings};
use lt_pattern::Synthesizer;

pub mod context;
pub mod priorities;
pub mod rules;
pub mod spelling;

/// Norwegian Bokmål pipeline state.
pub struct NorwegianPipeline {
    /// Tagger over the generated `no/dictionaries/no_pos.dict` Morfologik
    /// dictionary (`tools/no-dict/build-no-tagger.py`, Ordbøkene data).
    pub tagger: Arc<lt_tagger::NorwegianTagger>,
    /// The derived Norwegian synthesizer dictionary (`no_synth.dict`,
    /// infrastructure for `<match postag>` synthesis, plan item B2).
    pub synthesizer: Arc<lt_tagger::NorwegianSynthesizer>,
    /// The same synthesizer through the pattern engine's trait.
    pub synth_adapter: Arc<NorwegianSynthesizerAdapter>,
    /// `XmlRuleDisambiguator` over `no/disambiguation.xml` (+ global rules)
    /// when the file exists, empty otherwise.
    pub disambiguator: lt_disambig::XmlDisambiguator,
    /// `NB_SPELLER` over the vendored `nb_NO` Hunspell dictionary.
    pub spelling: Arc<crate::no::spelling::NorwegianSpellingRule>,
    /// `NB_WORD_REPETITION`.
    pub repetition: crate::word_repetition::WordRepetitionRule,
    /// Curated gender overrides for the heuristics in `context.rs`.
    pub gender_overrides: crate::no::context::GenderOverrides,
}

impl NorwegianPipeline {
    pub fn disambiguate(&self, sentence: &mut AnalyzedSentence) {
        self.disambiguator.apply(sentence);
    }
}

/// Adapter exposing the Norwegian synthesizer through the pattern engine's
/// [`Synthesizer`] trait, plus the tagger for the `checksSpelling` check.
pub struct NorwegianSynthesizerAdapter {
    pub synth: Arc<lt_tagger::NorwegianSynthesizer>,
    pub tagger: Arc<lt_tagger::NorwegianTagger>,
}

impl NorwegianSynthesizerAdapter {
    pub fn inner(&self) -> &lt_tagger::NorwegianSynthesizer {
        &self.synth
    }
}

impl Synthesizer for NorwegianSynthesizerAdapter {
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

/// Norwegian Bokmål sentence tokenization + tagger. The word tokenizer is
/// the base `WordTokenizer` (Norwegian overrides no word tokenizer), so the
/// token stream concatenates back to the original text exactly and the byte
/// offsets accumulate. Same shape as `analyze_danish_sentence`.
pub fn analyze_norwegian_sentence(norwegian: &NorwegianPipeline, text: &str) -> AnalyzedSentence {
    let raw_tokens = lt_tokenize::wordtokenizer::join_emails_and_urls(
        lt_tokenize::wordtokenizer::string_tokenize(
            text,
            &lt_tokenize::wordtokenizer::base_tokenizing_characters(),
        ),
    );
    let tagged = norwegian.tagger.tag(&raw_tokens);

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
