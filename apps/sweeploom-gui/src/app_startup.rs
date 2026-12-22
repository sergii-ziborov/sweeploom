//! First-frame wake-up so startup never waits for mouse input.

pub(super) fn request_initial_frame(ctx: &eframe::egui::Context) {
    ctx.request_repaint();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn startup_requests_a_frame_without_waiting_for_input() {
        let ctx = eframe::egui::Context::default();
        let (tx, rx) = std::sync::mpsc::channel();
        ctx.set_request_repaint_callback(move |_| {
            tx.send(()).unwrap();
        });

        request_initial_frame(&ctx);

        rx.try_recv().expect("startup must wake the UI thread");
    }
}
