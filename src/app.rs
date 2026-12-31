use std::sync::mpsc::{channel, Receiver, Sender};

use barnsley::animation::AnimationSequence;
use barnsley::config::{Config, EvaluationSettings, ImageSettings};
use barnsley::ifs::IFS;
use barnsley::image::Image;
use barnsley::transform::{
    AffineTransform, InverseJuliaTransform, LinearTransform, Transform, Transformable,
};
use barnsley::util::Color;
use egui::{self, FontId, RichText, Ui, Vec2};
use egui_extras::install_image_loaders;
use serde::{Deserialize, Serialize};
#[cfg(target_arch = "wasm32")]
use std::future::Future;
use std::io::Cursor;
use strum::IntoEnumIterator;

use crate::movie::{AfterRender, Movie, MovieInputs};
use crate::transform::Visualize;

/// Below this width (in points) the controls move under the fractal instead of beside it.
const NARROW_SCREEN_WIDTH: f32 = 700.0;
/// Width of the controls panel on wide screens.
const SIDE_PANEL_WIDTH: f32 = 400.0;
/// Index of the start transforms in the animation sequence.
const START: usize = 0;
/// Index of the end transforms in the animation sequence.
const END: usize = 1;

/// The tabs of the controls panel.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Transforms,
    Movie,
    Quality,
    About,
}

impl Tab {
    fn label(self) -> &'static str {
        match self {
            Tab::Transforms => "Transforms",
            Tab::Movie => "Movie",
            Tab::Quality => "Quality",
            Tab::About => "About",
        }
    }
}

/// What Save parameters writes. It is a barnsley config with the start transforms,
/// so the barnsley command line can still read it, plus the end transforms and movie settings.
#[derive(Serialize, Deserialize)]
struct SavedParameters {
    #[serde(flatten)]
    config: Config,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    end_transforms: Option<Vec<Transform>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    movie_frames: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    movie_fps: Option<f32>,
}

pub struct MyApp {
    animation_sequence: AnimationSequence,
    rendered_image: Image,
    num_points: usize,
    num_iterations: usize,
    width: usize,
    height: usize,
    selected_transform_to_add: Transform,
    pub(crate) delete_triggered: bool,
    pub(crate) transform_to_delete: usize,
    pub(crate) rerender: bool,
    /// Goes up by one every time the fractal is redrawn.
    render_count: u32,
    text_channel: (Sender<String>, Receiver<String>),
    /// Which end of the movie the transform editor changes: `START` or `END`.
    editing: usize,
    movie: Movie,
    /// A problem to show next to the movie buttons, such as unreadable parameters.
    movie_message: Option<String>,
    /// The open tab of the controls panel.
    tab: Tab,
}

fn default_ifs() -> IFS {
    let mut ifs = IFS::new();
    ifs.add_transform(
        LinearTransform::new(
            0.07927406,
            0.4419875,
            -0.64647937,
            0.19174504,
            Color {
                r: 0.13267994,
                g: 0.49911928,
                b: 0.9295654,
            },
            0.93828845,
        )
        .into(),
    );
    ifs.add_transform(
        InverseJuliaTransform::new(
            1.1700816,
            2.9560707,
            Color {
                r: 0.9284186,
                g: 0.4638964,
                b: 0.20791459,
            },
            0.95615274,
        )
        .into(),
    );
    ifs.add_transform(
        InverseJuliaTransform::new(
            1.0998807,
            1.9877317,
            Color {
                r: 0.41831225,
                g: 0.5540522,
                b: 0.46177816,
            },
            1.0506994,
        )
        .into(),
    );
    ifs
}

fn ifs_from_transforms(transforms: Vec<Transform>) -> IFS {
    let mut ifs = IFS::new();
    for transform in transforms {
        ifs.add_transform(transform);
    }
    ifs
}

impl Default for MyApp {
    fn default() -> Self {
        Self {
            animation_sequence: AnimationSequence {
                ifs_vec: vec![default_ifs(), default_ifs()],
                step_counts: vec![2],
            },
            rendered_image: Image::new(1024, 1024),
            num_points: 1000,
            num_iterations: 1000,
            width: 1024,
            height: 1024,
            selected_transform_to_add: Transform::AffineTransform(AffineTransform::default()),
            delete_triggered: false,
            transform_to_delete: 0,
            rerender: true,
            render_count: 0,
            text_channel: channel(),
            editing: START,
            movie: Movie::default(),
            movie_message: None,
            // Open on About, so first-time visitors see what the app is and how to use it.
            tab: Tab::About,
        }
    }
}

