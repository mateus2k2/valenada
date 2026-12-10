//! Human readable identifiers ("DaringLightAardvark") derived from a seed.
//!
//! This is a port of the `zoo-ids` npm package (version 2.0.7), restricted to
//! the options Valetudo uses: two adjectives, no delimiter, title case. For the
//! same seed it yields the same id as the JavaScript package. The word lists in
//! `res/zoo_ids_*.txt` are taken from that package.
//!
//! zoo-ids is Copyright (c) Bryan Lee and published under the ISC License:
//!
//! Permission to use, copy, modify, and/or distribute this software for any
//! purpose with or without fee is hereby granted, provided that the above
//! copyright notice and this permission notice appear in all copies.
//!
//! THE SOFTWARE IS PROVIDED "AS IS" AND THE AUTHOR DISCLAIMS ALL WARRANTIES
//! WITH REGARD TO THIS SOFTWARE INCLUDING ALL IMPLIED WARRANTIES OF
//! MERCHANTABILITY AND FITNESS. IN NO EVENT SHALL THE AUTHOR BE LIABLE FOR ANY
//! SPECIAL, DIRECT, INDIRECT, OR CONSEQUENTIAL DAMAGES OR ANY DAMAGES
//! WHATSOEVER RESULTING FROM LOSS OF USE, DATA OR PROFITS, WHETHER IN AN ACTION
//! OF CONTRACT, NEGLIGENCE OR OTHER TORTIOUS ACTION, ARISING OUT OF OR IN
//! CONNECTION WITH THE USE OR PERFORMANCE OF THIS SOFTWARE.
//!
//! Its random number generator is Alea with the Mash hash, by Johannes Baagøe
//! (2010).

const ADJECTIVES: &str = include_str!("../res/zoo_ids_adjectives.txt");
const ANIMALS: &str = include_str!("../res/zoo_ids_animals.txt");

const TWO_POW_32: f64 = 4_294_967_296.0;
const TWO_POW_MINUS_32: f64 = 2.328_306_436_538_696_3e-10;

/// JavaScript's `x >>> 0` for a finite number.
fn to_uint32(x: f64) -> f64 {
    x.trunc().rem_euclid(TWO_POW_32)
}

/// The Mash string hash. It carries state from one call to the next.
struct Mash {
    n: f64,
}

impl Mash {
    fn new() -> Self {
        Self {
            n: f64::from(0xefc8_249d_u32),
        }
    }

    fn hash(&mut self, data: &str) -> f64 {
        // JavaScript strings are UTF-16, and the hash walks their code units.
        for unit in data.encode_utf16() {
            self.n += f64::from(unit);
            let mut h = 0.025_196_032_824_169_38 * self.n;
            self.n = to_uint32(h);
            h -= self.n;
            h *= self.n;
            self.n = to_uint32(h);
            h -= self.n;
            self.n += h * TWO_POW_32;
        }
        to_uint32(self.n) * TWO_POW_MINUS_32
    }
}

/// The Alea generator, seeded with one string.
struct Alea {
    s0: f64,
    s1: f64,
    s2: f64,
    c: f64,
}

impl Alea {
    fn new(seed: &str) -> Self {
        let mut mash = Mash::new();
        let mut state = [mash.hash(" "), mash.hash(" "), mash.hash(" ")];
        for s in &mut state {
            *s -= mash.hash(seed);
            if *s < 0.0 {
                *s += 1.0;
            }
        }
        let [s0, s1, s2] = state;
        Self { s0, s1, s2, c: 1.0 }
    }

    /// The next number in `[0, 1)`.
    fn next(&mut self) -> f64 {
        let t = 2_091_639.0 * self.s0 + self.c * TWO_POW_MINUS_32;
        self.s0 = self.s1;
        self.s1 = self.s2;
        // `t | 0`: t is positive and far below 2^31, so truncating is enough.
        self.c = t.trunc();
        self.s2 = t - self.c;
        self.s2
    }
}

fn pick<'a>(generator: &mut Alea, words: &'a str) -> &'a str {
    let count = words.lines().count();
    let index = ((generator.next() * count as f64).floor() as usize).min(count.saturating_sub(1));
    words.lines().nth(index).unwrap_or_default()
}

