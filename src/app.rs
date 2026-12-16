use crate::aria2::{
    format_bytes, format_eta, format_speed, Aria2Client, Aria2Daemon, DownloadItem, GlobalStat,
};
use crate::config::{AppConfig, ThemePreset};
use eframe::egui;
use egui::{Color32, RichText, Stroke, Vec2};
use egui_extras::{Column, TableBuilder};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CategoryFilter {
    All,
    Active,
    Waiting,
    Complete,
    Paused,
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DetailTab {
    General,
    Files,
    Trackers,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SettingsTab {
    Appearance,
    Downloads,
    Aria2Rpc,
}

enum UiMessage {
    DataUpdated {
        downloads: Vec<DownloadItem>,
        stat: GlobalStat,
    },
    RpcError(String),
    ActionSuccess(String),
    ActionError(String),
}

pub struct Aria2App {
    config: AppConfig,
    draft_config: AppConfig,
    daemon: Aria2Daemon,
    rt: tokio::runtime::Runtime,
    tx: Sender<UiMessage>,
    rx: Receiver<UiMessage>,

    downloads: Vec<DownloadItem>,
    global_stat: GlobalStat,
    rpc_connected: bool,
    status_message: String,
    last_refresh: Instant,

    // UI State
    filter: CategoryFilter,
    search_query: String,
    selected_gid: Option<String>,
    detail_tab: DetailTab,

    // Modals
    show_add_url_modal: bool,
    add_url_input: String,
    add_dir_input: String,

    show_settings_modal: bool,
    settings_tab: SettingsTab,
}

impl Aria2App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let config = AppConfig::load();
        apply_theme(&cc.egui_ctx, &config);

        let rt = tokio::runtime::Runtime::new().expect("Falha ao criar runtime Tokio");
        let (tx, rx) = mpsc::channel();
        let mut daemon = Aria2Daemon::new();

        let mut status_message = String::from("Inicializando...");
        if config.auto_start_daemon {
            match daemon.start(&config) {
                Ok(_) => status_message = String::from("aria2c iniciado em segundo plano."),
                Err(e) => status_message = format!("Aviso: {}", e),
            }
        }

        let app = Self {
            draft_config: config.clone(),
            add_dir_input: config.download_dir.clone(),
            config,
            daemon,
            rt,
            tx,
            rx,
            downloads: Vec::new(),
            global_stat: GlobalStat::default(),
            rpc_connected: false,
            status_message,
            last_refresh: Instant::now() - Duration::from_secs(10),
            filter: CategoryFilter::All,
            search_query: String::new(),
            selected_gid: None,
            detail_tab: DetailTab::General,
            show_add_url_modal: false,
            add_url_input: String::new(),
            show_settings_modal: false,
            settings_tab: SettingsTab::Appearance,
        };

        app.trigger_refresh(cc.egui_ctx.clone());
        app
    }

    fn trigger_refresh(&self, ctx: egui::Context) {
        let client = Aria2Client::from_config(&self.config);
        let tx = self.tx.clone();
        self.rt.spawn(async move {
            let stat_res = client.get_global_stat().await;
            let dl_res = client.fetch_all_downloads().await;
            match (stat_res, dl_res) {
                (Ok(stat), Ok(downloads)) => {
                    let _ = tx.send(UiMessage::DataUpdated { downloads, stat });
                }
                (Err(e), _) | (_, Err(e)) => {
                    let _ = tx.send(UiMessage::RpcError(e.to_string()));
                }
            }
            ctx.request_repaint();
        });
    }

    fn spawn_action<F>(&self, ctx: egui::Context, ok_msg: &'static str, fut: F)
    where
        F: std::future::Future<Output = anyhow::Result<String>> + Send + 'static,
    {
        let tx = self.tx.clone();
        self.rt.spawn(async move {
            match fut.await {
                Ok(_) => {
                    let _ = tx.send(UiMessage::ActionSuccess(ok_msg.to_string()));
                }
                Err(e) => {
                    let _ = tx.send(UiMessage::ActionError(e.to_string()));
                }
            }
            ctx.request_repaint();
        });
    }

    fn filtered_downloads(&self) -> Vec<&DownloadItem> {
        let q = self.search_query.trim().to_lowercase();
        self.downloads
            .iter()
            .filter(|d| {
                let cat_ok = match self.filter {
                    CategoryFilter::All => true,
                    CategoryFilter::Active => d.status == "active",
                    CategoryFilter::Waiting => d.status == "waiting",
                    CategoryFilter::Complete => d.status == "complete",
                    CategoryFilter::Paused => d.status == "paused",
                    CategoryFilter::Error => d.status == "error" || d.status == "removed",
                };
                if !cat_ok {
                    return false;
                }
                if q.is_empty() {
                    return true;
                }
                d.display_name().to_lowercase().contains(&q)
            })
            .collect()
    }

    fn count_by_status(&self, status: &str) -> usize {
        self.downloads.iter().filter(|d| d.status == status).count()
    }
}

impl eframe::App for Aria2App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Processar mensagens do runtime Tokio
        let mut need_immediate_refresh = false;
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                UiMessage::DataUpdated { downloads, stat } => {
                    self.downloads = downloads;
                    self.global_stat = stat;
                    if !self.rpc_connected {
                        self.status_message = "Conectado ao aria2c RPC.".to_string();
                    }
                    self.rpc_connected = true;
                }
                UiMessage::RpcError(e) => {
                    self.rpc_connected = false;
                    self.status_message = format!("Desconectado do aria2c: {}", e);
                }
                UiMessage::ActionSuccess(m) => {
                    self.status_message = m;
                    need_immediate_refresh = true;
                }
                UiMessage::ActionError(e) => {
                    self.status_message = format!("Erro: {}", e);
                }
            }
        }

        let interval = Duration::from_millis(self.config.refresh_interval_ms.max(250));
        if need_immediate_refresh || self.last_refresh.elapsed() >= interval {
            self.last_refresh = Instant::now();
            self.trigger_refresh(ctx.clone());
        }
        ctx.request_repaint_after(interval);

        let accent = Color32::from_rgb(
            self.config.accent_color[0],
            self.config.accent_color[1],
            self.config.accent_color[2],
        );

        // 1. Barra Superior (Toolbar)
        egui::TopBottomPanel::top("toolbar").show(ctx, |ui| {
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                if ui
                    .button(RichText::new("➕ Adicionar URL / Magnet").strong())
                    .clicked()
                {
                    self.add_dir_input = self.config.download_dir.clone();
                    self.show_add_url_modal = true;
                }

                if ui.button("📂 Abrir .torrent").clicked() {
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter("Torrent", &["torrent"])
                        .pick_file()
                    {
                        if let Ok(bytes) = std::fs::read(&path) {
                            let client = Aria2Client::from_config(&self.config);
                            let dir = Some(self.config.download_dir.clone());
                            self.spawn_action(ctx.clone(), "Torrent adicionado!", async move {
                                client.add_torrent(&bytes, dir).await
                            });
                        }
                    }
                }

                ui.separator();

                let selected = self
                    .selected_gid
                    .as_ref()
                    .and_then(|gid| self.downloads.iter().find(|d| &d.gid == gid))
                    .cloned();

                let can_pause = selected
                    .as_ref()
                    .map(|d| d.status == "active" || d.status == "waiting")
                    .unwrap_or(false);
                let can_resume = selected
                    .as_ref()
                    .map(|d| d.status == "paused")
                    .unwrap_or(false);
                let has_sel = selected.is_some();

                if ui
                    .add_enabled(can_pause, egui::Button::new("⏸ Pausar"))
                    .clicked()
                {
                    if let Some(d) = &selected {
                        let client = Aria2Client::from_config(&self.config);
                        let gid = d.gid.clone();
                        self.spawn_action(ctx.clone(), "Download pausado.", async move {
                            client.pause(&gid).await
                        });
                    }
                }

                if ui
                    .add_enabled(can_resume, egui::Button::new("▶ Retomar"))
                    .clicked()
                {
                    if let Some(d) = &selected {
                        let client = Aria2Client::from_config(&self.config);
                        let gid = d.gid.clone();
                        self.spawn_action(ctx.clone(), "Download retomado.", async move {
                            client.unpause(&gid).await
                        });
                    }
                }

                if ui
                    .add_enabled(has_sel, egui::Button::new("🗑 Remover"))
                    .clicked()
                {
                    if let Some(d) = &selected {
                        let client = Aria2Client::from_config(&self.config);
                        let gid = d.gid.clone();
                        let is_stopped =
                            d.status == "complete" || d.status == "error" || d.status == "removed";
                        self.spawn_action(ctx.clone(), "Download removido.", async move {
                            if is_stopped {
                                client.remove_download_result(&gid).await
                            } else {
                                client.remove(&gid).await
                            }
                        });
                        self.selected_gid = None;
                    }
                }

                if ui.button("🧹 Limpar Concluídos").clicked() {
                    let client = Aria2Client::from_config(&self.config);
                    self.spawn_action(ctx.clone(), "Histórico limpo.", async move {
                        client.purge_download_result().await
                    });
                }

                ui.separator();

                ui.label("🔍");
                ui.add(
                    egui::TextEdit::singleline(&mut self.search_query)
                        .hint_text("Filtrar downloads...")
                        .desired_width(160.0),
                );

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("⚙ Configurações").clicked() {
                        self.draft_config = self.config.clone();
                        self.show_settings_modal = true;
                    }
                });
            });
            ui.add_space(4.0);
        });

        // 2. Barra de Status Inferior
        egui::TopBottomPanel::bottom("status_bar").show(ctx, |ui| {
            ui.add_space(2.0);
            ui.horizontal(|ui| {
                let (dot_color, conn_text) = if self.rpc_connected {
                    (Color32::from_rgb(34, 197, 94), "Conectado")
                } else {
                    (Color32::from_rgb(239, 68, 68), "Desconectado")
                };
                ui.colored_label(dot_color, "●");
                ui.label(conn_text);
                ui.separator();
                ui.label(&self.status_message);

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(format!(
                        "↑ {}",
                        format_speed(self.global_stat.ul_speed())
                    ));
                    ui.separator();
                    ui.colored_label(
                        accent,
                        format!("↓ {}", format_speed(self.global_stat.dl_speed())),
                    );
                });
            });
            ui.add_space(2.0);
        });

        // 3. Barra Lateral (Categorias)
        if self.config.show_sidebar {
            egui::SidePanel::left("sidebar")
                .resizable(true)
                .default_width(180.0)
                .show(ctx, |ui| {
                    ui.add_space(6.0);
                    ui.heading("Categorias");
                    ui.separator();

                    let items = [
                        (CategoryFilter::All, format!("📥 Todos ({})", self.downloads.len())),
                        (
                            CategoryFilter::Active,
                            format!("⬇ Baixando ({})", self.count_by_status("active")),
                        ),
                        (
                            CategoryFilter::Waiting,
                            format!("⏳ Na Fila ({})", self.count_by_status("waiting")),
                        ),
                        (
                            CategoryFilter::Complete,
                            format!("✅ Concluídos ({})", self.count_by_status("complete")),
                        ),
                        (
                            CategoryFilter::Paused,
                            format!("⏸ Pausados ({})", self.count_by_status("paused")),
                        ),
                        (
                            CategoryFilter::Error,
                            format!("❌ Com Erro ({})", self.count_by_status("error")),
                        ),
                    ];

                    for (cat, label) in items {
                        let selected = self.filter == cat;
                        if ui.selectable_label(selected, label).clicked() {
                            self.filter = cat;
                        }
                    }

                    ui.add_space(16.0);
                    ui.separator();
                    ui.label(RichText::new("Atalhos Rápidos").small().weak());
                    if !self.rpc_connected && ui.button("🔄 Iniciar aria2c").clicked() {
                        match self.daemon.start(&self.config) {
                            Ok(_) => {
                                self.status_message = "aria2c iniciado.".to_string();
                                self.trigger_refresh(ctx.clone());
                            }
                            Err(e) => self.status_message = format!("Erro: {}", e),
                        }
                    }
                });
        }

        // 4. Painel Inferior de Detalhes
        if self.config.show_details_panel {
            egui::TopBottomPanel::bottom("details_panel")
                .resizable(true)
                .default_height(170.0)
                .show(ctx, |ui| {
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.selectable_value(&mut self.detail_tab, DetailTab::General, "Geral");
                        ui.selectable_value(&mut self.detail_tab, DetailTab::Files, "Arquivos");
                        ui.selectable_value(
                            &mut self.detail_tab,
                            DetailTab::Trackers,
                            "Trackers / Peers",
                        );
                    });
                    ui.separator();

                    let selected = self
                        .selected_gid
                        .as_ref()
                        .and_then(|gid| self.downloads.iter().find(|d| &d.gid == gid));

                    if let Some(item) = selected {
                        egui::ScrollArea::vertical().show(ui, |ui| match self.detail_tab {
                            DetailTab::General => {
                                egui::Grid::new("detail_grid")
                                    .num_columns(2)
                                    .spacing([16.0, 4.0])
                                    .show(ui, |ui| {
                                        ui.label(RichText::new("Nome:").strong());
                                        ui.label(item.display_name());
                                        ui.end_row();

                                        ui.label(RichText::new("GID:").strong());
                                        ui.label(&item.gid);
                                        ui.end_row();

                                        ui.label(RichText::new("Pasta:").strong());
                                        ui.label(&item.dir);
                                        ui.end_row();

                                        ui.label(RichText::new("Progresso:").strong());
                                        ui.label(format!(
                                            "{:.1}% ({} / {})",
                                            item.progress() * 100.0,
                                            format_bytes(item.completed_bytes()),
                                            format_bytes(item.total_bytes())
                                        ));
                                        ui.end_row();

                                        if let Some(err) = &item.error_message {
                                            ui.label(
                                                RichText::new("Erro:")
                                                    .strong()
                                                    .color(Color32::LIGHT_RED),
                                            );
                                            ui.colored_label(Color32::LIGHT_RED, err);
                                            ui.end_row();
                                        }
                                    });
                            }
                            DetailTab::Files => {
                                for f in &item.files {
                                    let len: u64 = f.length.parse().unwrap_or(0);
                                    let comp: u64 = f.completed_length.parse().unwrap_or(0);
                                    ui.horizontal(|ui| {
                                        ui.label(format!("[{}]", f.index));
                                        ui.label(&f.path);
                                        ui.label(format!(
                                            "({} / {})",
                                            format_bytes(comp),
                                            format_bytes(len)
                                        ));
                                    });
                                }
                            }
                            DetailTab::Trackers => {
                                if let Some(bt) = &item.bittorrent {
                                    if bt.announce_list.is_empty() {
                                        ui.label("Nenhum tracker listado.");
                                    } else {
                                        for tier in &bt.announce_list {
                                            for tracker in tier {
                                                ui.label(tracker);
                                            }
                                        }
                                    }
                                } else {
                                    ui.label("Download HTTP/FTP (sem trackers BitTorrent).");
                                }
                            }
                        });
                    } else {
                        ui.centered_and_justified(|ui| {
                            ui.label(
                                RichText::new("Selecione um download na tabela para ver os detalhes.")
                                    .weak(),
                            );
                        });
                    }
                });
        }

        // 5. Tabela Central de Downloads
        egui::CentralPanel::default().show(ctx, |ui| {
            let filtered: Vec<DownloadItem> =
                self.filtered_downloads().into_iter().cloned().collect();

            if filtered.is_empty() {
                ui.centered_and_justified(|ui| {
                    ui.vertical_centered(|ui| {
                        ui.add_space(40.0);
                        ui.heading("Nenhum download encontrado");
                        ui.label(
                            RichText::new("Clique em 'Adicionar URL / Magnet' ou 'Abrir .torrent' para começar.")
                                .weak(),
                        );
                    });
                });
                return;
            }

            let row_height = if self.config.compact_rows { 22.0 } else { 28.0 };

            TableBuilder::new(ui)
                .striped(true)
                .resizable(true)
                .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
                .column(Column::remainder().at_least(180.0)) // Nome
                .column(Column::initial(90.0).at_least(70.0)) // Tamanho
                .column(Column::initial(150.0).at_least(110.0)) // Progresso
                .column(Column::initial(95.0).at_least(75.0)) // Vel Down
                .column(Column::initial(90.0).at_least(70.0)) // Vel Up
                .column(Column::initial(75.0).at_least(60.0)) // ETA
                .column(Column::initial(85.0).at_least(70.0)) // Status
                .header(24.0, |mut header| {
                    header.col(|ui| {
                        ui.strong("Nome");
                    });
                    header.col(|ui| {
                        ui.strong("Tamanho");
                    });
                    header.col(|ui| {
                        ui.strong("Progresso");
                    });
                    header.col(|ui| {
                        ui.strong("↓ Vel");
                    });
                    header.col(|ui| {
                        ui.strong("↑ Vel");
                    });
                    header.col(|ui| {
                        ui.strong("ETA");
                    });
                    header.col(|ui| {
                        ui.strong("Status");
                    });
                })
                .body(|body| {
                    body.rows(row_height, filtered.len(), |mut row| {
                        let item = &filtered[row.index()];
                        let is_selected = self.selected_gid.as_deref() == Some(&item.gid);
                        row.set_selected(is_selected);

                        row.col(|ui| {
                            if ui
                                .selectable_label(is_selected, item.display_name())
                                .clicked()
                            {
                                self.selected_gid = Some(item.gid.clone());
                            }
                        });
                        row.col(|ui| {
                            ui.label(format_bytes(item.total_bytes()));
                        });
                        row.col(|ui| {
                            let prog = item.progress();
                            let bar = egui::ProgressBar::new(prog)
                                .text(format!("{:.1}%", prog * 100.0))
                                .fill(accent);
                            ui.add(bar);
                        });
                        row.col(|ui| {
                            ui.label(format_speed(item.dl_speed()));
                        });
                        row.col(|ui| {
                            ui.label(format_speed(item.ul_speed()));
                        });
                        row.col(|ui| {
                            ui.label(format_eta(item.eta_seconds()));
                        });
                        row.col(|ui| {
                            let (txt, col) = match item.status.as_str() {
                                "active" => ("Baixando", accent),
                                "waiting" => ("Na fila", Color32::YELLOW),
                                "paused" => ("Pausado", Color32::GRAY),
                                "complete" => ("Concluído", Color32::from_rgb(34, 197, 94)),
                                "error" => ("Erro", Color32::LIGHT_RED),
                                other => (other, Color32::WHITE),
                            };
                            ui.colored_label(col, txt);
                        });
                    });
                });
        });

        // 6. Modal: Adicionar URL / Magnet
        if self.show_add_url_modal {
            egui::Window::new("Adicionar Download")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                .show(ctx, |ui| {
                    ui.set_min_width(440.0);
                    ui.label("URLs ou Magnet Links (um por linha):");
                    ui.add(
                        egui::TextEdit::multiline(&mut self.add_url_input)
                            .desired_rows(4)
                            .desired_width(f32::INFINITY)
                            .hint_text("https://exemplo.com/arquivo.iso\nmagnet:?xt=urn:btih:..."),
                    );
                    ui.add_space(8.0);
                    ui.label("Pasta de destino:");
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.add_dir_input)
                                .desired_width(340.0),
                        );
                        if ui.button("Procurar...").clicked() {
                            if let Some(folder) = rfd::FileDialog::new().pick_folder() {
                                self.add_dir_input = folder.to_string_lossy().to_string();
                            }
                        }
                    });
                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        if ui.button("Cancelar").clicked() {
                            self.show_add_url_modal = false;
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button(RichText::new("⬇ Baixar").strong()).clicked() {
                                let urls: Vec<String> = self
                                    .add_url_input
                                    .lines()
                                    .map(|s| s.trim().to_string())
                                    .filter(|s| !s.is_empty())
                                    .collect();
                                if !urls.is_empty() {
                                    let client = Aria2Client::from_config(&self.config);
                                    let dir = Some(self.add_dir_input.clone());
                                    self.spawn_action(
                                        ctx.clone(),
                                        "Download(s) adicionado(s)!",
                                        async move {
                                            for u in urls {
                                                client.add_uri(vec![u], dir.clone()).await?;
                                            }
                                            Ok("OK".to_string())
                                        },
                                    );
                                }
                                self.add_url_input.clear();
                                self.show_add_url_modal = false;
                            }
                        });
                    });
                });
        }

        // 7. Modal: Configurações & Personalização
        if self.show_settings_modal {
            egui::Window::new("Configurações & Personalização")
                .collapsible(false)
                .resizable(true)
                .default_width(500.0)
                .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.selectable_value(
                            &mut self.settings_tab,
                            SettingsTab::Appearance,
                            "🎨 Aparência",
                        );
                        ui.selectable_value(
                            &mut self.settings_tab,
                            SettingsTab::Downloads,
                            "⬇ Downloads",
                        );
                        ui.selectable_value(
                            &mut self.settings_tab,
                            SettingsTab::Aria2Rpc,
                            "⚙ Aria2c / RPC",
                        );
                    });
                    ui.separator();

                    match self.settings_tab {
                        SettingsTab::Appearance => {
                            egui::Grid::new("cfg_appearance")
                                .num_columns(2)
                                .spacing([16.0, 8.0])
                                .show(ui, |ui| {
                                    ui.label("Tema:");
                                    egui::ComboBox::from_id_salt("theme_combo")
                                        .selected_text(self.draft_config.theme.name())
                                        .show_ui(ui, |ui| {
                                            for t in ThemePreset::all() {
                                                ui.selectable_value(
                                                    &mut self.draft_config.theme,
                                                    *t,
                                                    t.name(),
                                                );
                                            }
                                        });
                                    ui.end_row();

                                    ui.label("Cor de destaque:");
                                    ui.color_edit_button_srgb(&mut self.draft_config.accent_color);
                                    ui.end_row();

                                    ui.label("Escala da interface:");
                                    ui.add(
                                        egui::Slider::new(&mut self.draft_config.ui_scale, 0.8..=1.5)
                                            .step_by(0.05),
                                    );
                                    ui.end_row();

                                    ui.label("Mostrar barra lateral:");
                                    ui.checkbox(&mut self.draft_config.show_sidebar, "");
                                    ui.end_row();

                                    ui.label("Mostrar painel de detalhes:");
                                    ui.checkbox(&mut self.draft_config.show_details_panel, "");
                                    ui.end_row();

                                    ui.label("Linhas compactas na tabela:");
                                    ui.checkbox(&mut self.draft_config.compact_rows, "");
                                    ui.end_row();
                                });
                        }
                        SettingsTab::Downloads => {
                            egui::Grid::new("cfg_downloads")
                                .num_columns(2)
                                .spacing([16.0, 8.0])
                                .show(ui, |ui| {
                                    ui.label("Pasta padrão:");
                                    ui.horizontal(|ui| {
                                        ui.text_edit_singleline(&mut self.draft_config.download_dir);
                                        if ui.button("...").clicked() {
                                            if let Some(p) = rfd::FileDialog::new().pick_folder() {
                                                self.draft_config.download_dir =
                                                    p.to_string_lossy().to_string();
                                            }
                                        }
                                    });
                                    ui.end_row();

                                    ui.label("Downloads simultâneos:");
                                    ui.add(egui::DragValue::new(
                                        &mut self.draft_config.max_concurrent_downloads,
                                    ).range(1..=32));
                                    ui.end_row();

                                    ui.label("Conexões por servidor:");
                                    ui.add(egui::DragValue::new(
                                        &mut self.draft_config.max_connection_per_server,
                                    ).range(1..=16));
                                    ui.end_row();

                                    ui.label("Limite global ↓ (ex: 0, 5M, 500K):");
                                    ui.text_edit_singleline(
                                        &mut self.draft_config.max_overall_download_limit,
                                    );
                                    ui.end_row();

                                    ui.label("Limite global ↑ (ex: 0, 1M):");
                                    ui.text_edit_singleline(
                                        &mut self.draft_config.max_overall_upload_limit,
                                    );
                                    ui.end_row();
                                });
                        }
                        SettingsTab::Aria2Rpc => {
                            egui::Grid::new("cfg_rpc")
                                .num_columns(2)
                                .spacing([16.0, 8.0])
                                .show(ui, |ui| {
                                    ui.label("Executável aria2c:");
                                    ui.text_edit_singleline(&mut self.draft_config.aria2c_path);
                                    ui.end_row();

                                    ui.label("Iniciar automaticamente:");
                                    ui.checkbox(&mut self.draft_config.auto_start_daemon, "");
                                    ui.end_row();

                                    ui.label("Host RPC:");
                                    ui.text_edit_singleline(&mut self.draft_config.rpc_host);
                                    ui.end_row();

                                    ui.label("Porta RPC:");
                                    ui.add(egui::DragValue::new(&mut self.draft_config.rpc_port));
                                    ui.end_row();

                                    ui.label("Secret Token:");
                                    ui.text_edit_singleline(&mut self.draft_config.rpc_secret);
                                    ui.end_row();
                                });
                        }
                    }

                    ui.add_space(12.0);
                    ui.separator();
                    ui.horizontal(|ui| {
                        if ui.button("Cancelar").clicked() {
                            self.show_settings_modal = false;
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button(RichText::new("💾 Salvar e Aplicar").strong()).clicked() {
                                self.config = self.draft_config.clone();
                                let _ = self.config.save();
                                apply_theme(ctx, &self.config);

                                let client = Aria2Client::from_config(&self.config);
                                let cfg_clone = self.config.clone();
                                self.spawn_action(
                                    ctx.clone(),
                                    "Configurações salvas e aplicadas!",
                                    async move { client.change_global_options(&cfg_clone).await },
                                );
                                self.show_settings_modal = false;
                            }
                        });
                    });
                });
        }
    }
}

