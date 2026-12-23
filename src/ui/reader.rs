use crate::models::{Chapter, LanguageCode, PassageRef, Verse};
use crate::state::AppState;
use crate::theme::{ReaderFont, ReadingStyle, Theme, ThemeMode};
use crate::ui::BibleApp;
use crate::ui::ornaments::drop_cap_ornaments;
use crate::ui::study_panels::{VerseActionBarProps, format_passage_ref, render_verse_action_bar};
use gpui::{Context, FontWeight, IntoElement, ParentElement, SharedString, Styled, div, prelude::*, px, svg};
use std::rc::Rc;

/// Groups verses into natural literary paragraphs (preserving poetic lines for
/// Psalms, Proverbs, Song of Solomon, and Lamentations).
fn group_into_paragraphs<'a>(chapter: &'a Chapter) -> Vec<&'a [Verse]> {
    let is_poetry = matches!(
        chapter.book_id.to_uppercase().as_str(),
        "PSA" | "PRO" | "SNG" | "LAM" | "JOB"
    );
    let chunk_size = if is_poetry { 3 } else { 4 };
    if chapter.verses.is_empty() {
        return Vec::new();
    }
    chapter.verses.chunks(chunk_size).collect()
}

/// Splits the very first verse of a chapter into:
/// `(drop_cap_char, small_caps_lead_in, rest_of_text)` for Schuyler Treveris styling.
fn split_drop_cap(text: &str) -> Option<(String, String, String)> {
    let trimmed = text.trim_start();
    // Skip a leading bracket/quote if present (e.g. Vulgate `[In principio...`)
    let clean = trimmed.trim_start_matches(|c: char| matches!(c, '[' | '"' | '“' | '„' | '«'));
    let mut chars = clean.chars();
    let first = chars.next()?;
    let remainder = chars.as_str();

    // Take the first 2-3 words after the initial letter for classic small-caps lead-in
    let mut split_at = remainder.len();
    let mut spaces = 0usize;
    for (idx, ch) in remainder.char_indices() {
        if ch.is_whitespace() {
            spaces += 1;
            if spaces == 3 {
                split_at = idx;
                break;
            }
        }
    }
    let lead = remainder[..split_at].to_uppercase();
    let tail = remainder[split_at..].to_string();
    Some((first.to_uppercase().to_string(), lead, tail))
}

/// Splits `text` at a word boundary around ~2 lines so the opening lines sit
/// beside the 68px illuminated initial and the rest wraps full-width underneath.
fn split_for_drop_cap_wrap(text: &str, font_size_px: f32) -> (String, String) {
    let target_chars = ((94.0 * (18.5 / font_size_px.max(12.0))).round() as usize).clamp(55, 130);
    if text.chars().count() <= target_chars {
        return (text.to_string(), String::new());
    }
    let mut last_space_byte = None;
    for (count, (byte_idx, ch)) in text.char_indices().enumerate() {
        if count >= target_chars {
            break;
        }
        if ch.is_whitespace() {
            last_space_byte = Some(byte_idx);
        }
    }
    match last_space_byte {
        Some(idx) => (
            text[..idx].trim_end().to_string(),
            text[idx..].trim_start().to_string(),
        ),
        None => (text.to_string(), String::new()),
    }
}

/// Identifies Words of Christ verses (e.g. Sermon on the Mount, John 3, 14-17)
/// so Red Letter mode renders them in rubric crimson when enabled.
fn is_red_letter_verse(book_id: &str, chapter: u16, verse: u16) -> bool {
    match (book_id.to_uppercase().as_str(), chapter) {
        ("MAT", 5) => verse >= 3,
        ("MAT", 6) => true,
        ("MAT", 7) => verse <= 27,
        ("JHN", 3) => (3..=21).contains(&verse) && verse != 4 && verse != 9,
        ("JHN", 14) => verse != 5 && verse != 8 && verse != 22,
        ("JHN", 15) => true,
        ("JHN", 17) => true,
        _ => false,
    }
}

fn paragraph_is_red_letter(chapter: &Chapter, verses: &[Verse], red_letter: bool) -> bool {
    red_letter
        && !verses.is_empty()
        && verses
            .iter()
            .all(|v| is_red_letter_verse(&chapter.book_id, chapter.number, v.number))
}

