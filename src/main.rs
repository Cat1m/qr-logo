#![windows_subsystem = "windows"]

use eframe::egui;
use image::DynamicImage;
use qr_logo::{build_qr, export, export_print, Format, Options};

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([520.0, 720.0])
            .with_min_inner_size([420.0, 600.0]),
        ..Default::default()
    };
    eframe::run_native(
        "QR Logo",
        options,
        Box::new(|_cc| Ok(Box::new(App::default()))),
    )
}

struct App {
    text: String,
    logo: Option<DynamicImage>,
    logo_name: String,
    ratio: f32,
    qr: Option<image::RgbImage>,
    texture: Option<egui::TextureHandle>,
    error: Option<String>,
    status: Option<String>,
    dirty: bool,
    /// Which of PNG / JPG / SVG to write on save.
    formats: [bool; 3],
    /// Fill the logo tile with `logo_bg` (for transparent logos) instead of white.
    use_logo_bg: bool,
    logo_bg: [u8; 3],
    /// See-through background for PNG/SVG; the preview still shows it on white.
    transparent: bool,
    /// Physical width (cm) and resolution of the print PNG.
    print_cm: f32,
    print_dpi: u32,
}

impl Default for App {
    fn default() -> Self {
        Self {
            text: String::new(),
            logo: None,
            logo_name: String::new(),
            ratio: Options::default().logo_ratio,
            qr: None,
            texture: None,
            error: None,
            status: None,
            dirty: false,
            formats: [true, false, false],
            use_logo_bg: false,
            logo_bg: [30, 58, 120],
            transparent: false,
            print_cm: 30.0,
            print_dpi: 300,
        }
    }
}

impl App {
    fn options(&self) -> Options {
        Options {
            logo_ratio: self.ratio,
            logo_bg: self.use_logo_bg.then_some(self.logo_bg),
            transparent: self.transparent,
            ..Options::default()
        }
    }

    /// Rebuilds the QR and its preview texture from the current inputs.
    fn rebuild(&mut self, ctx: &egui::Context) {
        self.dirty = false;
        self.status = None;
        let opts = self.options();
        match build_qr(&self.text, self.logo.as_ref(), &opts) {
            Ok(img) => {
                let size = [img.width() as usize, img.height() as usize];
                let color = egui::ColorImage::from_rgb(size, img.as_raw());
                self.texture = Some(ctx.load_texture("qr", color, egui::TextureOptions::LINEAR));
                self.qr = Some(img);
                self.error = None;
            }
            Err(e) => {
                self.qr = None;
                self.texture = None;
                // An empty box is the normal start state, not an error worth shouting about.
                self.error = (!self.text.trim().is_empty()).then(|| e.to_string());
            }
        }
    }

    fn pick_logo(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter("Ảnh", &["png", "jpg", "jpeg"])
            .pick_file()
        else {
            return;
        };
        match image::open(&path) {
            Ok(img) => {
                self.logo = Some(img);
                self.logo_name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                self.error = None;
                self.dirty = true;
            }
            Err(e) => self.error = Some(format!("Không mở được logo: {e}")),
        }
    }

    fn save(&mut self) {
        if self.qr.is_none() {
            return;
        }
        let Some(dir) = rfd::FileDialog::new().set_title("Chọn thư mục lưu").pick_folder() else {
            return;
        };
        let selected: Vec<Format> = [Format::Png, Format::Jpg, Format::Svg]
            .into_iter()
            .zip(self.formats)
            .filter_map(|(f, on)| on.then_some(f))
            .collect();
        let opts = self.options();
        match export(&self.text, self.logo.as_ref(), &opts, &selected, &dir) {
            Ok(paths) => self.status = Some(format!("Đã lưu {} file vào {}", paths.len(), dir.display())),
            Err(e) => self.error = Some(e.to_string()),
        }
    }