pub fn apply_theme(ctx: &egui::Context, cfg: &AppConfig) {
    ctx.set_pixels_per_point(cfg.ui_scale);
    let accent = Color32::from_rgb(cfg.accent_color[0], cfg.accent_color[1], cfg.accent_color[2]);

    let mut visuals = match cfg.theme {
        ThemePreset::Light => egui::Visuals::light(),
        _ => egui::Visuals::dark(),
    };

    match cfg.theme {
        ThemePreset::Midnight => {
            visuals.panel_fill = Color32::from_rgb(15, 23, 42);
            visuals.window_fill = Color32::from_rgb(15, 23, 42);
            visuals.extreme_bg_color = Color32::from_rgb(9, 14, 28);
        }
        ThemePreset::Dracula => {
            visuals.panel_fill = Color32::from_rgb(40, 42, 54);
            visuals.window_fill = Color32::from_rgb(40, 42, 54);
            visuals.extreme_bg_color = Color32::from_rgb(30, 31, 41);
        }
        ThemePreset::Nord => {
            visuals.panel_fill = Color32::from_rgb(46, 52, 64);
            visuals.window_fill = Color32::from_rgb(46, 52, 64);
            visuals.extreme_bg_color = Color32::from_rgb(36, 41, 51);
        }
        _ => {}
    }

    visuals.selection.bg_fill = accent.linear_multiply(0.35);
    visuals.selection.stroke = Stroke::new(1.0_f32, accent);
    ctx.set_visuals(visuals);
}
