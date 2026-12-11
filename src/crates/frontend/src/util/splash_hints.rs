//! The "loading hints" the splash screen cycles through
//! (`components/ValetudoSplash.tsx`).

/// The first hint appears after this long, so that a quick start shows none.
pub const FIRST_HINT_DELAY_MS: u64 = 500;
/// Each hint stays this long.
pub const HINT_INTERVAL_MS: u64 = 3000;

pub const HINTS: [&str; 9] = [
    "Known to the State of California",
    "Node Graph out of Date. Rebuilding...",
    "Compiling Shaders (2,845 / 3,492)...",
    "Move your mouse as randomly as possible",
    "!ban 2y",
    "> You know, in Metal Gear Solid 2 they predicted all this",
    "Calibrating Voight-Kampff Empathy Matrix...",
    "Remember: Turn off your robot before 2038-01-19T03:14:07Z",
    "Reducing sinusoidal repleneration...",
];

/// Deals the hints in random order: every hint once before any repeats, and
/// never the same one twice in a row.
#[derive(Clone, Debug, Default)]
pub struct HintDeck {
    /// The hints still to come; the next one is at the end.
    remaining: Vec<&'static str>,
}

impl HintDeck {
    /// The next hint. `random` yields numbers in `[0, 1)`, like
    /// `Math.random`.
    pub fn next(
        &mut self,
        previous: Option<&str>,
        mut random: impl FnMut() -> f64,
    ) -> &'static str {
        if self.remaining.is_empty() {
            let mut hints = HINTS.to_vec();
            // Fisher-Yates.
            for i in (1..hints.len()).rev() {
                let swap = ((random() * (i + 1) as f64) as usize).min(i);
                hints.swap(i, swap);
            }
            // A new round must not start with the hint the last one ended
            // on. (The original reshuffles until it does not; moving it to
            // the far end cannot loop forever on an unlucky random source.)
            let last = hints.len() - 1;
            if hints[last] == previous.unwrap_or_default() {
                hints.swap(0, last);
            }
            self.remaining = hints;
        }
        // INFALLIBLE: the deck was just refilled if it was empty.
        self.remaining.pop().unwrap_or(HINTS[0])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A small deterministic generator (an LCG), good enough to shuffle.
    fn generator(mut state: u64) -> impl FnMut() -> f64 {
        move || {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (state >> 11) as f64 / (1u64 << 53) as f64
        }
    }

    #[test]
    fn every_hint_comes_once_per_round() {
        let mut random = generator(7);
        let mut deck = HintDeck::default();
        let mut previous = None;
        for _round in 0..5 {
            let mut seen = Vec::new();
            for _ in 0..HINTS.len() {
                let hint = deck.next(previous, &mut random);
                assert_ne!(Some(hint), previous, "no hint twice in a row");
                assert!(!seen.contains(&hint));
                seen.push(hint);
                previous = Some(hint);
            }
            assert_eq!(seen.len(), HINTS.len());
        }
    }

    #[test]
    fn order_depends_on_the_random_source() {
        let deal = |seed| {
            let mut random = generator(seed);
            let mut deck = HintDeck::default();
            (0..HINTS.len())
                .map(|_| deck.next(None, &mut random))
                .collect::<Vec<_>>()
        };
        assert_ne!(deal(1), deal(2));
        assert_eq!(deal(3), deal(3));
        // A source stuck at its extremes still terminates and deals all.
        let mut deck = HintDeck::default();
        let mut all: Vec<_> = (0..HINTS.len())
            .map(|_| deck.next(None, || 0.999_999))
            .collect();
        all.sort_unstable();
        let mut expected = HINTS.to_vec();
        expected.sort_unstable();
        assert_eq!(all, expected);
    }
}
