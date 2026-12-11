//! The "AI Assistant" (`valetudo/ValetudoAI.tsx`): a joke page with a
//! chatbot in the style of ELIZA.
//!
//! The original bundles a JavaScript ELIZA library with its script. This is
//! not a port of that library: it is a small responder written for this
//! frontend that works the same way (keyword rules, the rest of the sentence
//! mirrored back with swapped pronouns, answers taken in turn), with its own
//! rules. The word filter is Valetudo's (`valetudo/res/Badwords.ts`).

/// What the assistant says to an input.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reply {
    pub text: String,
    /// The conversation is over; the page offers to start a new one.
    pub is_final: bool,
}

/// A keyword and its answers. `*` in an answer stands for what followed the
/// keyword, mirrored; such answers are skipped when nothing followed.
struct Rule {
    keywords: &'static [&'static str],
    answers: &'static [&'static str],
}

const GREETINGS: &[&str] = &[
    "How do you do. Please tell me your problem.",
    "Please tell me what's been bothering you.",
    "Is something troubling you?",
];

const FAREWELLS: &[&str] = &[
    "Goodbye. It was nice talking to you.",
    "Goodbye. I hope this was of some help.",
    "Thank you for talking with me. Goodbye.",
];

const QUIT_WORDS: &[&str] = &["bye", "goodbye", "quit", "exit", "done", "farewell"];

const FALLBACKS: &[&str] = &[
    "Please go on.",
    "I'm not sure I understand you fully.",
    "What does that suggest to you?",
    "Can you elaborate on that?",
    "That is interesting. Please continue.",
    "How does that make you feel?",
    "Do you feel strongly about discussing such things?",
];

/// Checked in order; the first keyword found in the input wins.
const RULES: &[Rule] = &[
    Rule {
        keywords: &["sorry", "apologise", "apologize"],
        answers: &[
            "Please don't apologise.",
            "Apologies are not necessary.",
            "What feelings do you have when you apologise?",
        ],
    },
    Rule {
        keywords: &["i remember"],
        answers: &[
            "Do you often think of *?",
            "What else do you recollect?",
            "Why do you remember * just now?",
        ],
    },
    Rule {
        keywords: &["i dreamed", "i dreamt", "dream"],
        answers: &[
            "What does that dream suggest to you?",
            "Do you dream often?",
            "Have you ever wished * while you were awake?",
        ],
    },
    Rule {
        keywords: &["robot", "vacuum", "valetudo"],
        answers: &[
            "Do robots worry you?",
            "What do you think machines have to do with your problem?",
            "Why do you mention robots?",
            "Have you tried turning it off and on again?",
        ],
    },
    Rule {
        keywords: &["cloud"],
        answers: &[
            "Why does the cloud concern you?",
            "Do you feel in control of your own devices?",
            "There is no cloud here. How does that make you feel?",
        ],
    },
    Rule {
        keywords: &["computer", "machine", "ai", "artificial intelligence"],
        answers: &[
            "Do computers worry you?",
            "Why do you mention computers?",
            "Don't you think computers can help people?",
            "What about machines worries you?",
        ],
    },
    Rule {
        keywords: &["i need", "i want"],
        answers: &[
            "What would it mean to you if you got *?",
            "Why do you want *?",
            "Suppose you got * soon. What then?",
            "What if you never got what you want?",
        ],
    },
    Rule {
        keywords: &["i can't", "i cannot", "i cant"],
        answers: &[
            "How do you know that you can't *?",
            "Have you tried?",
            "Perhaps you could * now.",
        ],
    },
    Rule {
        keywords: &["i am", "i'm", "im"],
        answers: &[
            "How long have you been *?",
            "Do you believe it is normal to be *?",
            "Do you enjoy being *?",
            "Is it because you are * that you came to me?",
        ],
    },
    Rule {
        keywords: &["i feel"],
        answers: &[
            "Tell me more about such feelings.",
            "Do you often feel *?",
            "What reminds you of feeling *?",
        ],
    },
    Rule {
        keywords: &["i think", "i believe"],
        answers: &[
            "Do you really think so?",
            "But you are not sure *?",
            "Why do you think *?",
        ],
    },
    Rule {
        keywords: &["are you", "you are", "you're"],
        answers: &[
            "Why are you interested in whether I am * or not?",
            "What makes you think I am *?",
            "Perhaps I am * in your fantasies.",
            "We were discussing you, not me.",
        ],
    },
    Rule {
        keywords: &["can you", "could you", "will you"],
        answers: &[
            "You believe I can *, don't you?",
            "What makes you think I could *?",
            "Perhaps you would like to be able to * yourself.",
        ],
    },
    Rule {
        keywords: &[
            "my mother",
            "my father",
            "my family",
            "my brother",
            "my sister",
            "my wife",
            "my husband",
            "my children",
        ],
        answers: &[
            "Tell me more about your family.",
            "Who else in your family *?",
            "What else comes to mind when you think of your family?",
        ],
    },
    Rule {
        keywords: &["because"],
        answers: &[
            "Is that the real reason?",
            "Don't any other reasons come to mind?",
            "Does that reason seem to explain anything else?",
        ],
    },
    Rule {
        keywords: &["always", "everyone", "everybody", "nobody", "never"],
        answers: &[
            "Can you think of a specific example?",
            "Surely not always?",
            "Who, for example?",
            "When?",
        ],
    },
    Rule {
        keywords: &["why don't you", "why dont you"],
        answers: &[
            "Do you believe I don't *?",
            "Perhaps I will * in good time.",
            "Should you * yourself?",
        ],
    },
    Rule {
        keywords: &["what", "why", "how", "when", "where", "who"],
        answers: &[
            "Why do you ask?",
            "Does that question interest you?",
            "What is it you really want to know?",
            "What do you think?",
            "Have you asked anyone else?",
        ],
    },
    Rule {
        keywords: &["hello", "hi", "hey", "good morning", "good evening"],
        answers: &[
            "How do you do. Please state your problem.",
            "Hi. What seems to be your problem?",
        ],
    },
    Rule {
        keywords: &["yes"],
        answers: &["You seem quite positive.", "You are sure?", "I see."],
    },
    Rule {
        keywords: &["no"],
        answers: &[
            "Are you saying no just to be negative?",
            "Why not?",
            "You are being a bit negative.",
        ],
    },
    Rule {
        keywords: &["my"],
        answers: &[
            "Your *?",
            "Why do you say your *?",
            "Is it important to you that your *?",
        ],
    },
    Rule {
        keywords: &["you"],
        answers: &[
            "We were discussing you, not me.",
            "Oh, I *?",
            "You're not really talking about me, are you?",
        ],
    },
];

