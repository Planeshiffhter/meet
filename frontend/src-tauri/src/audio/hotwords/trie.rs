use std::collections::HashMap;

// One token per UTF-8 byte, including a leading boundary and up to three
// code points for each lowercased input character.
pub(super) const MAX_PHRASE_TOKENS: usize = 1 + super::MAX_PHRASE_CHARS * 3 * 4;
const ANY_WORD: usize = 0;
const AT_START: usize = 1;
const START_BOOST: f32 = 1.0;
const CONTINUATION_BOOST: f32 = 2.0;
const COMPETITIVE_GAP: f32 = 3.0;

#[derive(Default)]
struct Node {
    word_end: bool,
    children: HashMap<i32, usize>,
}

pub(crate) struct TokenBias {
    nodes: Vec<Node>,
    depth: usize,
    space: Option<i32>,
}

impl TokenBias {
    pub(super) fn new() -> Self {
        Self {
            nodes: vec![Node::default(), Node::default()],
            depth: 0,
            space: None,
        }
    }

    #[cfg(test)]
    pub(super) fn insert(&mut self, tokens: &[i32], start_only: bool) {
        if tokens.is_empty() || tokens.len() > MAX_PHRASE_TOKENS {
            return;
        }
        self.depth = self.depth.max(tokens.len());
        let mut at = if start_only { AT_START } else { ANY_WORD };
        for &token in tokens {
            if let Some(&child) = self.nodes[at].children.get(&token) {
                at = child;
                continue;
            }
            let child = self.nodes.len();
            self.nodes.push(Node::default());
            self.nodes[at].children.insert(token, child);
            at = child;
        }
    }

    pub(super) fn is_empty(&self) -> bool {
        self.nodes[ANY_WORD].children.is_empty() && self.nodes[AT_START].children.is_empty()
    }

    pub(crate) fn apply(
        &self,
        logits: &mut [f32],
        history: &[i32],
        includes_start: bool,
        protected_token: i32,
    ) {
        let best = logits.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        if !best.is_finite() || logits.get(protected_token as usize) == Some(&best) {
            return;
        }

        let mut candidates = HashMap::new();
        let mut consider = |root, prefix: &[i32]| {
            if let Some(node) = self.follow(root, prefix) {
                let amount = if prefix.is_empty() {
                    START_BOOST
                } else {
                    CONTINUATION_BOOST
                };
                // Some models offer both a partial spelling and the rest of
                // the word. A uniform bonus leaves the shorter path ahead
                // even when its next token cannot complete the spelling.
                let can_finish = !prefix.is_empty()
                    && node
                        .children
                        .values()
                        .any(|&next| self.nodes[next].word_end);
                for (&token, &child) in &node.children {
                    let previous = candidates.entry(token).or_insert(0.0_f32);
                    let bonus = if can_finish && !self.nodes[child].word_end {
                        START_BOOST
                    } else {
                        amount
                    };
                    *previous = previous.max(bonus);
                }
            }
        };
        let first_suffix = history.len().saturating_sub(self.depth.saturating_sub(1));
        for start in first_suffix..=history.len() {
            consider(ANY_WORD, &history[start..]);
        }
        if includes_start && history.len() < self.depth {
            consider(AT_START, history);
        }
        for (token, amount) in candidates {
            if token == protected_token || Some(token) == self.space {
                continue;
            }
            if let Some(score) = logits.get_mut(token as usize) {
                if score.is_finite() && *score >= best - COMPETITIVE_GAP {
                    *score += amount;
                }
            }
        }
    }

    fn follow(&self, root: usize, prefix: &[i32]) -> Option<&Node> {
        let at = prefix.iter().try_fold(root, |at, token| {
            self.nodes[at].children.get(token).copied()
        })?;
        Some(&self.nodes[at])
    }
}

