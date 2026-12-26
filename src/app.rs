use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui::text::{LayoutJob, TextFormat, TextWrapping};
use eframe::egui::{
    self, Align, Align2, Color32, ColorImage, CornerRadius, CursorIcon, FontId, Frame, Key, Layout,
    Margin, Rect, RichText, Sense, Stroke, StrokeKind, TextureHandle, TextureOptions, Ui,
    UiBuilder, Vec2, pos2, vec2,
};

use crate::layout::justify;
use crate::loader::{Kind, Loader, THUMB_MAX};

pub const ICON_PNG: &[u8] = include_bytes!("../assets/icon-256.png");
/// Logo of xpaint, shown on the "Edit in xpaint" button.
#[cfg(target_os = "linux")]
const XPAINT_ICON_PNG: &[u8] = include_bytes!("../assets/xpaint-icon.png");

// Toolbar icons: white line drawings (shared with xpaint), tinted when painted.
const ABOUT_ICON: egui::ImageSource = egui::include_image!("../assets/icons/about.svg");
const DELETE_ICON: egui::ImageSource = egui::include_image!("../assets/icons/delete.svg");
const SETTINGS_ICON: egui::ImageSource = egui::include_image!("../assets/icons/settings.svg");
#[cfg(any(target_os = "linux", windows))]
const INSTALL_ICON: egui::ImageSource = egui::include_image!("../assets/icons/install.svg");
const THEME_SYSTEM_ICON: egui::ImageSource =
    egui::include_image!("../assets/icons/theme-system.svg");
const THEME_DARK_ICON: egui::ImageSource = egui::include_image!("../assets/icons/theme-dark.svg");
const THEME_LIGHT_ICON: egui::ImageSource = egui::include_image!("../assets/icons/theme-light.svg");
#[cfg(any(target_os = "linux", windows))]
const UPDATE_ICON: egui::ImageSource = egui::include_image!("../assets/icons/update.svg");
const PREVIOUS_ICON: egui::ImageSource = egui::include_image!("../assets/icons/previous.svg");
const NEXT_ICON: egui::ImageSource = egui::include_image!("../assets/icons/next.svg");
const BACK_ICON: egui::ImageSource = egui::include_image!("../assets/icons/back.svg");
const PARENT_ICON: egui::ImageSource = egui::include_image!("../assets/icons/parent.svg");
const HOME_ICON: egui::ImageSource = egui::include_image!("../assets/icons/home.svg");
const FOLDER_ICON: egui::ImageSource = egui::include_image!("../assets/icons/folder.svg");
const WARNING_ICON: egui::ImageSource = egui::include_image!("../assets/icons/warning.svg");
const IMAGE_ICON: egui::ImageSource = egui::include_image!("../assets/icons/image.svg");

const IMAGE_EXTENSIONS: &[&str] = &[
    "jpg", "jpeg", "png", "gif", "bmp", "webp", "tif", "tiff", "ico", "tga", "qoi", "pnm", "pbm",
    "pgm", "ppm",
];
// Sizes at the Normal icon size; the icon size setting scales them (see `icon_scale`).
const TOOLBAR_HEIGHT: f32 = 42.0;
const FILMSTRIP_HEIGHT: f32 = 92.0;
const GRID_SPACING: f32 = 8.0;
/// Assumed aspect ratio while an image's real one is still being read.
const DEFAULT_ASPECT: f32 = 1.5;
const THUMB_RADIUS: u8 = 6;
const ICON_BUTTON: Vec2 = vec2(30.0, 26.0);
/// Storage key of the icon size setting (the same as xpaint's).
const ICON_SIZE_KEY: &str = "icon_size";
const COPY_DIRECTORY_KEY: &str = "copy_directory";
/// Touchpad scroll distance (points) that counts as one wheel notch.
const SCROLL_STEP_POINTS: f32 = 60.0;
/// How many images before/after the selected one are preloaded at full size.
const PRELOAD_RADIUS: usize = 1;
/// Zoom range of the image view (1.0 = 100%, one image pixel per screen pixel).
const MIN_ZOOM: f32 = 0.05;
const MAX_ZOOM: f32 = 16.0;
/// Zoom factor per mouse wheel notch and per - / + button click.
const ZOOM_STEP: f32 = 1.2;
/// Free space around the image when it is fitted to the view.
const VIEW_MARGIN: f32 = 12.0;

/// How large the toolbar icons are drawn, together with their buttons.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum IconSize {
    #[default]
    Normal,
    Large,
    Larger,
}

impl IconSize {
    const ALL: [IconSize; 3] = [IconSize::Normal, IconSize::Large, IconSize::Larger];

    fn name(self) -> &'static str {
        match self {
            IconSize::Normal => "Normal",
            IconSize::Large => "Large",
            IconSize::Larger => "Larger",
        }
    }

    fn scale(self) -> f32 {
        match self {
            IconSize::Normal => 1.0,
            IconSize::Large => 1.25,
            IconSize::Larger => 1.5,
        }
    }

    fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|size| size.name() == name)
    }
}

/// Zoom and position of the image in the image view.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct ZoomPan {
    /// `None` = fit to the view (follows window resizes), else the zoom
    /// (1.0 = 100%: one image pixel per physical screen pixel).
    zoom: Option<f32>,
    /// Offset of the image center from the view center, in points.
    pan: Vec2,
}

impl ZoomPan {
    /// The zoom in effect: the fit zoom while fitting.
    fn zoom(&self, fit: f32) -> f32 {
        self.zoom.unwrap_or(fit)
    }

    /// Changes the zoom to `zoom`, keeping the image point under `anchor`
    /// (offset from the view center, in points) where it is.
    fn zoom_to(&mut self, zoom: f32, fit: f32, anchor: Vec2) {
        let old = self.zoom(fit);
        let zoom = zoom.clamp(min_zoom(fit), MAX_ZOOM);
        self.pan = anchor - (anchor - self.pan) * (zoom / old);
        self.zoom = Some(zoom);
    }

    /// Keeps the image covering the view where it is larger than the view,
    /// and centered where it is smaller. `image` and `view` are in points.
    fn clamp_pan(&mut self, image: Vec2, view: Vec2) {
        let room = ((image - view) / 2.0).max(Vec2::ZERO);
        self.pan = self.pan.clamp(-room, room);
    }
}

/// Zoom that fits an image of `image` pixels into `view` points, at most 100%.
fn fit_zoom(image: Vec2, view: Vec2, pixels_per_point: f32) -> f32 {
    let view = (view - Vec2::splat(2.0 * VIEW_MARGIN)).max(Vec2::splat(1.0));
    (view.x * pixels_per_point / image.x)
        .min(view.y * pixels_per_point / image.y)
        .min(1.0)
}

/// Lowest zoom: 5%, or the fit zoom for very large images.
fn min_zoom(fit: f32) -> f32 {
    MIN_ZOOM.min(fit)
}

enum Tex {
    Loading,
    Ready(TextureHandle),
    Failed(String),
}