fn to_superscript(n: u16) -> String {
    n.to_string()
        .chars()
        .map(|c| match c {
            '0' => '⁰',
            '1' => '¹',
            '2' => '²',
            '3' => '³',
            '4' => '⁴',
            '5' => '⁵',
            '6' => '⁶',
            '7' => '⁷',
            '8' => '⁸',
            '9' => '⁹',
            other => other,
        })
        .collect()
}

pub fn render_reader(state: &AppState, cx: &mut Context<BibleApp>) -> impl IntoElement {
    let theme = state.theme;
    let typo = state.typography;
    let selected_range = state.current.selected_range();
    let entity = cx.entity().clone();
    let translation = state.current_translation();
    let trans_colophon = format!(
        "{} · {}",
        translation.name,
        LanguageCode(translation.language.clone()).display_name()
    );

    let action_bar = selected_range.map(|(start, end)| {
        let passage =
            PassageRef::verse_range(&state.current.book_id, state.current.chapter, start, end);
        let book_name = state.current_chapter().map(|c| c.book_name.as_str());
        let ref_label = format_passage_ref(&passage, book_name);
        let active_hl = state
            .study
            .get_verse_highlight(&passage.book_id, passage.chapter, start);
        let has_note = state.study.note_for_passage(&passage).is_some();
        let is_bookmarked = state.study.is_bookmarked(&passage);

        let e_hl = entity.clone();
        let e_clear = entity.clone();
        let e_note = entity.clone();
        let e_bm = entity.clone();
        let e_comm = entity.clone();
        let e_mem = entity.clone();
        let e_dismiss = entity.clone();

        render_verse_action_bar(VerseActionBarProps {
            theme,
            reference_label: ref_label,
            active_highlight: active_hl,
            has_note,
            is_bookmarked,
            on_highlight: Some(Rc::new(move |color, _window, cx| {
                e_hl.update(cx, |app, cx| {
                    if let Some((s, e)) = app.state.current.selected_range() {
                        let book = app.state.current.book_id.clone();
                        let ch = app.state.current.chapter;
                        for v in s..=e {
                            app.state
                                .study
                                .set_highlight(&PassageRef::verse(book.clone(), ch, v), color);
                        }
                        let _ = app.state.study.save();
                        cx.notify();
                    }
                });
            })),
            on_clear_highlight: Some(Rc::new(move |_window, cx| {
                e_clear.update(cx, |app, cx| {
                    if let Some((s, e)) = app.state.current.selected_range() {
                        let book = app.state.current.book_id.clone();
                        let ch = app.state.current.chapter;
                        for v in s..=e {
                            app.state
                                .study
                                .clear_highlight(&PassageRef::verse(book.clone(), ch, v));
                        }
                        let _ = app.state.study.save();
                        cx.notify();
                    }
                });
            })),
            on_note: Some(Rc::new(move |_window, cx| {
                e_note.update(cx, |app, cx| {
                    let existing = app
                        .state
                        .study
                        .note_for_passage(&app.state.current)
                        .map(|n| n.body.clone())
                        .unwrap_or_default();
                    app.state.note_draft = existing;
                    app.state.note_editor_open = !app.state.note_editor_open;
                    cx.notify();
                });
            })),
            on_toggle_bookmark: Some(Rc::new(move |_window, cx| {
                e_bm.update(cx, |app, cx| {
                    let label = app
                        .state
                        .current_chapter()
                        .map(|c| format_passage_ref(&app.state.current, Some(&c.book_name)))
                        .unwrap_or_else(|| format_passage_ref(&app.state.current, None));
                    let added = app
                        .state
                        .study
                        .toggle_bookmark(app.state.current.clone(), label.clone());
                    let _ = app.state.study.save();
                    app.state.toast_message = Some(if added {
                        format!("Bookmarked {label}")
                    } else {
                        format!("Removed bookmark {label}")
                    });
                    cx.notify();
                });
            })),
            on_commentary: Some(Rc::new(move |_window, cx| {
                e_comm.update(cx, |app, cx| {
                    app.open_commentary_for_selection(cx);
                });
            })),
            on_memorize: Some(Rc::new(move |_window, cx| {
                e_mem.update(cx, |app, cx| {
                    let _ = app.state.save_selected_verse_to_memorize();
                    cx.notify();
                });
            })),
            on_dismiss: Some(Rc::new(move |_window, cx| {
                e_dismiss.update(cx, |app, cx| {
                    app.state.select_verse(None, false);
                    cx.notify();
                });
            })),
        })
    });

    let note_editor = state.note_editor_open.then(|| {
        let draft_display = if state.note_draft.is_empty() {
            "Type your study note… (Enter to save, Esc to cancel)".to_string()
        } else {
            state.note_draft.clone()
        };
        let is_empty = state.note_draft.is_empty();

        div()
            .w_full()
            .p(px(14.0))
            .rounded(px(10.0))
            .bg(theme.bg_surface)
            .border_1()
            .border_color(theme.rubric)
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.rubric)
                    .child("Study Note"),
            )
            .child(
                div()
                    .min_h(px(44.0))
                    .p(px(8.0))
                    .rounded(px(6.0))
                    .bg(theme.bg_app)
                    .text_sm()
                    .text_color(if is_empty {
                        theme.text_muted
                    } else {
                        theme.text_primary
                    })
                    .child(draft_display),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap(px(8.0))
                    .child(
                        div()
                            .id("note-cancel-btn")
                            .px(px(10.0))
                            .py(px(4.0))
                            .rounded(px(6.0))
                            .text_xs()
                            .text_color(theme.text_secondary)
                            .cursor_pointer()
                            .hover(move |s| s.bg(theme.bg_surface_hover))
                            .on_click(cx.listener(|app, _event, _window, cx| {
                                app.state.note_editor_open = false;
                                cx.notify();
                            }))
                            .child("Cancel"),
                    )
                    .child(
                        div()
                            .id("note-save-btn")
                            .px(px(12.0))
                            .py(px(4.0))
                            .rounded(px(6.0))
                            .bg(theme.rubric)
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.bg_surface)
                            .cursor_pointer()
                            .on_click(cx.listener(|app, _event, _window, cx| {
                                app.save_note_draft(cx);
                            }))
                            .child("Save Note"),
                    ),
            )
    });

    let content = if state.chapter_loading && state.current_chapter().is_none() {
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .font_family(typo.font.family_name())
            .text_base()
            .text_color(theme.text_muted)
            .child("Loading chapter…")
            .into_any_element()
    } else if let Some(chapter) = state.current_chapter().cloned() {
        let body = match typo.style {
            ReadingStyle::Treveris => {
                render_treveris_paragraphs(state, &chapter, true, true, cx).into_any_element()
            }
            ReadingStyle::ClassicParagraph => {
                render_classic_paragraphs(state, &chapter, cx).into_any_element()
            }
            ReadingStyle::VerseByVerse => {
                render_verse_by_verse(state, &chapter, cx).into_any_element()
            }
            ReadingStyle::ReadersPure => {
                render_treveris_paragraphs(state, &chapter, true, false, cx).into_any_element()
            }
        };

        div()
            .w_full()
            .min_w_0()
            .max_w(px(680.0))
            .mx_auto()
            .pt(px(44.0))
            .pb(px(72.0))
            .px(px(32.0))
            .flex()
            .flex_col()
            .gap(px(14.0))
            .child(render_chapter_masthead(&chapter, &trans_colophon, state, theme))
            .when_some(action_bar, |d, bar| d.child(bar))
            .when_some(note_editor, |d, ed| d.child(ed))
            .child(body)
            .child(render_chapter_colophon(theme, state.typography.font.family_name(), cx))
            .into_any_element()
    } else {
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .text_color(theme.text_muted)
            .child("No passage loaded.")
            .into_any_element()
    };

    div()
        .id("reader-pane")
        .relative()
        .flex_1()
        .min_w_0()
        .h_full()
        .bg(theme.bg_app)
        .overflow_y_scroll()
        .child(content)
}

