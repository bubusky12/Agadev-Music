//! Anonymous radio metadata for one track. No account or playlist session is used.
use super::*;
use crate::stream;

const MAX_SONGS: usize = 25;

pub(crate) fn related(video: &str, region: &str) -> Result<Vec<Item>, String> {
    let region = region.trim().to_ascii_uppercase();
    if !stream::video_id(video)
        || region.len() != 2
        || !region.bytes().all(|b| b.is_ascii_uppercase())
    {
        return Err("ID atau region radio tidak valid.".into());
    }
    let page = web_remix(
        "next",
        json!({
            "videoId": video,
            "playlistId": format!("RDAMVM{video}"),
            "isAudioOnly": true,
            "enablePersistentPlaylistPanel": true,
        }),
        &region,
    )?;
    Ok(candidates(&page, video))
}

fn candidates(page: &V, seed: &str) -> Vec<Item> {
    // Do not walk all video IDs. Alternate versions, menus and ads can
    // contain playable IDs unrelated to the ordered radio recommendations.
    let Some(rows) = find(&page["contents"], "playlistPanelRenderer", &|p| {
        p["contents"].is_array()
    })
    .and_then(|panel| panel["contents"].as_array()) else {
        return vec![];
    };
    let mut seen = std::collections::HashSet::from([seed]);
    rows.iter()
        .filter_map(|entry| {
            let row = entry.get("playlistPanelVideoRenderer").or_else(|| {
                entry["playlistPanelVideoWrapperRenderer"]["primaryRenderer"]
                    .get("playlistPanelVideoRenderer")
            })?;
            let endpoint = &row["navigationEndpoint"]["watchEndpoint"];
            let id = row["videoId"]
                .as_str()
                .or_else(|| endpoint["videoId"].as_str())?;
            if !stream::video_id(id)
                || endpoint["videoId"].as_str().is_some_and(|v| v != id)
                || row["isPlayable"] == false
                || !row["unplayableText"].is_null()
                || row["playabilityStatus"]["status"]
                    .as_str()
                    .is_some_and(|s| s != "OK")
                || endpoint["watchEndpointMusicSupportedConfigs"]["watchEndpointMusicConfig"]
                    ["musicVideoType"]
                    == "MUSIC_VIDEO_TYPE_PODCAST_EPISODE"
            {
                return None;
            }
            let title = label(&row["title"]);
            if title.trim().is_empty() || !seen.insert(id) {
                return None;
            }
            let mut subtitle = label(&row["shortBylineText"]);
            if subtitle.trim().is_empty() {
                subtitle = label(&row["longBylineText"]);
            }
            let image = row["thumbnail"]["thumbnails"]
                .as_array()
                .and_then(|images| images.iter().rev().find_map(|image| image["url"].as_str()))
                .unwrap_or_default();
            Some(Item {
                id: id.into(),
                title: title.trim().into(),
                subtitle: subtitle.trim().into(),
                kind: if video_type(row, id) == Some(true) {
                    Kind::Video
                } else {
                    Kind::Song
                },
                image: image.into(),
                shelf: "Smart Autoplay".into(),
            })
        })
        .take(MAX_SONGS)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(id: &str) -> V {
        json!({"playlistPanelVideoRenderer": {
            "videoId": id, "title": {"runs": [{"text": "Demo"}]},
            "longBylineText": {"simpleText": "Artist • Album"}
        }})
    }

    fn page(rows: Vec<V>) -> V {
        json!({"contents": {"musicQueueRenderer": {"content": {"playlistPanelRenderer": {"contents": rows}}}}})
    }

    #[test]
    fn radio_keeps_only_playable_primary_rows_in_order() {
        let mut blocked = row("aaaaaaaaaaa");
        blocked["playlistPanelVideoRenderer"]["isPlayable"] = json!(false);
        let mut invalid = row("bbbbbbbbbbb");
        invalid["playlistPanelVideoRenderer"]["title"] = json!({"simpleText":" "});
        let mut video = row("ccccccccccc");
        let v = &mut video["playlistPanelVideoRenderer"];
        v["navigationEndpoint"] = json!({"watchEndpoint":{
            "videoId":"ccccccccccc",
            "watchEndpointMusicSupportedConfigs":{"watchEndpointMusicConfig":{"musicVideoType":"MUSIC_VIDEO_TYPE_OMV"}}
        }});
        v["shortBylineText"] = json!({"runs":[{"text":"Creator"}]});
        v["thumbnail"] = json!({"thumbnails":[{"url":"small"},{"url":"large"}]});
        let wrapped = json!({"playlistPanelVideoWrapperRenderer":{
            "primaryRenderer":video, "counterpart":[row("ddddddddddd")]
        }});
        let seed = "seedseed123";
        let data = page(vec![
            row(seed),
            row("bad"),
            blocked,
            invalid,
            wrapped,
            row("ccccccccccc"),
            row("eeeeeeeeeee"),
            json!({"menu":row("fffffffffff")}),
        ]);
        let result = candidates(&data, seed);
        assert_eq!(result.len(), 2);
        assert_eq!(result[0].kind, Kind::Video);
        assert_eq!(result[0].subtitle, "Creator");
        assert_eq!(result[0].image, "large");
        assert_eq!(result[1].kind, Kind::Song);
        assert_eq!(result[1].subtitle, "Artist • Album");
        assert_eq!(result[1].id, "eeeeeeeeeee");
    }

    #[test]
    fn radio_is_bounded_and_missing_panels_are_empty() {
        assert!(candidates(&json!({"contents":row("abcdefghijk")}), "seedseed123").is_empty());
        let data = page((0..60).map(|i| row(&format!("{i:011}"))).collect());
        assert_eq!(candidates(&data, "seedseed123").len(), MAX_SONGS);
    }
}
