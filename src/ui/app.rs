use crate::state::AppState;
use crate::ui::{header::render_header, reader::render_reader, sidebar::render_sidebar};
use gpui::{Context, IntoElement, ParentElement, Render, Styled, Window, div, prelude::*};

/// Root GPUI view for the Bible application.
pub struct BibleApp {
    pub state: AppState,
}

impl BibleApp {
    pub fn new(_cx: &mut Context<Self>) -> Self {
        Self {
            state: AppState::with_sample_data(),
        }
    }
}

impl Render for BibleApp {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.state.theme;
        let sidebar_open = self.state.sidebar_open;

        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.bg_app)
            .text_color(theme.text_primary)
            .child(render_header(&self.state, cx))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .flex()
                    .flex_row()
                    .when(sidebar_open, |d| d.child(render_sidebar(&self.state, cx)))
                    .child(render_reader(&self.state, cx)),
            )
    }
}