fn to_roman(mut n: u16) -> String {
    const TABLE: &[(u16, &str)] = &[
        (100, "C"),
        (90, "XC"),
        (50, "L"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ];
    let mut out = String::new();
    for &(val, sym) in TABLE {
        while n >= val {
            out.push_str(sym);
            n -= val;
        }
    }
    out
}

/// Schuyler Treveris-inspired running book header with subtle classical manuscript
/// Roman-numeral chapter line, serif title, and a restrained hairline-and-diamond finial.
fn render_chapter_masthead(
    chapter: &Chapter,
    colophon: &str,
    state: &AppState,
    theme: Theme,
) -> impl IntoElement {
    let font = state.typography.font.family_name();
    let spaced_book: String = chapter
        .book_name
        .to_uppercase()
        .chars()
        .map(|c| format!("{c} "))
        .collect::<String>()
        .trim_end()
        .to_string();
    let roman = to_roman(chapter.number);

    div()
        .w_full()
        .pb(px(22.0))
        .mb(px(8.0))
        .flex()
        .flex_col()
        .items_center()
        .gap(px(6.0))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(10.0))
                .child(
                    div()
                        .font_family(font)
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.text_muted)
                        .child(spaced_book),
                )
                .child(
                    div()
                        .font_family(font)
                        .text_size(px(9.0))
                        .text_color(theme.accent)
                        .child("◆"),
                )
                .child(
                    div()
                        .font_family(font)
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.rubric)
                        .child(format!("CHAPTER {roman}")),
                ),
        )
        .child(
            div()
                .font_family(font)
                .text_size(px(31.0))
                .font_weight(FontWeight::NORMAL)
                .text_color(theme.text_primary)
                .child(format!("{} {}", chapter.book_name, chapter.number)),
        )
        .child(
            // Subtle manuscript hairline rule with centered gold diamond finial
            div()
                .mt(px(4.0))
                .flex()
                .items_center()
                .gap(px(10.0))
                .child(div().w(px(42.0)).h(px(1.0)).bg(theme.border))
                .child(
                    div()
                        .text_size(px(8.0))
                        .text_color(theme.rubric)
                        .child("◆"),
                )
                .child(div().w(px(42.0)).h(px(1.0)).bg(theme.border)),
        )
        .child(
            div()
                .pt(px(2.0))
                .font_family(font)
                .text_xs()
                .text_color(theme.text_muted)
                .child(colophon.to_string()),
        )
}

