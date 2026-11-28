//! The website's Settings page: the app's Settings tabs that belong to the account rather than
//! to one computer. Each tab is its own address (`/settings?tab=setup`); the forms and switches
//! save through the same API the app uses (`website/assets/dashboard.js`, "settings").

use std::fmt::Write;

use chrono::{DateTime, Utc};
use chrono_tz::Tz;

use super::text::esc;
use super::views::{avatar, head, Viewer, DOWNLOAD};
use crate::profile::DeviceRow;

/// The tabs. The app has a Tracking tab too; its settings belong to each computer, so the
/// website leaves it out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsTab {
    Profile,
    Appearance,
    Setup,
    Connections,
    Privacy,
}

impl SettingsTab {
    const ALL: [(SettingsTab, &'static str, &'static str); 5] = [
        (SettingsTab::Profile, "profile", "Profile"),
        (SettingsTab::Appearance, "appearance", "Appearance"),
        (SettingsTab::Setup, "setup", "Setup"),
        (SettingsTab::Connections, "connections", "Connections"),
        (SettingsTab::Privacy, "privacy", "Privacy"),
    ];

    pub fn parse(s: Option<&str>) -> Self {
        Self::ALL
            .iter()
            .find(|(_, id, _)| Some(*id) == s)
            .map_or(SettingsTab::Profile, |(t, _, _)| *t)
    }
}

const CHEVRON_DOWN: &str = r#"<svg class="ds-st-chev" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="m6 9 6 6 6-6"/></svg>"#;
// Lucide monitor and laptop (lucide.dev, ISC licence), as in the app.
const ICON_MONITOR: &str = r#"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><rect width="20" height="14" x="2" y="3" rx="2"/><line x1="8" x2="16" y1="21" y2="21"/><line x1="12" x2="12" y1="17" y2="21"/></svg>"#;
const ICON_LAPTOP: &str = r#"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M18 5a2 2 0 0 1 2 2v8.526a2 2 0 0 0 .212.897l1.068 2.127a1 1 0 0 1-.9 1.45H3.62a1 1 0 0 1-.9-1.45l1.068-2.127A2 2 0 0 0 4 15.526V7a2 2 0 0 1 2-2z"/><path d="M20.054 15.987H3.946"/></svg>"#;

