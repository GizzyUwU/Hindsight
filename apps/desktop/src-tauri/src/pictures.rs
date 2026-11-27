//! Snapshot pictures: a capture of the screen, kept on this computer. The daemon uploads each
//! one for the website's dashboard (only its owner can see it there) and removes it from the
//! server once it is deleted here.
//!
//! The snapshot event (daemon, `/v1/snapshot`) carries no picture, only a commitment to it.
//! The app captures the monitor under the cursor, with Hindsight's own windows out of the
//! way, encodes it, hands the daemon the full picture with the snapshot (the daemon keeps
//! its salt as `<ts>.evidence.json`), then saves it as `<data dir>/snapshots/<ts>.jpg` with a
//! small `<ts>.thumb.jpg` beside it, `ts` being the event's time in milliseconds. The
//! dashboard loads them through the `snapshot` URI scheme (`serve`), which only ever answers
//! with those two names.

use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::time::Duration;

use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::{DynamicImage, RgbaImage};
use tauri::http::{Response, StatusCode};
use tauri::{AppHandle, Manager};

const FULL_QUALITY: u8 = 85;
const THUMB_QUALITY: u8 = 80;
const THUMB_WIDTH: u32 = 720;
/// Long enough for a hidden window (or the tray menu) to leave the screen.
const SETTLE: Duration = Duration::from_millis(280);

pub fn dir() -> Option<PathBuf> {
    crate::data_dir().map(|d| d.join("snapshots"))
}

/// The salt the daemon keeps beside a picture (its `pictures::commit`).
fn evidence_file(dir: &Path, ts: i64) -> PathBuf {
    dir.join(format!("{ts}.evidence.json"))
}

fn file(dir: &Path, ts: i64, thumb: bool) -> PathBuf {
    dir.join(if thumb {
        format!("{ts}.thumb.jpg")
    } else {
        format!("{ts}.jpg")
    })
}

/// Capture the monitor under the cursor. Hindsight's windows are hidden for the moment of
/// the capture and come back after it, so the picture shows the work, not the dashboard.
pub async fn capture(app: &AppHandle) -> Result<RgbaImage, String> {
    let windows: Vec<_> = ["main", "byte"]
        .iter()
        .filter_map(|l| app.get_webview_window(l))
        .filter(|w| w.is_visible().unwrap_or(false) && !w.is_minimized().unwrap_or(false))
        .collect();
    for w in &windows {
        let _ = w.hide();
    }
    tokio::time::sleep(SETTLE).await;

    let cursor = app.cursor_position().ok();
    let shot = tauri::async_runtime::spawn_blocking(move || {
        let monitor = cursor
            .and_then(|p| xcap::Monitor::from_point(p.x as i32, p.y as i32).ok())
            .or_else(|| {
                let all = xcap::Monitor::all().ok()?;
                let primary = all.iter().position(|m| m.is_primary().unwrap_or(false));
                all.into_iter().nth(primary.unwrap_or(0))
            })
            .ok_or("no screen to capture")?;
        monitor.capture_image().map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())
    .and_then(|r| r);

    for w in &windows {
        let _ = w.show();
    }
    if let Some(main) = windows.iter().find(|w| w.label() == "main") {
        let _ = main.set_focus();
    }
    shot.map_err(|e| format!("could not capture the screen: {e}"))
}

fn jpeg(img: &DynamicImage, quality: u8) -> Result<Vec<u8>, String> {
    let mut out = Cursor::new(Vec::new());
    let rgb = img.to_rgb8();
    rgb.write_with_encoder(JpegEncoder::new_with_quality(&mut out, quality))
        .map_err(|e| e.to_string())?;
    Ok(out.into_inner())
}

/// A capture as JPEGs: full size and a thumbnail.
pub struct Encoded {
    pub full: Vec<u8>,
    pub thumb: Vec<u8>,
}

/// Encode a capture. Done before the snapshot is recorded, so the daemon commits to the
/// very bytes that are saved.
pub fn encode(shot: RgbaImage) -> Result<Encoded, String> {
    let img = DynamicImage::ImageRgba8(shot);
    let thumb = if img.width() > THUMB_WIDTH {
        let h = (u64::from(img.height()) * u64::from(THUMB_WIDTH) / u64::from(img.width())) as u32;
        img.resize_exact(THUMB_WIDTH, h.max(1), FilterType::Triangle)
    } else {
        img.clone()
    };
    Ok(Encoded {
        full: jpeg(&img, FULL_QUALITY)?,
        thumb: jpeg(&thumb, THUMB_QUALITY)?,
    })
}

/// Save an encoded capture under the snapshot's time. The thumbnail goes last: the daemon
/// takes a settled thumbnail to mean the picture is complete.
pub fn save(ts: i64, picture: &Encoded) -> Result<(), String> {
    let dir = dir().ok_or("no home directory")?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    std::fs::write(file(&dir, ts, false), &picture.full).map_err(|e| e.to_string())?;
    std::fs::write(file(&dir, ts, true), &picture.thumb).map_err(|e| e.to_string())?;
    Ok(())
}

/// The times of every snapshot that has a picture on this computer.
pub fn list() -> Vec<i64> {
    let Some(entries) = dir().and_then(|d| std::fs::read_dir(d).ok()) else {
        return Vec::new();
    };
    let mut out: Vec<i64> = entries
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            name.strip_suffix(".jpg")
                .filter(|s| !s.contains('.'))?
                .parse()
                .ok()
        })
        .collect();
    out.sort_unstable();
    out
}

