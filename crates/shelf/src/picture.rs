// SPDX-License-Identifier: GPL-3.0-or-later
//! A picture dragged out of a web page. When the picture sits inside a link
//! (search results, galleries, chat attachments) the browser hands over
//! only the link and the page's HTML; the picture's own address is in that
//! HTML. These helpers find it, read an inline `data:` picture, and check
//! that fetched bytes really are a picture before they are kept.

/// The address of the picture a drag is made of: the first `<img>` in the
/// fragment, but only when the fragment shows no text of its own (a link
/// with words is a link, even with an icon in it).
pub fn image_src(html: &str) -> Option<String> {
    if !visible_text(html).is_empty() {
        return None;
    }
    let lower = html.to_ascii_lowercase();
    let start = lower.find("<img")?;
    let tag_end = lower[start..]
        .find('>')
        .map_or(lower.len(), |end| start + end);
    let tag = &html[start..tag_end];
    let src = attribute(tag, "src")?;
    let src = unescape(src.trim());
    (src.starts_with("https://") || src.starts_with("http://") || src.starts_with("data:image/"))
        .then_some(src)
}

/// The picture a page names as its own (`og:image`, then `twitter:image`),
/// for a link dragged off a gallery or pin page.
pub fn page_picture(html: &str) -> Option<String> {
    let lower = html.to_ascii_lowercase();
    let mut found: Vec<(usize, String)> = Vec::new();
    let mut from = 0;
    while let Some(at) = lower[from..].find("<meta") {
        let start = from + at;
        let end = lower[start..].find('>').map_or(lower.len(), |e| start + e);
        from = end;
        let tag = &html[start..end];
        let key = attribute(tag, "property")
            .or_else(|| attribute(tag, "name"))
            .map(str::to_ascii_lowercase);
        let rank = match key.as_deref() {
            Some("og:image:secure_url") => 0,
            Some("og:image" | "og:image:url") => 1,
            Some("twitter:image" | "twitter:image:src") => 2,
            _ => continue,
        };
        let Some(content) = attribute(tag, "content") else {
            continue;
        };
        let mut src = unescape(content.trim());
        if src.starts_with("//") {
            src.insert_str(0, "https:");
        }
        if src.starts_with("https://") || src.starts_with("http://") {
            found.push((rank, src));
        }
    }
    found.into_iter().min_by_key(|(rank, _)| *rank).map(|(_, src)| src)
}

/// The text a fragment shows, tags and spaces left out.
fn visible_text(html: &str) -> String {
    let mut text = String::new();
    let mut in_tag = false;
    for c in html.chars() {
        match c {
            '<' => in_tag = true,
            '>' => in_tag = false,
            c if !in_tag && !c.is_whitespace() => text.push(c),
            _ => {}
        }
    }
    unescape(&text).replace('\u{a0}', "").trim().to_string()
}

/// A quoted or bare attribute's value, by a case-blind name.
fn attribute<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let lower = tag.to_ascii_lowercase();
    let mut from = 0;
    while let Some(at) = lower[from..].find(name) {
        let at = from + at;
        from = at + name.len();
        // A whole name: "src", not "data-src" or "srcset".
        let before = lower[..at].chars().next_back();
        if !before.is_some_and(char::is_whitespace) {
            continue;
        }
        let rest = lower[from..].trim_start();
        let Some(rest) = rest.strip_prefix('=') else {
            continue;
        };
        let value_at = tag.len() - rest.trim_start().len();
        let value = &tag[value_at..];
        return Some(match value.chars().next()? {
            quote @ ('"' | '\'') => {
                let inner = &value[1..];
                &inner[..inner.find(quote).unwrap_or(inner.len())]
            }
            _ => &value[..value.find(char::is_whitespace).unwrap_or(value.len())],
        });
    }
    None
}

fn unescape(text: &str) -> String {
    text.replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&nbsp;", "\u{a0}")
        .replace("&amp;", "&")
}

/// The bytes of an inline `data:image/...;base64,` picture.
pub fn data_url(src: &str) -> Option<Vec<u8>> {
    let rest = src.strip_prefix("data:image/")?;
    let (head, body) = rest.split_once(',')?;
    if !head.ends_with(";base64") {
        return None;
    }
    base64(body)
}

fn base64(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    let mut buffer = 0u32;
    let mut bits = 0;
    for c in text.bytes() {
        let value = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' => break,
            c if c.is_ascii_whitespace() => continue,
            _ => return None,
        };
        buffer = (buffer << 6) | u32::from(value);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buffer >> bits) as u8);
        }
    }
    Some(out)
}