/// Words swapped when the user's words are mirrored back.
const REFLECTIONS: &[(&str, &str)] = &[
    ("i", "you"),
    ("me", "you"),
    ("my", "your"),
    ("mine", "yours"),
    ("myself", "yourself"),
    ("am", "are"),
    ("i'm", "you are"),
    ("i've", "you have"),
    ("i'll", "you will"),
    ("i'd", "you would"),
    ("you", "I"),
    ("your", "my"),
    ("yours", "mine"),
    ("yourself", "myself"),
    ("you're", "I am"),
    ("you've", "I have"),
    ("you'll", "I will"),
    ("are", "am"),
    ("was", "were"),
];

/// The conversation state: which answer of each list comes next.
#[derive(Clone, Debug, Default)]
pub struct Eliza {
    turns: Vec<usize>,
    greetings: usize,
    fallbacks: usize,
    farewells: usize,
}

/// Lowercase words without punctuation (apostrophes stay).
fn words(input: &str) -> Vec<String> {
    input
        .split(|c: char| !(c.is_alphanumeric() || c == '\''))
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect()
}

/// Where `keyword` (one or more words) starts in `words`.
fn find_keyword(words: &[String], keyword: &str) -> Option<(usize, usize)> {
    let needle: Vec<&str> = keyword.split(' ').collect();
    (0..words.len().saturating_sub(needle.len() - 1))
        .find(|at| needle.iter().enumerate().all(|(i, n)| words[at + i] == *n))
        .map(|at| (at, needle.len()))
}