/// Side of the illuminated initial's square canvas, in pixels.
const DROP_CAP_SIZE_PX: f32 = 68.0;

/// Embellished illuminated initial: frameless, two-layer dense botanical vector
/// artwork (gold vines, veined leaves & tendrils + rubric berries/blossoms)
/// cradling a native CoreText serif initial. The motif varies letter to letter
/// and is matched to the glyph's silhouette (see [`drop_cap_ornaments`]).
fn render_ornamental_drop_cap(letter: String, font: &'static str, theme: Theme) -> impl IntoElement {
    let (gold_svg, rubric_svg) = drop_cap_ornaments(&letter);
    let size = px(DROP_CAP_SIZE_PX);
    div()
        .relative()
        .w(size)
        .h(size)
        .flex_shrink_0()
        .mt(px(2.0))
        .flex()
        .items_center()
        .justify_center()
        .child(
            svg()
                .data(gold_svg)
                .absolute()
                .top_0()
                .left_0()
                .w(size)
                .h(size)
                .text_color(theme.accent),
        )
        .child(
            svg()
                .data(rubric_svg)
                .absolute()
                .top_0()
                .left_0()
                .w(size)
                .h(size)
                .text_color(theme.rubric),
        )
        .child(
            div()
                .font_family(font)
                .text_size(px(38.0))
                .line_height(px(38.0))
                .font_weight(FontWeight::BOLD)
                .text_color(theme.rubric)
                .child(letter),
        )
}