pub fn page(v: &Viewer, devices: &[DeviceRow], tab: SettingsTab) -> String {
    let mut tabs = String::new();
    for (t, id, label) in SettingsTab::ALL {
        let href = if t == SettingsTab::Profile {
            "/settings".to_string()
        } else {
            format!("/settings?tab={id}")
        };
        let cur = if t == tab {
            r#" aria-current="page""#
        } else {
            ""
        };
        let _ = write!(tabs, r#"<a href="{href}"{cur}>{label}</a>"#);
    }
    let body = match tab {
        SettingsTab::Profile => profile(v),
        SettingsTab::Appearance => appearance(),
        SettingsTab::Setup => setup(v, devices),
        SettingsTab::Connections => connections(v),
        SettingsTab::Privacy => privacy(v),
    };
    format!(
        r#"{}<div class="ds-st"><nav class="ds-st-tabs" aria-label="Settings">{tabs}</nav><div class="ds-st-stack">{body}</div></div>"#,
        head("Your account", "Settings", ""),
    )
}

fn profile(v: &Viewer) -> String {
    let p = &v.profile;
    let zone = v.now.timezone().name().to_string();
    let city = zone.rsplit('/').next().unwrap_or(&zone).replace('_', " ");
    let mut meta = format!(r#"<span class="mono">@{}</span>"#, esc(&p.username));
    if let Some(c) = &p.country {
        // dashboard.js puts the country's name in place of its code.
        let _ = write!(
            meta,
            r#"<span class="sep" aria-hidden="true">·</span><span data-country-name="{0}">{0}</span>"#,
            esc(c)
        );
    }
    let _ = write!(
        meta,
        r#"<span class="sep" aria-hidden="true">·</span><span><span class="mono">{}</span> in {}</span>"#,
        v.now.format("%H:%M"),
        esc(&city)
    );
    let locked = p
        .username_locked_until
        .map(|t| t.format("%-d %B").to_string());
    let username_hint = match &locked {
        Some(d) => format!("You changed it recently. You can change it again on {d}."),
        None => "Lowercase letters, numbers, - and _. You can change it once every 30 days.".into(),
    };
    let display = esc(p.display_name.as_deref().unwrap_or_default());
    let username = esc(&p.username);
    let country = esc(p.country.as_deref().unwrap_or_default());
    let tz = esc(p.timezone.as_deref().unwrap_or_default());
    let selected = |v: &str| {
        if v.is_empty() {
            String::new()
        } else {
            format!(r#"<option value="{v}" selected>{v}</option>"#)
        }
    };
    format!(
        r#"<section class="ds-card ds-st-who" aria-labelledby="st-who">
  {avatar}
  <div class="ds-st-who__text"><h2 id="st-who" class="ds-st-who__name">{name}</h2><p class="ds-st-who__meta">{meta}</p></div>
  <form method="post" action="/auth/logout"><button type="submit" class="btn btn--secondary">Sign out</button></form>
</section>
<form class="ds-card ds-st-form" data-profile-form novalidate aria-labelledby="st-details"
  data-initial-display_name="{display}" data-initial-username="{username}" data-initial-country="{country}" data-initial-timezone="{tz}">
  <div class="ds-st-head"><h2 id="st-details" class="ds-card__title ds-card__title--sm">Your details</h2><p class="ds-sub ds-sub--body">How you show up on your dashboard, here and in the app.</p></div>
  <div class="ds-st-fields">
    <div class="ds-st-field"><label for="st-display_name">Display name</label>
      <span class="ds-st-input"><input id="st-display_name" name="display_name" value="{display}" maxlength="60" autocomplete="nickname" placeholder="{username}" aria-describedby="st-display_name-note"></span>
      <span class="ds-st-note" id="st-display_name-note" data-note="Left empty, your username shows instead.">Left empty, your username shows instead.</span></div>
    <div class="ds-st-field"><label for="st-username">Username</label>
      <span class="ds-st-input"{disabled_attr}><span class="ds-st-prefix" aria-hidden="true">@</span><input id="st-username" class="mono" name="username" value="{username}" maxlength="32" autocomplete="username" autocapitalize="none" spellcheck="false"{disabled} aria-describedby="st-username-note"></span>
      <span class="ds-st-note" id="st-username-note" data-note="{hint}">{hint}</span></div>
    <div class="ds-st-field"><label for="st-country">Country</label>
      <span class="ds-st-input"><select id="st-country" name="country" data-fill="countries" data-value="{country}"><option value="">Not set</option>{country_option}</select>{CHEVRON_DOWN}</span></div>
    <div class="ds-st-field"><label for="st-timezone">Time zone</label>
      <span class="ds-st-input"><select id="st-timezone" name="timezone" data-fill="zones" data-value="{tz}" aria-describedby="st-timezone-note"><option value="">Your browser’s, wherever you are</option>{tz_option}</select>{CHEVRON_DOWN}</span>
      <span class="ds-st-note" id="st-timezone-note">Your days on this dashboard start and end here.</span>
      <button type="button" class="ds-st-linkbtn" data-use-zone hidden>Use this browser’s</button></div>
  </div>
  <div class="ds-st-foot"><p class="ds-st-status" role="status" data-status></p><button type="submit" class="btn btn--primary" data-save disabled>Save changes</button></div>
</form>"#,
        avatar = avatar(v, true),
        name = esc(&v.name),
        hint = esc(&username_hint),
        disabled = if locked.is_some() { " disabled" } else { "" },
        disabled_attr = if locked.is_some() {
            r#" data-disabled="true""#
        } else {
            ""
        },
        country_option = selected(&country),
        tz_option = selected(&tz),
    )
}

/// One theme picture: the app drawn small, light, dark or split on a diagonal.
fn theme_choice(id: &str, label: &str) -> String {
    let mini = r#"<span class="mini"><span class="m-side"><i></i><i></i><i></i></span><span class="m-main"><b></b><span class="m-card"><em style="height:40%"></em><em style="height:70%"></em><em style="height:55%"></em><em class="a" style="height:85%"></em><em style="height:35%"></em></span></span></span>"#;
    let dark = if id == "light" {
        String::new()
    } else {
        format!(r#"<span class="half half--dark">{mini}</span>"#)
    };
    format!(
        r#"<label class="ds-st-theme"><input type="radio" name="theme" value="{id}" class="sr-only" data-theme-choice><span class="shot shot--{id}" aria-hidden="true"><span class="half half--light">{mini}</span>{dark}</span><span class="ds-st-theme__label"><span class="radio" aria-hidden="true"></span>{label}</span></label>"#
    )
}

fn appearance() -> String {
    format!(
        r#"<section class="ds-card" aria-labelledby="st-theme">
  <div class="ds-st-head"><h2 id="st-theme" class="ds-card__title ds-card__title--sm">Theme</h2><p class="ds-sub ds-sub--body">For this dashboard in this browser; the app has its own. System follows your computer’s light and dark setting as it changes.</p></div>
  <fieldset class="ds-st-themes"><legend class="sr-only">Theme</legend>{}{}{}</fieldset>
</section>"#,
        theme_choice("light", "Light"),
        theme_choice("dark", "Dark"),
        theme_choice("system", "System"),
    )
}

/// "Last seen 3 days ago".
fn seen(now: DateTime<Tz>, at: Option<DateTime<Utc>>) -> String {
    let Some(at) = at else {
        return "Never synced".into();
    };
    match (now.timestamp() - at.timestamp()) / 60 {
        m if m < 2 => "Active now".into(),
        m if m < 60 => format!("Last seen {m} min ago"),
        m if m < 24 * 60 => format!("Last seen {} h ago", m / 60),
        m if m < 48 * 60 => "Last seen yesterday".into(),
        m => format!("Last seen {} days ago", m / (24 * 60)),
    }
}

fn setup(v: &Viewer, devices: &[DeviceRow]) -> String {
    let mut rows = String::new();
    for d in devices {
        let platform = match d.platform.as_str() {
            "windows" => "Windows",
            "macos" => "macOS",
            "linux" => "Linux",
            _ => "Computer",
        };
        let icon = if d.platform == "macos" {
            ICON_LAPTOP
        } else {
            ICON_MONITOR
        };
        let id = d.id;
        let name = esc(&d.name);
        let _ = write!(
            rows,
            r#"<li class="ds-st-device" data-device="{id}">
  <span class="ds-st-glyph">{icon}</span>
  <div class="ds-st-device__text"><span class="ds-st-device__name" data-device-name>{name}</span><span class="ds-sub">{platform} · {seen} · Added {added}</span></div>
  <div class="ds-st-device__actions" data-device-actions><button type="button" class="btn btn--secondary btn--sm" data-rename-open aria-label="Rename {name}">Rename</button><button type="button" class="btn btn--secondary btn--sm" data-revoke-open aria-label="Sign out {name}">Sign out</button></div>
  <form class="ds-st-rename" data-rename hidden><label class="sr-only" for="rn-{id}">Name for {name}</label><span class="ds-st-input"><input id="rn-{id}" value="{name}" maxlength="64" autocomplete="off"></span><button type="submit" class="btn btn--primary btn--sm">Save name</button><button type="button" class="btn btn--secondary btn--sm" data-rename-cancel>Cancel</button></form>
  <div class="ds-st-panel" data-revoke hidden><p class="ds-st-panel__title">Sign out {name}?</p><p class="ds-sub ds-sub--body">Its hours stay on your account. It stops counting until someone signs in on it again.</p><div class="btn-row"><button type="button" class="btn btn--danger btn--sm" data-revoke-yes>Sign it out</button><button type="button" class="btn btn--secondary btn--sm" data-revoke-no>Cancel</button></div></div>
  <p class="ds-st-error" data-row-error role="alert" hidden></p>
</li>"#,
            seen = seen(v.now, d.last_seen_at),
            added = d.created_at.format("%-d %b %Y"),
        );
    }
    let list = if devices.is_empty() {
        r#"<p class="ds-sub ds-sub--body">No computer is signed in yet. Install the app and sign in there with this same account.</p>"#.to_string()
    } else {
        format!(r#"<ul class="ds-st-devices">{rows}</ul>"#)
    };
    format!(
        r#"<section class="ds-card" aria-labelledby="st-devices">
  <div class="ds-st-head"><h2 id="st-devices" class="ds-card__title ds-card__title--sm">Your computers</h2><p class="ds-sub ds-sub--body">Every computer signed in to your account. Their hours add up to one total.</p></div>
  {list}
</section>
<section class="ds-card ds-st-download" aria-labelledby="st-dl">
  <div><h2 id="st-dl" class="ds-card__title ds-card__title--sm">Add another computer</h2><p class="ds-sub ds-sub--body">Install Hindsight on every computer you code on and sign in with the same account. Syncing, Byte and starting at login are set in the app. For Windows, macOS and Linux.</p></div>
  <a class="btn btn--primary" href="{DOWNLOAD}">Download Hindsight</a>
</section>"#
    )
}

fn connections(v: &Viewer) -> String {
    let slack = match &v.profile.slack_id {
        Some(id) => format!(
            r#"<span class="ds-st-conn__name">Slack <span class="ds-st-pill ds-st-pill--accent">Linked</span></span><span class="ds-sub ds-sub--body">Linked through Hack Club as <span class="mono">{}</span>. Your name and picture were copied from it when you joined.</span><p class="ds-st-status" data-status role="status"></p></div>
  <button type="button" class="btn btn--secondary btn--sm" data-slack-refresh>Use Slack name and picture</button>"#,
            esc(id)
        ),
        None => r#"<span class="ds-st-conn__name">Slack</span><span class="ds-sub ds-sub--body">Your Hack Club account has no Slack linked.</span></div>"#.to_string(),
    };
    format!(
        r#"<section class="ds-card" aria-labelledby="st-conn">
  <div class="ds-st-head"><h2 id="st-conn" class="ds-card__title ds-card__title--sm">Accounts</h2><p class="ds-sub ds-sub--body">Other accounts Hindsight knows you by.</p></div>
  <div class="ds-st-conn"><span class="ds-st-brand"><img src="/assets/icons/slack.svg" alt="" width="24" height="24"></span><div class="ds-st-conn__text">{slack}</div>
  <div class="ds-st-conn"><span class="ds-st-brand"><img src="/assets/icons/github.svg" alt="" width="24" height="24"></span><div class="ds-st-conn__text"><span class="ds-st-conn__name">GitHub <span class="ds-st-pill">Coming soon</span></span><span class="ds-sub ds-sub--body">Link your GitHub account so the commits you push are matched to you.</span></div>
    <button type="button" class="btn btn--secondary btn--sm" disabled>Connect GitHub</button></div>
</section>"#
    )
}

fn privacy(v: &Viewer) -> String {
    format!(
        r#"<section class="ds-card" aria-labelledby="st-share">
  <div class="ds-st-head"><h2 id="st-share" class="ds-card__title ds-card__title--sm">Who sees what</h2><p class="ds-sub ds-sub--body">Your dashboard is always yours alone. This chooses what leaves it.</p></div>
  <div class="ds-st-row"><div class="ds-st-row__text"><span class="ds-st-label" id="st-public-l">Public stats</span><span class="ds-sub ds-sub--body" id="st-public-h">Anyone can look up your hours and what you’re working on now by your username, <span class="mono">@{}</span>: for leaderboards and stat badges. Off, only you see them.</span></div>
    <button type="button" role="switch" class="ds-st-switch" aria-checked="{}" aria-labelledby="st-public-l" aria-describedby="st-public-h" data-public><span class="knob"></span></button></div>
  <p class="ds-st-status" data-status role="status"></p>
  <div class="ds-st-row"><div class="ds-st-row__text"><span class="ds-st-label">Snapshot pictures</span><span class="ds-sub ds-sub--body">Whether pictures upload is set for each computer, in the app under Settings, Privacy.</span></div></div>
</section>"#,
        esc(&v.profile.username),
        v.profile.public_profile,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tabs_parse_and_default_to_profile() {
        assert_eq!(SettingsTab::parse(Some("setup")), SettingsTab::Setup);
        assert_eq!(SettingsTab::parse(Some("nope")), SettingsTab::Profile);
        assert_eq!(SettingsTab::parse(None), SettingsTab::Profile);
    }

    #[test]
    fn every_tab_draws_and_escapes() {
        let mut v = Viewer::sample("orpheus");
        v.name = "<b>Orpheus</b>".into();
        v.profile.display_name = Some("<b>Orpheus</b>".into());
        v.profile.slack_id = Some("U062UG485EE".into());
        let devices = vec![DeviceRow {
            id: uuid::Uuid::nil(),
            name: "my <pc>".into(),
            platform: "windows".into(),
            created_at: Utc::now(),
            last_seen_at: None,
            this_device: false,
        }];
        for (t, _, label) in SettingsTab::ALL {
            let html = page(&v, &devices, t);
            assert!(html.contains(&format!(">{label}</a>")), "{label}");
            assert!(
                !html.contains("<b>Orpheus</b>"),
                "{label}: name not escaped"
            );
            assert!(!html.contains("my <pc>"), "{label}: device not escaped");
        }
        assert!(page(&v, &devices, SettingsTab::Setup).contains("Never synced"));
    }
}
