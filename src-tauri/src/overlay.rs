//! The overlay: one transparent, borderless, topmost window that hosts the WebGL2 renderer,
//! with a global hotkey to toggle click-through and another to quit (CLAUDE.md section 12;
//! guardrails G16 and G17). Built in spike S1; since M1 it also streams FeatureFrames from the
//! audio engine to the page (`features`).
//!
//! The window never takes keyboard focus, click-through defaults to on, and the process quits
//! on its own after `--auto-exit-seconds`, so the owner cannot be trapped behind it.

use std::error::Error;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use serde_json::{Value, json};
use tauri::ipc::{Channel, InvokeResponseBody};
use tauri::{
    AppHandle, Emitter, Manager, Monitor, PhysicalPosition, PhysicalSize, RunEvent, WebviewUrl,
    WebviewWindowBuilder,
};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};

use crate::args::Args;
use crate::calibrate::ClickPlayer;
use crate::control;
use crate::features::FeatureStream;
use crate::ipc_test;
use crate::snapshot;

/// Label of the overlay window; also named in `capabilities/overlay.json`.
const WINDOW_LABEL: &str = "overlay";
/// Title of the overlay window. The external measurement script finds the window by it.
const WINDOW_TITLE: &str = "AudioView overlay";
/// Event sent to the page whenever click-through changes.
const STATE_EVENT: &str = "overlay-state";
/// Event sent to the page whenever the HUD is shown or hidden from the shell.
const HUD_EVENT: &str = "hud-state";
/// Event sent to the overlay page whenever the visual delay changes.
const DELAY_EVENT: &str = "delay-state";
/// Header that carries the picture name in a `save_snapshot` call.
const SNAPSHOT_NAME_HEADER: &str = "x-snapshot-name";

/// State shared between the setup code, the hotkey handler, timers and commands.
struct Shared {
    started: Instant,
    click_through: AtomicBool,
    /// Latest frame-timing summary reported by the page.
    page_stats: Mutex<Option<Value>>,
    /// Monitors, window geometry and hotkey results, filled in during setup.
    environment: Mutex<Value>,
    /// Every click-through change with its time since start.
    events: Mutex<Vec<Value>>,
    /// Set once the S3 IPC test has been started, so it cannot run twice.
    ipc_started: AtomicBool,
    /// The S3 sender's own summary, once it has finished.
    ipc_sender: Mutex<Option<Value>>,
    /// The audio engine and its stream to the page.
    features: FeatureStream,
    /// Whether the debug HUD is shown, as last set from the shell.
    hud_visible: AtomicBool,
    /// Every HUD change made from the shell, with its time since start.
    hud_events: Mutex<Vec<Value>>,
    /// The visual delay (§4.4) in milliseconds; the shell owns it, the control window sets it
    /// and the overlay page applies it.
    visual_delay_ms: AtomicU32,
    /// Every visual delay change, with its time since start.
    delay_events: Mutex<Vec<Value>>,
    /// How many times the control page asked for its state: shows that it loaded.
    control_requests: AtomicU32,
    /// The calibration click track (`--calibrate`), while it plays. Audible.
    click: Mutex<Option<ClickPlayer>>,
}

impl Shared {
    fn new(click_through: bool, hud: bool, visual_delay_ms: u32) -> Self {
        Self {
            started: Instant::now(),
            click_through: AtomicBool::new(click_through),
            hud_visible: AtomicBool::new(hud),
            hud_events: Mutex::new(Vec::new()),
            visual_delay_ms: AtomicU32::new(visual_delay_ms),
            delay_events: Mutex::new(Vec::new()),
            control_requests: AtomicU32::new(0),
            click: Mutex::new(None),
            page_stats: Mutex::new(None),
            environment: Mutex::new(Value::Null),
            events: Mutex::new(Vec::new()),
            ipc_started: AtomicBool::new(false),
            ipc_sender: Mutex::new(None),
            features: FeatureStream::default(),
        }
    }

    fn uptime_ms(&self) -> u64 {
        u64::try_from(self.started.elapsed().as_millis()).unwrap_or(u64::MAX)
    }
}

/// A poisoned lock only means another thread panicked; the data is still fine to read.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What the pages are told about the calibration click track: null when it is not playing.
fn calibration_json(shared: &Shared) -> Value {
    lock(&shared.click).as_ref().map_or(
        Value::Null,
        |player| json!({ "periodS": player.period_s(), "amplitude": player.amplitude() }),
    )
}

