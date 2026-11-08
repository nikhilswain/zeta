// SPDX-License-Identifier: GPL-3.0-or-later
//! Lyrics for the island's Music card: the lrclib.net requests, choosing the
//! record that is really this recording, and reading LRC timestamps.
//!
//! No network here; the caller fetches the URLs this builds. Only the
//! song's title, artist, album and length ever go into a URL.

use serde::Deserialize;

pub const HOST: &str = "https://lrclib.net";
/// A record this far off the player's length is another recording.
const LENGTH_SLACK_MS: u64 = 2_500;

/// What the player says is playing.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Track {
    pub title: String,
    pub artist: String,
    pub album: String,
    /// 0 when the player does not say.
    pub duration_ms: u64,
}

impl Track {
    /// Worth asking about: a title and an artist.
    pub fn is_searchable(&self) -> bool {
        !self.title.trim().is_empty() && !self.artist.trim().is_empty()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    /// When the line starts; None for lyrics without timing.
    pub at_ms: Option<u64>,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Lyrics {
    /// Lines with timestamps, in order.
    Synced(Vec<Line>),
    /// Lines without timing.
    Plain(Vec<String>),
    Instrumental,
}

/// The exact lookup: title, artist, album and length must all match.
pub fn get_url(track: &Track) -> Option<String> {
    if !track.is_searchable() {
        return None;
    }
    let mut url = format!(
        "{HOST}/api/get?track_name={}&artist_name={}",
        encode(track.title.trim()),
        encode(track.artist.trim())
    );
    if !track.album.trim().is_empty() {
        url += &format!("&album_name={}", encode(track.album.trim()));
    }
    if track.duration_ms > 0 {
        url += &format!("&duration={}", (track.duration_ms + 500) / 1000);
    }
    Some(url)
}

/// The fallback: a search by title and the first credited artist, whose
/// results are then checked against the track.
pub fn search_url(track: &Track) -> Option<String> {
    if !track.is_searchable() {
        return None;
    }
    Some(format!(
        "{HOST}/api/search?track_name={}&artist_name={}",
        encode(track.title.trim()),
        encode(primary_artist(&track.artist))
    ))
}

/// "A, B & C" or "A feat. B" -> "A".
pub fn primary_artist(artist: &str) -> &str {
    let lower = artist.to_ascii_lowercase();
    let mut end = artist.len();
    for separator in [
        ",",
        " & ",
        " feat.",
        " ft.",
        " featuring ",
        " x ",
        ";",
        " / ",
    ] {
        if let Some(at) = lower.find(separator) {
            end = end.min(at);
        }
    }
    artist[..end].trim()
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Record {
    // Each may be missing or null.
    track_name: Option<String>,
    artist_name: Option<String>,
    duration: Option<f64>,
    instrumental: Option<bool>,
    plain_lyrics: Option<String>,
    synced_lyrics: Option<String>,
}

impl Record {
    fn timed(&self) -> bool {
        self.synced_lyrics
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty())
    }

    fn worded(&self) -> bool {
        self.timed()
            || self
                .plain_lyrics
                .as_deref()
                .is_some_and(|s| !s.trim().is_empty())
    }
}

/// The lyrics in an `/api/get` reply.
pub fn from_get(json: &str, track: &Track) -> Option<Lyrics> {
    let record: Record = serde_json::from_str(json).ok()?;
    fits(&record, track, false)
        .then(|| lyrics(&record))
        .flatten()
}

/// The best of an `/api/search` reply: the same title and artist, and the
/// same length when the player says it; timed lyrics before plain ones.
pub fn from_search(json: &str, track: &Track) -> Option<Lyrics> {
    let records: Vec<serde_json::Value> = serde_json::from_str(json).ok()?;
    // One odd record does not spoil the rest.
    let records: Vec<Record> = records
        .into_iter()
        .filter_map(|r| serde_json::from_value(r).ok())
        .collect();
    let mut fitting: Vec<&Record> = records.iter().filter(|r| fits(r, track, true)).collect();
    // The very title before a bare match ("(Live)" is another take); words
    // before none, timed before plain; then the closest length.
    let title = key(&track.title);
    fitting.sort_by_key(|r| {
        let exact = key(r.track_name.as_deref().unwrap_or("")) == title;
        (!exact, !r.worded(), !r.timed(), length_off(r, track))
    });
    fitting.into_iter().find_map(lyrics)
}

fn fits(record: &Record, track: &Track, check_names: bool) -> bool {
    if track.duration_ms > 0 && length_off(record, track) > LENGTH_SLACK_MS {
        return false;
    }
    if !check_names {
        return true;
    }
    let title = key(bare_title(&track.title));
    let artist = key(primary_artist(&track.artist));
    if title.is_empty() || artist.is_empty() {
        return false;
    }
    let their_artist = key(record.artist_name.as_deref().unwrap_or(""));
    let artist_fits = if artist.chars().count() < 4 {
        // Too short to find inside another name.
        their_artist == artist
            || key(primary_artist(record.artist_name.as_deref().unwrap_or(""))) == artist
    } else {
        their_artist.contains(&artist)
    };
    key(bare_title(record.track_name.as_deref().unwrap_or(""))) == title && artist_fits
}

/// How far the record's length is from the player's; a record that does not
/// say counts as just within reach.
fn length_off(record: &Record, track: &Track) -> u64 {
    match record.duration.filter(|d| d.is_finite() && *d > 0.0) {
        Some(seconds) => ((seconds * 1000.0) as u64).abs_diff(track.duration_ms),
        None => LENGTH_SLACK_MS,
    }
}

/// The title without a trailing " - Remastered 2011" or "(feat. X)":
/// players and lrclib often disagree on those.
fn bare_title(title: &str) -> &str {
    let mut end = title.len();
    for mark in [" - ", " (", " [", "(", "["] {
        if let Some(at) = title.find(mark)
            && at > 0
        {
            end = end.min(at);
        }
    }
    title[..end].trim()
}

/// Letters and digits only, lower case: "Don't Stop (Remastered)" and
/// "dont stop  (remastered)" compare equal.
fn key(text: &str) -> String {
    text.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

fn lyrics(record: &Record) -> Option<Lyrics> {
    if record.instrumental == Some(true) {
        return Some(Lyrics::Instrumental);
    }
    if let Some(synced) = record.synced_lyrics.as_deref() {
        let lines = parse_lrc(synced);
        if !lines.is_empty() {
            return Some(Lyrics::Synced(lines));
        }
    }
    let plain: Vec<String> = record
        .plain_lyrics
        .as_deref()?
        .lines()
        .map(|line| line.trim().to_string())
        .collect();
    let plain = trim_blank(plain);
    (!plain.is_empty()).then_some(Lyrics::Plain(plain))
}

fn trim_blank(mut lines: Vec<String>) -> Vec<String> {
    while lines.last().is_some_and(String::is_empty) {
        lines.pop();
    }
    let first = lines
        .iter()
        .position(|l| !l.is_empty())
        .unwrap_or(lines.len());
    lines.drain(..first);
    lines
}

/// "[01:02.34]words" lines, a line with several stamps once per stamp; tags
/// like "[ar:Artist]" are skipped. Sorted by time.
pub fn parse_lrc(text: &str) -> Vec<Line> {
    let mut lines = Vec::new();
    // "[offset:+500]": the lyrics come that many ms earlier.
    let mut offset: i64 = 0;
    for raw in text.lines() {
        let mut rest = raw.trim();
        if let Some(value) = rest
            .strip_prefix("[offset:")
            .and_then(|r| r.strip_suffix(']'))
        {
            offset = value.trim().parse().unwrap_or(0);
            continue;
        }
        let mut stamps = Vec::new();
        while let Some(inner) = rest.strip_prefix('[') {
            let Some(close) = inner.find(']') else { break };
            match stamp(&inner[..close]) {
                Some(ms) => stamps.push(ms),
                None => break,
            }
            rest = inner[close + 1..].trim_start();
        }
        let text = without_word_stamps(rest);
        for ms in stamps {
            lines.push(Line {
                at_ms: Some(ms),
                text: text.clone(),
            });
        }
    }
    for line in &mut lines {
        line.at_ms = line
            .at_ms
            .map(|at| at.saturating_add_signed(offset.saturating_neg()));
    }
    lines.sort_by_key(|line| line.at_ms);
    lines
}

/// Drop enhanced LRC's per-word "<00:01.20>" stamps.
fn without_word_stamps(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find('<') {
        let after = &rest[open + 1..];
        match after.find('>') {
            Some(close) if stamp(&after[..close]).is_some() => {
                out.push_str(&rest[..open]);
                rest = &after[close + 1..];
            }
            _ => {
                out.push_str(&rest[..=open]);
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// "01:02.34" or "1:02" -> ms.
fn stamp(text: &str) -> Option<u64> {
    let (minutes, seconds) = text.split_once(':')?;
    let minutes: u64 = minutes.trim().parse().ok()?;
    if minutes > 6_000 {
        return None;
    }
    let (whole, fraction) = seconds.split_once(['.', ':']).unwrap_or((seconds, ""));
    let whole: u64 = whole.trim().parse().ok()?;
    if whole >= 60 || !fraction.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let fraction_ms = match fraction.len() {
        0 => 0,
        1 => fraction.parse::<u64>().ok()? * 100,
        2 => fraction.parse::<u64>().ok()? * 10,
        _ => fraction[..3].parse::<u64>().ok()?,
    };
    Some(minutes * 60_000 + whole * 1000 + fraction_ms)
}

/// The line being sung at `position_ms`; None before the first.
pub fn current(lines: &[Line], position_ms: u64) -> Option<usize> {
    let after = lines.partition_point(|line| line.at_ms.is_some_and(|at| at <= position_ms));
    after.checked_sub(1)
}

/// Percent-encoding for a query value.
fn encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char);
            }
            _ => out += &format!("%{byte:02X}"),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track() -> Track {
        Track {
            title: "Don't Stop Me Now".into(),
            artist: "Queen".into(),
            album: "Jazz".into(),
            duration_ms: 209_400,
        }
    }

    #[test]
    fn only_the_song_goes_into_the_urls() {
        assert_eq!(
            get_url(&track()).as_deref(),
            Some(
                "https://lrclib.net/api/get?track_name=Don%27t%20Stop%20Me%20Now&artist_name=Queen&album_name=Jazz&duration=209"
            )
        );
        let mut bare = track();
        bare.album.clear();
        bare.duration_ms = 0;
        assert_eq!(
            get_url(&bare).as_deref(),
            Some(
                "https://lrclib.net/api/get?track_name=Don%27t%20Stop%20Me%20Now&artist_name=Queen"
            )
        );
        bare.artist = "Daft Punk feat. Pharrell & Nile".into();
        assert_eq!(
            search_url(&bare).as_deref(),
            Some(
                "https://lrclib.net/api/search?track_name=Don%27t%20Stop%20Me%20Now&artist_name=Daft%20Punk"
            )
        );
        bare.artist = "  ".into();
        assert_eq!(get_url(&bare), None, "nothing to ask about");
        assert_eq!(encode("é&?#"), "%C3%A9%26%3F%23");
    }

    #[test]
    fn credits_are_cut_to_the_first_artist() {
        assert_eq!(primary_artist("Queen"), "Queen");
        assert_eq!(primary_artist("Calvin Harris, Dua Lipa"), "Calvin Harris");
        assert_eq!(primary_artist("Simon & Garfunkel x Someone"), "Simon");
        assert_eq!(primary_artist("Drake ft. Rihanna"), "Drake");
    }

    #[test]
    fn lrc_lines_are_read_in_time_order() {
        let lines = parse_lrc(
            "[ar:Queen]\n[00:12.50]Tonight\n[00:05.00][01:05.0]I'm gonna\n[00:20.123] \nnot a line\n[bad]x",
        );
        let at: Vec<Option<u64>> = lines.iter().map(|l| l.at_ms).collect();
        assert_eq!(at, [Some(5_000), Some(12_500), Some(20_123), Some(65_000)]);
        assert_eq!(lines[0].text, "I'm gonna");
        assert_eq!(lines[2].text, "", "an instrumental gap");
        assert_eq!(current(&lines, 4_999), None);
        assert_eq!(current(&lines, 5_000), Some(0));
        assert_eq!(current(&lines, 15_000), Some(1));
        assert_eq!(current(&lines, 999_999), Some(3));
    }

    #[test]
    fn an_exact_reply_is_used_when_its_length_fits() {
        let reply = r#"{"trackName":"Don't Stop Me Now","artistName":"Queen","duration":209.0,
            "instrumental":false,"plainLyrics":"a\nb","syncedLyrics":"[00:01.00]a\n[00:02.00]b"}"#;
        match from_get(reply, &track()) {
            Some(Lyrics::Synced(lines)) => assert_eq!(lines.len(), 2),
            other => panic!("{other:?}"),
        }
        let long = reply.replace("209.0", "260.0");
        assert_eq!(from_get(&long, &track()), None, "another recording");
        let plain = reply.replace(
            r#""syncedLyrics":"[00:01.00]a\n[00:02.00]b""#,
            r#""syncedLyrics":null"#,
        );
        assert_eq!(
            from_get(&plain, &track()),
            Some(Lyrics::Plain(vec!["a".into(), "b".into()]))
        );
        let instrumental = reply.replace(r#""instrumental":false"#, r#""instrumental":true"#);
        assert_eq!(
            from_get(&instrumental, &track()),
            Some(Lyrics::Instrumental)
        );
        assert_eq!(from_get("not json", &track()), None);
    }

    #[test]
    fn search_results_must_be_this_song_and_timed_ones_win() {
        let reply = r#"[
            {"trackName":"Don't Stop Me Now (Live)","artistName":"Queen","duration":209,"plainLyrics":"live"},
            {"trackName":"Don't Stop Me Now","artistName":"Cover Band","duration":209,"plainLyrics":"cover"},
            {"trackName":"Don't Stop Me Now","artistName":"Queen","duration":300,"plainLyrics":"long"},
            {"trackName":"dont stop me now","artistName":"Queen","duration":210,"plainLyrics":"plain"},
            {"trackName":"Don't Stop Me Now","artistName":"Queen","duration":208,"syncedLyrics":"[00:01.00]timed"}
        ]"#;
        match from_search(reply, &track()) {
            Some(Lyrics::Synced(lines)) => assert_eq!(lines[0].text, "timed"),
            other => panic!("{other:?}"),
        }
        let untimed = reply.replace(r#""syncedLyrics":"[00:01.00]timed""#, r#""plainLyrics":"""#);
        assert_eq!(
            from_search(&untimed, &track()),
            Some(Lyrics::Plain(vec!["plain".into()]))
        );
        assert_eq!(from_search("[]", &track()), None);
    }

    #[test]
    fn review_cases() {
        // Decorated titles match the bare ones; a null field spoils nothing.
        let reply = r#"[{"trackName":null,"artistName":"Queen","duration":null},
            {"trackName":"Don't Stop Me Now (Remastered 2011)","artistName":"Queen",
             "duration":209.3,"instrumental":null,"plainLyrics":"a\nb","syncedLyrics":null}]"#;
        let mut remaster = track();
        remaster.title = "Don't Stop Me Now - Remastered 2011".into();
        assert_eq!(
            from_search(reply, &remaster),
            Some(Lyrics::Plain(vec!["a".into(), "b".into()]))
        );
        // Nothing but punctuation matches nothing.
        let mut blank = track();
        blank.title = "...".into();
        assert_eq!(from_search(reply, &blank), None);
        // Word stamps go, the offset applies, absurd stamps are refused.
        let lines = parse_lrc(
            "[offset:+500]\n[00:02.00]<00:02.00>Hello <00:02.50>there\n[99999999999999:00]x",
        );
        assert_eq!(
            lines,
            [Line {
                at_ms: Some(1_500),
                text: "Hello there".into()
            }]
        );
        // Lower-casing that changes length does not shift the cut.
        assert_eq!(primary_artist("İİ Ab, Cd"), "İİ Ab");
    }
}
