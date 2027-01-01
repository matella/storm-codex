//! Cross-match chat search (`GET /api/chat`): the wire types, the grouping by game the page shows,
//! and the highlight of the matched fragment. Pure; the page is `app/src/pages/chat.rs`.
//! Design `docs/specs/2026-11-30-chat-visibility-design.md` (tier 3).

use serde_json::Value as J;

use crate::players::Segment;

/// Shortest search the server accepts (`MIN_Q` of `read/chat.rs`). Kept here so the page can say so
/// before sending a request that would come back a 400.
pub const MIN_CHARS: usize = 2;

/// The message before or after a hit, in the same game: the context that makes a one-line hit
/// readable. Every field is optional because the neighbour may not exist.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChatLine {
    pub toon: Option<String>,
    pub time_s: Option<f64>,
    pub text: Option<String>,
}

impl ChatLine {
    fn from_json(v: &J) -> ChatLine {
        ChatLine {
            // i18n-ignore
            toon: v.get("toon").and_then(J::as_str).map(str::to_owned),
            // i18n-ignore
            time_s: v.get("time_s").and_then(J::as_f64),
            // i18n-ignore
            text: v.get("text").and_then(J::as_str).map(str::to_owned),
        }
    }
}

/// One matching message, with its game and its author resolved by the server.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChatHit {
    pub match_id: i64,
    pub seq: i64,
    /// Game loop of the message: the `#msg-<loop>` anchor of the match page's chat feed.
    pub game_loop: Option<i64>,
    pub time_s: Option<f64>,
    pub toon: Option<String>,
    pub name: Option<String>,
    pub team: Option<i64>,
    pub recipient: Option<i64>,
    pub text: String,
    pub played_at: Option<String>,
    pub map: Option<String>,
    pub mode: Option<i64>,
    pub prev: Option<ChatLine>,
    pub next: Option<ChatLine>,
}

impl ChatHit {
    #[must_use]
    pub fn from_json(v: &J) -> ChatHit {
        let j_opt_str = |k: &str| v.get(k).and_then(J::as_str).map(str::to_owned);
        let j_opt_i64 = |k: &str| v.get(k).and_then(J::as_i64);
        ChatHit {
            // i18n-ignore
            match_id: j_opt_i64("match_id").unwrap_or(0),
            // i18n-ignore
            seq: j_opt_i64("seq").unwrap_or(0),
            // i18n-ignore
            game_loop: j_opt_i64("loop"),
            // i18n-ignore
            time_s: v.get("time_s").and_then(J::as_f64),
            // i18n-ignore
            toon: j_opt_str("toon"),
            // i18n-ignore
            name: j_opt_str("name"),
            // i18n-ignore
            team: j_opt_i64("team"),
            // i18n-ignore
            recipient: j_opt_i64("recipient"),
            // i18n-ignore
            text: j_opt_str("text").unwrap_or_default(),
            // i18n-ignore
            played_at: j_opt_str("played_at"),
            // i18n-ignore
            map: j_opt_str("map"),
            // i18n-ignore
            mode: j_opt_i64("mode"),
            prev: v
                // i18n-ignore
                .get("prev")
                .filter(|x| x.is_object())
                .map(ChatLine::from_json),
            next: v
                // i18n-ignore
                .get("next")
                .filter(|x| x.is_object())
                .map(ChatLine::from_json),
        }
    }

    #[must_use]
    pub fn list_from_json(v: &J) -> Vec<ChatHit> {
        v.as_array()
            .map(|a| a.iter().map(ChatHit::from_json).collect())
            .unwrap_or_default()
    }
    /// Link to the match page, anchored on this message's row in the chat feed. Without a `loop`
    /// (never seen in practice: the parser always carries one) the link still opens the match.
    pub fn href(&self) -> String {
        match self.game_loop {
            Some(l) => format!("/match/{}#msg-{l}", self.match_id),
            None => format!("/match/{}", self.match_id),
        }
    }
}

/// The hits of one game, kept in the order the server returned them (newest game first).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MatchGroup {
    pub match_id: i64,
    pub map: Option<String>,
    pub played_at: Option<String>,
    pub mode: Option<i64>,
    pub hits: Vec<ChatHit>,
}

/// Groups consecutive hits of the same game. The server already sorts by game, so one pass is
/// enough and the games keep their order instead of being re-sorted client-side.
pub fn group_by_match(hits: Vec<ChatHit>) -> Vec<MatchGroup> {
    let mut out: Vec<MatchGroup> = Vec::new();
    for h in hits {
        match out.last_mut() {
            Some(g) if g.match_id == h.match_id => g.hits.push(h),
            _ => out.push(MatchGroup {
                match_id: h.match_id,
                map: h.map.clone(),
                played_at: h.played_at.clone(),
                mode: h.mode,
                hits: vec![h],
            }),
        }
    }
    out
}

