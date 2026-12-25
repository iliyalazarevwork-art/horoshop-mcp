//! The banners of a store, by the requests of the new panel: one request gives all of them
//! with their texts and pictures, one request saves a banner together with its picture.

use super::session::Admin;
use crate::error::{Result, unexpected};
use crate::net::{File, Multipart, Req};
use crate::schema::text_of;
use reqwest::Method;
use serde_json::{Map, Value, json};

const LIST: &str = "/core-api/admin/banners?perPage=1000";
const CREATE: &str = "/core-api/admin/banner";
const UPDATE: &str = "/core-api/admin/banner-update";
const SORT: &str = "/core-api/admin/banners-sort";

/// A banner in one language.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Side {
    pub lang: i64,
    pub iso: String,
    pub title: String,
    /// The picture, the link and the texts, as the store keeps them: one JSON text.
    pub settings: String,
}

impl Side {
    pub fn values(&self) -> Map<String, Value> {
        // PHP writes an empty object as «[]».
        serde_json::from_str::<Value>(&self.settings).ok().and_then(|v| v.as_object().cloned()).unwrap_or_default()
    }

    pub fn set(&mut self, values: Map<String, Value>) {
        self.settings = Value::Object(values).to_string();
    }

    pub fn picture(&self) -> Option<String> {
        self.values().get("image").and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_string)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Banner {
    /// 0: the store does not have it yet.
    pub id: i64,
    pub section: String,
    pub template: String,
    pub enabled: bool,
    /// Ids of the pages with this banner.
    pub pages: Vec<String>,
    pub sides: Vec<Side>,
    /// The number in the list of all banners. For a new banner: the number in its place.
    pub rank: i64,
}

impl Banner {
    fn parse(v: &Value) -> Option<Banner> {
        let side = |l: &Value| Side {
            lang: l["languageId"].as_i64().unwrap_or(0),
            iso: text_of(&l["iso"]),
            title: text_of(&l["title"]),
            settings: l["settings"].as_str().map_or_else(|| l["settings"].to_string(), str::to_string),
        };
        Some(Banner {
            id: text_of(&v["id"]).parse().ok()?,
            section: text_of(&v["section"]),
            template: text_of(&v["template"]),
            enabled: v["enabled"] == json!(true),
            pages: v["pages"].as_array().into_iter().flatten().map(|p| text_of(&p["id"])).collect(),
            sides: v["localizable"].as_array().into_iter().flatten().map(side).collect(),
            rank: v["sortorder"].as_i64().unwrap_or(0),
        })
    }

    fn form(&self, picture: Option<Picture>) -> Multipart {
        let mut m = Multipart::new();
        if self.id > 0 {
            m.text("id", &self.id.to_string());
        } else {
            m.text("sectionSortOrder", &self.rank.to_string());
        }
        m.text("enabled", if self.enabled { "true" } else { "false" }).text("section", &self.section).text("template", &self.template);
        for page in &self.pages {
            m.text("page[]", page);
        }
        if self.pages.is_empty() {
            // Without this field the store keeps the old pages.
            m.text("page[]", "");
        }
        for (i, s) in self.sides.iter().enumerate() {
            m.text(&format!("localizable[{i}][languageId]"), &s.lang.to_string());
            m.text(&format!("localizable[{i}][title]"), &s.title);
            m.text(&format!("localizable[{i}][settings]"), &s.settings);
            if let Some((_, file)) = picture.filter(|(langs, _)| langs.contains(&s.lang)) {
                m.file(&format!("localizable[{i}][image]"), file);
            }
        }
        m
    }
}

/// A new picture and the languages that get it.
pub type Picture<'a> = (&'a [i64], &'a File);

impl Admin {
    /// Every banner, in the order of the site.
    pub async fn banners(&self) -> Result<Vec<Banner>> {
        let v = self.core(Req::get_json(LIST)).await?;
        let items = v["items"].as_array().ok_or_else(|| unexpected("The panel gave no list of banners"))?;
        let mut all: Vec<Banner> = items.iter().filter_map(Banner::parse).collect();
        all.sort_by_key(|b| b.rank);
        Ok(all)
    }

    /// Creates the banner when its id is 0, and gives the id.
    pub async fn banner_save(&self, b: &Banner, picture: Option<Picture<'_>>) -> Result<i64> {
        let path = if b.id > 0 { UPDATE } else { CREATE };
        let v = self.core(Req::post_multipart(path, b.form(picture))).await?;
        if b.id > 0 {
            return Ok(b.id);
        }
        text_of(&v["id"]).parse().map_err(|_| unexpected("The store took the banner but gave no id for it"))
    }

    pub async fn banner_delete(&self, id: i64) -> Result<()> {
        let req = Req { method: Method::DELETE, ..Req::get_json(format!("{CREATE}?id={id}")) };
        self.core(req).await.map(|_| ())
    }

    /// The new order of all banners of one place.
    pub async fn banners_sort(&self, ids: &[i64]) -> Result<()> {
        let list: Vec<Value> = ids.iter().enumerate().map(|(i, id)| json!({ "id": id, "sectionSortOrder": i + 1 })).collect();
        self.core(Req::post_json(SORT, &json!({ "banners": list }))).await.map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_banner_goes_back_as_it_came() {
        let v = json!({"id": 13, "section": "banner_line_1", "template": "image", "enabled": true, "sortorder": 1, "pages": [{"id": "1", "title": "Home"}],
            "localizable": [{"title": "Sale", "settings": "{\"image\":\"\\/a.jpg\",\"x\":1}", "languageId": 3, "iso": "uk"}, {"title": "", "settings": "[]", "languageId": 1, "iso": "ru"}]});
        let b = Banner::parse(&v).unwrap();
        assert_eq!((b.id, b.enabled, b.pages.as_slice(), b.sides[0].picture().as_deref()), (13, true, ["1".to_string()].as_slice(), Some("/a.jpg")));
        assert!(b.sides[1].values().is_empty() && b.sides[1].picture().is_none());
        let file = File { filename: "b.png".into(), content_type: "image/png".into(), bytes: vec![1] };
        let body = String::from_utf8(b.form(Some((&[1], &file))).finish().1).unwrap();
        assert!(body.contains("name=\"id\"\r\n\r\n13\r\n") && body.contains("name=\"page[]\"\r\n\r\n1\r\n"));
        assert!(
            body.contains("name=\"localizable[0][settings]\"\r\n\r\n{\"image\":\"\\/a.jpg\",\"x\":1}\r\n"),
            "the text of the other language is the same: {body}"
        );
        assert!(body.contains("name=\"localizable[1][image]\"; filename=\"b.png\"") && !body.contains("localizable[0][image]"));
        let everywhere = String::from_utf8(Banner { pages: vec![], ..b }.form(None).finish().1).unwrap();
        assert!(everywhere.contains("name=\"page[]\"\r\n\r\n\r\n"), "an empty list must reach the store: {everywhere}");
    }
}
