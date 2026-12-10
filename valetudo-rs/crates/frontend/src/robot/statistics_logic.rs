//! Total statistics without the browser: the order of the cards, the
//! achievements and how their medals look (`robot/TotalStatistics.tsx`,
//! `robot/res/StatisticsAchievements.ts`).

use crate::api::types::{ValetudoDataPoint, ValetudoDataPointType};

/// Something to be proud of. `value` is in the unit of its statistic:
/// cm², seconds or a count.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Achievement {
    pub value: f64,
    pub title: &'static str,
    pub description: &'static str,
}

const fn achievement(value: f64, title: &'static str, description: &'static str) -> Achievement {
    Achievement {
        value,
        title,
        description,
    }
}

/// The side of a map in cm: `units` per axis, one unit being an inch.
const fn engine_map_area(units: f64) -> f64 {
    (units * 2.54) * (units * 2.54)
}

const DAY: f64 = 24.0 * 60.0 * 60.0;

/// From the liftoff of Apollo 11 (1969-07-16 13:32 UTC) to the first step on
/// the moon (1969-07-21 02:56 UTC), in seconds.
const APOLLO_11: f64 = 4.0 * DAY + (13.0 * 60.0 + 24.0) * 60.0;

const AREA: [Achievement; 10] = [
    achievement(25_690_000_000_000.0, "Saarland", "Ei jo."),
    achievement(
        engine_map_area(32768.0),
        "Source Map",
        "You've cleaned more than the maximum playable area of a full Source Engine (Half-Life 2) map",
    ),
    achievement(
        500_000_000.0,
        "Leipziger Messe",
        "You've cleaned more than the whole CCCongress: Leipziger Messe",
    ),
    achievement(
        engine_map_area(8192.0),
        "GoldSrc Map",
        "You've cleaned more than the maximum playable area of a full GoldSrc (Half-Life 1) map",
    ),
    achievement(
        360_000_000.0,
        "CCH (Again)",
        "You've cleaned more than the whole CCCongress: Congress Center Hamburg (post 2022)",
    ),
    achievement(
        240_000_000.0,
        "CCH",
        "You've cleaned more than the whole CCCongress: Congress Center Hamburg (pre 2021)",
    ),
    achievement(
        100_000_000.0,
        "bcc",
        "You've cleaned more than the whole CCCongress: bcc Berlin Congress Center",
    ),
    achievement(
        1_620_000.0,
        "Sports",
        "You've cleaned more than an entire volleyball court",
    ),
    achievement(
        700_000.0,
        "Breathe",
        "You've cleaned more than the approximate surface area of a human lung",
    ),
    achievement(
        10_000.0,
        "Metric",
        "You've cleaned more than the area of an entire A0 paper",
    ),
];

const TIME: [Achievement; 6] = [
    achievement(
        1.67e34 * 365.25 * DAY,
        "Proton Decay",
        "50% of all matter in the universe might've already decayed into energy",
    ),
    achievement(
        30.0 * DAY,
        "Subscription",
        "One entire month of continuous cleaning",
    ),
    achievement(
        7.0 * DAY,
        "A week",
        "More than an entire week of continuous cleaning",
    ),
    achievement(
        APOLLO_11,
        "Desolation",
        "More than the time it took the Apollo 11 mission from liftoff to man setting foot on the moon",
    ),
    achievement(DAY, "A day", "More than an entire day of continuous cleaning"),
    achievement(
        60.0 * 60.0,
        "An hour",
        "More than an entire hour of continuous cleaning",
    ),
];

const COUNT: [Achievement; 9] = [
    achievement(
        6.022_140_76e23,
        "1 Mole",
        "The SI base unit for \"amount of substance\"",
    ),
    achievement(1337.0, "1337", "r0b0t v4cuum h4x0r"),
    achievement(1024.0, "2^10", "The true size of 1k"),
    achievement(1000.0, "1k", "1000 cleanups"),
    achievement(512.0, "1 Block", "Make sure to align your partitions"),
    achievement(365.0, "Daily Driver", "One year of daily cleanups"),
    achievement(
        256.0,
        "1 byte",
        "The cleanup count has exceeded the limit of what can be stored in a single byte",
    ),
    achievement(
        64.0,
        "Y2K38 Compliant",
        "Enough bits to survive the next extinction event",
    ),
    achievement(
        10.0,
        "Baby steps",
        "Your robot has done its first 10 cleanups",
    ),
];

/// The achievements of a statistic, hardest first.
pub fn achievements(type_: ValetudoDataPointType) -> &'static [Achievement] {
    match type_ {
        ValetudoDataPointType::Area => &AREA,
        ValetudoDataPointType::Time => &TIME,
        ValetudoDataPointType::Count => &COUNT,
    }
}

