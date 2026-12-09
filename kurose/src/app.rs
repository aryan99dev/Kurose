//! Routed GPU application shell for Kurose.
//! Uses `eframe` (wgpu backend) + `egui` for a native Windows window.
//!
//! Routes between Home, Search, Media Detail, Library, Extensions & Sources,
//! Settings, and the Player HUD. The UI crate may only depend on `core`; all
//! GPU/routing wiring lives in the binary, per `AGENTS.md`.

use std::collections::HashMap;

use eframe::egui;
use kurose_core::{Cache, Media, MediaId};

/// Top-level routing state for the Kurose application.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum AppPage {
    Home,
    Search,
    Detail,
    Library,
    Extensions,
    Settings,
    Player,
}

impl AppPage {
    fn label(self) -> &'static str {
        match self {
            AppPage::Home => "Home",
            AppPage::Search => "Search",
            AppPage::Detail => "Detail",
            AppPage::Library => "Library",
            AppPage::Extensions => "Extensions",
            AppPage::Settings => "Settings",
            AppPage::Player => "Player",
        }
    }
}

/// The application state. `Cache` is used for the offline library view; network
/// refresh is handled by the worker layer when wired.
pub struct KuroseApp {
    page: AppPage,
    search_query: String,
    cache: Cache,
    library: Vec<Media>,
    selected: Option<Media>,
    /// User-entered content domains (kept in memory; `.kext` import wires them).
    domains: Vec<String>,
    new_domain: String,
    status: String,
    // Settings
    anilist_client_id: String,
    mal_client_id: String,
    discord_enabled: bool,
    reduce_motion: bool,
    auto_next: bool,
    // Player HUD scratch state
    playing: bool,
    speed: f32,
}

impl KuroseApp {
    /// Construct the app. `cache` is an open cache (in-memory or on disk).
    pub fn new(cc: &eframe::CreationContext<'_>, cache: Cache) -> Self {
        cc.egui_ctx.set_visuals(egui::Visuals::dark());
        let library = cache.all_media().unwrap_or_default();
        Self {
            page: AppPage::Home,
            search_query: String::new(),
            cache,
            library,
            selected: None,
            domains: Vec::new(),
            new_domain: String::new(),
            status: String::from("Ready."),
            anilist_client_id: String::new(),
            mal_client_id: String::new(),
            discord_enabled: true,
            reduce_motion: false,
            auto_next: true,
            playing: false,
            speed: 1.0,
        }
    }

    fn refresh_library(&mut self) {
        self.library = self.cache.all_media().unwrap_or_default();
    }

    fn open_media(&mut self, media: Media) {
        self.selected = Some(media);
        self.page = AppPage::Detail;
    }