/// One character folded for matching, in a way that **keeps the length**: that is what lets a hit
/// found on the folded text be cut out of the original one.
///
/// `matchdetail::fold` also expands the letters that spell out in ASCII (ß → ss, æ → ae), which
/// shifts every later index; those are left alone here. A search that only matches through such an
/// expansion therefore shows its line unhighlighted rather than highlighting the wrong characters.
fn fold_char(c: char) -> char {
    match crate::reportexport::deaccent(c) {
        'ł' => 'l',
        'ø' => 'o',
        'đ' | 'ð' => 'd',
        other => other,
    }
}

/// `text` cut around the first occurrence of `q`, ignoring case and accents, with the original
/// characters kept. The whole line, unhighlighted, when there is no usable occurrence — the same
/// "better none than a wrong one" rule as `players::highlight_segments`.
pub fn highlight(text: &str, q: &str) -> Vec<Segment> {
    let whole = || {
        vec![Segment {
            text: text.to_string(),
            hit: false,
        }]
    };
    let needle: Vec<char> = q.trim().to_lowercase().chars().map(fold_char).collect();
    let chars: Vec<char> = text.chars().collect();
    let folded: Vec<char> = text.to_lowercase().chars().map(fold_char).collect();
    // Lowercasing can change the length on rare characters; the index mapping would then be wrong.
    if needle.is_empty() || needle.len() > chars.len() || folded.len() != chars.len() {
        return whole();
    }
    let Some(at) = folded
        .windows(needle.len())
        .position(|w| w == needle.as_slice())
    else {
        return whole();
    };
    let seg = |a: usize, b: usize, hit: bool| Segment {
        text: chars[a..b].iter().collect(),
        hit,
    };
    let mut out = Vec::new();
    if at > 0 {
        out.push(seg(0, at, false));
    }
    out.push(seg(at, at + needle.len(), true));
    if at + needle.len() < chars.len() {
        out.push(seg(at + needle.len(), chars.len(), false));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hit(match_id: i64, text: &str) -> ChatHit {
        ChatHit {
            match_id,
            text: text.to_string(),
            map: Some("Volskaya Foundry".into()),
            ..Default::default()
        }
    }

    #[test]
    fn hits_group_per_game_and_keep_the_servers_order() {
        let groups = group_by_match(vec![
            hit(9, "gg"),
            hit(9, "gg wp"),
            hit(4, "report"),
            hit(7, "xd"),
        ]);
        assert_eq!(
            groups.iter().map(|g| g.match_id).collect::<Vec<_>>(),
            [9, 4, 7],
            "the server sorts by game; the page must not re-sort"
        );
        assert_eq!(groups[0].hits.len(), 2);
        assert_eq!(groups[0].map.as_deref(), Some("Volskaya Foundry"));
        assert!(group_by_match(vec![]).is_empty());
    }

    #[test]
    fn a_hit_links_to_its_row_of_the_match_feed() {
        let mut h = hit(2746, "gg");
        h.game_loop = Some(4821);
        assert_eq!(h.href(), "/match/2746#msg-4821");
        h.game_loop = None;
        assert_eq!(h.href(), "/match/2746");
    }

    #[test]
    fn the_match_is_cut_out_of_the_line_whatever_its_case_or_accents() {
        let parts = |text: &str, q: &str| {
            highlight(text, q)
                .into_iter()
                .map(|s| (s.text, s.hit))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            parts("Already déjà vu", "DÉJÀ"),
            [
                ("Already ".to_string(), false),
                ("déjà".to_string(), true),
                (" vu".to_string(), false)
            ]
        );
        // accent-insensitive both ways: an ASCII search finds the accented text
        assert_eq!(parts("déjà", "deja"), [("déjà".to_string(), true)]);
        assert_eq!(
            parts("Zapomniałem", "zapomnialem"),
            [("Zapomniałem".to_string(), true)]
        );
        // no occurrence, an empty search, or a needle longer than the line: the line, unhighlighted
        for (text, q) in [("gg wp", "report"), ("gg wp", "  "), ("gg", "gg wp")] {
            assert_eq!(parts(text, q), [(text.to_string(), false)]);
        }
        // only the first occurrence is cut out
        assert_eq!(
            parts("gg gg", "gg"),
            [("gg".to_string(), true), (" gg".to_string(), false)]
        );
    }
}