/// Upper-cases the first letter of each hyphen-separated part and joins them.
fn title_case(word: &str) -> String {
    word.split('-')
        .map(|part| {
            let mut chars = part.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().chain(chars).collect::<String>(),
                None => String::new(),
            }
        })
        .collect()
}

/// `zooIDs.generateId(seed)` with the package's default options.
pub fn generate_id(seed: &str) -> String {
    let mut generator = Alea::new(seed);
    let mut id = String::new();
    for _ in 0..2 {
        id.push_str(&title_case(pick(&mut generator, ADJECTIVES)));
    }
    id.push_str(&title_case(pick(&mut generator, ANIMALS)));
    id
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Produced by the real package: `require("zoo-ids").generateId(seed)`.
    const VECTORS: &[(&str, &str)] = &[
        ("", "DaringLightAardvark"),
        ("a", "ImpressionableFlashyGuanaco"),
        ("TestRobot", "MassiveImpossibleCoyote"),
        (
            "be5f1ffc-c150-4785-9ebb-08fcfe90c933",
            "SlimQualifiedWolverine",
        ),
        (
            "00000000-0000-0000-0000-000000000000",
            "LimitedExtraLargeOstrich",
        ),
        (
            "ffffffff-ffff-ffff-ffff-ffffffffffff",
            "FittingDistantMallard",
        ),
        ("Grüße", "WholeDaringKingfisher"),
        ("日本語", "PepperyTrueBeaver"),
        ("😀 robot", "ProductiveInternalToad"),
        ("0", "OrangeStraightChamois"),
        ("1", "MediumClosedKangaroo"),
        (" ", "WarmHuskyRabbit"),
        ("valetudo", "KookyIroncladReindeer"),
        (
            "29e6fbf0-ed99-5d94-89f0-bebef8e264fd",
            "ClassicSleepyBaboon",
        ),
        (
            "5a0d7fb6-2321-51a5-b800-6887b35c1e56",
            "ValuableSardonicTapir",
        ),
        ("511e8463-eb4a-59cb-a537-57dbc37d13d4", "HonoredTimelySwan"),
        (
            "839fd057-98f9-598b-86c0-aa4298d5ad5d",
            "ExoticVoluminousGrouse",
        ),
        (
            "1a0b1312-3ef6-5247-a485-f79c6cb25182",
            "TartInternationalRabbit",
        ),
        ("03e5be29-780b-51bc-9666-1fb1377701ca", "PerfectFlimsyFrog"),
        (
            "29a65728-e84a-5957-9751-1e16425cf425",
            "MiserlyIndelibleTurkey",
        ),
        (
            "d4330313-3e46-5d14-91c2-e70ede5998bf",
            "IgnorantOutlandishStinkbug",
        ),
        ("66d71f33-2d69-53c5-a489-213e1f165f71", "OvalUnknownFinch"),
        (
            "a7d4adfd-09d3-5889-9a4f-9dff6b31a56e",
            "RottenGargantuanDog",
        ),
        (
            "e90cbd89-33b5-5f6f-ab92-3d4227c1b5b5",
            "OutgoingSturdySalmon",
        ),
        (
            "585b5d14-0abf-55a0-bfff-fe7b4a583854",
            "PossibleSwelteringBoar",
        ),
        (
            "40b6060c-e652-56ed-b4bf-214bba66f8fd",
            "WastefulElaborateGull",
        ),
        ("80a03f5d-17d3-5450-bfec-37877f6a989e", "KookyThisLeopard"),
    ];

    #[test]
    fn matches_the_javascript_package() {
        for (seed, expected) in VECTORS {
            assert_eq!(generate_id(seed), *expected, "seed {seed:?}");
        }
    }

    #[test]
    fn word_lists_are_complete() {
        assert_eq!(ADJECTIVES.lines().count(), 1347);
        assert_eq!(ANIMALS.lines().count(), 221);
    }

    #[test]
    fn hyphenated_words_are_joined_in_title_case() {
        assert_eq!(title_case("extra-large"), "ExtraLarge");
        assert_eq!(title_case("able"), "Able");
    }
}
