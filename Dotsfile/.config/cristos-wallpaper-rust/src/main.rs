mod catalog;
mod gallery;

use catalog::Config;
use gallery::Layout;
use gtk::{cairo, gdk, gdk_pixbuf::Pixbuf, gio, glib, prelude::*};
use gtk4_layer_shell::{KeyboardMode, Layer, LayerShell};
use serde::Deserialize;
use std::{
    cell::RefCell,
    collections::HashMap,
    ffi::OsStr,
    fs,
    path::{Path, PathBuf},
    process::Command,
    rc::Rc,
};

#[derive(Deserialize)]
struct Monitor {
    name: String,
    focused: bool,
}

fn focused_monitor(display: &gdk::Display) -> Option<gdk::Monitor> {
    let monitors = display.monitors();
    if monitors.n_items() == 1 {
        return monitors.item(0)?.downcast().ok();
    }
    std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE")?;
    let output = Command::new("hyprctl")
        .args(["monitors", "-j"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let name = serde_json::from_slice::<Vec<Monitor>>(&output.stdout)
        .ok()?
        .into_iter()
        .find(|monitor| monitor.focused)?
        .name;
    monitors
        .iter::<gdk::Monitor>()
        .filter_map(Result::ok)
        .find(|monitor| monitor.connector().as_deref() == Some(name.as_str()))
}

fn palette(path: &Path) -> Option<gdk::RGBA> {
    let value: serde_json::Value = serde_json::from_slice(&fs::read(path).ok()?).ok()?;
    gdk::RGBA::parse(value["primary"].as_str()?).ok()
}

fn thumbnail_pixbuf(path: &Path, height: i32) -> Option<Pixbuf> {
    if let Ok(pixbuf) = Pixbuf::from_file_at_scale(path, -1, height, true) {
        return Some(pixbuf);
    }
    // Some GTK installations ship without JPEG and WebP pixbuf loaders.
    let image = image::ImageReader::open(path)
        .ok()?
        .with_guessed_format()
        .ok()?
        .decode()
        .ok()?;
    let scaled = image
        .resize(
            u32::MAX,
            height as u32,
            image::imageops::FilterType::Triangle,
        )
        .into_rgba8();
    let (width, height) = scaled.dimensions();
    let stride = i32::try_from(width.checked_mul(4)?).ok()?;
    let bytes = glib::Bytes::from_owned(scaled.into_raw());
    Some(Pixbuf::from_bytes(
        &bytes,
        gtk::gdk_pixbuf::Colorspace::Rgb,
        true,
        8,
        i32::try_from(width).ok()?,
        i32::try_from(height).ok()?,
        stride,
    ))
}

struct Browser {
    config: Config,
    entries: Vec<PathBuf>,
    backend: PathBuf,
    layout: Layout,
    selected: usize,
    offset: f64,
    target: f64,
    animating: bool,
    applying: bool,
    border: gdk::RGBA,
    thumbnails: HashMap<usize, Pixbuf>,
}

impl Browser {
    fn draw(&mut self, canvas: &cairo::Context) {
        let layout = &self.layout;
        let span = layout.visible(self.offset);
        self.thumbnails.retain(|index, _| span.contains(index));
        if self.entries.is_empty() {
            canvas.set_source_rgba(0.0, 0.0, 0.0, 0.65);
            let _ = canvas.paint();
            placeholder(
                canvas,
                layout.viewport,
                layout.height,
                "No se encontraron fondos",
                &self.border,
            );
            return;
        }
        for index in span {
            if !self.thumbnails.contains_key(&index)
                && let Some(path) = self.config.thumbnail(&self.entries[index])
                && let Some(pixbuf) = thumbnail_pixbuf(&path, layout.height as i32)
            {
                self.thumbnails.insert(index, pixbuf);
            }
            let _ = canvas.save();
            canvas.transform(cairo::Matrix::new(
                1.0,
                0.0,
                layout.shear,
                1.0,
                layout.tile_x(index) - self.offset,
                0.0,
            ));
            canvas.rectangle(0.0, 0.0, layout.tile_width, layout.height);
            canvas.clip();
            if let Some(pixbuf) = self.thumbnails.get(&index) {
                let width = f64::from(pixbuf.width());
                let height = f64::from(pixbuf.height());
                let zoom = (layout.tile_width / width).max(layout.height / height);
                let _ = canvas.save();
                canvas.translate((layout.tile_width - width * zoom) / 2.0, 0.0);
                canvas.scale(zoom, zoom);
                canvas.set_source_pixbuf(pixbuf, 0.0, 0.0);
                let _ = canvas.paint();
                let _ = canvas.restore();
            } else {
                placeholder(
                    canvas,
                    layout.tile_width,
                    layout.height,
                    "Cargando…",
                    &self.border,
                );
            }
            if index == self.selected {
                canvas.set_source_rgba(
                    f64::from(self.border.red()),
                    f64::from(self.border.green()),
                    f64::from(self.border.blue()),
                    f64::from(self.border.alpha()),
                );
                canvas.set_line_width(4.0);
                canvas.rectangle(2.0, 2.0, layout.tile_width - 4.0, layout.height - 4.0);
                let _ = canvas.stroke();
            }
            let _ = canvas.restore();
        }
    }

    fn invoke(&self, args: &[&OsStr]) -> Result<gio::Subprocess, glib::Error> {
        let mut argv = vec![self.backend.as_os_str()];
        argv.extend_from_slice(args);
        gio::Subprocess::newv(&argv, gio::SubprocessFlags::STDOUT_SILENCE)
    }
}

fn placeholder(canvas: &cairo::Context, width: f64, height: f64, text: &str, border: &gdk::RGBA) {
    canvas.set_source_rgba(
        f64::from(border.red()),
        f64::from(border.green()),
        f64::from(border.blue()),
        1.0,
    );
    canvas.set_font_size(16.0);
    let Ok(size) = canvas.text_extents(text) else {
        return;
    };
    canvas.move_to(
        (width - size.width()) / 2.0 - size.x_bearing(),
        height / 2.0,
    );
    let _ = canvas.show_text(text);
}

fn animate(canvas: &gtk::DrawingArea, browser: &Rc<RefCell<Browser>>) {
    let mut state = browser.borrow_mut();
    if state.animating {
        return;
    }
    state.animating = true;
    drop(state);
    let browser = browser.clone();
    canvas.add_tick_callback(move |canvas, _| {
        let mut state = browser.borrow_mut();
        let delta = state.target - state.offset;
        if delta.abs() < 0.6 {
            state.offset = state.target;
            state.animating = false;
            canvas.queue_draw();
            return glib::ControlFlow::Break;
        }
        state.offset += delta * 0.30;
        canvas.queue_draw();
        glib::ControlFlow::Continue
    });
}

fn apply(window: &gtk::ApplicationWindow, browser: &Rc<RefCell<Browser>>) {
    let mut state = browser.borrow_mut();
    if state.applying {
        return;
    }
    let Some(relative) = state.entries.get(state.selected) else {
        return;
    };
    let path = state.config.wallpaper_path.join(relative);
    let child = match state.invoke(&[OsStr::new("apply"), path.as_os_str()]) {
        Ok(child) => child,
        Err(error) => {
            eprintln!("cristos-wallpaper-rust: {error}");
            return;
        }
    };
    if !state.config.keep_open {
        window.close();
        return;
    }
    state.applying = true;
    let browser = Rc::downgrade(browser);
    glib::spawn_future_local(async move {
        if let Err(error) = child.wait_check_future().await {
            eprintln!("cristos-wallpaper-rust: {error}");
        }
        if let Some(browser) = browser.upgrade() {
            browser.borrow_mut().applying = false;
        }
    });
}

fn show(app: &gtk::Application) -> Result<(), Box<dyn std::error::Error>> {
    if let Some(window) = app.active_window() {
        window.close();
        return Ok(());
    }
    if !gtk4_layer_shell::is_supported() {
        return Err("Este escritorio no ofrece el protocolo de capas Wayland.".into());
    }
    let display = gdk::Display::default().ok_or("No se encontró un monitor.")?;
    let monitor = focused_monitor(&display);
    let (width, monitor_height) = monitor.as_ref().map_or((1920, 1080), |monitor| {
        let bounds = monitor.geometry();
        (bounds.width(), bounds.height())
    });
    let backend = std::env::var_os("CRISTOS_WALLPAPER_BACKEND")
        .filter(|path| !path.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| glib::home_dir().join(".config/hypr/scripts/wallpaper-backend.sh"));
    let config = Config::load(&backend)?;
    let entries = config.entries()?;
    let selected = config.selected(&entries, &backend);
    let height = config.height.clamp(32, monitor_height.max(32));
    let layout = Layout::new(
        width,
        height,
        config.number_of_pictures,
        config.x_factor.clamp(-0.9, 0.9),
        entries.len(),
    );
    let offset = layout.centered(selected);
    let palette_path = glib::home_dir().join(".config/cristos/theme/colors.json");
    let browser = Rc::new(RefCell::new(Browser {
        config,
        entries,
        backend,
        layout,
        selected,
        offset,
        target: offset,
        animating: false,
        applying: false,
        thumbnails: HashMap::new(),
        border: palette(&palette_path).unwrap_or(gdk::RGBA::new(1.0, 0.70, 0.70, 1.0)),
    }));
    let window = gtk::ApplicationWindow::builder()
        .application(app)
        .decorated(false)
        .title("Fondos de pantalla · CristOS")
        .default_width(width)
        .default_height(height)
        .build();
    window.add_css_class("wallpaper-window");
    window.init_layer_shell();
    window.set_namespace(Some("cristos-wallpaper"));
    window.set_monitor(monitor.as_ref());
    window.set_layer(Layer::Overlay);
    window.set_keyboard_mode(KeyboardMode::Exclusive);
    window.set_exclusive_zone(-1);
    let style = gtk::CssProvider::new();
    style.load_from_string(".wallpaper-window { background: transparent; }");
    gtk::style_context_add_provider_for_display(
        &display,
        &style,
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );
    window
        .connect_destroy(move |_| gtk::style_context_remove_provider_for_display(&display, &style));

    let canvas = gtk::DrawingArea::builder()
        .content_width(width)
        .content_height(height)
        .focusable(true)
        .build();
    canvas.update_property(&[gtk::accessible::Property::Label("Selector de fondos")]);
    canvas.set_draw_func({
        let browser = browser.clone();
        move |_, paint, _, _| browser.borrow_mut().draw(paint)
    });
    window.set_child(Some(&canvas));
    let click = gtk::GestureClick::new();
    click.set_button(gdk::BUTTON_PRIMARY);
    click.connect_released(glib::clone!(
        #[weak]
        window,
        #[weak]
        canvas,
        #[strong]
        browser,
        move |_, _, x, y| {
            let target = {
                let state = browser.borrow();
                state.layout.hit(x, y, state.offset)
            };
            if let Some(index) = target {
                browser.borrow_mut().selected = index;
                canvas.queue_draw();
                apply(&window, &browser);
            }
        }
    ));
    canvas.add_controller(click);

    let wheel = gtk::EventControllerScroll::new(gtk::EventControllerScrollFlags::BOTH_AXES);
    wheel.connect_scroll(glib::clone!(
        #[weak]
        canvas,
        #[strong]
        browser,
        #[upgrade_or]
        glib::Propagation::Proceed,
        move |scroll, dx, dy| {
            let delta = if dx.abs() > dy.abs() { dx } else { dy };
            let scale = if scroll.unit() == gdk::ScrollUnit::Wheel {
                240.0
            } else {
                2.0
            };
            {
                let mut state = browser.borrow_mut();
                state.target = state.layout.clip_offset(state.target + delta * scale);
            }
            animate(&canvas, &browser);
            glib::Propagation::Stop
        }
    ));
    canvas.add_controller(wheel);

    let keys = gtk::EventControllerKey::new();
    keys.set_propagation_phase(gtk::PropagationPhase::Capture);
    keys.connect_key_pressed(glib::clone!(
        #[weak]
        window,
        #[weak]
        canvas,
        #[strong]
        browser,
        #[upgrade_or]
        glib::Propagation::Proceed,
        move |_, key, _, modifiers| {
            let page = browser.borrow().config.number_of_pictures.clamp(1, 100) as isize;
            let (delta, wrap) = match key {
                gdk::Key::Escape => {
                    window.close();
                    return glib::Propagation::Stop;
                }
                gdk::Key::Return | gdk::Key::KP_Enter | gdk::Key::space => {
                    apply(&window, &browser);
                    return glib::Propagation::Stop;
                }
                gdk::Key::Tab if modifiers.contains(gdk::ModifierType::SHIFT_MASK) => (-1, true),
                gdk::Key::ISO_Left_Tab => (-1, true),
                gdk::Key::Tab => (1, true),
                gdk::Key::Right | gdk::Key::Down | gdk::Key::j | gdk::Key::l => (1, false),
                gdk::Key::Left | gdk::Key::Up | gdk::Key::k | gdk::Key::h => (-1, false),
                gdk::Key::d => (page, false),
                gdk::Key::u => (-page, false),
                _ => return glib::Propagation::Proceed,
            };
            {
                let mut state = browser.borrow_mut();
                state.selected =
                    gallery::selection(state.selected, delta, state.entries.len(), wrap);
                state.target = state.layout.show(state.selected, state.target);
            }
            animate(&canvas, &browser);
            glib::Propagation::Stop
        }
    ));
    window.add_controller(keys);
    GtkWindowExt::set_focus(&window, Some(&canvas));
    window.present();

    if let Ok(child) = browser.borrow().invoke(&[OsStr::new("thumbnails")]) {
        let canvas = canvas.downgrade();
        glib::spawn_future_local(async move {
            let _ = child.wait_future().await;
            if let Some(canvas) = canvas.upgrade() {
                canvas.queue_draw();
            }
        });
    }
    if let Some(parent) = palette_path.parent()
        && let Ok(watch) = gio::File::for_path(parent)
            .monitor_directory(gio::FileMonitorFlags::WATCH_MOVES, gio::Cancellable::NONE)
    {
        let canvas = canvas.downgrade();
        watch.connect_changed(move |_, from, to, _| {
            if (from.path().as_ref() == Some(&palette_path)
                || to.and_then(gio::File::path).as_ref() == Some(&palette_path))
                && let Some(color) = palette(&palette_path)
                && let Some(canvas) = canvas.upgrade()
            {
                browser.borrow_mut().border = color;
                canvas.queue_draw();
            }
        });
        window.connect_destroy(move |_| {
            watch.cancel();
        });
    }
    Ok(())
}

fn main() -> glib::ExitCode {
    let app = gtk::Application::builder()
        .application_id("org.cristos.WallpaperRust")
        .build();
    app.connect_activate(|app| {
        if let Err(error) = show(app) {
            eprintln!("cristos-wallpaper-rust: {error}");
        }
    });
    app.run()
}
