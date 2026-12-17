//! Public scene and panel records, as received by the game's own URLLoaders.
use crate::player::PlayerController;
use ruffle_core::external::Value as Flash;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, RwLock};

#[derive(Default)]
struct Catalog {
    revision: u64,
    items: Vec<Entry>,
}

struct Entry {
    title: String,
    key: String,
    file: String,
    data: String,
    year: Option<u16>,
    estimated: bool,
    hidden: bool,
    region: String,
    favorite_key: String,
    search: String,
}

static CATALOGS: LazyLock<[RwLock<Arc<Catalog>>; 2]> = LazyLock::new(Default::default);

fn year(text: &str) -> Option<u16> {
    for token in text.split(|c: char| !c.is_ascii_digit()) {
        if token.len() == 6 {
            let month = token[2..4].parse::<u16>().ok()?;
            let day = token[4..].parse::<u16>().ok()?;
            if (1..=12).contains(&month) && (1..=31).contains(&day) {
                let y = 2000 + token[..2].parse::<u16>().ok()?;
                if (2010..=2035).contains(&y) {
                    return Some(y);
                }
            }
        } else if token.len() >= 4
            && let Ok(y) = token[..4].parse::<u16>()
            && (2010..=2035).contains(&y)
        {
            return Some(y);
        }
    }
    None
}

fn parse(xml: &str, activity: bool, commented: bool, rows: &mut BTreeMap<String, Entry>) {
    let Ok(doc) = roxmltree::Document::parse(xml) else {
        return;
    };
    let mut labels = BTreeMap::new();
    if !activity {
        for n in doc
            .descendants()
            .filter(|n| n.has_tag_name("m") || n.has_tag_name("g"))
        {
            if let (Some(key), Some(name)) = (n.attribute("nm"), n.attribute("desc")) {
                labels.insert(key, name);
            }
        }
    }
    for n in doc.descendants() {
        if !commented
            && n.is_comment()
            && let Some(fragment) = n.text()
        {
            let tag = if activity { "item" } else { "r" };
            if let Some((_, start)) = fragment.split_once(&format!("<{tag} "))
                && let Some(end) = start.rfind('>')
            {
                parse(
                    &format!("<root><{tag} {}</root>", &start[..=end]),
                    activity,
                    true,
                    rows,
                );
            }
        }
        let (title, key, file, data, region, hidden) = if activity && n.has_tag_name("item") {
            let Some(action) = n
                .children()
                .find(|a| a.has_tag_name("action") && a.attribute("cls") == Some("LoadPanel"))
            else {
                continue;
            };
            let Some(res) = action.children().find(|v| v.has_tag_name("res")) else {
                continue;
            };
            let (Some(file), Some(cls)) = (res.attribute("file"), res.attribute("cls")) else {
                continue;
            };
            if file.is_empty()
                || file.starts_with('/')
                || file.contains([':', '\\'])
                || file.contains("..")
            {
                continue;
            }
            let title = n
                .attribute("tips")
                .filter(|s| !s.trim().is_empty())
                .or_else(|| n.attribute("name"))
                .unwrap_or(cls);
            let region = n.parent().and_then(|s| s.attribute("name")).unwrap_or("");
            (
                title,
                cls,
                file,
                action.attribute("showPanelData").unwrap_or(""),
                region,
                action.attribute("isOpen") == Some("false")
                    || action.attribute("isHide") == Some("true"),
            )
        } else if !activity && n.has_tag_name("r") {
            let Some(key) = n.attribute("nm") else {
                continue;
            };
            let label = n.attribute("desc").unwrap_or("").trim();
            if label.is_empty()
                && !["swf", "mf"]
                    .iter()
                    .any(|&k| n.attribute(k).unwrap_or("").contains("scene"))
            {
                continue;
            }
            let region = labels
                .get(n.attribute("ms").unwrap_or(key))
                .copied()
                .unwrap_or("");
            (
                if label.is_empty() { key } else { label },
                key,
                "",
                "",
                region,
                n.attribute("cansearch") == Some("false"),
            )
        } else {
            continue;
        };
        if key.is_empty() || key.len() > 512 || file.len() > 512 || data.len() > 1024 {
            continue;
        }
        let date = n.attribute("date").and_then(year);
        let y = date
            .or_else(|| year(file))
            .or_else(|| year(n.attribute("swf")?))
            // A trailing four-digit scene ID is not a release date.
            .or_else(|| {
                key.split(|c: char| !c.is_ascii_digit())
                    .filter(|part| matches!(part.len(), 6 | 8))
                    .find_map(year)
            });
        let favorite_key = json!([file, key, data]).to_string();
        let hidden = hidden || commented;
        if rows
            .get(&favorite_key)
            .is_some_and(|old| !old.hidden || hidden)
        {
            continue;
        }
        rows.insert(
            favorite_key.clone(),
            Entry {
                title: title.chars().take(100).collect(),
                key: key.into(),
                file: file.into(),
                data: data.into(),
                region: region.into(),
                year: y,
                estimated: date.is_none(),
                hidden,
                favorite_key,
                search: format!("{title} {key} {file} {region}").to_lowercase(),
            },
        );
    }
}