/// Schuyler Treveris & Reader's Pure flowing paragraphs with ornamental drop cap
/// and optional discrete outer-margin verse markers.
fn render_treveris_paragraphs(
    state: &AppState,
    chapter: &Chapter,
    with_drop_cap: bool,
    show_margin_refs: bool,
    cx: &mut Context<BibleApp>,
) -> impl IntoElement {
    let theme = state.theme;
    let typo = state.typography;
    let font = typo.font.family_name();
    let font_size = px(typo.font_size_px);
    let line_height = px(typo.line_height_px());
    let selected_range = state.current.selected_range();
    let paragraphs = group_into_paragraphs(chapter);

    div()
        .w_full()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(18.0))
        .children(paragraphs.into_iter().enumerate().map(|(p_idx, verses)| {
            let first_v = verses.first().map(|v| v.number).unwrap_or(1);
            let last_v = verses.last().map(|v| v.number).unwrap_or(first_v);
            let margin_label = if first_v == last_v {
                format!("{first_v}")
            } else {
                format!("{first_v}\u{2013}{last_v}")
            };

            let is_selected = selected_range
                .is_some_and(|(s, e)| s <= last_v && e >= first_v);

            let hl_color = verses.iter().find_map(|v| {
                state
                    .study
                    .get_verse_highlight(&chapter.book_id, chapter.number, v.number)
            });

            let joined_text: String = verses
                .iter()
                .map(|v| v.text.trim())
                .collect::<Vec<_>>()
                .join(" ");

            let para_id = SharedString::from(format!("treveris-para-{p_idx}"));

            let prose_color = if paragraph_is_red_letter(chapter, verses, typo.red_letter) {
                theme.rubric
            } else {
                theme.text_primary
            };

            let prose_block = if p_idx == 0 && with_drop_cap {
                if let Some((drop_letter, small_caps, rest)) = split_drop_cap(&joined_text) {
                    let combined = format!("{small_caps}{rest}");
                    let (beside_cap, below_cap) =
                        split_for_drop_cap_wrap(&combined, typo.font_size_px);
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .w_full()
                                .min_w_0()
                                .flex()
                                .items_start()
                                .gap(px(10.0))
                                .child(render_ornamental_drop_cap(drop_letter, font, theme))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .font_family(font)
                                        .text_size(font_size)
                                        .line_height(line_height)
                                        .text_color(prose_color)
                                        .child(beside_cap),
                                ),
                        )
                        .when(!below_cap.is_empty(), |d| {
                            d.child(
                                div()
                                    .w_full()
                                    .min_w_0()
                                    .font_family(font)
                                    .text_size(font_size)
                                    .line_height(line_height)
                                    .text_color(prose_color)
                                    .child(below_cap),
                            )
                        })
                        .into_any_element()
                } else {
                    div()
                        .flex_1()
                        .min_w_0()
                        .font_family(font)
                        .text_size(font_size)
                        .line_height(line_height)
                        .text_color(prose_color)
                        .child(joined_text)
                        .into_any_element()
                }
            } else {
                div()
                    .flex_1()
                    .min_w_0()
                    .font_family(font)
                    .text_size(font_size)
                    .line_height(line_height)
                    .text_color(prose_color)
                    .child(format!("\u{2003}{joined_text}"))
                    .into_any_element()
            };

            div()
                .id(para_id)
                .w_full()
                .min_w_0()
                .px(px(10.0))
                .py(px(6.0))
                .rounded(px(8.0))
                .cursor_pointer()
                .flex()
                .items_start()
                .gap(px(16.0))
                .border_1()
                .border_color(if is_selected {
                    theme.rubric
                } else {
                    gpui::hsla(0.0, 0.0, 0.0, 0.0)
                })
                .when_some(hl_color, |d, color| d.bg(theme.highlight_bg(color)))
                .when(hl_color.is_none() && is_selected, |d| {
                    d.bg(theme.rubric_soft)
                })
                .when(hl_color.is_none() && !is_selected, |d| {
                    d.hover(move |s| s.bg(theme.bg_surface_hover))
                })
                .on_click(cx.listener(move |app, _event, _window, cx| {
                    // Select the paragraph's verse range (or toggle off if already selected)
                    let already = app.state.current.selected_range() == Some((first_v, last_v));
                    if already {
                        app.state.select_verse(None, false);
                    } else {
                        app.state.current.verse = Some(first_v);
                        app.state.current.verse_end =
                            if last_v > first_v { Some(last_v) } else { None };
                        if app.state.commentary_open {
                            app.refresh_commentary_if_needed(cx);
                        }
                    }
                    cx.notify();
                }))
                .when(show_margin_refs, |d| {
                    d.child(
                        div()
                            .w(px(38.0))
                            .flex_shrink_0()
                            .pt(px(5.0))
                            .flex()
                            .justify_end()
                            .font_family(font)
                            .text_xs()
                            .text_color(if is_selected {
                                theme.rubric
                            } else {
                                theme.text_muted
                            })
                            .child(margin_label),
                    )
                })
                .child(prose_block)
        }))
}