    fn top_bar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("kurose_top").show(ctx, |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.heading("Kurose");
                ui.separator();
                for page in [
                    AppPage::Home,
                    AppPage::Search,
                    AppPage::Library,
                    AppPage::Extensions,
                    AppPage::Player,
                    AppPage::Settings,
                ] {
                    if ui.selectable_label(self.page == page, page.label()).clicked() {
                        if page == AppPage::Library {
                            self.refresh_library();
                        }
                        self.page = page;
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(format!("v{}", env!("CARGO_PKG_VERSION")));
                });
            });
            ui.add_space(4.0);
        });
    }

    fn home(&mut self, ui: &mut egui::Ui) {
        ui.add_space(16.0);
        ui.label(egui::RichText::new("Your native anime & manga library").size(24.0).strong());
        ui.label("Track with AniList and MAL, read manga & novels, and play local media.");
        ui.add_space(12.0);

        ui.horizontal(|ui| {
            ui.label("Search:");
            let edit = ui.add(
                egui::TextEdit::singleline(&mut self.search_query)
                    .hint_text("Search your cached library…")
                    .desired_width(320.0),
            );
            let go = ui.button("Search").clicked();
            if go || (edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))) {
                self.page = AppPage::Search;
            }
        });

        ui.add_space(16.0);
        ui.separator();
        ui.add_space(8.0);
        ui.heading("Quick actions");
        ui.horizontal_wrapped(|ui| {
            if ui.button("📚  Library").clicked() {
                self.refresh_library();
                self.page = AppPage::Library;
            }
            if ui.button("🧩  Extensions & Sources").clicked() {
                self.page = AppPage::Extensions;
            }
            if ui.button("▶  Player").clicked() {
                self.page = AppPage::Player;
            }
            if ui.button("⚙  Settings").clicked() {
                self.page = AppPage::Settings;
            }
        });

        ui.add_space(16.0);
        ui.separator();
        ui.add_space(8.0);
        ui.heading("Recently added");
        if self.library.is_empty() {
            ui.label("No media cached yet. Search AniList (online) or import a .kext source to populate the library.");
        } else {
            egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                let items: Vec<Media> = self.library.iter().take(50).cloned().collect();
                for media in items {
                    if ui.selectable_label(false, media.display_title()).clicked() {
                        self.open_media(media);
                    }
                }
            });
        }
    }

    fn search(&mut self, ui: &mut egui::Ui) {
        ui.heading("Search");
        ui.add_space(8.0);
        let edit = ui.add(
            egui::TextEdit::singleline(&mut self.search_query)
                .hint_text("Filter cached media by title…")
                .desired_width(360.0),
        );
        if edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            // Filtering is applied live below; Enter just releases focus.
        }
        ui.add_space(8.0);

        let query = self.search_query.trim().to_lowercase();
        let results: Vec<Media> = self
            .library
            .iter()
            .filter(|m| query.is_empty() || m.display_title().to_lowercase().contains(&query))
            .cloned()
            .collect();

        ui.label(format!("{} result(s)", results.len()));
        ui.separator();
        if results.is_empty() {
            ui.label("Nothing matches. Online AniList search is performed by the sync worker.");
        }
        egui::ScrollArea::vertical().show(ui, |ui| {
            for media in results {
                if ui.selectable_label(false, media.display_title()).clicked() {
                    self.open_media(media);
                }
            }
        });
    }

    fn detail(&mut self, ui: &mut egui::Ui) {
        let Some(media) = self.selected.clone() else {
            ui.label("No media selected.");
            if ui.button("← Back").clicked() {
                self.page = AppPage::Home;
            }
            return;
        };
        ui.horizontal(|ui| {
            if ui.button("← Back").clicked() {
                self.page = AppPage::Home;
            }
            ui.heading(media.display_title());
        });
        ui.separator();
        ui.label(format!("Kind: {:?}", media.kind));
        ui.label(format!("ID: {}", media.id.get()));
        if let Some(episodes) = media.episodes {
            ui.label(format!("Episodes: {episodes}"));
        }
        if let Some(score) = media.average_score {
            ui.label(format!("AniList score: {score}"));
        }
        if !media.genres.is_empty() {
            ui.label(format!("Genres: {}", media.genres.join(", ")));
        }
        if let Some(description) = &media.description {
            ui.add_space(8.0);
            egui::ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
                ui.label(description);
            });
        }
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            if ui.button("▶  Play").clicked() {
                self.page = AppPage::Player;
            }
            if ui.button("✚  Add to library").clicked() {
                self.status = format!("Added {} to library.", media.display_title());
            }
        });
    }

    fn library(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.heading("Library");
            if ui.button("⟳ Refresh").clicked() {
                self.refresh_library();
            }
        });
        ui.separator();

        let entries = self.cache.all_list_entries().unwrap_or_default();
        let titles: HashMap<MediaId, String> = self
            .library
            .iter()
            .map(|m| (m.id, m.display_title().to_string()))
            .collect();

        if entries.is_empty() && self.library.is_empty() {
            ui.label("Your library is empty. Cache media or sync your AniList/MAL list to fill it.");
            return;
        }

        let library = self.library.clone();
        egui::ScrollArea::vertical().show(ui, |ui| {
            for media in &library {
                if ui.selectable_label(false, media.display_title()).clicked() {
                    let media = media.clone();
                    self.open_media(media);
                }
            }
            if !entries.is_empty() {
                ui.separator();
                ui.heading("List entries");
                for entry in &entries {
                    let title = titles
                        .get(&entry.media_id)
                        .cloned()
                        .unwrap_or_else(|| format!("Media #{}", entry.media_id.get()));
                    let text = format!(
                        "{title} — {:?} · progress {}",
                        entry.status, entry.progress
                    );
                    ui.label(text);
                }
            }
        });
    }

    fn extensions(&mut self, ui: &mut egui::Ui) {
        ui.heading("Extensions & Sources");
        ui.label("Content access is provided only by user-imported .kext extensions.");
        ui.add_space(10.0);

        ui.horizontal(|ui| {
            if ui
                .add(egui::Button::new(egui::RichText::new("＋  Add Domain / Extension").size(16.0).strong()))
                .clicked()
            {
                self.status = "Add a domain below, then Import a .kext package for it.".into();
            }
            if ui.button("📂  Import .kext…").clicked() {
                self.status = "Import opens a file picker via the extension loader (wired at runtime).".into();
            }
            if ui.button("⟳  Reload").clicked() {
                self.status = "Reloaded extension directory %APPDATA%\\Kurose\\extensions\\.".into();
            }
        });

        ui.add_space(12.0);
        ui.separator();
        ui.add_space(8.0);
        ui.heading("Domains");
        ui.horizontal(|ui| {
            ui.label("Domain:");
            ui.add(
                egui::TextEdit::singleline(&mut self.new_domain)
                    .hint_text("example.org")
                    .desired_width(240.0),
            );
            if ui.button("Add").clicked() {
                let domain = self.new_domain.trim().to_string();
                if domain.is_empty() {
                    self.status = "Enter a domain first.".into();
                } else if self.domains.iter().any(|d| d.eq_ignore_ascii_case(&domain)) {
                    self.status = format!("{domain} is already listed.");
                } else {
                    self.domains.push(domain.clone());
                    self.new_domain.clear();
                    self.status = format!("Added {domain}. Import a matching .kext to enable it.");
                }
            }
        });

        if self.domains.is_empty() {
            ui.add_space(8.0);
            ui.label("No domains configured yet.");
        } else {
            ui.add_space(8.0);
            let mut remove: Option<usize> = None;
            for (i, domain) in self.domains.iter().enumerate() {
                ui.horizontal(|ui| {
                    ui.monospace(domain);
                    if ui.small_button("Remove").clicked() {
                        remove = Some(i);
                    }
                });
            }
            if let Some(i) = remove {
                let removed = self.domains.remove(i);
                self.status = format!("Removed {removed}.");
            }
        }
    }

    fn settings(&mut self, ui: &mut egui::Ui) {
        ui.heading("Settings");
        ui.separator();

        egui::CollapsingHeader::new("AniList")
            .default_open(true)
            .show(ui, |ui| {
                ui.label("Client ID:");
                ui.add(
                    egui::TextEdit::singleline(&mut self.anilist_client_id)
                        .hint_text("AniList OAuth client id")
                        .desired_width(280.0),
                );
                ui.label("Uses implicit grant (no PKCE, no secret in the binary).");
            });

        egui::CollapsingHeader::new("MyAnimeList").show(ui, |ui| {
            ui.label("Client ID:");
            ui.add(
                egui::TextEdit::singleline(&mut self.mal_client_id)
                    .hint_text("MAL OAuth client id")
                    .desired_width(280.0),
            );
            ui.label("Uses authorization code + PKCE with a loopback redirect.");
        });

        egui::CollapsingHeader::new("Discord Rich Presence").show(ui, |ui| {
            ui.checkbox(&mut self.discord_enabled, "Show what I'm watching");
        });

        egui::CollapsingHeader::new("Playback & Motion").show(ui, |ui| {
            ui.checkbox(&mut self.auto_next, "Auto-play next episode");
            ui.checkbox(&mut self.reduce_motion, "Respect reduced motion (≤100 ms fades)");
        });

        ui.add_space(12.0);
        ui.separator();
        ui.label(egui::RichText::new(format!("Kurose {}", env!("CARGO_PKG_VERSION"))).strong());
        ui.label("Native Windows 10/11 · Rust · wgpu");
    }

    fn player(&mut self, ui: &mut egui::Ui) {
        ui.heading("Player");
        ui.label("libmpv embedded player with glassmorphic HUD.");
        ui.separator();
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if ui.button("⏮  Prev").clicked() {
                self.status = "Previous chapter.".into();
            }
            let play_label = if self.playing { "⏸  Pause" } else { "▶  Play" };
            if ui.button(play_label).clicked() {
                self.playing = !self.playing;
            }
            if ui.button("⏭  Next").clicked() {
                self.status = "Next chapter.".into();
            }
            ui.separator();
            ui.label("Speed:");
            for speed in [0.75_f32, 1.0, 1.25, 1.5, 2.0] {
                if ui.selectable_label((self.speed - speed).abs() < f32::EPSILON, format!("{speed}x")).clicked() {
                    self.speed = speed;
                }
            }
        });
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if ui.button("Sub").clicked() {
                self.status = "Subtitles toggled.".into();
            }
            if ui.button("Dub").clicked() {
                self.status = "Audio track toggled.".into();
            }
            if ui.button("Fullscreen").clicked() {
                self.status = "Fullscreen toggled.".into();
            }
        });
        ui.add_space(12.0);
        ui.label(format!("State: {} @ {:.2}x", if self.playing { "Playing" } else { "Paused" }, self.speed));
    }
}

impl eframe::App for KuroseApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.top_bar(ctx);

        egui::TopBottomPanel::bottom("kurose_status").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(&self.status);
            });
        });

        egui::CentralPanel::default().show(ctx, |ui| {
            let page = self.page;
            match page {
                AppPage::Home => self.home(ui),
                AppPage::Search => self.search(ui),
                AppPage::Detail => self.detail(ui),
                AppPage::Library => self.library(ui),
                AppPage::Extensions => self.extensions(ui),
                AppPage::Settings => self.settings(ui),
                AppPage::Player => self.player(ui),
            }
        });
    }
}
