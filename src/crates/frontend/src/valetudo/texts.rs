//! The texts of the Valetudo pages (the original's `valetudo/res/*.ts` and
//! `valetudo/timers/res/TimersHelp.ts`): Markdown, written by the Valetudo
//! project (Apache-2.0). They are rendered with [`crate::util::markdown`].

/// Shown above the original "about" text, in this port's own words.
pub const ABOUT_PORT_NOTE: &str = r#"
This interface is valetudo-rs, a port of the Valetudo web interface to Rust.
The text below is the "About" text of Valetudo itself.
"#;

pub const ABOUT_TEXT: &str = r#"
Valetudo is made, managed, maintained and more by me,
<a href="https://hypfer.de" rel="noopener" target="_blank">Sören Beye</a>, with occasional contributions by
<a href="https://github.com/Hypfer/Valetudo/graphs/contributors" rel="noopener" target="_blank">these awesome people</a>.
It would not exist without the foundational work of <a href="https://dontvacuum.me/" rel="noopener" target="_blank">Dennis Giese</a>,
whose ideas, work and expertise created the environmental conditions for Valetudo to form.

Initially, the idea was to have a list of all open-source libraries and tools used in the making of Valetudo here,
however, it was quickly discovered that that would not be viable, as an exhaustive list including all transitive
dependencies contains thousands of projects.

We're all standing on the shoulders of giants. (<a href="https://xkcd.com/2347/" rel="noopener" target="_blank">XKCD 2347</a>)

### License

Valetudo is licensed under <a href="https://github.com/Hypfer/Valetudo/blob/master/LICENSE" rel="noopener" target="_blank">the Apache-2.0 license</a>,
but I will spare you the boring wall of text that you won't read anyways, as honestly, the license doesn't really matter that much.
All relevant open-source licenses basically boil down to "no warranty/no liability" and "don't act in bad faith" with various ways of trying to enforce the latter.

Unfortunately though, reality has shown us that actually doing so often isn't a feasible task.
People still either ignore the license agreement entirely or slyly try to find some way of working around it in a legally
acceptable but obviously incorrect way.

Thus, I might as well paste ten pages of lorem ipsum here.

Just be nice, please. Thank you :)
"#;

/// The general help. The section about the AI Assistant differs from the
/// original: this port has its own small responder instead of the ELIZA
/// library the original bundles, and the original's quotation from
/// Wikipedia is left out.
pub const HELP_TEXT: &str = r#"

Please note that this is just the general help section for answers that didn't fit elsewhere.
Look out for question mark buttons for more context-specific help.

### What are those triangles on the map?

Those are segment labels.
If a segment is considered active by the robot - meaning that it is part of the robots current task - the triangle will
point down. Otherwise, it will point up.

If you zoom in on a segment label, it will display the segment ID and its size in m².


### How do I open the controls of the home page on mobile?

Just tap on the bar at the bottom of the screen.

### How do I get the coordinates/parameters of segments/zones/go-to locations to trigger them via MQTT/REST?

Simply configure/select the segments/zones/go-to locations like you'd normally do and then long-press the button that would start the action.
This will bring up a dialog providing you with everything you'll need.

### What's up with the AI Assistant?

The "AI Assistant" feature is a joke about the joke that is our industry. In Valetudo it features a JavaScript implementation of ELIZA;
this port answers with a small pattern-matching responder of its own, written in the same spirit.
Created in 1966 by Joseph Weizenbaum, ELIZA was one of the very first chatbots and is famous for being one of the earliest programs to fool people into thinking that it passed the Turing test.

You can read more about ELIZA here: <a href="https://en.wikipedia.org/wiki/ELIZA" rel="noopener" target="_blank">https://en.wikipedia.org/wiki/ELIZA</a>

"#;

pub const UPDATER_HELP: &str = r#"
## Updater

The Valetudo updater is a convenience feature aiming to make life with Valetudo a bit easier.

As it is built with privacy in mind, you will have to manually click a button to make it search for newer versions of Valetudo.
No daily update check means no daily pings to some external server.

By default, it's polling the GitHub API, meaning that I am not able to collect any data about you.

**Note: The updater will always try to update you to the next chronological release. If you're multiple releases behind,
you will have to update multiple times in a row.**

As the updater is just a convenience feature, there might be situations in which it doesn't work. In those situations,
you will have to do a manual update, which usually involves SSH access to the robot.

Sometimes, a configuration change might enable you to use the updater. In other instances, your model of robot might not
be able to use the updater at all as there's not enough storage built in. This is not a bug. That's just how it is.

It is also worth noting that the updater won't update the robots firmware. It only updates the Valetudo binary.

"#;

pub const TIMERS_HELP: &str = r#"
## Timers

Timers allow you to execute a task at a specified time (UTC).<br/>
If the system time isn't plausible (e.g. like when it has never been synced), no timers will be executed.

Please note that timers are evaluated and stored as UTC. They are only displayed in your current browser timezone.<br/>
This means that they will not follow any DST rules and thus will have to be updated manually if so required.
"#;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::markdown::to_html;

    #[test]
    fn texts_render_with_their_links_and_headings() {
        let about = to_html(ABOUT_TEXT);
        assert_eq!(about.matches("<a href=\"https://").count(), 5);
        assert_eq!(about.matches("</a>").count(), 5);
        assert!(about.contains("<h3>License</h3>"));
        assert!(about.contains(">Sören Beye</a>"));
        // Nothing of the raw anchors is left over as text.
        assert!(!about.contains("&lt;"));

        let help = to_html(HELP_TEXT);
        assert_eq!(help.matches("<h3>").count(), 4);
        assert!(help.contains("href=\"https://en.wikipedia.org/wiki/ELIZA\""));
        assert!(!help.contains("&lt;"));

        let updater = to_html(UPDATER_HELP);
        assert!(updater.starts_with("<h2>Updater</h2>"));
        assert!(updater.contains("<strong>Note: The updater will always"));
        assert!(updater.contains("in a row.</strong>"));

        let timers = to_html(TIMERS_HELP);
        assert!(timers.starts_with("<h2>Timers</h2>"));
        assert_eq!(timers.matches("<br>").count(), 2);

        assert!(to_html(ABOUT_PORT_NOTE).starts_with("<p>This interface is valetudo-rs"));
    }
}