pub struct LeoView {
    loader: Loader,
    logo: TextureHandle,
    #[cfg(target_os = "linux")]
    xpaint_logo: TextureHandle,
    current_dir: PathBuf,
    subdirs: Vec<PathBuf>,
    /// Drive roots (Windows only, empty elsewhere).
    drives: Vec<PathBuf>,
    images: Vec<PathBuf>,
    /// `Some` = single image view, `None` = directory (thumbnail grid) view.
    selected: Option<usize>,
    thumb_size: f32,
    thumbs: HashMap<PathBuf, Tex>,
    fulls: HashMap<PathBuf, Tex>,
    dir_error: Option<String>,
    show_about: bool,
    /// Folder sidebar visible (toggled by the toolbar button).
    show_sidebar: bool,
    /// Show the Install button (running from a download, not the installed copy).
    offer_install: bool,
    /// Error window: title and message (failed Install or Update).
    error: Option<(&'static str, String)>,
    /// Running from the installed copy: the only one that offers updates.
    #[cfg(any(target_os = "linux", windows))]
    update_eligible: bool,
    #[cfg(any(target_os = "linux", windows))]
    update: crate::update::Settings,
    #[cfg(any(target_os = "linux", windows))]
    updating: bool,
    #[cfg(any(target_os = "linux", windows))]
    update_rx: Option<std::sync::mpsc::Receiver<crate::update::Msg>>,
    scroll_accum: f32,
    /// Zoom and pan of the image view, reset when another image is shown.
    view: ZoomPan,
    /// Size of the image view last frame, for the toolbar zoom controls.
    viewer_size: Option<Vec2>,
    /// Horizontal center of the image area last frame, to align the toolbar arrows.
    viewer_center_x: Option<f32>,
    /// Width the image view's toolbar items left of prev/next needed last
    /// frame (branding, Copy to…, zoom, Folder), so the arrows can make room.
    toolbar_left_width: f32,
    /// Aspect ratio (width / height) per image, 0.0 while unknown.
    aspects: Vec<f32>,
    icon_size: IconSize,
    /// Result of the last copy, shown next to "Copy to…".
    copied_to: Option<CopyOutcome>,
    copy_directory: Option<PathBuf>,
    startup_focus: Option<StartupFocus>,
    /// Dev aid: `LEOVIEW_SCREENSHOT=out.png` saves the app's own frame and quits.
    screenshot_to: Option<PathBuf>,
}

impl LeoView {
    pub fn new(cc: &eframe::CreationContext<'_>, start: Option<PathBuf>) -> Self {
        setup_style(&cc.egui_ctx);
        egui_extras::install_image_loaders(&cc.egui_ctx);

        let logo = load_logo(&cc.egui_ctx, "logo", ICON_PNG);
        #[cfg(target_os = "linux")]
        let xpaint_logo = load_logo(&cc.egui_ctx, "xpaint-logo", XPAINT_ICON_PNG);

        #[cfg(any(target_os = "linux", windows))]
        let update_eligible = crate::update::eligible();
        // A downloaded copy neither reads nor changes the update settings.
        #[cfg(any(target_os = "linux", windows))]
        let update = if update_eligible {
            crate::update::Settings::load()
        } else {
            Default::default()
        };

        let mut app = Self {
            loader: Loader::new(&cc.egui_ctx),
            logo,
            #[cfg(target_os = "linux")]
            xpaint_logo,
            current_dir: PathBuf::new(),
            subdirs: Vec::new(),
            drives: list_drives(),
            images: Vec::new(),
            selected: None,
            thumb_size: 160.0,
            thumbs: HashMap::new(),
            fulls: HashMap::new(),
            dir_error: None,
            show_about: false,
            show_sidebar: true,
            #[cfg(any(target_os = "linux", windows))]
            offer_install: crate::install::available(),
            #[cfg(not(any(target_os = "linux", windows)))]
            offer_install: false,
            error: None,
            // Checked at start, at most once per day.
            #[cfg(any(target_os = "linux", windows))]
            update_rx: (update_eligible
                && update.check
                && crate::update::due(update.last_check, crate::update::now()))
            .then(|| crate::update::check(&cc.egui_ctx)),
            #[cfg(any(target_os = "linux", windows))]
            update_eligible,
            #[cfg(any(target_os = "linux", windows))]
            update,
            #[cfg(any(target_os = "linux", windows))]
            updating: false,
            scroll_accum: 0.0,
            view: ZoomPan::default(),
            viewer_size: None,
            viewer_center_x: None,
            toolbar_left_width: 0.0,
            aspects: Vec::new(),
            copied_to: None,
            copy_directory: cc
                .storage
                .and_then(|storage| eframe::get_value(storage, COPY_DIRECTORY_KEY)),
            startup_focus: None,
            icon_size: cc
                .storage
                .and_then(|s| s.get_string(ICON_SIZE_KEY))
                .and_then(|name| IconSize::from_name(&name))
                .unwrap_or_default(),
            screenshot_to: std::env::var_os("LEOVIEW_SCREENSHOT").map(PathBuf::from),
        };

        let start = start
            // `dunce` avoids Windows `\\?\` verbatim paths, which would show up in the UI.
            .and_then(|p| dunce::canonicalize(p).ok())
            .unwrap_or_else(default_dir);
        if start.is_file() {
            let dir = start
                .parent()
                .map(Path::to_path_buf)
                .unwrap_or_else(default_dir);
            app.open_dir(dir);
            let idx = app.images.iter().position(|p| *p == start);
            app.select(idx);
        } else {
            app.open_dir(start);
        }
        app
    }

    fn open_dir(&mut self, dir: PathBuf) {
        self.subdirs.clear();
        self.images.clear();
        self.thumbs.clear();
        self.fulls.clear();
        self.selected = None;
        self.dir_error = None;
        self.loader.new_generation(Kind::Thumb);
        self.loader.new_generation(Kind::Full);

        match std::fs::read_dir(&dir) {
            Ok(entries) => {
                for entry in entries.flatten() {
                    if is_hidden(&entry) {
                        continue;
                    }
                    let path = entry.path();
                    if path.is_dir() {
                        self.subdirs.push(path);
                    } else if is_image(&path) {
                        self.images.push(path);
                    }
                }
                self.subdirs.sort_by_key(|p| sort_key(p));
                self.images.sort_by_key(|p| sort_key(p));
            }
            Err(e) => self.dir_error = Some(format!("Cannot read {}\n{e}", dir.display())),
        }
        self.aspects = vec![0.0; self.images.len()];
        self.loader.scan_aspects(self.images.clone());
        self.current_dir = dir;
    }

    fn select(&mut self, idx: Option<usize>) {
        self.copied_to = None;
        self.selected = idx.filter(|&i| i < self.images.len());
        self.scroll_accum = 0.0;
        self.view = ZoomPan::default();
        let Some(idx) = self.selected else {
            self.fulls.clear();
            return;
        };

        // Drop stale requests and images that are no longer near the selection.
        self.loader.new_generation(Kind::Full);
        let lo = idx.saturating_sub(PRELOAD_RADIUS);
        let hi = (idx + PRELOAD_RADIUS).min(self.images.len() - 1);
        let wanted = &self.images[lo..=hi];
        self.fulls
            .retain(|path, tex| !matches!(tex, Tex::Loading) && wanted.contains(path));

        // Selected image first, then its neighbours outward.
        let mut order = vec![idx];
        for d in 1..=PRELOAD_RADIUS {
            order.extend(idx.checked_add(d).filter(|&i| i <= hi));
            order.extend(idx.checked_sub(d).filter(|&i| i >= lo));
        }
        for i in order {
            let path = self.images[i].clone();
            if !self.fulls.contains_key(&path) {
                self.fulls.insert(path.clone(), Tex::Loading);
                self.loader.request(Kind::Full, path);
            }
        }
    }

    /// Move to the OS trash; keep the selection intact if that fails.
    fn delete_selected(&mut self) {
        let Some(index) = self.selected else { return };
        let path = self.images[index].clone();
        if let Err(error) = trash::delete(&path) {
            self.error = Some((
                "Can't move image to recycle bin",
                format!("{}\n{error}", path.display()),
            ));
            return;
        }
        self.images.remove(index);
        self.aspects.remove(index);
        self.thumbs.remove(&path);
        self.fulls.remove(&path);
        // Aspect results use indices, so invalidate results from before the removal.
        self.loader.scan_aspects(self.images.clone());
        self.select(if self.images.is_empty() {
            None
        } else {
            Some(index.min(self.images.len() - 1))
        });
    }

    /// Moves the selection by `delta` images, clamped to the list.
    fn step(&mut self, delta: isize) {
        if let Some(i) = self.selected {
            let last = self.images.len().saturating_sub(1);
            let next = i.saturating_add_signed(delta).min(last);
            if next != i {
                self.select(Some(next));
            }
        }
    }

    /// Returns the thumbnail texture for an image, requesting it if needed.
    fn thumb(&mut self, idx: usize) -> Option<&Tex> {
        let path = self.images.get(idx)?;
        if !self.thumbs.contains_key(path) {
            self.thumbs.insert(path.clone(), Tex::Loading);
            self.loader.request(Kind::Thumb, path.clone());
        }
        self.thumbs.get(path)
    }

    fn poll_loader(&mut self, ctx: &egui::Context) {
        while let Some(result) = self.loader.try_recv_aspect() {
            if result.generation == self.loader.aspect_generation()
                && let Some(slot) = self.aspects.get_mut(result.index)
            {
                *slot = result.aspect.unwrap_or(1.0);
            }
        }
        while let Some(loaded) = self.loader.try_recv() {
            if loaded.generation != self.loader.generation(loaded.kind) {
                continue;
            }
            let (map, options) = match loaded.kind {
                Kind::Thumb => (&mut self.thumbs, TextureOptions::LINEAR),
                Kind::Full => (
                    &mut self.fulls,
                    TextureOptions {
                        mipmap_mode: Some(egui::TextureFilter::Linear),
                        ..TextureOptions::LINEAR
                    },
                ),
            };
            // Ignore results for entries that were evicted in the meantime.
            let Some(slot) = map.get_mut(&loaded.path) else {
                continue;
            };
            *slot = match loaded.image {
                Ok(image) => {
                    let name = loaded.path.to_string_lossy();
                    Tex::Ready(ctx.load_texture(name, image, options))
                }
                Err(e) => Tex::Failed(e),
            };
        }
    }

    fn handle_keys(&mut self, ctx: &egui::Context) {
        // Toolbar buttons can retain focus when an image opens. In the viewer,
        // Left/Right belong to image navigation unless a dialog or menu is open.
        if self.selected.is_some()
            && !self.show_about
            && self.error.is_none()
            && !egui::Popup::is_any_open(ctx)
            && let Some(delta) = image_arrow_step(ctx)
        {
            self.step(delta);
            return;
        }
        // Other shortcuts still respect focused controls (e.g. the grid slider).
        if ctx.memory(|m| m.focused().is_some()) {
            return;
        }
        if !self.show_about
            && self.error.is_none()
            && ctx.input(|i| {
                i.events.iter().any(|event| {
                    matches!(
                        event,
                        egui::Event::Key {
                            key: Key::Delete,
                            pressed: true,
                            repeat: false,
                            ..
                        }
                    )
                })
            })
        {
            self.delete_selected();
            return;
        }
        let pressed = |key| ctx.input(|i| i.key_pressed(key));
        match self.selected {
            Some(_) => {
                if pressed(Key::ArrowRight) || pressed(Key::Space) {
                    self.step(1);
                } else if pressed(Key::ArrowLeft) {
                    self.step(-1);
                } else if pressed(Key::Home) {
                    self.select(Some(0));
                } else if pressed(Key::End) {
                    self.select(Some(self.images.len() - 1));
                } else if pressed(Key::Escape) || pressed(Key::Backspace) {
                    self.select(None);
                } else if let Some(index) = self.selected
                    && ctx.input(|i| i.key_pressed(Key::C) && i.modifiers.is_none())
                {
                    self.copy_selected_to_last_folder(index);
                }
            }
            None => {
                if pressed(Key::Backspace)
                    && let Some(parent) = self.current_dir.parent()
                {
                    self.open_dir(parent.to_path_buf());
                }
            }
        }
    }

