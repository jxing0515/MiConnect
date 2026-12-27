use super::*;
use std::collections::HashMap;
pub(super) const RESULT: &str = "smartshare.deviceInfo.event.phoneBatteryLevelResult";
pub(super) const UPDATE: &str = "smartshare.deviceInfo.event.updateBatteryLevel";
const GET: &str = "smartshare.deviceInfo.getDeviceBatteryLevel";

#[derive(Default, Clone)]
pub(super) struct Levels {
    values: HashMap<String, (u8, Instant)>,
    attempts: HashMap<String, Instant>,
    dirty: bool,
}
fn key(d: &Value) -> Option<String> {
    ["idhash", "idHash", "deviceId", "id", "devId"]
        .iter()
        .find_map(|k| desktop::attr(d, k))
}
fn capable(d: &Value) -> bool {
    ["displayedFeatures", "features"].iter().any(|k| {
        let f = &d[k];
        f["batteryLevel"] == true
            || f == "batteryLevel"
            || f.as_array()
                .is_some_and(|a| a.iter().any(|x| x == "batteryLevel"))
    })
}
impl Levels {
    pub(super) fn value(&self, d: &Value) -> Option<u8> {
        let (n, time) = self.values.get(&key(d)?.to_ascii_lowercase())?;
        (time.elapsed() < Duration::from_secs(300)).then_some(*n)
    }
    pub(super) fn expire(&mut self) -> bool {
        let before = self.values.len();
        self.values
            .retain(|_, (_, time)| time.elapsed() < Duration::from_secs(300));
        before != self.values.len()
    }
    pub(super) fn invalidate(&mut self) {
        self.dirty = true;
    }
}
impl Cache {
    fn live(&self) -> impl Iterator<Item = &Value> {
        self.catalog.iter().flat_map(|s| &s.devices).filter(|d| {
            self.connections
                .as_ref()
                .is_some_and(|s| s.devices.iter().any(|v| desktop::same(d, v)))
        })
    }
    pub(super) fn level_event(&mut self, method: &str, p: &Value) -> bool {
        if p["subscribed"] == true {
            return false;
        }
        if method == UPDATE {
            self.levels.invalidate();
            return false;
        }
        let Some(n) = desktop::attr(p, "batteryLevel")
            .and_then(|s| s.parse::<u8>().ok())
            .filter(|n| *n <= 100)
        else {
            return false;
        };
        let target = self.live().find(|d| desktop::same(d, p)).and_then(key);
        if let Some(id) = target {
            self.levels
                .values
                .insert(id.to_ascii_lowercase(), (n, Instant::now()));
            self.revision += 1;
            return true;
        }
        false
    }
    pub(super) fn level_requests(&mut self) -> Vec<String> {
        if !std::mem::take(&mut self.levels.dirty) {
            return vec![];
        }
        let ids: Vec<_> = self
            .live()
            .filter(|d| {
                capable(d)
                    || (desktop::attr(d, "deviceType").as_deref() == Some("1")
                        && d["displayedFeatures"]["batteryLevel"] != false
                        && d["features"]["batteryLevel"] != false
                        && key(d).is_some_and(|id| {
                            !self.levels.attempts.contains_key(&id.to_ascii_lowercase())
                        }))
            })
            .filter_map(key)
            .take(16)
            .collect();
        let mut out = vec![];
        for id in ids {
            let normalized = id.to_ascii_lowercase();
            if self
                .levels
                .attempts
                .get(&normalized)
                .is_some_and(|t| t.elapsed() < Duration::from_secs(5))
            {
                continue;
            }
            self.levels.attempts.insert(normalized, Instant::now());
            out.push(id);
        }
        out
    }
    pub(super) fn prune_levels(&mut self) {
        let live: Vec<_> = self
            .live()
            .filter_map(key)
            .map(|k| k.to_ascii_lowercase())
            .collect();
        self.levels.values.retain(|k, _| live.contains(k));
        self.levels.attempts.retain(|k, _| live.contains(k));
        self.levels.invalidate();
    }
}
pub(super) fn report(c: &Cache) {
    for d in c.catalog.iter().flat_map(|s| &s.devices) {
        println!(
            "kind={} capable={} online={} keyed={} battery={:?}",
            d["deviceType"],
            capable(d),
            c.live().any(|v| desktop::same(v, d)),
            key(d).is_some(),
            c.levels.value(d)
        );
    }
}
pub(super) async fn request(pid: u32, id: String) -> bool {
    rpc(Some(pid), GET, json!({"deviceId":id})).await.is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn online() -> Cache {
        let mut c = Cache::default();
        c.update(LIST,&json!({"devicesAreCached":false,"devices":[{"id":7,"idHash":"Ab","features":["batteryLevel"]},{"id":8}]}),0).unwrap();
        c.update(
            CONNECTION,
            &json!({"devices":[{"deviceId":"7"},{"id":8}]}),
            0,
        )
        .unwrap();
        c
    }
    #[test]
    fn capability_aliases_and_throttling() {
        let mut c = online();
        assert_eq!(c.level_requests(), ["Ab"]);
        c.level_event(UPDATE, &json!({}));
        assert!(c.level_requests().is_empty());
        assert!(c.level_event(RESULT, &json!({"deviceId":"ab","batteryLevel":"0"})));
        assert_eq!(
            View::from_cache(&c, true, false).devices[0].battery,
            Some(0)
        );
        assert!(!c.level_event(RESULT, &json!({"deviceId":7,"batteryLevel":101})));
        assert!(!c.level_event(RESULT, &json!({"deviceId":"unknown","batteryLevel":30})));
    }
    #[test]
    fn unadvertised_phone_once_per_connection() {
        let mut c = online();
        c.update(CHANGED,&json!({"devices":[{"id":7,"deviceType":1},{"id":8,"deviceType":1,"features":{"batteryLevel":false}}]}),0).unwrap();
        assert_eq!(c.level_requests(), ["7"]);
        *c.levels.attempts.get_mut("7").unwrap() -= Duration::from_secs(8);
        c.levels.invalidate();
        assert!(c.level_requests().is_empty());
        c.update(CONNECTION, &json!({"devices":[]}), 0).unwrap();
        c.update(CONNECTION, &json!({"devices":[{"id":7}]}), 0)
            .unwrap();
        assert_eq!(c.level_requests(), ["7"]);
    }
    #[test]
    fn expired_and_disconnected() {
        let mut c = online();
        let p = json!({"deviceId":7,"batteryLevel":100});
        assert!(c.level_event(RESULT, &p));
        c.levels.values.get_mut("ab").unwrap().1 -= Duration::from_secs(301);
        assert!(c.levels.expire());
        assert!(c.level_event(RESULT, &p));
        c.update(CONNECTION, &json!({"devices":[]}), 0).unwrap();
        assert!(c.levels.values.is_empty());
        assert!(!c.level_event(RESULT, &p));
    }
}