impl MyApp {
    /// Redraws the fractal for the end being edited, from the current transforms and settings.
    fn render(&mut self) {
        let mut image = Image::new(self.width, self.height);
        self.animation_sequence.ifs_vec[self.editing].evaluate(
            &mut image,
            self.num_points,
            self.num_iterations,
        );
        self.rendered_image = image;
        self.render_count = self.render_count.wrapping_add(1);
    }

    fn start_ifs(&self) -> &IFS {
        &self.animation_sequence.ifs_vec[START]
    }

    fn end_ifs(&self) -> &IFS {
        &self.animation_sequence.ifs_vec[END]
    }

    /// Everything the movie depends on, used to tell when its frames are out of date.
    fn movie_inputs(&self) -> MovieInputs {
        MovieInputs {
            start: serde_json::to_string(&self.start_ifs().transforms).unwrap_or_default(),
            end: serde_json::to_string(&self.end_ifs().transforms).unwrap_or_default(),
            width: self.width,
            height: self.height,
            num_points: self.num_points,
            num_iterations: self.num_iterations,
            num_frames: self.movie.num_frames,
            size: self.movie.size,
        }
    }

    fn saved_parameters(&self) -> SavedParameters {
        SavedParameters {
            config: Config {
                image_settings: ImageSettings {
                    width: self.width as u32,
                    height: self.height as u32,
                    path: "empty.png".into(),
                },
                evaluation_settings: EvaluationSettings {
                    num_iterations: self.num_iterations as u32,
                    num_points: self.num_points as u32,
                },
                transforms: self.start_ifs().transforms.clone(),
            },
            end_transforms: Some(self.end_ifs().transforms.clone()),
            movie_frames: Some(self.movie.num_frames),
            movie_fps: Some(self.movie.fps),
        }
    }

    /// Loads a file written by Save parameters, or a plain barnsley config.
    fn load_parameters(&mut self, text: &str) {
        let saved: SavedParameters = match serde_json::from_str(text) {
            Ok(saved) => saved,
            Err(err) => {
                self.movie_message = Some(format!("Could not read that parameters file: {err}"));
                return;
            }
        };
        let start = ifs_from_transforms(saved.config.transforms);
        // Without matching end transforms, the movie starts as a still: a copy of the start.
        let end = saved
            .end_transforms
            .map(ifs_from_transforms)
            .filter(|end| end.check_transforms_match(&start))
            .unwrap_or_else(|| start.clone());
        self.animation_sequence.ifs_vec = vec![start, end];
        self.width = saved.config.image_settings.width as usize;
        self.height = saved.config.image_settings.height as usize;
        self.num_iterations = saved.config.evaluation_settings.num_iterations as usize;
        self.num_points = saved.config.evaluation_settings.num_points as usize;
        if let Some(frames) = saved.movie_frames {
            self.movie.num_frames = frames.clamp(2, 240);
        }
        if let Some(fps) = saved.movie_fps {
            self.movie.fps = fps.clamp(1.0, 60.0);
        }
        self.movie.stop();
        self.movie_message = None;
        self.rerender = true;
    }

    fn still_png_bytes(&self) -> Vec<u8> {
        let mut bytes: Vec<u8> = Vec::new();
        let save_scale =
            1.max((self.num_points * self.num_iterations) / (self.width * self.height));
        let buffer = array_to_image(self.rendered_image.to_u8(save_scale));
        let _ = buffer.write_to(&mut Cursor::new(&mut bytes), image::ImageFormat::Png);
        bytes
    }

    fn render_transform_ui(&mut self, ui: &mut Ui, index: usize) {
        let show_delete = self.start_ifs().len() > 1;
        for (transform_counter, transform) in &mut self
            .animation_sequence
            .ifs_vec
            .get_mut(index)
            .unwrap()
            .transforms
            .iter_mut()
            .enumerate()
        {
            let (rerender_update, delete_trigger_update) = match transform {
                Transform::LinearTransform(t) => {
                    t.ui(ui, format!("Linear: {transform_counter}"), show_delete)
                }
                Transform::AffineTransform(t) => {
                    t.ui(ui, format!("Affine: {transform_counter}"), show_delete)
                }
                Transform::MoebiusTransform(t) => {
                    t.ui(ui, format!("Moebius: {transform_counter}"), show_delete)
                }
                Transform::InverseJuliaTransform(t) => t.ui(
                    ui,
                    format!("InverseJulia: {transform_counter}"),
                    show_delete,
                ),
            };

            self.rerender |= rerender_update;
            self.delete_triggered |= delete_trigger_update;

            if delete_trigger_update {
                self.transform_to_delete = transform_counter;
            }
        }
    }