    /// "Copy to…": pick a folder (starting at the last one), remember it, copy.
    fn copy_selected_with_dialog(&mut self, index: usize) {
        if let Some(folder) = rfd::FileDialog::new()
            .set_title("Choose a folder to copy the image to")
            .set_directory(copy_start_directory(
                self.copy_directory.as_deref(),
                &self.current_dir,
            ))
            .pick_folder()
        {
            self.copy_directory = Some(folder.clone());
            self.copy_selected_to(index, &folder);
        }
    }

    /// Shortcut C: copy to the folder last chosen in "Copy to…". Without one
    /// (or if it no longer exists) this asks for a folder like the button.
    fn copy_selected_to_last_folder(&mut self, index: usize) {
        match self.copy_directory.clone().filter(|path| path.is_dir()) {
            Some(folder) => self.copy_selected_to(index, &folder),
            None => self.copy_selected_with_dialog(index),
        }
    }

    fn copy_selected_to(&mut self, index: usize, folder: &Path) {
        self.copied_to = None;
        match copy_image_to(&self.images[index], folder) {
            Ok(outcome) => self.copied_to = Some(outcome),
            Err(error) => self.error = Some(("Can't copy image", error.to_string())),
        }
    }

    /// Steps through images with the mouse wheel while the pointer is over `rect`.
    fn scroll_to_step(&mut self, ui: &Ui, rect: Rect) {
        if !ui.rect_contains_pointer(rect) {
            return;
        }
        let notches = wheel_notches(ui);
        if notches == 0.0 {
            return;
        }
        // Reversing direction drops the leftover from the other way.
        if notches.signum() != self.scroll_accum.signum() {
            self.scroll_accum = 0.0;
        }
        self.scroll_accum += notches;
        // Positive = content moves down = wheel up = previous image.
        let steps = self.scroll_accum.trunc();
        if steps != 0.0 {
            let leftover = self.scroll_accum - steps;
            // Each notch is one image, also for fast spins; the leftover
            // fraction (high-resolution wheels, touchpads) carries over.
            // Set after stepping: selecting an image resets the accumulator.
            self.step(-(steps as isize));
            self.scroll_accum = leftover;
        }
    }

    fn take_screenshot_when_ready(&mut self, ctx: &egui::Context) {
        let Some(path) = &self.screenshot_to else {
            return;
        };
        let loading = self.thumbs.values().chain(self.fulls.values());
        let busy = loading.into_iter().any(|t| matches!(t, Tex::Loading));
        if (busy && ctx.input(|i| i.time) < 5.0) || ctx.input(|i| i.time) < 1.0 {
            ctx.request_repaint();
            return;
        }
        let path = path.clone();
        self.screenshot_to = None;
        let callback = egui::ScreenshotCallback::new(move |image: Arc<ColorImage>| {
            let bytes: Vec<u8> = image.pixels.iter().flat_map(|c| c.to_array()).collect();
            let [w, h] = image.size;
            if let Err(e) =
                image::save_buffer(&path, &bytes, w as u32, h as u32, image::ColorType::Rgba8)
            {
                eprintln!("screenshot failed: {e}");
            }
            std::process::exit(0);
        });
        ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(callback));
        ctx.request_repaint();
    }

    // ---- UI sections ----

    fn toolbar(&mut self, ui: &mut Ui) {
        let rect = ui.max_rect();
        let row = |min_x: f32, max_x: f32| {
            Rect::from_min_max(
                pos2(min_x, rect.top()),
                pos2(max_x.max(min_x), rect.bottom()),
            )
        };

        // Image view: prev/next centered over the image, "back to folder" left of them.
        let mut left_end = rect.right();
        let mut right_start = rect.left();
        let mut folder_width = 0.0;
        if let Some(i) = self.selected {
            let counter = format!("{} / {}", i + 1, self.images.len());
            let counter_width = 64.0_f32.max(
                ui.painter()
                    .layout_no_wrap(counter.clone(), FontId::proportional(14.0), Color32::WHITE)
                    .size()
                    .x
                    + 8.0,
            );
            let gap = ui.spacing().item_spacing.x;
            let button = ICON_BUTTON * icon_scale(ui);
            let group_width = 2.0 * button.x + counter_width + 2.0 * gap;
            // Centered over the image, unless the items on the left need the room.
            let center_x = self
                .viewer_center_x
                .unwrap_or(rect.center().x)
                .max(rect.left() + self.toolbar_left_width + 2.0 * gap + group_width / 2.0);
            let group = Rect::from_center_size(
                pos2(center_x, rect.center().y),
                vec2(group_width, button.y),
            );

            let prev = Rect::from_min_size(group.min, button);
            let next = Rect::from_min_size(pos2(group.right() - button.x, group.top()), button);
            let counter_rect = Rect::from_min_max(
                pos2(prev.right() + gap, group.top()),
                pos2(next.left() - gap, group.bottom()),
            );
            if put_icon_button(ui, prev, PREVIOUS_ICON, i > 0, "Previous (←)").clicked() {
                self.step(-1);
            }
            ui.put(
                counter_rect,
                egui::Label::new(RichText::new(counter).weak()),
            );
            if put_icon_button(ui, next, NEXT_ICON, i + 1 < self.images.len(), "Next (→)").clicked()
            {
                self.step(1);
            }

            let folder_area = row(rect.left(), group.left() - 2.0 * gap);
            ui.scope_builder(
                UiBuilder::new()
                    .max_rect(folder_area)
                    .layout(Layout::right_to_left(Align::Center)),
                |ui| {
                    if icon_text_button(ui, BACK_ICON, "Folder", false)
                        .on_hover_text("Back to folder (Esc)")
                        .clicked()
                    {
                        self.select(None);
                    }
                    left_end = ui.min_rect().left() - 2.0 * gap;
                },
            );
            folder_width = group.left() - 2.0 * gap - left_end;
            right_start = group.right() + 2.0 * gap;
        }

        // Left: branding, plus the size slider in the overview.
        let left_items = ui.scope_builder(
            UiBuilder::new()
                .max_rect(row(rect.left(), left_end))
                .layout(Layout::left_to_right(Align::Center)),
            |ui| {
                ui.add(
                    egui::Image::from_texture(&self.logo)
                        .fit_to_exact_size(Vec2::splat(24.0 * icon_scale(ui)))
                        .corner_radius(5.0 * icon_scale(ui)),
                );
                ui.label(RichText::new("LeoView").strong().size(15.0));
                ui.separator();
                self.sidebar_toggle(ui);
                if let Some(index) = self.selected {
                    if ui
                        .button("Copy to…")
                        .on_hover_text(
                            "Copy this image to a folder\n\
                             C: copy again to the last folder",
                        )
                        .clicked()
                    {
                        self.copy_selected_with_dialog(index);
                    }
                    self.zoom_controls(ui, index);
                    match &self.copied_to {
                        Some(CopyOutcome::Copied(destination)) => {
                            ui.label("Copied")
                                .on_hover_text(destination.display().to_string());
                        }
                        Some(CopyOutcome::AlreadyThere(destination)) => {
                            ui.label("Not copied (already there)")
                                .on_hover_text(format!(
                                    "{}\nhas the same content",
                                    destination.display()
                                ));
                        }
                        None => {}
                    }
                }
                if self.selected.is_none() {
                    ui.add_space(4.0);
                    ui.separator();
                    ui.label(RichText::new("Preview size").weak());
                    ui.add(
                        egui::Slider::new(&mut self.thumb_size, 64.0..=THUMB_MAX as f32)
                            .suffix(" px")
                            .integer(),
                    );
                }
                ui.min_rect().right()
            },
        );
        if self.selected.is_some() {
            let gap = ui.spacing().item_spacing.x;
            self.toolbar_left_width = left_items.inner - rect.left() + 2.0 * gap + folder_width;
        }

        // Right: info, theme, About.
        ui.scope_builder(
            UiBuilder::new()
                .max_rect(row(right_start, rect.right()))
                .layout(Layout::right_to_left(Align::Center)),
            |ui| {
                if svg_button(ui, ABOUT_ICON, "About LeoView").clicked() {
                    self.show_about = true;
                }
                let settings = svg_button(ui, SETTINGS_ICON, "Settings");
                egui::Popup::menu(&settings)
                    .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                    .show(|ui| self.settings_menu(ui));
                #[cfg(any(target_os = "linux", windows))]
                if self.offer_install {
                    let tooltip = if crate::install::has_installed_copy() {
                        "Replace the installed copy with this version"
                    } else {
                        "Install in your user folder and application menu, \
                         so you can delete this download"
                    };
                    if icon_text_button(ui, INSTALL_ICON, "Install", false)
                        .on_hover_text(tooltip)
                        .clicked()
                    {
                        self.install(ui.ctx());
                    }
                }
                #[cfg(any(target_os = "linux", windows))]
                if self.updating {
                    ui.label(RichText::new("Updating…").weak());
                    ui.spinner();
                } else if let Some(version) = self.update.offered().cloned()
                    && ui
                        .add(icon_text_button_widget(
                            ui,
                            UPDATE_ICON,
                            format!("Update to {version}"),
                            true,
                        ))
                        .on_hover_text("Download it from GitHub, install it and restart")
                        .clicked()
                {
                    self.start_update(ui.ctx(), version);
                }
                ui.separator();
                #[cfg(target_os = "linux")]
                if let Some(i) = self.selected
                    && let Some(binary) = crate::xpaint::installed()
                {
                    let scale = icon_scale(ui);
                    let logo = egui::Image::from_texture(&self.xpaint_logo)
                        .fit_to_exact_size(Vec2::splat(20.0 * scale))
                        .corner_radius(4.0 * scale);
                    if ui
                        .add(egui::Button::image(logo).min_size(ICON_BUTTON * scale))
                        .on_hover_text("Edit in xpaint")
                        .clicked()
                        && let Err(e) = crate::xpaint::open(&binary, &self.images[i])
                    {
                        self.error = Some(("Can't open xpaint", e));
                    }
                    ui.separator();
                }
                if self.selected.is_some()
                    && svg_button(ui, DELETE_ICON, "Move to recycle bin (Del)").clicked()
                {
                    self.delete_selected();
                }
                theme_buttons(ui);
                ui.separator();

                let weak = ui.visuals().weak_text_color();
                let strong = ui.visuals().strong_text_color();
                let font = FontId::proportional(14.0);
                let mut job = LayoutJob::default();
                match self.selected {
                    Some(i) => {
                        if let Some(Tex::Ready(tex)) = self.fulls.get(&self.images[i]) {
                            let [w, h] = tex.size();
                            job.append(
                                &format!("{w} × {h}"),
                                0.0,
                                TextFormat::simple(font.clone(), weak),
                            );
                        }
                        job.append(
                            &file_name(&self.images[i]),
                            if job.is_empty() { 0.0 } else { 12.0 },
                            TextFormat::simple(font, strong),
                        );
                    }
                    None => job.append(
                        &count_label(self.images.len(), "image"),
                        0.0,
                        TextFormat::simple(font, weak),
                    ),
                }
                ui.add(egui::Label::new(job).truncate());
            },
        );
    }

