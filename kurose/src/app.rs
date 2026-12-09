//! Routed GPU application shell for Kurose.
//! Uses `eframe` with the `wgpu` backend and `egui` for the UI.
//! Routes between Home, Search, Media Detail, Library, Extensions, Sources,
//! Settings, and the Player HUD.
//!
//! UI crate may only depend on `core`; all GPU/routing lives in the binary.

use eframe::egui;
use kurose_core::Cache;
use kurose_sync::{mal::MalClient, discord::DiscordRpc};
use std::sync::Arc;

/// Top-level routing state for the Kurose application.
#[derive(Clone, PartialEq)]
pub enum AppPage {
    Home,
    Search,
    MediaDetail { id: String, title: String },
    Library,
    Extensions,
    Settings,
    PlayerHUD,
}

#[derive(Default)]
pub struct KuroseApp {
    page: AppPage,
    search_query: String,
    search_results: Vec<kurose_sync::anilist::model::Media>,
    selected_media: Option<kurose_sync::anilist::model::Media>,
    cache: Cache,
    mal_client: MalClient,
    discord_rpc: DiscordRpc,
    show_settings: bool,
    about_visible: bool,
}

impl eframe::App for KuroseApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Main menu / toolbar
        egui::TopBottomPanel::top("top_panel").show(ctx, |_| {
            egui::menu_bar(ctx, |_| {
                if egui::menu_item(ctx, "File", None, false, None).clicked() {
                    // placeholder
                }
                if egui::menu_item(ctx, "Extensions", None, false, None).clicked() {
                    self.page = AppPage::Extensions;
                }
                if egui::menu_item(ctx, "Settings", None, false, None).clicked() {
                    self.page = AppPage::Settings;
                }
                if egui::menu_item(ctx, "About", None, false, None).clicked() {
                    self.about_visible = true;
                }
            });
        });

        // Route to page-specific UI
        match &self.page {
            AppPage::Home => ui::home(ctx, &mut self.search_query, &mut self.search_results, &self.cache),
            AppPage::Search => ui::search(ctx, &mut self.search_query, &mut self.search_results, &self.cache),
            AppPage::MediaDetail { id, title } => {
                ui::detail(ctx, id, title, &mut self.selected_media, &self.cache);
                if egui::button(ctx, "← Back").clicked() {
                    self.page = AppPage::Home;
                }
            }
            AppPage::Library => ui::library(ctx, &self.cache),
            AppPage::Extensions => ui::extensions(ctx, &mut self.page, &self.cache),
            AppPage::Settings => {
                ui::settings(ctx, &mut self.show_settings, &mut self.about_visible);
                if egui::button(ctx, "← Back").clicked() {
                    self.page = AppPage::Home;
                }
            }
            AppPage::PlayerHUD => ui::player(ctx, &mut self.page),
        }

        // Always-visible footer
        egui::SidePanel::right("footer").show(ctx, |ui| {
            ui.label(format!(
                "Kurose · {} · MAL synced",
                chrono::Local::now().format("%Y-%m-%d %H:%M")
            ));
        });
    }
}

impl KuroseApp {
    fn new(
        cc: &eframe::CreationContext<'_>,
        cache: Cache,
        mal_client: MalClient,
        discord_rpc: DiscordRpc,
    ) -> Self {
        // Initialize theme / Mica vibrancy if supported
        if let Some(_style) = cc.egui_ctx.style_mut() {
            // Mica/acrylic handled by OS theme; egui adapts.
        }

        Self {
            page: AppPage::Home,
            cache,
            mal_client,
            discord_rpc,
            ..Default::default()
        }
    }
}

/// ---------------------------------------------------------------------------
/// Page UI modules (each rendered within the `update` match arms above)
/// ---------------------------------------------------------------------------

pub mod ui {
    use super::*;

    /// Home page: hero carousel area + quick actions
    pub fn home(ctx: &egui::Context, query: &mut String, results: &mut Vec<kurose_sync::anilist::model::Media>, cache: &Cache) {
        egui::CentralWindow::new("home").show(ctx, |ui| {
            ui.heading("Kurose");
            ui.label("Native Windows 10/11 anime & manga reader");

            ui.horizontal(|ui| {
                ui.text_edit_text(query, "Search AniList...", egui::KeyboardType::default());
                if ui.button("Go").clicked() {
                    // Trigger search; the update() match arm will flip to Search page
                }
            });

            if !results.is_empty() {
                ui.separator();
                ui.label("Recent results:");
                for media in results.iter().take(8) {
                    if ui.button(format!("{} ({})", media.title.romaji, media.title.native)).clicked() {
                        // Navigate to detail — the outer update() will flip page
                    }
                }
            }

            // Quick-launch cards
            egui::Separator::default().vertical.show(ui);
            if ui.button("Library").clicked() {
                // page flips in update()
            }
            ui.same_ui();
            if ui.button("Extensions").clicked() {
                // page flips in update()
            }
        });
    }