    /// The top bar: the app name, the main actions, and which end of the movie is being edited.
    /// It stays in view on every screen size, so Randomize and Save are always one tap away.
    fn top_bar_ui(&mut self, ui: &mut Ui, narrow: bool) {
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new("Barnsley")
                    .font(FontId::proportional(if narrow { 20.0 } else { 24.0 }))
                    .strong(),
            );
            ui.add_space(8.0);
            if ui
                .button(RichText::new("⟳ Randomize").strong())
                .on_hover_text(
                    "New random numbers for the end you're editing. Randomizing the start also resets the end to match it.",
                )
                .clicked()
            {
                self.randomize();
            }
            if narrow {
                // Phones don't have room for every button, so the file actions share a menu.
                ui.menu_button("Save ▾", |ui| {
                    if ui.button("Save image").clicked() {
                        self.save_image();
                        ui.close();
                    }
                    if ui.button("Save parameters").clicked() {
                        self.save_parameters();
                        ui.close();
                    }
                    if ui.button("Open parameters").clicked() {
                        self.open_parameters(ui.ctx());
                        ui.close();
                    }
                });
            } else {
                if ui.button("Open parameters").clicked() {
                    self.open_parameters(ui.ctx());
                }
                if ui.button("Save image").clicked() {
                    self.save_image();
                }
                if ui.button("Save parameters").clicked() {
                    self.save_parameters();
                }
                ui.add_space(8.0);
            }
            // Keep the Start/End switch together, so it wraps onto its own line as one piece.
            ui.horizontal(|ui| {
                if !narrow {
                    ui.separator();
                    ui.label(RichText::new("Editing").color(crate::style::MUTED));
                }
                let before = self.editing;
                ui.selectable_value(&mut self.editing, START, "Start")
                    .on_hover_text("Edit the transforms the movie starts from");
                ui.selectable_value(&mut self.editing, END, "End")
                    .on_hover_text("Edit the transforms the movie ends on");
                if self.editing != before {
                    self.movie.stop();
                    self.rerender = true;
                }
            });
        });
    }

    /// The tab row and the open tab's contents, which scroll on their own.
    fn controls_ui(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            for tab in [Tab::Transforms, Tab::Movie, Tab::Quality, Tab::About] {
                ui.selectable_value(&mut self.tab, tab, tab.label());
            }
        });
        ui.separator();
        egui::ScrollArea::vertical().show(ui, |ui| {
            match self.tab {
                Tab::Transforms => self.transforms_ui(ui),
                Tab::Movie => self.movie_ui(ui),
                Tab::Quality => self.quality_ui(ui),
                Tab::About => about_ui(ui),
            }
            if let Some(message) = &self.movie_message {
                ui.colored_label(egui::Color32::from_rgb(0xff, 0x80, 0x70), message);
            }
        });
        self.apply_pending_changes();
    }

    /// Redraws or deletes a transform if anything this frame asked for it.
    fn apply_pending_changes(&mut self) {
        if self.rerender {
            self.movie.stop();
            self.render();
            self.rerender = false;
        }

        if self.delete_triggered {
            self.delete_triggered = false;
            // Never delete the last transform.
            if self.start_ifs().len() > 1 {
                for ifs in self.animation_sequence.ifs_vec.iter_mut() {
                    ifs.delete_transform(self.transform_to_delete);
                }
                self.movie.stop();
                self.render();
            }
        }
    }

    fn randomize(&mut self) {
        self.animation_sequence.ifs_vec[self.editing].randomize();
        if self.editing == START {
            self.animation_sequence.ifs_vec[END] = self.start_ifs().clone();
        }
        self.movie.stop();
        self.render();
    }

    /// The Transforms tab: the transforms of the end being edited, and Add transform.
    fn transforms_ui(&mut self, ui: &mut Ui) {
        ui.heading(if self.editing == START {
            "Start transforms"
        } else {
            "End transforms"
        });
        ui.label(
            RichText::new(
                "Click a transform to open its settings. The picture redraws as you drag.",
            )
            .color(crate::style::MUTED)
            .small(),
        );
        self.render_transform_ui(ui, self.editing);

        ui.separator();
        ui.heading("Add transform");
        ui.label(
            RichText::new("New transforms are added to both the start and the end.")
                .color(crate::style::MUTED)
                .small(),
        );
        ui.horizontal(|ui| {
            egui::ComboBox::from_id_salt("transform_to_add")
                .selected_text(self.selected_transform_to_add.get_name())
                .show_ui(ui, |ui| {
                    for t in Transform::iter() {
                        ui.selectable_value(&mut self.selected_transform_to_add, t, t.get_name());
                    }
                });
            if ui.button("Add").clicked() {
                for ifs in &mut self.animation_sequence.ifs_vec.iter_mut() {
                    ifs.add_transform(self.selected_transform_to_add);
                }
                self.movie.stop();
                self.render();
            }
        });
    }

    /// The Quality tab: image size, points and iterations.
    fn quality_ui(&mut self, ui: &mut Ui) {
        ui.heading("Quality");
        ui.label(
            RichText::new(
                "Points: how many starting points. Iterations: how many steps each point takes. More of either gives a smoother picture, but takes longer to draw.",
            )
            .color(crate::style::MUTED)
            .small(),
        );
        let sliders = [
            // barnsley stores `width` as image rows, so it sets the picture's height on screen.
            ui.add(egui::Slider::new(&mut self.height, 1..=4096).text("Width")),
            ui.add(egui::Slider::new(&mut self.width, 1..=4096).text("Height")),
            ui.add(egui::Slider::new(&mut self.num_points, 1..=5000).text("Points")),
            ui.add(egui::Slider::new(&mut self.num_iterations, 1..=5000).text("Iterations")),
        ];
        if sliders.iter().any(|s| s.changed()) {
            self.rerender = true;
        }
    }

    /// The Movie tab: movie settings, and Play and Save movie.
    fn movie_ui(&mut self, ui: &mut Ui) {
        ui.heading("Movie");
        ui.label(
            RichText::new("A movie morphs the start transforms into the end transforms. Switch between them with Start and End at the top.")
                .color(crate::style::MUTED)
                .small(),
        );

        if ui
            .button("Copy start to end")
            .on_hover_text("Make the end the same as the start, then switch to End and tweak it")
            .clicked()
        {
            self.animation_sequence.ifs_vec[END] = self.start_ifs().clone();
            self.editing = END;
            self.tab = Tab::Transforms;
            self.movie.stop();
            self.rerender = true;
        }

        ui.add(egui::Slider::new(&mut self.movie.num_frames, 2..=240).text("Frames"));
        ui.add(egui::Slider::new(&mut self.movie.fps, 1.0..=60.0).text("Frames per second"));
        ui.add(egui::Slider::new(&mut self.movie.size, 32..=1024).text("Movie size (px)"))
            .on_hover_text("Longest side of the movie. Smaller movies draw much faster.");
        ui.checkbox(&mut self.movie.boomerang, "Loop back to start");

        let now = ui.input(|i| i.time);
        if let Some((done, total)) = self.movie.progress() {
            ui.horizontal(|ui| {
                ui.add(
                    egui::ProgressBar::new(done as f32 / total as f32)
                        .text(format!("Drawing frame {} of {total}", done + 1))
                        .desired_width(220.0),
                );
                if ui.button("Cancel").clicked() {
                    self.movie.stop();
                }
            });
        } else {
            ui.horizontal(|ui| {
                if self.movie.is_playing() {
                    if ui.button(RichText::new("⏹ Stop").strong()).clicked() {
                        self.movie.stop();
                    }
                } else if ui.button(RichText::new("▶ Play").strong()).clicked() {
                    self.request_movie(AfterRender::Play, now);
                }
                if ui.button("Save movie").clicked() {
                    self.request_movie(AfterRender::Save, now);
                }
            });
        }
    }

    fn request_movie(&mut self, after: AfterRender, now: f64) {
        if !self.start_ifs().check_transforms_match(self.end_ifs()) {
            self.movie_message = Some(
                "The start and end need the same transforms. Press Copy start to end, then tweak the end."
                    .into(),
            );
            return;
        }
        self.movie_message = None;
        let inputs = self.movie_inputs();
        let (start, end) = (self.start_ifs().clone(), self.end_ifs().clone());
        self.movie.request(&start, &end, inputs, after, now);
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn open_parameters(&mut self, _ctx: &egui::Context) {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("json", &["json"])
            .pick_file()
        {
            match std::fs::read_to_string(path) {
                Ok(text) => self.load_parameters(&text),
                Err(err) => self.movie_message = Some(format!("Could not open that file: {err}")),
            }
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn save_image(&self) {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("png", &["png"])
            .save_file()
        {
            let _ = std::fs::write(path, self.still_png_bytes());
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn save_parameters(&self) {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("json", &["json"])
            .save_file()
        {
            let _ = std::fs::write(
                path,
                serde_json::to_string(&self.saved_parameters()).unwrap(),
            );
        }
    }

    #[cfg(target_arch = "wasm32")]
    fn open_parameters(&mut self, ctx: &egui::Context) {
        let sender = self.text_channel.0.clone();
        let task = rfd::AsyncFileDialog::new().pick_file();
        // Context is cheap to clone, and any clones refers to the same mutable data.
        let ctx = ctx.clone();
        execute(async move {
            let file = task.await;
            if let Some(file) = file {
                let text = file.read().await;
                let _ = sender.send(String::from_utf8_lossy(&text).to_string());
                ctx.request_repaint();
            }
        });
    }

    #[cfg(target_arch = "wasm32")]
    fn save_image(&self) {
        let bytes = self.still_png_bytes();
        let future = async move {
            let file = rfd::AsyncFileDialog::new()
                .add_filter("png", &["png"])
                .save_file()
                .await;
            file.unwrap().write(&bytes).await
        };
        async_std::task::block_on(future);
    }

    #[cfg(target_arch = "wasm32")]
    fn save_parameters(&self) {
        let bytes = serde_json::to_vec(&self.saved_parameters()).unwrap();
        let future = async move {
            let file = rfd::AsyncFileDialog::new()
                .add_filter("json", &["json"])
                .save_file()
                .await;
            file.unwrap().write(&bytes).await
        };
        async_std::task::block_on(future);
    }

    /// The rendered fractal, or the movie while it plays, scaled to fit the space it is given.
    fn fractal_ui(&mut self, ui: &mut Ui) {
        let now = ui.input(|i| i.time);
        let available = ui.available_size();

        if let Some(texture) = self.movie.current_texture(now) {
            let image_size = texture.resolution_vec2();
            let scale = (available.x / image_size.x).min(available.y / image_size.y);
            let texture = texture.clone();
            ui.centered_and_justified(|ui| {
                ui.add(egui::Image::new(&texture).fit_to_exact_size(image_size * scale));
            });
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_secs_f32(1.0 / self.movie.fps));
            return;
        }

        let bytes = self.still_png_bytes();

        // Scale the picture to fit the space next to the controls, keeping its shape.
        let image_size = Vec2::new(self.height as f32, self.width as f32);
        let scale = (available.x / image_size.x).min(available.y / image_size.y);
        ui.centered_and_justified(|ui| {
            ui.add(
                egui::Image::from_bytes("bytes://ifs.png", bytes)
                    .fit_to_exact_size(image_size * scale)
                    .show_loading_spinner(false),
            );
        });
    }

    /// Hands a finished GIF to the save dialog.
    fn save_finished_gif(&mut self) {
        let Some(bytes) = self.movie.gif_to_save.take() else {
            return;
        };

        #[cfg(not(target_arch = "wasm32"))]
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("gif", &["gif"])
            .set_file_name("barnsley.gif")
            .save_file()
        {
            if let Err(err) = std::fs::write(path, bytes) {
                self.movie_message = Some(format!("Could not save the movie: {err}"));
            }
        }

        #[cfg(target_arch = "wasm32")]
        execute(async move {
            if let Some(file) = rfd::AsyncFileDialog::new()
                .add_filter("gif", &["gif"])
                .set_file_name("barnsley.gif")
                .save_file()
                .await
            {
                let _ = file.write(&bytes).await;
            }
        });
    }
}

/// The About tab: what the app is, how to use it, and links.
fn about_ui(ui: &mut Ui) {
    ui.label(
        RichText::new("A fractal explorer for iterated function systems")
            .color(crate::style::MUTED),
    );
    ui.label("An iterated function system is a small set of simple transforms. Barnsley drops a point on the page, moves it with one transform after another, picked at random, and colors every spot it lands on. Repeat that many thousands of times and a fractal appears.");

    ui.heading("How to use it");
    ui.label("• Press Randomize at the top for a fresh set of transforms. Keep pressing until something catches your eye.");
    ui.label("• Open a transform in the Transforms tab to change its numbers, color and weight. The picture redraws as you drag.");
    ui.label("• Weight sets how often a transform is picked, so heavier transforms show up more.");
    ui.label(
        "• Add a new transform at the bottom of the Transforms tab, or delete one from inside it.",
    );
    ui.label("• More points and iterations, in the Quality tab, give a smoother picture but take longer to draw.");
    ui.label("• To make a movie, open the Movie tab and press Copy start to end, then tweak the End transforms. Play previews the morph and Save movie downloads a GIF.");
    ui.label("• Save image downloads a PNG. Save parameters downloads a JSON file, with both ends of the movie, that you can load again later with Open parameters.");

    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        ui.hyperlink_to("User guide", "https://jmbhughes.com/blog/barnsley/");
        ui.label("·");
        ui.hyperlink_to("Source code", "https://github.com/jmbhughes/barnsley_gui");
        ui.label("·");
        ui.hyperlink_to("Rust library", "https://github.com/jmbhughes/barnsley");
    });
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new("Made by").color(crate::style::MUTED));
        ui.hyperlink_to("Marcus Hughes", "https://jmbhughes.com/");
    });
}