    /// Button that shows/hides the folder sidebar, drawn as a window with a
    /// left panel (filled while the sidebar is shown).
    fn sidebar_toggle(&mut self, ui: &mut Ui) {
        let response = ui
            .add(
                egui::Button::new("")
                    .min_size(ICON_BUTTON * icon_scale(ui))
                    .selected(self.show_sidebar),
            )
            .on_hover_text(if self.show_sidebar {
                "Hide folders"
            } else {
                "Show folders"
            });
        if response.clicked() {
            self.show_sidebar = !self.show_sidebar;
        }
        let color = if self.show_sidebar {
            ui.visuals().selection.stroke.color
        } else {
            ui.style().interact(&response).fg_stroke.color
        };
        let scale = icon_scale(ui);
        let stroke = Stroke::new(1.3 * scale, color);
        let frame = Rect::from_center_size(response.rect.center(), vec2(16.0, 13.0) * scale);
        let painter = ui.painter();
        painter.rect_stroke(frame, 2.0 * scale, stroke, StrokeKind::Inside);
        let strip = Rect::from_min_max(frame.min, pos2(frame.left() + 6.0 * scale, frame.bottom()));
        if self.show_sidebar {
            painter.rect_filled(
                strip,
                CornerRadius {
                    nw: (2.0 * scale) as u8,
                    sw: (2.0 * scale) as u8,
                    ne: 0,
                    se: 0,
                },
                color,
            );
        } else {
            painter.vline(strip.right(), frame.y_range(), stroke);
        }
    }