    /// Writes one PNG drawn directly at the chosen print size and DPI.
    fn save_print(&mut self) {
        if self.qr.is_none() {
            return;
        }
        let Some(dir) = rfd::FileDialog::new().set_title("Chọn thư mục lưu file in").pick_folder() else {
            return;
        };
        let opts = self.options();
        match export_print(&self.text, self.logo.as_ref(), &opts, self.print_cm, self.print_dpi, &dir) {
            Ok(path) => {
                let px = image::image_dimensions(&path).map(|d| d.0).unwrap_or(0);
                let cm = px as f32 / self.print_dpi as f32 * 2.54;
                self.status = Some(format!("Đã lưu {} ({px}px ≈ {cm:.1} cm)", path.display()));
            }
            Err(e) => self.error = Some(e.to_string()),
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        egui::CentralPanel::default().show(ui, |ui| {
            ui.heading("Tạo QR có logo");
            ui.add_space(8.0);

            ui.label("Link hoặc nội dung:");
            let edit = ui.add(
                egui::TextEdit::multiline(&mut self.text)
                    .desired_rows(3)
                    .desired_width(f32::INFINITY),
            );
            if edit.changed() {
                self.dirty = true;
            }

            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button("Chọn logo…").clicked() {
                    self.pick_logo();
                }
                if self.logo.is_some() {
                    ui.label(&self.logo_name);
                    if ui.button("Bỏ logo").clicked() {
                        self.logo = None;
                        self.logo_name.clear();
                        self.dirty = true;
                    }
                } else {
                    ui.weak("(không có logo)");
                }
            });

            if self.logo.is_some() {
                let slider = egui::Slider::new(&mut self.ratio, 0.08..=0.25)
                    .text("cỡ logo")
                    .custom_formatter(|v, _| format!("{:.0}%", v * 100.0));
                if ui.add(slider).changed() {
                    self.dirty = true;
                }
                ui.horizontal(|ui| {
                    let mut changed = ui.checkbox(&mut self.use_logo_bg, "Nền màu cho logo").changed();
                    if self.use_logo_bg {
                        changed |= ui.color_edit_button_srgb(&mut self.logo_bg).changed();
                    }
                    if changed {
                        self.dirty = true;
                    }
                });
            }

            ui.add_space(8.0);
            if let Some(err) = &self.error {
                ui.colored_label(egui::Color32::from_rgb(200, 50, 50), err);
            }

            if let Some(tex) = &self.texture {
                let side = ui.available_width().min(ui.available_height() - 100.0).max(120.0);
                ui.vertical_centered(|ui| {
                    ui.add(egui::Image::new(tex).fit_to_exact_size(egui::vec2(side, side)));
                });
            }

            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.label("Định dạng:");
                for (on, name) in self.formats.iter_mut().zip(["PNG", "JPG", "SVG"]) {
                    ui.checkbox(on, name);
                }
            });
            ui.checkbox(&mut self.transparent, "Nền trong suốt (PNG, SVG; JPG luôn nền trắng)")
                .on_hover_text("Chỉ đặt lên nền sáng, trơn. Nền tối hoặc nhiều hoạ tiết sẽ làm QR không quét được.");
            ui.horizontal(|ui| {
                let can_save = self.qr.is_some() && self.formats.contains(&true);
                if ui.add_enabled(can_save, egui::Button::new("Lưu…")).clicked() {
                    self.save();
                }
                if let Some(s) = &self.status {
                    ui.label(s);
                }
            });
            ui.horizontal(|ui| {
                ui.label("Xuất để in:");
                ui.add(egui::DragValue::new(&mut self.print_cm).range(1.0..=200.0).speed(0.5).suffix(" cm"));
                ui.add(egui::DragValue::new(&mut self.print_dpi).range(72..=1200).suffix(" dpi"));
                if ui.add_enabled(self.qr.is_some(), egui::Button::new("Xuất PNG để in…")).clicked() {
                    self.save_print();
                }
            });
        });

        if self.dirty {
            self.rebuild(&ctx);
        }
    }
}
