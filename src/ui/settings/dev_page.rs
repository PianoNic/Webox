//! Settings > Development (Webox only): crash, error and log reports to GlitchTip / Sentry (platform/telemetry.rs).
//! Changes apply at once: the switches on click, the DSN when its field loses focus (or on Enter).
use super::kit::{self, section};
use super::pages_a::text_note;
use crate::platform::telemetry::{self, Status, KEY_DSN, KEY_LOGS, KEY_ON};
use crate::*;

impl App {
    pub(super) fn page_development(&mut self, ui: &mut egui::Ui, t: &Th, now: f64) {
        section(ui, t, "Error reporting", "Send crashes, errors and the debug log to a Sentry-compatible server such as GlitchTip. E-mail addresses, URL paths, tokens and ids are removed before anything leaves the app.", true, |ui| {
            if self.pcheck(ui, t, KEY_ON, false, "Send errors and logs") { telemetry::configure(&self.settings); }
            ui.add_space(8.0);
            ui.label(RichText::new("DSN").size(kit::SECOND).color(t.text2));
            ui.add_space(2.0);
            let mut dsn = self.ss(KEY_DSN, "");
            let r = kit::text_field(ui, t, &mut dsn, "https://key@glitchtip.example.com/1", 480.0);
            if r.changed() { self.sset(KEY_DSN, json!(dsn)); }
            if r.lost_focus() { telemetry::configure(&self.settings); }
            ui.add_space(8.0);
            if self.pcheck(ui, t, KEY_LOGS, true, "Also send the debug log as logs") { telemetry::configure(&self.settings); }
            kit::check_desc(ui, t, "Off: debug-log lines only travel along with an error, as its last 100 breadcrumbs.");
            ui.add_space(8.0);
            ui.label(RichText::new("Log level").size(kit::SECOND).color(t.text2));
            ui.add_space(2.0);
            if self.pcombo(ui, t, telemetry::KEY_LOG_LEVEL, telemetry::LOG_LEVEL_DEFAULT, &[("debug", "Debug (every live event)"), ("info", "Info"), ("warn", "Warnings and errors")], 240.0).is_some() {
                telemetry::configure(&self.settings);
            }
            ui.add_space(8.0);
            ui.label(RichText::new("Trace cloud requests").size(kit::SECOND).color(t.text2));
            ui.add_space(2.0);
            if self.pcombo(ui, t, telemetry::KEY_TRACES, telemetry::TRACES_DEFAULT, &[("0", "Off"), ("0.1", "10 % of requests"), ("0.5", "50 % of requests"), ("1", "Every request")], 240.0).is_some() {
                telemetry::configure(&self.settings);
            }
            kit::check_desc(ui, t, "Each job of the cloud connection (loading spaces, sending, live events, ...) as a transaction, its HTTP calls as spans.");
            ui.add_space(8.0);
            let status = match telemetry::status() {
                Status::Off => "Not sending.".to_string(),
                Status::On { from_env: false } => "Sending.".to_string(),
                Status::On { from_env: true } => format!("Sending to the DSN in {}; it overrides these settings.", telemetry::ENV_DSN),
                Status::BadDsn(e) => format!("Not sending: the DSN is not valid ({e})."),
                Status::Offline => "Not sending: sample and screenshot runs never send anything.".to_string(),
            };
            text_note(ui, t, &status);
            ui.add_space(4.0);
            let on = telemetry::enabled();
            if kit::pill(ui, t, "Send a test error", true, on).clicked() && telemetry::test() {
                self.toast("Test error sent. Check your GlitchTip project.", now);
            }
        });
    }
}
