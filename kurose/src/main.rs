//! Kurose entry point.
//! Milestone 1: headless self-check (`--smoke`) and native preview window (`--preview`).
//! Milestone 2+: GPU-routed app shell via `eframe` + `wgpu` backend.

use std::process::ExitCode;

use kurose_core::{
    Cache, ListStatus, MaterialRoles, Media, MediaId, MediaKind, MediaListEntry, MediaTitle, Rgb,
};
use kurose_media::{PlaybackEvent, PlaybackState, Player};
use kurose_sync::{LoginFlow, OAuthConfig};
use kurose_ui::{
    geom::Rect,
    motion::{curve::CubicBezier, logo::LogoDraw, tokens::duration},
    ContainerTransform, ElasticPill, Spring, SpringSpec,
};

const LOGO_RGBA: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/logo_128.rgba"));
const ICON_ICO: &str = env!("KUROSE_ICO");

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match dispatch(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("kurose: {error}");
            ExitCode::FAILURE
        }
    }
}

fn dispatch(args: &[String]) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    match args.first().map(String::as_str) {
        Some("--version") | Some("-V") => {
            println!("kurose {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        Some("--smoke") => smoke(),
        Some("--preview") => {
            let _reduced = args.iter().any(|a| a == "--reduced-motion");
            // preview::run is Milestone 1 only; for now print stub
            println!("preview (milestone 1 only); use --gpu for the full app shell");
            Ok(())
        }
        Some("--gpu") => gpu_app(),
        Some("--e2e") => e2e_main(),
        Some("--help") | Some("-h") | None => {
            print_help();
            Ok(())
        }
        Some(other) => Err(format!("unknown argument {other:?}; try --help").into()),
    }
}

fn print_help() {
    println!(
        "kurose {version}

USAGE:
  kurose --smoke              run the headless self-check
  kurose --preview            open the native splash/motion preview
  kurose --preview --reduced-motion
  kurose --gpu                launch the GPU-rendered app shell (eframe/wgpu)
  kurose --e2e              run end-to-end local extension tests
  kurose --version

Generated icon: {ico}
",
        version = env!("CARGO_PKG_VERSION"),
        ico = ICON_ICO
    );
}

fn smoke() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    println!("Kurose {} self-check", env!("CARGO_PKG_VERSION"));

    // Extension host policy is present, but no content site is compiled in.
    let limits = kurose_ext_runtime::ScriptLimits::default();
    limits.validate()?;
    println!(
        "  extensions   sandbox_ops={} http_timeout={}ms",
        limits.max_operations, limits.http_timeout_ms
    );

    // Palette: the logo itself is the smoke-test image.
    let palette = kurose_core::palette::extract_palette(LOGO_RGBA, 6)?;
    let dominant = palette.dominant.ok_or("logo produced no palette")?;
    let roles = MaterialRoles::dark(dominant);
    println!(
        "  palette      dominant={} roles primary={} surface={}",
        dominant.to_hex(),
        roles.primary.to_hex(),
        roles.surface.to_hex()
    );

    // Cache round-trip.
    let cache = Cache::open_in_memory()?;
    let media = Media {
        id: MediaId(1),
        kind: MediaKind::Anime,
        title: MediaTitle {
            romaji: "Sousou no Frieren".into(),
            english: Some("Frieren: Beyond Journey's End".into()),
            native: None,
            user_preferred: None,
        },
        description: None,
        cover: Default::default(),
        banner: None,
        genres: vec!["Adventure".into()],
        synonyms: vec![],
        format: None,
        status: None,
        season: None,
        season_year: None,
        average_score: Some(90),
        popularity: None,
        episodes: Some(28),
        chapters: None,
        volumes: None,
        duration_minutes: Some(24),
        is_adult: false,
        site_url: None,
        next_airing_episode: None,
    };
    cache.upsert_media(&media, 0)?;
    let mut entry = MediaListEntry::new(media.id, ListStatus::Current, 0);
    entry.progress = 3;
    cache.save_list_entry(&entry)?;
    let loaded = cache.media(media.id)?.ok_or("cache lost media")?;
    println!(
        "  cache        round-trip={} entry_progress={}",
        loaded.display_title(),
        cache.list_entry(media.id)?.map(|e| e.progress).unwrap_or(0)
    );

    // Motion engine.
    let transform = ContainerTransform::new(
        Rect::new(40.0, 300.0, 120.0, 180.0),
        Rect::new(0.0, 0.0, 1280.0, 720.0),
        16.0,
        0.0,
    );
    let mid = transform.sample(transform.duration * 0.5);
    let mut spring = Spring::new(SpringSpec::critically_damped(220.0)?, 0.0);
    spring.set_target(1.0);
    for _ in 0..120 {
        spring.step(1.0 / 120.0);
    }
    let pill = ElasticPill::default();
    let pill_mid = pill.sample(pill.duration * 0.5, 100.0, 400.0, 64.0);
    let logo = LogoDraw::default();
    println!(
        "  motion       container radius={:.2} scale={:.3} spring={:.3} pill_stretch={:.1}px logo={:.0}%",
        mid.radius,
        mid.progress,
        spring.value(),
        pill_mid.width() - 64.0,
        logo.progress(logo.duration * 0.75) * 100.0
    );

    // Auth: AniList's implicit grant (no PKCE, no secret in the binary).
    let flow = LoginFlow::start(OAuthConfig::anilist_implicit(
        kurose_sync::anilist::DEFAULT_CLIENT_ID,
        "kurose://auth",
    ))?;
    let url = flow.authorize_url();
    println!(
        "  auth         implicit_grant={} pkce={} state_len={}",
        url.contains("response_type=token"),
        flow.pkce().is_some(),
        flow.state().len()
    );

    // Playback state machine.
    let mut player = Player::new();
    player.apply(PlaybackEvent::Load)?;
    player.apply(PlaybackEvent::Ready)?;
    player.apply(PlaybackEvent::Play)?;
    player.set_speed(1.25)?;
    println!(
        "  playback     state={:?} speed={}x",
        player.state(),
        player.speed()
    );
    assert_eq!(player.state(), &PlaybackState::Playing);

    // Bezier sanity used by every transition.
    let standard = CubicBezier::STANDARD.sample(0.25);
    println!(
        "  easing       standard(0.25)={:.3} medium={}ms",
        standard,
        (kurose_ui::motion::tokens::duration::MEDIUM * 1000.0) as u32
    );
    assert!(standard > 0.25);

    // Role interpolation used by the 350 ms palette morph.
    let other = MaterialRoles::light(Rgb::new(0xC5, 0x8A, 0xF9));
    let mixed = roles.lerp(other, 0.5);
    println!("  theme        morph_mid={}", mixed.primary.to_hex());

    println!("SMOKE OK");
    Ok(())
}

