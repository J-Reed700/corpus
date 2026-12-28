//! A made-up library: the same text for the same position on every machine,
//! with word frequencies skewed the way real text is, so keyword search has
//! both common and rare words to look up.

/// Distinct words the text draws from.
const VOCABULARY: u64 = 20_000;
const SECTIONS: usize = 6;
const SECTION_WORDS: usize = 180;
const SENTENCE_WORDS: usize = 14;
const SYLLABLES: [&str; 16] = [
    "ba", "ce", "di", "fo", "gu", "ha", "ki", "lo", "mu", "ne", "pi", "ra", "so", "tu", "ve", "zo",
];

/// SplitMix64: a small generator whose sequence never changes with a
/// dependency's version, which keeps two runs months apart comparable.
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// A word's rank, drawn so that rank `r` is about `1/r` as likely as the
    /// most common word (Zipf's law).
    fn rank(&mut self) -> u64 {
        let unit = (self.next() >> 11) as f64 / (1u64 << 53) as f64;
        (VOCABULARY as f64).powf(unit) as u64
    }
}

/// The word at `rank`, spelled from syllables so the tokenizer and stemmer
/// see something word-shaped.
fn word(rank: u64) -> String {
    let mut spelled = String::new();
    let mut left = rank;
    loop {
        let syllable = usize::try_from(left % SYLLABLES.len() as u64).unwrap_or(0);
        spelled.push_str(SYLLABLES.get(syllable).copied().unwrap_or("na"));
        left /= SYLLABLES.len() as u64;
        if left == 0 {
            return spelled;
        }
    }
}

fn words(random: &mut Random, count: usize) -> Vec<String> {
    (0..count).map(|_| word(random.rank())).collect()
}

/// The Markdown note at `position`: a title and six sections, about 1,100
/// words, which the app's own splitter cuts into passages.
pub fn note(position: usize) -> String {
    let mut random = Random(position as u64);
    let mut text = format!("# {} {position}\n", words(&mut random, 3).join(" "));
    for _ in 0..SECTIONS {
        text.push_str(&format!("\n## {}\n\n", words(&mut random, 3).join(" ")));
        for sentence in words(&mut random, SECTION_WORDS).chunks(SENTENCE_WORDS) {
            text.push_str(&sentence.join(" "));
            text.push_str(". ");
        }
        text.push('\n');
    }
    text
}

/// The query at `position`: three words, a different set for every position
/// so no cache answers it. Its seed is far from any note's.
pub fn query(position: usize) -> String {
    words(&mut Random(u64::MAX - position as u64), 3).join(" ")
}
