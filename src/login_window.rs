// Google's own sign-in page in the system browser engine (WebView2 on Windows). It runs
// in a separate process of this program and reports the YouTube session cookies.
use std::path::PathBuf;

pub const FLAG: &str = "--youtube-login";

/// Handle the sign-in command line. Returns false for a normal start.
pub fn run_if_requested() -> bool {
    let args: Vec<_> = std::env::args_os().collect();
    if args.get(1).is_none_or(|a| a != FLAG) {
        return false;
    }
    let Some(profile) = args.get(2).map(PathBuf::from) else {
        return true;
    };
    let silent = args.get(3).is_some_and(|a| a == "--silent");
    match run(profile, silent) {
        Ok(Some(cookie)) => println!("cookie {cookie}"),
        Ok(None) => println!("cancelled"),
        Err(e) => println!("failed {e}"),
    }
    true
}

#[cfg(not(windows))]
fn run(_: PathBuf, _: bool) -> Result<Option<String>, String> {
    Err("Login Google hanya tersedia di Windows.".into())
}

#[cfg(windows)]
fn run(profile: PathBuf, silent: bool) -> Result<Option<String>, String> {
    use std::time::{Duration, Instant};
    use tao::{
        event::{Event, WindowEvent},
        event_loop::{ControlFlow, EventLoopBuilder},
        platform::run_return::EventLoopExtRunReturn,
        window::WindowBuilder,
    };
    use wry::{PageLoadEvent, WebContext, WebViewBuilder};
    const HOME: &str = "https://music.youtube.com/";
    const SIGN_IN: &str = "https://accounts.google.com/ServiceLogin?service=youtube&continue=https%3A%2F%2Fmusic.youtube.com%2F";

    let mut events = EventLoopBuilder::<()>::with_user_event().build();
    let window = WindowBuilder::new()
        .with_title("Sign in with Google · Agadev Music")
        .with_inner_size(tao::dpi::LogicalSize::new(500.0, 720.0))
        .with_visible(!silent)
        .build(&events)
        .map_err(|e| e.to_string())?;
    let loaded = events.create_proxy();
    let mut context = WebContext::new(Some(profile));
    let webview = WebViewBuilder::new_with_web_context(&mut context)
        .with_url(if silent { HOME } else { SIGN_IN })
        .with_on_page_load_handler(move |event, url| {
            if matches!(event, PageLoadEvent::Finished) && url.starts_with(HOME) {
                let _ = loaded.send_event(());
            }
        })
        .build(&window)
        .map_err(|e| e.to_string())?;

    let deadline = silent.then(|| Instant::now() + Duration::from_secs(25));
    let mut found = None;
    events.run_return(|event, _, flow| {
        *flow = deadline.map_or(ControlFlow::Wait, ControlFlow::WaitUntil);
        match event {
            Event::UserEvent(()) => {
                if let Ok(cookies) = webview.cookies_for_url(HOME) {
                    // Only a signed-in session has this cookie.
                    if cookies.iter().any(|c| c.name() == "SAPISID") {
                        let header: Vec<String> = cookies
                            .iter()
                            .map(|c| format!("{}={}", c.name(), c.value()))
                            .collect();
                        found = Some(header.join("; "));
                        *flow = ControlFlow::Exit;
                    } else if silent {
                        *flow = ControlFlow::Exit;
                    }
                }
            }
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => *flow = ControlFlow::Exit,
            _ => {}
        }
        if deadline.is_some_and(|d| Instant::now() >= d) {
            *flow = ControlFlow::Exit;
        }
    });
    Ok(found)
}
