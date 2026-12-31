//! Native audio diagnostics. Never change the system output volume.
//! Linux may offer a fix for the current game's own audio stream only.
use crate::commands::{game_and_emulator, off_the_window};
use crate::slow::{Row, Slow};
use tauri::AppHandle;

fn output(program: &str, args: &[&str]) -> Option<String> {
    let result = std::process::Command::new(program).args(args).env("LC_ALL", "C").output().ok()?;
    result.status.success().then(|| String::from_utf8_lossy(&result.stdout).trim().to_owned())
}

fn level(muted: bool, volume: u32) -> String {
    if muted { "Muted".to_string() } else { format!("{volume}%") }
}

#[cfg(target_os = "macos")]
fn system_level() -> Option<String> {
    let settings = output("/usr/bin/osascript", &[
        "-e", "set v to get volume settings",
        "-e", r#"return ((output volume of v) as text) & "," & ((output muted of v) as text)"#,
    ])?;
    let (volume, muted) = settings.split_once(',')?;
    Some(level(muted == "true", volume.parse().ok()?))
}

#[cfg(target_os = "linux")]
fn system_level() -> Option<String> {
    if let Some(text) = output("wpctl", &["get-volume", "@DEFAULT_AUDIO_SINK@"]) {
        let volume: f32 = text.split_whitespace().nth(1)?.parse().ok()?;
        return Some(level(text.contains("[MUTED]"), (volume * 100.0).round() as u32));
    }
    let text = output("pactl", &["get-sink-volume", "@DEFAULT_SINK@"])?;
    let mute = output("pactl", &["get-sink-mute", "@DEFAULT_SINK@"])?;
    let highest = text.split_whitespace().filter_map(|s| s.strip_suffix('%')?.parse::<u32>().ok()).max()?;
    Some(level(mute.ends_with("yes"), highest))
}

#[cfg(target_os = "linux")]
#[derive(Debug, PartialEq)]
struct Stream {
    index: u32,
    muted: bool,
    percent: u32,
}

#[cfg(target_os = "linux")]
fn stream(text: &str, pid: u32) -> Option<Stream> {
    let inputs: serde_json::Value = serde_json::from_str(text).ok()?;
    let id = pid.to_string();
    let input = inputs.as_array()?.iter().find(|i| {
        i["properties"]["application.process.id"].as_str() == Some(id.as_str())
    })?;
    let percent = input["volume"].as_object()?.values()
        .filter_map(|channel| channel["value_percent"].as_str()?.strip_suffix('%')?.trim().parse().ok()).max()?;
    Some(Stream { index: input["index"].as_u64()?.try_into().ok()?, muted: input["mute"].as_bool()?, percent })
}

#[cfg(target_os = "linux")]
fn game_stream(app: &AppHandle, title_id: &str) -> Option<Stream> {
    use tauri::Manager;
    let session = app.state::<crate::session::Session>();
    let pid = session.pid()?;
    if session.playing()?.title_id != title_id { return None; }
    let text = output("pactl", &["--format=json", "list", "sink-inputs"])?;
    if session.pid() != Some(pid) { return None; }
    stream(&text, pid)
}

fn open_settings() -> Result<(), String> {
    #[cfg(target_os = "macos")]
    let options: &[(&str, &[&str])] = &[("/usr/bin/open", &["x-apple.systempreferences:com.apple.Sound-Settings.extension"])];
    #[cfg(target_os = "linux")]
    let options: &[(&str, &[&str])] = &[
        ("pavucontrol", &[]), ("gnome-control-center", &["sound"]), ("systemsettings", &["kcm_pulseaudio"]),
    ];
    for (app, args) in options {
        if let Ok(mut child) = std::process::Command::new(app).args(*args).spawn() {
            std::thread::spawn(move || { let _ = child.wait(); });
            return Ok(());
        }
    }
    Err("Open Sound in your system settings.".into())
}

fn answer(app: &AppHandle, title_id: &str, action: &str) -> Result<Slow, String> {
    let (backend, _) = game_and_emulator(app, title_id)?;
    if action == "settings" { open_settings()?; }
    let mut rows = vec![Row {
        id: "settings".into(),
        name: "Output volume".into(),
        now: system_level().unwrap_or_default(),
        text: "Check the selected speakers or headphones and their volume.".into(),
        button: "Open sound settings".into(),
        ..Row::default()
    }];
    #[cfg(target_os = "linux")]
    if let Some(mut own) = game_stream(app, title_id) {
        if action == "turn-up" {
            let index = own.index.to_string();
            let failed = || "Couldn't change the game volume.".to_string();
            if own.percent == 0 {
                output("pactl", &["set-sink-input-volume", &index, "30%"]).ok_or_else(failed)?;
            }
            if own.muted {
                output("pactl", &["set-sink-input-mute", &index, "0"]).ok_or_else(failed)?;
            }
            own = game_stream(app, title_id).ok_or_else(failed)?;
        }
        rows.push(Row {
            id: "turn-up".into(), name: backend.name().into(), now: level(own.muted, own.percent),
            button: if own.muted || own.percent == 0 { "Turn it up".into() } else { String::new() },
            ..Row::default()
        });
    }
    rows.push(Row {
        id: "others".into(), name: "Other speakers or headphones".into(),
        text: "A game can lose its sound when you plug in headphones or switch on a TV while it runs. Stop the game and start it again.".into(),
        ..Row::default()
    });
    let _ = backend;
    Ok(Slow { about: String::new(), rows, note: String::new(), said: String::new() })
}

#[tauri::command]
pub async fn sound_steps(app: AppHandle, title_id: String) -> Result<Slow, String> {
    off_the_window(move || answer(&app, &title_id, "")).await?
}

#[tauri::command]
pub async fn sound_change(app: AppHandle, title_id: String, id: String) -> Result<Slow, String> {
    off_the_window(move || answer(&app, &title_id, &id)).await?
}

#[cfg(all(test, target_os = "linux"))]
#[test]
fn game_volume_is_only_for_the_matching_process() {
    let items = r#"[{"index":1,"properties":{"application.process.id":"17"}},{"index":8,
        "properties":{"application.process.id":"170"},"mute":true,
        "volume":{"left":{"value_percent":"0%"},"right":{"value_percent":"63%"}}}]"#;
    assert_eq!(stream(items, 170), Some(Stream { index: 8, muted: true, percent: 63 }));
    assert_eq!(stream(items, 7), None);
    assert_eq!(stream(items, 17), None);
}