    fn file_browser(&mut self, ui: &mut Ui) {
        let mut target = None;

        ui.horizontal(|ui| {
            ui.label(RichText::new("FOLDERS").small().strong().weak());
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let parent = self.current_dir.parent();
                if icon_button(
                    ui,
                    PARENT_ICON,
                    parent.is_some(),
                    "Parent folder (Backspace)",
                )
                .clicked()
                {
                    target = parent.map(Path::to_path_buf);
                }
                if icon_button(ui, HOME_ICON, true, "Home").clicked() {
                    target = Some(default_dir());
                    self.drives = list_drives();
                }
            });
        });
        if !self.drives.is_empty() {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                for drive in &self.drives {
                    let label = drive.display().to_string();
                    let current = self.current_dir.starts_with(drive);
                    if ui
                        .selectable_label(current, label.trim_end_matches('\\'))
                        .on_hover_text(format!("Open drive {label}"))
                        .clicked()
                    {
                        target = Some(drive.clone());
                    }
                }
            });
        }
        ui.add_space(2.0);
        ui.label(RichText::new(file_name(&self.current_dir)).strong())
            .on_hover_text(self.current_dir.display().to_string());
        ui.add(
            egui::Label::new(
                RichText::new(self.current_dir.display().to_string())
                    .small()
                    .weak(),
            )
            .wrap(),
        );
        ui.add_space(4.0);
        ui.separator();
        ui.add_space(2.0);

        egui::ScrollArea::vertical()
            .auto_shrink(false)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                let row = vec2(ui.available_width(), 26.0);
                let folder = egui::Image::new(FOLDER_ICON)
                    .tint(ui.visuals().text_color())
                    .fit_to_exact_size(Vec2::splat(16.0));
                for dir in &self.subdirs {
                    let button = egui::Button::image_and_text(folder.clone(), file_name(dir))
                        .frame_when_inactive(false)
                        .truncate()
                        .min_size(row);
                    if ui
                        .add(button)
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .clicked()
                    {
                        target = Some(dir.clone());
                    }
                }
                if self.subdirs.is_empty() {
                    ui.add_space(4.0);
                    ui.weak("No subfolders");
                }
            });

        if let Some(dir) = target {
            self.open_dir(dir);
        }
    }

    fn grid_view(&mut self, ui: &mut Ui) {
        if let Some(err) = &self.dir_error {
            let color = ui.visuals().error_fg_color;
            empty_state(ui, WARNING_ICON, err, color);
            return;
        }
        if self.images.is_empty() {
            let color = ui.visuals().weak_text_color();
            empty_state(ui, IMAGE_ICON, "No images in this folder", color);
            return;
        }

        let target_height = self.thumb_size.round();
        // Unknown aspect ratios (header not read yet) get a typical photo shape.
        let aspects: Vec<f32> = self
            .aspects
            .iter()
            .map(|&a| if a > 0.0 { a } else { DEFAULT_ASPECT })
            .collect();

        let mut clicked = None;
        let keys_free =
            !self.show_about && self.error.is_none() && !egui::Popup::is_any_open(ui.ctx());
        egui::ScrollArea::vertical()
            .auto_shrink(false)
            .show_viewport(ui, |ui, viewport| {
                if keys_free && let Some(pages) = page_key_step(ui.ctx()) {
                    // One screen per press, keeping a row's worth of overlap.
                    let page = (viewport.height() - target_height).max(viewport.height() * 0.5);
                    ui.scroll_with_delta(vec2(0.0, -pages * page));
                }
                let width = ui.available_width();
                let (rows, total_height) = justify(&aspects, width, target_height, GRID_SPACING);
                ui.set_min_size(vec2(width, total_height));
                let origin = ui.max_rect().min;

                let visible = rows
                    .iter()
                    .filter(|r| r.y + r.height >= viewport.min.y && r.y <= viewport.max.y);
                for row in visible {
                    let mut x = 0.0;
                    for (idx, aspect) in aspects.iter().enumerate().take(row.end).skip(row.start) {
                        let w = aspect * row.height;
                        let rect =
                            Rect::from_min_size(origin + vec2(x, row.y), vec2(w, row.height));
                        x += w + GRID_SPACING;
                        if self.grid_item(ui, idx, rect).clicked() {
                            clicked = Some(idx);
                        }
                    }
                }
            });

        if clicked.is_some() {
            self.select(clicked);
        }
    }

    fn grid_item(&mut self, ui: &Ui, idx: usize, rect: Rect) -> egui::Response {
        let response = ui
            .interact(rect, ui.scope_id().with(("grid", idx)), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        self.paint_thumb(ui, idx, rect);
        if !response.hovered() {
            return response;
        }

        // Highlight and show the file name in a bar along the bottom edge.
        let painter = ui.painter();
        let radius = CornerRadius::same(THUMB_RADIUS);
        let bar_height = 24.0_f32.min(rect.height());
        let bar = Rect::from_min_max(pos2(rect.left(), rect.bottom() - bar_height), rect.max);
        painter.rect_filled(
            bar,
            CornerRadius {
                nw: 0,
                ne: 0,
                ..radius
            },
            Color32::from_black_alpha(170),
        );
        let mut job = LayoutJob::single_section(
            file_name(&self.images[idx]),
            TextFormat::simple(FontId::proportional(12.0), Color32::WHITE),
        );
        job.wrap = TextWrapping::truncate_at_width(rect.width() - 16.0);
        let galley = painter.layout_job(job);
        let text_pos = pos2(rect.left() + 8.0, bar.center().y - galley.size().y / 2.0);
        painter.galley(text_pos, galley, Color32::WHITE);
        painter.rect_stroke(
            rect,
            radius,
            Stroke::new(2.0, ui.visuals().selection.stroke.color),
            StrokeKind::Inside,
        );
        response
    }

    /// Paints the thumbnail of image `idx` fitted and centered into `rect`.
    fn paint_thumb(&mut self, ui: &Ui, idx: usize, rect: Rect) {
        let placeholder = ui.visuals().faint_bg_color;
        let warn = ui.visuals().warn_fg_color;
        let painter = ui.painter();
        match self.thumb(idx) {
            Some(Tex::Ready(tex)) => {
                egui::Image::from_texture(tex)
                    .corner_radius(THUMB_RADIUS)
                    .paint_at(ui, fit(tex.size_vec2(), rect, f32::INFINITY));
            }
            Some(Tex::Failed(_)) => {
                painter.rect_filled(rect, CornerRadius::same(THUMB_RADIUS), placeholder);
                let size = (rect.height() * 0.25).clamp(14.0, 32.0);
                paint_icon(ui, rect, WARNING_ICON, size, warn);
            }
            _ => {
                painter.rect_filled(rect, CornerRadius::same(THUMB_RADIUS), placeholder);
            }
        }
    }

    fn image_view(&mut self, ui: &mut Ui, idx: usize) {
        let rect = ui.available_rect_before_wrap();
        self.viewer_size = Some(rect.size());
        let response = ui.allocate_rect(rect, Sense::click_and_drag());
        if response.double_clicked() {
            self.select(None);
            return;
        }

        let area = rect.shrink(VIEW_MARGIN);
        let path = &self.images[idx];
        match self.fulls.get(path) {
            Some(Tex::Ready(tex)) => {
                let tex = tex.clone();
                self.zoom_and_pan(ui, &response, tex.size_vec2());
                let ppp = ui.ctx().pixels_per_point();
                let fit = fit_zoom(tex.size_vec2(), rect.size(), ppp);
                let size = tex.size_vec2() * self.view.zoom(fit) / ppp;
                let image = Rect::from_center_size(rect.center() + self.view.pan, size);
                egui::Image::from_texture(&tex).paint_at(ui, image);
            }
            Some(Tex::Failed(e)) => {
                let msg = format!("Could not load {}\n{e}", file_name(path));
                ui.painter().text(
                    rect.center(),
                    Align2::CENTER_CENTER,
                    msg,
                    FontId::proportional(14.0),
                    ui.visuals().error_fg_color,
                );
            }
            _ => {
                // Show the (blurry) thumbnail as placeholder while the full image loads.
                if let Some(Tex::Ready(tex)) = self.thumbs.get(path) {
                    egui::Image::from_texture(tex)
                        .paint_at(ui, fit(tex.size_vec2(), area, f32::INFINITY));
                }
                egui::Spinner::new()
                    .size(32.0)
                    .paint_at(ui, Rect::from_center_size(rect.center(), Vec2::splat(32.0)));
            }
        }
    }

    /// Mouse wheel / pinch zooms at the pointer, dragging moves the image.
    fn zoom_and_pan(&mut self, ui: &Ui, response: &egui::Response, image: Vec2) {
        let rect = response.rect;
        let ppp = ui.ctx().pixels_per_point();
        let fit = fit_zoom(image, rect.size(), ppp);

        if let Some(pointer) = response.hover_pos() {
            let pinch: f32 = ui.input(|i| {
                i.events
                    .iter()
                    .map(|e| match e {
                        egui::Event::Zoom(factor) => *factor,
                        _ => 1.0,
                    })
                    .product()
            });
            let factor = ZOOM_STEP.powf(wheel_notches(ui)) * pinch;
            if factor != 1.0 {
                let zoom = self.view.zoom(fit) * factor;
                self.view.zoom_to(zoom, fit, pointer - rect.center());
            }
        }
        if response.dragged() {
            self.view.pan += response.drag_delta();
        }
        let size = image * self.view.zoom(fit) / ppp;
        self.view.clamp_pan(size, rect.size());

        // Grab cursor when there is something to move.
        if size.x > rect.width() + 0.5 || size.y > rect.height() + 0.5 {
            if response.dragged() {
                ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
            } else if response.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::Grab);
            }
        }
    }

    /// Toolbar zoom controls of the image view: - slider + Fit 100%.
    fn zoom_controls(&mut self, ui: &mut Ui, index: usize) {
        let Some(Tex::Ready(tex)) = self.fulls.get(&self.images[index]) else {
            return;
        };
        let image = tex.size_vec2();
        let Some(view) = self.viewer_size else {
            return;
        };
        let fit = fit_zoom(image, view, ui.ctx().pixels_per_point());
        let zoom = self.view.zoom(fit);
        let min = min_zoom(fit);

        ui.separator();
        if ui
            .add_enabled(zoom > min * 1.001, egui::Button::new("−"))
            .on_hover_text("Zoom out (mouse wheel down)")
            .clicked()
        {
            self.view.zoom_to(zoom / ZOOM_STEP, fit, Vec2::ZERO);
        }
        let mut percent = zoom * 100.0;
        let slider = ui
            .scope(|ui| {
                ui.spacing_mut().slider_width = 100.0;
                ui.add(
                    egui::Slider::new(&mut percent, min * 100.0..=MAX_ZOOM * 100.0)
                        .logarithmic(true)
                        .suffix("%")
                        // Rounds only the shown number: rounding the value
                        // would leave "Fit" on the first frame.
                        .custom_formatter(|value, _| format!("{value:.0}")),
                )
            })
            .inner
            .on_hover_text("Zoom");
        if slider.changed() {
            self.view.zoom_to(percent / 100.0, fit, Vec2::ZERO);
        }
        if ui
            .add_enabled(zoom < MAX_ZOOM * 0.999, egui::Button::new("+"))
            .on_hover_text("Zoom in (mouse wheel up)")
            .clicked()
        {
            self.view.zoom_to(zoom * ZOOM_STEP, fit, Vec2::ZERO);
        }
        if ui
            .add(egui::Button::new("Fit").selected(self.view.zoom.is_none()))
            .on_hover_text("Fit to window")
            .clicked()
        {
            self.view = ZoomPan::default();
        }
        if ui
            .add(egui::Button::new("100%").selected((zoom - 1.0).abs() < 1e-4))
            .on_hover_text("Actual size: one image pixel per screen pixel")
            .clicked()
        {
            self.view.zoom_to(1.0, fit, Vec2::ZERO);
        }
    }

    fn filmstrip(&mut self, ui: &mut Ui, selected: usize) {
        let rect = ui.available_rect_before_wrap();
        ui.allocate_rect(rect, Sense::hover());
        self.scroll_to_step(ui, rect);

        let thumb = rect.height();
        let step = thumb + 10.0;
        // Number of neighbours that fit on each side of the centered selection.
        let side = ((rect.width() / 2.0 - thumb / 2.0) / step).floor().max(0.0) as isize;

        let mut clicked = None;
        for offset in -side..=side {
            let Some(idx) = selected
                .checked_add_signed(offset)
                .filter(|&i| i < self.images.len())
            else {
                continue;
            };
            let center = pos2(rect.center().x + offset as f32 * step, rect.center().y);
            let cell = Rect::from_center_size(center, Vec2::splat(thumb));
            let response = ui
                .interact(cell, ui.scope_id().with(("filmstrip", idx)), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text_at_pointer(file_name(&self.images[idx]));

            if response.hovered() && offset != 0 {
                ui.painter().rect_filled(
                    cell,
                    CornerRadius::same(THUMB_RADIUS + 2),
                    ui.visuals().widgets.hovered.weak_bg_fill,
                );
            }
            self.paint_thumb(ui, idx, cell.shrink(4.0));
            if offset == 0 {
                ui.painter().rect_stroke(
                    cell.shrink(1.0),
                    CornerRadius::same(THUMB_RADIUS + 2),
                    Stroke::new(2.0, ui.visuals().selection.stroke.color),
                    StrokeKind::Inside,
                );
            } else if !response.hovered() {
                // Dim the neighbours so the current image stands out.
                ui.painter().rect_filled(
                    cell.shrink(4.0),
                    CornerRadius::same(THUMB_RADIUS),
                    ui.visuals().panel_fill.gamma_multiply(0.45),
                );
            }

            if response.clicked() {
                clicked = Some(idx);
            }
        }

        if clicked.is_some() {
            self.select(clicked);
        }
    }

    /// The folder or image the installed copy should open after Install/Update.
    #[cfg(any(target_os = "linux", windows))]
    fn open_path(&self) -> PathBuf {
        match self.selected {
            Some(i) => self.images[i].clone(),
            None => self.current_dir.clone(),
        }
    }

    /// Installs, then continues in the installed copy at the same folder/image.
    #[cfg(any(target_os = "linux", windows))]
    fn install(&mut self, ctx: &egui::Context) {
        let open = self.open_path();
        match crate::install::install().and_then(|t| crate::install::launch(&t, &open)) {
            Ok(()) => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            Err(e) => self.error = Some(("Install failed", e)),
        }
    }

    /// Downloads and installs `version` in the background.
    #[cfg(any(target_os = "linux", windows))]
    fn start_update(&mut self, ctx: &egui::Context, version: semver::Version) {
        self.updating = true;
        self.update_rx = Some(crate::update::install(ctx, version, self.open_path()));
    }

    /// Handles the result of an update check or installation.
    #[cfg(any(target_os = "linux", windows))]
    fn poll_update(&mut self, ctx: &egui::Context) {
        use crate::update::Msg;
        let Some(msg) = self.update_rx.as_ref().and_then(|rx| rx.try_recv().ok()) else {
            return;
        };
        self.update_rx = None;
        match msg {
            Msg::Checked(latest) => {
                self.update.last_check = crate::update::now();
                self.update.latest = latest;
                self.update.save();
            }
            // The installed copy opens its own window.
            Msg::Installed => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            Msg::Failed(e) => {
                self.updating = false;
                self.error = Some(("Update failed", e));
            }
        }
    }

    /// The Settings menu: icon size, update check and desktop integration.
    fn settings_menu(&mut self, ui: &mut Ui) {
        ui.label(RichText::new("Icon size").weak());
        for size in IconSize::ALL {
            let label = format!("{} ({:.0}%)", size.name(), size.scale() * 100.0);
            ui.radio_value(&mut self.icon_size, size, label);
        }
        #[cfg(any(target_os = "linux", windows))]
        self.platform_settings(ui);
    }

    /// Settings menu sections for the platforms with installation and updates.
    #[cfg(any(target_os = "linux", windows))]
    fn platform_settings(&mut self, ui: &mut Ui) {
        ui.separator();
        ui.label(RichText::new("Updates").weak());
        if self.update_eligible {
            self.update_settings(ui);
        } else {
            ui.label("Only the installed copy checks for updates.");
        }

        ui.separator();
        ui.label(RichText::new("Desktop integration").weak());
        let installed = crate::install::installed_exe().ok();
        if self.offer_install {
            let (label, tooltip) = if crate::install::has_installed_copy() {
                (
                    "Update installation",
                    "Replace the installed copy with this version",
                )
            } else {
                (
                    "Install for this user",
                    "Install in your user folder and application menu, \
                     so you can delete this download",
                )
            };
            let icon = egui::Image::new(INSTALL_ICON)
                .tint(ui.visuals().text_color())
                .fit_to_exact_size(Vec2::splat(16.0));
            if ui
                .add(egui::Button::image_and_text(icon, label))
                .on_hover_text(tooltip)
                .clicked()
            {
                self.install(ui.ctx());
                ui.close();
            }
        } else if let Some(path) = installed {
            ui.label(format!("Installed in {}", path.display()));
        }
    }

    /// "Check for updates" switch and its status (installed copy only).
    #[cfg(any(target_os = "linux", windows))]
    fn update_settings(&mut self, ui: &mut Ui) {
        let changed = ui
            .checkbox(&mut self.update.check, "Check for updates once a day")
            .on_hover_text(
                "Looks for a new version on GitHub when LeoView starts. \
                 Nothing is installed without your click.",
            )
            .changed();
        if changed {
            self.update.save();
            // Turning it on checks right away; off cancels a running check.
            self.update_rx =
                (self.update.check && !self.updating).then(|| crate::update::check(ui.ctx()));
        }
        if !self.update.check || self.updating {
            return;
        }
        if self.update_rx.is_some() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(RichText::new("Checking…").weak());
            });
        } else if let Some(version) = self.update.offered() {
            ui.label(format!("Version {version} is available."));
        } else if self.update.last_check > 0 {
            ui.label(RichText::new("LeoView is up to date.").weak());
        }
    }

    fn error_window(&mut self, ctx: &egui::Context) {
        let Some((title, error)) = &self.error else {
            return;
        };
        let mut open = true;
        egui::Window::new(*title)
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.label(error);
            });
        if !open {
            self.error = None;
        }
    }

    fn about_window(&mut self, ctx: &egui::Context) {
        let logo = self.logo.clone();
        let mut show = self.show_about;
        egui::Window::new("About")
            .open(&mut show)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space(4.0);
                    ui.add(
                        egui::Image::from_texture(&logo)
                            .fit_to_exact_size(Vec2::splat(96.0))
                            .corner_radius(22),
                    );
                    ui.add_space(6.0);
                    ui.label(RichText::new("LeoView").size(20.0).strong());
                    ui.label(RichText::new(concat!("Version ", env!("CARGO_PKG_VERSION"))).weak());
                    ui.add_space(6.0);
                    ui.label("A simple image viewer written in Rust with egui.");
                });
            });
        self.show_about &= show;
    }
}