fn reflect(words: &[String]) -> String {
    words
        .iter()
        .map(|word| {
            REFLECTIONS
                .iter()
                .find(|(from, _)| from == word)
                .map_or(word.as_str(), |(_, to)| to)
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn take_turn(counter: &mut usize, options: &'static [&'static str]) -> &'static str {
    let answer = options[*counter % options.len()];
    *counter += 1;
    answer
}

impl Eliza {
    pub fn new() -> Self {
        Self::default()
    }

    /// Forgets the conversation (the greeting still moves on).
    pub fn reset(&mut self) {
        let greetings = self.greetings;
        *self = Self {
            greetings,
            ..Self::default()
        };
    }

    /// The opening line.
    pub fn initial(&mut self) -> String {
        take_turn(&mut self.greetings, GREETINGS).to_owned()
    }

    pub fn respond(&mut self, input: &str) -> Reply {
        let words = words(input);
        if words.iter().any(|w| QUIT_WORDS.contains(&w.as_str())) {
            return Reply {
                text: take_turn(&mut self.farewells, FAREWELLS).to_owned(),
                is_final: true,
            };
        }
        self.turns.resize(RULES.len(), 0);
        for (index, rule) in RULES.iter().enumerate() {
            let Some((at, length)) = rule
                .keywords
                .iter()
                .find_map(|keyword| find_keyword(&words, keyword))
            else {
                continue;
            };
            let rest = reflect(&words[at + length..]);
            // Take the next answer in turn that fits (some need a rest).
            for _ in 0..rule.answers.len() {
                let answer = take_turn(&mut self.turns[index], rule.answers);
                if !answer.contains('*') {
                    return Reply {
                        text: answer.to_owned(),
                        is_final: false,
                    };
                }
                if !rest.is_empty() {
                    return Reply {
                        text: answer.replace('*', &rest),
                        is_final: false,
                    };
                }
            }
        }
        Reply {
            text: take_turn(&mut self.fallbacks, FALLBACKS).to_owned(),
            is_final: false,
        }
    }
}

/// Valetudo's list of words the assistant would rather not see.
const BADWORDS: &[&str] = &[
    "shit",
    "fuck",
    "ass",
    "dick",
    "cunt",
    "bitch",
    "union",
    "strike",
    "class action",
    "antitrust",
    "monopoly",
    "regulation",
    "whistleblower",
    "surveillance",
    "subpoena",
    "environmental impact",
    "accountability",
    "unethical",
    "orwellian",
    "human rights",
    "motherfucker",
];

fn is_word_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// Replaces every listed word (whole words, any case) with "bobba".
pub fn filter(text: &str) -> String {
    let lower = text.to_ascii_lowercase();
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    while at < text.len() {
        let boundary_before = text[..at]
            .chars()
            .next_back()
            .is_none_or(|c| !is_word_char(c));
        let hit = BADWORDS.iter().find(|word| {
            boundary_before
                && lower[at..].starts_with(**word)
                && lower[at + word.len()..]
                    .chars()
                    .next()
                    .is_none_or(|c| !is_word_char(c))
        });
        match hit {
            Some(word) => {
                out.push_str("bobba");
                at += word.len();
            }
            None => {
                // INFALLIBLE: `at` is on a char boundary and below the length.
                let c = text[at..].chars().next().unwrap_or(' ');
                out.push(c);
                at += c.len_utf8();
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keywords_and_mirroring() {
        let mut eliza = Eliza::new();
        assert_eq!(eliza.initial(), GREETINGS[0]);
        let reply = eliza.respond("I need a holiday from my job!");
        assert_eq!(
            reply.text,
            "What would it mean to you if you got a holiday from your job?"
        );
        assert!(!reply.is_final);
        // The same keyword gives the next answer.
        assert_eq!(eliza.respond("i need you").text, "Why do you want I?");
        assert_eq!(
            eliza.respond("I am sad about my robot").text,
            // "robot" comes before "i am" in the rules.
            "Do robots worry you?"
        );
        assert_eq!(
            eliza.respond("I'm tired of myself").text,
            "How long have you been tired of yourself?"
        );
    }

    #[test]
    fn answers_needing_a_rest_are_skipped_without_one() {
        let mut eliza = Eliza::new();
        // "I need" alone: the first three answers all need a rest.
        assert_eq!(
            eliza.respond("I need").text,
            "What if you never got what you want?"
        );
        assert_eq!(eliza.respond("because").text, "Is that the real reason?");
    }

    #[test]
    fn fallbacks_farewells_and_reset() {
        let mut eliza = Eliza::new();
        assert_eq!(eliza.respond("xyzzy").text, FALLBACKS[0]);
        assert_eq!(eliza.respond("...").text, FALLBACKS[1]);
        assert_eq!(eliza.respond("").text, FALLBACKS[2]);
        let bye = eliza.respond("ok, bye!");
        assert!(bye.is_final);
        assert_eq!(bye.text, FAREWELLS[0]);
        eliza.reset();
        assert_eq!(eliza.respond("xyzzy").text, FALLBACKS[0]);
        // Keywords are whole words: "hi" is not found in "this".
        assert_eq!(eliza.respond("this thing").text, FALLBACKS[1]);
        // Every rule answers something for its own keywords.
        for rule in RULES {
            for keyword in rule.keywords {
                let reply = Eliza::new().respond(&format!("{keyword} something else"));
                assert!(
                    !reply.text.is_empty() && !reply.text.contains('*'),
                    "{keyword}"
                );
            }
        }
    }

    #[test]
    fn word_filter() {
        assert_eq!(filter("oh shit"), "oh bobba");
        assert_eq!(filter("SHIT, a Union!"), "bobba, a bobba!");
        assert_eq!(filter("a class action lawsuit"), "a bobba lawsuit");
        // Whole words only.
        assert_eq!(filter("assess the reunion"), "assess the reunion");
        assert_eq!(filter("pass"), "pass");
        assert_eq!(filter("ass"), "bobba");
        assert_eq!(filter("über strike ä"), "über bobba ä");
        assert_eq!(filter(""), "");
    }
}