/// The file extension for picture bytes, read from the bytes themselves;
/// None when they are not a picture (an error page, say).
pub fn sniff(bytes: &[u8]) -> Option<&'static str> {
    let starts = |magic: &[u8]| bytes.starts_with(magic);
    if starts(b"\x89PNG\r\n\x1a\n") {
        Some("png")
    } else if starts(b"\xff\xd8\xff") {
        Some("jpg")
    } else if starts(b"GIF87a") || starts(b"GIF89a") {
        Some("gif")
    } else if bytes.len() > 12 && starts(b"RIFF") && &bytes[8..12] == b"WEBP" {
        Some("webp")
    } else if starts(b"BM") && bytes.len() > 14 {
        Some("bmp")
    } else if bytes.len() > 12
        && &bytes[4..8] == b"ftyp"
        && matches!(&bytes[8..12], b"avif" | b"avis")
    {
        Some("avif")
    } else {
        None
    }
}

/// A file name for a picture from `src`: its own name when the address has
/// one, with the extension its bytes call for.
pub fn file_name(src: &str, extension: &str) -> String {
    let path = src
        .split(['?', '#'])
        .next()
        .unwrap_or(src)
        .rsplit('/')
        .next()
        .unwrap_or("");
    let stem = if src.starts_with("data:") {
        ""
    } else {
        path.rsplit_once('.').map_or(path, |(stem, _)| stem)
    };
    let stem: String = stem
        .chars()
        .filter(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | ' ' | '.'))
        .take(60)
        .collect();
    let stem = stem.trim_matches(['.', ' ']);
    let stem = if stem.is_empty() { "Picture" } else { stem };
    format!("{stem}.{extension}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_linked_picture_gives_its_own_address() {
        // What a browser hands over for a search result's thumbnail.
        let html = r#"<a href="https://example.com/page"><img alt="A cat" class="x" src="https://img.example.com/cat.jpg?w=600&amp;q=80" srcset="a 1x"></a>"#;
        assert_eq!(
            image_src(html).as_deref(),
            Some("https://img.example.com/cat.jpg?w=600&q=80")
        );
        // A link with words stays a link.
        assert_eq!(
            image_src(r#"<a href="x"><img src="https://e.com/i.png"> Read more</a>"#),
            None
        );
        // "data-src" is not "src".
        assert_eq!(
            image_src(r#"<img data-src="https://e.com/lazy.png" src='https://e.com/real.png'>"#)
                .as_deref(),
            Some("https://e.com/real.png")
        );
        assert_eq!(image_src(r#"<img src="file:///C:/x.png">"#), None);
        assert_eq!(image_src("<b>no picture</b>"), None);
    }

    #[test]
    fn a_pin_page_names_its_picture() {
        let html = r#"<head><meta name="description" content="x"><meta content="https://i.pinimg.com/736x/5c/a.jpg" data-app="true" name="og:image" property="og:image"/><meta name="twitter:image" content="https://e.com/t.png"></head>"#;
        assert_eq!(
            page_picture(html).as_deref(),
            Some("https://i.pinimg.com/736x/5c/a.jpg")
        );
        assert_eq!(
            page_picture(r#"<meta name="twitter:image" content="//cdn.e.com/w.jpg?a=1&amp;b=2">"#)
                .as_deref(),
            Some("https://cdn.e.com/w.jpg?a=1&b=2")
        );
        assert_eq!(page_picture(r#"<meta property="og:title" content="Hi">"#), None);
    }

    #[test]
    fn inline_pictures_are_read_without_the_network() {
        let png = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUg==";
        let bytes = data_url(png).expect("decoded");
        assert_eq!(sniff(&bytes), Some("png"));
        assert_eq!(data_url("data:text/html;base64,PGI+"), None);
    }

    #[test]
    fn only_picture_bytes_are_kept_and_named_well() {
        assert_eq!(sniff(b"\xff\xd8\xff\xe0rest"), Some("jpg"));
        assert_eq!(sniff(b"RIFF\0\0\0\0WEBPVP8 "), Some("webp"));
        assert_eq!(sniff(b"<!doctype html><title>Forbidden"), None);
        assert_eq!(
            file_name("https://e.com/a/cat.jpeg?w=1", "webp"),
            "cat.webp"
        );
        assert_eq!(file_name("https://e.com/", "png"), "Picture.png");
        assert_eq!(
            file_name("data:image/png;base64,AAAA", "png"),
            "Picture.png"
        );
        let odd = file_name("https://e.com/x/..%2F..%2Fevil", "png");
        assert!(
            !odd.contains(['/', '\\']) && !odd.starts_with('.') && odd.ends_with(".png"),
            "{odd}"
        );
    }
}