impl eframe::App for LeoView {
    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        storage.set_string(ICON_SIZE_KEY, self.icon_size.name().to_owned());
        if let Some(directory) = &self.copy_directory {
            eframe::set_value(storage, COPY_DIRECTORY_KEY, directory);
        }
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        // eframe maps the window after the first frame. X11 ignores focus
        // requests before MapNotify, so allow a short, bounded startup retry.
        let focus = self.startup_focus.get_or_insert_with(StartupFocus::new);
        let now = Instant::now();
        if focus.request(
            now,
            ctx.input(|input| input.viewport().focused == Some(true)),
        ) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
        if !focus.finished {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        set_icon_scale(&ctx, self.icon_size.scale());
        self.poll_loader(&ctx);
        self.handle_keys(&ctx);
        #[cfg(any(target_os = "linux", windows))]
        self.poll_update(&ctx);

        let style = ui.style().clone();
        let panel = Frame::side_top_panel(&style);
        let viewer_bg = ui.visuals().extreme_bg_color;

        egui::Panel::top("toolbar")
            .frame(panel.inner_margin(Margin::symmetric(12, 8)))
            .exact_size(TOOLBAR_HEIGHT * self.icon_size.scale())
            .show(ui, |ui| self.toolbar(ui));
        if self.show_sidebar {
            egui::Panel::left("file_browser")
                .frame(panel.inner_margin(Margin::same(12)))
                .resizable(true)
                .default_size(230.0)
                .size_range(160.0..=480.0)
                .show(ui, |ui| self.file_browser(ui));
        }
        if let Some(selected) = self.selected {
            egui::Panel::bottom("filmstrip")
                .frame(panel.inner_margin(Margin::symmetric(12, 10)))
                .exact_size(FILMSTRIP_HEIGHT)
                .show(ui, |ui| self.filmstrip(ui, selected));
        }
        let central = match self.selected {
            Some(_) => Frame::central_panel(&style).inner_margin(0).fill(viewer_bg),
            None => Frame::central_panel(&style).inner_margin(Margin::same(16)),
        };
        let central =
            egui::CentralPanel::default()
                .frame(central)
                .show(ui, |ui| match self.selected {
                    Some(idx) => self.image_view(ui, idx),
                    None => self.grid_view(ui),
                });
        self.viewer_center_x = Some(central.response.rect.center().x);

        self.about_window(&ctx);
        self.error_window(&ctx);
        self.take_screenshot_when_ready(&ctx);
    }
}

// ---- helpers ----

struct StartupFocus {
    next_request: Instant,
    deadline: Instant,
    finished: bool,
}

impl StartupFocus {
    fn new() -> Self {
        let now = Instant::now();
        Self {
            next_request: now + Duration::from_millis(150),
            deadline: now + Duration::from_secs(2),
            finished: false,
        }
    }

    fn request(&mut self, now: Instant, focused: bool) -> bool {
        if focused || now >= self.deadline {
            self.finished = true;
        }
        if self.finished || now < self.next_request {
            return false;
        }
        self.next_request = now + Duration::from_millis(100);
        true
    }
}

fn copy_start_directory<'a>(remembered: Option<&'a Path>, current: &'a Path) -> &'a Path {
    remembered.filter(|path| path.is_dir()).unwrap_or(current)
}

#[derive(Debug, PartialEq)]
enum CopyOutcome {
    Copied(PathBuf),
    /// A file with that name and the same content is already in the folder.
    AlreadyThere(PathBuf),
}

/// Create a new copy without ever overwriting an existing file or the source.
/// An existing file with identical content counts as already copied; one with
/// different content is an `AlreadyExists` error.
fn copy_image_to(source: &Path, folder: &Path) -> std::io::Result<CopyOutcome> {
    let name = source.file_name().ok_or_else(|| {
        std::io::Error::new(std::io::ErrorKind::InvalidInput, "Image has no file name")
    })?;
    let destination = folder.join(name);
    let mut input = std::fs::File::open(source)?;
    let output = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&destination);
    let mut output = match output {
        Ok(output) => output,
        Err(error)
            if error.kind() == std::io::ErrorKind::AlreadyExists
                && same_content(source, &destination).unwrap_or(false) =>
        {
            return Ok(CopyOutcome::AlreadyThere(destination));
        }
        Err(error) => {
            return Err(std::io::Error::new(
                error.kind(),
                format!("{}: {error}", destination.display()),
            ));
        }
    };
    let result = std::io::copy(&mut input, &mut output).and_then(|_| output.sync_all());
    drop(output);
    if let Err(error) = result {
        let _ = std::fs::remove_file(&destination);
        return Err(error);
    }
    Ok(CopyOutcome::Copied(destination))
}

