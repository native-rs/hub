use super::ID;
use serde_json::{Value, json};
pub(super) fn products(data: &Value) -> Vec<Value> {
    let mut list: Vec<Value> =
        serde_json::from_str(include_str!("../catalog.v1.json")).expect("catalog");
    for m in data["manifests"].as_array().into_iter().flatten() {
        if m["id"] == ID {
            continue;
        }
        if let Some(p) = list.iter_mut().find(|p| p["id"] == m["id"]) {
            for key in ["name", "help", "tags", "about"] {
                if m[key].is_string() {
                    p[key] = m[key].clone();
                }
            }
        } else {
            list.push(m.clone())
        }
    }
    for a in data["apps"].as_array().into_iter().flatten() {
        if a["id"] == ID {
            continue;
        }
        if !list.iter().any(|p| p["id"] == a["id"]) {
            list.push(json!({"id":a["id"],"name":a["name"],"help":"Установлено отдельно"}))
        }
        if let Some(p) = list.iter_mut().find(|p| p["id"] == a["id"]) {
            p["app"] = a.clone();
        }
    }
    if data["preferences"]["alphabetical"] == true {
        list.sort_by_cached_key(|p| p["name"].as_str().unwrap_or("").to_lowercase());
    }
    list
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn static_cards_are_not_installations() {
        let rows = products(&json!({}));
        assert!(rows.iter().all(|p| p["app"].is_null()));
        assert!(
            rows.iter()
                .any(|p| p["id"] == "native.term" && p["planned"] == true)
        );
        assert!(
            rows.iter()
                .any(|p| p["id"] == "native.pack" && p["tags"].as_str().unwrap().contains("7z"))
        );
    }
    #[test]
    fn discovery_keeps_disabled_apps_and_never_lists_hub_as_a_client() {
        let data = json!({"apps":[{"id":"native.hub"},{"id":"native.extra","name":"Beta","enabled":false},{"id":"native.path","enabled":true}],"manifests":[{"id":"native.path","name":"Alpha","help":"Files"},{"id":"native.hub"}],"preferences":{"alphabetical":true}});
        let rows = products(&data);
        assert!(rows.iter().all(|p| p["id"] != ID));
        let mut path = rows.iter().filter(|p| p["id"] == "native.path");
        assert_eq!(path.next().unwrap()["help"], "Files");
        assert!(path.next().is_none());
        assert!(
            rows.iter()
                .any(|p| p["id"] == "native.extra" && p["app"]["enabled"] == false)
        );
    }
}
