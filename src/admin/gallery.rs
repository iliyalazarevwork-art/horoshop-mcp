//! The gallery of ready designs. It lives on another server of Horoshop: the panel gives a
//! token for it, and no cookie of the store goes there.

use super::session::Admin;
use crate::error::{Error, Kind, Result, rejected, unexpected};
use crate::memo::DAY;
use crate::net::Req;
use crate::net::body::query_encode;
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use futures_util::future::try_join_all;
use serde_json::{Map, Value, json};

const GALLERY: &str = "https://dts.ent.horoshop.ua";
/// The empty banners that a design brings with it.
pub const EMPTY_BANNERS: &str = "https://dts.ent.horoshop.ua/banners/";
const TOKEN: &str = "/core-api/admin/jwt/project-jwt";
const CURRENT: &str = "/core-api/admin/app-json/current-design";
const APPLY: &str = "/core-api/admin/app-json/apply-design";
/// More than the gallery has, so one request gives every design.
const ALL: u32 = 1000;

/// The filters of the gallery: the name here, the list of values, the parameter of the search.
pub const FILTERS: [(&str, &str, &str); 3] =
    [("category", "design-category", "designCategory"), ("color", "design-color", "designColor"), ("style", "design-style", "designStyle")];

/// The version of the store that the token carries. The gallery gives only the designs that fit it.
fn version_of(token: &str) -> Option<String> {
    let body = URL_SAFE_NO_PAD.decode(token.split('.').nth(1)?.trim_end_matches('=')).ok()?;
    serde_json::from_slice::<Value>(&body).ok()?["lastMigrationName"].as_str().map(str::to_string)
}

fn design(v: &Value) -> Value {
    // The panel shows the picture with the least weight first.
    let picture = v["previewImages"].as_array().and_then(|l| l.iter().min_by_key(|p| p["weight"].as_i64().unwrap_or(i64::MAX)));
    let picture = picture.and_then(|p| p["link"].as_str()).map(|l| format!("{GALLERY}{l}"));
    json!({ "id": v["id"], "number": v["designNumber"], "name": v["designName"], "demo": v["demoLink"], "picture": picture })
}

impl Admin {
    /// Asks the gallery for several things at once.
    async fn gallery(&self, paths: &[String]) -> Result<Vec<Value>> {
        let v = self.core(Req::get_json(TOKEN)).await?;
        let token = v["project_jwt"].as_str().ok_or_else(|| unexpected("The panel gave no token for the gallery of designs"))?;
        let version = query_encode(&version_of(token).unwrap_or_default());
        let ask = async |path: &String| {
            let req = Req::get_json(format!("{GALLERY}{path}&locale=uk&lastMigrationName={version}")).header("authorization", format!("Bearer {token}"));
            let r = self.http.send(&req, None).await.map_err(|e| Error::new(Kind::Network, format!("The gallery of designs: {}", e.message)))?;
            // An error of the gallery is HTTP 200 with another status inside.
            match r.json() {
                Some(v) if r.ok() && v["status"] == json!(200) => Ok(v["payload"]["items"].as_array().cloned().unwrap_or_default().into()),
                _ => Err(unexpected(format!("The gallery of designs did not answer: HTTP {} {}", r.status, r.snippet()))),
            }
        };
        try_join_all(paths.iter().map(ask)).await
    }

    /// The names of the filters: `{"color": [[1, "Чорний"], …], …}`.
    pub async fn design_filters(&self) -> Result<Value> {
        let ask = async {
            let lists = self.gallery(&FILTERS.map(|(_, list, _)| format!("/api/v2/{list}/list?page=1"))).await?;
            let name = |i: &Value| i["translation"].as_array().into_iter().flatten().find(|t| t["locale"] == "uk").map(|t| t["name"].clone());
            let names = |l: &Value| l.as_array().into_iter().flatten().filter_map(|i| Some(json!([i["id"], name(i)?]))).collect::<Vec<_>>();
            Ok(Value::Object(FILTERS.iter().zip(&lists).map(|((n, ..), l)| (n.to_string(), json!(names(l)))).collect::<Map<_, _>>()))
        };
        self.memo.fact("design-filters", DAY, ask).await
    }

    /// The designs that fit this store. A filter is its parameter and the id of the value.
    pub async fn designs(&self, filters: &[(&str, i64)]) -> Result<Vec<Value>> {
        let key = filters.iter().fold("designs".to_string(), |key, (name, id)| format!("{key}-{name}-{id}"));
        let ask = async {
            let path = filters.iter().fold(format!("/api/v2/design?page=1&perPage={ALL}"), |path, (name, id)| format!("{path}&{name}%5B%5D={id}"));
            let list = self.gallery(&[path]).await?.remove(0);
            let fits = |d: &&Value| d["isActive"] != json!(false) && d["isRemoved"] != json!(true);
            Ok(list.as_array().into_iter().flatten().filter(fits).map(design).collect::<Vec<_>>().into())
        };
        Ok(self.memo.fact(&key, DAY, ask).await?.as_array().cloned().unwrap_or_default())
    }

    /// The number of the design that the store took last, and when. None: the store took none.
    pub async fn design_now(&self) -> Result<Option<(i64, String)>> {
        let v = self.core(Req::get_json(CURRENT)).await?;
        Ok(v["designNumber"].as_i64().map(|n| (n, v["appliedAt"].as_str().unwrap_or("").to_string())))
    }

    /// Puts a design on the store. `id` is not the number that people see.
    pub async fn design_apply(&self, id: i64) -> Result<()> {
        let v = self.core(Req::post_json(APPLY, &json!({ "designId": id }))).await?;
        match v["status"].as_str() {
            None | Some("ok") => Ok(()),
            Some(s) => Err(rejected(format!("The store did not take the design: {s}")).details(v)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_token_says_which_designs_fit_the_store() {
        let token = |claims: &str| format!("x.{}.y", URL_SAFE_NO_PAD.encode(claims));
        assert_eq!(version_of(&token(r#"{"iat":1,"lastMigrationName":"m1_a"}"#)).as_deref(), Some("m1_a"));
        assert_eq!((version_of(&token("{}")), version_of("abc")), (None, None));
    }

    #[test]
    fn a_design_is_short_and_shows_its_first_picture() {
        let v = json!({"id": 438, "designNumber": 473, "designName": "Perloria", "demoLink": "https://design473.horoshop.ua/", "slug": "perloria",
            "previewImages": [{"weight": 3, "link": "/c.webp"}, {"weight": 1, "link": "/a.webp"}]});
        let d = design(&v);
        assert_eq!((&d["number"], &d["picture"], d.get("slug")), (&json!(473), &json!("https://dts.ent.horoshop.ua/a.webp"), None));
        assert!(design(&json!({"id": 1}))["picture"].is_null());
    }
}