/// Called by the page every few seconds with its frame-timing summary.
#[tauri::command]
fn report_stats(stats: Value, shared: tauri::State<'_, Arc<Shared>>) {
    *lock(&shared.page_stats) = Some(stats);
}

/// Called by the page at startup so the HUD shows the real state and the exit countdown.
#[tauri::command]
fn get_overlay_state(shared: tauri::State<'_, Arc<Shared>>, args: tauri::State<'_, Args>) -> Value {
    let elapsed = shared.started.elapsed();
    let remaining = args.auto_exit.saturating_sub(elapsed);
    json!({
        "clickThrough": shared.click_through.load(Ordering::SeqCst),
        "remainingMs": u64::try_from(remaining.as_millis()).unwrap_or(u64::MAX),
        "render": args.render.as_str(),
        "renderScale": f64::from(args.render_scale_percent) / 100.0,
        "source": args.source.as_str(),
        "pixelProbe": args.pixel_probe,
        "hud": shared.hud_visible.load(Ordering::SeqCst),
        "flashLimiter": args.flash_limiter,
        "visualDelayMs": shared.visual_delay_ms.load(Ordering::SeqCst),
        "calibration": calibration_json(&shared),
        "snapshots": args.snapshot_dir.is_some(),
        "ipcTest": args.ipc_test.map(|t| json!({
            "mode": t.mode.as_str(),
            "hz": t.hz,
            "seconds": t.seconds,
            "floats": t.floats,
        })),
    })
}

/// Spike S3: the page calls this with a channel to start the test set by `--ipc-test`.
#[tauri::command]
fn start_ipc_test(
    on_frame: Channel<InvokeResponseBody>,
    shared: tauri::State<'_, Arc<Shared>>,
    args: tauri::State<'_, Args>,
) -> Result<(), String> {
    let Some(test) = args.ipc_test else {
        return Err("no --ipc-test was given".to_owned());
    };
    if shared.ipc_started.swap(true, Ordering::SeqCst) {
        return Err("the IPC test has already been started".to_owned());
    }
    let report_shared = Arc::clone(shared.inner());
    ipc_test::spawn(on_frame, test, shared.started, move |summary| {
        println!("ipc test finished: {summary}");
        *lock(&report_shared.ipc_sender) = Some(summary);
    })
    .map_err(|e| format!("could not start the IPC sender: {e}"))
}

/// The page calls this with a channel to receive FeatureFrames from the audio engine. Runs
/// off the main thread, because replacing a running engine waits for its threads to end.
#[tauri::command(async)]
fn start_feature_stream(
    on_frame: Channel<InvokeResponseBody>,
    shared: tauri::State<'_, Arc<Shared>>,
) -> Result<(), String> {
    shared.features.start(on_frame)
}

/// Called by the control page at startup and whenever it needs the current settings.
#[tauri::command]
fn get_control_state(shared: tauri::State<'_, Arc<Shared>>, args: tauri::State<'_, Args>) -> Value {
    shared.control_requests.fetch_add(1, Ordering::SeqCst);
    json!({
        "visualDelayMs": shared.visual_delay_ms.load(Ordering::SeqCst),
        "maxVisualDelayMs": control::VISUAL_DELAY_RANGE_MS.end(),
        "visualDelayStepMs": control::VISUAL_DELAY_STEP_MS,
        "delaySelfTest": args.delay_self_test,
        "calibration": calibration_json(&shared),
    })
}

/// Called by the control page when the slider moves: stores the visual delay (§4.4) and tells
/// the overlay page, which applies it to the next frame it shows.
#[tauri::command]
fn set_visual_delay(
    ms: u32,
    app: AppHandle,
    shared: tauri::State<'_, Arc<Shared>>,
) -> Result<(), String> {
    let ms = control::validate_delay(ms)?;
    shared.visual_delay_ms.store(ms, Ordering::SeqCst);
    lock(&shared.delay_events).push(json!({ "t_ms": shared.uptime_ms(), "visual_delay_ms": ms }));
    app.emit_to(WINDOW_LABEL, DELAY_EVENT, json!({ "visualDelayMs": ms }))
        .map_err(|e| format!("could not tell the overlay: {e}"))
}