/// Byte-for-byte comparison (sizes first, so differing files are cheap).
fn same_content(a: &Path, b: &Path) -> std::io::Result<bool> {
    use std::io::Read;
    if std::fs::metadata(a)?.len() != std::fs::metadata(b)?.len() {
        return Ok(false);
    }
    let mut a = std::io::BufReader::new(std::fs::File::open(a)?);
    let mut b = std::io::BufReader::new(std::fs::File::open(b)?);
    let (mut buf_a, mut buf_b) = ([0u8; 64 * 1024], [0u8; 64 * 1024]);
    loop {
        let n = a.read(&mut buf_a)?;
        if n == 0 {
            return Ok(b.read(&mut buf_b[..1])? == 0);
        }
        b.read_exact(&mut buf_b[..n])?;
        if buf_a[..n] != buf_b[..n] {
            return Ok(false);
        }
    }
}

/// Mouse wheel movement this frame, in notches (lines); positive = wheel up.
///
/// Raw wheel events, not egui's smoothed scroll delta: that spreads a notch
/// over several frames and is in points (40 per notch), which made single
/// notches get lost.
fn wheel_notches(ui: &Ui) -> f32 {
    ui.input(|i| {
        i.events
            .iter()
            .map(|e| match e {
                egui::Event::MouseWheel { unit, delta, .. } => {
                    let d = delta.x + delta.y;
                    match unit {
                        egui::MouseWheelUnit::Point => d / SCROLL_STEP_POINTS,
                        egui::MouseWheelUnit::Line | egui::MouseWheelUnit::Page => d,
                    }
                }
                _ => 0.0,
            })
            .sum()
    })
}

/// Consume viewer arrows and Page Up/Down even when a toolbar button owns keyboard focus.
fn image_arrow_step(ctx: &egui::Context) -> Option<isize> {
    ctx.input_mut(|input| {
        if input.consume_key(egui::Modifiers::NONE, Key::ArrowRight)
            || input.consume_key(egui::Modifiers::NONE, Key::PageDown)
        {
            Some(1)
        } else if input.consume_key(egui::Modifiers::NONE, Key::ArrowLeft)
            || input.consume_key(egui::Modifiers::NONE, Key::PageUp)
        {
            Some(-1)
        } else {
            None
        }
    })
}

/// Page Up/Down in the folder view: -1.0 for a page up, 1.0 for a page down.
fn page_key_step(ctx: &egui::Context) -> Option<f32> {
    ctx.input_mut(|input| {
        if input.consume_key(egui::Modifiers::NONE, Key::PageDown) {
            Some(1.0)
        } else if input.consume_key(egui::Modifiers::NONE, Key::PageUp) {
            Some(-1.0)
        } else {
            None
        }
    })
}

fn setup_style(ctx: &egui::Context) {
    ctx.all_styles_mut(|style| {
        let spacing = &mut style.spacing;
        spacing.item_spacing = vec2(8.0, 6.0);
        spacing.button_padding = vec2(10.0, 4.0);
        spacing.interact_size.y = 26.0;
        spacing.window_margin = Margin::same(16);

        let visuals = &mut style.visuals;
        let radius = CornerRadius::same(6);
        visuals.widgets.noninteractive.corner_radius = radius;
        visuals.widgets.inactive.corner_radius = radius;
        visuals.widgets.hovered.corner_radius = radius;
        visuals.widgets.active.corner_radius = radius;
        visuals.widgets.open.corner_radius = radius;
        visuals.window_corner_radius = CornerRadius::same(10);
        // Warm accent to match the lioness icon.
        visuals.selection.stroke.color = Color32::from_rgb(0xE0, 0xA8, 0x45);
        visuals.selection.bg_fill = Color32::from_rgb(0xB0, 0x7A, 0x2C);
    });
}

/// A texture of an embedded PNG, smoothly scaled down for small sizes.
fn load_logo(ctx: &egui::Context, name: &str, png: &[u8]) -> TextureHandle {
    let logo = image::load_from_memory(png)
        .expect("embedded icon is a valid PNG")
        .to_rgba8();
    let logo = ColorImage::from_rgba_unmultiplied(
        [logo.width() as usize, logo.height() as usize],
        logo.as_raw(),
    );
    ctx.load_texture(
        name,
        logo,
        TextureOptions {
            mipmap_mode: Some(egui::TextureFilter::Linear),
            ..TextureOptions::LINEAR
        },
    )
}

fn icon_scale_id() -> egui::Id {
    egui::Id::unique("leoview_icon_scale")
}

/// Makes the icon size setting's scale available to the icon helpers below. Set at
/// the start of every frame.
fn set_icon_scale(ctx: &egui::Context, scale: f32) {
    ctx.data_mut(|d| d.insert_temp(icon_scale_id(), scale));
}

/// The factor icons and their buttons are scaled by, from the icon size setting.
fn icon_scale(ui: &Ui) -> f32 {
    ui.data(|d| d.get_temp(icon_scale_id())).unwrap_or(1.0)
}

/// A button with a small SVG `icon` before `text`, tinted like the button's text.
fn icon_text_button_widget<'a>(
    ui: &Ui,
    icon: egui::ImageSource<'a>,
    text: impl Into<egui::WidgetText>,
    selected: bool,
) -> egui::Button<'a> {
    let color = if selected {
        ui.visuals().selection.stroke.color
    } else {
        ui.visuals().widgets.inactive.fg_stroke.color
    };
    let image = egui::Image::new(icon)
        .tint(color)
        .fit_to_exact_size(Vec2::splat(16.0));
    egui::Button::image_and_text(image, text).selected(selected)
}

fn icon_text_button(
    ui: &mut Ui,
    icon: egui::ImageSource,
    text: &str,
    selected: bool,
) -> egui::Response {
    let button = icon_text_button_widget(ui, icon, text, selected);
    ui.add(button)
}

/// A fixed-size button showing an SVG `icon`, tinted to the button's text color.
fn svg_button(ui: &mut Ui, icon: egui::ImageSource, tooltip: &str) -> egui::Response {
    let scale = icon_scale(ui);
    let response = ui.add(egui::Button::new("").min_size(ICON_BUTTON * scale));
    let color = ui.style().interact(&response).fg_stroke.color;
    paint_icon(ui, response.rect, icon, 18.0 * scale, color);
    response.on_hover_text(tooltip)
}

/// Draws `icon` at `size` points, centered in `rect`, in `color`.
fn paint_icon(ui: &Ui, rect: Rect, icon: egui::ImageSource, size: f32, color: Color32) {
    egui::Image::new(icon)
        .tint(color)
        .paint_at(ui, Rect::from_center_size(rect.center(), Vec2::splat(size)));
}

/// Buttons for following the system theme or picking dark or light, like
/// [`egui::global_theme_preference_buttons`] but with the icons shared with xpaint.
fn theme_buttons(ui: &mut Ui) {
    use egui::ThemePreference;
    let mut preference = ui.options(|o| o.theme_preference);
    // A scope keeps the toolbar's centered row, so the buttons line up with the
    // others at every icon size (a nested `horizontal` row is only as tall as text).
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        // Right to left, so the order on screen is System, Dark, Light.
        for (choice, icon, tip) in [
            (
                ThemePreference::Light,
                THEME_LIGHT_ICON,
                "Use the light theme",
            ),
            (ThemePreference::Dark, THEME_DARK_ICON, "Use the dark theme"),
            (
                ThemePreference::System,
                THEME_SYSTEM_ICON,
                "Follow the system theme",
            ),
        ] {
            let selected = preference == choice;
            let scale = icon_scale(ui);
            let button = egui::Button::selectable(selected, "").min_size(ICON_BUTTON * scale);
            let response = ui.add(button);
            // White on the selected (accent) background, like xpaint.
            let color = if selected {
                Color32::WHITE
            } else {
                ui.style()
                    .interact_selectable(&response, false)
                    .fg_stroke
                    .color
            };
            paint_icon(ui, response.rect, icon, 16.0 * scale, color);
            if response.on_hover_text(tip).clicked() {
                preference = choice;
            }
        }
    });
    ui.ctx().set_theme(preference);
}

/// A fixed-size button with a centered SVG icon; a disabled one is drawn faded.
fn icon_button(
    ui: &mut Ui,
    icon: egui::ImageSource,
    enabled: bool,
    tooltip: &str,
) -> egui::Response {
    ui.scope(|ui| {
        if !enabled {
            // Also fades the icon painted below, like the button frame.
            ui.disable();
        }
        svg_button(ui, icon, tooltip)
    })
    .inner
}

/// [`icon_button`] filling `rect`.
fn put_icon_button(
    ui: &mut Ui,
    rect: Rect,
    icon: egui::ImageSource,
    enabled: bool,
    tooltip: &str,
) -> egui::Response {
    ui.scope_builder(
        UiBuilder::new()
            .max_rect(rect)
            .layout(Layout::centered_and_justified(egui::Direction::TopDown)),
        |ui| icon_button(ui, icon, enabled, tooltip),
    )
    .inner
}