fn ingest(activity: bool, bytes: &[u8]) {
    let Ok(xml) = std::str::from_utf8(bytes) else {
        return;
    };
    let mut rows = BTreeMap::new();
    parse(xml, activity, false, &mut rows);
    if rows.is_empty() {
        return;
    }
    let mut slot = CATALOGS[activity as usize].write().unwrap();
    *slot = Arc::new(Catalog {
        revision: slot.revision + 1,
        items: rows.into_values().collect(),
    });
}

pub(super) struct Navigation {
    path: PathBuf,
    favorites: BTreeSet<String>,
}

impl Navigation {
    pub(super) fn new(root: &Path) -> Self {
        ruffle_frontend_utils::backends::navigator::install_navigation(ingest);
        let path = root.join("navigation-favorites.json");
        let favorites = std::fs::read(&path)
            .ok()
            .and_then(|v| serde_json::from_slice(&v).ok())
            .unwrap_or_default();
        Self { path, favorites }
    }

    fn list(&self, catalog: &Catalog, args: &Value) -> Value {
        let q = args["q"].as_str().unwrap_or("").trim().to_lowercase();
        let from = args["from"].as_u64().unwrap_or(0);
        let to = args["to"].as_u64().unwrap_or(0);
        let mut found: Vec<_> = catalog
            .items
            .iter()
            .enumerate()
            .filter_map(|(i, item)| {
                if !item.search.contains(&q) || (args["history"] == true && !item.hidden) {
                    return None;
                }
                if (from > 0 || to > 0)
                    && !item
                        .year
                        .is_some_and(|y| u64::from(y) >= from && (to == 0 || u64::from(y) <= to))
                {
                    return None;
                }
                let star = self.favorites.contains(&item.favorite_key);
                (args["favorites"] != true || star).then_some((!star, i))
            })
            .collect();
        found.sort_unstable();
        let pages = found.len().div_ceil(30).max(1);
        let page = (args["page"].as_u64().unwrap_or(0) as usize).min(pages - 1);
        let rows: Vec<_> = found
            .iter()
            .skip(page * 30)
            .take(30)
            .map(|&(plain, i)| {
                let v = &catalog.items[i];
                json!({"index":i,"name":v.title,"key":v.key,"file":v.file,"region":v.region,
                "year":v.year,"estimated":v.estimated,"hidden":v.hidden,"favorite":!plain})
            })
            .collect();
        json!({"total":catalog.items.len(),"count":found.len(),"page":page,"pages":pages,"revision":catalog.revision,"rows":rows})
    }

    fn favorite(&mut self, item: &Entry, enabled: bool) -> Result<Value, String> {
        let mut next = self.favorites.clone();
        if enabled {
            next.insert(item.favorite_key.clone());
        } else {
            next.remove(&item.favorite_key);
        }
        std::fs::create_dir_all(self.path.parent().unwrap()).map_err(|e| e.to_string())?;
        crate::aoqi_storage::atomic_write(&self.path, &serde_json::to_vec(&next).unwrap())
            .map_err(|e| e.to_string())?;
        self.favorites = next;
        Ok(json!({"favorite":enabled}))
    }