/// A decoder can emit the same spelling using different subword tokens. Add
/// transitions for every supported substring so each valid split can receive
/// a boost. Byte transitions also cover Whisper's split UTF-8 tokens.
pub(super) fn spelling_phrases<'a>(
    pieces: impl Iterator<Item = (i32, &'a [u8])>,
    phrases: &[String],
) -> TokenBias {
    let pieces: HashMap<_, _> = pieces
        .filter(|(_, bytes)| !bytes.is_empty())
        .map(|(id, bytes)| (bytes, id))
        .collect();
    let longest_piece = pieces.keys().map(|piece| piece.len()).max().unwrap_or(0);
    let mut trie = TokenBias::new();
    // SentencePiece may emit a standalone word boundary. Follow it as
    // context but never encourage the decoder to insert whitespace.
    trie.space = pieces.get(b" ".as_slice()).copied();
    let mut spelling = vec![HashMap::new(), HashMap::new()];
    let mut terminal = vec![false; spelling.len()];
    for phrase in phrases {
        let lower = phrase.to_lowercase();
        for variant in [phrase.as_str(), lower.as_str()] {
            let boundary = format!(" {variant}");
            for (text, root) in [(boundary.as_str(), ANY_WORD), (variant, AT_START)] {
                let text = text.as_bytes();
                let mut at = root;
                let mut positions = Vec::new();
                for (offset, &letter) in text.iter().enumerate() {
                    positions.push((offset, at));
                    if letter == b' ' {
                        trie.nodes[at].word_end = true;
                    }
                    if let Some(&child) = spelling[at].get(&letter) {
                        at = child;
                    } else {
                        let child = spelling.len();
                        spelling[at].insert(letter, child);
                        spelling.push(HashMap::new());
                        terminal.push(false);
                        trie.nodes.push(Node::default());
                        at = child;
                    }
                }
                positions.push((text.len(), at));
                terminal[at] = true;
                trie.nodes[at].word_end = true;
                for (index, &(start, node)) in positions.iter().enumerate() {
                    for &(end, child) in &positions[index + 1..] {
                        if end - start > longest_piece {
                            break;
                        }
                        if let Some(&token) = pieces.get(&text[start..end]) {
                            trie.nodes[node].children.insert(token, child);
                        }
                    }
                }
            }
        }
    }
    // Remove partial encodings that cannot lead to a full supported phrase.
    let mut depth = vec![0; trie.nodes.len()];
    for at in (0..trie.nodes.len()).rev() {
        trie.nodes[at].children.retain(|_, child| terminal[*child]);
        terminal[at] |= !trie.nodes[at].children.is_empty();
        depth[at] = trie.nodes[at]
            .children
            .values()
            .map(|&child| 1 + depth[child])
            .max()
            .unwrap_or(0);
    }
    trie.depth = depth[ANY_WORD].max(depth[AT_START]);
    trie
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finishing_a_word_wins_a_close_split_without_increasing_either_cap() {
        let pieces = [
            (1, b" Re".as_slice()),
            (2, b"d".as_slice()),
            (3, b"dfin".as_slice()),
            (4, b"fin".as_slice()),
            (5, b" Bay".as_slice()),
        ];
        let trie = spelling_phrases(pieces.into_iter(), &["Redfin Bay".into()]);
        let mut logits = [0., 0., 1., 0.5, 0., 0.];
        trie.apply(&mut logits, &[1], true, 6);
        assert_eq!(logits[2], 2.);
        assert_eq!(logits[3], 2.5);
        assert_eq!(logits[5], 0.);
        let mut far = [0., 0., 1., -5., 0., 0.];
        trie.apply(&mut far, &[1], true, 6);
        assert_eq!(far[3], -5.);
    }

    #[test]
    fn long_split_phrases_continue_only_after_their_full_prefix() {
        let pieces = [
            (1, b" a".as_slice()),
            (2, b"a".as_slice()),
            (3, b"z".as_slice()),
        ];
        let trie = spelling_phrases(pieces.into_iter(), &[format!("{}z", "a".repeat(30))]);
        let mut history = vec![1];
        history.extend([2; 29]);
        let mut logits = [1.0, 0.0, 0.0, 0.0];
        trie.apply(&mut logits, &history, false, 4);
        assert_eq!(logits[3], 2.0);
        history[4] = 9;
        logits[3] = 0.0;
        trie.apply(&mut logits, &history, false, 4);
        assert_eq!(logits[3], 0.0);
    }

    #[test]
    fn separate_word_boundaries_are_followed_without_boosting_whitespace() {
        let pieces = [
            (1, b" ".as_slice()),
            (2, b"red".as_slice()),
            (3, b"kite".as_slice()),
        ];
        let trie = spelling_phrases(pieces.into_iter(), &["red kite".into()]);
        let mut scores = [1.0, 0.0, 0.0, 0.0];
        trie.apply(&mut scores, &[9, 1, 2, 1], false, 4);
        assert_eq!(scores[3], 2.0);
        assert_eq!(scores[1], 0.0);
        let mut midword = [1.0, 0.0, 0.0, 0.0];
        trie.apply(&mut midword, &[9, 2, 1], false, 4);
        assert_eq!(midword[3], 0.0);
    }

    #[test]
    fn continuations_receive_one_bounded_boost_and_only_for_a_matching_suffix() {
        let mut trie = TokenBias::new();
        trie.insert(&[1, 2], false);
        trie.insert(&[2, 3], false);
        trie.insert(&[1, 2, 4], false);
        trie.insert(&[5, 2], false);
        let mut logits = [1.0, 0.2, 0.6, 0.0, 0.0, -8.0, -9.0];
        trie.apply(&mut logits, &[9, 1], false, 6);
        assert!((logits[1] - 1.2).abs() < f32::EPSILON * 2.0);
        assert_eq!(logits[2], 2.6);
        assert_eq!(logits[3], 0.0);
        assert_eq!(logits[5], -8.0);
    }

    #[test]
    fn start_only_tokens_and_blank_or_suppressed_candidates_are_preserved() {
        let mut trie = TokenBias::new();
        trie.insert(&[1, 2], true);
        trie.insert(&[3], false);
        let mut logits = [1.0, 0.2, 0.6, f32::NEG_INFINITY, 0.1];
        let original = logits;
        trie.apply(&mut logits, &[9], true, 4);
        assert_eq!(logits, original);
        trie.apply(&mut logits, &[1], true, 4);
        assert_eq!(logits[2], 2.6);
        assert_eq!(logits[3], f32::NEG_INFINITY);
        let mut blank = [0.2, 0.3, 0.0, 0.4, 1.0];
        let original = blank;
        trie.apply(&mut blank, &[], true, 4);
        assert_eq!(blank, original);
    }

    #[test]
    fn tokenizes_boundary_prefixed_phrases_and_skips_unknown_terms() {
        let vocab = ["<blk>", " al", "pha", " alpha", " bê", "ta", "alph"];
        let pieces = vocab
            .iter()
            .enumerate()
            .skip(1)
            .map(|(id, text)| (id as i32, text.as_bytes()));
        let trie = spelling_phrases(pieces, &["Alpha bêta".into(), "unknown".into()]);
        let complete = |prefix| trie.follow(ANY_WORD, prefix).unwrap();
        assert!(complete(&[]).children.contains_key(&3));
        assert_eq!(complete(&[]).children.len(), 2);
        assert!(complete(&[3, 4, 5]).children.is_empty());
        assert!(complete(&[1, 2]).children.contains_key(&4));

        let split_utf8 = [
            (1, b" \xc3".as_slice()),
            (2, b"\xa9".as_slice()),
            (3, b"cho".as_slice()),
        ];
        let trie = spelling_phrases(split_utf8.into_iter(), &["écho".into()]);
        assert!(trie
            .follow(ANY_WORD, &[1, 2])
            .unwrap()
            .children
            .contains_key(&3));
    }
}
