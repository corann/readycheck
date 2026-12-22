//! Build the readycheck status message and the closing summary.

use std::collections::{BTreeMap, HashMap};

use poise::serenity_prelude as serenity;
use readycheck_core::{
    Answer, Character, CharacterId, Keystone, Player, PlayerKind, Preference, ReadyCheck, Response,
    Role, readycheck::waiting_for,
};

use super::{Action, custom_id};
use crate::text::{FIELD_LIMIT, fit_lines};

/// Discord allows 4096 per description, but 6000 for all embeds of a message together; this
/// leaves room for the suggestions.
const SUMMARY_LIMIT: usize = 2000;

/// Everything needed to render a readycheck.
pub struct View {
    pub rc: ReadyCheck,
    pub players: HashMap<u64, Player>,
    pub characters: HashMap<CharacterId, Character>,
    /// This week's reported keystones.
    pub keys: HashMap<CharacterId, Keystone>,
    pub responses: Vec<Response>,
    pub regulars: Vec<u64>,
}

impl View {
    pub fn waiting(&self) -> Vec<u64> {
        waiting_for(&self.regulars, &self.responses)
    }

    pub fn joined(&self) -> impl Iterator<Item = (&Response, &[CharacterId], &[Preference])> {
        self.responses.iter().filter_map(|r| match &r.answer {
            Answer::Join {
                characters,
                preferences,
            } => Some((r, characters.as_slice(), preferences.as_slice())),
            Answer::Decline => None,
        })
    }

    fn is_guest(&self, player_id: u64) -> bool {
        self.players
            .get(&player_id)
            .is_some_and(|p| p.kind == PlayerKind::Guest)
    }

    fn character_list(&self, ids: &[CharacterId]) -> String {
        ids.iter()
            .map(|id| match self.characters.get(id) {
                Some(c) => {
                    let key = self
                        .keys
                        .get(id)
                        .map(|k| format!(" 🔑 {k}"))
                        .unwrap_or_default();
                    format!("{} ({}){key}", c.name, Role::join(&c.roles, "/"))
                }
                None => "removed character".to_owned(),
            })
            .collect::<Vec<_>>()
            .join(", ")
    }

    fn ready_lines(&self) -> Vec<String> {
        self.joined()
            .map(|(r, chars, prefs)| {
                let guest = if self.is_guest(r.player_id) {
                    " (guest)"
                } else {
                    ""
                };
                let prefs = prefs
                    .iter()
                    .map(|p| p.label())
                    .collect::<Vec<_>>()
                    .join(", ");
                format!(
                    "✅ <@{}>{guest} – {} · {prefs}",
                    r.player_id,
                    self.character_list(chars)
                )
            })
            .collect()
    }

    fn declined(&self) -> Vec<String> {
        self.responses
            .iter()
            .filter(|r| r.answer == Answer::Decline)
            .map(|r| format!("<@{}>", r.player_id))
            .collect()
    }

    /// Embed of the status message.
    pub fn embed(&self) -> serenity::CreateEmbed {
        let rc = &self.rc;
        let mut description = String::new();
        if let Some(note) = &rc.note {
            description.push_str(note);
            description.push_str("\n\n");
        }
        description.push_str(&format!("Started by <@{}>", rc.initiator_id));
        let (title, colour) = match rc.closed {
            None => {
                description.push_str(&format!(
                    "\n**Start <t:{0}:t>** (<t:{0}:R>) · answers close then",
                    rc.deadline.as_second()
                ));
                (
                    "Readycheck – who's in tonight?",
                    serenity::Colour::DARK_GREEN,
                )
            }
            Some((at, reason)) => {
                description.push_str(&format!(
                    " · closed <t:{}:t>, {}",
                    at.as_second(),
                    reason.label()
                ));
                ("Readycheck – closed", serenity::Colour::DARK_GREY)
            }
        };

        let ready = self.ready_lines();
        let mut embed = serenity::CreateEmbed::new()
            .title(title)
            .description(description)
            .colour(colour)
            .field(
                format!("Ready ({})", ready.len()),
                or_dash(&fit_lines(&ready, FIELD_LIMIT)),
                false,
            );
        let declined = self.declined();
        if !declined.is_empty() {
            embed = embed.field("Not tonight", declined.join(", "), false);
        }
        let waiting = self.waiting();
        if rc.is_open() && !waiting.is_empty() {
            let mentions: Vec<String> = waiting.iter().map(|id| format!("<@{id}>")).collect();
            embed = embed.field("Waiting for", mentions.join(", "), false);
        }
        embed
    }

    /// Buttons of the status message (none once closed).
    pub fn components(&self) -> Vec<serenity::CreateActionRow> {
        if !self.rc.is_open() {
            return Vec::new();
        }
        let id = self.rc.id;
        vec![serenity::CreateActionRow::Buttons(vec![
            serenity::CreateButton::new(custom_id(id, &Action::Join))
                .label("I'm in")
                .style(serenity::ButtonStyle::Success),
            serenity::CreateButton::new(custom_id(id, &Action::Decline))
                .label("Not tonight")
                .style(serenity::ButtonStyle::Danger),
            serenity::CreateButton::new(custom_id(id, &Action::Close))
                .label("Close")
                .style(serenity::ButtonStyle::Secondary),
        ])]
    }

    /// Summary posted when the readycheck closes. Pings everyone who joined.
    pub fn summary(&self, suggestions: Option<serenity::CreateEmbed>) -> serenity::CreateMessage {
        let joined: Vec<_> = self.joined().collect();
        if joined.is_empty() {
            return serenity::CreateMessage::new()
                .content("Readycheck closed – nobody is in tonight. 💤");
        }

        let mentions: Vec<String> = joined
            .iter()
            .map(|(r, _, _)| format!("<@{}>", r.player_id))
            .collect();
        let mut tally: BTreeMap<Preference, usize> = BTreeMap::new();
        for (_, _, prefs) in &joined {
            for p in *prefs {
                *tally.entry(*p).or_default() += 1;
            }
        }
        let tally: Vec<String> = tally
            .iter()
            .map(|(p, n)| format!("{} ×{n}", p.label()))
            .collect();

        let mut roles: BTreeMap<Role, usize> = BTreeMap::new();
        for (_, chars, _) in &joined {
            for id in *chars {
                for role in self
                    .characters
                    .get(id)
                    .map(|c| c.roles.as_slice())
                    .unwrap_or_default()
                {
                    *roles.entry(*role).or_default() += 1;
                }
            }
        }
        let roles: Vec<String> = roles.iter().map(|(r, n)| format!("{n} {r}")).collect();

        let embed = serenity::CreateEmbed::new()
            .title(format!("{} ready tonight", joined.len()))
            .colour(serenity::Colour::BLURPLE)
            .description(fit_lines(&self.ready_lines(), SUMMARY_LIMIT))
            .field("Wishes", or_dash(&tally.join(", ")), true)
            .field("Characters can play", or_dash(&roles.join(", ")), true);
        let mut message = serenity::CreateMessage::new()
            .content(format!("{} – let's go!", mentions.join(" ")))
            .embed(embed);
        if let Some(suggestions) = suggestions {
            message = message.add_embed(suggestions);
        }
        message
    }
}

fn or_dash(s: &str) -> String {
    if s.is_empty() {
        "–".to_owned()
    } else {
        s.to_owned()
    }
}
