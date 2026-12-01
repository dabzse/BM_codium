//! # Status Bar View
//!
//! Bottom status bar showing:
//! - Left: Mode badge (EDU vs AI) and active status message
//! - Right: Cursor coordinates (Ln/Col), Spaces, Encoding, Language, and Quick Locale switch

use floem::prelude::*;
use floem::style::CursorStyle;
use floem::text::Weight;
use crate::state::{AppState, CodiumEdition};

/// Bottom status bar component
pub fn statusbar_view(state: AppState) -> impl IntoView {
    let theme = state.theme;
    let edition = state.edition;
    let status = state.status_message;
    let ws = state.workspace;
    let locale = state.locale;

    let mode_pill_bg = match edition {
        CodiumEdition::Edu => theme.get().accent_edu,
        CodiumEdition::Ai => theme.get().accent_ai,
    };
    let git_status = state.git_status;

    h_stack((
        // Left Status Indicators
        h_stack((
            // Mode Pill Badge
            container(
                label(move || {
                    match edition {
                        CodiumEdition::Edu => locale.get().edu_mode_pill(),
                        CodiumEdition::Ai => locale.get().ai_mode_pill(),
                    }
                }).style(|s| {
                    s.font_size(10.5)
                        .font_weight(Weight::BOLD)
                        .color(palette::css::WHITE)
                }),
            )
            .style(move |s| {
                s.background(mode_pill_bg)
                    .padding_horiz(8.0)
                    .height(20.0)
                    .border_radius(3.0)
                    .items_center()
                    .margin_right(10.0)
            }),

            // Git Branch & Sync status (OmniGit)
            dyn_container(
                move || git_status.get().is_repo,
                move |is_repo| {
                    if is_repo {
                        let branch_str = move || {
                            let st = git_status.get();
                            let mut text = format!("⎇ {}", st.current_branch);
                            if st.ahead > 0 {
                                text.push_str(&format!(" ⇡{}", st.ahead));
                            }
                            if st.behind > 0 {
                                text.push_str(&format!(" ⇣{}", st.behind));
                            }
                            text
                        };

                        container(
                            label(branch_str).style(move |s| {
                                s.font_size(10.5)
                                    .color(theme.get().fg_primary)
                            }),
                        )
                        .on_click_stop(move |_| {
                            state.active_sidebar_tab.set(crate::state::SidebarTab::SourceControl);
                            state.show_sidebar.set(true);
                        })
                        .style(move |s| {
                            s.padding_horiz(6.0)
                                .height(20.0)
                                .items_center()
                                .border_radius(3.0)
                                .cursor(CursorStyle::Pointer)
                                .margin_right(10.0)
                                .hover(move |s| s.background(theme.get().hover_bg))
                        })
                        .into_any()
                    } else {
                        empty().into_any()
                    }
                },
            ),

            // Status message
            label(move || status.get()).style(move |s| {
                s.font_size(11.0).color(theme.get().fg_primary)
            }),
        ))
        .style(|s| s.items_center().margin_left(8.0)),

        // Right Editor Info & Language switch
        h_stack((
            // Cursor Coordinates
            label(move || {
                let w = ws.get();
                if let Some(doc) = w.active_document() {
                    let (line, col) = doc.line_col(doc.cursor());
                    format!("Ln {}, Col {}", line, col)
                } else {
                    "Ln 1, Col 1".to_string()
                }
            }).style(move |s| {
                s.font_size(11.0).color(theme.get().fg_muted).margin_right(12.0)
            }),

            // Spaces Indent
            label(move || "Spaces: 4").style(move |s| {
                s.font_size(11.0).color(theme.get().fg_muted).margin_right(12.0)
            }),

            // File Encoding
            label(move || "UTF-8").style(move |s| {
                s.font_size(11.0).color(theme.get().fg_muted).margin_right(12.0)
            }),

            // EOL Display Mode Switcher (None -> Scintilla -> medo64.render-crlf)
            container(
                label(move || {
                    match state.eol_display_mode.get() {
                        codium_core::EolDisplayMode::None => "EOL: Off",
                        codium_core::EolDisplayMode::Scintilla => "EOL render",
                        codium_core::EolDisplayMode::Medo64RenderCrlf => "EOL symbols",
                    }
                })
                .style(move |s| {
                    let active = state.eol_display_mode.get() != codium_core::EolDisplayMode::None;
                    s.font_size(10.5).color(if active {
                        theme.get().accent_blue
                    } else {
                        theme.get().fg_muted
                    })
                }),
            )
            .on_click_stop(move |_| {
                let next = state.eol_display_mode.get_untracked().next();
                state.set_eol_display_mode(next);
            })
            .style(move |s| {
                s.padding_horiz(6.0)
                    .height(18.0)
                    .items_center()
                    .border_radius(3.0)
                    .margin_right(8.0)
                    .cursor(CursorStyle::Pointer)
                    .hover(move |s| s.background(theme.get().hover_bg))
            }),

            // Indent Rainbow Toggle Pill
            container(
                label(move || {
                    if state.indent_rainbow.get() {
                        "🌈 Indent: On"
                    } else {
                        "Indent: Off"
                    }
                })
                .style(move |s| {
                    let active = state.indent_rainbow.get();
                    s.font_size(10.5).color(if active {
                        theme.get().accent_blue
                    } else {
                        theme.get().fg_muted
                    })
                }),
            )
            .on_click_stop(move |_| {
                let next = !state.indent_rainbow.get_untracked();
                state.set_indent_rainbow(next);
            })
            .style(move |s| {
                s.padding_horiz(6.0)
                    .height(18.0)
                    .items_center()
                    .border_radius(3.0)
                    .margin_right(8.0)
                    .cursor(CursorStyle::Pointer)
                    .hover(move |s| s.background(theme.get().hover_bg))
            }),

            // Active Language
            label(move || {
                let w = ws.get();
                if let Some(doc) = w.active_document() {
                    doc.language().name().to_string()
                } else {
                    "Plain Text".to_string()
                }
            }).style(move |s| {
                s.font_size(11.0).color(theme.get().fg_primary).margin_right(12.0)
            }),

            // Quick Locale Switcher (EN / HU)
            container(
                label(move || format!("🌐 {}", locale.get().code())).style(move |s| {
                    s.font_size(10.5)
                        .font_weight(Weight::BOLD)
                        .color(theme.get().fg_primary)
                }),
            )
            .on_click_stop(move |_| {
                locale.update(|loc| *loc = loc.toggle());
            })
            .style(move |s| {
                s.padding_horiz(6.0)
                    .height(18.0)
                    .items_center()
                    .background(theme.get().hover_bg)
                    .border_radius(3.0)
                    .cursor(CursorStyle::Pointer)
            }),
        ))
        .style(|s| s.items_center().margin_right(8.0)),
    ))
    .style(move |s| {
        s.width_pct(100.0)
            .height(24.0)
            .flex_shrink(0.0)
            .items_center()
            .justify_between()
            .background(theme.get().bg_titlebar)
            .border_top(1.0)
            .border_color(theme.get().border)
    })
}