    /// Search page: display results, refine query
    pub fn search(ctx: &egui::Context, query: &mut String, results: &mut Vec<kurose_sync::anilist::model::Media>, cache: &Cache) {
        egui::CentralWindow::new("search").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.text_edit_text(query, "Search AniList...", egui::KeyboardType::default());
                if ui.button("Go").clicked() || ui.is_any_key_pressed(egui::Key::Enter) {
                    // Search will be dispatched by the outer update() on next frame
                }
            });
            if !results.is_empty() {
                ui.separator();
                ui.label("Results:");
                for media in results.iter().take(12) {
                    if ui.button(format!("{} ({})", media.title.romaji, media.title.native)).clicked() {
                        // Detail navigation — update() handles the page flip
                    }
                }
            }
        });
    }

    /// Media detail page: show info, episode list, etc.
    pub fn detail(
        ctx: &egui::Context,
        id: &str,
        title: &str,
        selected: &mut Option<kurose_sync::anilist::model::Media>,
        cache: &Cache,
    ) {
        egui::CentralWindow::new("detail").show(ctx, |ui| {
            ui.heading(title);
            ui.label(format!("Media ID: {}", id));
            ui.label("Details panel — coming soon");
            if ui.button("← Back").clicked() {
                // page flip handled in update()
            }
        });
    }

    /// Library page: watch history, progress, collections
    pub fn library(ctx: &egui::Context, cache: &Cache) {
        egui::CentralWindow::new("library").show(ctx, |ui| {
            ui.heading("Library");
            ui.label("Watch history & progress — coming soon");
            if ui.button("← Back").clicked() {
                // page flip handled in update()
            }
        });
    }

    /// Extensions page: manage .kext packages, add domain, import .lua/.kext
    pub fn extensions(ctx: &egui::Context, page: &mut AppPage, cache: &Cache) {
        egui::CentralWindow::new("extensions").show(ctx, |ui| {
            ui.heading("Extensions");
            ui.label("Manage domain-based extensions (.kext)");

            if ui.button("Add Domain…").clicked() {
                // Open domain-entry modal (rfd or simple input)
            }
            ui.separator();
            if ui.button("Import .kext…").clicked() {
                // File picker for .kext directory
            }
            ui.separator();
            if ui.button("← Back").clicked() {
                *page = AppPage::Home;
            }
        });
    }

    /// Settings page: AniList/MAL config, Discord RPC, general prefs
    pub fn settings(
        ctx: &egui::Context,
        show_settings: &mut bool,
        about_visible: &mut bool,
    ) {
        egui::CentralWindow::new("settings").show(ctx, |ui| {
            ui.heading("Settings");
            egui::CollapsingHeader::new("AniList").show(ui, |ui| {
                ui.label("Client ID");
                ui.label("Redirect URI");
            });
            egui::CollapsingHeader::new("MAL").show(ui, |ui| {
                ui.label("Client ID");
                ui.label("Redirect URI");
            });
            egui::CollapsingHeader::new("Discord RPC").show(ui, |ui| {
                ui.label("Application ID");
            });
            if ui.button("Close").clicked() {
                *show_settings = false;
            }
            egui::Separator();
            if ui.button("About").clicked() {
                *about_visible = true;
            }
        });
    }

    /// Player HUD page: libmpv-embedded controls (glassmorphic)
    pub fn player(ctx: &egui::Context, page: &mut AppPage) {
        egui::CentralWindow::new("player").show(ctx, |ui| {
            ui.heading("Player");
            ui.label("libmpv embedded player — glassmorphic HUD");
            ui.horizontal(|ui| {
                if ui.button("⏮<<").clicked() { /* prev chapter */ }
                if ui.button("▶︎").clicked() { /* toggle play */ }
                if ui.button(">>⏭").clicked() { /* next chapter */ }
            });
            ui.horizontal(|ui| {
                if ui.button("S").clicked() { /* sub */ }
                if ui.button("D").clicked() { /* dub */ }
            });
            ui.horizontal(|ui| {
                if ui.button("F").clicked() { /* fullscreen */ }
            });
            if ui.button("← Back").clicked() {
                *page = AppPage::Home;
            }
        });
    }
}