/// The hardest achievement a value has reached.
pub fn most_recent_achievement(
    type_: ValetudoDataPointType,
    value: f64,
) -> Option<&'static Achievement> {
    achievements(type_).iter().find(|a| value >= a.value)
}

/// One medal of the achievement overview.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OverviewEntry {
    /// What to show: the achievement, or a "?" stand-in for one that has
    /// not been reached (it keeps the value).
    pub achievement: Achievement,
    pub achieved: bool,
}

/// All achievements of a statistic, easiest first, with the ones not
/// reached yet kept secret.
pub fn achievement_overview(type_: ValetudoDataPointType, value: f64) -> Vec<OverviewEntry> {
    achievements(type_)
        .iter()
        .rev()
        .map(|a| {
            let achieved = value >= a.value;
            OverviewEntry {
                achievement: if achieved {
                    *a
                } else {
                    achievement(a.value, "?", "Not yet achieved")
                },
                achieved,
            }
        })
        .collect()
}

/// Sorts the statistics the way the page lists them: time, area, count.
pub fn sort_statistics(statistics: &mut [ValetudoDataPoint]) {
    statistics.sort_by_key(|s| match s.type_ {
        ValetudoDataPointType::Time => 1,
        ValetudoDataPointType::Area => 2,
        ValetudoDataPointType::Count => 3,
    });
}

/// Font size and baseline of a medal's title (in the medal's 100x120
/// coordinates): long titles are set smaller to fit.
pub fn award_title_layout(title: &str) -> (f64, f64) {
    match title.chars().count() {
        14.. => (8.0, 52.5),
        12.. => (10.0, 53.0),
        10.. => (12.0, 53.5),
        _ => (14.0, 54.0),
    }
}

/// The colours of a medal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AwardColors {
    pub foreground: String,
    pub text: String,
    pub background: String,
    /// Achieved medals have the blue ribbon, others the grey one.
    pub achieved: bool,
}

const AWARD_FOREGROUND: &str = "#ffb922";
const AWARD_BACKGROUND: &str = "#002990";

/// Gold on blue for an achieved medal (toned down in the dark theme), dark
/// greys otherwise.
pub fn award_colors(achieved: bool, dark: bool) -> AwardColors {
    if !achieved {
        return AwardColors {
            foreground: "#191919".into(),
            text: "#191919".into(),
            background: "#333333".into(),
            achieved,
        };
    }
    if dark {
        AwardColors {
            foreground: adjust_hex_color_brightness(AWARD_FOREGROUND, -20.0),
            text: adjust_hex_color_brightness(AWARD_FOREGROUND, -5.0),
            background: adjust_hex_color_brightness(AWARD_BACKGROUND, -20.0),
            achieved,
        }
    } else {
        AwardColors {
            foreground: AWARD_FOREGROUND.into(),
            text: AWARD_FOREGROUND.into(),
            background: AWARD_BACKGROUND.into(),
            achieved,
        }
    }
}

