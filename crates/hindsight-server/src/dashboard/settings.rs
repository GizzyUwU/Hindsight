//! The website's Settings page: the app's Settings tabs that belong to the account rather than
//! to one computer. Each tab is its own address (`/settings?tab=setup`); the forms and switches
//! save through the same API the app uses (`website/assets/dashboard.js`, "settings").

use std::fmt::Write;

use chrono::{DateTime, Utc};
use chrono_tz::Tz;

use super::text::esc;
use super::views::{avatar, head, Viewer, DOWNLOAD};
use crate::apikeys::KeyRow;
use crate::oauth::{AppRow, GrantRow};
use crate::profile::DeviceRow;

/// What the Settings tabs show besides the profile, loaded for the tab being drawn.
#[derive(Debug, Default)]
pub struct SettingsData {
    pub devices: Vec<DeviceRow>,
    pub keys: Vec<KeyRow>,
    /// Apps the user let in (Connections).
    pub grants: Vec<GrantRow>,
    /// OAuth apps the user made (Developer).
    pub apps: Vec<AppRow>,
}

/// The tabs. The app has a Tracking tab too; its settings belong to each computer, so the
/// website leaves it out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsTab {
    Profile,
    Appearance,
    Setup,
    Connections,
    Privacy,
    Developer,
}

