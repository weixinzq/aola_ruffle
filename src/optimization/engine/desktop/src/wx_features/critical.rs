//! Read-only multi-hit statistics. Count attack segments, not HP changes.
use serde_json::{Value, json};
use std::collections::BTreeMap;

#[derive(Default)]
struct Counts {
    hits: u64,
    crits: u64,
}

#[derive(Default)]
struct Side {
    skills: BTreeMap<i64, (String, Counts)>,
    turn: Counts,
    last: Counts,
}

#[derive(Default)]
pub(super) struct Critical {
    enabled: bool,
    cumulative: bool,
    sides: [Side; 2],
}

impl Critical {
    pub(super) fn configure(&mut self, args: &Value) -> Result<Value, String> {
        match args["action"].as_str() {
            Some("enable") => self.enabled = args["value"].as_bool().ok_or("InvalidArguments")?,
            Some("cumulative") => {
                self.cumulative = args["value"].as_bool().ok_or("InvalidArguments")?
            }
            Some("reset") => self.sides = Default::default(),
            _ => return Err("InvalidArguments".into()),
        }
        Ok(self.snapshot())
    }

    pub(super) fn observe(
        &mut self,
        cmd: &str,
        param: &Value,
        owner: impl FnOnce() -> Option<bool>,
    ) {
        if matches!(cmd, "2303" | "2401") {
            for side in &mut self.sides {
                if !self.cumulative {
                    side.skills.clear();
                }
                side.turn = Counts::default();
                side.last = Counts::default();
            }
        }
        if !self.enabled {
            return;
        }
        if cmd == "2402" {
            for side in &mut self.sides {
                side.last = std::mem::take(&mut side.turn);
            }
            return;
        }
        if cmd != "2411" {
            return;
        }
        let Some(own) = owner() else { return };
        let Some(id) = param["id"]
            .as_i64()
            .or_else(|| param["id"].as_str()?.parse().ok())
        else {
            return;
        };
        let desc = param["desc"].as_str().unwrap_or_default();
        let meta = desc
            .split_once('<')
            .and_then(|(_, v)| v.split_once('>'))
            .map(|(v, _)| v)
            .unwrap_or("");
        let mut parts = meta.split('#');
        let name = parts.next().unwrap_or("").trim();
        if parts
            .nth(1)
            .and_then(|s| s.split('|').nth(1))
            .and_then(|v| v.parse::<i64>().ok())
            .is_some_and(|power| power <= 0)
        {
            return;
        }
        let mut hits = 0;
        let mut crits = 0;
        for target in param["pmmList"].as_array().into_iter().flatten() {
            for hit in target["hpType"].as_str().unwrap_or("").split(',') {
                match hit.trim() {
                    "0" => hits += 1,
                    "1" => {
                        hits += 1;
                        crits += 1;
                    }
                    _ => {}
                }
            }
        }
        if hits == 0 {
            return;
        }
        let side = &mut self.sides[usize::from(own)];
        let (label, total) = side.skills.entry(id).or_default();
        if !name.is_empty() {
            *label = name.chars().take(80).collect();
        }
        for count in [total, &mut side.turn] {
            count.hits += hits;
            count.crits += crits;
        }
    }

    pub(super) fn snapshot(&self) -> Value {
        let summary = |s: &Side| {
            let skills = s
                .skills
                .iter()
                .map(|(id, (name, n))| json!({"id":id,"name":name,"hits":n.hits,"crits":n.crits}))
                .collect::<Vec<_>>();
            json!({"skills":skills,"last":{"hits":s.last.hits,"crits":s.last.crits}})
        };
        json!({"enabled":self.enabled,"cumulative":self.cumulative,"enemy":summary(&self.sides[0]),"own":summary(&self.sides[1])})
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn segments_turns_reset_and_pause() {
        let mut stats = Critical::default();
        let mut action = json!({"id":44,"desc":"<测试#44#1|135|0|4|1|>","pmmList":[{"hpType":"2,0,1,0,0"},{"hpType":"1,3,5"}]});
        stats.observe("2411", &action, || {
            panic!("disabled stats must not resolve attacker")
        });
        stats
            .configure(&json!({"action":"enable","value":true}))
            .unwrap();
        stats.observe("2411", &action, || Some(true));
        action["desc"] = json!("<辅助#44#1|0|0|0|0|>");
        stats.observe("2411", &action, || Some(false));
        stats.observe("2402", &Value::Null, || None);
        let snap = stats.snapshot();
        assert_eq!(snap["own"]["last"], json!({"hits":5,"crits":2}));
        assert_eq!(snap["enemy"]["skills"], json!([]));
        stats
            .configure(&json!({"action":"cumulative","value":true}))
            .unwrap();
        stats.observe("2303", &Value::Null, || None);
        assert_eq!(stats.snapshot()["own"]["skills"][0]["hits"], 5);
        stats.configure(&json!({"action":"reset"})).unwrap();
        assert_eq!(stats.snapshot()["own"]["skills"], json!([]));
    }
}