/// Dev check: the page sends a PNG of its own canvases as raw bytes, with the picture name in
/// a header, and the shell saves it into `--snapshot-dir` (see `snapshot`).
#[tauri::command]
fn save_snapshot(
    request: tauri::ipc::Request<'_>,
    args: tauri::State<'_, Args>,
) -> Result<(), String> {
    let Some(dir) = &args.snapshot_dir else {
        return Err("no --snapshot-dir was given".to_owned());
    };
    let name = request
        .headers()
        .get(SNAPSHOT_NAME_HEADER)
        .and_then(|value| value.to_str().ok())
        .ok_or_else(|| format!("missing {SNAPSHOT_NAME_HEADER} header"))?;
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else {
        return Err("expected the picture as raw bytes".to_owned());
    };
    let path = snapshot::write(dir, name, bytes)?;
    println!("snapshot saved: {}", path.display());
    Ok(())
}

/// Shows or hides the debug HUD and tells the page.
fn set_hud(app: &AppHandle, shared: &Shared, on: bool, source: &str) {
    shared.hud_visible.store(on, Ordering::SeqCst);
    lock(&shared.hud_events).push(json!({
        "t_ms": shared.uptime_ms(),
        "visible": on,
        "source": source,
    }));
    println!("HUD {} ({source})", if on { "shown" } else { "hidden" });
    if let Err(error) = app.emit_to(WINDOW_LABEL, HUD_EVENT, json!({ "visible": on })) {
        eprintln!("HUD: could not notify the page: {error}");
    }
}

fn toggle_hud(app: &AppHandle, shared: &Shared, source: &str) {
    let now = shared.hud_visible.load(Ordering::SeqCst);
    set_hud(app, shared, !now, source);
}

/// Flips or sets click-through on the overlay window and tells the page.
fn set_click_through(app: &AppHandle, shared: &Shared, on: bool, source: &str) {
    let Some(window) = app.get_webview_window(WINDOW_LABEL) else {
        return;
    };
    if let Err(error) = window.set_ignore_cursor_events(on) {
        eprintln!("click-through: could not set it to {on}: {error}");
        return;
    }
    shared.click_through.store(on, Ordering::SeqCst);
    lock(&shared.events).push(json!({
        "t_ms": shared.uptime_ms(),
        "click_through": on,
        "source": source,
    }));
    println!("click-through {} ({source})", if on { "ON" } else { "OFF" });
    if let Err(error) = app.emit_to(WINDOW_LABEL, STATE_EVENT, json!({ "clickThrough": on })) {
        eprintln!("click-through: could not notify the page: {error}");
    }
}

fn toggle_click_through(app: &AppHandle, shared: &Shared, source: &str) {
    let now = shared.click_through.load(Ordering::SeqCst);
    set_click_through(app, shared, !now, source);
}

fn monitor_json(index: usize, monitor: &Monitor) -> Value {
    json!({
        "index": index,
        "name": monitor.name(),
        "position": [monitor.position().x, monitor.position().y],
        "size": [monitor.size().width, monitor.size().height],
        "scale_factor": monitor.scale_factor(),
    })
}

/// Picks the monitor named by `--monitor`, or the primary one.
fn pick_monitor(app: &AppHandle, wanted: Option<usize>) -> Result<(usize, Monitor), String> {
    let monitors = app.available_monitors().map_err(|e| e.to_string())?;
    if let Some(index) = wanted {
        return monitors
            .get(index)
            .cloned()
            .map(|monitor| (index, monitor))
            .ok_or_else(|| {
                format!(
                    "--monitor {index}: only {} monitor(s) found",
                    monitors.len()
                )
            });
    }
    let primary = app.primary_monitor().map_err(|e| e.to_string())?;
    let index = primary
        .as_ref()
        .and_then(|p| monitors.iter().position(|m| m.position() == p.position()))
        .unwrap_or(0);
    monitors
        .get(index)
        .cloned()
        .map(|monitor| (index, monitor))
        .ok_or_else(|| "no monitors found".to_owned())
}

/// Window rectangle in physical pixels: the whole monitor, or `--size` at `--offset`.
fn geometry(monitor: &Monitor, args: &Args) -> (PhysicalPosition<i32>, PhysicalSize<u32>) {
    let origin = monitor.position();
    let Some((width, height)) = args.size else {
        return (*origin, *monitor.size());
    };
    let scale = monitor.scale_factor();
    let to_physical = |logical: f64| (logical * scale).round();
    (
        PhysicalPosition::new(
            origin.x + to_physical(f64::from(args.offset.0)) as i32,
            origin.y + to_physical(f64::from(args.offset.1)) as i32,
        ),
        PhysicalSize::new(
            to_physical(f64::from(width)) as u32,
            to_physical(f64::from(height)) as u32,
        ),
    )
}