    pub(super) fn command(
        &mut self,
        player: &PlayerController,
        name: &str,
        args: &Value,
    ) -> Result<Value, String> {
        let activity = match args["kind"].as_str() {
            Some("map") => false,
            Some("activity") => true,
            _ => return Err("未知目录".into()),
        };
        let catalog = CATALOGS[activity as usize].read().unwrap().clone();
        if name == "navigation.list" {
            return Ok(self.list(&catalog, args));
        }
        if args["revision"] != catalog.revision {
            return Err("目录已更新，请重新选择".into());
        }
        let item = args["index"]
            .as_u64()
            .and_then(|i| catalog.items.get(i as usize))
            .ok_or("未知入口")?;
        if name == "navigation.favorite" {
            return self.favorite(item, args["enabled"].as_bool().ok_or("收藏状态无效")?);
        }
        if crate::wx_services::in_battle() {
            return Err("战斗中无法使用导航".into());
        }
        // Resolve identifiers from the captured XML, never accept arbitrary classes from IPC.
        let args: [&str; 4] = if activity {
            ["", &item.file, &item.key, &item.data]
        } else {
            [item.key.as_str(), "", "", ""]
        };
        let result = player.get().and_then(|mut movie| {
            movie.try_call_internal_interface(
                "onAolaNavigate",
                args.map(|v| Flash::from(v.to_owned())),
            )
        });
        match result {
            Some(Flash::String(v)) if v == "requested" => Ok(json!({"requested":true})),
            Some(Flash::String(v)) if v == "blocked" => Err("战斗中无法使用导航".into()),
            Some(Flash::String(v)) if v == "failed" => Err("游戏无法打开此入口".into()),
            _ => Err("请等待游戏场景加载完成".into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn navigation_large_catalog_filter_and_favorite_restart() {
        let mut map = BTreeMap::new();
        let mut xml = String::from("<config>");
        for i in 0..2051 {
            xml += &format!(r#"<r nm="map{i}" desc="海港{i}" swf="scene/220701/demo"/>"#);
        }
        xml += r#"<r nm="old" desc="旧港" cansearch="false" date="2018/02/01"/></config>"#;
        parse(&xml, false, false, &mut map);
        let c = Catalog {
            revision: 1,
            items: map.into_values().collect(),
        };
        let tmp = std::env::temp_dir().join(format!(
            "aola-navigation-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_micros()
        ));
        let mut nav = Navigation::new(&tmp);
        assert_eq!(
            nav.list(&c, &json!({"q":"海港","from":2022,"to":2022}))["count"],
            2051
        );
        assert_eq!(
            nav.list(&c, &json!({"q":"MAP","page":68}))["rows"]
                .as_array()
                .unwrap()
                .len(),
            11
        );
        assert_eq!(nav.list(&c, &json!({"history":true}))["count"], 1);
        let item = c.items.last().unwrap();
        nav.favorite(item, true).unwrap();
        let nav = Navigation::new(&tmp);
        assert_eq!(nav.list(&c, &json!({}))["rows"][0]["key"], "old");
        std::fs::remove_file(nav.path).unwrap();
        std::fs::remove_dir(tmp).unwrap();
    }
    #[test]
    fn navigation_panel_arguments_comments_and_dedup() {
        let mut rows = BTreeMap::new();
        parse(
            r#"<config><scene name="hub"><item tips="测试"><action cls="LoadPanel" showPanelData="tab_2"><res file="activityres/activity240101/demo" cls="mmo.Demo"/></action></item>
            <!-- <item tips="旧活动"><action cls="LoadPanel"><res file="old" cls="mmo.Old"/></action></item> -->
            <item><action cls="LoadPanel"><res file="https://bad" cls="mmo.Bad"/></action></item></scene></config>"#,
            true,
            false,
            &mut rows,
        );
        assert_eq!(rows.len(), 2);
        let demo = rows.values().find(|v| !v.hidden).unwrap();
        assert_eq!(demo.year, Some(2024));
        assert_eq!(demo.region, "hub");
        assert_eq!(demo.data, "tab_2");
    }
}