/// Launch the GPU-rendered app shell (eframe wgpu backend).
fn gpu_app() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    // Set up eframe options for a native Windows window with Mica/Acrylic support.
    let native_options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Kurose")
            .with_inner_size([1280.0, 720.0]),
        ..Default::default()
    };

    // Closure that constructs the app; must return the correct eframe signature.
    let run_app = move |_cc: &eframe::CreationContext<'_>| -> Result<Box<dyn eframe::App>, Box<dyn std::error::Error + Send + Sync>> {
        let cache = kurose_core::Cache::open_in_memory()?;
        // MalClient and DiscordRpc need constructor args; use placeholder defaults.
        let mal_client = kurose_sync::mal::MalClient::new(kurose_sync::http::HttpJson::new()?, "kurose".into());
        let discord_rpc = kurose_sync::discord::DiscordRpc::connect().unwrap_or_default();
        let app = KuroseApp::new(_cc, cache, mal_client, discord_rpc);
        Ok(Box::new(app))
    };

    let _ = eframe::run_native(
        "Kurose",
        native_options,
        Box::new(run_app),
    );

    Ok(())
}

/// Run end-to-end tests against local .kext extensions.
fn e2e_main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    // TODO: invoke e2e test logic once the routed app and local extensions are wired.
    println!("E2E mode: local extension tests (stub)");
    Ok(())
}

fn print_help() {
    println!(
        "kurose {version}

USAGE:
  kurose --smoke              run the headless self-check
  kurose --preview            open the native splash/motion preview
  kurose --preview --reduced-motion
  kurose --gpu                launch the GPU-rendered app shell (eframe/wgpu)
  kurose --e2e              run end-to-end local extension tests
  kurose --version

Generated icon: {ico}
",
        version = env!("CARGO_PKG_VERSION"),
        ico = ICON_ICO
    );
}