/// Delete a snapshot's picture, and its salt: without the picture it proves nothing. The
/// snapshot itself stays in your history, its commitment with it.
pub fn delete(ts: i64) -> Result<(), String> {
    let dir = dir().ok_or("no home directory")?;
    for path in [
        file(&dir, ts, false),
        file(&dir, ts, true),
        evidence_file(&dir, ts),
    ] {
        match std::fs::remove_file(path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.to_string()),
            _ => {}
        }
    }
    Ok(())
}

/// Parse `<ts>.jpg` or `<ts>.thumb.jpg`; anything else is refused.
fn parse_name(name: &str) -> Option<(i64, bool)> {
    let (stem, thumb) = match name.strip_suffix(".thumb.jpg") {
        Some(s) => (s, true),
        None => (name.strip_suffix(".jpg")?, false),
    };
    if stem.is_empty() || !stem.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some((stem.parse().ok()?, thumb))
}

/// The `snapshot` URI scheme: `snapshot://localhost/<ts>.jpg` (`http://snapshot.localhost/...`
/// on Windows) answers with that picture.
pub fn serve(path: &str) -> Response<Vec<u8>> {
    let not_found = || {
        Response::builder()
            .status(StatusCode::NOT_FOUND)
            .body(Vec::new())
            .unwrap_or_default()
    };
    let name = path.trim_start_matches('/');
    let Some((ts, thumb)) = parse_name(name) else {
        return not_found();
    };
    let Some(bytes) = dir().and_then(|d| std::fs::read(file(&d, ts, thumb)).ok()) else {
        return not_found();
    };
    Response::builder()
        .header("content-type", "image/jpeg")
        // A picture never changes under its name; deleting it removes the name.
        .header("cache-control", "max-age=31536000, immutable")
        .body(bytes)
        .unwrap_or_else(|_| not_found())
}

#[cfg(test)]
mod tests {
    use super::parse_name;

    #[test]
    fn only_snapshot_names_are_served() {
        assert_eq!(
            parse_name("1732550000000.jpg"),
            Some((1732550000000, false))
        );
        assert_eq!(
            parse_name("1732550000000.thumb.jpg"),
            Some((1732550000000, true))
        );
        for bad in [
            "",
            ".jpg",
            "../x.jpg",
            "12/3.jpg",
            "-1.jpg",
            "12.png",
            "local-token",
            "1.2.jpg",
        ] {
            assert_eq!(parse_name(bad), None, "{bad}");
        }
    }
}