/// Writes the JSON run report requested with `--stats-file`.
fn write_report(args: &Args, shared: &Shared) {
    let Some(path) = &args.stats_file else {
        return;
    };
    let report = json!({
        "uptime_ms": shared.uptime_ms(),
        "args": {
            "auto_exit_seconds": args.auto_exit.as_secs(),
            "monitor": args.monitor,
            "size": args.size,
            "offset": [args.offset.0, args.offset.1],
            "click_through_at_start": args.click_through,
            "toggle_every_seconds": args.toggle_every.map(|d| d.as_secs()),
            "render": args.render.as_str(),
            "render_scale_percent": args.render_scale_percent,
            "source": args.source.as_str(),
            "pixel_probe": args.pixel_probe,
            "hud_at_start": args.hud,
            "flash_limiter": args.flash_limiter,
            "snapshot_dir": args.snapshot_dir,
            "control": args.control,
            "visual_delay_ms": args.visual_delay_ms,
            "delay_self_test": args.delay_self_test,
        },
        "hud_events": lock(&shared.hud_events).clone(),
        "hud_at_exit": shared.hud_visible.load(Ordering::SeqCst),
        "delay_events": lock(&shared.delay_events).clone(),
        "visual_delay_ms_at_exit": shared.visual_delay_ms.load(Ordering::SeqCst),
        "control_state_requests": shared.control_requests.load(Ordering::SeqCst),
        "calibration": lock(&shared.click).as_ref().map(ClickPlayer::report),
        "environment": lock(&shared.environment).clone(),
        "click_through_events": lock(&shared.events).clone(),
        "click_through_at_exit": shared.click_through.load(Ordering::SeqCst),
        "page_stats": lock(&shared.page_stats).clone(),
        "ipc_sender": lock(&shared.ipc_sender).clone(),
        "feature_stream": shared.features.report(),
    });
    let result = serde_json::to_string_pretty(&report)
        .map_err(|e| e.to_string())
        .and_then(|text| {
            if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
                std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            std::fs::write(path, text).map_err(|e| e.to_string())
        });
    match result {
        Ok(()) => println!("run report written to {}", path.display()),
        Err(error) => eprintln!("run report: could not write {}: {error}", path.display()),
    }
}

