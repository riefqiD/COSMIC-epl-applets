mod api;
mod app;
mod config;
mod logo;
mod model;

fn main() -> cosmic::iced::Result {
    cosmic::applet::run::<app::EplApplet>(())
}
