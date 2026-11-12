// SPDX-License-Identifier: GPL-3.0-or-later
//! App updates: the table `winget upgrade` prints, read into rows.

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Upgrade {
    pub name: String,
    pub id: String,
    pub version: String,
    pub available: String,
    pub source: String,
}

/// Every row of every table in winget's output. The name column is cut at
/// the header's second column (winget shortens long names to fit); the rest
/// splits on spaces, as ids, versions and sources hold none, except a
/// version like "< 1.2" for one winget only knows a range of.
pub fn parse(text: &str) -> Vec<Upgrade> {
    // Progress spinners rewrite a line with carriage returns: keep what stays.
    let lines: Vec<Vec<char>> = text
        .split('\n')
        .map(|l| l.trim_end_matches('\r'))
        .map(|l| l.rsplit('\r').next().unwrap_or(l).chars().collect())
        .collect();
    let mut out: Vec<Upgrade> = Vec::new();
    let mut i = 0;
    while i + 1 < lines.len() {
        let rule = &lines[i + 1];
        if rule.len() < 10 || rule.iter().any(|&c| c != '-') {
            i += 1;
            continue;
        }
        let Some(id_at) = second_column(&lines[i]) else {
            i += 1;
            continue;
        };
        i += 2;
        while i < lines.len() {
            let line = &lines[i];
            if line.len() <= id_at {
                break;
            }
            let name: String = line[..id_at].iter().collect();
            let rest: String = line[id_at..].iter().collect();
            let words: Vec<&str> = rest.split_whitespace().collect();
            if words.len() < 4 {
                break;
            }
            let row = Upgrade {
                name: name.trim().to_string(),
                id: words[0].to_string(),
                version: words[1..words.len() - 2].join(" "),
                available: words[words.len() - 2].to_string(),
                source: words[words.len() - 1].to_string(),
            };
            if !row.name.is_empty() && !out.iter().any(|u| u.id == row.id) {
                out.push(row);
            }
            i += 1;
        }
    }
    out
}

/// Where the header's second word starts.
fn second_column(header: &[char]) -> Option<usize> {
    let first = header.iter().position(|c| !c.is_whitespace())?;
    let gap = first + header[first..].iter().position(|c| c.is_whitespace())?;
    let at = gap + header[gap..].iter().position(|c| !c.is_whitespace())?;
    Some(at)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "Name                                                               Id                           Version             Available            Source\r\n\
------------------------------------------------------------------------------------------------------------------------------------------------\r\n\
Git                                                                Git.Git                      2.55.0.3            2.56.0.4             winget\r\n\
HWiNFO\u{ae} 64                                                         REALiX.HWiNFO                8.50                8.54                 winget\r\n\
Microsoft Teams                                                    Microsoft.Teams              26198.304.4946.9672 26288.2004.5269.3420 winget\r\n\
PowerToys (Preview) x64                                            XP89DCGQ3K6VLD               0.100.2             0.102.3101.0         msstore\r\n\
16 upgrades available.\r\n";

    #[test]
    fn reads_winget_upgrade_as_printed() {
        let rows = parse(SAMPLE);
        assert_eq!(rows.len(), 4);
        assert_eq!(
            rows[0],
            Upgrade {
                name: "Git".into(),
                id: "Git.Git".into(),
                version: "2.55.0.3".into(),
                available: "2.56.0.4".into(),
                source: "winget".into(),
            }
        );
        assert_eq!(rows[1].name, "HWiNFO\u{ae} 64");
        assert_eq!(rows[2].available, "26288.2004.5269.3420");
        assert_eq!(rows[3].source, "msstore");
    }

    #[test]
    fn spinners_ranges_and_a_second_table() {
        let text = "\r   - \r   \\ \rName   Id      Version  Available Source\r\n\
--------------------------------------------\r\n\
Old    Old.App < 1.2    2.0       winget\r\n\
1 upgrades available.\r\n\
\r\n\
The following packages have an upgrade available, but require explicit targeting for upgrade:\r\n\
Name   Id      Version  Available Source\r\n\
--------------------------------------------\r\n\
Pinned Pin.App 1.0      1.1       winget\r\n";
        let rows = parse(text);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].version, "< 1.2");
        assert_eq!(rows[1].id, "Pin.App");
    }

    #[test]
    fn nothing_to_update_is_an_empty_list() {
        assert!(parse("No installed package found matching input criteria.\r\n").is_empty());
        assert!(parse("").is_empty());
    }
}