/// Classic Paragraph style: flowing paragraphs with subtle superscript verse numerals.
fn render_classic_paragraphs(
    state: &AppState,
    chapter: &Chapter,
    cx: &mut Context<BibleApp>,
) -> impl IntoElement {
    let theme = state.theme;
    let typo = state.typography;
    let font = typo.font.family_name();
    let font_size = px(typo.font_size_px);
    let line_height = px(typo.line_height_px());
    let selected_range = state.current.selected_range();
    let paragraphs = group_into_paragraphs(chapter);

    div()
        .w_full()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(16.0))
        .children(paragraphs.into_iter().enumerate().map(|(p_idx, verses)| {
            let first_v = verses.first().map(|v| v.number).unwrap_or(1);
            let last_v = verses.last().map(|v| v.number).unwrap_or(first_v);
            let is_selected = selected_range
                .is_some_and(|(s, e)| s <= last_v && e >= first_v);
            let hl_color = verses.iter().find_map(|v| {
                state
                    .study
                    .get_verse_highlight(&chapter.book_id, chapter.number, v.number)
            });

            let inline_text: String = verses
                .iter()
                .map(|v| format!("{} {}", to_superscript(v.number), v.text.trim()))
                .collect::<Vec<_>>()
                .join("  ");

            let prose_color = if paragraph_is_red_letter(chapter, verses, typo.red_letter) {
                theme.rubric
            } else {
                theme.text_primary
            };

            let para_id = SharedString::from(format!("classic-para-{p_idx}"));

            div()
                .id(para_id)
                .w_full()
                .min_w_0()
                .px(px(12.0))
                .py(px(8.0))
                .rounded(px(8.0))
                .cursor_pointer()
                .border_1()
                .border_color(if is_selected {
                    theme.rubric
                } else {
                    gpui::hsla(0.0, 0.0, 0.0, 0.0)
                })
                .when_some(hl_color, |d, color| d.bg(theme.highlight_bg(color)))
                .when(hl_color.is_none() && is_selected, |d| {
                    d.bg(theme.rubric_soft)
                })
                .when(hl_color.is_none() && !is_selected, |d| {
                    d.hover(move |s| s.bg(theme.bg_surface_hover))
                })
                .on_click(cx.listener(move |app, _event, _window, cx| {
                    let already = app.state.current.selected_range() == Some((first_v, last_v));
                    if already {
                        app.state.select_verse(None, false);
                    } else {
                        app.state.current.verse = Some(first_v);
                        app.state.current.verse_end =
                            if last_v > first_v { Some(last_v) } else { None };
                        if app.state.commentary_open {
                            app.refresh_commentary_if_needed(cx);
                        }
                    }
                    cx.notify();
                }))
                .child(
                    div()
                        .w_full()
                        .min_w_0()
                        .font_family(font)
                        .text_size(font_size)
                        .line_height(line_height)
                        .text_color(prose_color)
                        .child(inline_text),
                )
        }))
}

/// Analytical Verse-by-Verse layout with click and Shift+click range selection.
fn render_verse_by_verse(
    state: &AppState,
    chapter: &Chapter,
    cx: &mut Context<BibleApp>,
) -> impl IntoElement {
    let theme = state.theme;
    let typo = state.typography;
    let font = typo.font.family_name();
    let font_size = px(typo.font_size_px);
    let line_height = px(typo.line_height_px());
    let selected_range = state.current.selected_range();
    let book_id = chapter.book_id.clone();
    let ch_num = chapter.number;

    div()
        .w_full()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(8.0))
        .children(chapter.verses.iter().cloned().map(move |verse| {
            let verse_num = verse.number;
            let is_selected =
                selected_range.is_some_and(|(s, e)| verse_num >= s && verse_num <= e);
            let hl_color = state.study.get_verse_highlight(&book_id, ch_num, verse_num);
            let v_ref = PassageRef::verse(book_id.clone(), ch_num, verse_num);
            let has_note = state.study.note_for_passage(&v_ref).is_some();
            let is_bm = state.study.is_bookmarked(&v_ref);
            let elem_id = SharedString::from(format!("verse-{verse_num}"));

            let verse_color = if typo.red_letter
                && is_red_letter_verse(&book_id, ch_num, verse_num)
            {
                theme.rubric
            } else {
                theme.text_primary
            };

            div()
                .id(elem_id)
                .w_full()
                .min_w_0()
                .px(px(12.0))
                .py(px(7.0))
                .rounded(px(7.0))
                .cursor_pointer()
                .flex()
                .items_start()
                .gap(px(12.0))
                .border_1()
                .border_color(if is_selected {
                    theme.rubric
                } else {
                    gpui::hsla(0.0, 0.0, 0.0, 0.0)
                })
                .when_some(hl_color, |d, color| d.bg(theme.highlight_bg(color)))
                .when(hl_color.is_none() && is_selected, |d| {
                    d.bg(theme.rubric_soft)
                })
                .when(hl_color.is_none() && !is_selected, |d| {
                    d.hover(move |s| s.bg(theme.bg_surface_hover))
                })
                .on_click(cx.listener(move |app, event: &gpui::ClickEvent, _window, cx| {
                    let extend = event.modifiers().shift;
                    app.state.select_verse(Some(verse_num), extend);
                    if app.state.commentary_open {
                        app.refresh_commentary_if_needed(cx);
                    }
                    cx.notify();
                }))
                .child(
                    div()
                        .w(px(28.0))
                        .flex_shrink_0()
                        .pt(px(4.0))
                        .flex()
                        .flex_col()
                        .items_end()
                        .gap(px(2.0))
                        .child(
                            div()
                                .font_family(font)
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.rubric)
                                .child(verse.number.to_string()),
                        )
                        .when(is_bm || has_note, |d| {
                            d.child(
                                div()
                                    .text_xs()
                                    .text_color(theme.text_muted)
                                    .child(if has_note { "✎" } else { "★" }),
                            )
                        }),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .font_family(font)
                        .text_size(font_size)
                        .line_height(line_height)
                        .text_color(verse_color)
                        .child(verse.text),
                )
        }))
}

