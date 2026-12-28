#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use booth::assets::BoothAssets;
use booth::storage::CaptureStore;
use booth::ui::app_view::{
    ActivateFocusedControl, BoothApp, EscapeAction, FocusNextControl, FocusPrevControl,
    SelectNextCapture, SelectPrevCapture, TriggerShutter,
};
use gpui::{
    App, Bounds, KeyBinding, QuitMode, TitlebarOptions, WindowBounds, WindowOptions, prelude::*,
    px, size,
};

struct LaunchConfig {
    width: f32,
    height: f32,
    simulated_camera: bool,
}

fn parse_launch_config() -> LaunchConfig {
    let mut width = 1280.0f32;
    let mut height = 800.0f32;
    let mut simulated_camera = false;

    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--simulated" => simulated_camera = true,
            "--size" => {
                if let Some(val) = args.next()
                    && let Some((w, h)) = val.split_once('x')
                    && let (Ok(pw), Ok(ph)) = (w.parse::<f32>(), h.parse::<f32>())
                {
                    width = pw.max(800.0);
                    height = ph.max(600.0);
                }
            }
            _ => {}
        }
    }

    LaunchConfig {
        width,
        height,
        simulated_camera,
    }
}

fn main() {
    let config = parse_launch_config();
    let store = CaptureStore::default_windows().expect("failed to initialize captures folder");

    gpui_platform::application()
        .with_assets(BoothAssets)
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(move |cx: &mut App| {
            cx.bind_keys([
                KeyBinding::new("space", TriggerShutter, Some("Booth")),
                KeyBinding::new("escape", EscapeAction, Some("Booth")),
                KeyBinding::new("tab", FocusNextControl, Some("Booth")),
                KeyBinding::new("shift-tab", FocusPrevControl, Some("Booth")),
                KeyBinding::new("enter", ActivateFocusedControl, Some("Booth")),
                KeyBinding::new("left", SelectPrevCapture, Some("Booth")),
                KeyBinding::new("right", SelectNextCapture, Some("Booth")),
            ]);

            let bounds = Bounds::centered(None, size(px(config.width), px(config.height)), cx);
            let opening = cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    titlebar: Some(TitlebarOptions {
                        title: Some("Photo Booth".into()),
                        appears_transparent: true,
                        traffic_light_position: None,
                    }),
                    window_min_size: Some(size(px(800.0), px(600.0))),
                    is_resizable: true,
                    is_minimizable: true,
                    ..Default::default()
                },
                move |window, cx| {
                    cx.new(|cx| BoothApp::new(store.clone(), config.simulated_camera, window, cx))
                },
            );

            cx.spawn(async move |cx| {
                if opening.await.is_err() {
                    cx.update(|cx| cx.quit());
                }
            })
            .detach();
        });
}
