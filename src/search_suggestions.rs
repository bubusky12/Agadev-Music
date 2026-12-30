//! Anonymous typeahead results. Read only the public suggestion sections,
//! never history rows, menus or nested navigation targets.
use super::*;

const LIMIT: usize = 6;

pub(crate) fn fetch(query: &str, region: &str) -> Result<(Vec<String>, Vec<Item>), String> {
    let region = region.trim().to_ascii_uppercase();
    let query = query.trim();
    if region.len() != 2 || !region.bytes().all(|b| b.is_ascii_uppercase()) {
        return Err("Region harus terdiri dari dua huruf.".into());
    }
    if !valid_text(query) || query.contains("://") {
        return Ok((vec![], vec![]));
    }
    let page = web_remix(
        "music/get_search_suggestions",
        json!({"input": query}),
        &region,
    )?;
    Ok(suggestions(&page))
}

fn valid_text(text: &str) -> bool {
    !text.is_empty() && text.chars().take(201).count() <= 200 && !text.chars().any(char::is_control)
}

fn suggestions(page: &V) -> (Vec<String>, Vec<Item>) {
    let mut phrases = Vec::new();
    let mut tracks: Vec<Item> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let sections = page["contents"].as_array().into_iter().flatten();
    for section in sections {
        let Some(rows) = section["searchSuggestionsSectionRenderer"]["contents"].as_array() else {
            continue;
        };
        for row in rows {
            if phrases.len() == LIMIT && tracks.len() == LIMIT {
                return (phrases, tracks);
            }
            if let Some(s) = row
                .get("searchSuggestionRenderer")
                .filter(|_| phrases.len() < LIMIT)
            {
                let text = label(&s["suggestion"]);
                let phrase = if text.trim().is_empty() {
                    s["navigationEndpoint"]["searchEndpoint"]["query"]
                        .as_str()
                        .unwrap_or_default()
                        .trim()
                } else {
                    text.trim()
                };
                if valid_text(phrase) && seen.insert(phrase.to_lowercase()) {
                    phrases.push(phrase.to_owned());
                }
            }
            if tracks.len() == LIMIT {
                continue;
            }
            let Some(v) = row
                .get("musicResponsiveListItemRenderer")
                .or_else(|| row.get("musicTwoRowItemRenderer"))
            else {
                continue;
            };
            if v["isPlayable"] == false
                || !v["unplayableText"].is_null()
                || v["playabilityStatus"]["status"]
                    .as_str()
                    .is_some_and(|status| status != "OK")
                || v["musicItemRendererDisplayPolicy"]
                    == "MUSIC_ITEM_RENDERER_DISPLAY_POLICY_GREY_OUT"
            {
                continue;
            }
            if let Some(item) =
                card(v, "").filter(|t| t.song() && !tracks.iter().any(|other| other.id == t.id))
            {
                tracks.push(item);
            }
        }
    }
    (phrases, tracks)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn section(rows: Vec<V>) -> V {
        json!({"searchSuggestionsSectionRenderer": {"contents": rows}})
    }
    fn phrase(q: &str) -> V {
        json!({"searchSuggestionRenderer": {"navigationEndpoint": {"searchEndpoint": {"query": q}}}})
    }
    fn song(id: &str) -> V {
        json!({"musicResponsiveListItemRenderer":{
            "playlistItemData":{"videoId":id},
            "flexColumns":[
                {"musicResponsiveListItemFlexColumnRenderer":{"text":{"runs":[{"text":"Sample title"}]}}},
                {"musicResponsiveListItemFlexColumnRenderer":{"text":{"simpleText":"Song • Artist"}}}
            ],
            "thumbnail":{"musicThumbnailRenderer":{"thumbnail":{"thumbnails":[{"url":"small"},{"url":"large"}]}}}
        }})
    }

    #[test]
    fn keeps_order_of_public_suggestions_and_rich_results() {
        let rich = json!({"musicTwoRowItemRenderer":{
            "title":{"simpleText":"Sample video"},
            "subtitle":{"simpleText":"Video • Creator"},
            "navigationEndpoint":{"watchEndpoint":{"videoId":"video000001"}}
        }});
        let page = json!({"contents":[
            section(vec![
                json!({"searchSuggestionRenderer":{"suggestion":{"runs":[{"text":"Demo "},{"text":"track","bold":true}]}}}),
                phrase("demo TRACK"),phrase(" 音楽 "),phrase("  "),
                json!({"historySuggestionRenderer":{"suggestion":{"simpleText":"private"}}})
            ]),
            section(vec![song("demo0000001"),rich,song("demo0000001")])
        ]});
        let (phrases, tracks) = suggestions(&page);
        assert_eq!(phrases, ["Demo track", "音楽"]);
        assert_eq!(tracks.len(), 2);
        assert_eq!(tracks[0].title, "Sample title");
        assert_eq!(tracks[0].subtitle, "Song • Artist");
        assert_eq!(tracks[0].image, "large");
        assert_eq!(tracks[1].kind, Kind::Video);
    }
    #[test]
    fn ignores_malformed_and_unplayable_rows_and_caps_both_lists() {
        let mut blocked = song("demo0000001");
        blocked["musicResponsiveListItemRenderer"]["isPlayable"] = json!(false);
        let mut rows = vec![
            song("bad"),
            blocked,
            phrase("bad\ntext"),
            phrase(&"x".repeat(201)),
            json!({"menu":song("demo0000002")}),
        ];
        for i in 0..12 {
            rows.push(phrase(&format!("Demo {i}")));
            rows.push(song(&format!("{i:011}")));
        }
        let (phrases, tracks) = suggestions(&json!({"contents":[section(rows)]}));
        assert_eq!((phrases.len(), tracks.len()), (LIMIT, LIMIT));
        assert_eq!(phrases[5], "Demo 5");
        assert_eq!(tracks[5].id, "00000000005");
        assert_eq!(suggestions(&V::Null), (vec![], vec![]));
    }
}