impl SettingsTab {
    const ALL: [(SettingsTab, &'static str, &'static str); 6] = [
        (SettingsTab::Profile, "profile", "Profile"),
        (SettingsTab::Appearance, "appearance", "Appearance"),
        (SettingsTab::Setup, "setup", "Setup"),
        (SettingsTab::Connections, "connections", "Connections"),
        (SettingsTab::Privacy, "privacy", "Privacy"),
        (SettingsTab::Developer, "developer", "Developer"),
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

pub fn page(v: &Viewer, data: &SettingsData, tab: SettingsTab) -> String {
    let mut tabs = String::new();
    for (t, id, label) in SettingsTab::ALL {
        let href = if t == SettingsTab::Profile {
            "/settings".to_string()
        } else {
            format!("/settings?tab={id}")
        };
        // The current tab's underline is an element of its own, so it can slide to the next
        // tab across the page change, as the app's does (dashboard.css, view transitions).
        let (cur, bar) = if t == tab {
            (
                r#" aria-current="page""#,
                r#"<i class="ds-st-tabbar" aria-hidden="true"></i>"#,
            )
        } else {
            ("", "")
        };
        let _ = write!(tabs, r#"<a href="{href}"{cur}>{label}{bar}</a>"#);
    }
    let body = match tab {
        SettingsTab::Profile => profile(v),
        SettingsTab::Appearance => appearance(),
        SettingsTab::Setup => setup(v, &data.devices),
        SettingsTab::Connections => format!("{}{}", connections(v), connected(v, &data.grants)),
        SettingsTab::Privacy => privacy(v),
        SettingsTab::Developer => format!("{}{}", developer(v, &data.keys), dev_apps(&data.apps)),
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
        Some(d) => format!("You can change it again on {d}."),
        None => "Once every 30 days.".into(),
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
<section class="ds-st-group" aria-labelledby="st-details"><h2 id="st-details" class="ds-st-group__title">Your details</h2>
<form class="ds-card ds-st-form" data-profile-form novalidate aria-labelledby="st-details"
  data-initial-display_name="{display}" data-initial-username="{username}" data-initial-country="{country}" data-initial-timezone="{tz}">
  <div class="ds-st-fields">
    <div class="ds-st-field"><label for="st-display_name">Display name</label>
      <span class="ds-st-input"><input id="st-display_name" name="display_name" value="{display}" maxlength="60" autocomplete="nickname" placeholder="{username}" aria-describedby="st-display_name-note"></span>
      <span class="ds-st-note" id="st-display_name-note" data-note=""></span></div>
    <div class="ds-st-field"><label for="st-username">Username</label>
      <span class="ds-st-input"{disabled_attr}><span class="ds-st-prefix" aria-hidden="true">@</span><input id="st-username" class="mono" name="username" value="{username}" maxlength="32" autocomplete="username" autocapitalize="none" spellcheck="false"{disabled} aria-describedby="st-username-note"></span>
      <span class="ds-st-note" id="st-username-note" data-note="{hint}">{hint}</span></div>
    <div class="ds-st-field"><label for="st-country">Country</label>
      <span class="ds-st-input"><select id="st-country" name="country" data-fill="countries" data-value="{country}"><option value="">Not set</option>{country_option}</select>{CHEVRON_DOWN}</span></div>
    <div class="ds-st-field"><label for="st-timezone">Time zone</label>
      <span class="ds-st-input"><select id="st-timezone" name="timezone" data-fill="zones" data-value="{tz}"><option value="">Your browser’s, wherever you are</option>{tz_option}</select>{CHEVRON_DOWN}</span>
      <button type="button" class="ds-st-linkbtn" data-use-zone hidden>Use this browser’s</button></div>
    <div class="ds-st-field ds-st-field--wide"><label for="st-email">Email</label>
      <span class="ds-st-input" data-disabled="true"><input id="st-email" type="email" value="{email}" placeholder="Not shared yet" readonly aria-describedby="st-email-note"></span>
      <span class="ds-st-note" id="st-email-note" data-note="">{email_note}</span></div>
  </div>
  <div class="ds-st-foot"><p class="ds-st-status" role="status" data-status></p><button type="submit" class="btn btn--primary" data-save disabled>Save changes</button></div>
</form>
</section>"#,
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
        email = esc(p.email.as_deref().unwrap_or_default()),
        email_note = if p.email.is_some() {
            "From your Hack Club account. Never public: Hack Club reviewers use it to find your account."
        } else {
            "Copied from your Hack Club account the next time you sign in here. Never public."
        },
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
        r#"<section class="ds-st-group" aria-labelledby="st-theme"><h2 id="st-theme" class="ds-st-group__title">Theme</h2>
  <div class="ds-card"><fieldset class="ds-st-themes"><legend class="sr-only">Theme</legend>{}{}{}</fieldset></div>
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
  <div class="ds-st-device__text"><span class="ds-st-device__name" data-device-name>{name}</span><span class="ds-sub">{platform} · {seen}</span></div>
  <div class="ds-st-device__actions" data-device-actions><button type="button" class="btn btn--secondary btn--sm" data-rename-open aria-label="Rename {name}">Rename</button><button type="button" class="btn btn--secondary btn--sm" data-revoke-open aria-label="Sign out {name}">Sign out</button></div>
  <form class="ds-st-rename" data-rename hidden><label class="sr-only" for="rn-{id}">Name for {name}</label><span class="ds-st-input"><input id="rn-{id}" value="{name}" maxlength="64" autocomplete="off"></span><button type="submit" class="btn btn--primary btn--sm">Save name</button><button type="button" class="btn btn--secondary btn--sm" data-rename-cancel>Cancel</button></form>
  <div class="ds-st-panel" data-revoke hidden><p class="ds-st-panel__title">Sign out {name}?</p><p class="ds-sub ds-sub--body">Its hours stay on your account.</p><div class="btn-row"><button type="button" class="btn btn--danger btn--sm" data-revoke-yes>Sign it out</button><button type="button" class="btn btn--secondary btn--sm" data-revoke-no>Cancel</button></div></div>
  <p class="ds-st-error" data-row-error role="alert" hidden></p>
</li>"#,
            seen = seen(v.now, d.last_seen_at),
        );
    }
    let list = if devices.is_empty() {
        r#"<p class="ds-st-empty">No computer signed in yet.</p>"#.to_string()
    } else {
        format!(r#"<ul class="ds-st-devices">{rows}</ul>"#)
    };
    format!(
        r#"<section class="ds-st-group" aria-labelledby="st-devices"><h2 id="st-devices" class="ds-st-group__title">Your computers</h2>
  <div class="ds-card ds-card--rows">
  {list}
  <div class="ds-st-row"><div class="ds-st-row__text"><span class="ds-st-label">Add another computer</span><span class="ds-sub">Windows, macOS and Linux</span></div><a class="btn btn--primary btn--sm" href="{DOWNLOAD}">Download</a></div>
  </div>
</section>"#
    )
}

fn connections(v: &Viewer) -> String {
    let slack = match &v.profile.slack_id {
        Some(id) => format!(
            r#"<span class="ds-st-conn__name">Slack <span class="ds-st-pill ds-st-pill--accent">Linked</span></span><span class="ds-sub ds-sub--body"><span class="mono">{}</span>, through Hack Club.</span><p class="ds-st-status" data-status role="status"></p></div>
  <button type="button" class="btn btn--secondary btn--sm" data-slack-refresh>Use Slack name and picture</button>"#,
            esc(id)
        ),
        None => r#"<span class="ds-st-conn__name">Slack</span><span class="ds-sub ds-sub--body">No Slack on your Hack Club account.</span></div>"#.to_string(),
    };
    format!(
        r#"<section class="ds-st-group" aria-labelledby="st-conn"><h2 id="st-conn" class="ds-st-group__title">Accounts</h2>
  <div class="ds-card ds-card--rows">
  <div class="ds-st-conn"><span class="ds-st-brand"><img src="/assets/icons/slack.svg" alt="" width="24" height="24"></span><div class="ds-st-conn__text">{slack}</div>
  <div class="ds-st-conn"><span class="ds-st-brand"><img src="/assets/icons/github.svg" alt="" width="24" height="24"></span><div class="ds-st-conn__text"><span class="ds-st-conn__name">GitHub <span class="ds-st-pill">Coming soon</span></span><span class="ds-sub ds-sub--body">Matches the commits you push to you.</span></div>
    <button type="button" class="btn btn--secondary btn--sm" disabled>Connect GitHub</button></div>
  </div>
</section>"#
    )
}

fn privacy(v: &Viewer) -> String {
    format!(
        r#"<section class="ds-st-group" aria-labelledby="st-share"><h2 id="st-share" class="ds-st-group__title">Who sees what</h2>
  <div class="ds-card ds-card--rows">
  <div class="ds-st-row"><div class="ds-st-row__text"><span class="ds-st-label" id="st-public-l">Public stats</span><span class="ds-sub ds-sub--body" id="st-public-h">Anyone can see your hours at <span class="mono">@{}</span>.</span></div>
    <button type="button" role="switch" class="ds-st-switch" aria-checked="{}" aria-labelledby="st-public-l" aria-describedby="st-public-h" data-public><span class="knob"></span></button></div>
  <div class="ds-st-row"><div class="ds-st-row__text"><span class="ds-st-label" id="st-share-l">Share my time with Hack Club reviewers</span><span class="ds-sub ds-sub--body" id="st-share-h">YSWS programs and review tools (like Sidekick and Ari) can see your projects, credited time, spans and commits through keys a Hindsight admin approved, to check the hours you ship. Never your answers to Byte, notes, snapshots or summaries. Off, they only learn that it’s off and have to ask you.</span></div>
    <button type="button" role="switch" class="ds-st-switch" aria-checked="{}" aria-labelledby="st-share-l" aria-describedby="st-share-h" data-share><span class="knob"></span></button></div>
  <p class="ds-st-status" data-status role="status"></p>
  <div class="ds-st-row"><div class="ds-st-row__text"><span class="ds-st-label">Snapshot pictures</span><span class="ds-sub ds-sub--body">Set on each computer, in the app.</span></div></div>
  </div>
</section>"#,
        esc(&v.profile.username),
        v.profile.public_profile,
        v.profile.share_with_reviewers,
    )
}

fn connected(v: &Viewer, grants: &[GrantRow]) -> String {
    let mut rows = String::new();
    for g in grants {
        let name = esc(&g.name);
        let badge = if g.verified {
            r#" <span class="ds-st-pill ds-st-pill--accent">Verified</span>"#
        } else {
            ""
        };
        let scopes: String = g
            .scopes
            .iter()
            .map(|s| format!(r#"<span class="ds-st-pill mono">{}</span>"#, esc(s)))
            .collect();
        let _ = write!(
            rows,
            r#"<li class="ds-st-device" data-grant="{id}">
  <div class="ds-st-device__text"><span class="ds-st-device__name">{name}{badge}</span><span class="ds-sub">{used}</span><span class="ds-st-scopes">{scopes}</span></div>
  <div class="ds-st-device__actions"><button type="button" class="btn btn--secondary btn--sm" data-grant-revoke aria-label="Disconnect {name}">Disconnect</button></div>
  <p class="ds-st-error" data-row-error role="alert" hidden></p>
</li>"#,
            id = g.app_id,
            used = used(v.now, g.last_used_at),
        );
    }
    let body = if grants.is_empty() {
        r#"<p class="ds-st-empty">No apps connected. Program sites that offer “Sign in with Hindsight” show up here once you allow them.</p>"#.to_string()
    } else {
        format!(r#"<ul class="ds-st-devices">{rows}</ul>"#)
    };
    format!(
        r#"<section class="ds-st-group" aria-labelledby="st-apps"><h2 id="st-apps" class="ds-st-group__title">Connected apps</h2>
  <div class="ds-card ds-card--rows">{body}</div>
</section>"#
    )
}

fn dev_apps(apps: &[AppRow]) -> String {
    let mut rows = String::new();
    for a in apps {
        let name = esc(&a.name);
        let kind = if a.confidential {
            "Confidential"
        } else {
            "Public (PKCE)"
        };
        let badge = if a.verified {
            r#" <span class="ds-st-pill ds-st-pill--accent">Verified</span>"#
        } else {
            r#" <span class="ds-st-pill">Unverified</span>"#
        };
        let uris: String = a
            .redirect_uris
            .iter()
            .map(|u| format!(r#"<span class="ds-st-pill mono">{}</span>"#, esc(u)))
            .collect();
        let rotate = if a.confidential {
            r#"<button type="button" class="btn btn--secondary btn--sm" data-app-rotate>New secret</button>"#
        } else {
            ""
        };
        let _ = write!(
            rows,
            r#"<li class="ds-st-device" data-app="{id}">
  <div class="ds-st-device__text"><span class="ds-st-device__name">{name}{badge}</span><span class="ds-sub"><span class="mono">{client}</span> · {kind}</span><span class="ds-st-scopes">{uris}</span></div>
  <div class="ds-st-device__actions">{rotate}<button type="button" class="btn btn--secondary btn--sm" data-app-delete aria-label="Delete {name}">Delete</button></div>
  <div class="ds-st-secret" data-app-secret hidden><code class="mono"></code></div>
  <p class="ds-st-error" data-row-error role="alert" hidden></p>
</li>"#,
            id = a.id,
            client = esc(&a.client_id),
        );
    }
    format!(
        r#"<section class="ds-st-group" aria-labelledby="st-devapps"><h2 id="st-devapps" class="ds-st-group__title">Your OAuth apps</h2>
  <div class="ds-card ds-card--rows">
  <div class="ds-st-row"><div class="ds-st-row__text"><span class="ds-sub ds-sub--body">Let people sign in with Hindsight on your site and share their projects and time. A new app is unverified until a Hindsight admin checks it. See <a href="https://github.com/MIXIDtheSilly/Hindsight/blob/main/docs/oauth.md">docs/oauth.md</a>.</span></div></div>
  <ul class="ds-st-devices">{rows}</ul>
  <form class="ds-st-newkey" data-app-form novalidate>
    <div class="ds-st-fields">
      <div class="ds-st-field"><label for="st-app-name">Name</label><span class="ds-st-input"><input id="st-app-name" name="name" maxlength="64" autocomplete="off" required></span></div>
      <div class="ds-st-field"><label for="st-app-home">Homepage</label><span class="ds-st-input"><input id="st-app-home" name="homepage_url" type="url" placeholder="https://"></span></div>
      <div class="ds-st-field ds-st-field--wide"><label for="st-app-uris">Redirect URIs, one per line</label><span class="ds-st-input ds-st-input--area"><textarea id="st-app-uris" name="redirect_uris" rows="2" placeholder="https://example.com/auth/hindsight/callback"></textarea></span></div>
      <div class="ds-st-field ds-st-field--wide"><label class="ds-st-check"><input type="checkbox" name="confidential" checked> Confidential: it keeps a client secret on its own server (uncheck for an app in a browser or on a phone, which uses PKCE)</label></div>
    </div>
    <div class="ds-st-foot"><p class="ds-st-status" role="status" data-status></p><button type="submit" class="btn btn--primary">Create app</button></div>
  </form>
  <div class="ds-st-panel" data-app-new hidden><p class="ds-st-panel__title">Your new app</p><p class="ds-sub ds-sub--body">Copy the secret now: it won’t be shown again.</p><div class="ds-st-secret"><code class="mono" data-app-creds></code></div></div>
  </div>
</section>"#
    )
}

/// "Expires in 12 days", "Never expires".
fn expiry(now: DateTime<Tz>, at: Option<DateTime<Utc>>) -> String {
    let Some(at) = at else {
        return "Never expires".into();
    };
    match (at.timestamp() - now.timestamp()) / 86_400 {
        d if d < 1 => "Expires today".into(),
        1 => "Expires tomorrow".into(),
        d => format!("Expires in {d} days"),
    }
}

/// "Used 3 h ago", "Never used".
fn used(now: DateTime<Tz>, at: Option<DateTime<Utc>>) -> String {
    match at {
        None => "Never used".into(),
        Some(_) => seen(now, at)
            .replace("Last seen", "Used")
            .replace("Active now", "Used just now"),
    }
}

fn developer(v: &Viewer, keys: &[KeyRow]) -> String {
    let mut rows = String::new();
    for k in keys {
        let id = k.id;
        let name = esc(&k.name);
        let scopes = k
            .scopes
            .iter()
            .map(|s| format!(r#"<span class="ds-st-pill mono">{}</span>"#, esc(s)))
            .collect::<String>();
        let promoted = if k.promoted_at.is_some() {
            r#" <span class="ds-st-pill ds-st-pill--accent">Promoted</span>"#
        } else {
            ""
        };
        let _ = write!(
            rows,
            r#"<li class="ds-st-device" data-key="{id}">
  <div class="ds-st-device__text"><span class="ds-st-device__name">{name}{promoted}</span><span class="ds-sub"><span class="mono">{preview}</span> · {used} · {expires}</span><span class="ds-st-scopes">{scopes}</span></div>
  <div class="ds-st-device__actions" data-key-actions><button type="button" class="btn btn--secondary btn--sm" data-key-revoke-open aria-label="Revoke {name}">Revoke</button></div>
  <div class="ds-st-panel" data-key-revoke hidden><p class="ds-st-panel__title">Revoke {name}?</p><p class="ds-sub ds-sub--body">Anything using it stops working straight away.</p><div class="btn-row"><button type="button" class="btn btn--danger btn--sm" data-key-revoke-yes>Revoke it</button><button type="button" class="btn btn--secondary btn--sm" data-key-revoke-no>Cancel</button></div></div>
  <p class="ds-st-error" data-row-error role="alert" hidden></p>
</li>"#,
            preview = esc(&k.token_preview),
            used = used(v.now, k.last_used_at),
            expires = expiry(v.now, k.expires_at),
        );
    }
    let empty = if keys.is_empty() {
        r#"<p class="ds-st-empty" data-keys-empty>No API keys yet.</p>"#
    } else {
        ""
    };
    format!(
        r#"<section class="ds-st-group" aria-labelledby="st-keys"><h2 id="st-keys" class="ds-st-group__title">API keys</h2>
  <div class="ds-card ds-card--rows">
  <div class="ds-st-row"><div class="ds-st-row__text"><span class="ds-sub ds-sub--body">A key lets your own scripts read your projects and time from <span class="mono">/api/v1/my/*</span>, sent as <span class="mono">Authorization: Bearer hsk_…</span>. Hack Club reviewers’ keys are promoted by a Hindsight admin; you can’t give a key more than your own data.</span></div></div>
  {empty}<ul class="ds-st-devices" data-keys>{rows}</ul>
  <form class="ds-st-newkey" data-key-form novalidate>
    <div class="ds-st-fields">
      <div class="ds-st-field"><label for="st-key-name">Name</label><span class="ds-st-input"><input id="st-key-name" name="name" maxlength="64" autocomplete="off" placeholder="My stats script" required></span></div>
      <div class="ds-st-field"><label for="st-key-exp">Expires</label><span class="ds-st-input"><select id="st-key-exp" name="expires_in_days"><option value="30">In 30 days</option><option value="90" selected>In 90 days</option><option value="365">In a year</option><option value="">Never</option></select>{CHEVRON_DOWN}</span></div>
    </div>
    <div class="ds-st-foot"><p class="ds-st-status" role="status" data-status></p><button type="submit" class="btn btn--primary">Create key</button></div>
  </form>
  <div class="ds-st-panel" data-key-new hidden><p class="ds-st-panel__title">Your new key</p><p class="ds-sub ds-sub--body">Copy it now: it won’t be shown again.</p><div class="ds-st-secret"><code class="mono" data-key-token></code><button type="button" class="btn btn--secondary btn--sm" data-copy>Copy</button></div></div>
  </div>
</section>"#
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
        let data = SettingsData {
            grants: vec![GrantRow {
                app_id: uuid::Uuid::nil(),
                name: "<em>evil</em>".into(),
                homepage_url: None,
                verified: false,
                scopes: vec!["profile".into()],
                granted_at: Utc::now(),
                last_used_at: None,
            }],
            apps: vec![AppRow {
                id: uuid::Uuid::nil(),
                client_id: "hsc_x".into(),
                name: "<em>mine</em>".into(),
                homepage_url: None,
                redirect_uris: vec!["https://x.dev/<cb>".into()],
                allowed_scopes: vec![],
                confidential: true,
                verified: false,
                created_at: Utc::now(),
            }],
            devices: vec![DeviceRow {
                id: uuid::Uuid::nil(),
                name: "my <pc>".into(),
                platform: "windows".into(),
                created_at: Utc::now(),
                last_seen_at: None,
                this_device: false,
            }],
            keys: vec![KeyRow {
                id: uuid::Uuid::nil(),
                name: "<script>".into(),
                token_preview: "hsk_abcd…wxyz".into(),
                scopes: vec!["self:read".into()],
                promoted_at: None,
                expires_at: None,
                last_used_at: None,
                created_at: Utc::now(),
            }],
        };
        for (t, _, label) in SettingsTab::ALL {
            let html = page(&v, &data, t);
            // The current tab carries its underline; the others are the label alone.
            assert!(
                html.contains(&format!(
                    r#"aria-current="page">{label}<i class="ds-st-tabbar""#
                )),
                "{label}"
            );
            assert_eq!(html.matches("ds-st-tabbar").count(), 1, "{label}");
            for (_, _, other) in SettingsTab::ALL {
                assert!(html.contains(&format!(">{other}")), "{label}: {other}");
            }
            assert!(
                !html.contains("<b>Orpheus</b>"),
                "{label}: name not escaped"
            );
            assert!(!html.contains("my <pc>"), "{label}: device not escaped");
            assert!(!html.contains("<script>"), "{label}: key not escaped");
            assert!(
                !html.contains("<em>") && !html.contains("<cb>"),
                "{label}: app not escaped"
            );
        }
        assert!(page(&v, &data, SettingsTab::Setup).contains("Never synced"));
    }
}
