use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use pdf_oxide::{
    error::{Error, Result},
    layout::TextSpan,
    search::{SearchOptions, SearchResult, TextSearcher},
    PdfDocument,
};
use rustler::NifMap;

use crate::{
    geometry::{rect_to_nif, RectNif},
    span::{span_ref_to_nif, SpanNif},
};

#[derive(NifMap, Debug)]
pub struct SearchMatchNif {
    page: usize,
    text: String,
    bbox: RectNif,
    spans: Vec<SpanNif>,
}

pub fn search_match_to_nif(hit: SearchResult, runs: &PageRuns) -> SearchMatchNif {
    let spans = runs
        .matched(&hit)
        .iter()
        .map(|span| span_ref_to_nif(span, hit.page))
        .collect();

    SearchMatchNif {
        page: hit.page,
        text: hit.text,
        bbox: rect_to_nif(hit.bbox),
        spans,
    }
}

// One page's indexed spans and their byte ranges in the joined search text.
pub struct PageRuns {
    spans: Vec<TextSpan>,
    positions: Vec<(usize, usize)>,
}

impl PageRuns {
    pub fn read(doc: &PdfDocument, page: usize) -> Result<Self> {
        let everything = SearchOptions::new()
            .with_page_range(page, page)
            .with_max_results(1);
        let text = TextSearcher::search(doc, "(?s).+", &everything)?
            .pop()
            .map(|hit| hit.text)
            .unwrap_or_default();

        Self::from_spans(doc.extract_visible_spans(page)?, &text).ok_or_else(|| {
            Error::InvalidOperation(format!(
                "page {page}: the search text does not match the page's spans"
            ))
        })
    }

    fn from_spans(mut spans: Vec<TextSpan>, text: &str) -> Option<Self> {
        // Encoding never reads these per-glyph vectors, so do not cache them.
        for span in &mut spans {
            span.char_widths = Vec::new();
            span.char_x_offsets = Vec::new();
        }
        let positions = positions(&spans, text)?;
        Some(Self { spans, positions })
    }

    // Selected by offset, not by box: overprinted runs share their boxes.
    fn matched(&self, hit: &SearchResult) -> &[TextSpan] {
        let overlaps =
            |&(start, end): &(usize, usize)| start < hit.end_index && end > hit.start_index;
        let first = self.positions.iter().position(overlaps);
        let last = self.positions.iter().rposition(overlaps);
        match (first, last) {
            (Some(first), Some(last)) => &self.spans[first..=last],
            _ => &[],
        }
    }
}

// Upstream joins runs with a space unless one already ends the run, but can
// return one run as several spans, which have none between them.
fn positions(spans: &[TextSpan], text: &str) -> Option<Vec<(usize, usize)>> {
    let mut offset = 0;
    let mut positions = Vec::with_capacity(spans.len());
    for (idx, span) in spans.iter().enumerate() {
        let rest = &text[offset..];
        if idx > 0 && !spans[idx - 1].text.ends_with(' ') {
            let joined = rest.strip_prefix(' ');
            if joined.is_some_and(|rest| rest.starts_with(&span.text)) {
                offset += 1;
            }
        }
        if !text[offset..].starts_with(&span.text) {
            return None;
        }
        positions.push((offset, offset + span.text.len()));
        offset += span.text.len();
    }
    (offset == text.len()).then_some(positions)
}

// Per-handle cache of the runs behind matches, released with the search index.
pub struct SearchRuns(Mutex<HashMap<usize, Arc<PageRuns>>>);

impl SearchRuns {
    pub fn new() -> Self {
        Self(Mutex::new(HashMap::new()))
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<usize, Arc<PageRuns>>> {
        self.0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    // Two readers filling one page do the work twice and converge; the guard
    // is not held across the extraction so neither blocks the other.
    pub fn get_or_fill(&self, doc: &PdfDocument, page: usize) -> Result<Arc<PageRuns>> {
        if let Some(runs) = self.lock().get(&page) {
            return Ok(Arc::clone(runs));
        }
        let runs = Arc::new(PageRuns::read(doc, page)?);
        self.lock().insert(page, Arc::clone(&runs));
        Ok(runs)
    }

    pub fn clear(&self) {
        self.lock().clear();
    }
}

// Options for `PdfElixide.Document.search/3,4`.
#[derive(NifMap, Debug)]
pub struct SearchOptionsNif {
    pub case_insensitive: bool,
    pub literal: bool,
    pub whole_word: bool,
    pub max_results: Option<usize>,
}

impl From<SearchOptionsNif> for SearchOptions {
    fn from(o: SearchOptionsNif) -> Self {
        SearchOptions::new()
            .with_case_insensitive(o.case_insensitive)
            .with_literal(o.literal)
            .with_whole_word(o.whole_word)
            // Upstream reads a limit of 0 as no limit.
            .with_max_results(o.max_results.unwrap_or(0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn span(text: &str) -> TextSpan {
        TextSpan {
            text: text.to_string(),
            ..TextSpan::default()
        }
    }

    #[test]
    fn a_join_space_follows_only_a_span_that_does_not_end_in_one() {
        let spans = [span("ab"), span("cd "), span("ef"), span("gh")];

        assert_eq!(
            positions(&spans, "ab cd ef gh"),
            Some(vec![(0, 2), (3, 6), (6, 8), (9, 11)])
        );
    }

    #[test]
    fn the_pieces_of_one_run_have_no_join_space() {
        let spans = [span("x"), span("2"), span("y")];

        assert_eq!(
            positions(&spans, "x2 y"),
            Some(vec![(0, 1), (1, 2), (3, 4)])
        );
    }

    #[test]
    fn a_span_that_begins_with_a_space_keeps_the_join_space_before_it() {
        assert_eq!(
            positions(&[span("a"), span(" b")], "a  b"),
            Some(vec![(0, 1), (2, 4)])
        );
    }

    #[test]
    fn spans_that_do_not_spell_the_text_are_refused() {
        assert_eq!(positions(&[span("ab")], "ac"), None);
        assert_eq!(positions(&[span("ab")], "ab cd"), None);
        assert_eq!(positions(&[], ""), Some(vec![]));
    }
}