/// Subtle manuscript end-of-chapter finial and prev/next navigation.
fn render_chapter_colophon(
    theme: Theme,
    font: &'static str,
    cx: &mut Context<BibleApp>,
) -> impl IntoElement {
    div()
        .w_full()
        .pt(px(28.0))
        .mt(px(12.0))
        .flex()
        .flex_col()
        .items_center()
        .gap(px(14.0))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(12.0))
                .child(div().w(px(54.0)).h(px(1.0)).bg(theme.border))
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.accent)
                        .child("◆"),
                )
                .child(div().w(px(54.0)).h(px(1.0)).bg(theme.border)),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(20.0))
                .child(
                    div()
                        .id("colophon-prev-ch")
                        .px(px(10.0))
                        .py(px(4.0))
                        .rounded(px(6.0))
                        .font_family(font)
                        .text_xs()
                        .text_color(theme.text_muted)
                        .cursor_pointer()
                        .hover(move |s| {
                            s.bg(theme.bg_surface_hover)
                                .text_color(theme.text_primary)
                        })
                        .on_click(cx.listener(|app, _e, _w, cx| {
                            app.go_prev_chapter(cx);
                        }))
                        .child("← Previous Chapter"),
                )
                .child(
                    div()
                        .id("colophon-next-ch")
                        .px(px(10.0))
                        .py(px(4.0))
                        .rounded(px(6.0))
                        .font_family(font)
                        .text_xs()
                        .text_color(theme.text_muted)
                        .cursor_pointer()
                        .hover(move |s| {
                            s.bg(theme.bg_surface_hover)
                                .text_color(theme.text_primary)
                        })
                        .on_click(cx.listener(|app, _e, _w, cx| {
                            app.go_next_chapter(cx);
                        }))
                        .child("Next Chapter →"),
                ),
        )
}