use image::RgbImage;
use ndarray::Array3;

fn array_to_image(arr: Array3<u8>) -> RgbImage {
    assert!(arr.is_standard_layout());

    let (height, width, _) = arr.dim();
    let raw = arr.into_raw_vec();

    RgbImage::from_raw(width as u32, height as u32, raw)
        .expect("container should have the right size for the image dimensions")
}

impl eframe::App for MyApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        install_image_loaders(ui.ctx());

        if let Ok(text) = self.text_channel.1.try_recv() {
            self.load_parameters(&text);
        }

        // Draw the next movie frame, if one is being drawn, then save the GIF once it's ready.
        self.movie.tick(ui.ctx());
        self.save_finished_gif();

        let screen = ui.ctx().content_rect().size();
        let narrow = screen.x < NARROW_SCREEN_WIDTH;
        let renders_before = self.render_count;

        egui::Panel::top("top_bar")
            .frame(
                egui::Frame::side_top_panel(ui.style())
                    .inner_margin(egui::Margin::symmetric(10, 8)),
            )
            .show(ui, |ui| self.top_bar_ui(ui, narrow));

        if narrow {
            // Phones and other narrow screens: the fractal stays pinned under the top bar and
            // the open tab scrolls underneath it, so the picture stays in view while you edit.
            let fractal_height = screen.x.min(screen.y * 0.45);
            egui::Panel::top("fractal")
                .exact_size(fractal_height)
                .resizable(false)
                .frame(egui::Frame::new().fill(crate::style::CANVAS))
                .show(ui, |ui| self.fractal_ui(ui));
            egui::CentralPanel::default().show(ui, |ui| self.controls_ui(ui));
        } else {
            egui::Panel::left("controls")
                .exact_size(SIDE_PANEL_WIDTH.min(screen.x * 0.45))
                .show(ui, |ui| self.controls_ui(ui));
            egui::CentralPanel::default()
                .frame(egui::Frame::central_panel(ui.style()).fill(crate::style::CANVAS))
                .show(ui, |ui| self.fractal_ui(ui));
        }

        // The top bar or the controls can change the fractal after it was drawn this frame,
        // so show the change next frame.
        if self.render_count != renders_before {
            ui.ctx().forget_image("bytes://ifs.png"); // since uris are cached, we have to clear it
            ui.ctx().request_repaint();
        }
    }
}

