//! Snapshot pictures up to the server, so the website can show them.
//!
//! The app saves each picture as `<data dir>/snapshots/<ts>.jpg` with `<ts>.thumb.jpg` beside
//! it (the thumbnail is written last). Every sync uploads the pictures the server doesn't
//! have yet, a few at a time, and removes from the server any this computer uploaded that are
//! no longer here, so deleting a picture in the app deletes it on the website too.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};

use crate::config::{Config, Device};
use crate::db::Db;

/// Where the pictures the server holds from this computer are listed.
const SYNCED_KEY: &str = "pictures_synced";
/// Pictures uploaded per sync, newest first; the rest go up on the next ones.
const MAX_PER_SYNC: usize = 10;
/// A thumbnail this fresh may still be being written.
const SETTLE: Duration = Duration::from_secs(3);

#[derive(Debug, Default, Serialize, Deserialize)]
struct Synced {
    /// Which server and login the list is for; another one starts over.
    account: String,
    ts: BTreeSet<i64>,
}

fn account(device: &Device) -> String {
    let mut h = blake3::Hasher::new();
    h.update(device.server_url.as_bytes());
    h.update(&[0]);
    h.update(device.api_key.as_bytes());
    h.finalize().to_hex().to_string()
}

pub fn dir(cfg: &Config) -> PathBuf {
    cfg.data_dir.join("snapshots")
}

/// The times of the pictures in `dir` that are complete: both files, the thumbnail settled.
pub fn ready(dir: &Path, now: SystemTime) -> BTreeSet<i64> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return BTreeSet::new();
    };
    entries
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let stem = name.strip_suffix(".thumb.jpg")?;
            if stem.is_empty() || !stem.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            let modified = e.metadata().ok()?.modified().ok()?;
            if now.duration_since(modified).unwrap_or_default() < SETTLE {
                return None;
            }
            if !dir.join(format!("{stem}.jpg")).is_file() {
                return None;
            }
            stem.parse().ok()
        })
        .collect()
}

/// What to upload (newest first, at most [`MAX_PER_SYNC`]) and what to remove.
pub fn plan(local: &BTreeSet<i64>, synced: &BTreeSet<i64>) -> (Vec<i64>, Vec<i64>) {
    let upload = local
        .iter()
        .rev()
        .filter(|ts| !synced.contains(ts))
        .take(MAX_PER_SYNC)
        .copied()
        .collect();
    let remove = synced.difference(local).copied().collect();
    (upload, remove)
}

fn load(db: &Db, account: &str) -> Result<Synced> {
    let stored: Option<Synced> = db
        .kv_get(SYNCED_KEY)?
        .and_then(|s| serde_json::from_str(&s).ok());
    Ok(match stored {
        Some(s) if s.account == account => s,
        _ => Synced {
            account: account.to_string(),
            ts: BTreeSet::new(),
        },
    })
}

fn save(db: &Db, synced: &Synced) -> Result<()> {
    db.kv_set(SYNCED_KEY, &serde_json::to_string(synced)?)
}

async fn put(
    client: &reqwest::Client,
    device: &Device,
    ts: i64,
    file: &str,
    body: Vec<u8>,
) -> Result<reqwest::StatusCode> {
    let resp = client
        .put(format!(
            "{}/api/v1/snapshots/{ts}/{file}",
            device.server_url
        ))
        .bearer_auth(&device.api_key)
        .header(reqwest::header::CONTENT_TYPE, "image/jpeg")
        .body(body)
        .send()
        .await
        .context("contacting server")?;
    Ok(resp.status())
}

/// Upload new pictures and remove deleted ones. Returns how many went up.
pub async fn sync(db: &Db, cfg: &Config, device: &Device, client: &reqwest::Client) -> Result<u32> {
    let dir = dir(cfg);
    let local = ready(&dir, SystemTime::now());
    let mut synced = load(db, &account(device))?;
    let (upload, remove) = plan(&local, &synced.ts);

    for ts in remove {
        let resp = client
            .delete(format!("{}/api/v1/snapshots/{ts}", device.server_url))
            .bearer_auth(&device.api_key)
            .send()
            .await
            .context("contacting server")?;
        if !resp.status().is_success() {
            bail!("server refused to remove a picture: HTTP {}", resp.status());
        }
        synced.ts.remove(&ts);
        save(db, &synced)?;
    }

    let mut sent = 0;
    for ts in upload {
        let (Ok(thumb), Ok(full)) = (
            tokio::fs::read(dir.join(format!("{ts}.thumb.jpg"))).await,
            tokio::fs::read(dir.join(format!("{ts}.jpg"))).await,
        ) else {
            continue; // deleted since the listing
        };
        let mut status = put(client, device, ts, "thumb.jpg", thumb).await?;
        if status.is_success() {
            status = put(client, device, ts, "full.jpg", full).await?;
        }
        if status.is_success() {
            sent += 1;
        } else if status.is_client_error()
            && status != reqwest::StatusCode::NOT_FOUND
            && status != reqwest::StatusCode::METHOD_NOT_ALLOWED
            && status != reqwest::StatusCode::UNAUTHORIZED
        {
            // A picture the server won't take (too large, say) would be refused forever.
            tracing::warn!(ts, %status, "server refused a snapshot picture; skipping it");
        } else {
            bail!("uploading a snapshot picture failed: HTTP {status}");
        }
        synced.ts.insert(ts);
        save(db, &synced)?;
    }
    Ok(sent)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plan_uploads_newest_first_and_removes_what_is_gone() {
        let local: BTreeSet<i64> = (1..=15).collect();
        let synced: BTreeSet<i64> = [2, 3, 40].into();
        let (upload, remove) = plan(&local, &synced);
        assert_eq!(upload, vec![15, 14, 13, 12, 11, 10, 9, 8, 7, 6]);
        assert_eq!(remove, vec![40]);
        assert_eq!(plan(&local, &local), (vec![], vec![]));
    }

    #[test]
    fn only_complete_settled_pictures_are_ready() {
        let dir =
            std::env::temp_dir().join(format!("hs-pictures-{}-{}", std::process::id(), line!()));
        std::fs::create_dir_all(&dir).unwrap();
        for name in [
            "100.jpg",
            "100.thumb.jpg",
            "200.thumb.jpg",
            "x.thumb.jpg",
            "300.jpg",
        ] {
            std::fs::write(dir.join(name), b"\xFF\xD8\xFF").unwrap();
        }
        let later = SystemTime::now() + Duration::from_secs(60);
        assert_eq!(ready(&dir, later), [100].into());
        assert!(ready(&dir, SystemTime::now()).is_empty(), "too fresh");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
