//! Compatible with the original three-field UsageTelemetryRequest. The
//! installation identity and receipts never enter a light profile or an export.
use serde_json::{json, Value};
use windows::core::GUID;
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Usage {
    pub(super) consent_seen: bool,
    pub(super) enabled: bool,
    id: String,
    installed: bool,
    version: String,
    day: String,
}
fn normalized_id(value: &str) -> Option<String> {
    let text = value.trim().to_ascii_lowercase();
    let bytes = text.as_bytes();
    if bytes.len() != 36
        || !matches!(bytes[14], b'1'..=b'5')
        || !matches!(bytes[19], b'8' | b'9' | b'a' | b'b')
    {
        return None;
    }
    bytes
        .iter()
        .enumerate()
        .all(|(i, &b)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                b == b'-'
            } else {
                b.is_ascii_hexdigit()
            }
        })
        .then_some(text)
}
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Receipt {
    pub day: String,
    pub version: String,
}
impl Usage {
    pub(super) fn load(local: Option<&Value>, old: &Value, settings: &Value) -> Self {
        let src = local.unwrap_or(old);
        let id = src["InstallId"].as_str().and_then(normalized_id);
        let enabled = if let Some(local) = local {
            local["enabled"] == true
        } else {
            settings["UserImprovementPlan"]["Enabled"]
                .as_bool()
                .unwrap_or(true)
        };
        Self {
            consent_seen: local.is_some_and(|s| s["noticeSeen"] == true),
            enabled,
            installed: id.is_some() && src["InstallSent"] == true,
            id: id.unwrap_or_default(),
            version: src["LastVersionSent"].as_str().unwrap_or_default().into(),
            day: src["LastHeartbeatDate"].as_str().unwrap_or_default().into(),
        }
    }
    pub(super) fn json(&self) -> Value {
        json!({"enabled":self.enabled,"noticeSeen":self.consent_seen,"InstallId":self.id,"InstallSent":self.installed,"LastVersionSent":self.version,"LastHeartbeatDate":self.day})
    }
    pub(super) fn eligible(&self) -> bool {
        self.enabled && self.consent_seen
    }
    pub(super) fn ensure_id(&mut self) -> bool {
        if !self.eligible() || !self.id.is_empty() {
            return false;
        }
        if let Ok(value) = GUID::new() {
            self.id = normalized_id(&format!("{value:?}")).unwrap_or_default();
        }
        !self.id.is_empty()
    }
    pub(super) fn event(&self, day: &str, version: &str) -> Option<Vec<u8>> {
        if !self.eligible() || self.id.is_empty() {
            return None;
        }
        let event = if !self.installed {
            "install"
        } else if self.version != version {
            "version"
        } else if self.day != day {
            "heartbeat"
        } else {
            return None;
        };
        serde_json::to_vec(&json!({"installId":self.id,"event":event,"version":version})).ok()
    }
    pub(super) fn accept(&mut self, receipt: Receipt) {
        self.installed = true;
        self.day = receipt.day;
        self.version = receipt.version;
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    const ID: &str = "10c38733-f3aa-4c17-a304-4497e120c057";
    #[test]
    fn never_posts_before_notice_or_after_opt_out_and_only_uses_three_fields() {
        let mut u = Usage::load(None, &Value::Null, &Value::Null);
        assert!(u.enabled);
        assert!(!u.ensure_id());
        assert!(u.event("2026-01-01", "0.4.0").is_none());
        u.consent_seen = true;
        assert!(u.ensure_id());
        let id = u.id.clone();
        assert!(normalized_id(&id).is_some());
        for (date, version, kind) in [
            ("2026-01-01", "0.4.0-preview.1", "install"),
            ("2026-01-01", "0.4.0", "version"),
            ("2026-01-02", "0.4.0", "heartbeat"),
        ] {
            let raw = u.event(date, version).unwrap();
            let event: Value = serde_json::from_slice(&raw).unwrap();
            assert_eq!(
                event,
                json!({"installId":id,"version":version,"event":kind})
            );
            // Failure doesn't consume an event.
            assert_eq!(u.event(date, version), Some(raw));
            u.accept(Receipt {
                day: date.into(),
                version: version.into(),
            });
            u = Usage::load(Some(&u.json()), &Value::Null, &Value::Null);
            assert!(u.event(date, version).is_none());
        }
        u.enabled = false;
        assert!(u.event("2027-01-01", "0.7.0").is_none());
    }
    #[test]
    fn migration_honors_an_explicit_legacy_opt_out_and_deduplicates_install() {
        let old = json!({"InstallId":ID.to_uppercase(),"InstallSent":true,"LastHeartbeatDate":"2026-01-01","LastVersionSent":"2.0.0"});
        let settings = json!({"UserImprovementPlan":{"Enabled":false}});
        let mut u = Usage::load(None, &old, &settings);
        assert_eq!(u.id, ID);
        assert!(!u.enabled);
        assert!(!u.consent_seen);
        u.consent_seen = true;
        assert!(u.event("2026-01-02", "0.4.0").is_none());
        u.enabled = true;
        let payload: Value =
            serde_json::from_slice(&u.event("2026-01-02", "0.4.0").unwrap()).unwrap();
        assert_eq!(payload["event"], "version");
        assert_eq!(payload["installId"], ID);
        for invalid in [
            "",
            "some app name",
            "00000000-0000-0000-0000-000000000000",
            "10c38733-f3aa-4c17-x304-4497e120c057",
        ] {
            assert!(normalized_id(invalid).is_none());
        }
    }
}