#[cfg(target_arch = "wasm32")]
fn execute<F: Future<Output = ()> + 'static>(f: F) {
    wasm_bindgen_futures::spawn_local(f);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_parameters_round_trip_both_ends() {
        let mut app = MyApp::default();
        app.animation_sequence.ifs_vec[END].randomize();
        app.movie.num_frames = 42;
        let text = serde_json::to_string(&app.saved_parameters()).unwrap();

        let mut loaded = MyApp::default();
        loaded.load_parameters(&text);
        assert!(loaded.start_ifs().transforms == app.start_ifs().transforms);
        assert!(loaded.end_ifs().transforms == app.end_ifs().transforms);
        assert_eq!(loaded.movie.num_frames, 42);

        // The file is still a plain barnsley config.
        let config: Config = serde_json::from_str(&text).unwrap();
        assert_eq!(config.transforms.len(), 3);
    }

    #[test]
    fn plain_config_loads_with_end_copied_from_start() {
        let mut app = MyApp::default();
        app.animation_sequence.ifs_vec[START].randomize();
        let plain = serde_json::to_string(&app.saved_parameters().config).unwrap();

        let mut loaded = MyApp::default();
        loaded.load_parameters(&plain);
        assert!(loaded.end_ifs().transforms == app.start_ifs().transforms);
    }
}