/// Starts the app and blocks until it exits.
pub fn run(args: Args) -> Result<(), Box<dyn Error>> {
    let shared = Arc::new(Shared::new(
        args.click_through,
        args.hud,
        args.visual_delay_ms,
    ));

    let modifiers = Modifiers::CONTROL | Modifiers::ALT | Modifiers::SHIFT;
    let toggle_key = Shortcut::new(Some(modifiers), Code::KeyO);
    let hud_key = Shortcut::new(Some(modifiers), Code::KeyH);
    let quit_key = Shortcut::new(Some(modifiers), Code::KeyQ);

    let hotkey_shared = Arc::clone(&shared);
    let setup_shared = Arc::clone(&shared);
    let setup_args = args.clone();

    let app = tauri::Builder::default()
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(move |app, shortcut, event| {
                    if event.state() != ShortcutState::Pressed {
                        return;
                    }
                    if shortcut == &toggle_key {
                        toggle_click_through(app, &hotkey_shared, "hotkey");
                    } else if shortcut == &hud_key {
                        toggle_hud(app, &hotkey_shared, "hotkey");
                    } else if shortcut == &quit_key {
                        println!("quit hotkey pressed");
                        app.exit(0);
                    }
                })
                .build(),
        )
        .manage(Arc::clone(&shared))
        .manage(args.clone())
        .invoke_handler(tauri::generate_handler![
            report_stats,
            get_overlay_state,
            start_ipc_test,
            start_feature_stream,
            save_snapshot,
            get_control_state,
            set_visual_delay
        ])
        .on_window_event(|window, event| {
            // The control window is the app's main window: closing it quits, so the overlay
            // is never left running without its controls.
            if window.label() == control::WINDOW_LABEL
                && matches!(event, tauri::WindowEvent::CloseRequested { .. })
            {
                println!("control window closed: quitting");
                window.app_handle().exit(0);
            }
        })
        .setup(move |app| {
            let handle = app.handle().clone();
            let shared = setup_shared;
            let args = setup_args;

            let (index, monitor) = pick_monitor(&handle, args.monitor)?;
            let monitors: Vec<Value> = handle
                .available_monitors()?
                .iter()
                .enumerate()
                .map(|(i, m)| monitor_json(i, m))
                .collect();
            let (position, size) = geometry(&monitor, &args);

            // Hidden at first so it can be placed before anything is drawn on screen.
            let window =
                WebviewWindowBuilder::new(app, WINDOW_LABEL, WebviewUrl::App("index.html".into()))
                    .title(WINDOW_TITLE)
                    .transparent(true)
                    .decorations(false)
                    .shadow(false)
                    .always_on_top(true)
                    .skip_taskbar(true)
                    .resizable(false)
                    .focused(false)
                    // G16: never take keyboard focus, even when shown or when clicked with
                    // click-through off. On Windows this sets WS_EX_NOACTIVATE; `focused(false)`
                    // alone did not stop `show()` from activating the window (spike S1, stage 2).
                    .focusable(false)
                    .visible(false)
                    .build()?;
            window.set_position(position)?;
            window.set_size(size)?;
            window.set_ignore_cursor_events(args.click_through)?;
            window.show()?;
            if args.control {
                control::create_window(&handle)?;
            }
            // AUDIBLE: only with --calibrate, and the owner is warned one message ahead.
            if args.calibrate {
                *lock(&shared.click) = Some(ClickPlayer::start(args.click_amplitude)?);
            }

            let hotkeys = [
                ("toggle_click_through", toggle_key),
                ("toggle_hud", hud_key),
                ("quit", quit_key),
            ]
            .map(|(name, shortcut)| {
                match handle.global_shortcut().register(shortcut) {
                    Ok(()) => json!({ "name": name, "registered": true }),
                    Err(error) => {
                        eprintln!("hotkey {name}: could not register: {error}");
                        json!({ "name": name, "registered": false, "error": error.to_string() })
                    }
                }
            });

            *lock(&shared.environment) = json!({
                "monitors": monitors,
                "chosen_monitor": index,
                "requested_rect_physical": {
                    "position": [position.x, position.y],
                    "size": [size.width, size.height],
                },
                "window_after_show": {
                    "outer_position": window.outer_position().ok().map(|p| [p.x, p.y]),
                    "outer_size": window.outer_size().ok().map(|s| [s.width, s.height]),
                    "scale_factor": window.scale_factor().ok(),
                },
                "hotkeys": hotkeys,
            });
            println!(
                "overlay up on monitor {index}; auto-exit in {} s; click-through {}",
                args.auto_exit.as_secs(),
                if args.click_through { "ON" } else { "OFF" },
            );
            if !args.flash_limiter {
                // Not silent (CLAUDE.md §8.3): the console and the HUD both say it.
                eprintln!(
                    "WARNING: the flash limiter is OFF (--flash-limiter off, dev test): the glow \
                     can flash more than 3 times a second. Quit with Ctrl+Alt+Shift+Q."
                );
            }

            // G17: the app always ends by itself.
            let exit_handle = handle.clone();
            let auto_exit = args.auto_exit;
            std::thread::spawn(move || {
                std::thread::sleep(auto_exit);
                println!("auto-exit timer elapsed");
                exit_handle.exit(0);
            });

            // Self-test: flip click-through on a timer so it can be observed from outside.
            if let Some(every) = args.toggle_every {
                let timer_handle = handle.clone();
                let timer_shared = Arc::clone(&shared);
                std::thread::spawn(move || {
                    loop {
                        std::thread::sleep(every);
                        toggle_click_through(&timer_handle, &timer_shared, "timer");
                    }
                });
            }
            // Same for the HUD: exercises the shell-to-page path without a key press.
            if let Some(every) = args.toggle_hud_every {
                let timer_handle = handle.clone();
                let timer_shared = Arc::clone(&shared);
                std::thread::spawn(move || {
                    loop {
                        std::thread::sleep(every);
                        toggle_hud(&timer_handle, &timer_shared, "timer");
                    }
                });
            }
            Ok(())
        })
        .build(tauri::generate_context!())?;

    let exit_shared = Arc::clone(&shared);
    app.run(move |_app, event| {
        if let RunEvent::Exit = event {
            write_report(&args, &exit_shared);
            exit_shared.features.stop();
            if let Some(mut player) = lock(&exit_shared.click).take() {
                player.stop();
            }
        }
    });
    Ok(())
}