/// Makes a `#rrggbb` (or `#rgb`) colour brighter or darker by a percentage
/// (`adjustHexColorBrightness` of the original's `utils.ts`). Anything that
/// is not a hex colour comes back unchanged.
pub fn adjust_hex_color_brightness(hex: &str, percent: f64) -> String {
    let digits = hex.trim().trim_start_matches('#');
    let digits: String = if digits.len() == 3 {
        digits.chars().flat_map(|c| [c, c]).collect()
    } else {
        digits.to_owned()
    };
    let channel = |index: usize| {
        digits
            .get(index * 2..index * 2 + 2)
            .and_then(|pair| u8::from_str_radix(pair, 16).ok())
    };
    let (Some(r), Some(g), Some(b)) = (channel(0), channel(1), channel(2)) else {
        return hex.to_owned();
    };
    let factor = (100.0 + percent) / 100.0;
    // JavaScript's Math.round: halves round up.
    let scale = |c: u8| ((f64::from(c) * factor).clamp(0.0, 255.0) + 0.5).floor() as u8;
    format!("#{:02X}{:02X}{:02X}", scale(r), scale(g), scale(b))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ValetudoDataPointType::{Area, Count, Time};

    #[test]
    fn achievements_are_sorted_hardest_first() {
        for type_ in [Area, Time, Count] {
            let list = achievements(type_);
            assert!(
                list.windows(2).all(|w| w[0].value > w[1].value),
                "{type_:?}"
            );
            assert!(list
                .iter()
                .all(|a| !a.title.is_empty() && !a.description.is_empty()));
        }
        assert_eq!(achievements(Area).len(), 10);
        assert_eq!(achievements(Time).len(), 6);
        assert_eq!(achievements(Count).len(), 9);
    }

    #[test]
    fn computed_values_match_the_original() {
        // Math.pow(32768 * 2.54, 2) and Math.pow(8192 * 2.54, 2).
        assert!((achievements(Area)[1].value - 6_927_352_751.718_4).abs() < 1e-3);
        assert!((achievements(Area)[3].value - 432_959_546.982_4).abs() < 1e-3);
        // Date arithmetic of the Apollo 11 entry.
        assert_eq!(achievements(Time)[3].value, 393_840.0);
        assert_eq!(achievements(Time)[1].value, 2_592_000.0);
    }

    #[test]
    fn most_recent() {
        assert_eq!(most_recent_achievement(Count, 9.0), None);
        assert_eq!(
            most_recent_achievement(Count, 10.0).map(|a| a.title),
            Some("Baby steps")
        );
        assert_eq!(
            most_recent_achievement(Count, 1023.0).map(|a| a.title),
            Some("1k")
        );
        assert_eq!(
            most_recent_achievement(Count, 1e30).map(|a| a.title),
            Some("1 Mole")
        );
        assert_eq!(most_recent_achievement(Time, 3599.0), None);
        assert_eq!(
            most_recent_achievement(Time, 400_000.0).map(|a| a.title),
            Some("Desolation")
        );
        assert_eq!(most_recent_achievement(Area, 9_999.0), None);
        assert_eq!(
            most_recent_achievement(Area, 2_000_000.0).map(|a| a.title),
            Some("Sports")
        );
    }

    #[test]
    fn overview_keeps_unreached_achievements_secret() {
        let overview = achievement_overview(Count, 300.0);
        assert_eq!(overview.len(), 9);
        let titles: Vec<&str> = overview.iter().map(|e| e.achievement.title).collect();
        assert_eq!(
            titles,
            [
                "Baby steps",
                "Y2K38 Compliant",
                "1 byte",
                "?",
                "?",
                "?",
                "?",
                "?",
                "?"
            ]
        );
        assert!(overview[2].achieved && !overview[3].achieved);
        assert_eq!(overview[3].achievement.description, "Not yet achieved");
        // The stand-in keeps the value of what it hides.
        assert_eq!(overview[3].achievement.value, 365.0);
    }

    #[test]
    fn sorting() {
        let point = |type_| ValetudoDataPoint {
            timestamp: String::new(),
            type_,
            value: 1.0,
        };
        let mut statistics = vec![point(Count), point(Area), point(Time)];
        sort_statistics(&mut statistics);
        let order: Vec<_> = statistics.iter().map(|s| s.type_).collect();
        assert_eq!(order, [Time, Area, Count]);
    }

    #[test]
    fn title_layout() {
        assert_eq!(award_title_layout("?"), (14.0, 54.0));
        assert_eq!(award_title_layout("Saarland"), (14.0, 54.0));
        assert_eq!(award_title_layout("Source Map"), (12.0, 53.5));
        assert_eq!(award_title_layout("Daily Driver"), (10.0, 53.0));
        assert_eq!(award_title_layout("Proton Decay"), (10.0, 53.0));
        assert_eq!(award_title_layout("Leipziger Messe"), (8.0, 52.5));
        assert_eq!(award_title_layout("Y2K38 Compliant"), (8.0, 52.5));
    }

    #[test]
    fn brightness() {
        assert_eq!(adjust_hex_color_brightness("#ffb922", -20.0), "#CC941B");
        assert_eq!(adjust_hex_color_brightness("#ffb922", -5.0), "#F2B020");
        assert_eq!(adjust_hex_color_brightness("#002990", -20.0), "#002173");
        assert_eq!(adjust_hex_color_brightness("808080", 50.0), "#C0C0C0");
        assert_eq!(adjust_hex_color_brightness("#fff", 50.0), "#FFFFFF");
        assert_eq!(adjust_hex_color_brightness(" #0f0 ", -50.0), "#008000");
        assert_eq!(adjust_hex_color_brightness("red", 10.0), "red");
    }

    #[test]
    fn colours() {
        let none = award_colors(false, true);
        assert_eq!(
            (none.foreground.as_str(), none.background.as_str()),
            ("#191919", "#333333")
        );
        assert_eq!(
            award_colors(false, false),
            AwardColors {
                achieved: false,
                ..none.clone()
            }
        );
        let light = award_colors(true, false);
        assert_eq!(
            (light.text.as_str(), light.background.as_str()),
            ("#ffb922", "#002990")
        );
        let dark = award_colors(true, true);
        assert_eq!(
            (
                dark.foreground.as_str(),
                dark.text.as_str(),
                dark.background.as_str()
            ),
            ("#CC941B", "#F2B020", "#002173")
        );
        assert!(dark.achieved);
    }
}