/// A large `icon` with `text` below it, centered in the remaining space.
fn empty_state(ui: &mut Ui, icon: egui::ImageSource, text: &str, color: Color32) {
    const ICON_SIZE: f32 = 40.0;
    const GAP: f32 = 12.0;
    let rect = ui.available_rect_before_wrap();
    ui.allocate_rect(rect, Sense::hover());
    let mut job = LayoutJob::single_section(
        text.to_owned(),
        TextFormat::simple(FontId::proportional(15.0), color),
    );
    job.wrap.max_width = (rect.width() - 32.0).max(0.0);
    job.halign = Align::Center;
    let galley = ui.painter().layout_job(job);
    let top = rect.center().y - (ICON_SIZE + GAP + galley.size().y) / 2.0;
    let icon_rect = Rect::from_center_size(
        pos2(rect.center().x, top + ICON_SIZE / 2.0),
        Vec2::splat(ICON_SIZE),
    );
    paint_icon(ui, icon_rect, icon, ICON_SIZE, color);
    ui.painter()
        .galley(pos2(rect.center().x, top + ICON_SIZE + GAP), galley, color);
}

fn count_label(n: usize, noun: &str) -> String {
    if n == 1 {
        format!("1 {noun}")
    } else {
        format!("{n} {noun}s")
    }
}

fn default_dir() -> PathBuf {
    // The platform's pictures folder: XDG on Linux, the (possibly redirected) known folder on Windows.
    let home = std::env::home_dir();
    dirs::picture_dir()
        .or_else(|| home.as_ref().map(|h| h.join("Pictures")))
        .filter(|p| p.is_dir())
        .or(home)
        .or_else(|| std::env::current_dir().ok())
        .unwrap_or_else(|| PathBuf::from(std::path::MAIN_SEPARATOR_STR))
}

/// Dotfiles everywhere, plus entries with the hidden or system attribute on Windows
/// (e.g. `$RECYCLE.BIN`, `System Volume Information`).
fn is_hidden(entry: &std::fs::DirEntry) -> bool {
    if entry.file_name().to_string_lossy().starts_with('.') {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_SYSTEM,
        };
        // On Windows this comes from the directory listing itself, so it is cheap.
        if let Ok(meta) = entry.metadata() {
            return meta.file_attributes() & (FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM) != 0;
        }
    }
    false
}

/// Drive roots like `C:\`, so the browser can leave the drive it started on.
#[cfg(windows)]
fn list_drives() -> Vec<PathBuf> {
    // SAFETY: takes no arguments and only returns a bitmask.
    let mask = unsafe { windows_sys::Win32::Storage::FileSystem::GetLogicalDrives() };
    (0..26u8)
        .filter(|i| mask & (1 << i) != 0)
        .map(|i| PathBuf::from(format!("{}:\\", (b'A' + i) as char)))
        .collect()
}

#[cfg(not(windows))]
fn list_drives() -> Vec<PathBuf> {
    Vec::new()
}

fn is_image(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| IMAGE_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
}

fn sort_key(path: &Path) -> String {
    file_name(path).to_lowercase()
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

/// Scales `size` to fit inside `bounds` keeping the aspect ratio, centered.
/// The scale factor never exceeds `max_scale`.
fn fit(size: Vec2, bounds: Rect, max_scale: f32) -> Rect {
    let scale = (bounds.width() / size.x)
        .min(bounds.height() / size.y)
        .min(max_scale);
    Rect::from_center_size(bounds.center(), size * scale)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn startup_focus_waits_for_mapping_and_stops_after_focus_or_timeout() {
        let mut focus = StartupFocus::new();
        let first = focus.next_request;
        assert!(!focus.request(first - Duration::from_millis(1), false));
        assert!(focus.request(first, false));
        assert!(!focus.request(first + Duration::from_millis(50), false));
        assert!(focus.request(first + Duration::from_millis(100), false));
        assert!(!focus.request(first + Duration::from_millis(200), true));
        assert!(!focus.request(first + Duration::from_millis(300), false));
        let mut expired = StartupFocus::new();
        assert!(!expired.request(expired.deadline, false));
        assert!(expired.finished);
    }

    #[test]
    fn copy_picker_uses_remembered_directory_with_fallback() {
        let current = std::env::current_dir().unwrap();
        let remembered = std::env::temp_dir();
        assert_eq!(
            copy_start_directory(Some(&remembered), &current),
            remembered
        );
        assert_eq!(copy_start_directory(None, &current), current);
        assert_eq!(
            copy_start_directory(Some(&current.join("Cargo.toml")), &current),
            current
        );
    }

    #[test]
    fn copying_preserves_source_and_refuses_existing_destinations() {
        let root = std::env::temp_dir().join(format!("leoview-copy-{}", std::process::id()));
        std::fs::create_dir_all(root.join("destination")).unwrap();
        let source = root.join("image.png");
        std::fs::write(&source, b"image content").unwrap();
        let CopyOutcome::Copied(destination) =
            copy_image_to(&source, &root.join("destination")).unwrap()
        else {
            panic!("first copy should copy");
        };
        assert_eq!(std::fs::read(&destination).unwrap(), b"image content");
        assert_eq!(
            copy_image_to(&source, &root.join("destination")).unwrap(),
            CopyOutcome::AlreadyThere(destination.clone())
        );
        std::fs::write(&destination, b"existing content").unwrap();
        assert_eq!(
            copy_image_to(&source, &root.join("destination"))
                .unwrap_err()
                .kind(),
            std::io::ErrorKind::AlreadyExists
        );
        // Copying onto itself: same file, so already there, never truncated.
        assert_eq!(
            copy_image_to(&source, &root).unwrap(),
            CopyOutcome::AlreadyThere(source.clone())
        );
        assert_eq!(std::fs::read(&destination).unwrap(), b"existing content");
        assert_eq!(std::fs::read(&source).unwrap(), b"image content");
        assert!(copy_image_to(&source, &root.join("missing")).is_err());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn zoom_keeps_the_point_under_the_pointer_and_pan_stays_in_bounds() {
        // 4000 x 2000 image in a 1024 x 524 view at 1 pixel per point.
        let image = vec2(4000.0, 2000.0);
        let view = vec2(1024.0, 524.0);
        let fit = fit_zoom(image, view, 1.0);
        assert_eq!(fit, 0.25);
        // Small images are not enlarged when fitted.
        assert_eq!(fit_zoom(vec2(100.0, 50.0), view, 1.0), 1.0);
        assert_eq!(fit_zoom(vec2(100.0, 50.0), view, 2.0), 1.0);

        let mut zp = ZoomPan::default();
        assert_eq!(zp.zoom(fit), fit);
        // The image point under the pointer stays put while zooming.
        let anchor = vec2(200.0, -100.0);
        let point_before = (anchor - zp.pan) / zp.zoom(fit);
        zp.zoom_to(1.0, fit, anchor);
        assert_eq!(zp.zoom, Some(1.0));
        assert_eq!((anchor - zp.pan) / 1.0, point_before);

        // Larger than the view: panning stops at the image edges.
        zp.pan = vec2(10_000.0, -10_000.0);
        zp.clamp_pan(image, view);
        assert_eq!(zp.pan, vec2(1488.0, -738.0));
        // Smaller than the view: centered.
        zp.clamp_pan(vec2(500.0, 200.0), view);
        assert_eq!(zp.pan, Vec2::ZERO);

        // Zoom is limited to the slider range.
        zp.zoom_to(100.0, fit, Vec2::ZERO);
        assert_eq!(zp.zoom, Some(MAX_ZOOM));
        zp.zoom_to(0.0001, fit, Vec2::ZERO);
        assert_eq!(zp.zoom, Some(MIN_ZOOM));
        // Huge images can still be fitted below the 5% minimum.
        assert_eq!(min_zoom(0.01), 0.01);
    }

    #[test]
    fn viewer_arrows_work_with_toolbar_focus() {
        let ctx = egui::Context::default();
        let button = egui::Id::unique("toolbar-button");
        for (key, expected) in [
            (Key::ArrowRight, 1),
            (Key::ArrowLeft, -1),
            (Key::PageDown, 1),
            (Key::PageUp, -1),
        ] {
            ctx.memory_mut(|memory| memory.request_focus(button));
            let input = egui::RawInput {
                events: vec![egui::Event::Key {
                    key,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }],
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                assert_eq!(ui.memory(|memory| memory.focused()), Some(button));
                assert_eq!(image_arrow_step(ui.ctx()), Some(expected));
                assert!(!ui.input(|input| input.key_pressed(key)));
            });
            output.textures_delta.clear();
        }
    }

    #[test]
    fn icon_size_scales_buttons_and_is_stored_by_name() {
        let ctx = egui::Context::default();
        for size in IconSize::ALL {
            assert_eq!(IconSize::from_name(size.name()), Some(size));
            set_icon_scale(&ctx, size.scale());
            let mut width = 0.0;
            let mut output = ctx.run_ui(Default::default(), |ui| {
                width = svg_button(ui, ABOUT_ICON, "About").rect.width();
            });
            // No renderer to apply the texture changes to.
            output.textures_delta.clear();
            assert_eq!(width, ICON_BUTTON.x * size.scale());
        }
    }
}