/// Quiet `Aa` Typesetting & Theme Popover floating below the top-right header.
pub fn render_typography_popover(
    state: &AppState,
    cx: &mut Context<BibleApp>,
) -> impl IntoElement {
    let theme = state.theme;
    let typo = state.typography;

    div()
        .id("typography-popover")
        .absolute()
        .top(px(56.0))
        .right(px(20.0))
        .w(px(300.0))
        .p(px(16.0))
        .rounded(px(12.0))
        .bg(theme.bg_surface)
        .border_1()
        .border_color(theme.border)
        .flex()
        .flex_col()
        .gap(px(16.0))
        .child(
            // Section 1: Reading Style
            div()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text_muted)
                        .child("READING STYLE"),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(6.0))
                        .children(ReadingStyle::ALL.into_iter().map(|style| {
                            let active = typo.style == style;
                            let id = SharedString::from(format!("style-{}", style.label()));
                            div()
                                .id(id)
                                .w(px(129.0))
                                .px(px(10.0))
                                .py(px(8.0))
                                .rounded(px(8.0))
                                .border_1()
                                .border_color(if active { theme.rubric } else { theme.border })
                                .bg(if active {
                                    theme.rubric_soft
                                } else {
                                    theme.bg_app
                                })
                                .cursor_pointer()
                                .flex()
                                .flex_col()
                                .gap(px(2.0))
                                .on_click(cx.listener(move |app, _e, _w, cx| {
                                    app.state.typography.style = style;
                                    cx.notify();
                                }))
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(if active {
                                            theme.rubric
                                        } else {
                                            theme.text_primary
                                        })
                                        .child(style.label()),
                                )
                                .child(
                                    div()
                                        .text_size(px(10.0))
                                        .text_color(theme.text_muted)
                                        .child(style.description()),
                                )
                        })),
                ),
        )
        .child(
            // Section 2: Typeface
            div()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text_muted)
                        .child("TYPEFACE"),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(6.0))
                        .children(ReaderFont::ALL.into_iter().map(|font| {
                            let active = typo.font == font;
                            let id = SharedString::from(format!("font-{}", font.label()));
                            div()
                                .id(id)
                                .px(px(10.0))
                                .py(px(5.0))
                                .rounded(px(6.0))
                                .border_1()
                                .border_color(if active { theme.rubric } else { theme.border })
                                .bg(if active {
                                    theme.rubric_soft
                                } else {
                                    theme.bg_app
                                })
                                .font_family(font.family_name())
                                .text_xs()
                                .font_weight(if active {
                                    FontWeight::SEMIBOLD
                                } else {
                                    FontWeight::NORMAL
                                })
                                .text_color(if active {
                                    theme.rubric
                                } else {
                                    theme.text_primary
                                })
                                .cursor_pointer()
                                .on_click(cx.listener(move |app, _e, _w, cx| {
                                    app.state.typography.font = font;
                                    cx.notify();
                                }))
                                .child(font.label())
                        })),
                ),
        )
        .child(
            // Section 3: Text Size & Paper Theme
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(10.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(4.0))
                        .child(
                            div()
                                .id("font-dec-btn")
                                .px(px(10.0))
                                .py(px(5.0))
                                .rounded(px(6.0))
                                .bg(theme.bg_app)
                                .border_1()
                                .border_color(theme.border)
                                .text_xs()
                                .text_color(theme.text_primary)
                                .cursor_pointer()
                                .on_click(cx.listener(|app, _e, _w, cx| {
                                    app.state.typography.decrease_size();
                                    cx.notify();
                                }))
                                .child("A−"),
                        )
                        .child(
                            div()
                                .px(px(6.0))
                                .text_xs()
                                .text_color(theme.text_muted)
                                .child(format!("{:.0}", typo.font_size_px)),
                        )
                        .child(
                            div()
                                .id("font-inc-btn")
                                .px(px(10.0))
                                .py(px(5.0))
                                .rounded(px(6.0))
                                .bg(theme.bg_app)
                                .border_1()
                                .border_color(theme.border)
                                .text_xs()
                                .text_color(theme.text_primary)
                                .cursor_pointer()
                                .on_click(cx.listener(|app, _e, _w, cx| {
                                    app.state.typography.increase_size();
                                    cx.notify();
                                }))
                                .child("A+"),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(4.0))
                        .children(ThemeMode::ALL.into_iter().map(|mode| {
                            let active = state.theme_mode == mode;
                            let id = SharedString::from(format!("theme-{}", mode.label()));
                            let preview_bg = mode.theme().bg_app;
                            div()
                                .id(id)
                                .w(px(26.0))
                                .h(px(26.0))
                                .rounded(px(999.0))
                                .bg(preview_bg)
                                .border_2()
                                .border_color(if active { theme.rubric } else { theme.border })
                                .cursor_pointer()
                                .on_click(cx.listener(move |app, _e, _w, cx| {
                                    app.state.set_theme_mode(mode);
                                    cx.notify();
                                }))
                        })),
                ),
        )
        .child(
            // Section 4: Red Letter toggle (Words of Christ in rubric crimson)
            div()
                .pt(px(10.0))
                .border_t_1()
                .border_color(theme.border)
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(1.0))
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.text_primary)
                                .child("Red Letter"),
                        )
                        .child(
                            div()
                                .text_size(px(10.0))
                                .text_color(theme.text_muted)
                                .child("Words of Christ in rubric ink"),
                        ),
                )
                .child(
                    div()
                        .id("toggle-red-letter-btn")
                        .px(px(10.0))
                        .py(px(4.0))
                        .rounded(px(999.0))
                        .border_1()
                        .border_color(if typo.red_letter {
                            theme.rubric
                        } else {
                            theme.border
                        })
                        .bg(if typo.red_letter {
                            theme.rubric_soft
                        } else {
                            theme.bg_app
                        })
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(if typo.red_letter {
                            theme.rubric
                        } else {
                            theme.text_muted
                        })
                        .cursor_pointer()
                        .on_click(cx.listener(|app, _e, _w, cx| {
                            app.state.typography.red_letter = !app.state.typography.red_letter;
                            cx.notify();
                        }))
                        .child(if typo.red_letter { "On" } else { "Off" }),
                ),
        )
}
